//! 保存と、アプリの外での変更の取り込み（`docs/spec/files.md` の「改行コード」「保存」「外部の変更」
//! 「ファイルがなくなったとき」）。
//!
//! ファイルに書くのは人間が保存したとき（メニューの「保存」・閉じる・終了の確かめの「保存」「すべて保存」・帯の
//! 「元の場所に保存」「別の場所に保存」）だけで、呼んだスレッドで書く（[`Saver::save`]・[`Saver::write_for_close`]・
//! [`Saver::save_as`]）。人間の編集・エージェントの編集・外部の変更の取り込み・時間の経過では書かない
//! （`docs/adr/2026-11-29-explicit-save-only.md`）。
//!
//! 未保存は、文書の本文（LF）と「最後に書いた内容」を比べて決める。正本が変わるたびに比べ直し、取り消しなどで
//! 同じに戻れば未保存でなくなる。同期が途切れて画面にまだ送れていない変更がある間（[`Saver::set_unsent`]）も
//! 未保存の印を出す。
//!
//! 書くときは、書き込みの権限を先に確かめ、同じフォルダの一時ファイル（[`temp_path`]）に元のファイルの権限を写して
//! 書き、ディスクに書き切ってから置き換える（[`write_file`]）。未保存か・書けなかった理由・ファイルがないか・
//! UTF-8 でない内容に変わったか（[`SaveStatus`]）が変わったら、作るときに渡した関数で知らせる。
//!
//! ファイルは `crate::watch` で監視し、変化を知ったら読んで確かめる（[`Saver::check_file`]）。読むのも書き込みと
//! 同じく 1 つずつにし、自分が書いている途中の内容を外部の変更と取り違えない。外部の変更を取り込んだら、作るときに
//! 渡した関数で知らせる。
//!
//! ロックは「書き込み → 文書（`Document::lock`）→ 保存の状態」の順にだけ取る。正本の変更の通知は文書の
//! ロックの中で届くので、そこでは文書のロックを取らず、通知のトランザクションから本文を読む。

use std::{
    fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

use serde::Serialize;
use yrs::{GetString, TextRef};

use crate::{
    document::{CONTENT, Document, LineEnding, decode},
    watch::{self, FileWatcher},
};

/// 未保存の印。題名のファイル名の後ろに付ける。
pub const DIRTY_MARK: &str = "●";

/// ファイルがなくなったときの帯の文言と、そのまま閉じるときのダイアログの本文。
pub const MISSING_MESSAGE: &str = "ファイルが見つかりません";

/// アプリの外で UTF-8 でない内容に変わったときの帯の文言。
pub const NOT_UTF8_MESSAGE: &str =
    "アプリの外で UTF-8 でない内容に変わったため、取り込みませんでした";

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

/// 文書のウィンドウの題名。未保存のときはファイル名の後ろに [`DIRTY_MARK`] を付ける（例 `a.md ●`）。
pub fn window_title(name: &str, dirty: bool) -> String {
    if dirty {
        format!("{name} {DIRTY_MARK}")
    } else {
        name.to_owned()
    }
}

/// 書く内容。文書の本文（改行は LF）に、ファイルの改行コードと BOM を当てる。
pub fn encode(content: &str, line_ending: LineEnding, bom: bool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(content.len() + UTF8_BOM.len());
    if bom {
        bytes.extend_from_slice(UTF8_BOM);
    }
    match line_ending {
        LineEnding::Lf => bytes.extend_from_slice(content.as_bytes()),
        LineEnding::CrLf => bytes.extend_from_slice(content.replace('\n', "\r\n").as_bytes()),
    }
    bytes
}

/// `path` を置き換えるために書く一時ファイル（同じフォルダの `.{ファイル名}.with-editor.tmp`）。
pub fn temp_path(path: &Path) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or(path.as_os_str()));
    name.push(".with-editor.tmp");
    path.with_file_name(name)
}

/// `path` に `bytes` を書く。書き込みの権限を先に確かめ（ないときは書かずに権限のエラー。読み取り専用のファイルを
/// 置き換えで書き換えない）、同じフォルダの一時ファイルに元のファイルの権限を写して書き、ディスクに書き切ってから
/// 置き換える。書けなかったときは一時ファイルを消す。ファイルがなければ作らない。
pub fn write_file(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    write(path, bytes, false)
}

/// [`write_file`] と同じに書く。ただしファイルがなければ作る（「元の場所に保存」「別の場所に保存」）。
pub fn create_file(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    write(path, bytes, true)
}

fn write(path: &Path, bytes: &[u8], create: bool) -> Result<(), SaveError> {
    let permissions = match fs::metadata(path) {
        Ok(metadata) => {
            // 開くだけで書かない。書き込みの権限がなければここで失敗する。
            fs::OpenOptions::new()
                .write(true)
                .open(path)
                .map_err(SaveError::from)?;
            Some(metadata.permissions())
        }
        Err(e) if create && e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(SaveError::from(e)),
    };
    let temp = temp_path(path);
    let written = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temp)?;
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&temp);
        return Err(SaveError::from(e));
    }
    Ok(())
}

/// 書けなかった理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveError {
    kind: io::ErrorKind,
    reason: String,
    /// ファイルがなくなったため書かなかった（[`MISSING_MESSAGE`]）。
    missing: bool,
}

impl From<io::Error> for SaveError {
    fn from(error: io::Error) -> Self {
        let kind = error.kind();
        let reason = match kind {
            io::ErrorKind::PermissionDenied => "書き込みの権限がありません".to_owned(),
            io::ErrorKind::StorageFull => "ディスクの空きがありません".to_owned(),
            _ => error.to_string(),
        };
        Self {
            kind,
            reason,
            missing: false,
        }
    }
}

impl SaveError {
    /// ファイルがなくなったため書かなかったこと。
    pub fn missing() -> Self {
        Self {
            kind: io::ErrorKind::NotFound,
            reason: MISSING_MESSAGE.to_owned(),
            missing: true,
        }
    }

    /// ファイルがなくなったため書かなかったか。
    pub fn is_missing(&self) -> bool {
        self.missing
    }

    /// 理由（帯とダイアログの `{理由}`）。
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// OS のエラーの種類。
    pub fn kind(&self) -> io::ErrorKind {
        self.kind
    }

    /// 帯の文言とダイアログの本文（`保存できません: {理由}`。ファイルがなくなったときは [`MISSING_MESSAGE`]）。
    pub fn message(&self) -> String {
        if self.missing {
            MISSING_MESSAGE.to_owned()
        } else {
            format!("保存できません: {}", self.reason)
        }
    }
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for SaveError {}

/// 文書の保存の状態。ウィンドウの題名・タブの未保存の印と、帯の欄の帯に出す。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveStatus {
    /// 未保存（本文が最後に書いた内容と違う。同期が途切れて画面にまだ送れていない変更があるときも）。
    pub dirty: bool,
    /// 最後に書けなかったときの帯の文言（`保存できません: {理由}`）。書けたら `None`。
    pub error: Option<String>,
    /// ファイルがなくなった（[`MISSING_MESSAGE`] の帯を出す）。
    pub missing: bool,
    /// アプリの外で UTF-8 でない内容に変わった（[`NOT_UTF8_MESSAGE`] の帯を出す）。
    pub not_utf8: bool,
}

/// 保存の状態が変わったことを受け取る。
pub type StatusListener = Arc<dyn Fn(&SaveStatus) + Send + Sync>;

/// 外部の変更を取り込んだことを受け取る。
pub type ImportListener = Arc<dyn Fn() + Send + Sync>;

/// 保存の知らせを受け取る関数。
#[derive(Clone, Default)]
pub struct Listeners {
    pub status: Option<StatusListener>,
    pub imported: Option<ImportListener>,
}

/// ファイルを読んで確かめた結果（[`Saver::check_file`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checked {
    /// 最後に書いた内容と同じ（自分が書いたことによる変化を含む）。
    Unchanged,
    /// 外部の変更を取り込んだ。
    Imported,
    /// UTF-8 として正しくない内容に変わっていたので取り込まなかった。
    NotUtf8,
    /// ファイルがない。
    Missing,
    /// 読めなかった（権限がない、など）。何も変えない。
    Unreadable,
}

/// 1 つの文書の保存。捨てると（[`Saver::stop`]）、それ以後は書かず、監視もやめる。
pub struct Saver {
    shared: Arc<Shared>,
    observer: String,
    watcher: Mutex<Option<FileWatcher>>,
}

struct Shared {
    document: Arc<Document>,
    state: Mutex<State>,
    /// 書き込みと、ファイルを読んで確かめることを 1 つずつにする。
    writing: Mutex<()>,
    /// 最後に知らせた状態。知らせる順と状態の順を合わせるため、このロックの中で今の状態を読んで知らせる。
    published: Mutex<SaveStatus>,
    listeners: Listeners,
}

#[derive(Debug)]
struct State {
    /// 最後に書いた内容（文書の `last_written` の写し）。正本の変更の通知は文書のロックの中で届くので、そこで
    /// 比べられるよう、ここにも持つ。
    written: String,
    /// 本文が `written` と違う。
    changed: bool,
    /// 同期が途切れて、画面にまだ正本へ送れていない変更がある。
    unsent: bool,
    error: Option<SaveError>,
    /// ファイルがなくなった。
    missing: bool,
    /// アプリの外で UTF-8 でない内容に変わった。
    not_utf8: bool,
    stopped: bool,
}

impl State {
    fn status(&self) -> SaveStatus {
        SaveStatus {
            dirty: self.changed || self.unsent,
            error: self.error.as_ref().map(SaveError::message),
            missing: self.missing,
            not_utf8: self.not_utf8,
        }
    }
}

impl fmt::Debug for Saver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Saver")
            .field("document", &self.shared.document.path())
            .field("state", &*self.shared.state())
            .finish_non_exhaustive()
    }
}

/// 正本の変更を受け取る観測の名前を、保存ごとに違うものにする。
static NEXT_OBSERVER: AtomicU64 = AtomicU64::new(1);

impl Saver {
    /// `document` の保存の状態の追跡とファイルの監視を始める。状態が変わったら・外部の変更を取り込んだら
    /// `listeners` で知らせる。
    pub fn start(document: Arc<Document>, listeners: Listeners) -> Self {
        let observer = format!("save:{}", NEXT_OBSERVER.fetch_add(1, Ordering::Relaxed));
        let shared = {
            let state = document.lock();
            let written = state.last_written().to_owned();
            let changed = state.content() != written;
            let text: TextRef = state.doc().get_or_insert_text(CONTENT);
            let shared = Arc::new(Shared {
                document: Arc::clone(&document),
                state: Mutex::new(State {
                    written,
                    changed,
                    unsent: false,
                    error: None,
                    missing: false,
                    not_utf8: false,
                    stopped: false,
                }),
                writing: Mutex::new(()),
                published: Mutex::new(SaveStatus {
                    dirty: changed,
                    ..SaveStatus::default()
                }),
                listeners,
            });
            // 観測の関数が保存を持ち続けないよう、弱い参照にする。
            let weak: Weak<Shared> = Arc::downgrade(&shared);
            state
                .doc()
                .observe_update_v1(observer.as_str(), move |txn, _| {
                    if let Some(shared) = weak.upgrade() {
                        shared.changed(&text.get_string(txn));
                    }
                })
                .expect("文書のロックの中では、ほかのトランザクションはない");
            shared
        };
        let watcher = {
            let weak: Weak<Shared> = Arc::downgrade(&shared);
            FileWatcher::start(&shared.document.path(), watch::DEBOUNCE, move || {
                if let Some(shared) = weak.upgrade() {
                    shared.check_file();
                }
            })
            .map_err(|e| {
                eprintln!(
                    "{} の監視を始められない: {e}",
                    shared.document.path().display()
                );
            })
            .ok()
        };
        Self {
            shared,
            observer,
            watcher: Mutex::new(watcher),
        }
    }

    /// 保存する文書。
    pub fn document(&self) -> &Arc<Document> {
        &self.shared.document
    }

    /// 今の保存の状態。
    pub fn status(&self) -> SaveStatus {
        self.shared.state().status()
    }

    /// 今の内容を書く（メニューの「保存」・帯の「元の場所に保存」）。変更がないときも書き、ファイルがなくなっていれば
    /// 作る。
    pub fn save(&self) -> Result<(), SaveError> {
        self.shared.save(Mode::Create)
    }

    /// 今の内容を書く（閉じる・終了の確かめの「保存」「すべて保存」）。ファイルがなくなっていれば、作らずに
    /// [`SaveError::missing`] を返す。
    pub fn write_for_close(&self) -> Result<(), SaveError> {
        if self.status().missing {
            return Err(SaveError::missing());
        }
        self.shared.save(Mode::Existing)
    }

    /// 今の内容を `path`（シンボリックリンクを解決したパス）に書き、文書をそのパスの文書にする（帯の「別の場所に保存」）。
    /// ウィンドウの題名・監視の先が変わり、帯を消す。書けなかったときはパスを変えない。
    pub fn save_as(&self, path: &Path) -> Result<(), SaveError> {
        self.shared.save_as(path)?;
        if let Some(watcher) = &*self.watcher.lock().unwrap_or_else(|e| e.into_inner()) {
            watcher.set_path(&self.shared.document.path());
        }
        Ok(())
    }

    /// ファイルを読み、最後に書いた内容と比べる。違えば外部の変更として取り込む（ファイルの監視から呼ぶ）。
    pub fn check_file(&self) -> Checked {
        self.shared.check_file()
    }

    /// 画面にまだ正本へ送れていない変更があるか（同期が途切れている間）を受け取る。ある間は未保存の印を出す。
    pub fn set_unsent(&self, unsent: bool) {
        self.shared.state().unsent = unsent;
        self.shared.publish(false);
    }

    /// 保存の状態の追跡とファイルの監視をやめる。それ以後は書かない（書いている途中なら書き終わるのを待つ）。
    /// 何度呼んでもよい。
    pub fn stop(&self) {
        {
            let _writing = self.shared.writing();
            let mut state = self.shared.state();
            if state.stopped {
                return;
            }
            state.stopped = true;
        }
        drop(
            self.watcher
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(),
        );
        let state = self.shared.document.lock();
        let _ = state.doc().unobserve_update_v1(self.observer.as_str());
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 書くときに、ファイルがなければ作るか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// 閉じる・終了の確かめ。ファイルがなければ作らず、なくなったことにする。
    Existing,
    /// 「保存」・「元の場所に保存」。ファイルがなければ作る。
    Create,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn writing(&self) -> MutexGuard<'_, ()> {
        self.writing.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 正本が変わって本文が `content` になった（文書のロックの中から呼ばれる）。
    fn changed(&self, content: &str) {
        {
            let mut state = self.state();
            state.changed = content != state.written;
        }
        self.publish(false);
    }

    /// 今の状態が最後に知らせたものと違えば（`force` なら同じでも）知らせる。
    fn publish(&self, force: bool) {
        let mut published = self.published.lock().unwrap_or_else(|e| e.into_inner());
        let status = self.state().status();
        if force || *published != status {
            *published = status.clone();
            if let Some(listener) = &self.listeners.status {
                listener(&status);
            }
        }
    }

    /// 今の内容と、書くバイト列。
    fn snapshot(&self) -> (String, Vec<u8>) {
        let document = self.document.lock();
        let content = document.content();
        let bytes = encode(&content, document.line_ending(), document.bom());
        (content, bytes)
    }

    /// 書こうとした結果を状態に入れる。書けたら `content` を最後に書いた内容にし、帯（書けなかった・なくなった・
    /// UTF-8 でない）を消す。`moved` は書けたときに文書のパスを変える先。
    fn record(&self, content: String, result: &Result<(), SaveError>, moved: Option<PathBuf>) {
        match result {
            Ok(()) => {
                // 書いている間に変わった分は未保存のまま残すよう、文書のロックの中で今の本文と比べ直す。
                let mut document = self.document.lock();
                if let Some(path) = moved {
                    self.document.set_path(path);
                }
                let current = document.content();
                document.set_last_written(content.clone());
                let mut state = self.state();
                state.changed = current != content;
                state.written = content;
                state.error = None;
                state.missing = false;
                state.not_utf8 = false;
            }
            Err(e) if e.is_missing() => {
                let mut state = self.state();
                if !state.missing {
                    state.error = None;
                }
                state.missing = true;
            }
            Err(e) => self.state().error = Some(e.clone()),
        }
    }

    /// 今の内容を書く。
    fn save(&self, mode: Mode) -> Result<(), SaveError> {
        let _writing = self.writing();
        if self.state().stopped {
            return Ok(());
        }
        let (content, bytes) = self.snapshot();
        let path = self.document.path();
        let result = match mode {
            Mode::Existing => write_file(&path, &bytes).map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    SaveError::missing()
                } else {
                    e
                }
            }),
            Mode::Create => create_file(&path, &bytes),
        };
        self.record(content, &result, None);
        self.publish(false);
        result
    }

    /// 今の内容を `path` に書き、書けたら文書のパスを変える。
    fn save_as(&self, path: &Path) -> Result<(), SaveError> {
        let _writing = self.writing();
        if self.state().stopped {
            return Ok(());
        }
        let (content, bytes) = self.snapshot();
        let result = create_file(path, &bytes);
        let moved = result.is_ok().then(|| crate::document::resolve(path));
        self.record(content, &result, moved);
        // 題名（ファイル名）が変わるので、状態が同じでも知らせる。
        self.publish(result.is_ok());
        result
    }

    /// ファイルを読んで確かめる。
    fn check_file(&self) -> Checked {
        let _writing = self.writing();
        if self.state().stopped {
            return Checked::Unchanged;
        }
        let path = self.document.path();
        let checked = match fs::read(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut state = self.state();
                if !state.missing {
                    state.error = None;
                }
                state.missing = true;
                Checked::Missing
            }
            Err(e) => {
                eprintln!("{} を読めない: {e}", path.display());
                Checked::Unreadable
            }
            Ok(bytes) => match decode(bytes) {
                None => {
                    // 外で書かれた内容を、人間が保存するまで上書きしない。最後に書いた内容も変えない。
                    let mut state = self.state();
                    state.missing = false;
                    state.not_utf8 = true;
                    Checked::NotUtf8
                }
                Some((theirs, _, _)) => {
                    // 文書のロックの中で取り込み、最後に書いた内容と未保存かをそろえる。取り込みの変更の通知
                    // （`changed`）も、このロックの中で届く。
                    let mut document = self.document.lock();
                    // 取り込みの通知で比べる相手を先に読んだ内容にし、途中の状態（未保存）を知らせない。
                    self.state().written = theirs.clone();
                    let imported = document.import_external(&theirs);
                    let written = document.last_written().to_owned();
                    let changed = document.content() != written;
                    let mut state = self.state();
                    state.written = written;
                    state.changed = changed;
                    state.missing = false;
                    state.not_utf8 = false;
                    if imported {
                        Checked::Imported
                    } else {
                        Checked::Unchanged
                    }
                }
            },
        };
        self.publish(false);
        if checked == Checked::Imported
            && let Some(imported) = &self.listeners.imported
        {
            imported();
        }
        checked
    }
}
#[cfg(test)]
mod tests {
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    use yrs::{Text, Transact};

    use super::*;
    use crate::document::Registry;

    fn open(bytes: &[u8]) -> (tempfile::TempDir, PathBuf, Arc<Document>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, bytes).unwrap();
        let (document, _) = Registry::new().open(&path).unwrap();
        (dir, path, document)
    }

    fn append(document: &Document, chunk: &str) {
        let state = document.lock();
        let text = state.doc().get_or_insert_text(CONTENT);
        let len = text.len(&state.doc().transact());
        text.insert(&mut state.doc().transact_mut(), len, chunk);
    }

    fn status_only(listener: StatusListener) -> Listeners {
        Listeners {
            status: Some(listener),
            imported: None,
        }
    }

    fn statuses() -> (StatusListener, mpsc::Receiver<SaveStatus>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let listener: StatusListener = Arc::new(move |status: &SaveStatus| {
            let _ = tx.lock().unwrap().send(status.clone());
        });
        (listener, rx)
    }

    fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if condition() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        condition()
    }

    #[cfg(unix)]
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    /// 権限を外しても書けてしまう（root で動いている）か。
    #[cfg(unix)]
    fn writable_anyway(path: &Path) -> bool {
        fs::OpenOptions::new().write(true).open(path).is_ok()
    }

    #[test]
    fn 題名は未保存のときだけファイル名の後ろに印を付ける() {
        assert_eq!(window_title("a.md", true), "a.md ●");
        assert_eq!(window_title("a.md", false), "a.md");
    }

    #[test]
    fn 書く内容に改行コードと_bom_を当てる() {
        assert_eq!(encode("a\nb\n", LineEnding::Lf, false), b"a\nb\n");
        assert_eq!(encode("a\nb\n", LineEnding::CrLf, false), b"a\r\nb\r\n");
        assert_eq!(encode("a\n", LineEnding::Lf, true), b"\xEF\xBB\xBFa\n");
        assert_eq!(encode("", LineEnding::CrLf, true), b"\xEF\xBB\xBF");
    }

    #[test]
    fn 一時ファイルは同じフォルダのドットで始まる名前() {
        assert_eq!(
            temp_path(Path::new("/d/a.md")),
            Path::new("/d/.a.md.with-editor.tmp")
        );
    }

    #[test]
    fn 理由の文言() {
        let denied = SaveError::from(io::Error::from(io::ErrorKind::PermissionDenied));
        assert_eq!(
            denied.message(),
            "保存できません: 書き込みの権限がありません"
        );
        let full = SaveError::from(io::Error::from(io::ErrorKind::StorageFull));
        assert_eq!(full.reason(), "ディスクの空きがありません");
        let other = io::Error::other("ほかの理由");
        assert_eq!(SaveError::from(other).reason(), "ほかの理由");
    }

    #[test]
    fn write_file_は置き換えて一時ファイルを残さない() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, "古い").unwrap();

        write_file(&path, "新しい".as_bytes()).unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "新しい");
        assert!(!temp_path(&path).exists());
    }

    #[test]
    fn write_file_はないファイルを作らない() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("none.md");

        let error = write_file(&path, b"x").unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(!path.exists());
        assert!(!temp_path(&path).exists());
    }

    #[cfg(unix)]
    #[test]
    fn write_file_は権限を写す() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, "古い").unwrap();
        set_mode(&path, 0o640);

        write_file(&path, b"new").unwrap();

        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    #[cfg(unix)]
    #[test]
    fn write_file_は書き込みの権限がなければ書かない() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, "古い").unwrap();
        set_mode(&path, 0o444);
        if writable_anyway(&path) {
            eprintln!("root で動いているので飛ばす");
            return;
        }

        let error = write_file(&path, b"new").unwrap_err();

        assert_eq!(error.reason(), "書き込みの権限がありません");
        assert_eq!(fs::read_to_string(&path).unwrap(), "古い");
        assert!(!temp_path(&path).exists());
    }

    #[cfg(unix)]
    #[test]
    fn write_file_はフォルダに書けなければ一時ファイルを残さない() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, "古い").unwrap();
        set_mode(dir.path(), 0o555);
        if fs::write(dir.path().join("probe"), "").is_ok() {
            set_mode(dir.path(), 0o755);
            eprintln!("root で動いているので飛ばす");
            return;
        }

        let error = write_file(&path, b"new").unwrap_err();
        set_mode(dir.path(), 0o755);

        assert_eq!(error.reason(), "書き込みの権限がありません");
        assert_eq!(fs::read_to_string(&path).unwrap(), "古い");
        assert!(!temp_path(&path).exists());
    }

    fn remove_last_char(document: &Document) {
        let state = document.lock();
        let text = state.doc().get_or_insert_text(CONTENT);
        let len = text.len(&state.doc().transact());
        text.remove_range(&mut state.doc().transact_mut(), len - 1, 1);
    }

    /// 更新日時を古くする。
    fn make_old(path: &Path) -> std::time::SystemTime {
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(old)
            .unwrap();
        old
    }

    fn dirty() -> SaveStatus {
        SaveStatus {
            dirty: true,
            ..SaveStatus::default()
        }
    }

    #[test]
    fn 編集しても書かず_未保存になり_保存で書いて印を消す() {
        let (_dir, path, document) = open(b"a");
        let (listener, rx) = statuses();
        let saver = Saver::start(Arc::clone(&document), status_only(listener));

        append(&document, "b");
        std::thread::sleep(Duration::from_millis(300));

        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
        assert_eq!(saver.status(), dirty());
        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "ab");
        assert_eq!(saver.status(), SaveStatus::default());
        assert_eq!(document.lock().last_written(), "ab");
        let got: Vec<_> = rx.try_iter().collect();
        assert_eq!(got, [dirty(), SaveStatus::default()]);
    }

    #[test]
    fn 取り消して最後に書いた内容に戻ったら未保存でなくなる() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        let old = make_old(&path);

        append(&document, "x");
        assert!(saver.status().dirty);
        remove_last_char(&document);

        assert!(!saver.status().dirty);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), old);
    }

    #[test]
    fn 開いたときの内容が空でも比べる() {
        let (_dir, _path, document) = open(b"");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());

        append(&document, "1\n2\n");

        assert!(saver.status().dirty);
    }

    #[test]
    fn crlf_と_bom_のファイルはそのまま戻して書く() {
        let (_dir, path, document) = open(b"\xEF\xBB\xBFa\r\nb\r\n");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());

        append(&document, "c\n");
        saver.save().unwrap();

        assert_eq!(fs::read(&path).unwrap(), b"\xEF\xBB\xBFa\r\nb\r\nc\r\n");
    }

    #[test]
    fn save_は変更がなくても書く() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        let old = make_old(&path);

        saver.save().unwrap();

        assert!(fs::metadata(&path).unwrap().modified().unwrap() > old);
        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
    }

    #[test]
    fn 同期が途切れて送れていない変更がある間は未保存にする() {
        let (_dir, _path, document) = open(b"a");
        let (listener, rx) = statuses();
        let saver = Saver::start(Arc::clone(&document), status_only(listener));

        saver.set_unsent(true);
        assert!(saver.status().dirty);
        saver.set_unsent(false);

        assert!(!saver.status().dirty);
        let got: Vec<_> = rx.try_iter().collect();
        assert_eq!(got, [dirty(), SaveStatus::default()]);
    }

    #[cfg(unix)]
    #[test]
    fn 書けなかったら理由を知らせ_編集し直しても書かず_次の保存で書けたら消す() {
        let (_dir, path, document) = open(b"a");
        set_mode(&path, 0o444);
        if writable_anyway(&path) {
            eprintln!("root で動いているので飛ばす");
            return;
        }
        let saver = Saver::start(Arc::clone(&document), Listeners::default());

        append(&document, "b");
        assert_eq!(saver.status(), dirty(), "保存するまで帯は出ない");
        let error = saver.save().unwrap_err();
        let failed = SaveStatus {
            dirty: true,
            error: Some("保存できません: 書き込みの権限がありません".into()),
            ..SaveStatus::default()
        };
        assert_eq!(
            error.message(),
            "保存できません: 書き込みの権限がありません"
        );
        assert_eq!(saver.status(), failed);
        assert!(!temp_path(&path).exists());
        set_mode(&path, 0o644);
        append(&document, "c");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
        assert_eq!(saver.status(), failed);

        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "abc");
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn やめたあとは書かない() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());

        append(&document, "b");
        saver.stop();
        saver.stop();

        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
    }

    /// 取り込んだ回数を数える知らせの関数。
    fn counting_imports() -> (Listeners, Arc<AtomicU64>) {
        let count = Arc::new(AtomicU64::new(0));
        let counted = Arc::clone(&count);
        let listeners = Listeners {
            status: None,
            imported: Some(Arc::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            })),
        };
        (listeners, count)
    }

    /// 別のプログラムの書き方（同じフォルダの一時ファイルに書いて置き換える）で書く。
    fn replace_externally(path: &Path, content: &[u8]) {
        let temp = path.with_file_name("external.tmp");
        fs::write(&temp, content).unwrap();
        fs::rename(&temp, path).unwrap();
    }

    #[test]
    fn 置き換えで書き換えられたら監視で知って取り込み_未保存にしない() {
        let (_dir, path, document) = open("一\n二\n".as_bytes());
        let (imports_listeners, imports) = counting_imports();
        let (listener, rx) = statuses();
        let saver = Saver::start(
            Arc::clone(&document),
            Listeners {
                status: Some(listener),
                ..imports_listeners
            },
        );
        std::thread::sleep(Duration::from_millis(300));

        replace_externally(&path, "一\n変更済み\n".as_bytes());

        assert!(wait_until(|| document.content() == "一\n変更済み\n"));
        assert!(wait_until(|| imports.load(Ordering::SeqCst) == 1));
        assert_eq!(document.lock().last_written(), "一\n変更済み\n");
        assert!(document.lock().agent_edits().is_empty());
        assert_eq!(saver.status(), SaveStatus::default());
        assert_eq!(rx.try_iter().count(), 0, "途中で未保存の印を出さない");
    }

    #[test]
    fn 自分が書いた変化は取り込まない() {
        let (_dir, path, document) = open(b"a");
        let (listeners, imports) = counting_imports();
        let saver = Saver::start(Arc::clone(&document), listeners);

        append(&document, "b");
        saver.save().unwrap();
        std::thread::sleep(watch::DEBOUNCE * 3);

        assert_eq!(fs::read_to_string(&path).unwrap(), "ab");
        assert_eq!(saver.check_file(), Checked::Unchanged);
        assert_eq!(imports.load(Ordering::SeqCst), 0);
        assert_eq!(document.content(), "ab");
    }

    #[test]
    fn 保存していない変更と外部の変更の両方が残り_未保存のまま_保存でファイルにも入る() {
        let (_dir, path, document) = open("一\n二\n三\n".as_bytes());
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        append(&document, "四\n");

        fs::write(&path, "一\n二\n変更\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Imported);

        assert_eq!(document.content(), "一\n二\n変更\n四\n");
        assert!(saver.status().dirty);
        assert_eq!(fs::read_to_string(&path).unwrap(), "一\n二\n変更\n");
        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "一\n二\n変更\n四\n");
        assert!(!saver.status().dirty);
    }

    #[test]
    fn utf_8_でない内容は上書きせず_保存で書いて帯を消す() {
        let (_dir, path, document) = open("本文\n".as_bytes());
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        let sjis = b"\x93\xfa\x96\x7b\x8c\xea\n";
        fs::write(&path, sjis).unwrap();

        assert_eq!(saver.check_file(), Checked::NotUtf8);
        assert_eq!(
            saver.status(),
            SaveStatus {
                not_utf8: true,
                ..SaveStatus::default()
            },
            "最後に書いた内容は変えないので未保存でない"
        );
        append(&document, "!");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(fs::read(&path).unwrap(), sjis);

        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "本文\n!");
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn utf_8_でない内容から正しい内容に戻ったら帯を消す() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        fs::write(&path, b"\xff").unwrap();
        assert_eq!(saver.check_file(), Checked::NotUtf8);

        fs::write(&path, b"a").unwrap();

        assert_eq!(saver.check_file(), Checked::Unchanged);
        assert!(!saver.status().not_utf8);
    }

    #[test]
    fn なくなったら作らず_閉じるときはなくなったことを返す() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        fs::remove_file(&path).unwrap();

        assert_eq!(saver.check_file(), Checked::Missing);
        append(&document, "b");

        let status = saver.status();
        assert!(status.missing && status.dirty);
        assert_eq!(saver.write_for_close(), Err(SaveError::missing()));
        assert_eq!(SaveError::missing().message(), "ファイルが見つかりません");
        assert!(!path.exists());
    }

    #[test]
    fn 閉じるときの保存でなくなったと知ったときも作らない() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        drop(saver.watcher.lock().unwrap().take());
        fs::remove_file(&path).unwrap();
        append(&document, "b");

        assert_eq!(saver.write_for_close(), Err(SaveError::missing()));

        assert!(saver.status().missing);
        assert_eq!(saver.status().error, None);
        assert!(!path.exists());
    }

    #[test]
    fn 元の場所に保存で作り直す() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        fs::remove_file(&path).unwrap();
        saver.check_file();
        append(&document, "b");

        saver.save().unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "ab");
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn フォルダもなくなったら保存できない帯となくなった帯の両方を出す() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("x")).unwrap();
        let path = dir.path().join("x/a.md");
        fs::write(&path, "a").unwrap();
        let (document, _) = Registry::new().open(&path).unwrap();
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        fs::remove_dir_all(dir.path().join("x")).unwrap();
        saver.check_file();

        let error = saver.save().unwrap_err();

        assert!(!error.is_missing());
        let status = saver.status();
        assert!(status.missing);
        assert_eq!(status.error, Some(error.message()));
        assert!(error.message().starts_with("保存できません: "));
        // 次に確かめたときも、保存できない帯は消さない。
        saver.check_file();
        assert_eq!(saver.status().error, Some(error.message()));
    }

    #[test]
    fn なくなったファイルが戻ってきたら取り込み_そのあとの編集は書かない() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        std::thread::sleep(Duration::from_millis(300));
        fs::remove_file(&path).unwrap();
        assert!(wait_until(|| saver.status().missing));

        fs::write(&path, "戻ってきた").unwrap();

        assert!(wait_until(|| !saver.status().missing));
        assert_eq!(document.content(), "戻ってきた");
        assert!(!saver.status().dirty);
        append(&document, "!");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(fs::read_to_string(&path).unwrap(), "戻ってきた");
        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "戻ってきた!");
    }

    #[test]
    fn 別の場所に保存したらパスと監視の先が変わる() {
        let dir = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(dir.path()).unwrap();
        fs::create_dir(base.join("x")).unwrap();
        fs::create_dir(base.join("y")).unwrap();
        let a = base.join("x/a.md");
        let b = base.join("y/b.md");
        fs::write(&a, "a").unwrap();
        let (document, _) = Registry::new().open(&a).unwrap();
        let (listener, rx) = statuses();
        let saver = Saver::start(Arc::clone(&document), status_only(listener));
        fs::remove_file(&a).unwrap();
        saver.check_file();
        append(&document, "b");

        saver.save_as(&b).unwrap();

        assert_eq!(fs::read_to_string(&b).unwrap(), "ab");
        assert_eq!(document.path(), b);
        assert_eq!(document.name(), "b.md");
        assert_eq!(saver.status(), SaveStatus::default());
        assert_eq!(rx.try_iter().last(), Some(SaveStatus::default()));
        append(&document, "c");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(fs::read_to_string(&b).unwrap(), "ab");
        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&b).unwrap(), "abc");
        assert!(!a.exists());
        std::thread::sleep(Duration::from_millis(300));
        replace_externally(&b, b"external");
        assert!(wait_until(|| document.content() == "external"));
    }

    #[test]
    fn 別の場所に書けなければパスを変えない() {
        let (dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());

        let error = saver.save_as(&dir.path().join("none/b.md")).unwrap_err();

        assert_eq!(saver.status().error, Some(error.message()));
        assert_eq!(document.path(), fs::canonicalize(&path).unwrap());
    }
}
