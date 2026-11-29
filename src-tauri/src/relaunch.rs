//! 終了のときに開いていた文書のウィンドウとタブを次の起動で開き直すこと（`docs/spec/app.md` の「ウィンドウの復元」）の、
//! ウィンドウ・メニュー・画面への橋渡し。
//!
//! 記録の形・開き直すかどうか・書く時点は `with_editor_core::relaunch` に置く
//! （`docs/adr/2026-11-29-restore-windows-on-relaunch.md`）。ここは、macOS の「ウィンドウを残す設定」
//! （`NSQuitAlwaysKeepsWindows`）を読み、ウィンドウの位置と画面が知らせる表示の状態（[`SessionState`]）から記録を作り、
//! 起動のときにウィンドウを開き直して、画面に戻す表示の状態を渡す（`commands::relaunch`）。
//!
//! 位置と大きさは、チャットのウィンドウ（`windows::ChatPlacement`）と同じく、ウィンドウの左上の位置（外側）と中身の
//! 大きさ（論理ピクセル）にする。開くときに `inner_size` で渡す大きさ（文書のウィンドウの 960×720 など）と同じ量。

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use with_editor_core::{
    clock::SystemClock,
    document::{self, Registry},
    folders::{self as core_folders, FOLDER_WINDOW_SIZE, folder_name},
    recovery::Backup,
    relaunch::{
        self, Frame, QuitChoice, RightPane, SessionFile, SessionRecord, SessionWriter, TabRecord,
        TabView, WindowRecord,
    },
    sync::DocumentWindows,
    tabs::TabWindow,
    text::Charset,
};

use crate::{
    tabs::{self, TabState},
    windows::{self, AppWindow, DOCUMENT_WINDOW_SIZE},
};

/// macOS の「ウィンドウを残す設定」が「残す」か（`NSQuitAlwaysKeepsWindows` が `true`）。値がない・macOS でないときは
/// 「閉じる」（`false`）。呼ぶたびに読み直す。
pub fn keep_windows_setting() -> bool {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSString, NSUserDefaults};
        NSUserDefaults::standardUserDefaults()
            .boolForKey(&NSString::from_str(relaunch::KEEP_WINDOWS_DEFAULTS_KEY))
    }
    #[cfg(not(target_os = "macos"))]
    false
}

/// 画面が知らせる、1 つのタブの表示の状態（`window_session_state` の中身の一部）。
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

/// 画面が知らせる、1 つの文書のウィンドウの表示の状態。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowScreen {
    pub tabs: HashMap<String, TabScreen>,
    pub right_pane: Option<RightPane>,
    /// フォルダのウィンドウのサイドバーの幅（px）。
    pub sidebar_width: Option<f64>,
}

/// 開き直したウィンドウの画面に戻す表示の状態（`window_restore_state` の戻り値）。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowRestore {
    pub tabs: Vec<TabRestore>,
    pub right_pane: Option<RightPane>,
    pub sidebar_width: Option<f64>,
    pub expanded: Vec<String>,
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

/// 文書のウィンドウごとの、記録に書く位置と表示の状態。ウィンドウを閉じたら忘れる。
#[derive(Default)]
pub struct SessionState {
    writer: Mutex<Option<SessionWriter>>,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// ウィンドウの左上の位置と中身の大きさ（最小化・フルスクリーンの間は、その前のもの）。
    frames: HashMap<String, Frame>,
    screens: HashMap<String, WindowScreen>,
    /// フォルダのウィンドウの、見えている開いたフォルダ（`folder_watch`）。
    expanded: HashMap<String, Vec<String>>,
    /// 開き直したウィンドウの画面にまだ渡していない表示の状態。
    pending: HashMap<String, WindowRestore>,
    /// 終了のしかた（メニューの Option+Cmd+Q の項目で変わる。終了をやめたら戻す）。
    quit: Option<QuitChoice>,
}

impl SessionState {
    fn state(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn writer(&self) -> Option<SessionWriter> {
        self.writer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 記録を書き始める。
    pub fn start(&self, writer: SessionWriter) {
        *self.writer.lock().unwrap_or_else(|e| e.into_inner()) = Some(writer);
    }

    /// ウィンドウ・タブ・表示の状態が変わった。1 秒後に記録を書く。
    pub fn touch(&self) {
        if let Some(writer) = self.writer() {
            writer.touch();
        }
    }

    /// 画面が知らせたウィンドウ `label` の表示の状態。
    pub fn set_screen(&self, label: &str, screen: WindowScreen) {
        self.state().screens.insert(label.to_owned(), screen);
        self.touch();
    }

    /// フォルダのウィンドウ `label` の見えている開いたフォルダ。
    pub fn set_expanded(&self, label: &str, expanded: Vec<String>) {
        self.state().expanded.insert(label.to_owned(), expanded);
        self.touch();
    }

    /// 開き直したウィンドウ `label` の画面に戻す表示の状態を取り出す（1 回だけ）。
    pub fn take_pending(&self, label: &str) -> Option<WindowRestore> {
        self.state().pending.remove(label)
    }

    /// ウィンドウ `label` の今の位置と大きさを覚える（最小化・フルスクリーンの間は覚え直さない）。main thread で呼ぶ。
    pub fn remember_frame<R: Runtime>(&self, window: &WebviewWindow<R>) {
        if window.is_minimized().unwrap_or(false) || window.is_fullscreen().unwrap_or(false) {
            return;
        }
        if let Some(frame) = frame_of(window) {
            self.state().frames.insert(window.label().to_owned(), frame);
            self.touch();
        }
    }

    /// 閉じたウィンドウ `label` を忘れる。
    pub fn remove(&self, label: &str) {
        let mut inner = self.state();
        inner.frames.remove(label);
        inner.screens.remove(label);
        inner.expanded.remove(label);
        inner.pending.remove(label);
        drop(inner);
        self.touch();
    }

    /// メニューの Option+Cmd+Q の項目で終了を始める。
    pub fn set_quit(&self, choice: QuitChoice) {
        self.state().quit = Some(choice);
    }

    /// 終了をやめた。終了のしかたを戻す。
    pub fn cancel_quit(&self) {
        self.state().quit = None;
    }

    fn quit_choice(&self) -> QuitChoice {
        self.state().quit.unwrap_or(QuitChoice::Default)
    }
}

fn frame_of<R: Runtime>(window: &WebviewWindow<R>) -> Option<Frame> {
    let scale = window.scale_factor().ok()?;
    let position = window.outer_position().ok()?.to_logical::<f64>(scale);
    let size = window.inner_size().ok()?.to_logical::<f64>(scale);
    Some(Frame {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
    })
}

/// 起動のとき: 記録を書き始め、開き直すなら記録を返す（`docs/spec/app.md` の「開き直すかどうか」）。
pub fn start<R: Runtime>(app: &AppHandle<R>, data_dir: &Path) -> Option<SessionRecord> {
    let file = SessionFile::in_data_dir(data_dir);
    let record = relaunch::startup(&file, keep_windows_setting());
    let handle = app.clone();
    let snapshot: relaunch::Snapshot = Arc::new(move || Some(snapshot(&handle)));
    match SessionWriter::start(file, Arc::new(SystemClock), snapshot) {
        Ok(writer) => app.state::<SessionState>().start(writer),
        // 書けなくても、編集・保存・終了は続けられる（docs/spec/app.md の「ウィンドウの記録」）。
        Err(e) => eprintln!("ウィンドウの記録を書き始められない: {e}"),
    }
    record
}

/// 正しい終了: 終了のしかたとウィンドウを残す設定で開き直すかを決め、記録を書くか消す。それ以後は書かない。
/// 何度呼んでもよい。ウィンドウを閉じる前に呼ぶ。
pub fn finish<R: Runtime>(app: &AppHandle<R>) {
    let Some(state) = app.try_state::<SessionState>() else {
        return;
    };
    let Some(writer) = state.writer() else {
        return;
    };
    if writer.is_finished() {
        return;
    }
    let keep = relaunch::reopen_after_quit(state.quit_choice(), keep_windows_setting());
    writer.finish(keep);
}

/// 今の文書のウィンドウとタブから記録を作る（`keepWindows` は `false`）。
fn snapshot<R: Runtime>(app: &AppHandle<R>) -> SessionRecord {
    let windows: Vec<TabWindow> = app
        .state::<TabState>()
        .lock()
        .windows_front_to_back()
        .into_iter()
        .cloned()
        .collect();
    let document_windows = app.state::<DocumentWindows>();
    let state = app.state::<SessionState>();
    let records = windows
        .into_iter()
        .filter_map(|window| {
            let label = window.label();
            let selected = window.selected();
            let folder = window.folder();
            let (frame, screen, expanded) = {
                let inner = state.state();
                (
                    inner.frames.get(label).copied(),
                    inner.screens.get(label).cloned().unwrap_or_default(),
                    inner.expanded.get(label).cloned().unwrap_or_default(),
                )
            };
            let mut tabs = Vec::new();
            let mut selected_index = None;
            for id in window.tabs() {
                let Some(document) = document_windows.document(id) else {
                    continue;
                };
                let path = document.path();
                let Some(path) = path.to_str() else {
                    eprintln!("{} はパスが UTF-8 でないので記録しない", path.display());
                    continue;
                };
                let encoding = document_windows
                    .save_status(id)
                    .map(|status| status.encoding)
                    .unwrap_or_else(|| Charset::UTF_8.name().to_owned());
                let shown = screen.tabs.get(id).copied().unwrap_or_default();
                if selected == Some(id.as_str()) {
                    selected_index = Some(tabs.len());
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
            let folder = match folder {
                Some(folder) => Some(relaunch::FolderRecord {
                    path: folder.to_str()?.to_owned(),
                    sidebar_width: screen.sidebar_width.unwrap_or(DEFAULT_SIDEBAR_WIDTH),
                    expanded,
                }),
                None => None,
            };
            if tabs.is_empty() && folder.is_none() {
                return None;
            }
            let default_size = if folder.is_some() {
                FOLDER_WINDOW_SIZE
            } else {
                DOCUMENT_WINDOW_SIZE
            };
            Some(WindowRecord {
                frame: frame.unwrap_or(Frame {
                    x: 0.0,
                    y: 0.0,
                    width: default_size.0,
                    height: default_size.1,
                }),
                selected: selected_index.or((!tabs.is_empty()).then_some(0)),
                tabs,
                right_pane: screen.right_pane,
                folder,
            })
        })
        .collect();
    SessionRecord {
        version: relaunch::VERSION,
        keep_windows: false,
        windows: records,
    }
}

/// サイドバーの幅の既定（px。`src/folders/sidebar.ts` の `SIDEBAR_DEFAULT_WIDTH`）。
const DEFAULT_SIDEBAR_WIDTH: f64 = 240.0;

/// 起動のときに前回のウィンドウを開き直す（`docs/spec/app.md` の「起動と終了」の 2）。読める控えがあれば、ウィンドウを
/// 開く前に復元のダイアログを出し、押したあとに開き直してから「復元」なら控えの文書を入れる。開いたウィンドウが
/// なければ開始ウィンドウを出す。main thread で呼ぶ。
pub fn reopen_on_launch<R: Runtime>(app: &AppHandle<R>, record: SessionRecord) {
    let backups = app.state::<DocumentWindows>().backups().cloned();
    let found = backups
        .as_ref()
        .map(|backups| backups.dir().scan())
        .unwrap_or_default();
    if found.is_empty() {
        reopen(app, &record, &[]);
        finish_launch(app);
        return;
    }
    let dialog = with_editor_core::recovery::prompt(&found);
    let handle = app.clone();
    crate::alert::ask_recovery(app, &dialog, move |restore| {
        let app = handle.clone();
        let run = move || {
            if restore {
                let in_place = reopen(&app, &record, &found);
                crate::recovery::restore_rest(&app, &found, &in_place);
            } else {
                if let Some(backups) = backups
                    && let Err(e) = backups.dir().discard_all()
                {
                    eprintln!("控えを消せない: {e}");
                }
                reopen(&app, &record, &[]);
            }
            finish_launch(&app);
        };
        if let Err(e) = handle.run_on_main_thread(run) {
            eprintln!("ウィンドウを開き直せない: {e}");
        }
    });
}

/// 開き直したウィンドウも控えの文書もなければ開始ウィンドウを出す。
fn finish_launch<R: Runtime>(app: &AppHandle<R>) {
    if app.state::<TabState>().lock().is_empty()
        && let Err(e) = AppWindow::Start.show(app)
    {
        eprintln!("開始ウィンドウを開けない: {e}");
    }
}

/// 開き直す 1 つのウィンドウ（開けたタブの文書を開いたあと）。
struct Planned {
    record: WindowRecord,
    /// 開けたタブの文書の ID と、そのタブの記録。
    tabs: Vec<(String, TabRecord)>,
    selected: usize,
    folder: Option<PathBuf>,
}

/// 記録 `record` のウィンドウを開き直す（`docs/spec/app.md` の「開き直す」）。文書は前面のウィンドウから、タブは
/// 左から開き（文書の ID はこの順に振る）、ウィンドウは奥から作り、最後に前面のウィンドウを前に出す。`backups` の
/// 控えのうち、開き直すタブで開いているパス（ファイルがあるもの）の控えは、そのタブの文書に入れる
/// （`docs/spec/files.md` の「復元」）。控えを入れた文書の、控えのパスから文書の ID への対応を返す。
fn reopen<R: Runtime>(
    app: &AppHandle<R>,
    record: &SessionRecord,
    backups: &[Backup],
) -> HashMap<PathBuf, String> {
    let document_windows = app.state::<DocumentWindows>();
    let registry = app.state::<Registry>();
    let mut backup_of: HashMap<PathBuf, &Backup> = backups
        .iter()
        .map(|backup| (document::resolve(&backup.document_path()), backup))
        .collect();
    let mut in_place = HashMap::new();
    let mut folders_seen = HashSet::new();
    let mut planned = Vec::new();
    for window in &record.windows {
        let folder = window.folder.as_ref().and_then(|folder| {
            match core_folders::resolve(Path::new(&folder.path)) {
                // 同じフォルダのフォルダのウィンドウが 2 つ以上あれば、前面に近い方だけをフォルダのウィンドウにする。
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
                    document_windows
                        .restore(&registry, backup)
                        .inspect(|opened| {
                            in_place.insert(backup.document_path(), opened.label.clone());
                        })
                }
                _ => document_windows.open_preferring(
                    &registry,
                    path,
                    Charset::from_name(&tab.encoding),
                ),
            };
            match opened {
                // 同じパスのタブが記録に 2 つ以上あれば、前面に近い方だけを開く。
                Ok(opened) if opened.new => {
                    kept.push(true);
                    tabs.push((opened.label, tab.clone()));
                }
                Ok(_) => kept.push(false),
                Err(e) => {
                    // 開けないタブはダイアログを出さずに飛ばす（docs/spec/app.md の「開き直す」）。
                    eprintln!("開き直すタブ {} を開けない: {e}", tab.path);
                    kept.push(false);
                }
            }
        }
        let selected = relaunch::selected_after_skips(window.selected, &kept).unwrap_or(0);
        planned.push(Planned {
            record: window.clone(),
            tabs,
            selected,
            folder,
        });
    }
    let mut front = None;
    for plan in planned.into_iter().rev() {
        if let Some(label) = build(app, plan) {
            front = Some(label);
        }
    }
    if let Some(window) = front.and_then(|label| app.get_webview_window(&label))
        && let Err(e) = window.set_focus()
    {
        eprintln!("開き直したウィンドウを前に出せない: {e}");
    }
    in_place
}

/// 開き直す 1 つのウィンドウを作る。タブもフォルダもなければ作らない。作ったウィンドウのラベルを返す。
fn build<R: Runtime>(app: &AppHandle<R>, plan: Planned) -> Option<String> {
    let Planned {
        record,
        tabs,
        selected,
        folder,
    } = plan;
    let ids: Vec<String> = tabs.iter().map(|(id, _)| id.clone()).collect();
    let label =
        app.state::<TabState>()
            .lock()
            .restore_window(ids.clone(), selected, folder.clone())?;
    let default_size = if folder.is_some() {
        FOLDER_WINDOW_SIZE
    } else {
        DOCUMENT_WINDOW_SIZE
    };
    let frame = relaunch::fit_frame(
        record.frame,
        &work_areas(app),
        primary_work_area(app),
        default_size,
    );
    let title = match (&folder, tabs.get(selected)) {
        (_, Some((id, _))) => app
            .state::<DocumentWindows>()
            .document(id)
            .map(|d| d.name())
            .unwrap_or_default(),
        (Some(folder), None) => folder_name(folder),
        (None, None) => String::new(),
    };
    let restore = WindowRestore {
        tabs: tabs
            .iter()
            .map(|(id, tab)| TabRestore {
                document_id: id.clone(),
                cursor_line: tab.cursor_line,
                cursor_column: tab.cursor_column,
                top_line: tab.top_line,
                view: tab.view,
            })
            .collect(),
        right_pane: record.right_pane,
        sidebar_width: record
            .folder
            .as_ref()
            .filter(|_| folder.is_some())
            .map(|f| relaunch::clamp_sidebar_width(f.sidebar_width)),
        expanded: record
            .folder
            .as_ref()
            .filter(|_| folder.is_some())
            .map(|f| f.expanded.clone())
            .unwrap_or_default(),
    };
    {
        let state = app.state::<SessionState>();
        let mut inner = state.state();
        inner.pending.insert(label.clone(), restore);
        inner.frames.insert(label.clone(), frame);
    }
    match build_window(app, &label, &title, frame) {
        Ok(_) => {
            tabs::refresh(app, &label);
            Some(label)
        }
        Err(e) => {
            eprintln!("開き直すウィンドウを作れない: {e}");
            let documents = app.state::<TabState>().lock().remove_window(&label);
            let document_windows = app.state::<DocumentWindows>();
            let registry = app.state::<Registry>();
            for document in documents {
                document_windows.close(&registry, &document);
            }
            app.state::<SessionState>().remove(&label);
            None
        }
    }
}

fn build_window<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    title: &str,
    frame: Frame,
) -> tauri::Result<WebviewWindow<R>> {
    WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title(title)
        .inner_size(frame.width, frame.height)
        .position(frame.x, frame.y)
        .build()
        .inspect(|window| app.state::<SessionState>().remember_frame(window))
}

/// すべての画面の見える範囲（メニューバーと Dock を除いた範囲。論理ピクセル）。
fn work_areas<R: Runtime>(app: &AppHandle<R>) -> Vec<Frame> {
    app.available_monitors()
        .unwrap_or_default()
        .iter()
        .map(to_frame)
        .collect()
}

fn primary_work_area<R: Runtime>(app: &AppHandle<R>) -> Option<Frame> {
    app.primary_monitor().ok().flatten().map(|m| to_frame(&m))
}

fn to_frame(monitor: &tauri::Monitor) -> Frame {
    let area = windows::work_area(monitor);
    Frame {
        x: area.x,
        y: area.y,
        width: area.width,
        height: area.height,
    }
}

/// メニューの Option+Cmd+Q の項目（ウィンドウを残す設定で「終了してウィンドウを保持」か「終了してすべてのウィンドウを
/// 閉じる」）で終了を始める。
pub fn quit_alternate<R: Runtime>(app: &AppHandle<R>) {
    if !app.state::<crate::closing::Closing>().quitting() {
        app.state::<SessionState>()
            .set_quit(QuitChoice::alternate(keep_windows_setting()));
    }
    crate::closing::request_quit(app);
}
