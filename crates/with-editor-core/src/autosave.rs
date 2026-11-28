//! 自動保存（`docs/spec/files.md` の「改行コード」「自動保存」「閉じる」）。
//!
//! 文書の正本（yrs の `Doc`）が変わったら（人間・エージェント・外部の変更のどれでも）、最後の変更から
//! [`SAVE_DELAY`] たったときにファイルに書く。続けて変わる間は待ち直す。書くのは文書ごとの専用のスレッドで、
//! 「保存」（Cmd+S）や閉じる・終了のときは呼んだスレッドで、待たずにすぐ書く（[`AutoSave::save`]・
//! [`AutoSave::write_pending`]）。書き込みは 1 つずつ行う。
//!
//! 書くときは、書き込みの権限を先に確かめ、同じフォルダの一時ファイル（[`temp_path`]）に元のファイルの権限を写して
//! 書き、ディスクに書き切ってから置き換える（[`write_file`]）。未保存か・書けなかった理由（[`SaveStatus`]）が
//! 変わったら、作るときに渡した関数で知らせる。
//!
//! ロックは「文書（`Document::lock`）→ 自動保存の状態」の順にだけ取る。正本の変更の通知は文書のロックの中で
//! 届くので、そこでは文書のロックを取らない。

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

use crate::document::{Document, LineEnding};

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
/// 置き換える。書けなかったときは一時ファイルを消す。
pub fn write_file(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    let metadata = fs::metadata(path).map_err(SaveError::from)?;
    // 開くだけで書かない。書き込みの権限がなければここで失敗する。
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(SaveError::from)?;
    let temp = temp_path(path);
    let written = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temp)?;
        file.set_permissions(metadata.permissions())?;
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
}

impl From<io::Error> for SaveError {
    fn from(error: io::Error) -> Self {
        let kind = error.kind();
        let reason = match kind {
            io::ErrorKind::PermissionDenied => "書き込みの権限がありません".to_owned(),
            io::ErrorKind::StorageFull => "ディスクの空きがありません".to_owned(),
            _ => error.to_string(),
        };
        Self { kind, reason }
    }
}

impl SaveError {
    /// 理由（帯とダイアログの `{理由}`）。
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// OS のエラーの種類。
    pub fn kind(&self) -> io::ErrorKind {
        self.kind
    }

    /// 帯の文言とダイアログの本文（`保存できません: {理由}`）。
    pub fn message(&self) -> String {
        format!("保存できません: {}", self.reason)
    }
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for SaveError {}

/// 文書の保存の状態。ウィンドウの題名の未保存の印と、帯の欄の「保存できません」の帯に出す。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveStatus {
    /// 変更から書き終わるまでの間（書けなかったときも）は真。
    pub dirty: bool,
    /// 最後に書けなかったときの帯の文言（`保存できません: {理由}`）。書けたら `None`。
    pub error: Option<String>,
}

/// 保存の状態が変わったことを受け取る。
pub type StatusListener = Arc<dyn Fn(&SaveStatus) + Send + Sync>;

/// 今の時刻を返す。単体テストでは、時刻を手で進める時計に差し替える。
type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

/// 1 つの文書の自動保存。捨てると（[`AutoSave::stop`]）、それ以後は書かない。
pub struct AutoSave {
    shared: Arc<Shared>,
    observer: String,
    thread: Mutex<Option<JoinHandle<()>>>,
}

struct Shared {
    document: Arc<Document>,
    delay: Duration,
    clock: Clock,
    state: Mutex<State>,
    wake: Condvar,
    /// 書き込みを 1 つずつにする。
    writing: Mutex<()>,
    /// 最後に知らせた状態。知らせる順と状態の順を合わせるため、このロックの中で今の状態を読んで知らせる。
    published: Mutex<SaveStatus>,
    listener: Option<StatusListener>,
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
    paused: bool,
    stopped: bool,
}

impl State {
    fn status(&self) -> SaveStatus {
        SaveStatus {
            dirty: self.changes != self.saved,
            error: self.error.as_ref().map(SaveError::message),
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
    /// `document` の自動保存を始める。状態が変わったら `listener` で知らせる。
    pub fn start(document: Arc<Document>, listener: Option<StatusListener>) -> Self {
        Self::with_delay(document, SAVE_DELAY, listener)
    }

    /// 最後の変更から `delay` で書く自動保存を始める（単体テスト用）。
    pub fn with_delay(
        document: Arc<Document>,
        delay: Duration,
        listener: Option<StatusListener>,
    ) -> Self {
        Self::with_clock(document, delay, Arc::new(Instant::now), listener)
    }

    /// 時刻を `clock` から読む自動保存を始める。単体テストで時刻を手で進めるため。時計を進めたら
    /// [`Shared::wake`] で自動保存のスレッドを起こす。
    fn with_clock(
        document: Arc<Document>,
        delay: Duration,
        clock: Clock,
        listener: Option<StatusListener>,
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
                paused: false,
                stopped: false,
            }),
            wake: Condvar::new(),
            writing: Mutex::new(()),
            published: Mutex::new(SaveStatus::default()),
            listener,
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
        Self {
            shared,
            observer,
            thread: Mutex::new(Some(thread)),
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

    /// 待たずにすぐ書く（メニューの「保存」）。変更がないときも書く。
    pub fn save(&self) -> Result<(), SaveError> {
        self.shared.save()
    }

    /// まだ書いていない変更があれば、待たずにすぐ書く（閉じる・終了のとき）。なければ何もしない。
    pub fn write_pending(&self) -> Result<(), SaveError> {
        if self.status().dirty {
            self.shared.save()
        } else {
            Ok(())
        }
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

    /// 自動保存をやめる。それ以後は書かない（書いている途中なら書き終わるのを待つ）。何度呼んでもよい。
    pub fn stop(&self) {
        self.shared.state().stopped = true;
        self.shared.wake.notify_all();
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

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 正本が変わった（文書のロックの中から呼ばれる）。
    fn changed(&self) {
        {
            let mut state = self.state();
            state.changes += 1;
            state.last_change = (self.clock)();
        }
        self.wake.notify_all();
        self.publish();
    }

    /// 今の状態が最後に知らせたものと違えば知らせる。
    fn publish(&self) {
        let mut published = self.published.lock().unwrap_or_else(|e| e.into_inner());
        let status = self.state().status();
        if *published != status {
            *published = status.clone();
            if let Some(listener) = &self.listener {
                listener(&status);
            }
        }
    }

    /// 今の内容を書く。
    fn save(&self) -> Result<(), SaveError> {
        let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        if self.state().stopped {
            return Ok(());
        }
        let (content, bytes, changes) = {
            let document = self.document.lock();
            let content = document.content();
            // 文書のロックの中なので、ここまでの変更の数と内容がそろう。
            let changes = self.state().changes;
            let bytes = encode(&content, document.line_ending(), document.bom());
            (content, bytes, changes)
        };
        let result = write_file(self.document.path(), &bytes);
        if result.is_ok() {
            self.document.lock().set_last_written(content);
        }
        {
            let mut state = self.state();
            state.attempted = state.attempted.max(changes);
            match &result {
                Ok(()) => {
                    state.saved = state.saved.max(changes);
                    state.error = None;
                }
                Err(e) => state.error = Some(e.clone()),
            }
        }
        self.publish();
        result
    }

    /// 自動保存のスレッド。書いていない変更があれば、最後の変更から `delay` たったときに書く。書けなかったときは、
    /// 次の変更まで書かない。
    fn run(&self) {
        let mut state = self.state();
        loop {
            if state.stopped {
                return;
            }
            if state.paused || state.changes <= state.attempted {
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
            if let Err(e) = self.save() {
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
        let autosave =
            AutoSave::with_clock(Arc::clone(&document), DELAY, clock.clock(), Some(listener));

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
                    error: None
                },
                SaveStatus::default()
            ]
        );
    }

    #[test]
    fn crlf_と_bom_のファイルはそのまま戻して書く() {
        let (_dir, path, document) = open(b"\xEF\xBB\xBFa\r\nb\r\n");
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, None);

        append(&document, "c\n");

        assert!(wait_until(|| !autosave.status().dirty));
        assert_eq!(fs::read(&path).unwrap(), b"\xEF\xBB\xBFa\r\nb\r\nc\r\n");
    }

    #[test]
    fn save_は変更がなくても書く() {
        let (_dir, path, document) = open(b"a");
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, None);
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
        let autosave = AutoSave::with_delay(Arc::clone(&document), Duration::from_secs(60), None);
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
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, Some(listener));

        append(&document, "b");
        assert!(wait_until(|| autosave.status().error.is_some()));
        let failed = SaveStatus {
            dirty: true,
            error: Some("保存できません: 書き込みの権限がありません".into()),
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
                error: None
            })
        );
        assert!(got.contains(&failed));
        assert_eq!(got.last(), Some(&SaveStatus::default()));
    }

    #[test]
    fn 止めている間は書かず_再開したら書く() {
        let (_dir, path, document) = open(b"a");
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, None);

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
        let autosave = AutoSave::with_delay(Arc::clone(&document), DELAY, None);

        append(&document, "b");
        autosave.stop();
        append(&document, "c");
        std::thread::sleep(DELAY * 3);

        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
        autosave.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
    }

    /// 更新日時を古くするための時刻。
    fn an_hour_ago() -> std::time::SystemTime {
        std::time::SystemTime::now() - Duration::from_secs(3600)
    }
}
