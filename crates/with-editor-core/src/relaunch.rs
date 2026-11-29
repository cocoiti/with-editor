//! 終了のときに開いていた文書のウィンドウ（フォルダのウィンドウを含む）とタブを、次の起動で開き直すこと
//! （`docs/spec/app.md` の「ウィンドウの復元」）。
//!
//! 開いている文書のウィンドウのパス・位置・表示の状態だけを、アプリのデータのフォルダの [`FILE_NAME`]
//! （[`SessionRecord`]）に書く。文書の内容・取り消しの履歴・エージェントの編集の記録・コメントは書かない
//! （`docs/adr/2026-11-29-restore-windows-on-relaunch.md`）。開き直すかどうかは macOS の「ウィンドウを残す設定」
//! （`NSQuitAlwaysKeepsWindows`）と終了のしかたで決める（[`reopen_after_quit`]・[`startup`]）。
//!
//! 書く時点は [`SessionWriter`] が決める。ウィンドウ・タブ・表示の状態が変わったら [`SessionWriter::touch`] を呼び、
//! 最後に呼んでから [`DELAY`] たったら、その時点の記録（呼ぶ側が渡す [`Snapshot`]）を書く。待つのも書くのも専用の
//! スレッドで行い、時計は差し替えられる（[`crate::clock::Clock`]）。正しい終了では [`SessionWriter::finish`] で
//! 最後に 1 回書くか消し、それ以後は書かない。書けない・消せないときは記録（ログ）に残すだけにする。
//!
//! Tauri には依存しない。ウィンドウの位置を読む・ウィンドウを開くのは `src-tauri/src/relaunch.rs`。

use std::{
    fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Deserializer, Serialize};
use tokio::sync::{mpsc, oneshot};

use crate::clock::{self, Clock};

/// アプリのデータのフォルダの中の、ウィンドウの記録のファイルの名前。
pub const FILE_NAME: &str = "session.json";

/// ウィンドウの記録の形式の版。
pub const VERSION: u64 = 1;

/// 最後に変わってから書くまでの待ち。
pub const DELAY: Duration = Duration::from_millis(1000);

/// macOS の「ウィンドウを残す設定」の `NSUserDefaults` の鍵。`true` のとき「残す」。
pub const KEEP_WINDOWS_DEFAULTS_KEY: &str = "NSQuitAlwaysKeepsWindows";

/// サイドバーの幅の下限・上限（px。`docs/spec/folders.md` の「出す・隠す・幅」）。
pub const SIDEBAR_MIN_WIDTH: f64 = 160.0;
pub const SIDEBAR_MAX_WIDTH: f64 = 480.0;

/// ウィンドウの記録（`session.json`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecord {
    pub version: u64,
    /// 正しい終了で開き直すと決めて書いたときだけ `true`。起動している間に書くときは `false`。
    pub keep_windows: bool,
    /// 文書のウィンドウ。前面にあるものから順。
    pub windows: Vec<WindowRecord>,
}

/// 1 つの文書のウィンドウ（フォルダのウィンドウを含む）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowRecord {
    pub frame: Frame,
    /// タブ。左から順。
    pub tabs: Vec<TabRecord>,
    /// 選んでいるタブの `tabs` の中の位置。タブが 0 個なら `None`。
    #[serde(deserialize_with = "nullable")]
    pub selected: Option<usize>,
    /// 右の欄を出していれば出している方。
    #[serde(deserialize_with = "nullable")]
    pub right_pane: Option<RightPane>,
    /// フォルダのウィンドウなら、開いたフォルダとサイドバー。
    #[serde(deserialize_with = "nullable")]
    pub folder: Option<FolderRecord>,
}

/// 画面の中の矩形（ポイント。主の画面の左上が原点で、下に向かって `y` が増える）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Frame {
    /// `other` の中にすっかり収まるか。
    pub fn is_within(&self, other: &Frame) -> bool {
        self.width > 0.0
            && self.height > 0.0
            && self.x >= other.x
            && self.y >= other.y
            && self.x + self.width <= other.x + other.width
            && self.y + self.height <= other.y + other.height
    }
}

/// 1 つのタブ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabRecord {
    /// 文書のファイルの絶対パス（シンボリックリンクを解いた先）。
    pub path: String,
    /// 文字コードの名前（`crate::text::Charset::name`）。
    pub encoding: String,
    /// カーソルの行と列（どちらも 1 から）。
    pub cursor_line: u64,
    pub cursor_column: u64,
    /// エディタの見えている範囲の一番上の行（1 から）。
    pub top_line: u64,
    pub view: TabView,
}

/// タブの中身の出し方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabView {
    /// エディタだけ（Markdown 以外の文書もこれ）。
    #[default]
    Editor,
    /// エディタとプレビュー。
    Split,
    /// プレビューだけ。
    Preview,
    /// 表で表示。
    Table,
    /// テキストで表示（表の文書）。
    Text,
}

/// 右の欄に出している方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RightPane {
    AgentEdits,
    Comments,
}

/// フォルダのウィンドウの開いたフォルダとサイドバー。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRecord {
    pub path: String,
    /// サイドバーの幅（px）。
    pub sidebar_width: f64,
    /// 開いた行のフォルダの絶対パス（開いたフォルダからたどったもの）。
    pub expanded: Vec<String>,
}

/// `null` は受け付けるが、項目がないのは受け付けない（serde は `Option` の項目がなければ `None` にするため）。
fn nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

/// 起動のときに読んだ記録。
#[derive(Debug, Clone, PartialEq)]
pub enum Read {
    /// 記録がない。
    Missing,
    Record(SessionRecord),
    /// JSON として読めない・`version` が [`VERSION`] でない・形が違う。理由を持つ。
    Broken(String),
}

/// ウィンドウの記録のファイル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionFile {
    path: PathBuf,
}

impl SessionFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// アプリのデータのフォルダ `data_dir` の [`FILE_NAME`]。
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self::new(data_dir.join(FILE_NAME))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 記録を読む。
    pub fn read(&self) -> Read {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Read::Missing,
            Err(e) => return Read::Broken(format!("読めない: {e}")),
        };
        parse(&bytes)
    }

    /// 記録を書く。フォルダがなければ作り、同じフォルダの一時ファイル（権限 0600）に書いてから置き換える。
    pub fn write(&self, record: &SessionRecord) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut bytes = serde_json::to_vec_pretty(record).map_err(io::Error::other)?;
        bytes.push(b'\n');
        let mut temp_name = std::ffi::OsString::from(".");
        temp_name.push(self.path.file_name().unwrap_or_default());
        temp_name.push(".tmp");
        let temp = self.path.with_file_name(temp_name);
        let written = (|| {
            let mut options = fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temp)?;
            // 前の一時ファイルが残っていたときも 0600 にする。
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
            }
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, &self.path)
        })();
        if written.is_err() {
            let _ = fs::remove_file(&temp);
        }
        written
    }

    /// 記録を消す。ないときは何もしない。
    pub fn remove(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

/// 記録の中身を読む。
pub fn parse(bytes: &[u8]) -> Read {
    let value: serde_json::Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(e) => return Read::Broken(format!("JSON として読めない: {e}")),
    };
    // 形より先に版を見る（版が違えば、形が違っても「版が違う」と記録に残す）。
    match value.get("version").and_then(serde_json::Value::as_u64) {
        Some(VERSION) => {}
        other => return Read::Broken(format!("version が {VERSION} でない: {other:?}")),
    }
    match serde_json::from_value(value) {
        Ok(record) => Read::Record(record),
        Err(e) => Read::Broken(format!("ウィンドウの記録の形でない: {e}")),
    }
}

/// 終了のしかた（`docs/spec/app.md` の「開き直すかどうか」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitChoice {
    /// Cmd+Q・Dock のメニューの「終了」・ログアウトや再起動。ウィンドウを残す設定に従う。
    Default,
    /// 「終了してウィンドウを保持」（設定が「閉じる」のときの Option+Cmd+Q）。
    KeepWindows,
    /// 「終了してすべてのウィンドウを閉じる」（設定が「残す」のときの Option+Cmd+Q）。
    CloseWindows,
}

impl QuitChoice {
    /// ウィンドウを残す設定が `keep_setting`（「残す」なら `true`）のときの、Option+Cmd+Q の終了。
    pub fn alternate(keep_setting: bool) -> Self {
        if keep_setting {
            Self::CloseWindows
        } else {
            Self::KeepWindows
        }
    }
}

/// Option+Cmd+Q の項目の名前（ウィンドウを残す設定が `keep_setting` のとき）。
pub fn alternate_quit_label(keep_setting: bool) -> &'static str {
    match QuitChoice::alternate(keep_setting) {
        QuitChoice::KeepWindows => "終了してウィンドウを保持",
        _ => "終了してすべてのウィンドウを閉じる",
    }
}

/// 正しい終了 `choice` のあとに開き直すか。`keep_setting` はその時点のウィンドウを残す設定（「残す」なら `true`）。
pub fn reopen_after_quit(choice: QuitChoice, keep_setting: bool) -> bool {
    match choice {
        QuitChoice::Default => keep_setting,
        QuitChoice::KeepWindows => true,
        QuitChoice::CloseWindows => false,
    }
}

/// 起動のとき: 記録を読み、開き直すなら記録を返す。開き直さないと決めた記録・読めない記録は消す
/// （`docs/spec/app.md` の「開き直すかどうか」）。`keep_setting` は起動した時点のウィンドウを残す設定。
pub fn startup(file: &SessionFile, keep_setting: bool) -> Option<SessionRecord> {
    let record = match file.read() {
        Read::Missing => return None,
        Read::Broken(reason) => {
            eprintln!(
                "読めないウィンドウの記録 {} を消す（{reason}）",
                file.path().display()
            );
            remove_logged(file);
            return None;
        }
        Read::Record(record) => record,
    };
    // `keepWindows` が `true` なら正しい終了で開き直すと決めた記録。`false` なら起動している間に書いた記録が残った
    // （正しく終わらなかった）ので、今の設定で決める。
    if record.keep_windows || keep_setting {
        return Some(record);
    }
    remove_logged(file);
    None
}

fn remove_logged(file: &SessionFile) {
    if let Err(e) = file.remove() {
        eprintln!("ウィンドウの記録 {} を消せない: {e}", file.path().display());
    }
}

/// 開き直すときに選ぶタブ。`kept` は記録のタブごとに開けたか。`selected` のタブを開けなければ、その右にあった最初の
/// 開けたタブを、右になければ左にあった最後の開けたタブを選ぶ（タブを閉じたときと同じ）。戻り値は開けたタブだけを
/// 並べた中の位置。開けたタブがなければ `None`。
pub fn selected_after_skips(selected: Option<usize>, kept: &[bool]) -> Option<usize> {
    let opened: Vec<usize> = (0..kept.len()).filter(|&i| kept[i]).collect();
    if opened.is_empty() {
        return None;
    }
    let selected = selected.unwrap_or(0).min(kept.len().saturating_sub(1));
    let index = opened
        .iter()
        .position(|&i| i >= selected)
        .unwrap_or(opened.len() - 1);
    Some(index)
}

/// 開き直すウィンドウの位置と大きさ。`frame` がどれかの画面の見える範囲 `work_areas` に収まればそのまま、収まらなければ
/// 大きさを `default_size` にして主の画面の見える範囲 `primary` の中央に置く（`primary` がなければ左上を原点にする）。
pub fn fit_frame(
    frame: Frame,
    work_areas: &[Frame],
    primary: Option<Frame>,
    default_size: (f64, f64),
) -> Frame {
    if work_areas.iter().any(|area| frame.is_within(area)) {
        return frame;
    }
    let (width, height) = default_size;
    let (x, y) = match primary {
        Some(area) => (
            area.x + (area.width - width) / 2.0,
            area.y + (area.height - height) / 2.0,
        ),
        None => (0.0, 0.0),
    };
    Frame {
        x,
        y,
        width,
        height,
    }
}

/// サイドバーの幅を下限・上限に収める。
pub fn clamp_sidebar_width(width: f64) -> f64 {
    if width.is_nan() {
        return SIDEBAR_MIN_WIDTH;
    }
    width.clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH)
}

/// 書く時点の記録を作る関数（呼ぶ側がウィンドウとタブから作る）。書くものがなければ `None`（書かない）。
pub type Snapshot = Arc<dyn Fn() -> Option<SessionRecord> + Send + Sync>;

/// この起動のウィンドウの記録を書く。`clone` しても同じものを指す。
#[derive(Clone)]
pub struct SessionWriter {
    shared: Arc<Shared>,
    tx: mpsc::UnboundedSender<DateTime<FixedOffset>>,
    /// 捨てると、待ち・書き込みのスレッドが終わる。
    _stop: Arc<oneshot::Sender<()>>,
}

impl fmt::Debug for SessionWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionWriter")
            .field("file", &self.shared.file)
            .finish_non_exhaustive()
    }
}

struct Shared {
    file: SessionFile,
    clock: Arc<dyn Clock>,
    snapshot: Snapshot,
    /// 正しい終了で最後に書いた・消した（それ以後は書かない）。書くのと終えるのを重ねないためのロックも兼ねる。
    finished: Mutex<bool>,
}

impl Shared {
    fn finished(&self) -> MutexGuard<'_, bool> {
        self.finished.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 今の記録を書く。正しい終了のあとなら書かない。
    fn write_now(&self) {
        // 記録はロックの外で作る（作る側がウィンドウの状態を読むのに待つことがあるため）。
        let Some(record) = (self.snapshot)() else {
            return;
        };
        let finished = self.finished();
        if *finished {
            return;
        }
        if let Err(e) = self.file.write(&record) {
            eprintln!(
                "ウィンドウの記録 {} を書けない: {e}",
                self.file.path().display()
            );
        }
    }
}

impl SessionWriter {
    /// `file` に書き始める。待つのに `clock` を、書く記録を作るのに `snapshot` を使う。待ち・書き込みのスレッドを
    /// 作れなければエラー。
    pub fn start(file: SessionFile, clock: Arc<dyn Clock>, snapshot: Snapshot) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            file,
            clock,
            snapshot,
            finished: Mutex::new(false),
        });
        let (tx, rx) = mpsc::unbounded_channel();
        let (stop_tx, stop_rx) = oneshot::channel::<()>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let worker = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("session".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(()));
                runtime.block_on(async move {
                    tokio::select! {
                        () = run(rx, worker) => {}
                        _ = stop_rx => {}
                    }
                });
            })?;
        ready_rx
            .recv()
            .map_err(|_| io::Error::other("ウィンドウの記録のスレッドが始まらない"))??;
        Ok(Self {
            shared,
            tx,
            _stop: Arc::new(stop_tx),
        })
    }

    /// 記録のファイル。
    pub fn file(&self) -> &SessionFile {
        &self.shared.file
    }

    /// ウィンドウ・タブ・表示の状態が今変わった。[`DELAY`] たっても次に変わらなければ書く。
    pub fn touch(&self) {
        let _ = self.tx.send(self.shared.clock.now());
    }

    /// 正しい終了: `keep` なら今の記録を `keepWindows` を `true` にして書き、そうでなければ記録を消す。それ以後は
    /// 書かない。2 回目からは何もしない。
    pub fn finish(&self, keep: bool) {
        let record = keep.then(|| (self.shared.snapshot)()).flatten();
        let mut finished = self.shared.finished();
        if *finished {
            return;
        }
        *finished = true;
        let file = &self.shared.file;
        let result = match record {
            Some(mut record) => {
                record.keep_windows = true;
                file.write(&record)
            }
            None => file.remove(),
        };
        if let Err(e) = result {
            eprintln!(
                "終了のときにウィンドウの記録 {} を書けない・消せない: {e}",
                file.path().display()
            );
        }
    }

    /// 正しい終了のあとか。
    pub fn is_finished(&self) -> bool {
        *self.shared.finished()
    }
}

/// 待ちと書き込み。最後に変わった時刻から [`DELAY`] たったら書く。
async fn run(mut rx: mpsc::UnboundedReceiver<DateTime<FixedOffset>>, shared: Arc<Shared>) {
    let mut deadline: Option<clock::Sleep> = None;
    loop {
        let changed = match deadline.as_mut() {
            Some(sleep) => tokio::select! {
                biased;
                changed = rx.recv() => changed,
                () = sleep => {
                    deadline = None;
                    shared.write_now();
                    continue;
                }
            },
            None => rx.recv().await,
        };
        match changed {
            // 届くのが遅れても、変わった時刻から数える。
            Some(at) => deadline = Some(shared.clock.sleep_until(at + DELAY)),
            None => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use serde_json::json;

    use super::*;
    use crate::clock::ManualClock;

    fn tab(path: &str) -> TabRecord {
        TabRecord {
            path: path.into(),
            encoding: "UTF-8".into(),
            cursor_line: 1,
            cursor_column: 1,
            top_line: 1,
            view: TabView::Editor,
        }
    }

    fn record(paths: &[&str]) -> SessionRecord {
        SessionRecord {
            version: VERSION,
            keep_windows: false,
            windows: vec![WindowRecord {
                frame: Frame {
                    x: 100.0,
                    y: 80.0,
                    width: 1000.0,
                    height: 700.0,
                },
                tabs: paths.iter().map(|p| tab(p)).collect(),
                selected: Some(0),
                right_pane: None,
                folder: None,
            }],
        }
    }

    #[test]
    fn spec_の形で書いて読み直せる() {
        let mut r = record(&["/a.md"]);
        r.windows[0].right_pane = Some(RightPane::AgentEdits);
        r.windows[0].tabs[0].view = TabView::Split;
        r.windows[0].folder = Some(FolderRecord {
            path: "/notes".into(),
            sidebar_width: 300.0,
            expanded: vec!["/notes/sub".into()],
        });
        let value = serde_json::to_value(&r).unwrap();
        assert_eq!(
            value,
            json!({
                "version": 1,
                "keepWindows": false,
                "windows": [{
                    "frame": {"x": 100.0, "y": 80.0, "width": 1000.0, "height": 700.0},
                    "tabs": [{
                        "path": "/a.md", "encoding": "UTF-8", "cursorLine": 1, "cursorColumn": 1,
                        "topLine": 1, "view": "split"
                    }],
                    "selected": 0,
                    "rightPane": "agentEdits",
                    "folder": {"path": "/notes", "sidebarWidth": 300.0, "expanded": ["/notes/sub"]}
                }]
            })
        );
        assert_eq!(parse(&serde_json::to_vec(&r).unwrap()), Read::Record(r));
    }

    #[test]
    fn 読めない記録_版の違う記録_形の違う記録は壊れているとする() {
        assert!(matches!(parse(b"{x"), Read::Broken(_)));
        let mut value = serde_json::to_value(record(&["/a.md"])).unwrap();
        value["version"] = json!(2);
        assert!(matches!(
            parse(&serde_json::to_vec(&value).unwrap()),
            Read::Broken(_)
        ));
        // null を許す項目も、ないのは許さない。
        let mut value = serde_json::to_value(record(&["/a.md"])).unwrap();
        value["windows"][0]
            .as_object_mut()
            .unwrap()
            .remove("folder");
        assert!(matches!(
            parse(&serde_json::to_vec(&value).unwrap()),
            Read::Broken(_)
        ));
        let mut value = serde_json::to_value(record(&["/a.md"])).unwrap();
        value["windows"][0]["tabs"][0]["cursorLine"] = json!("1");
        assert!(matches!(
            parse(&serde_json::to_vec(&value).unwrap()),
            Read::Broken(_)
        ));
        let mut value = serde_json::to_value(record(&["/a.md"])).unwrap();
        value["windows"][0]["tabs"][0]["view"] = json!("graph");
        assert!(matches!(
            parse(&serde_json::to_vec(&value).unwrap()),
            Read::Broken(_)
        ));
    }

    #[test]
    fn 書いた記録は_0600_で読み直せ_消せる() {
        let dir = tempfile::tempdir().unwrap();
        let file = SessionFile::in_data_dir(&dir.path().join("app"));
        assert_eq!(file.read(), Read::Missing);
        file.write(&record(&["/a.md"])).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(file.path()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert_eq!(file.read(), Read::Record(record(&["/a.md"])));
        file.remove().unwrap();
        file.remove().unwrap();
        assert_eq!(file.read(), Read::Missing);
    }

    #[test]
    fn 終了のしかたと設定で開き直すかを決める() {
        assert!(reopen_after_quit(QuitChoice::Default, true));
        assert!(!reopen_after_quit(QuitChoice::Default, false));
        assert!(reopen_after_quit(QuitChoice::KeepWindows, false));
        assert!(!reopen_after_quit(QuitChoice::CloseWindows, true));
        assert_eq!(QuitChoice::alternate(false), QuitChoice::KeepWindows);
        assert_eq!(QuitChoice::alternate(true), QuitChoice::CloseWindows);
        assert_eq!(alternate_quit_label(false), "終了してウィンドウを保持");
        assert_eq!(
            alternate_quit_label(true),
            "終了してすべてのウィンドウを閉じる"
        );
    }

    #[test]
    fn 起動のときは正しい終了の記録か設定が残すなら開き直す() {
        let dir = tempfile::tempdir().unwrap();
        let file = SessionFile::in_data_dir(dir.path());
        assert_eq!(startup(&file, true), None);

        let mut kept = record(&["/a.md"]);
        kept.keep_windows = true;
        file.write(&kept).unwrap();
        assert_eq!(startup(&file, false), Some(kept));
        assert!(file.path().exists());

        // 起動している間に書いた記録（正しく終わらなかった）。
        file.write(&record(&["/a.md"])).unwrap();
        assert_eq!(startup(&file, true), Some(record(&["/a.md"])));
        assert_eq!(startup(&file, false), None);
        assert!(!file.path().exists());

        fs::write(file.path(), b"{x").unwrap();
        assert_eq!(startup(&file, true), None);
        assert!(!file.path().exists());
    }

    #[test]
    fn 選んでいたタブを開けなければ右の_なければ左のタブを選ぶ() {
        assert_eq!(selected_after_skips(Some(1), &[true, true]), Some(1));
        assert_eq!(selected_after_skips(Some(1), &[true, false]), Some(0));
        assert_eq!(selected_after_skips(Some(1), &[true, false, true]), Some(1));
        assert_eq!(selected_after_skips(Some(0), &[false, true, true]), Some(0));
        assert_eq!(selected_after_skips(Some(2), &[true, true, false]), Some(1));
        assert_eq!(selected_after_skips(Some(0), &[false, false]), None);
        assert_eq!(selected_after_skips(None, &[]), None);
        assert_eq!(selected_after_skips(Some(9), &[true, true]), Some(1));
    }

    const SCREEN: Frame = Frame {
        x: 0.0,
        y: 25.0,
        width: 1440.0,
        height: 875.0,
    };

    #[test]
    fn 画面に収まらない枠は既定の大きさで主の画面の中央に置く() {
        let inside = Frame {
            x: 100.0,
            y: 80.0,
            width: 1000.0,
            height: 700.0,
        };
        assert_eq!(
            fit_frame(inside, &[SCREEN], Some(SCREEN), (960.0, 720.0)),
            inside
        );
        let far = Frame {
            x: 20000.0,
            y: 20000.0,
            width: 800.0,
            height: 600.0,
        };
        assert_eq!(
            fit_frame(far, &[SCREEN], Some(SCREEN), (960.0, 720.0)),
            Frame {
                x: 240.0,
                y: 102.5,
                width: 960.0,
                height: 720.0
            }
        );
        // 2 つ目の画面に収まれば、そのまま。
        let second = Frame {
            x: 1440.0,
            ..SCREEN
        };
        let on_second = Frame {
            x: 1500.0,
            ..inside
        };
        assert_eq!(
            fit_frame(on_second, &[SCREEN, second], Some(SCREEN), (960.0, 720.0)),
            on_second
        );
        // はみ出していれば収まらない。
        let across = Frame {
            x: 1000.0,
            ..inside
        };
        assert_eq!(
            fit_frame(across, &[SCREEN], Some(SCREEN), (1200.0, 800.0)).width,
            1200.0
        );
    }

    #[test]
    fn サイドバーの幅は_160_から_480_に収める() {
        assert_eq!(clamp_sidebar_width(300.0), 300.0);
        assert_eq!(clamp_sidebar_width(10.0), 160.0);
        assert_eq!(clamp_sidebar_width(900.0), 480.0);
        assert_eq!(clamp_sidebar_width(f64::NAN), 160.0);
    }

    /// 書いた記録が `want` になるまで（実時間で）待つ。
    fn wait_for(file: &SessionFile, want: impl Fn(&Read) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if want(&file.read()) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    fn writer(dir: &Path, paths: Arc<Mutex<Vec<String>>>) -> (SessionWriter, ManualClock) {
        let clock = ManualClock::at("2026-11-29T10:00:00+09:00");
        let snapshot: Snapshot = Arc::new(move || {
            let paths = paths.lock().unwrap().clone();
            let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
            Some(record(&refs))
        });
        let writer = SessionWriter::start(
            SessionFile::in_data_dir(dir),
            Arc::new(clock.clone()),
            snapshot,
        )
        .unwrap();
        (writer, clock)
    }

    /// 待ちが始まるまで（実時間で）待つ。
    fn wait_waiting(clock: &ManualClock, n: usize) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while clock.waiting() != n && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(clock.waiting(), n);
    }

    #[test]
    fn 最後に変わってから_1_秒たったら書き_その間に変われば待ち直す() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Arc::new(Mutex::new(vec!["/a.md".to_owned()]));
        let (writer, clock) = writer(dir.path(), Arc::clone(&paths));
        writer.touch();
        wait_waiting(&clock, 1);
        clock.advance(Duration::from_millis(600));
        paths.lock().unwrap().push("/b.md".into());
        writer.touch();
        clock.advance(Duration::from_millis(600));
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(writer.file().read(), Read::Missing);
        clock.advance(Duration::from_millis(400));
        assert!(wait_for(writer.file(), |read| {
            *read == Read::Record(record(&["/a.md", "/b.md"]))
        }));
    }

    #[test]
    fn 正しい終了では残すなら_keep_windows_を付けて書き_残さないなら消し_以後は書かない() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Arc::new(Mutex::new(vec!["/a.md".to_owned()]));
        let (writer, clock) = writer(dir.path(), Arc::clone(&paths));
        writer.finish(true);
        let mut kept = record(&["/a.md"]);
        kept.keep_windows = true;
        assert_eq!(writer.file().read(), Read::Record(kept.clone()));
        assert!(writer.is_finished());
        // 終えたあとの変更は書かない。消すのも 2 回目は何もしない。
        writer.touch();
        wait_waiting(&clock, 1);
        clock.advance(DELAY);
        writer.finish(false);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(writer.file().read(), Read::Record(kept));

        let other = tempfile::tempdir().unwrap();
        let (writer, _clock) = writer_with_file(other.path());
        writer.finish(false);
        assert_eq!(writer.file().read(), Read::Missing);
    }

    fn writer_with_file(dir: &Path) -> (SessionWriter, ManualClock) {
        let file = SessionFile::in_data_dir(dir);
        file.write(&record(&["/old.md"])).unwrap();
        writer(dir, Arc::new(Mutex::new(vec!["/a.md".to_owned()])))
    }
}
