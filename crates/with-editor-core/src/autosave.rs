//! 自動保存と、アプリの外での変更の取り込み（`docs/spec/files.md` の「改行コード」「自動保存」「外部の変更」
//! 「ファイルがなくなったとき」「閉じる」）。
//!
//! 文書の正本（yrs の `Doc`）が変わったら（人間・エージェント・外部の変更のどれでも）、最後の変更から
//! [`SAVE_DELAY`] たったときにファイルに書く。続けて変わる間は待ち直す。書くのは文書ごとの専用のスレッドで、
//! 「保存」（Cmd+S）や閉じる・終了のときは呼んだスレッドで、待たずにすぐ書く（[`AutoSave::save`]・
//! [`AutoSave::write_pending`]）。書き込みは 1 つずつ行う。
//!
//! 書くときは、書き込みの権限を先に確かめ、同じフォルダの一時ファイル（[`temp_path`]）に元のファイルの権限を写して
//! 書き、ディスクに書き切ってから置き換える（[`write_file`]）。未保存か・書けなかった理由・ファイルがないか・
//! UTF-8 でない内容に変わったか（[`SaveStatus`]）が変わったら、作るときに渡した関数で知らせる。
//!
//! ファイルは `crate::watch` で監視し、変化を知ったら読んで確かめる（[`AutoSave::check_file`]）。読むのも書き込みと
//! 同じく 1 つずつにし、自分が書いている途中の内容を外部の変更と取り違えない。外部の変更を取り込んだら、作るときに
//! 渡した関数で知らせる。
//!
//! ロックは「書き込み → 文書（`Document::lock`）→ 自動保存の状態」の順にだけ取る。正本の変更の通知は文書の
//! ロックの中で届くので、そこでは文書のロックを取らない。

use std::{
    fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, Weak,
        atomic::{AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use serde::Serialize;

use crate::{
    document::{Document, LineEnding, decode},
    watch::{self, FileWatcher},
};

/// 最後の変更から書くまでの間。
pub const SAVE_DELAY: Duration = Duration::from_millis(1000);

/// 未保存の印。題名のファイル名の後ろに付ける（仮定）。
pub const DIRTY_MARK: &str = "●";

/// 閉じる・終了のときに書けなかったときのダイアログの題名（仮定）。
pub const CANNOT_CLOSE_TITLE: &str = "閉じられません";

/// 閉じる・終了のときに書けなかったときのダイアログの、書かずに閉じるボタン。
pub const CLOSE_WITHOUT_SAVING: &str = "保存せずに閉じる";

/// 閉じる・終了のときに書けなかったときのダイアログの、閉じないボタン。
pub const CANCEL: &str = "キャンセル";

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

/// `path` を置き換えるために書く一時ファイル（同じフォルダの `.{ファイル名}.with-editor.tmp`）（仮定）。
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

/// 文書の保存の状態。ウィンドウの題名の未保存の印と、帯の欄の帯に出す。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveStatus {
    /// 変更から書き終わるまでの間（書けなかったときも）は真。
    pub dirty: bool,
    /// 最後に書けなかったときの帯の文言（`保存できません: {理由}`）。書けたら `None`。
    pub error: Option<String>,
    /// ファイルがなくなった（[`MISSING_MESSAGE`] の帯を出し、自動保存を止めている）。
    pub missing: bool,
    /// アプリの外で UTF-8 でない内容に変わった（[`NOT_UTF8_MESSAGE`] の帯を出す）。
    pub not_utf8: bool,
}

/// 保存の状態が変わったことを受け取る。
pub type StatusListener = Arc<dyn Fn(&SaveStatus) + Send + Sync>;

/// 外部の変更を取り込んだことを受け取る。
pub type ImportListener = Arc<dyn Fn() + Send + Sync>;

/// 自動保存の知らせを受け取る関数。
#[derive(Clone, Default)]
pub struct Listeners {
    pub status: Option<StatusListener>,
    pub imported: Option<ImportListener>,
}

/// ファイルを読んで確かめた結果（[`AutoSave::check_file`]）。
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

/// 今の時刻を返す。単体テストでは、時刻を手で進める時計に差し替える。
type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

/// 1 つの文書の自動保存。捨てると（[`AutoSave::stop`]）、それ以後は書かず、監視もやめる。
pub struct AutoSave {
    shared: Arc<Shared>,
    observer: String,
    thread: Mutex<Option<JoinHandle<()>>>,
    watcher: Mutex<Option<FileWatcher>>,
}

struct Shared {
    document: Arc<Document>,
    delay: Duration,
    clock: Clock,
    state: Mutex<State>,
    wake: Condvar,
    /// 書き込みと、ファイルを読んで確かめることを 1 つずつにする。
    writing: Mutex<()>,
    /// 最後に知らせた状態。知らせる順と状態の順を合わせるため、このロックの中で今の状態を読んで知らせる。
    published: Mutex<SaveStatus>,
    listeners: Listeners,
}

#[derive(Debug)]
struct State {
    /// 正本が変わった回数。
    changes: u64,
    /// 書けた内容が、何回目までの変更を含むか。
    saved: u64,
    /// 最後に書こうとした内容が、何回目までの変更を含むか（書けなかったときも進める）。
    attempted: u64,
    last_change: Instant,
    error: Option<SaveError>,
    /// ファイルがなくなった。自動では書かない。
    missing: bool,
    /// アプリの外で UTF-8 でない内容に変わった。
    not_utf8: bool,
    /// 最後に読んだ UTF-8 でない内容（`not_utf8` の間だけ）。監視が同じ変更を重ねて・遅れて知らせても、
    /// そのあとの人間の変更を書かないことにしないよう、新しい外部の変更かを見分ける。
    foreign: Option<Vec<u8>>,
    paused: bool,
    stopped: bool,
}

impl State {
    fn status(&self) -> SaveStatus {
        SaveStatus {
            dirty: self.changes != self.saved,
            error: self.error.as_ref().map(SaveError::message),
            missing: self.missing,
            not_utf8: self.not_utf8,
        }
    }
}

impl fmt::Debug for AutoSave {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AutoSave")
            .field("document", &self.shared.document.path())
            .field("state", &*self.shared.state())
            .finish_non_exhaustive()
    }
}

/// 正本の変更を受け取る観測の名前を、自動保存ごとに違うものにする。
static NEXT_OBSERVER: AtomicU64 = AtomicU64::new(1);

impl AutoSave {
    /// `document` の自動保存とファイルの監視を始める。状態が変わったら・外部の変更を取り込んだら `listeners` で知らせる。
    pub fn start(document: Arc<Document>, listeners: Listeners) -> Self {
        Self::with_delay(document, SAVE_DELAY, listeners)
    }

    /// 最後の変更から `delay` で書く自動保存を始める（単体テスト用）。
    pub fn with_delay(document: Arc<Document>, delay: Duration, listeners: Listeners) -> Self {
        Self::with_clock(document, delay, Arc::new(Instant::now), listeners)
    }

    /// 時刻を `clock` から読む自動保存を始める。単体テストで時刻を手で進めるため。時計を進めたら
    /// [`Shared::wake`] で自動保存のスレッドを起こす。
    fn with_clock(
        document: Arc<Document>,
        delay: Duration,
        clock: Clock,
        listeners: Listeners,
    ) -> Self {
        let now = clock();
        let shared = Arc::new(Shared {
            document,
            delay,
            clock,
            state: Mutex::new(State {
                changes: 0,
                saved: 0,
                attempted: 0,
                last_change: now,
                error: None,
                missing: false,
                not_utf8: false,
                foreign: None,
                paused: false,
                stopped: false,
            }),
            wake: Condvar::new(),
            writing: Mutex::new(()),
            published: Mutex::new(SaveStatus::default()),
            listeners,
        });
        let observer = format!("autosave:{}", NEXT_OBSERVER.fetch_add(1, Ordering::Relaxed));
        {
            // 観測の関数が自動保存を持ち続けないよう、弱い参照にする。
            let weak: Weak<Shared> = Arc::downgrade(&shared);
            let state = shared.document.lock();
            state
                .doc()
                .observe_update_v1(observer.as_str(), move |_, _| {
                    if let Some(shared) = weak.upgrade() {
                        shared.changed();
                    }
                })
                .expect("文書のロックの中では、ほかのトランザクションはない");
        }
        let thread = std::thread::Builder::new()
            .name(format!("autosave {}", shared.document.name()))
            .spawn({
                let shared = Arc::clone(&shared);
                move || shared.run()
            })
            .expect("自動保存のスレッドを作れる");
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
            thread: Mutex::new(Some(thread)),
            watcher: Mutex::new(watcher),
        }
    }

    /// 自動保存する文書。
    pub fn document(&self) -> &Arc<Document> {
        &self.shared.document
    }

    /// 今の保存の状態。
    pub fn status(&self) -> SaveStatus {
        self.shared.state().status()
    }

    /// 待たずにすぐ書く（メニューの「保存」・帯の「元の場所に保存」）。変更がないときも書き、ファイルがなくなっていれば
    /// 作る。
    pub fn save(&self) -> Result<(), SaveError> {
        self.shared.save(Mode::Create)
    }

    /// まだ書いていない変更があれば、待たずにすぐ書く（閉じる・終了のとき）。なければ何もしない。ファイルがなくなって
    /// いれば、変更がなくても書かずに [`SaveError::missing`] を返す。
    pub fn write_pending(&self) -> Result<(), SaveError> {
        let status = self.status();
        if status.missing {
            Err(SaveError::missing())
        } else if status.dirty {
            self.shared.save(Mode::Auto)
        } else {
            Ok(())
        }
    }

    /// 今の内容を `path`（シンボリックリンクを解決したパス）に書き、文書をそのパスの文書にする（帯の「別の場所に保存」）。
    /// ウィンドウの題名・監視の先が変わり、帯を消して自動保存を再開する。書けなかったときはパスを変えない。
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

    /// 自動で書くのを止める（変更は数え続ける。[`AutoSave::save`] では書ける）。
    pub fn pause(&self) {
        self.shared.state().paused = true;
    }

    /// 自動で書くのを再開する。止めている間に変わっていれば、最後の変更から待って書く。
    pub fn resume(&self) {
        let mut state = self.shared.state();
        state.paused = false;
        state.last_change = state.last_change.max((self.shared.clock)());
        drop(state);
        self.shared.wake.notify_all();
    }

    /// 自動保存とファイルの監視をやめる。それ以後は書かない（書いている途中なら書き終わるのを待つ）。何度呼んでもよい。
    pub fn stop(&self) {
        self.shared.state().stopped = true;
        self.shared.wake.notify_all();
        drop(
            self.watcher
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(),
        );
        let thread = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(thread) = thread {
            let _ = thread.join();
            let state = self.shared.document.lock();
            let _ = state.doc().unobserve_update_v1(self.observer.as_str());
        }
    }
}

impl Drop for AutoSave {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 書くときに、ファイルがなければ作るか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// 自動保存・閉じるとき。ファイルがなければ作らず、なくなったことにする。
    Auto,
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

    /// 正本が変わった（文書のロックの中から呼ばれる）。
    fn changed(&self) {
        {
            let mut state = self.state();
            state.changes += 1;
            state.last_change = (self.clock)();
        }
        self.wake.notify_all();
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

    /// 今の内容と、それが何回目までの変更を含むか、書くバイト列。
    fn snapshot(&self) -> (String, u64, Vec<u8>) {
        let document = self.document.lock();
        let content = document.content();
        // 文書のロックの中なので、ここまでの変更の数と内容がそろう。
        let changes = self.state().changes;
        let bytes = encode(&content, document.line_ending(), document.bom());
        (content, changes, bytes)
    }

    /// 書こうとした結果を状態に入れる。書けたら、帯（書けなかった・なくなった・UTF-8 でない）を消す。
    fn record(&self, changes: u64, result: &Result<(), SaveError>) {
        let mut state = self.state();
        state.attempted = state.attempted.max(changes);
        match result {
            Ok(()) => {
                state.saved = state.saved.max(changes);
                state.error = None;
                state.missing = false;
                state.not_utf8 = false;
                state.foreign = None;
            }
            Err(e) if e.is_missing() => {
                if !state.missing {
                    state.error = None;
                }
                state.missing = true;
            }
            Err(e) => state.error = Some(e.clone()),
        }
        drop(state);
        // なくなっていたのを書けたら、自動保存のスレッドを起こす。
        self.wake.notify_all();
    }

    /// 今の内容を書く。
    fn save(&self, mode: Mode) -> Result<(), SaveError> {
        let _writing = self.writing();
        if self.state().stopped {
            return Ok(());
        }
        let (content, changes, bytes) = self.snapshot();
        let path = self.document.path();
        let result = match mode {
            Mode::Auto => write_file(&path, &bytes).map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    SaveError::missing()
                } else {
                    e
                }
            }),
            Mode::Create => create_file(&path, &bytes),
        };
        if result.is_ok() {
            self.document.lock().set_last_written(content);
        }
        self.record(changes, &result);
        self.publish(false);
        result
    }

    /// 今の内容を `path` に書き、書けたら文書のパスを変える。
    fn save_as(&self, path: &Path) -> Result<(), SaveError> {
        let _writing = self.writing();
        if self.state().stopped {
            return Ok(());
        }
        let (content, changes, bytes) = self.snapshot();
        let result = create_file(path, &bytes);
        if result.is_ok() {
            let resolved = crate::document::resolve(path);
            let mut document = self.document.lock();
            document.set_last_written(content);
            self.document.set_path(resolved);
        }
        self.record(changes, &result);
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
            Ok(bytes) => match decode(bytes.clone()) {
                None => {
                    let mut state = self.state();
                    state.missing = false;
                    state.not_utf8 = true;
                    // 外で書かれた内容を、人間の操作なしに上書きしない。次に文書が変わったときに書く（仮定）。
                    // 前に読んだのと同じ内容なら新しい外部の変更ではない（監視の重ねた・遅れた知らせ）。そのときは
                    // 数え直さず、その間に人間が打った変更を書けるままにする。
                    if state.foreign.as_deref() != Some(bytes.as_slice()) {
                        state.attempted = state.changes;
                        state.foreign = Some(bytes);
                    }
                    Checked::NotUtf8
                }
                Some((theirs, _, _)) => {
                    // 文書のロックの中で取り込む。取り込みの変更の通知（`changed`）も、このロックの中で届く。
                    let imported = self.document.lock().import_external(&theirs);
                    let mut state = self.state();
                    if state.missing {
                        state.missing = false;
                        // 戻ってきたら自動保存を再開する。まだ書いていない変更は、最後の変更から待って書く。
                        state.attempted = state.saved;
                        state.last_change = state.last_change.max((self.clock)());
                    }
                    state.not_utf8 = false;
                    state.foreign = None;
                    if imported {
                        Checked::Imported
                    } else {
                        Checked::Unchanged
                    }
                }
            },
        };
        self.wake.notify_all();
        self.publish(false);
        if checked == Checked::Imported
            && let Some(imported) = &self.listeners.imported
        {
            imported();
        }
        checked
    }

    /// 自動保存のスレッド。書いていない変更があれば、最後の変更から `delay` たったときに書く。書けなかったときは、
    /// 次の変更まで書かない。ファイルがなくなっている間は書かない。
    fn run(&self) {
        let mut state = self.state();
        loop {
            if state.stopped {
                return;
            }
            if state.paused || state.missing || state.changes <= state.attempted {
                state = self.wake.wait(state).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            let due = state.last_change + self.delay;
            let now = (self.clock)();
            if now < due {
                state = self
                    .wake
                    .wait_timeout(state, due - now)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
                continue;
            }
            drop(state);
            if let Err(e) = self.save(Mode::Auto) {
                eprintln!("{} を保存できない: {e}", self.document.path().display());
            }
            state = self.state();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use yrs::{Text, Transact};

    use super::*;
    use crate::document::{CONTENT, Registry};

    const DELAY: Duration = Duration::from_millis(100);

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

    /// 手で進める時計。
    #[derive(Clone)]
    struct ManualClock(Arc<Mutex<Instant>>);

    impl ManualClock {
        fn new() -> Self {
            Self(Arc::new(Mutex::new(Instant::now())))
        }

        fn clock(&self) -> Clock {
            let now = Arc::clone(&self.0);
            Arc::new(move || *now.lock().unwrap())
        }

        /// 時計を進め、自動保存のスレッドを起こす。
        fn advance(&self, autosave: &AutoSave, by: Duration) {
            // スレッドは状態のロックを持ったまま時刻を読んで待ちに入るので、同じロックの中で進めれば起こし損ねない。
            let state = autosave.shared.state();
            *self.0.lock().unwrap() += by;
            drop(state);
            autosave.shared.wake.notify_all();
        }
    }

    /// 自動保存のスレッドに、起きて時刻を確かめる間を与える（書かないことを確かめる前に置く）。
    fn let_thread_run() {
        std::thread::sleep(Duration::from_millis(20));
    }

    #[test]
    fn 最後の変更から待って書き_続けて変わる間は待ち直す() {
        // 実際の時間ではなく手で進める時計を使い、テストのスレッドが遅れても結果が変わらないようにする。
        // 待つ時間を長くしておき、時計を進めずに書くことはないようにする。
        const DELAY: Duration = Duration::from_secs(60);
        let (_dir, path, document) = open(b"a");
        let (listener, rx) = statuses();
        let clock = ManualClock::new();
        let autosave = AutoSave::with_clock(
            Arc::clone(&document),
            DELAY,
            clock.clock(),
            status_only(listener),
        );

        for chunk in ["1", "2", "3"] {
            append(&document, chunk);
            clock.advance(&autosave, DELAY / 2);
            let_thread_run();
            assert_eq!(
                fs::read_to_string(&path).unwrap(),
                "a",
                "打っている間は書かない"
            );
        }
        // 最初の変更からは DELAY を過ぎたが、最後の変更からは半分しかたっていない。
        clock.advance(&autosave, DELAY / 2 - Duration::from_millis(1));
        let_thread_run();
        assert_eq!(fs::read_to_string(&path).unwrap(), "a", "待ち直している");
        assert!(autosave.status().dirty);

        clock.advance(&autosave, Duration::from_millis(1));
        assert!(wait_until(|| fs::read_to_string(&path).unwrap() == "a123"));
        assert!(wait_until(|| !autosave.status().dirty));
        assert_eq!(document.lock().last_written(), "a123");

        let got: Vec<_> = rx.try_iter().collect();
        assert_eq!(
            got,
            [
                SaveStatus {
                    dirty: true,
                    ..SaveStatus::default()
                },
                SaveStatus::default()
            ]
        );
    }

    #[test]
    fn crlf_と_bom_のファイルはそのまま戻して書く() {
        let (_dir, path, document) = open(b"\xEF\xBB\xBFa\r\nb\r\n");
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, Listeners::default());

        append(&document, "c\n");

        assert!(wait_until(|| !autosave.status().dirty));
        assert_eq!(fs::read(&path).unwrap(), b"\xEF\xBB\xBFa\r\nb\r\nc\r\n");
    }

    #[test]
    fn save_は変更がなくても書く() {
        let (_dir, path, document) = open(b"a");
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, Listeners::default());
        let old = an_hour_ago();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();

        autosave.save().unwrap();

        assert!(fs::metadata(&path).unwrap().modified().unwrap() > old);
        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
    }

    #[test]
    fn write_pending_は変更があるときだけすぐ書く() {
        let (_dir, path, document) = open(b"a");
        let autosave = AutoSave::with_delay(
            Arc::clone(&document),
            Duration::from_secs(60),
            Listeners::default(),
        );
        let old = an_hour_ago();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();

        autosave.write_pending().unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), old);

        append(&document, "b");
        autosave.write_pending().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "ab");
        assert!(!autosave.status().dirty);
    }

    #[cfg(unix)]
    #[test]
    fn 書けなかったら理由を知らせ_次の変更で書けたら消す() {
        let (_dir, path, document) = open(b"a");
        set_mode(&path, 0o444);
        if writable_anyway(&path) {
            eprintln!("root で動いているので飛ばす");
            return;
        }
        let (listener, rx) = statuses();
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, status_only(listener));

        append(&document, "b");
        assert!(wait_until(|| autosave.status().error.is_some()));
        let failed = SaveStatus {
            dirty: true,
            error: Some("保存できません: 書き込みの権限がありません".into()),
            ..SaveStatus::default()
        };
        assert_eq!(autosave.status(), failed);
        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
        assert_eq!(document.content(), "ab");
        // 次の変更まで書き直さない。
        set_mode(&path, 0o644);
        std::thread::sleep(DELAY * 3);
        assert_eq!(fs::read_to_string(&path).unwrap(), "a");

        append(&document, "c");
        assert!(wait_until(|| !autosave.status().dirty));
        assert_eq!(fs::read_to_string(&path).unwrap(), "abc");
        assert_eq!(autosave.status(), SaveStatus::default());
        let got: Vec<_> = rx.try_iter().collect();
        assert_eq!(
            got.first(),
            Some(&SaveStatus {
                dirty: true,
                ..SaveStatus::default()
            })
        );
        assert!(got.contains(&failed));
        assert_eq!(got.last(), Some(&SaveStatus::default()));
    }

    #[test]
    fn 止めている間は書かず_再開したら書く() {
        let (_dir, path, document) = open(b"a");
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, Listeners::default());

        autosave.pause();
        append(&document, "b");
        std::thread::sleep(DELAY * 3);
        assert_eq!(fs::read_to_string(&path).unwrap(), "a");

        autosave.resume();
        assert!(wait_until(|| fs::read_to_string(&path).unwrap() == "ab"));
    }

    #[test]
    fn やめたあとは書かない() {
        let (_dir, path, document) = open(b"a");
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, Listeners::default());

        append(&document, "b");
        autosave.stop();
        append(&document, "c");
        std::thread::sleep(DELAY * 3);

        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
        autosave.save().unwrap();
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
    fn 置き換えで書き換えられたら監視で知って取り込む() {
        let (_dir, path, document) = open("一\n二\n".as_bytes());
        let (listeners, imports) = counting_imports();
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, listeners);
        std::thread::sleep(Duration::from_millis(300));

        replace_externally(&path, "一\n変更済み\n".as_bytes());

        assert!(wait_until(|| document.content() == "一\n変更済み\n"));
        assert!(wait_until(|| imports.load(Ordering::SeqCst) == 1));
        assert_eq!(document.lock().last_written(), "一\n変更済み\n");
        assert!(document.lock().agent_edits().is_empty());
        assert_eq!(autosave.status().error, None);
    }

    #[test]
    fn 自分が書いた変化は取り込まない() {
        let (_dir, path, document) = open(b"a");
        let (listeners, imports) = counting_imports();
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, listeners);

        append(&document, "b");
        assert!(wait_until(|| fs::read_to_string(&path).unwrap() == "ab"));
        std::thread::sleep(watch::DEBOUNCE * 3);

        assert_eq!(autosave.check_file(), Checked::Unchanged);
        assert_eq!(imports.load(Ordering::SeqCst), 0);
        assert_eq!(document.content(), "ab");
    }

    #[test]
    fn 書いていない変更と外部の変更の両方が残り_ファイルにも入る() {
        let (_dir, path, document) = open("一\n二\n三\n".as_bytes());
        let autosave = AutoSave::with_delay(
            Arc::clone(&document),
            Duration::from_secs(60),
            Listeners::default(),
        );
        append(&document, "四\n");

        fs::write(&path, "一\n二\n変更\n").unwrap();
        assert_eq!(autosave.check_file(), Checked::Imported);

        assert_eq!(document.content(), "一\n二\n変更\n四\n");
        autosave.write_pending().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "一\n二\n変更\n四\n");
    }

    #[test]
    fn utf_8_でない内容はすぐには上書きせず_次の変更で書く() {
        let (_dir, path, document) = open("本文\n".as_bytes());
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, Listeners::default());
        let sjis = b"\x93\xfa\x96\x7b\x8c\xea\n";
        // 書いていない変更があっても、UTF-8 でない内容に変わったら上書きしない。
        autosave.pause();
        append(&document, "追記");
        fs::write(&path, sjis).unwrap();

        assert_eq!(autosave.check_file(), Checked::NotUtf8);
        autosave.resume();
        assert!(autosave.status().not_utf8);
        std::thread::sleep(DELAY * 3);
        assert_eq!(fs::read(&path).unwrap(), sjis);
        assert_eq!(document.content(), "本文\n追記");

        append(&document, "!");
        assert!(wait_until(|| !autosave.status().not_utf8));
        assert_eq!(fs::read_to_string(&path).unwrap(), "本文\n追記!");
        assert!(!autosave.status().dirty);
    }

    #[test]
    fn 同じ_utf_8_でない内容の知らせが遅れて届いても_そのあとの変更は書く() {
        // 監視は同じ外部の変更を重ねて、または遅れて知らせることがある（Linux の inotify）。人間が打ったあとに
        // 届いた知らせで、その変更を書かないことにしてはいけない。時計は手で進め、監視の知らせは手で呼ぶ。
        const DELAY: Duration = Duration::from_secs(60);
        let (_dir, path, document) = open("本文\n".as_bytes());
        let clock = ManualClock::new();
        let autosave = AutoSave::with_clock(
            Arc::clone(&document),
            DELAY,
            clock.clock(),
            Listeners::default(),
        );
        let sjis = b"\x93\xfa\x96\x7b\x8c\xea\n";
        fs::write(&path, sjis).unwrap();
        assert_eq!(autosave.check_file(), Checked::NotUtf8);

        append(&document, "!");
        // 同じ内容についての知らせが、打ったあとに届く。
        assert_eq!(autosave.check_file(), Checked::NotUtf8);
        clock.advance(&autosave, DELAY);

        assert!(wait_until(|| !autosave.status().not_utf8));
        assert_eq!(fs::read_to_string(&path).unwrap(), "本文\n!");
        assert!(!autosave.status().dirty);
    }

    #[test]
    fn utf_8_でない内容が打ったあとにまた変わったら_そのあとの変更まで書かない() {
        const DELAY: Duration = Duration::from_secs(60);
        let (_dir, path, document) = open("本文\n".as_bytes());
        let clock = ManualClock::new();
        let autosave = AutoSave::with_clock(
            Arc::clone(&document),
            DELAY,
            clock.clock(),
            Listeners::default(),
        );
        fs::write(&path, b"\xff\n").unwrap();
        assert_eq!(autosave.check_file(), Checked::NotUtf8);
        append(&document, "!");
        // 打ったあとに、外でまた別の UTF-8 でない内容に書き換えられた。これは新しい外部の変更なので上書きしない。
        let other = b"\xfe\n";
        fs::write(&path, other).unwrap();
        assert_eq!(autosave.check_file(), Checked::NotUtf8);
        clock.advance(&autosave, DELAY);
        let_thread_run();
        assert_eq!(fs::read(&path).unwrap(), other);
        assert!(autosave.status().not_utf8);
    }

    #[test]
    fn utf_8_でない内容から正しい内容に戻ったら帯を消す() {
        let (_dir, path, document) = open(b"a");
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, Listeners::default());
        fs::write(&path, b"\xff").unwrap();
        assert_eq!(autosave.check_file(), Checked::NotUtf8);

        fs::write(&path, b"a").unwrap();

        assert_eq!(autosave.check_file(), Checked::Unchanged);
        assert!(!autosave.status().not_utf8);
    }

    #[test]
    fn なくなったら作らず_閉じるときはなくなったことを返す() {
        let (_dir, path, document) = open(b"a");
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, Listeners::default());
        fs::remove_file(&path).unwrap();

        assert_eq!(autosave.check_file(), Checked::Missing);
        append(&document, "b");
        std::thread::sleep(DELAY * 3);

        assert!(!path.exists());
        let status = autosave.status();
        assert!(status.missing && status.dirty);
        assert_eq!(autosave.write_pending(), Err(SaveError::missing()));
        assert_eq!(SaveError::missing().message(), "ファイルが見つかりません");
        assert!(!path.exists());
    }

    #[test]
    fn 自動保存でなくなったと知ったときも作らない() {
        let (_dir, path, document) = open(b"a");
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, Listeners::default());
        drop(autosave.watcher.lock().unwrap().take());
        fs::remove_file(&path).unwrap();

        append(&document, "b");

        assert!(wait_until(|| autosave.status().missing));
        assert_eq!(autosave.status().error, None);
        assert!(!path.exists());
    }

    #[test]
    fn 元の場所に保存で作り直し_自動保存を再開する() {
        let (_dir, path, document) = open(b"a");
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, Listeners::default());
        fs::remove_file(&path).unwrap();
        autosave.check_file();
        append(&document, "b");

        autosave.save().unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "ab");
        assert_eq!(autosave.status(), SaveStatus::default());
        append(&document, "c");
        assert!(wait_until(|| fs::read_to_string(&path).unwrap() == "abc"));
    }

    #[test]
    fn フォルダもなくなったら保存できない帯となくなった帯の両方を出す() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("x")).unwrap();
        let path = dir.path().join("x/a.md");
        fs::write(&path, "a").unwrap();
        let (document, _) = Registry::new().open(&path).unwrap();
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, Listeners::default());
        fs::remove_dir_all(dir.path().join("x")).unwrap();
        autosave.check_file();

        let error = autosave.save().unwrap_err();

        assert!(!error.is_missing());
        let status = autosave.status();
        assert!(status.missing);
        assert_eq!(status.error, Some(error.message()));
        assert!(error.message().starts_with("保存できません: "));
        // 次に確かめたときも、保存できない帯は消さない。
        autosave.check_file();
        assert_eq!(autosave.status().error, Some(error.message()));
    }

    #[test]
    fn なくなったファイルが戻ってきたら取り込んで再開する() {
        let (_dir, path, document) = open(b"a");
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, Listeners::default());
        std::thread::sleep(Duration::from_millis(300));
        fs::remove_file(&path).unwrap();
        assert!(wait_until(|| autosave.status().missing));

        fs::write(&path, "戻ってきた").unwrap();

        assert!(wait_until(|| !autosave.status().missing));
        assert_eq!(document.content(), "戻ってきた");
        append(&document, "!");
        assert!(wait_until(
            || fs::read_to_string(&path).unwrap() == "戻ってきた!"
        ));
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
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, status_only(listener));
        fs::remove_file(&a).unwrap();
        autosave.check_file();
        append(&document, "b");

        autosave.save_as(&b).unwrap();

        assert_eq!(fs::read_to_string(&b).unwrap(), "ab");
        assert_eq!(document.path(), b);
        assert_eq!(document.name(), "b.md");
        assert_eq!(autosave.status(), SaveStatus::default());
        assert_eq!(rx.try_iter().last(), Some(SaveStatus::default()));
        append(&document, "c");
        assert!(wait_until(|| fs::read_to_string(&b).unwrap() == "abc"));
        assert!(!a.exists());
        std::thread::sleep(Duration::from_millis(300));
        replace_externally(&b, b"external");
        assert!(wait_until(|| document.content() == "external"));
    }

    #[test]
    fn 別の場所に書けなければパスを変えない() {
        let (dir, path, document) = open(b"a");
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, Listeners::default());

        let error = autosave.save_as(&dir.path().join("none/b.md")).unwrap_err();

        assert_eq!(autosave.status().error, Some(error.message()));
        assert_eq!(document.path(), fs::canonicalize(&path).unwrap());
    }

    /// 更新日時を古くするための時刻。
    fn an_hour_ago() -> std::time::SystemTime {
        std::time::SystemTime::now() - Duration::from_secs(3600)
    }
}
