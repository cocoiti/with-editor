//! アプリのウィンドウ（`docs/spec/app.md` の「ウィンドウ」）。
//!
//! 開始・設定・MCP の接続情報のウィンドウは 1 つだけ開く。開いているときにもう一度開こうとしたら、
//! 新しく開かずに今のウィンドウを前に出す。文書のウィンドウは文書をタブで開き（`crate::tabs`）、文書のウィンドウが
//! ないときに文書を開いたら作る（`commands::document`）。
//! 画面（`src/main.ts`）はウィンドウのラベルで出すものを決める。

use with_editor_core::i18n::t;

use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::file_drop;

/// 1 つだけ開くウィンドウ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppWindow {
    /// 開始ウィンドウ。
    Start,
    /// 設定のウィンドウ。
    Settings,
    /// MCP の接続情報のウィンドウ。
    Connection,
}

impl AppWindow {
    /// ウィンドウのラベル。画面はこれで出すものを振り分ける。
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "main",
            Self::Settings => "settings",
            Self::Connection => "connection",
        }
    }

    /// 題名。
    pub fn title(self) -> &'static str {
        self.title_for(crate::BUILD)
    }

    /// `build` のビルドの題名。開始ウィンドウはアプリの名前（開発用のビルドは `with-editor Dev`）。
    pub fn title_for(self, build: with_editor_core::build::BuildKind) -> &'static str {
        match self {
            Self::Start => build.app_name(),
            Self::Settings => t("app.window.settings"),
            Self::Connection => t("app.window.connection"),
        }
    }

    /// 大きさ（幅, 高さ）。
    pub fn size(self) -> (f64, f64) {
        match self {
            Self::Start => (640.0, 520.0),
            Self::Settings => (480.0, 420.0),
            // 開始ウィンドウの接続情報の部品（幅 640 で折り返したコマンドと状態）が収まる高さ。
            Self::Connection => (640.0, 430.0),
        }
    }

    /// 開いていれば前に出し、なければ開く。
    pub fn show<R: Runtime>(self, app: &AppHandle<R>) -> tauri::Result<WebviewWindow<R>> {
        if let Some(window) = app.get_webview_window(self.label()) {
            window.unminimize()?;
            window.show()?;
            window.set_focus()?;
            return Ok(window);
        }
        let (width, height) = self.size();
        let builder = file_drop::disable(
            WebviewWindowBuilder::new(app, self.label(), WebviewUrl::App("index.html".into()))
                .initialization_script(with_editor_core::i18n::init_script())
                .title(self.title())
                .inner_size(width, height),
        );
        let window = builder.build()?;
        file_drop::watch(&window);
        Ok(window)
    }
}

/// 画面の、メニューバーと Dock を除いた範囲（論理ピクセル）。
pub fn work_area(monitor: &tauri::Monitor) -> Area {
    let work = monitor.work_area();
    let origin = work.position.to_logical::<f64>(monitor.scale_factor());
    let size = work.size.to_logical::<f64>(monitor.scale_factor());
    Area {
        x: origin.x,
        y: origin.y,
        width: size.width,
        height: size.height,
    }
}

/// 文書のウィンドウのラベルの頭（ラベルは `window-{連番}`。番号は `with_editor_core::tabs::Tabs` が振る）。
pub const DOCUMENT_LABEL_PREFIX: &str = with_editor_core::tabs::WINDOW_LABEL_PREFIX;

/// 文書のウィンドウの大きさ（幅, 高さ）の初め。
pub use with_editor_core::relaunch::DOCUMENT_WINDOW_SIZE;

/// 新しい文書のウィンドウを、前に開いた文書のウィンドウからずらす量（右・下とも。論理ピクセル）。
pub const DOCUMENT_WINDOW_OFFSET: f64 = 24.0;

/// 画面の中の矩形（論理ピクセル）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// ラベル `label`、題名 `title`（ファイル名）、大きさ `size`（幅, 高さ。文書のウィンドウは [`DOCUMENT_WINDOW_SIZE`]、
/// フォルダのウィンドウは `with_editor_core::folders::FOLDER_WINDOW_SIZE`）の文書のウィンドウを作る。前に開いた
/// 文書のウィンドウ（フォルダのウィンドウを含む）があればそこから右下にずらして出し（[`next_document_position`]）、
/// なければ画面の中央に出す。
pub fn build_document_window<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    title: &str,
    size: (f64, f64),
) -> tauri::Result<WebviewWindow<R>> {
    build_document_window_focused(app, label, title, size, true)
}

/// [`build_document_window`] と同じだが、ウィンドウをキーウィンドウにせず、アプリも前面に出さない（エージェントが
/// 作った名称未設定の文書。`docs/spec/app.md` の「開く先」）。
pub fn build_document_window_in_background<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    title: &str,
    size: (f64, f64),
) -> tauri::Result<WebviewWindow<R>> {
    build_document_window_focused(app, label, title, size, false)
}

fn build_document_window_focused<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    title: &str,
    size: (f64, f64),
    focused: bool,
) -> tauri::Result<WebviewWindow<R>> {
    debug_assert!(is_document_label(label));
    let (width, height) = size;
    let builder = file_drop::disable(
        WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
            .initialization_script(with_editor_core::i18n::init_script())
            .title(title)
            .inner_size(width, height)
            .focused(focused),
    );
    let builder = match previous_document_position(app, label) {
        Some(((x, y), area)) => {
            let (x, y) = next_document_position((x, y), area, size);
            builder.position(x, y)
        }
        None => builder.center(),
    };
    let window = builder.build()?;
    file_drop::watch(&window);
    // ウィンドウの記録に書く位置と大きさ（docs/spec/app.md の「ウィンドウの記録」）。
    if let Some(state) = app.try_state::<crate::relaunch::SessionState>() {
        state.remember_frame(&window);
    }
    Ok(window)
}

/// 前に開いた文書のウィンドウ（`except` を除いて番号のいちばん大きいもの）の左上の位置と、それがある画面の
/// 使える範囲（論理ピクセル）。
fn previous_document_position<R: Runtime>(
    app: &AppHandle<R>,
    except: &str,
) -> Option<((f64, f64), Option<Area>)> {
    let open = app.webview_windows();
    let label = latest_document_label(open.keys().map(String::as_str).filter(|l| *l != except))?;
    let window = open.get(label)?;
    let scale = window.scale_factor().ok()?;
    let position = window.outer_position().ok()?.to_logical::<f64>(scale);
    let area = window
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| work_area(&m));
    Some(((position.x, position.y), area))
}

/// 番号（`window-{連番}`）のいちばん大きい文書のウィンドウのラベル。
pub fn latest_document_label<'a>(labels: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    labels
        .filter_map(|label| {
            let number = label
                .strip_prefix(DOCUMENT_LABEL_PREFIX)?
                .parse::<u64>()
                .ok()?;
            Some((number, label))
        })
        .max_by_key(|(number, _)| *number)
        .map(|(_, label)| label)
}

/// 前の文書のウィンドウの左上が `previous` のとき、大きさ `size` の新しい文書のウィンドウの左上。右下に
/// [`DOCUMENT_WINDOW_OFFSET`] ずらす。ずらすと画面の使える範囲 `area` からはみ出すときは、範囲の左上から
/// ずらした位置に戻す（前のウィンドウと同じ位置には重ねない）。
pub fn next_document_position(
    previous: (f64, f64),
    area: Option<Area>,
    size: (f64, f64),
) -> (f64, f64) {
    let (x, y) = (
        previous.0 + DOCUMENT_WINDOW_OFFSET,
        previous.1 + DOCUMENT_WINDOW_OFFSET,
    );
    let Some(area) = area else {
        return (x, y);
    };
    let (width, height) = size;
    let fits_x = x + width <= area.x + area.width;
    let fits_y = y + height <= area.y + area.height;
    if fits_x && fits_y {
        return (x, y);
    }
    let restart = (
        area.x + DOCUMENT_WINDOW_OFFSET,
        area.y + DOCUMENT_WINDOW_OFFSET,
    );
    if restart == previous {
        (
            restart.0 + DOCUMENT_WINDOW_OFFSET,
            restart.1 + DOCUMENT_WINDOW_OFFSET,
        )
    } else {
        restart
    }
}

/// 開始ウィンドウを閉じる（文書のウィンドウ・フォルダのウィンドウを開いたとき。`docs/spec/files.md` の「メニューと開始ウィンドウ」）。
pub fn close_start_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(AppWindow::Start.label())
        && let Err(e) = window.close()
    {
        eprintln!("開始ウィンドウを閉じられない: {e}");
    }
}

/// 文書のウィンドウのラベルか。
pub fn is_document_label(label: &str) -> bool {
    label.starts_with(DOCUMENT_LABEL_PREFIX)
}

/// 警告のダイアログをシートで出すウィンドウ（文書のウィンドウ・フォルダのウィンドウ・開始ウィンドウ）か
/// （`docs/spec/files.md` の「警告のダイアログ」の「出す先」）。設定・MCP の接続情報のウィンドウには出さない。
pub fn holds_sheets(label: &str) -> bool {
    label == AppWindow::Start.label() || is_document_label(label)
}

/// メニュー（キーを含む）から始めた操作の、操作を始めたウィンドウ: 前にある（フォーカスのある）ウィンドウが
/// [`holds_sheets`] ならそのラベル。そうでない・前にウィンドウがないときは `None`（アプリのダイアログで出す）。
/// 選ぶ画面を出す前に呼ぶ（画面を出すとフォーカスが動く）。
pub fn front_sheet_window<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    app.webview_windows()
        .into_iter()
        .find(|(_, window)| window.is_focused().unwrap_or(false))
        .map(|(label, _)| label)
        .filter(|label| holds_sheets(label))
}

/// Dock のアイコンを押したときに開始ウィンドウを出し直すか。開いているウィンドウのラベルを受け取り、
/// 開始ウィンドウも文書のウィンドウもないときだけ真を返す（設定・接続情報のウィンドウは数えない）。
// macOS の部品（AppKit のドラッグ・開く頼み・Dock）からだけ使う。Linux の開発用のビルド（E2E）では使わない。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn should_reopen_start<'a>(mut labels: impl Iterator<Item = &'a str>) -> bool {
    let start = AppWindow::Start.label();
    labels.all(|label| label != start && !is_document_label(label))
}

#[cfg(test)]
mod tests {
    use with_editor_core::build::BuildKind;

    use super::*;

    const ALL: [AppWindow; 3] = [AppWindow::Start, AppWindow::Settings, AppWindow::Connection];

    #[test]
    fn ラベルは画面が振り分ける名前で互いに違う() {
        let labels: Vec<_> = ALL.iter().map(|w| w.label()).collect();
        assert_eq!(labels, ["main", "settings", "connection"]);
        assert!(labels.iter().all(|l| !is_document_label(l)));
    }

    #[test]
    fn 知らせのシートは文書のウィンドウと開始ウィンドウにだけ出す() {
        assert!(holds_sheets(AppWindow::Start.label()));
        assert!(holds_sheets(&format!("{DOCUMENT_LABEL_PREFIX}1")));
        for window in [AppWindow::Settings, AppWindow::Connection] {
            assert!(!holds_sheets(window.label()));
        }
    }

    #[test]
    fn 題名と大きさは_spec_の表のとおり() {
        assert_eq!(
            AppWindow::Start.title_for(BuildKind::Release),
            "with-editor"
        );
        assert_eq!(
            AppWindow::Start.title_for(BuildKind::Dev),
            "with-editor Dev"
        );
        assert_eq!(AppWindow::Settings.title_for(BuildKind::Dev), "設定");
        assert_eq!(AppWindow::Start.size(), (640.0, 520.0));
        assert_eq!(AppWindow::Settings.title(), "設定");
        assert_eq!(AppWindow::Settings.size(), (480.0, 420.0));
        assert_eq!(AppWindow::Connection.title(), "MCP の接続情報");
        assert_eq!(AppWindow::Connection.size().0, AppWindow::Start.size().0);
    }

    #[test]
    fn 文書のウィンドウのラベルを見分ける() {
        assert!(is_document_label("window-1"));
        assert!(!is_document_label("main"));
        assert!(!is_document_label("doc-1"));
        assert!(!is_document_label("windows"));
    }

    #[test]
    fn 文書のウィンドウは_960x720() {
        assert_eq!(DOCUMENT_WINDOW_SIZE, (960.0, 720.0));
    }

    #[test]
    fn 前に開いた文書のウィンドウは番号のいちばん大きいもの() {
        assert_eq!(
            latest_document_label(["main", "window-2", "window-10", "window-9"].into_iter()),
            Some("window-10")
        );
        assert_eq!(
            latest_document_label(["main", "settings"].into_iter()),
            None
        );
        assert_eq!(latest_document_label(["window-x"].into_iter()), None);
    }

    const SCREEN: Area = Area {
        x: 0.0,
        y: 25.0,
        width: 1440.0,
        height: 875.0,
    };

    #[test]
    fn フォルダのウィンドウは大きさで画面に収まるかを決める() {
        let folder = with_editor_core::folders::FOLDER_WINDOW_SIZE;
        assert_eq!(folder, (1200.0, 800.0));
        // 960×720 なら収まるが 1200×800 では下にはみ出す位置。
        assert_eq!(
            next_document_position((100.0, 120.0), Some(SCREEN), DOCUMENT_WINDOW_SIZE),
            (124.0, 144.0)
        );
        assert_eq!(
            next_document_position((100.0, 120.0), Some(SCREEN), folder),
            (24.0, 49.0)
        );
    }

    #[test]
    fn 新しい文書のウィンドウは前のウィンドウから右下にずらす() {
        assert_eq!(
            next_document_position((100.0, 80.0), Some(SCREEN), DOCUMENT_WINDOW_SIZE),
            (124.0, 104.0)
        );
        assert_eq!(
            next_document_position((100.0, 80.0), None, DOCUMENT_WINDOW_SIZE),
            (124.0, 104.0)
        );
    }

    #[test]
    fn はみ出すときは画面の左上に戻し_前と同じ位置には重ねない() {
        let (x, y) = next_document_position((500.0, 200.0), Some(SCREEN), DOCUMENT_WINDOW_SIZE);
        assert_eq!((x, y), (24.0, 49.0));
        assert_ne!((x, y), (500.0, 200.0));
        // 戻した位置が前と同じなら、さらにずらす（画面が文書のウィンドウより小さいとき）。
        let small = Area {
            x: 0.0,
            y: 0.0,
            width: 900.0,
            height: 700.0,
        };
        assert_eq!(
            next_document_position((24.0, 24.0), Some(small), DOCUMENT_WINDOW_SIZE),
            (48.0, 48.0)
        );
    }

    #[test]
    fn dock_を押したら開始も文書もないときだけ開始ウィンドウを出し直す() {
        assert!(should_reopen_start([].into_iter()));
        assert!(should_reopen_start(["settings"].into_iter()));
        assert!(should_reopen_start(["connection", "settings"].into_iter()));
        assert!(!should_reopen_start(["main"].into_iter()));
        assert!(!should_reopen_start(["settings", "main"].into_iter()));
        assert!(!should_reopen_start(["window-1"].into_iter()));
        assert!(!should_reopen_start(["connection", "window-2"].into_iter()));
    }
}
