//! 印刷（`docs/spec/editor.md` の「プリント」）。入口はメニューの「ファイル」の「プリント…」（`crate::menu`）だけ。
//!
//! 選んだら、保存と同じく画面に送り切らせてから（`crate::closing::flush_then`）、その文書のタブのある文書のウィンドウに
//! [`MENU_PRINT`] を送る。画面は選んでいるタブの今の出し方の中身を印刷の要素に入れ（`src/document/print.ts`。見せ方は
//! `@media print`）、描き終えたらコマンド `window_print` で [`run`] を頼む。[`run`] はそのウィンドウの WKWebView の
//! 印刷（`printOperationWithPrintInfo:`）を、macOS のプリントのダイアログ（ウィンドウのシート）で始める。
//!
//! Tauri の `WebviewWindow::print` は余白を 0 にして共有の `NSPrintInfo` に書く（wry の `PrintOptions` の既定）ので
//! 使わず、OS の既定の余白のまま同じ WKWebView の印刷を呼ぶ（`docs/adr/2026-11-29-print-via-webview.md`）。

use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};

use crate::{
    closing::{self, DocumentRef},
    tabs::TabState,
};

/// 送り切ったあと、文書のタブのある文書のウィンドウに送るイベント。中身は [`DocumentRef`]。画面は、その文書が
/// 選んでいるタブの文書なら印刷の中身を整えて `window_print` を呼ぶ。
pub const MENU_PRINT: &str = "menu-print";

/// 文書 `document` を印刷する。送り切らせてから、その文書のウィンドウの画面に印刷の中身を整えさせる。
pub fn request<R: Runtime>(app: &AppHandle<R>, document: String) {
    closing::flush_then(app, vec![document.clone()], move |app, _| {
        let Some(label) = app.state::<TabState>().window_of(&document) else {
            return;
        };
        let event = DocumentRef {
            document_id: document,
        };
        if let Err(e) = app.emit_to(label.as_str(), MENU_PRINT, event) {
            eprintln!("{label} に印刷を頼めない: {e}");
        }
    });
}

/// ウィンドウ `window` の WebView を、macOS のプリントのダイアログで印刷する。ダイアログを出したら戻る（キャンセル・
/// 印刷はダイアログの中で終わる）。そのウィンドウにシートがもう出ているときは何もしない。
pub fn run<R: Runtime>(window: &WebviewWindow<R>) -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    {
        window.with_webview(|webview| {
            // SAFETY: `inner` はこのウィンドウの WKWebView、`ns_window` はその NSWindow で、どちらもこの main thread の
            // 呼び出しの間は生きている。
            unsafe { run_print_operation(webview.inner().cast(), webview.ns_window().cast()) }
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.print()
    }
}

/// WKWebView `webview` の印刷を、共有の `NSPrintInfo`（OS の既定の用紙と余白）で、ウィンドウ `window` のシートとして
/// 始める。WKWebView の `printOperationWithPrintInfo:` は macOS 11 から。
#[cfg(target_os = "macos")]
unsafe fn run_print_operation(
    webview: *mut objc2::runtime::AnyObject,
    window: *mut objc2_app_kit::NSWindow,
) {
    use objc2::{msg_send, rc::Retained, sel};
    use objc2_app_kit::{NSPrintInfo, NSPrintOperation};

    // SAFETY: 呼び出し元が、どちらも生きている WKWebView と NSWindow のポインタを渡す。
    let (Some(webview), Some(window)) = (unsafe { webview.as_ref() }, unsafe { window.as_ref() })
    else {
        return;
    };
    let can_print: bool =
        unsafe { msg_send![webview, respondsToSelector: sel!(printOperationWithPrintInfo:)] };
    if !can_print {
        eprintln!("この macOS の WebView は印刷できない");
        return;
    }
    // 印刷のダイアログか、ほかの確かめのシートがもう出ていれば、重ねて出さない。
    if window.attachedSheet().is_some() {
        return;
    }
    let info = NSPrintInfo::sharedPrintInfo();
    let operation: Retained<NSPrintOperation> =
        unsafe { msg_send![webview, printOperationWithPrintInfo: &*info] };
    operation.setCanSpawnSeparateThread(true);
    unsafe {
        operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
            window,
            None,
            None,
            std::ptr::null_mut(),
        );
    }
}
