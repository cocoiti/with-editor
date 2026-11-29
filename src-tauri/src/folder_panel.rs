//! 「移動…」の、OS のフォルダを選ぶ画面（`docs/spec/files.md` の「名称変更と移動」の「移動の画面」）。
//!
//! 決めるボタンの文言を `移動` にするため、macOS では本体から `NSOpenPanel` を直接出す（tauri-plugin-dialog（rfd）には
//! ボタンの文言（`prompt`）を決める手段がない。`docs/adr/2026-11-29-relocate-open-document.md`）。ほかの OS では
//! dialog のプラグインのフォルダを選ぶ画面を、題名を `移動` にして出す。

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager, Runtime};

/// ウィンドウ `parent` のシートで、フォルダを 1 つ選ぶ画面を出す。決めるボタンは `prompt`、既定の場所は `directory`
/// （なければ OS の既定の場所）で、新しいフォルダを作れる。選んだら `chosen(Some(フォルダ))`、取り消したら
/// `chosen(None)` を呼ぶ。`parent` が見つからないときはアプリのモーダルで出す。main thread で呼ぶ。
pub fn pick_folder<R: Runtime>(
    app: &AppHandle<R>,
    parent: Option<&str>,
    prompt: &str,
    directory: Option<&Path>,
    chosen: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        let window = parent
            .and_then(|label| app.get_webview_window(label))
            .and_then(|window| window.ns_window().ok());
        macos::pick_folder(window, prompt, directory, chosen);
    }
    #[cfg(not(target_os = "macos"))]
    {
        use tauri_plugin_dialog::DialogExt;
        let mut dialog = app
            .dialog()
            .file()
            .set_title(prompt)
            .set_can_create_directories(true);
        if let Some(directory) = directory {
            dialog = dialog.set_directory(directory);
        }
        if let Some(window) = parent.and_then(|label| app.get_webview_window(label)) {
            dialog = dialog.set_parent(&window);
        }
        dialog.pick_folder(move |picked| {
            chosen(picked.and_then(|picked| picked.into_path().ok()));
        });
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::{
        cell::RefCell,
        ffi::c_void,
        path::{Path, PathBuf},
    };

    use block2::RcBlock;
    use objc2::{MainThreadMarker, rc::Retained};
    use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSOpenPanel, NSWindow};
    use objc2_foundation::{NSString, NSURL};

    /// `window`（`NSWindow` のポインタ）のシートで出す。なければアプリのモーダルで出す。
    pub fn pick_folder(
        window: Option<*mut c_void>,
        prompt: &str,
        directory: Option<&Path>,
        chosen: impl FnOnce(Option<PathBuf>) + Send + 'static,
    ) {
        let Some(mtm) = MainThreadMarker::new() else {
            eprintln!("フォルダを選ぶ画面は main thread で出す");
            chosen(None);
            return;
        };
        let panel = NSOpenPanel::openPanel(mtm);
        panel.setCanChooseFiles(false);
        panel.setCanChooseDirectories(true);
        panel.setAllowsMultipleSelection(false);
        panel.setCanCreateDirectories(true);
        panel.setPrompt(Some(&NSString::from_str(prompt)));
        if let Some(directory) = directory.and_then(Path::to_str) {
            let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(directory), true);
            panel.setDirectoryURL(Some(&url));
        }

        // 答えるまで画面を持ち続け、答えたら放す。
        let pending = RefCell::new(Some((chosen, Retained::clone(&panel))));
        let handler = RcBlock::new(move |response: NSModalResponse| {
            if let Some((chosen, panel)) = pending.borrow_mut().take() {
                let picked = (response == NSModalResponseOK)
                    .then(|| panel.URL())
                    .flatten()
                    .and_then(|url| url.path())
                    .map(|path| PathBuf::from(path.to_string()));
                chosen(picked);
            }
        });
        let sheet = window.and_then(|window| {
            // SAFETY: Tauri の `ns_window` は、生きている文書のウィンドウの `NSWindow` を指す。
            unsafe { Retained::retain(window.cast::<NSWindow>()) }
        });
        match sheet {
            Some(sheet) => panel.beginSheetModalForWindow_completionHandler(&sheet, &handler),
            None => handler.call((panel.runModal(),)),
        }
    }
}
