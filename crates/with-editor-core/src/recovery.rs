//! 未保存の変更の控えと、正しく終わらなかったあとの起動での復元（`docs/spec/files.md` の「未保存の変更の控え」
//! 「復元」）。
//!
//! 控えは未保存の文書の本文だけを、ファイル（正本）とは別にアプリのデータのフォルダの [`DIR_NAME`] に、文書ごとに
//! 1 つの JSON（[`Backup`]）で書く。CRDT の状態とエージェントの編集の記録は控えない
//! （`docs/adr/2026-11-29-crash-recovery-backup.md`）。
//!
//! 書く時点は [`Backups`] が決める。文書ごとに [`DocumentBackup`] を作り、保存（`crate::save::Saver`）が本文の変更と
//! 未保存かを知らせる（[`DocumentBackup::touch`]・[`DocumentBackup::clean`]）。最後の変更から [`DELAY`] たったら、
//! その時点の正本の本文を書く。待っている間にまた変わったら待ち直し、未保存でなくなったらすぐ消して書かない。
//! 待つのも書くのも専用のスレッドで行い、時計は差し替えられる（[`crate::clock::Clock`]）。
//! 書けない・消せないときは記録（ログ）に残すだけにし、編集と保存を止めない。
//!
//! 正しい終了のときは [`Backups::finish`] で、この起動で開いた文書の控えをすべて消し、それ以後は書かない。

use crate::i18n::{t, tf};
use std::{
    collections::{HashMap, HashSet},
    fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, oneshot};

use crate::{
    clock::{self, Clock},
    closing::LISTED_NAMES,
    document::{Document, LineEnding, OpenError, Registry},
    sync::{DocumentWindows, OpenedWindow},
    text::Charset,
};

/// アプリのデータのフォルダの中の、控えを置くフォルダの名前。
pub const DIR_NAME: &str = "recovery";

/// 控えの形式の版。
pub const VERSION: u64 = 1;

/// 本文の最後の変更から控えを書くまで待つ長さ。
pub const DELAY: Duration = Duration::from_millis(1000);

/// 控え（`recovery/` の 1 つの JSON）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    /// 形式の版（[`VERSION`]）。
    pub version: u64,
    /// 文書のパス（解決した先）。
    pub path: String,
    /// 文書の本文（改行は LF。BOM を含まない）。
    pub content: String,
    /// その文書の「最後に書いた内容」。
    pub last_written: String,
    /// 保存のときの改行コード。
    pub line_ending: BackupLineEnding,
    /// 保存のときに BOM を付けるか。
    pub bom: bool,
    /// 文書の文字コードの名前（[`Charset::name`]）。ない控え（文字コードを控える前に書いたもの）は `UTF-8` として読む。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    /// 控えを書いた時刻（RFC 3339 のローカルの時刻。時差を付ける）。
    pub updated_at: String,
}

/// 控えの改行コード（`"lf"`・`"crlf"`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackupLineEnding {
    Lf,
    Crlf,
}

impl From<LineEnding> for BackupLineEnding {
    fn from(line_ending: LineEnding) -> Self {
        match line_ending {
            LineEnding::Lf => Self::Lf,
            LineEnding::CrLf => Self::Crlf,
        }
    }
}

impl From<BackupLineEnding> for LineEnding {
    fn from(line_ending: BackupLineEnding) -> Self {
        match line_ending {
            BackupLineEnding::Lf => Self::Lf,
            BackupLineEnding::Crlf => Self::CrLf,
        }
    }
}

impl Backup {
    /// 文書のパス。
    pub fn document_path(&self) -> PathBuf {
        PathBuf::from(&self.path)
    }

    /// ファイル名（ダイアログの行）。
    pub fn file_name(&self) -> String {
        let path = self.document_path();
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.clone())
    }

    /// 文書の文字コード（`encoding` がなければ `UTF-8`）。読める控え（[`Backup::check`]）では名前の一覧にない名前は
    /// 来ないが、来たら `UTF-8` にする。
    pub fn charset(&self) -> Charset {
        self.encoding
            .as_deref()
            .and_then(Charset::from_name)
            .unwrap_or(Charset::UTF_8)
    }

    fn updated(&self) -> Option<DateTime<FixedOffset>> {
        DateTime::parse_from_rfc3339(&self.updated_at).ok()
    }

    /// 読める控えか（`docs/spec/files.md` の「読めない控え」に当たらないか）。当たるときは理由を返す。`path` の拡張子では
    /// 決めない（どの拡張子のファイルも開けるため）。
    fn check(&self) -> Result<(), &'static str> {
        if self.version != VERSION {
            return Err("version が 1 でない");
        }
        let path = self.document_path();
        if !path.is_absolute() {
            return Err("path が絶対パスでない");
        }
        if self.updated().is_none() {
            return Err("updatedAt が RFC 3339 の時刻でない");
        }
        if let Some(name) = &self.encoding
            && Charset::from_name(name).is_none()
        {
            return Err("encoding が文字コードの名前でない");
        }
        Ok(())
    }
}

/// 控えのファイル名（文書のパスの UTF-8 のバイト列の SHA-256 を小文字の 16 進数にし、`.json` を付けたもの）。
/// パスが UTF-8 でなければ `None`。
pub fn file_name_for(document: &Path) -> Option<String> {
    let path = document.to_str()?;
    let hex: String = Sha256::digest(path.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Some(format!("{hex}.json"))
}

/// 復元のダイアログ。ボタンは右に `restore`（既定。Return）、その左に `discard`（キーなし）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryPrompt {
    pub title: &'static str,
    pub body: String,
    pub restore: &'static str,
    pub discard: &'static str,
}

/// 控え `backups`（[`RecoveryDir::scan`] の並び。`updatedAt` の新しい順）から復元のダイアログを作る。
pub fn prompt(backups: &[Backup]) -> RecoveryPrompt {
    let mut lines: Vec<String> = backups
        .iter()
        .take(LISTED_NAMES)
        .map(Backup::file_name)
        .collect();
    if backups.len() > LISTED_NAMES {
        lines.push(tf(
            "common.andMore",
            &[("count", &(backups.len() - LISTED_NAMES))],
        ));
    }
    RecoveryPrompt {
        title: t("files.recovery.title"),
        body: format!(
            "{}\n\n{}",
            tf("files.recovery.body", &[("count", &backups.len())]),
            lines.join("\n")
        ),
        restore: t("files.recovery.restore"),
        discard: t("files.recovery.discard"),
    }
}

/// 控えを置くフォルダ（`{アプリのデータのフォルダ}/recovery`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryDir {
    dir: PathBuf,
}

impl RecoveryDir {
    /// `dir` を控えのフォルダにする。
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// アプリのデータのフォルダ `data_dir` の中の [`DIR_NAME`]。
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self::new(data_dir.join(DIR_NAME))
    }

    /// 控えのフォルダのパス。
    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// 文書 `document` の控えのファイルのパス。パスが UTF-8 でなければ `None`。
    pub fn file_for(&self, document: &Path) -> Option<PathBuf> {
        Some(self.dir.join(file_name_for(document)?))
    }

    /// 控えを書く。フォルダがなければ権限 0700 で作り、同じフォルダの一時ファイル（権限 0600）に書いてから
    /// 置き換える。書けなかったときは一時ファイルを消す。
    pub fn write(&self, backup: &Backup) -> io::Result<()> {
        let target = self
            .file_for(&backup.document_path())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "パスが UTF-8 でない"))?;
        self.create_dir()?;
        let bytes = serde_json::to_vec(backup).map_err(io::Error::other)?;
        let mut temp_name = std::ffi::OsString::from(".");
        temp_name.push(target.file_name().unwrap_or_default());
        temp_name.push(".tmp");
        let temp = target.with_file_name(temp_name);
        let written = (|| {
            let mut options = fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, &target)
        })();
        if written.is_err() {
            let _ = fs::remove_file(&temp);
        }
        written
    }

    /// フォルダがなければ権限 0700 で作る（親のフォルダもなければ作る）。
    fn create_dir(&self) -> io::Result<()> {
        if self.dir.is_dir() {
            return Ok(());
        }
        if let Some(parent) = self.dir.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&self.dir) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && self.dir.is_dir() => Ok(()),
            other => other,
        }
    }

    /// 文書 `document` の控えを消す。ないときは何もしない。
    pub fn remove(&self, document: &Path) -> io::Result<()> {
        let Some(file) = self.file_for(document) else {
            return Ok(());
        };
        match fs::remove_file(file) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    /// 読める控えを `updatedAt` の新しい順に返す（同じ時刻ならパスの順）。読めない控えと、書きかけで残った一時
    /// ファイルは消し、記録に残す。フォルダがなければ空。
    pub fn scan(&self) -> Vec<Backup> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) => {
                if e.kind() != io::ErrorKind::NotFound {
                    eprintln!("{} を読めない: {e}", self.dir.display());
                }
                return Vec::new();
            }
        };
        let mut found: Vec<(DateTime<FixedOffset>, Backup)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') && name.ends_with(".tmp") {
                discard(&path, "書きかけの一時ファイル");
                continue;
            }
            if !name.ends_with(".json") {
                continue;
            }
            match read_backup(&path) {
                Ok(backup) => {
                    let updated = backup.updated().expect("確かめた");
                    found.push((updated, backup));
                }
                Err(reason) => discard(&path, &reason),
            }
        }
        found.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.path.cmp(&y.path)));
        found.into_iter().map(|(_, backup)| backup).collect()
    }

    /// 控えをすべて消す（復元のダイアログの「破棄」）。
    pub fn discard_all(&self) -> io::Result<()> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        let mut result = Ok(());
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_file()
                && (name.ends_with(".json") || name.ends_with(".tmp"))
                && let Err(e) = fs::remove_file(&path)
                && e.kind() != io::ErrorKind::NotFound
            {
                result = Err(e);
            }
        }
        result
    }
}

fn read_backup(path: &Path) -> Result<Backup, String> {
    let bytes = fs::read(path).map_err(|e| format!("読めない: {e}"))?;
    let backup: Backup =
        serde_json::from_slice(&bytes).map_err(|e| format!("控えの形でない: {e}"))?;
    backup.check()?;
    Ok(backup)
}

fn discard(path: &Path, reason: &str) {
    eprintln!("読めない控え {} を消す（{reason}）", path.display());
    if let Err(e) = fs::remove_file(path) {
        eprintln!("{} を消せない: {e}", path.display());
    }
}

/// この起動の控えを書く・消す。`clone` しても同じものを指す。
#[derive(Clone)]
pub struct Backups {
    shared: Arc<Shared>,
    runtime: tokio::runtime::Handle,
    /// 捨てると、待ち・書き込みのスレッドが終わる。
    _stop: Arc<oneshot::Sender<()>>,
}

impl fmt::Debug for Backups {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Backups")
            .field("dir", &self.shared.dir)
            .finish_non_exhaustive()
    }
}

/// 控えの書き込みと消すことの共有の状態。
struct Shared {
    dir: RecoveryDir,
    clock: Arc<dyn Clock>,
    io: Mutex<Io>,
}

#[derive(Default)]
struct Io {
    /// 正しい終了で控えを消した（それ以後は書かない）。
    finished: bool,
    /// この起動で開いた文書のパス（「別の場所に保存」で変わった先を含む）。
    opened: HashSet<PathBuf>,
}

impl Shared {
    fn io(&self) -> MutexGuard<'_, Io> {
        self.io.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn note(&self, path: &Path) {
        self.io().opened.insert(path.to_owned());
    }

    /// 控えを書く。正しい終了のあとなら書かない。
    fn write(&self, backup: &Backup) {
        let mut io = self.io();
        if io.finished {
            return;
        }
        io.opened.insert(backup.document_path());
        if let Err(e) = self.dir.write(backup) {
            eprintln!("{} の控えを書けない: {e}", backup.path);
        }
    }

    /// `path` の文書の控えを消す。正しい終了のあとなら何もしない（もう消した）。
    fn remove(&self, path: &Path) {
        let io = self.io();
        if io.finished {
            return;
        }
        if let Err(e) = self.dir.remove(path) {
            eprintln!("{} の控えを消せない: {e}", path.display());
        }
    }
}

impl Backups {
    /// `dir` に控えを書き始める。待つのに `clock` を使う。待ち・書き込みのスレッドを作れなければエラー。
    pub fn start(dir: RecoveryDir, clock: Arc<dyn Clock>) -> io::Result<Self> {
        let (handle_tx, handle_rx) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = oneshot::channel::<()>();
        std::thread::Builder::new()
            .name("recovery".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(e) => {
                        let _ = handle_tx.send(Err(e));
                        return;
                    }
                };
                let _ = handle_tx.send(Ok(runtime.handle().clone()));
                // `Backups` がすべて捨てられたら終わる。
                runtime.block_on(async {
                    let _ = stop_rx.await;
                });
            })?;
        let runtime = handle_rx
            .recv()
            .map_err(|_| io::Error::other("控えのスレッドが始まらない"))??;
        Ok(Self {
            shared: Arc::new(Shared {
                dir,
                clock,
                io: Mutex::new(Io::default()),
            }),
            runtime,
            _stop: Arc::new(stop_tx),
        })
    }

    /// 控えのフォルダ。
    pub fn dir(&self) -> &RecoveryDir {
        &self.shared.dir
    }

    /// 文書 `document` の控えを書き始める。この起動で開いた文書として覚える。名称未設定の文書（パスがない）は控えない
    /// ので `None`（`docs/spec/files.md` の「未保存の変更の控え」）。
    pub fn watch(&self, document: &Arc<Document>) -> Option<DocumentBackup> {
        let path = document.path()?;
        self.shared.note(&path);
        let (tx, rx) = mpsc::unbounded_channel();
        self.runtime.spawn(run(
            rx,
            Arc::downgrade(document),
            Arc::clone(&self.shared),
            path,
        ));
        Some(DocumentBackup {
            tx,
            clock: Arc::clone(&self.shared.clock),
        })
    }

    /// 文書 `document` の控えを今すぐ消す。
    pub fn remove(&self, document: &Path) {
        self.shared.remove(document);
    }

    /// 正しい終了: この起動で開いた文書の控えをすべて消し、それ以後は書かない。何度呼んでもよい。
    pub fn finish(&self) {
        let mut io = self.shared.io();
        if io.finished {
            return;
        }
        io.finished = true;
        for path in &io.opened {
            if let Err(e) = self.shared.dir.remove(path) {
                eprintln!("{} の控えを消せない: {e}", path.display());
            }
        }
    }
}

/// 1 つの文書の控え。捨てると待ちをやめる（控えは消さない。消すのは [`DocumentBackup::stop`]）。
#[derive(Debug)]
pub struct DocumentBackup {
    tx: mpsc::UnboundedSender<Message>,
    clock: Arc<dyn Clock>,
}

#[derive(Debug)]
enum Message {
    /// 未保存の本文が `at` に変わった。`at` から [`DELAY`] たったら書く。
    Touch { at: DateTime<FixedOffset> },
    /// 未保存でなくなった。今の控えを消し、待ちをやめる。
    Clean,
    /// 文書を閉じた。控えを消してやめる。
    Stop,
}

impl DocumentBackup {
    /// 未保存の本文が今変わった（未保存のまま帯の答えで最後に書いた内容が変わったときも）。
    pub fn touch(&self) {
        let _ = self.tx.send(Message::Touch {
            at: self.clock.now(),
        });
    }

    /// 未保存でなくなった。控えを消し、待ちが残っていても書かない。
    pub fn clean(&self) {
        let _ = self.tx.send(Message::Clean);
    }

    /// 文書を閉じた。控えを消し、それ以後は書かない。
    pub fn stop(&self) {
        let _ = self.tx.send(Message::Stop);
    }
}

/// 1 つの文書の待ちと書き込み。知らせ（[`Message`]）を届いた順に扱い、待ちが終わったときより先に届いている知らせを
/// 扱う。
async fn run(
    mut rx: mpsc::UnboundedReceiver<Message>,
    document: Weak<Document>,
    shared: Arc<Shared>,
    path: PathBuf,
) {
    // この文書が今までにいたパス。「別の場所に保存」で変わったら、前のパスの控えも消す。
    let mut paths = vec![path];
    let mut deadline: Option<clock::Sleep> = None;
    loop {
        let message = match deadline.as_mut() {
            Some(sleep) => tokio::select! {
                biased;
                message = rx.recv() => message,
                () = sleep => {
                    deadline = None;
                    write_now(&document, &shared, &mut paths);
                    continue;
                }
            },
            None => rx.recv().await,
        };
        let current = document.upgrade().and_then(|d| d.path());
        if let Some(current) = &current
            && !paths.contains(current)
        {
            shared.note(current);
            paths.push(current.clone());
        }
        match message {
            Some(Message::Touch { at }) => {
                // 届くのが遅れても、変わった時刻から数える。
                deadline = Some(shared.clock.sleep_until(at + DELAY));
            }
            Some(Message::Clean) => {
                deadline = None;
                for path in &paths {
                    shared.remove(path);
                }
            }
            Some(Message::Stop) => {
                for path in &paths {
                    shared.remove(path);
                }
                return;
            }
            None => return,
        }
    }
}

/// 今の正本の本文を控えに書く。未保存でなければ消す。
fn write_now(document: &Weak<Document>, shared: &Shared, paths: &mut Vec<PathBuf>) {
    let Some(document) = document.upgrade() else {
        return;
    };
    let (content, last_written, line_ending, charset, bom, path) = {
        let state = document.lock();
        (
            state.content(),
            state.last_written().to_owned(),
            state.line_ending(),
            state.charset(),
            state.bom(),
            document.path(),
        )
    };
    // 控えるのはパスのある文書だけ（パスはなくならない）。
    let Some(path) = path else {
        return;
    };
    if !paths.contains(&path) {
        paths.push(path.clone());
    }
    if content == last_written {
        for path in paths.iter() {
            shared.remove(path);
        }
        return;
    }
    let Some(path_text) = path.to_str() else {
        eprintln!("{} の控えを書けない: パスが UTF-8 でない", path.display());
        return;
    };
    shared.write(&Backup {
        version: VERSION,
        path: path_text.to_owned(),
        content,
        last_written,
        line_ending: line_ending.into(),
        bom,
        encoding: Some(charset.name().to_owned()),
        updated_at: clock::rfc3339(&shared.clock.now()),
    });
    for old in paths.iter().filter(|p| **p != path) {
        shared.remove(old);
    }
}

/// 「復元」で控えを開いた結果（[`restore_backups`]）。
#[derive(Debug, Default)]
pub struct RestoredBackups {
    /// いちばん新しい控えの文書の ID（選ぶタブ）。1 つも開けなければ `None`。
    pub newest: Option<String>,
    /// 新しく開いた文書（タブに置き、画面に出す）。控えの並び（新しい順）。
    pub opened: Vec<OpenedWindow>,
    /// 開けなかった控えと、そのわけ（`開けません` のダイアログで知らせる。控えは残す）。
    pub failed: Vec<(Backup, OpenError)>,
}

/// 「復元」: 控え `found`（新しい順）を 1 つずつ開く（`docs/spec/files.md` の「復元」）。`in_place`（控えのパスから
/// 文書の ID）の控えは、起動のときに開き直したタブの文書にすでに入れたもの（`crate::relaunch::plan_reopen`）として
/// 開かない。いちばん新しい控えの文書を、復元の知らせを出す文書にする（[`DocumentWindows::mark_restored`]）。
pub fn restore_backups(
    documents: &DocumentWindows,
    registry: &Registry,
    found: &[Backup],
    in_place: &HashMap<PathBuf, String>,
) -> RestoredBackups {
    let mut restored = RestoredBackups::default();
    for backup in found {
        let label = match in_place.get(&backup.document_path()) {
            Some(label) => label.clone(),
            None => match documents.restore(registry, backup) {
                Ok(window) => {
                    let label = window.label.clone();
                    restored.opened.push(window);
                    label
                }
                Err(e) => {
                    restored.failed.push((backup.clone(), e));
                    continue;
                }
            },
        };
        if restored.newest.is_none() {
            restored.newest = Some(label);
        }
    }
    if let Some(newest) = &restored.newest {
        documents.mark_restored(newest);
    }
    restored
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use yrs::{Text, Transact};

    use super::*;
    use crate::{
        clock::ManualClock,
        document::{CONTENT, Registry},
        save::{Listeners, Saver},
    };

    fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if condition() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        condition()
    }

    /// 待ち・書き込みのスレッドが知らせを扱う間だけ、実時間で少し待つ（起きないことを確かめる）。
    fn settle() {
        std::thread::sleep(Duration::from_millis(50));
    }

    fn backup(path: &str, updated_at: &str) -> Backup {
        Backup {
            version: VERSION,
            path: path.to_owned(),
            content: "一\n二\n三".to_owned(),
            last_written: "一\n二\n".to_owned(),
            line_ending: BackupLineEnding::Lf,
            bom: false,
            encoding: Some("UTF-8".to_owned()),
            updated_at: updated_at.to_owned(),
        }
    }

    fn append(document: &Document, chunk: &str) {
        let state = document.lock();
        let text = state.doc().get_or_insert_text(CONTENT);
        let len = text.len(&state.doc().transact());
        text.insert(&mut state.doc().transact_mut(), len, chunk);
    }

    fn remove_last(document: &Document, len: u32) {
        let state = document.lock();
        let text = state.doc().get_or_insert_text(CONTENT);
        let end = text.len(&state.doc().transact());
        text.remove_range(&mut state.doc().transact_mut(), end - len, len);
    }

    /// 一時フォルダの `a.md`（`一\n二\n`）を開き、控えを書く保存を始める。
    struct Fixture {
        _dir: tempfile::TempDir,
        path: PathBuf,
        recovery: RecoveryDir,
        clock: ManualClock,
        backups: Backups,
        document: Arc<Document>,
        saver: Saver,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path()).unwrap();
            let path = root.join("a.md");
            fs::write(&path, "一\n二\n").unwrap();
            let recovery = RecoveryDir::in_data_dir(&root.join("data"));
            let clock = ManualClock::at("2026-11-29T10:00:00+09:00");
            let backups = Backups::start(recovery.clone(), Arc::new(clock.clone())).unwrap();
            let (document, _) = Registry::new().open(&path).unwrap();
            let saver = Saver::start_backed(
                Arc::clone(&document),
                Listeners::default(),
                false,
                Some(&backups),
            );
            Self {
                _dir: dir,
                path,
                recovery,
                clock,
                backups,
                document,
                saver,
            }
        }

        fn file(&self) -> PathBuf {
            self.recovery.file_for(&self.path).unwrap()
        }

        fn written(&self) -> Option<Backup> {
            read_backup(&self.file()).ok()
        }
    }

    #[test]
    fn 控えのファイル名はパスの_sha_256_の小文字の_16_進数() {
        assert_eq!(
            file_name_for(Path::new("/Users/u/a.md")).unwrap(),
            format!(
                "{}.json",
                Sha256::digest(b"/Users/u/a.md")
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            )
        );
        assert_eq!(
            file_name_for(Path::new("")).unwrap(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855.json"
        );
    }

    #[test]
    fn 控えは一時ファイルから置き換えて書き_権限は_0600_と_0700() {
        let dir = tempfile::tempdir().unwrap();
        let recovery = RecoveryDir::in_data_dir(&dir.path().join("data"));
        let written = backup("/Users/u/a.md", "2026-11-29T10:05:00+09:00");
        recovery.write(&written).unwrap();

        let file = recovery.file_for(Path::new("/Users/u/a.md")).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "version": 1,
                "path": "/Users/u/a.md",
                "content": "一\n二\n三",
                "lastWritten": "一\n二\n",
                "lineEnding": "lf",
                "bom": false,
                "encoding": "UTF-8",
                "updatedAt": "2026-11-29T10:05:00+09:00",
            })
        );
        let names: Vec<String> = fs::read_dir(recovery.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, [file_name_for(Path::new("/Users/u/a.md")).unwrap()]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&file), 0o600);
            assert_eq!(mode(recovery.path()), 0o700);
        }
        recovery.remove(Path::new("/Users/u/a.md")).unwrap();
        assert!(!file.exists());
        // ないものを消しても失敗しない。
        recovery.remove(Path::new("/Users/u/a.md")).unwrap();
    }

    #[test]
    fn フォルダの代わりにファイルがあれば書けない() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(DIR_NAME), "").unwrap();
        let recovery = RecoveryDir::in_data_dir(dir.path());
        assert!(
            recovery
                .write(&backup("/Users/u/a.md", "2026-11-29T10:05:00+09:00"))
                .is_err()
        );
        assert!(recovery.scan().is_empty());
    }

    #[test]
    fn 読めない控えと一時ファイルは消し_読める控えを新しい順に返す() {
        let dir = tempfile::tempdir().unwrap();
        let recovery = RecoveryDir::new(dir.path());
        recovery
            .write(&backup("/Users/u/old.md", "2026-11-29T10:00:00+09:00"))
            .unwrap();
        recovery
            .write(&backup("/Users/u/new.txt", "2026-11-29T10:00:00+08:00"))
            .unwrap();
        let broken = dir.path().join("broken.json");
        fs::write(&broken, "{").unwrap();
        let mut v2 =
            serde_json::to_value(backup("/Users/u/v2.md", "2026-11-29T10:00:00+09:00")).unwrap();
        v2["version"] = 2.into();
        let v2_file = dir.path().join("v2.json");
        fs::write(&v2_file, v2.to_string()).unwrap();
        recovery
            .write(&backup("/Users/u/Makefile", "2026-11-29T09:00:00+09:00"))
            .unwrap();
        // encoding のない控えは UTF-8 として読み、名前の一覧にない encoding の控えは読めない。
        let mut old_format =
            serde_json::to_value(backup("/Users/u/sjis.txt", "2026-11-29T08:00:00+09:00")).unwrap();
        old_format.as_object_mut().unwrap().remove("encoding");
        fs::write(dir.path().join("old.json"), old_format.to_string()).unwrap();
        let mut unknown =
            serde_json::to_value(backup("/Users/u/x.txt", "2026-11-29T10:00:00+09:00")).unwrap();
        unknown["encoding"] = "sjis".into();
        let unknown_file = dir.path().join("unknown.json");
        fs::write(&unknown_file, unknown.to_string()).unwrap();
        let missing_field = dir.path().join("missing.json");
        fs::write(&missing_field, r#"{"version":1,"path":"/Users/u/m.md"}"#).unwrap();
        let temp = dir.path().join(".x.json.tmp");
        fs::write(&temp, "{").unwrap();
        let unrelated = dir.path().join("notes");
        fs::write(&unrelated, "").unwrap();

        let found = recovery.scan();
        let paths: Vec<&str> = found.iter().map(|b| b.path.as_str()).collect();
        // +08:00 の 10 時は +09:00 の 11 時。
        // 拡張子のない path の控えも読める。
        assert_eq!(
            paths,
            [
                "/Users/u/new.txt",
                "/Users/u/old.md",
                "/Users/u/Makefile",
                "/Users/u/sjis.txt"
            ]
        );
        assert_eq!(found[3].encoding, None);
        assert_eq!(found[3].charset(), Charset::UTF_8);
        for gone in [&broken, &v2_file, &unknown_file, &missing_field, &temp] {
            assert!(!gone.exists(), "{}", gone.display());
        }
        assert!(unrelated.exists());

        recovery.discard_all().unwrap();
        assert!(recovery.scan().is_empty());
        assert!(unrelated.exists());
    }

    #[test]
    fn ダイアログの本文はファイル名を_10_個まで出し_それより多ければ_ほか_k_個() {
        let one = prompt(&[backup("/Users/u/a.md", "2026-11-29T10:00:00+09:00")]);
        assert_eq!(one.title, "保存されずに終わった変更があります");
        assert_eq!(
            one.body,
            "前回、with-editor が正しく終了しなかったため、次の 1 個の文書の変更が保存されていません。\n\na.md"
        );
        assert_eq!((one.restore, one.discard), ("復元", "破棄"));

        let twelve: Vec<Backup> = (1..=12)
            .map(|i| backup(&format!("/Users/u/{i}.md"), "2026-11-29T10:00:00+09:00"))
            .collect();
        let body = prompt(&twelve).body;
        let lines: Vec<&str> = body.lines().collect();
        assert!(lines[0].contains("次の 12 個の文書"));
        assert_eq!(lines[1], "");
        assert_eq!(
            &lines[2..12],
            [
                "1.md", "2.md", "3.md", "4.md", "5.md", "6.md", "7.md", "8.md", "9.md", "10.md"
            ]
        );
        assert_eq!(lines[12], "ほか 2 個");
        assert_eq!(lines.len(), 13);
        let ten = prompt(&twelve[..10]).body;
        assert!(!ten.contains("ほか"));
    }

    #[test]
    fn 最後の変更から_1_秒たったら書き_その前に変わったら待ち直す() {
        let f = Fixture::new();
        append(&f.document, "三");
        f.clock.advance(Duration::from_millis(500));
        append(&f.document, "四");
        f.clock.advance(Duration::from_millis(900));
        settle();
        assert!(
            f.written().is_none(),
            "最後に打ってから 1 秒たつ前は書かない"
        );

        f.clock.advance(Duration::from_millis(100));
        assert!(wait_until(|| f.written().is_some()));
        let written = f.written().unwrap();
        assert_eq!(written.content, "一\n二\n三四");
        assert_eq!(written.last_written, "一\n二\n");
        assert_eq!(written.path, f.path.to_str().unwrap());
        assert_eq!(written.updated_at, "2026-11-29T10:00:01+09:00");
        assert_eq!(fs::read_to_string(&f.path).unwrap(), "一\n二\n");
    }

    #[test]
    fn 保存したら消し_待ちが残っていても書かない() {
        let f = Fixture::new();
        append(&f.document, "三");
        f.clock.advance(DELAY);
        assert!(wait_until(|| f.written().is_some()));

        f.saver.save().unwrap();
        assert!(wait_until(|| !f.file().exists()));

        append(&f.document, "四");
        f.saver.save().unwrap();
        f.clock.advance(DELAY * 2);
        settle();
        assert!(!f.file().exists());
    }

    #[test]
    fn 取り消して最後に書いた内容に戻ったら消す() {
        let f = Fixture::new();
        append(&f.document, "三");
        f.clock.advance(DELAY);
        assert!(wait_until(|| f.written().is_some()));

        remove_last(&f.document, 1);
        assert!(wait_until(|| !f.file().exists()));
        f.clock.advance(DELAY);
        settle();
        assert!(!f.file().exists());
    }

    #[test]
    fn 閉じたら消し_そのあとは書かない() {
        let f = Fixture::new();
        append(&f.document, "三");
        f.saver.stop();
        f.clock.advance(DELAY * 2);
        settle();
        assert!(!f.file().exists());

        let g = Fixture::new();
        append(&g.document, "三");
        g.clock.advance(DELAY);
        assert!(wait_until(|| g.written().is_some()));
        drop(g.saver);
        assert!(wait_until(|| !g
            .recovery
            .file_for(&g.path)
            .unwrap()
            .exists()));
    }

    #[test]
    fn 正しい終了で開いた文書の控えを消し_それ以後は書かない() {
        let f = Fixture::new();
        // この起動で開いていない文書の控えは残す。
        let other = backup("/Users/u/kept.md", "2026-11-29T09:00:00+09:00");
        f.recovery.write(&other).unwrap();
        append(&f.document, "三");
        f.clock.advance(DELAY);
        assert!(wait_until(|| f.written().is_some()));

        append(&f.document, "四");
        f.backups.finish();
        assert!(!f.file().exists());
        f.clock.advance(DELAY);
        settle();
        assert!(!f.file().exists());
        assert_eq!(f.recovery.scan(), [other]);
        f.backups.finish();
    }

    #[test]
    fn 書けなくても編集と保存を続けられ_書けるようになったら次の変更で書く() {
        let f = Fixture::new();
        fs::create_dir_all(f.recovery.path().parent().unwrap()).unwrap();
        fs::write(f.recovery.path(), "").unwrap();
        append(&f.document, "三");
        f.clock.advance(DELAY);
        settle();
        assert!(f.saver.status().dirty);
        assert_eq!(f.saver.status().error, None);

        fs::remove_file(f.recovery.path()).unwrap();
        append(&f.document, "四");
        f.clock.advance(DELAY);
        assert!(wait_until(|| f.written().is_some()));
        f.saver.save().unwrap();
        assert_eq!(fs::read_to_string(&f.path).unwrap(), "一\n二\n三四");
    }
}
