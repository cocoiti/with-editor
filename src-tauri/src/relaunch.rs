//! 終了のときに開いていた文書のウィンドウとタブを次の起動で開き直すこと（`docs/spec/app.md` の「ウィンドウの復元」）の、
//! ウィンドウ・メニュー・画面への橋渡し。
//!
//! 記録の形・開き直すかどうか・書く時点は `with_editor_core::relaunch` に置く
//! （`docs/adr/2026-11-29-restore-windows-on-relaunch.md`）。ここは、macOS の「ウィンドウを残す設定」
//! （`NSQuitAlwaysKeepsWindows`）を読み、ウィンドウの位置と画面が知らせる表示の状態（[`SessionState`]）を覚え、
//! 起動のときにウィンドウを作って、画面に戻す表示の状態を渡す（`commands::relaunch`）。記録の組み立て
//! （`relaunch::snapshot`）と、開き直すタブの文書を開いて控えと突き合わせること（`relaunch::plan_reopen`）は core に置く。
//!
//! 位置と大きさは、ウィンドウの左上の位置（外側）と中身の大きさ（論理ピクセル）にする。開くときに `inner_size` で渡す大きさ（文書のウィンドウの 960×720 など）と同じ量。

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
pub use with_editor_core::relaunch::{TabScreen, WindowRestore};
use with_editor_core::{
    clock::SystemClock,
    document::Registry,
    folders::folder_name,
    recovery::Backup,
    relaunch::{
        self, Frame, PlannedWindow, QuitChoice, RightPane, SessionFile, SessionRecord,
        SessionWriter, WindowScreen,
    },
    settings::ChatPanelSettings,
    sync::DocumentWindows,
    tabs::TabWindow,
};

use crate::{
    tabs::{self, TabState},
    windows,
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

/// 文書のウィンドウごとの、記録に書く位置と表示の状態。ウィンドウを閉じたら忘れる。
#[derive(Default)]
pub struct SessionState {
    writer: Mutex<Option<SessionWriter>>,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// ウィンドウの位置と大きさ（最小化・フルスクリーンの間は、その前のもの）・画面が知らせた表示の状態・見えている
    /// 開いたフォルダ（`folder_watch`）。
    screens: HashMap<String, WindowScreen>,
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

    /// 画面が知らせたウィンドウ `label` の表示の状態（タブごとの表示の状態・右の欄・サイドバーの幅・チャットの欄）。
    pub fn set_screen(
        &self,
        label: &str,
        tabs: HashMap<String, TabScreen>,
        right_pane: Option<RightPane>,
        sidebar_width: Option<f64>,
        chat_panel: Option<ChatPanelSettings>,
    ) {
        {
            let mut inner = self.state();
            let screen = inner.screens.entry(label.to_owned()).or_default();
            screen.tabs = tabs;
            screen.right_pane = right_pane;
            screen.sidebar_width = sidebar_width;
            screen.chat_panel = chat_panel;
        }
        self.touch();
    }

    /// フォルダのウィンドウ `label` の見えている開いたフォルダ。
    pub fn set_expanded(&self, label: &str, expanded: Vec<String>) {
        self.state()
            .screens
            .entry(label.to_owned())
            .or_default()
            .expanded = expanded;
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
            self.state()
                .screens
                .entry(window.label().to_owned())
                .or_default()
                .frame = Some(frame);
            self.touch();
        }
    }

    /// 閉じたウィンドウ `label` を忘れる。
    pub fn remove(&self, label: &str) {
        let mut inner = self.state();
        inner.screens.remove(label);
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

/// 今の文書のウィンドウとタブから記録を作る（`keepWindows` は `false`。組み立ては `relaunch::snapshot`）。
fn snapshot<R: Runtime>(app: &AppHandle<R>) -> SessionRecord {
    let windows: Vec<TabWindow> = app
        .state::<TabState>()
        .lock()
        .windows_front_to_back()
        .into_iter()
        .cloned()
        .collect();
    let state = app.state::<SessionState>();
    relaunch::snapshot(&windows, &app.state::<DocumentWindows>(), |label| {
        state
            .state()
            .screens
            .get(label)
            .cloned()
            .unwrap_or_default()
    })
}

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

/// 開き直したあとに、起動の途中に届いた開く頼みを開き、開き直したウィンドウも控えの文書も開いたものもなければ
/// 開始ウィンドウを出す（`crate::opening::finish_launch`）。
fn finish_launch<R: Runtime>(app: &AppHandle<R>) {
    crate::opening::finish_launch(app);
}

/// 記録 `record` のウィンドウを開き直す（`docs/spec/app.md` の「開き直す」）。タブの文書を開いて控え `backups` と
/// 突き合わせるのは `relaunch::plan_reopen`。ウィンドウは奥から作り、最後に前面のウィンドウを前に出す。控えを入れた
/// 文書の、控えのパスから文書の ID への対応を返す。
fn reopen<R: Runtime>(
    app: &AppHandle<R>,
    record: &SessionRecord,
    backups: &[Backup],
) -> HashMap<PathBuf, String> {
    let plan = relaunch::plan_reopen(
        &app.state::<DocumentWindows>(),
        &app.state::<Registry>(),
        record,
        backups,
    );
    let mut front = None;
    for window in plan.windows.into_iter().rev() {
        if let Some(label) = build(app, window) {
            front = Some(label);
        }
    }
    if let Some(window) = front.and_then(|label| app.get_webview_window(&label))
        && let Err(e) = window.set_focus()
    {
        eprintln!("開き直したウィンドウを前に出せない: {e}");
    }
    plan.in_place
}

/// 開き直す 1 つのウィンドウを作る。タブもフォルダもなければ作らない。作ったウィンドウのラベルを返す。
fn build<R: Runtime>(app: &AppHandle<R>, plan: PlannedWindow) -> Option<String> {
    let label = app.state::<TabState>().lock().restore_window(
        plan.documents(),
        plan.selected,
        plan.folder.clone(),
    )?;
    let frame = relaunch::fit_frame(
        plan.record.frame,
        &work_areas(app),
        primary_work_area(app),
        plan.default_size(),
    );
    let title = match (&plan.folder, plan.tabs.get(plan.selected)) {
        (_, Some((id, _))) => app
            .state::<DocumentWindows>()
            .document(id)
            .map(|d| d.name())
            .unwrap_or_default(),
        (Some(folder), None) => folder_name(folder),
        (None, None) => String::new(),
    };
    {
        let state = app.state::<SessionState>();
        let mut inner = state.state();
        inner.pending.insert(label.clone(), plan.restore());
        inner.screens.insert(label.clone(), plan.screen(frame));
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
    crate::file_drop::disable(
        WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
            .initialization_script(with_editor_core::i18n::init_script())
            .title(title)
            .inner_size(frame.width, frame.height)
            .position(frame.x, frame.y),
    )
    .build()
    .inspect(|window| {
        crate::file_drop::watch(window);
        app.state::<SessionState>().remember_frame(window);
    })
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
