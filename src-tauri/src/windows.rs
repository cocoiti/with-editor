//! アプリのウィンドウ（`docs/spec/app.md` の「ウィンドウ」）。
//!
//! 開始・設定・MCP の接続情報のウィンドウは 1 つだけ開く。開いているときにもう一度開こうとしたら、
//! 新しく開かずに今のウィンドウを前に出す。文書のウィンドウは文書ごとに 1 つ（`commands::document`）。
//! 画面（`src/main.ts`）はウィンドウのラベルで出すものを決める。

use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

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
        match self {
            Self::Start => "with-editor",
            Self::Settings => "設定",
            Self::Connection => "MCP の接続情報",
        }
    }

    /// 大きさ（幅, 高さ）。
    pub fn size(self) -> (f64, f64) {
        match self {
            Self::Start => (640.0, 520.0),
            Self::Settings => (480.0, 320.0),
            // 開始ウィンドウの接続情報の部品（幅 640 で折り返したコマンドと状態）が収まる高さ。
            Self::Connection => (640.0, 340.0),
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
        WebviewWindowBuilder::new(app, self.label(), WebviewUrl::App("index.html".into()))
            .title(self.title())
            .inner_size(width, height)
            .build()
    }
}

/// 文書のウィンドウのラベルの頭（ラベルは `doc-{連番}`。番号は `with_editor_core::sync::DocumentWindows` が振る）。
pub const DOCUMENT_LABEL_PREFIX: &str = with_editor_core::sync::WINDOW_LABEL_PREFIX;

/// 文書のウィンドウの大きさ（幅, 高さ）の初め。
pub const DOCUMENT_WINDOW_SIZE: (f64, f64) = (900.0, 700.0);

/// ラベル `label`、題名 `title`（ファイル名）の文書のウィンドウを作る。
pub fn build_document_window<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    title: &str,
) -> tauri::Result<WebviewWindow<R>> {
    debug_assert!(is_document_label(label));
    let (width, height) = DOCUMENT_WINDOW_SIZE;
    WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title(title)
        .inner_size(width, height)
        .build()
}

/// 文書のウィンドウのラベルか。
pub fn is_document_label(label: &str) -> bool {
    label.starts_with(DOCUMENT_LABEL_PREFIX)
}

/// Dock のアイコンを押したときに開始ウィンドウを出し直すか。開いているウィンドウのラベルを受け取り、
/// 開始ウィンドウも文書のウィンドウもないときだけ真を返す（設定・接続情報のウィンドウは数えない）。
pub fn should_reopen_start<'a>(mut labels: impl Iterator<Item = &'a str>) -> bool {
    let start = AppWindow::Start.label();
    labels.all(|label| label != start && !is_document_label(label))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [AppWindow; 3] = [AppWindow::Start, AppWindow::Settings, AppWindow::Connection];

    #[test]
    fn ラベルは画面が振り分ける名前で互いに違う() {
        let labels: Vec<_> = ALL.iter().map(|w| w.label()).collect();
        assert_eq!(labels, ["main", "settings", "connection"]);
        assert!(labels.iter().all(|l| !is_document_label(l)));
    }

    #[test]
    fn 題名と大きさは_spec_の表のとおり() {
        assert_eq!(AppWindow::Start.title(), "with-editor");
        assert_eq!(AppWindow::Start.size(), (640.0, 520.0));
        assert_eq!(AppWindow::Settings.title(), "設定");
        assert_eq!(AppWindow::Settings.size(), (480.0, 320.0));
        assert_eq!(AppWindow::Connection.title(), "MCP の接続情報");
        assert_eq!(AppWindow::Connection.size().0, AppWindow::Start.size().0);
    }

    #[test]
    fn 文書のウィンドウのラベルを見分ける() {
        assert!(is_document_label("doc-1"));
        assert!(!is_document_label("main"));
        assert!(!is_document_label("document"));
    }

    #[test]
    fn dock_を押したら開始も文書もないときだけ開始ウィンドウを出し直す() {
        assert!(should_reopen_start([].into_iter()));
        assert!(should_reopen_start(["settings"].into_iter()));
        assert!(should_reopen_start(["connection", "settings"].into_iter()));
        assert!(!should_reopen_start(["main"].into_iter()));
        assert!(!should_reopen_start(["settings", "main"].into_iter()));
        assert!(!should_reopen_start(["doc-1"].into_iter()));
        assert!(!should_reopen_start(["connection", "doc-2"].into_iter()));
    }
}
