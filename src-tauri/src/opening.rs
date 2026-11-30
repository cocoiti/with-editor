//! 「開く…」のほかの開く手段と、2 つ以上を一度に開くとき（`docs/spec/files.md` の「ほかの開く手段」「複数を開くとき」）
//! の、ウィンドウ・ダイアログへの橋渡し。
//!
//! 「開く…」で選んだファイル（複数を選べる。`crate::files::open_file`）、macOS から開くように頼まれたファイル・フォルダ
//! （Finder の「このアプリケーションで開く」・ダブルクリック・`open -a`・Dock のアイコンへのドロップ。`RunEvent::Opened`）、
//! 文書のウィンドウと開始ウィンドウにドロップしたファイル・フォルダ（`crate::file_drop`）を、どれも
//! [`open_paths`] で開く。開く順・開く先・まとめたダイアログは `with_editor_core::opening` に置く。
//!
//! 起動の途中に届いた頼みは `LaunchRequests` に控え、復元のダイアログ・前回のウィンドウの開き直し・控えの文書を
//! 済ませてから（[`finish_launch`]）開く（`docs/spec/app.md` の「起動と終了」）。
//!
//! 書類の種類（Finder の「このアプリケーションで開く」に出るファイル）の登録は `src-tauri/tauri.conf.json` の
//! `bundle.fileAssociations` と `src-tauri/Info.plist`（`docs/adr/2026-11-29-document-types-text-alternate.md`）。

use std::{
    io,
    path::{Path, PathBuf},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, Url};
use with_editor_core::{
    document::Registry,
    files::Notice,
    opening::{self, LaunchRequests, Presenter},
    sync::{DocumentWindows, OpenedWindow},
};

use crate::{
    commands::document::{present_in, present_in_new_window},
    file_drop::FileDrag,
    files::show_notice_then,
    tabs::{self, TabState},
    windows::{self, AppWindow},
};

/// ファイルをドラッグしてウィンドウの上に入れている間・出したときに、そのウィンドウの画面に送るイベント（ドロップの枠を
/// 出し入れする。`docs/spec/files.md` の「ドロップの印」）。中身は [`DropTarget`]。
// macOS の部品（AppKit のドラッグ・開く頼み・Dock）からだけ使う。Linux の開発用のビルド（E2E）では使わない。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const DROP_TARGET: &str = "drop-target";

/// [`DROP_TARGET`] の中身。
// macOS の部品（AppKit のドラッグ・開く頼み・Dock）からだけ使う。Linux の開発用のビルド（E2E）では使わない。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DropTarget {
    /// ファイルをドラッグしてウィンドウの上に入れている。
    pub active: bool,
}

/// 開いた文書のタブを、アプリのウィンドウに置いて出す。
struct AppPresenter<'a, R: Runtime> {
    app: &'a AppHandle<R>,
}

impl<R: Runtime> Presenter for AppPresenter<'_, R> {
    fn present(&mut self, opened: &OpenedWindow, window: Option<&str>) -> Result<String, String> {
        let shown = match window {
            Some(window) => present_in(self.app, Some(window), opened),
            None => present_in_new_window(self.app, opened),
        };
        shown
            .map(|window| window.label().to_owned())
            .map_err(|e| e.to_string())
    }

    fn open_folder(&mut self, folder: &Path) -> io::Result<()> {
        crate::folders::show_folder(self.app, folder)
    }
}

/// `paths` を渡された順に開く。ファイルは文書のウィンドウ `target`（なければ最後に前面にあった文書のウィンドウ。それも
/// なければ新しい文書のウィンドウ）のタブにし、開き終えたら最後に開けたファイルのタブを選んでそのウィンドウを前に
/// 出す。開けたファイルを開いた順に最近使った項目に足す。開けなかったものがあればダイアログを出し、閉じたあとに
/// `then` を呼ぶ（なければすぐ呼ぶ）。ダイアログは、開き始めたウィンドウ `origin`（「開く…」を選んだときに前にあった
/// ウィンドウ・ドロップしたウィンドウ）のシートで出す（[`notice_parent`]）。`origin` がない（macOS から頼まれた・起動の
/// 途中）ときはアプリのダイアログで出す。main thread で呼ぶ。
pub fn open_paths<R: Runtime>(
    app: &AppHandle<R>,
    paths: &[PathBuf],
    target: Option<&str>,
    origin: Option<&str>,
    then: impl FnOnce(&AppHandle<R>) + Send + 'static,
) {
    let target = target.map(str::to_owned).or_else(|| {
        app.state::<TabState>()
            .lock()
            .last_focused()
            .map(str::to_owned)
    });
    let opened = opening::open_paths(
        &app.state::<DocumentWindows>(),
        &app.state::<Registry>(),
        paths,
        target.as_deref(),
        &mut AppPresenter { app },
    );
    for document in &opened.documents {
        crate::recent::record_document(app, document);
    }
    if let Some(last) = &opened.last {
        tabs::select_and_show(app, last);
    }
    let last_window = opened
        .last
        .as_deref()
        .and_then(|last| app.state::<TabState>().window_of(last));
    let parent = notice_parent(
        origin,
        origin.is_some_and(|label| app.get_webview_window(label).is_some()),
        opened.any_opened(),
        last_window.as_deref(),
    );
    finish_with(app, parent.as_deref(), opened.notice(), then);
}

/// 開けなかったことを知らせるダイアログを出すウィンドウ（`docs/spec/files.md` の「知らせのダイアログ」の「出す先」）。
/// `origin` は開き始めたウィンドウ、`origin_open` はそれがまだあるか、`any_opened` は開けたものがあるか、
/// `last_window` は最後に開けたファイルのタブを置いた文書のウィンドウ。開き始めたウィンドウがあればそのシート。開始
/// ウィンドウから開いて開けたものがあれば、開始ウィンドウは閉じるので、開けたファイルを入れた文書のウィンドウのシート。
/// `origin` がない（macOS から頼まれた・起動の途中）か、出す先のウィンドウがなければ `None`（アプリのダイアログ）。
fn notice_parent(
    origin: Option<&str>,
    origin_open: bool,
    any_opened: bool,
    last_window: Option<&str>,
) -> Option<String> {
    let origin = origin?;
    let start_closes = origin == AppWindow::Start.label() && any_opened;
    if origin_open && !start_closes {
        return Some(origin.to_owned());
    }
    last_window.map(str::to_owned)
}

fn finish_with<R: Runtime>(
    app: &AppHandle<R>,
    parent: Option<&str>,
    notice: Option<Notice>,
    then: impl FnOnce(&AppHandle<R>) + Send + 'static,
) {
    match notice {
        Some(notice) => show_notice_then(app, parent, &notice, then),
        None => then(app),
    }
}

/// macOS から開くように頼まれた（`RunEvent::Opened`）。起動の途中なら控え、起動を済ませたあとなら最後に前面にあった
/// 文書のウィンドウに開く。開けなかったことは、文書のウィンドウがあってもアプリのダイアログで知らせる（操作を始めた
/// ウィンドウがない）。ファイルの URL でないものは無視する。main thread で呼ぶ。
// macOS の部品（AppKit のドラッグ・開く頼み・Dock）からだけ使う。Linux の開発用のビルド（E2E）では使わない。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn opened<R: Runtime>(app: &AppHandle<R>, urls: &[Url]) {
    let paths = file_paths(urls);
    if paths.is_empty() {
        return;
    }
    if let Some(paths) = app.state::<LaunchRequests>().request(paths) {
        open_paths(app, &paths, None, None, |_| {});
    }
}

/// URL のうちファイルの URL を、パスにして順に返す。
// macOS の部品（AppKit のドラッグ・開く頼み・Dock）からだけ使う。Linux の開発用のビルド（E2E）では使わない。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn file_paths(urls: &[Url]) -> Vec<PathBuf> {
    urls.iter()
        .filter(|url| url.scheme() == "file")
        .filter_map(|url| match url.to_file_path() {
            Ok(path) => Some(path),
            Err(()) => {
                eprintln!("開くように頼まれた {url} をパスにできない");
                None
            }
        })
        .collect()
}

/// 起動の順（復元のダイアログ・前回のウィンドウの開き直し・控えの文書）を済ませた。控えた頼みを開き、そのあと文書の
/// ウィンドウが 1 つもなければ（開けないダイアログを閉じてから）開始ウィンドウを出す。main thread で呼ぶ。
pub fn finish_launch<R: Runtime>(app: &AppHandle<R>) {
    let pending = app.state::<LaunchRequests>().finish();
    open_paths(app, &pending, None, None, |app| {
        if app.state::<TabState>().lock().is_empty()
            && let Err(e) = AppWindow::Start.show(app)
        {
            eprintln!("開始ウィンドウを開けない: {e}");
        }
    });
}

/// ファイルのドロップを受けるウィンドウか。文書のウィンドウ（フォルダのウィンドウを含む）と開始ウィンドウだけが受ける
/// （`docs/spec/files.md` の「ほかの開く手段」）。
// macOS の部品（AppKit のドラッグ・開く頼み・Dock）からだけ使う。Linux の開発用のビルド（E2E）では使わない。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn accepts_drop(label: &str) -> bool {
    windows::holds_sheets(label)
}

/// ウィンドウ `label` へのファイルのドラッグとドロップ（`docs/spec/files.md` の「ほかの開く手段」「ドロップの印」）。
/// 受けないウィンドウ（[`accepts_drop`] でないもの）へのものは無視する。文字のドラッグ（ファイルを含まない）はここに
/// 来ない（`crate::file_drop` が WebView に渡す）。main thread で呼ぶ。
// macOS の部品（AppKit のドラッグ・開く頼み・Dock）からだけ使う。Linux の開発用のビルド（E2E）では使わない。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn drag_drop<R: Runtime>(app: &AppHandle<R>, label: &str, drag: FileDrag) {
    if !accepts_drop(label) {
        return;
    }
    let frame = |active: bool| {
        // 送れないのはウィンドウがないときだけ。
        let _ = app.emit_to(label, DROP_TARGET, DropTarget { active });
    };
    match drag {
        FileDrag::Enter => frame(true),
        FileDrag::Leave => frame(false),
        FileDrag::Drop(paths) => {
            frame(false);
            if paths.is_empty() {
                return;
            }
            // 開始ウィンドウへのドロップは「開く…」と同じ開く先、文書のウィンドウへのドロップはそのウィンドウ。
            // 開けなかったことは、どちらもドロップしたウィンドウのシートで知らせる。
            let start = label == AppWindow::Start.label();
            let target = (!start).then_some(label);
            open_paths(app, &paths, target, Some(label), |_| {});
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 開けないダイアログは開き始めたウィンドウのシートに出す() {
        assert_eq!(
            notice_parent(Some("document-1"), true, true, Some("document-2")),
            Some("document-1".to_owned())
        );
        // 開始ウィンドウから開いて開けたものがあれば、開けたファイルを入れた文書のウィンドウ。
        assert_eq!(
            notice_parent(Some("main"), true, true, Some("document-1")),
            Some("document-1".to_owned())
        );
        // 1 つも開けなければ開始ウィンドウが残るので、そのシート。
        assert_eq!(
            notice_parent(Some("main"), true, false, None),
            Some("main".to_owned())
        );
        // 開き始めたウィンドウがもうなければ、開けたファイルを入れた文書のウィンドウ。なければアプリのダイアログ。
        assert_eq!(
            notice_parent(Some("document-1"), false, true, Some("document-2")),
            Some("document-2".to_owned())
        );
        assert_eq!(notice_parent(Some("document-1"), false, false, None), None);
        // macOS から頼まれた・起動の途中は、文書のウィンドウがあってもアプリのダイアログ。
        assert_eq!(notice_parent(None, false, true, Some("document-1")), None);
    }

    #[test]
    fn ファイルの_url_だけをパスにする() {
        let urls = [
            Url::parse("file:///tmp/a%20b.md").unwrap(),
            Url::parse("https://example.com/c.md").unwrap(),
            Url::parse("file:///tmp/notes/").unwrap(),
        ];
        assert_eq!(
            file_paths(&urls),
            [PathBuf::from("/tmp/a b.md"), PathBuf::from("/tmp/notes/")]
        );
    }
}
