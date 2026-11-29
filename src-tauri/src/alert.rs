//! 閉じる・終了の確かめのダイアログ（`docs/spec/files.md` の「確かめのダイアログ」）。
//!
//! 文言・ボタンの並び（右から「保存」・「キャンセル」・左端に「保存しない」）・キー（Return・Esc・Cmd+D）・
//! ウィンドウのシートを決めて出すため、macOS では本体から `NSAlert` を直接出す。tauri-plugin-dialog（rfd）の
//! 3 つのボタンのメッセージでは、ボタンにキーを割り当てられず、日本語の題名の「キャンセル」「保存しない」に
//! Esc・Cmd+D が付くかは OS の言語の設定に任される（`docs/adr/2026-11-29-explicit-save-only.md`）。

use tauri::{AppHandle, Runtime};
use with_editor_core::closing::{Answer, Confirmation};

/// ウィンドウ `parent`（文書のウィンドウのラベル）のシートで確かめのダイアログを出し、押されたボタンを `answer` に渡す。
/// `parent` がない・見つからないときは、アプリのモーダルで出す。
pub fn confirm<R: Runtime>(
    app: &AppHandle<R>,
    parent: Option<&str>,
    dialog: &Confirmation,
    answer: impl FnOnce(Answer) + Send + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;
        let window = parent
            .and_then(|label| app.get_webview_window(label))
            .and_then(|window| window.ns_window().ok());
        macos::show(window, dialog, answer);
    }
    #[cfg(not(target_os = "macos"))]
    {
        use tauri::Manager;
        use tauri_plugin_dialog::{
            DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
        };
        let (save, dont_save) = (dialog.save.to_owned(), dialog.dont_save.to_owned());
        let mut message = app
            .dialog()
            .message(dialog.body.clone())
            .title(dialog.title.clone())
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::YesNoCancelCustom(
                dialog.save.into(),
                dialog.cancel.into(),
                dialog.dont_save.into(),
            ));
        if let Some(window) = parent.and_then(|label| app.get_webview_window(label)) {
            message = message.parent(&window);
        }
        message.show_with_result(move |result| {
            answer(match result {
                MessageDialogResult::Custom(pressed) if pressed == save => Answer::Save,
                MessageDialogResult::Custom(pressed) if pressed == dont_save => Answer::DontSave,
                _ => Answer::Cancel,
            })
        });
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::{cell::RefCell, ffi::c_void};

    use block2::RcBlock;
    use objc2::{MainThreadMarker, rc::Retained};
    use objc2_app_kit::{
        NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAlertStyle,
        NSEventModifierFlags, NSModalResponse, NSWindow,
    };
    use objc2_foundation::NSString;
    use with_editor_core::closing::{Answer, Confirmation};

    /// `window`（`NSWindow` のポインタ）のシートで出す。なければアプリのモーダルで出す。main thread で呼ぶ。
    pub fn show(
        window: Option<*mut c_void>,
        dialog: &Confirmation,
        answer: impl FnOnce(Answer) + Send + 'static,
    ) {
        let Some(mtm) = MainThreadMarker::new() else {
            eprintln!("確かめのダイアログは main thread で出す");
            answer(Answer::Cancel);
            return;
        };
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str(&dialog.title));
        alert.setInformativeText(&NSString::from_str(&dialog.body));
        // NSAlert は足した順に右から並べ、3 つ目を左端に離して置く。1 つ目が既定のボタン。
        let save = alert.addButtonWithTitle(&NSString::from_str(dialog.save));
        save.setKeyEquivalent(&NSString::from_str("\r"));
        let cancel = alert.addButtonWithTitle(&NSString::from_str(dialog.cancel));
        cancel.setKeyEquivalent(&NSString::from_str("\u{1b}"));
        let dont_save = alert.addButtonWithTitle(&NSString::from_str(dialog.dont_save));
        dont_save.setKeyEquivalent(&NSString::from_str("d"));
        dont_save.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);

        // 答えるまでダイアログを持ち続け、答えたら放す。
        let pending = RefCell::new(Some((answer, Retained::clone(&alert))));
        let handler = RcBlock::new(move |response: NSModalResponse| {
            if let Some((answer, _alert)) = pending.borrow_mut().take() {
                answer(answer_of(response));
            }
        });
        let sheet = window.and_then(|window| {
            // SAFETY: Tauri の `ns_window` は、生きている文書のウィンドウの `NSWindow` を指す。
            unsafe { Retained::retain(window.cast::<NSWindow>()) }
        });
        match sheet {
            Some(sheet) => alert.beginSheetModalForWindow_completionHandler(&sheet, Some(&handler)),
            None => handler.call((alert.runModal(),)),
        }
    }

    fn answer_of(response: NSModalResponse) -> Answer {
        if response == NSAlertFirstButtonReturn {
            Answer::Save
        } else if response == NSAlertSecondButtonReturn {
            Answer::Cancel
        } else {
            // 3 つ目（NSAlertThirdButtonReturn）。
            Answer::DontSave
        }
    }
}
