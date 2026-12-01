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
//! 書く時点の記録の組み立て（[`snapshot`]）と、開き直すタブの文書を開いて控えと突き合わせること（[`plan_reopen`]）も
//! ここに置く。Tauri には依存しない。ウィンドウの位置を読む・ウィンドウを作るのは `src-tauri/src/relaunch.rs`。

use crate::i18n::t;
use std::{
    collections::{HashMap, HashSet},
    fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Deserializer, Serialize};
use tokio::sync::{mpsc, oneshot};

use crate::{
    clock::{self, Clock},
    document::{self, Registry},
    folders::{self, FOLDER_WINDOW_SIZE},
    recovery::Backup,
    settings::ChatPanelSettings,
    sync::DocumentWindows,
    tabs::TabWindow,
    text::Charset,
};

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
    /// チャットの欄の出す・隠すと幅。前の版の記録にはない。ない・形が違うときは `None`（記録は捨てず、そのウィンドウの
    /// 欄だけを設定ファイルの値にする。`docs/spec/app.md` の「開き直す」）。
    #[serde(
        default,
        deserialize_with = "lenient_chat_panel",
        skip_serializing_if = "Option::is_none"
    )]
    pub chat_panel: Option<ChatPanelSettings>,
}

/// `chatPanel` を読む。形が違っても記録の全体を壊れたものにせず `None` にする。
fn lenient_chat_panel<'de, D>(deserializer: D) -> Result<Option<ChatPanelSettings>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(ChatPanelSettings::from_value(&value))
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
        QuitChoice::KeepWindows => t("menu.app.quitKeepWindows"),
        _ => t("menu.app.quitCloseWindows"),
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
/// 画面の一覧 `work_areas` が空のとき（画面が眠っている・ロックされているときに macOS が画面の一覧を返さないことがある）は、
/// `primary` を画面の一覧として扱う。
pub fn fit_frame(
    frame: Frame,
    work_areas: &[Frame],
    primary: Option<Frame>,
    default_size: (f64, f64),
) -> Frame {
    let fits = if work_areas.is_empty() {
        primary.is_some_and(|area| frame.is_within(&area))
    } else {
        work_areas.iter().any(|area| frame.is_within(area))
    };
    if fits {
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

/// 文書のウィンドウの既定の大きさ（幅, 高さ。論理ピクセル）。
pub const DOCUMENT_WINDOW_SIZE: (f64, f64) = (960.0, 720.0);

/// サイドバーの幅の既定（px。`src/folders/sidebar.ts` の `SIDEBAR_DEFAULT_WIDTH`）。
pub const SIDEBAR_DEFAULT_WIDTH: f64 = 240.0;

/// 画面が知らせる、1 つのタブの表示の状態。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabScreen {
    pub cursor_line: u64,
    pub cursor_column: u64,
    pub top_line: u64,
    pub view: TabView,
}

impl Default for TabScreen {
    fn default() -> Self {
        Self {
            cursor_line: 1,
            cursor_column: 1,
            top_line: 1,
            view: TabView::Editor,
        }
    }
}

impl From<&TabRecord> for TabScreen {
    fn from(tab: &TabRecord) -> Self {
        Self {
            cursor_line: tab.cursor_line,
            cursor_column: tab.cursor_column,
            top_line: tab.top_line,
            view: tab.view,
        }
    }
}

/// 1 つの文書のウィンドウの、記録に書く位置と表示の状態（OS のウィンドウと画面が知らせたもの）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowScreen {
    /// ウィンドウの左上の位置（外側）と中身の大きさ。まだ測っていなければ `None`。
    pub frame: Option<Frame>,
    /// 文書の ID からタブの表示の状態。
    pub tabs: HashMap<String, TabScreen>,
    pub right_pane: Option<RightPane>,
    /// フォルダのウィンドウのサイドバーの幅（px）。
    pub sidebar_width: Option<f64>,
    /// フォルダのウィンドウの、見えている開いたフォルダ。
    pub expanded: Vec<String>,
    /// チャットの欄の出す・隠すと幅。画面がまだ知らせていなければ `None`。
    pub chat_panel: Option<ChatPanelSettings>,
}

/// 今の文書のウィンドウ `windows`（前面から順）とタブから、書く時点の記録を作る（`keepWindows` は `false`）。
/// タブのパスと文字コードは `documents` の文書から、位置と表示の状態は `screen_of`（ウィンドウのラベルから）から取る。
/// 文書がもうないタブ・パスが UTF-8 でないタブは書かない。タブもフォルダもないウィンドウは書かない。
pub fn snapshot<'a>(
    windows: impl IntoIterator<Item = &'a TabWindow>,
    documents: &DocumentWindows,
    mut screen_of: impl FnMut(&str) -> WindowScreen,
) -> SessionRecord {
    let records = windows
        .into_iter()
        .filter_map(|window| {
            let screen = screen_of(window.label());
            window_record(window, documents, screen)
        })
        .collect();
    SessionRecord {
        version: VERSION,
        keep_windows: false,
        windows: records,
    }
}

fn window_record(
    window: &TabWindow,
    documents: &DocumentWindows,
    screen: WindowScreen,
) -> Option<WindowRecord> {
    let selected = window.selected();
    let mut tabs = Vec::new();
    let mut selected_index = None;
    // 選んでいるタブを書かなかった（名称未設定の文書など）ときは、その右の最初の書いたタブ、なければ左の最後のタブを選ぶ。
    let mut selected_skipped = false;
    for id in window.tabs() {
        let is_selected = selected == Some(id.as_str());
        // 名称未設定の文書（パスがない）のタブは書かない（`docs/spec/app.md` の「ウィンドウの記録」）。
        let Some(path) = documents.document(id).and_then(|document| document.path()) else {
            selected_skipped |= is_selected;
            continue;
        };
        let Some(path) = path.to_str() else {
            eprintln!("{} はパスが UTF-8 でないので記録しない", path.display());
            selected_skipped |= is_selected;
            continue;
        };
        let encoding = documents
            .save_status(id)
            .map(|status| status.encoding)
            .unwrap_or_else(|| Charset::UTF_8.name().to_owned());
        let shown = screen.tabs.get(id).copied().unwrap_or_default();
        if is_selected || (selected_skipped && selected_index.is_none()) {
            selected_index = Some(tabs.len());
            selected_skipped = false;
        }
        tabs.push(TabRecord {
            path: path.to_owned(),
            encoding,
            cursor_line: shown.cursor_line,
            cursor_column: shown.cursor_column,
            top_line: shown.top_line,
            view: shown.view,
        });
    }
    let folder = window.folder().and_then(|folder| match folder.to_str() {
        Some(path) => Some(FolderRecord {
            path: path.to_owned(),
            sidebar_width: screen.sidebar_width.unwrap_or(SIDEBAR_DEFAULT_WIDTH),
            expanded: screen.expanded.clone(),
        }),
        None => {
            eprintln!("{} はパスが UTF-8 でないので記録しない", folder.display());
            None
        }
    });
    if tabs.is_empty() && folder.is_none() {
        return None;
    }
    let (width, height) = default_size(folder.is_some());
    Some(WindowRecord {
        frame: screen.frame.unwrap_or(Frame {
            x: 0.0,
            y: 0.0,
            width,
            height,
        }),
        selected: selected_index.or_else(|| match tabs.len() {
            0 => None,
            n if selected_skipped => Some(n - 1),
            _ => Some(0),
        }),
        tabs,
        right_pane: screen.right_pane,
        folder,
        chat_panel: screen.chat_panel,
    })
}

/// 文書のウィンドウ（`folder` ならフォルダのウィンドウ）の既定の大きさ。
pub fn default_size(folder: bool) -> (f64, f64) {
    if folder {
        FOLDER_WINDOW_SIZE
    } else {
        DOCUMENT_WINDOW_SIZE
    }
}

/// 開き直したウィンドウの画面に戻す表示の状態（`window_restore_state` の戻り値）。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowRestore {
    pub tabs: Vec<TabRestore>,
    pub right_pane: Option<RightPane>,
    pub sidebar_width: Option<f64>,
    pub expanded: Vec<String>,
    /// チャットの欄。記録にない・形が違うときは `None`（画面は設定ファイルの値にする）。
    pub chat_panel: Option<ChatPanelSettings>,
}

/// 開き直したタブの画面に戻す表示の状態。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabRestore {
    pub document_id: String,
    pub cursor_line: u64,
    pub cursor_column: u64,
    pub top_line: u64,
    pub view: TabView,
}

/// 開き直す 1 つのウィンドウ（開けたタブの文書を開いたあと）。
#[derive(Debug, Clone, PartialEq)]
pub struct PlannedWindow {
    /// 記録のウィンドウ。
    pub record: WindowRecord,
    /// 開けたタブの文書の ID と、そのタブの記録（左から順）。
    pub tabs: Vec<(String, TabRecord)>,
    /// 選ぶタブ（`tabs` の中の位置）。
    pub selected: usize,
    /// フォルダのウィンドウにするなら、開いたフォルダ（解決した先）。
    pub folder: Option<PathBuf>,
}

impl PlannedWindow {
    /// タブの文書の ID（左から順）。
    pub fn documents(&self) -> Vec<String> {
        self.tabs.iter().map(|(id, _)| id.clone()).collect()
    }

    /// ウィンドウの既定の大きさ（記録の位置と大きさがどの画面にも収まらないとき）。
    pub fn default_size(&self) -> (f64, f64) {
        default_size(self.folder.is_some())
    }

    /// 開き直したウィンドウの、記録に書く位置と表示の状態（画面が知らせ直すまでの値）。`frame` は開いた位置と大きさ。
    pub fn screen(&self, frame: Frame) -> WindowScreen {
        let restore = self.restore();
        WindowScreen {
            frame: Some(frame),
            tabs: self
                .tabs
                .iter()
                .map(|(id, tab)| (id.clone(), TabScreen::from(tab)))
                .collect(),
            right_pane: restore.right_pane,
            sidebar_width: restore.sidebar_width,
            expanded: restore.expanded,
            chat_panel: restore.chat_panel,
        }
    }

    /// 画面に戻す表示の状態。サイドバーの幅と開いた行は、フォルダのウィンドウにするときだけ戻す。
    pub fn restore(&self) -> WindowRestore {
        let folder = self
            .record
            .folder
            .as_ref()
            .filter(|_| self.folder.is_some());
        WindowRestore {
            tabs: self
                .tabs
                .iter()
                .map(|(id, tab)| TabRestore {
                    document_id: id.clone(),
                    cursor_line: tab.cursor_line,
                    cursor_column: tab.cursor_column,
                    top_line: tab.top_line,
                    view: tab.view,
                })
                .collect(),
            right_pane: self.record.right_pane,
            sidebar_width: folder.map(|f| clamp_sidebar_width(f.sidebar_width)),
            expanded: folder.map(|f| f.expanded.clone()).unwrap_or_default(),
            chat_panel: self.record.chat_panel.map(ChatPanelSettings::clamped),
        }
    }
}

/// 記録を開き直す計画（[`plan_reopen`]）。
#[derive(Debug, Default)]
pub struct ReopenPlan {
    /// 開き直すウィンドウ（記録の前面から順）。ウィンドウは奥のものから作る。
    pub windows: Vec<PlannedWindow>,
    /// 開き直すタブの文書に入れた控えの、控えのパスから文書の ID（[`crate::recovery::restore_backups`] に渡す）。
    pub in_place: HashMap<PathBuf, String>,
}

/// 記録 `record` のウィンドウのタブの文書を開き、開き直すウィンドウを決める（`docs/spec/app.md` の「開き直す」）。
/// 文書は前面のウィンドウから、タブは左から開く（文書の ID はこの順に振る）。同じパスのタブ・同じフォルダのフォルダの
/// ウィンドウが記録に 2 つ以上あれば、前面に近い方だけを開く。開けないタブはダイアログを出さずに飛ばす。
///
/// `backups`（「復元」を押したときの控え）のうち、開き直すタブのパス（ファイルがあるもの）の控えは、そのタブの文書を
/// 控えから開く（`docs/spec/files.md` の「復元」・`docs/adr/2026-11-29-recovery-prompt-before-reopening-windows.md`）。
/// ほかの控えは、ウィンドウを作ったあとに [`crate::recovery::restore_backups`] で開く。
pub fn plan_reopen(
    documents: &DocumentWindows,
    registry: &Registry,
    record: &SessionRecord,
    backups: &[Backup],
) -> ReopenPlan {
    let mut backup_of: HashMap<PathBuf, &Backup> = backups
        .iter()
        .map(|backup| (document::resolve(&backup.document_path()), backup))
        .collect();
    let mut in_place = HashMap::new();
    let mut folders_seen = HashSet::new();
    let mut windows = Vec::new();
    for window in &record.windows {
        let folder = window.folder.as_ref().and_then(|folder| {
            match folders::resolve(Path::new(&folder.path)) {
                Ok(resolved) if folders_seen.insert(resolved.clone()) => Some(resolved),
                Ok(_) => None,
                Err(e) => {
                    eprintln!("開き直すフォルダ {} を開けない: {e}", folder.path);
                    None
                }
            }
        });
        let mut kept = Vec::new();
        let mut tabs = Vec::new();
        for tab in &window.tabs {
            let path = Path::new(&tab.path);
            let resolved = document::resolve(path);
            let opened = match backup_of.get(&resolved).copied() {
                Some(backup) if path.is_file() => {
                    backup_of.remove(&resolved);
                    documents.restore(registry, backup).inspect(|opened| {
                        in_place.insert(backup.document_path(), opened.label.clone());
                    })
                }
                _ => documents.open_preferring(registry, path, Charset::from_name(&tab.encoding)),
            };
            match opened {
                Ok(opened) if opened.new => {
                    kept.push(true);
                    tabs.push((opened.label, tab.clone()));
                }
                Ok(_) => kept.push(false),
                Err(e) => {
                    eprintln!("開き直すタブ {} を開けない: {e}", tab.path);
                    kept.push(false);
                }
            }
        }
        let selected = selected_after_skips(window.selected, &kept).unwrap_or(0);
        windows.push(PlannedWindow {
            record: window.clone(),
            tabs,
            selected,
            folder,
        });
    }
    ReopenPlan { windows, in_place }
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
                chat_panel: None,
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
    fn チャットの欄は_chat_panel_に書き_ないか形が違えば記録を壊さずに読まない() {
        let mut r = record(&["/a.md"]);
        r.windows[0].chat_panel = Some(ChatPanelSettings {
            open: true,
            width: 420,
        });
        let value = serde_json::to_value(&r).unwrap();
        assert_eq!(
            value["windows"][0]["chatPanel"],
            json!({"open": true, "width": 420})
        );
        assert_eq!(parse(&serde_json::to_vec(&r).unwrap()), Read::Record(r));

        // 前の版の記録（chatPanel がない）と形の違う chatPanel は、そのウィンドウの欄だけを読まない。
        let old = serde_json::to_value(record(&["/a.md"])).unwrap();
        assert!(old["windows"][0].get("chatPanel").is_none());
        assert_eq!(
            parse(&serde_json::to_vec(&old).unwrap()),
            Read::Record(record(&["/a.md"]))
        );
        for bad in [
            json!(null),
            json!("open"),
            json!({"open": 1, "width": 420}),
            json!({"open": true, "width": 420.5}),
        ] {
            let mut value = old.clone();
            value["windows"][0]["chatPanel"] = bad.clone();
            assert_eq!(
                parse(&serde_json::to_vec(&value).unwrap()),
                Read::Record(record(&["/a.md"])),
                "{bad}"
            );
        }
        // 幅は 280〜640 に収める。
        let mut value = old.clone();
        value["windows"][0]["chatPanel"] = json!({"open": true, "width": 1000});
        let Read::Record(read) = parse(&serde_json::to_vec(&value).unwrap()) else {
            panic!("読める");
        };
        assert_eq!(read.windows[0].chat_panel.unwrap().width, 640);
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
    fn 画面の一覧が空なら主の画面に収まるかで決める() {
        let inside = Frame {
            x: 100.0,
            y: 80.0,
            width: 1000.0,
            height: 700.0,
        };
        assert_eq!(fit_frame(inside, &[], Some(SCREEN), (960.0, 720.0)), inside);
        let far = Frame {
            x: 20000.0,
            ..inside
        };
        assert_eq!(
            fit_frame(far, &[], Some(SCREEN), (960.0, 720.0)),
            Frame {
                x: 240.0,
                y: 102.5,
                width: 960.0,
                height: 720.0
            }
        );
        // 主の画面も分からなければ、既定の大きさで左上に置く。
        assert_eq!(
            fit_frame(inside, &[], None, (960.0, 720.0)),
            Frame {
                x: 0.0,
                y: 0.0,
                width: 960.0,
                height: 720.0
            }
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

    /// 開き直すタブの計画と控えの突き合わせのための、ファイルを置いたフォルダ。
    struct Files {
        dir: tempfile::TempDir,
    }

    impl Files {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().unwrap(),
            }
        }

        fn root(&self) -> PathBuf {
            fs::canonicalize(self.dir.path()).unwrap()
        }

        fn write(&self, name: &str, content: &str) -> PathBuf {
            let path = self.root().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, content).unwrap();
            path
        }
    }

    fn window_of(paths: &[&Path], selected: Option<usize>) -> WindowRecord {
        WindowRecord {
            frame: Frame {
                x: 100.0,
                y: 80.0,
                width: 1000.0,
                height: 700.0,
            },
            tabs: paths.iter().map(|p| tab(p.to_str().unwrap())).collect(),
            selected,
            right_pane: None,
            folder: None,
            chat_panel: None,
        }
    }

    fn session(windows: Vec<WindowRecord>) -> SessionRecord {
        SessionRecord {
            version: VERSION,
            keep_windows: true,
            windows,
        }
    }

    fn backup(path: &Path, last_written: &str, content: &str, updated_at: &str) -> Backup {
        Backup {
            version: crate::recovery::VERSION,
            path: path.to_str().unwrap().to_owned(),
            content: content.to_owned(),
            last_written: last_written.to_owned(),
            line_ending: crate::recovery::BackupLineEnding::Lf,
            bom: false,
            encoding: Some("UTF-8".to_owned()),
            updated_at: updated_at.to_owned(),
        }
    }

    #[test]
    fn 開き直すタブのパスの控えはそのタブの文書を控えから開き_文書の_id_は開き直す順のまま() {
        let files = Files::new();
        let a = files.write("a.md", "一\n二\n");
        let b = files.write("b.md", "四\n");
        let c = files.write("c.md", "c\n");
        let documents = DocumentWindows::new().without_watching();
        let registry = Registry::new();
        // 記録のパスは `.` を含んでいても、控えのパス（解決した先）と同じ文書として突き合わせる。
        let dotted = files.root().join(".").join("a.md");
        let record = session(vec![
            window_of(&[&b], Some(0)),
            window_of(&[&dotted, &c], Some(0)),
        ]);
        let found = [backup(
            &a,
            "一\n二\n",
            "一\n二\n三",
            "2026-11-29T10:00:00+09:00",
        )];
        let plan = plan_reopen(&documents, &registry, &record, &found);

        let ids: Vec<Vec<String>> = plan.windows.iter().map(PlannedWindow::documents).collect();
        assert_eq!(
            ids,
            vec![
                vec!["doc-1".to_owned()],
                vec!["doc-2".to_owned(), "doc-3".to_owned()]
            ],
            "前面のウィンドウから、タブは左から ID を振る"
        );
        assert_eq!(
            plan.in_place,
            HashMap::from([(a.clone(), "doc-2".to_owned())])
        );
        assert_eq!(documents.document("doc-2").unwrap().content(), "一\n二\n三");
        assert!(documents.save_status("doc-2").unwrap().dirty);
        assert_eq!(documents.document("doc-3").unwrap().content(), "c\n");
        assert_eq!(documents.labels().len(), 3, "同じパスの文書を 2 つ開かない");

        // ほかの控えはない。開き直したタブの控えは開かず、いちばん新しい控えの文書（そのタブ）を選ぶ。
        let restored =
            crate::recovery::restore_backups(&documents, &registry, &found, &plan.in_place);
        assert!(restored.opened.is_empty());
        assert_eq!(restored.newest.as_deref(), Some("doc-2"));
        assert!(documents.take_restored("doc-2"));
        assert_eq!(documents.labels().len(), 3);
    }

    #[test]
    fn 開き直すタブにないパスとファイルがない控えは開き直したあとに新しく開き_いちばん新しい控えを選ぶ()
     {
        let files = Files::new();
        let a = files.write("a.md", "一\n");
        let gone = files.root().join("gone.md");
        let other = files.write("other.md", "o\n");
        let documents = DocumentWindows::new().without_watching();
        let registry = Registry::new();
        let record = session(vec![window_of(&[&gone, &a], Some(0))]);
        // 新しい順。`gone.md` はファイルがないので、開き直すタブ（開けずに飛ばす）ではなく控えから開く。
        let found = [
            backup(&gone, "", "消えた\n", "2026-11-29T10:00:02+09:00"),
            backup(&other, "o\n", "o\n追記", "2026-11-29T10:00:01+09:00"),
            backup(&a, "一\n", "一\n二", "2026-11-29T10:00:00+09:00"),
        ];
        let plan = plan_reopen(&documents, &registry, &record, &found);
        assert_eq!(plan.windows.len(), 1);
        assert_eq!(plan.windows[0].documents(), vec!["doc-1".to_owned()]);
        assert_eq!(
            plan.windows[0].selected, 0,
            "開けなかったタブの右のタブを選ぶ"
        );
        assert_eq!(
            plan.in_place,
            HashMap::from([(a.clone(), "doc-1".to_owned())])
        );

        let restored =
            crate::recovery::restore_backups(&documents, &registry, &found, &plan.in_place);
        let opened: Vec<(String, PathBuf)> = restored
            .opened
            .iter()
            .map(|w| (w.label.clone(), w.document.path().unwrap()))
            .collect();
        assert_eq!(
            opened,
            vec![
                ("doc-2".to_owned(), gone.clone()),
                ("doc-3".to_owned(), other)
            ]
        );
        assert!(restored.failed.is_empty());
        assert_eq!(restored.newest.as_deref(), Some("doc-2"));
        assert_eq!(documents.document("doc-2").unwrap().content(), "消えた\n");
        assert_eq!(documents.document("doc-1").unwrap().content(), "一\n二");
    }

    #[test]
    fn 復元しないときは控えを入れず_同じパスのタブと同じフォルダのウィンドウは前面に近い方だけを開く()
     {
        let files = Files::new();
        let a = files.write("notes/a.md", "一\n");
        let notes = files.root().join("notes");
        let documents = DocumentWindows::new().without_watching();
        let registry = Registry::new();
        let mut front = window_of(&[&a], Some(0));
        front.folder = Some(FolderRecord {
            path: notes.to_str().unwrap().to_owned(),
            sidebar_width: 1000.0,
            expanded: vec![notes.join("sub").to_str().unwrap().to_owned()],
        });
        front.right_pane = Some(RightPane::Comments);
        front.chat_panel = Some(ChatPanelSettings {
            open: true,
            width: 420,
        });
        let mut back = window_of(&[&a], Some(0));
        back.folder = front.folder.clone();
        let plan = plan_reopen(&documents, &registry, &session(vec![front, back]), &[]);
        assert!(plan.in_place.is_empty());
        assert_eq!(plan.windows[0].folder.as_deref(), Some(notes.as_path()));
        assert_eq!(plan.windows[0].documents(), vec!["doc-1".to_owned()]);
        assert_eq!(plan.windows[1].folder, None);
        assert!(plan.windows[1].documents().is_empty());
        assert_eq!(plan.windows[0].default_size(), FOLDER_WINDOW_SIZE);
        assert_eq!(plan.windows[1].default_size(), DOCUMENT_WINDOW_SIZE);

        let restore = plan.windows[0].restore();
        assert_eq!(restore.sidebar_width, Some(SIDEBAR_MAX_WIDTH));
        assert_eq!(restore.expanded.len(), 1);
        assert_eq!(restore.right_pane, Some(RightPane::Comments));
        assert_eq!(
            restore.chat_panel,
            Some(ChatPanelSettings {
                open: true,
                width: 420
            })
        );
        assert_eq!(plan.windows[1].restore().chat_panel, None);
        assert_eq!(restore.tabs[0].document_id, "doc-1");
        let frame = Frame {
            x: 1.0,
            y: 2.0,
            width: 3.0,
            height: 4.0,
        };
        let screen = plan.windows[0].screen(frame);
        assert_eq!(screen.frame, Some(frame));
        assert_eq!(screen.tabs["doc-1"], TabScreen::default());
        assert_eq!(screen.sidebar_width, Some(SIDEBAR_MAX_WIDTH));
        assert_eq!(screen.chat_panel, restore.chat_panel);
    }

    #[test]
    fn 名称変更と移動のあとの記録は新しいパスで書く() {
        let files = Files::new();
        let a = files.write("a.md", "一\n");
        let sub = files.root().join("sub");
        std::fs::create_dir(&sub).unwrap();
        let documents = DocumentWindows::new().without_watching();
        let registry = Registry::new();
        let doc = documents.open(&registry, &a).unwrap().label;
        let mut tabs = crate::tabs::Tabs::new();
        tabs.restore_window(vec![doc.clone()], 0, None).unwrap();
        let paths = |documents: &DocumentWindows| -> Vec<PathBuf> {
            snapshot(tabs.windows_front_to_back(), documents, |_| {
                WindowScreen::default()
            })
            .windows
            .iter()
            .flat_map(|w| w.tabs.iter().map(|t| PathBuf::from(&t.path)))
            .collect()
        };

        documents.rename(&registry, &doc, "b.md").unwrap();
        assert_eq!(
            paths(&documents),
            vec![crate::document::resolve(&files.root().join("b.md"))]
        );
        documents.move_to(&registry, &doc, &sub).unwrap();
        assert_eq!(
            paths(&documents),
            vec![crate::document::resolve(&sub.join("b.md"))]
        );
    }

    #[test]
    fn 記録は前面のウィンドウから_文書のあるタブだけを_画面が知らせた状態で書く() {
        let files = Files::new();
        let a = files.write("a.md", "一\n");
        let b = files.write("b.md", "二\n");
        let folder = files.root();
        let documents = DocumentWindows::new().without_watching();
        let registry = Registry::new();
        let doc_a = documents.open(&registry, &a).unwrap().label;
        let doc_b = documents.open(&registry, &b).unwrap().label;
        let mut tabs = crate::tabs::Tabs::new();
        let folder_window = tabs
            .restore_window(Vec::new(), 0, Some(folder.clone()))
            .unwrap();
        let window = tabs
            .restore_window(
                vec![doc_a.clone(), "doc-9".to_owned(), doc_b.clone()],
                2,
                None,
            )
            .unwrap();
        let at = TabScreen {
            cursor_line: 5,
            cursor_column: 2,
            top_line: 3,
            view: TabView::Split,
        };
        let frame = Frame {
            x: 10.0,
            y: 20.0,
            width: 800.0,
            height: 600.0,
        };
        let record = snapshot(tabs.windows_front_to_back(), &documents, |label| {
            if label == window {
                WindowScreen {
                    frame: Some(frame),
                    tabs: HashMap::from([(doc_b.clone(), at)]),
                    right_pane: Some(RightPane::Comments),
                    chat_panel: Some(ChatPanelSettings {
                        open: true,
                        width: 420,
                    }),
                    ..WindowScreen::default()
                }
            } else {
                assert_eq!(label, folder_window);
                WindowScreen::default()
            }
        });
        assert!(!record.keep_windows);
        assert_eq!(record.windows.len(), 2);
        let front = &record.windows[0];
        assert_eq!(front.frame, frame);
        assert_eq!(
            front
                .tabs
                .iter()
                .map(|t| t.path.as_str())
                .collect::<Vec<_>>(),
            vec![a.to_str().unwrap(), b.to_str().unwrap()],
            "文書のないタブは書かない"
        );
        assert_eq!(
            front.selected,
            Some(1),
            "選んでいるタブの位置は書いたタブの中で数える"
        );
        assert_eq!(TabScreen::from(&front.tabs[1]), at);
        assert_eq!(front.tabs[0].encoding, "UTF-8");
        assert_eq!(front.right_pane, Some(RightPane::Comments));
        assert_eq!(
            front.chat_panel,
            Some(ChatPanelSettings {
                open: true,
                width: 420
            })
        );
        let back = &record.windows[1];
        assert_eq!(back.chat_panel, None);
        assert_eq!(back.selected, None);
        assert_eq!(
            (back.frame.width, back.frame.height),
            FOLDER_WINDOW_SIZE,
            "測っていなければ既定の大きさ"
        );
        let folder_record = back.folder.as_ref().unwrap();
        assert_eq!(folder_record.path, folder.to_str().unwrap());
        assert_eq!(folder_record.sidebar_width, SIDEBAR_DEFAULT_WIDTH);
    }
}
