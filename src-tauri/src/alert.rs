//! 閉じる・終了の確かめのダイアログ（`docs/spec/files.md` の「確かめのダイアログ」）と、保存の前の上書きの確かめの
//! シート（「上書きの確かめ」。`docs/adr/2026-11-29-external-change-merge-unless-overlapping.md`）と、起動のときの
//! 復元のダイアログ（「復元」）と、文字コードを指定して開き直すときの確かめ・開き直せないときのシート（「開き直す」）と、
//! 最後に保存した版に戻すときの確かめ・戻せないときのシート（「最後に保存した版に戻す」。シートの形は開き直すときと同じ）と、
//! 開けない・保存できない・閉じられないことの知らせ（「知らせのダイアログ」）と、
//! トークンを作り直す前の確かめ（`docs/spec/app.md` の「トークンの作り直し」。シートの形は開き直すときと同じ）。
//!
//! どれも、操作を始めたウィンドウ（文書のウィンドウ・開始ウィンドウ。トークンの作り直しは設定のウィンドウ）があればそのシート（`beginSheetModalForWindow:`。
//! そのウィンドウだけを止める）で出し、ないときはアプリのモーダルで出す（「知らせのダイアログ」の「出す先」。
//! `docs/adr/2026-11-30-error-alerts-as-sheets.md`）。同じウィンドウにシートが出ているときは、AppKit が重ねずに
//! 今のシートを閉じてから次のシートを出す。
//!
//! 文言・ボタンの並び（右から「保存」・「キャンセル」・左端に「保存しない」）・キー（Return・Esc・Cmd+D）・
//! ウィンドウのシートを決めて出すため、macOS では本体から `NSAlert` を直接出す。tauri-plugin-dialog（rfd）の
//! 3 つのボタンのメッセージでは、ボタンにキーを割り当てられず、日本語の題名の「キャンセル」「保存しない」に
//! Esc・Cmd+D が付くかは OS の言語の設定に任される（`docs/adr/2026-11-29-explicit-save-only.md`）。

use tauri::{AppHandle, Runtime};
use with_editor_core::{
    closing::{Answer, CannotClose, Confirmation},
    recovery::RecoveryPrompt,
    reopen::{ReopenConfirmation, ReopenFailure},
    save::{OverwriteAnswer, OverwriteConfirmation},
};

/// ウィンドウ `parent` のシートで、未保存の文書を開き直す前（最後に保存した版に戻す前・トークンを作り直す前）の確かめを
/// 出し、「開き直す」（「戻す」「作り直す」）なら `answer(true)` を渡す。ボタンは右に「キャンセル」（既定。Return・Esc）、その左に `dialog.reopen`。`parent` が見つからないときはアプリの
/// モーダルで出す。main thread で呼ぶ。
pub fn confirm_reopen<R: Runtime>(
    app: &AppHandle<R>,
    parent: Option<&str>,
    dialog: &ReopenConfirmation,
    answer: impl FnOnce(bool) + Send + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;
        let window = parent
            .and_then(|label| app.get_webview_window(label))
            .and_then(|window| window.ns_window().ok());
        macos::show_reopen(window, dialog, answer);
    }
    #[cfg(not(target_os = "macos"))]
    {
        use tauri::Manager;
        use tauri_plugin_dialog::{
            DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
        };
        let reopen = dialog.reopen.to_owned();
        let mut message = app
            .dialog()
            .message(dialog.body)
            .title(dialog.title.clone())
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                dialog.reopen.into(),
                dialog.cancel.into(),
            ));
        if let Some(window) = parent.and_then(|label| app.get_webview_window(label)) {
            message = message.parent(&window);
        }
        message.show_with_result(move |result| {
            answer(matches!(result, MessageDialogResult::Custom(pressed) if pressed == reopen))
        });
    }
}

/// ウィンドウ `parent` のシートで、開き直せない（最後に保存した版に戻せない）ことを知らせる（ボタンは「OK」）。`parent` が見つからないときはアプリの
/// モーダルで出す。main thread で呼ぶ。
pub fn notify_reopen_failure<R: Runtime>(
    app: &AppHandle<R>,
    parent: Option<&str>,
    failure: &ReopenFailure,
) {
    notify(app, parent, &failure.title, &failure.body, || {});
}

/// 題名 `title`・本文 `body`・ボタン「OK」（Return・Esc）の警告を、ウィンドウ `parent`（文書のウィンドウ・開始ウィンドウの
/// ラベル）のシートで出し、「OK」で閉じたら `then` を呼ぶ（main thread で）。`parent` がない・見つからないときは
/// アプリのモーダルで出す（`docs/spec/files.md` の「知らせのダイアログ」の「出す先」）。main thread で呼ぶ。
pub fn notify<R: Runtime>(
    app: &AppHandle<R>,
    parent: Option<&str>,
    title: &str,
    body: &str,
    then: impl FnOnce() + Send + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        macos::show_notice(ns_window(app, parent), title, body, then);
    }
    #[cfg(not(target_os = "macos"))]
    {
        use tauri::Manager;
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
        let mut message = app
            .dialog()
            .message(body.to_owned())
            .title(title.to_owned())
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCustom("OK".into()));
        if let Some(window) = parent.and_then(|label| app.get_webview_window(label)) {
            message = message.parent(&window);
        }
        message.show(move |_| then());
    }
}

/// 閉じられないときのダイアログ（題名 `閉じられません`。`docs/spec/files.md` の「閉じる」）を、ウィンドウ `parent`（その
/// 文書のウィンドウ）のシートで出し、「保存せずに閉じる」なら `answer(true)`、「キャンセル」なら `answer(false)` を渡す。
/// ボタンは右に「保存せずに閉じる」（Return）、その左に「キャンセル」（Esc）。`parent` が見つからないときはアプリの
/// モーダルで出す。main thread で呼ぶ。
pub fn ask_close_without_saving<R: Runtime>(
    app: &AppHandle<R>,
    parent: Option<&str>,
    dialog: &CannotClose,
    answer: impl FnOnce(bool) + Send + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        macos::show_cannot_close(ns_window(app, parent), dialog, answer);
    }
    #[cfg(not(target_os = "macos"))]
    {
        use tauri::Manager;
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
        let mut message = app
            .dialog()
            .message(dialog.body.clone())
            .title(dialog.title)
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                dialog.discard.into(),
                dialog.cancel.into(),
            ));
        if let Some(window) = parent.and_then(|label| app.get_webview_window(label)) {
            message = message.parent(&window);
        }
        message.show(answer);
    }
}

/// ウィンドウ `parent` の `NSWindow`。ない・見つからないときは `None`（アプリのモーダルで出す）。
#[cfg(target_os = "macos")]
fn ns_window<R: Runtime>(
    app: &AppHandle<R>,
    parent: Option<&str>,
) -> Option<*mut std::ffi::c_void> {
    use tauri::Manager;
    parent
        .and_then(|label| app.get_webview_window(label))
        .and_then(|window| window.ns_window().ok())
}

/// 復元のダイアログをアプリのモーダルで出し、「復元」なら `answer(true)`、「破棄」なら `answer(false)` を渡す。
/// ボタンは右に「復元」（既定。Return）、その左に「破棄」。Esc には何も割り当てない。main thread で呼ぶ。
pub fn ask_recovery<R: Runtime>(
    app: &AppHandle<R>,
    dialog: &RecoveryPrompt,
    answer: impl FnOnce(bool) + Send + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        macos::show_recovery(dialog, answer);
    }
    #[cfg(not(target_os = "macos"))]
    {
        use tauri_plugin_dialog::{
            DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
        };
        let discard = dialog.discard.to_owned();
        app.dialog()
            .message(dialog.body.clone())
            .title(dialog.title)
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                dialog.restore.into(),
                dialog.discard.into(),
            ))
            .show_with_result(move |result| {
                // 「破棄」を押したときだけ消す（閉じただけで変更を失わない）。
                answer(
                    !matches!(result, MessageDialogResult::Custom(pressed) if pressed == discard),
                )
            });
    }
}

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

/// ウィンドウ `parent` のシートで上書きの確かめを出し、押されたボタンを `answer` に渡す。ボタンは右から「キャンセル」
/// （既定。Return・Esc）・「上書き保存」・左端に「ディスクの内容にする」。`parent` が見つからないときはアプリの
/// モーダルで出す。
pub fn confirm_overwrite<R: Runtime>(
    app: &AppHandle<R>,
    parent: Option<&str>,
    dialog: &OverwriteConfirmation,
    answer: impl FnOnce(OverwriteAnswer) + Send + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;
        let window = parent
            .and_then(|label| app.get_webview_window(label))
            .and_then(|window| window.ns_window().ok());
        macos::show_overwrite(window, dialog, answer);
    }
    #[cfg(not(target_os = "macos"))]
    {
        use tauri::Manager;
        use tauri_plugin_dialog::{
            DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
        };
        let (overwrite, use_disk) = (dialog.overwrite.to_owned(), dialog.use_disk.to_owned());
        let mut message = app
            .dialog()
            .message(dialog.body)
            .title(dialog.title.clone())
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::YesNoCancelCustom(
                dialog.cancel.into(),
                dialog.overwrite.into(),
                dialog.use_disk.into(),
            ));
        if let Some(window) = parent.and_then(|label| app.get_webview_window(label)) {
            message = message.parent(&window);
        }
        message.show_with_result(move |result| {
            answer(match result {
                MessageDialogResult::Custom(pressed) if pressed == overwrite => {
                    OverwriteAnswer::Overwrite
                }
                MessageDialogResult::Custom(pressed) if pressed == use_disk => {
                    OverwriteAnswer::UseDisk
                }
                _ => OverwriteAnswer::Cancel,
            })
        });
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::{cell::RefCell, ffi::c_void};

    use block2::RcBlock;
    use objc2::{MainThreadMarker, rc::Retained, runtime::AnyObject};
    use objc2_app_kit::{
        NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAlertStyle, NSButton,
        NSEvent, NSEventMask, NSEventModifierFlags, NSModalResponse, NSWindow,
    };
    use objc2_foundation::NSString;
    use with_editor_core::{
        closing::{Answer, CannotClose, Confirmation},
        recovery::RecoveryPrompt,
        reopen::ReopenConfirmation,
        save::{OverwriteAnswer, OverwriteConfirmation},
    };

    /// Esc のキーのコード。
    const ESCAPE_KEY_CODE: u16 = 53;

    /// 復元のダイアログをアプリのモーダルで出す。main thread で呼ぶ。
    pub fn show_recovery(dialog: &RecoveryPrompt, answer: impl FnOnce(bool) + Send + 'static) {
        let Some(mtm) = MainThreadMarker::new() else {
            eprintln!("復元のダイアログは main thread で出す");
            // 控えを消さずに残し、次の起動でまた尋ねる。
            return;
        };
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str(dialog.title));
        alert.setInformativeText(&NSString::from_str(&dialog.body));
        // 足した順に右から並ぶ。1 つ目が既定のボタン。変更を失うほうの「破棄」には Esc を含めてキーを付けない。
        let restore = alert.addButtonWithTitle(&NSString::from_str(dialog.restore));
        restore.setKeyEquivalent(&NSString::from_str("\r"));
        let discard = alert.addButtonWithTitle(&NSString::from_str(dialog.discard));
        discard.setKeyEquivalent(&NSString::from_str(""));
        let response = alert.runModal();
        answer(response == NSAlertFirstButtonReturn);
    }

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

    /// 上書きの確かめを `window`（`NSWindow` のポインタ）のシートで出す。なければアプリのモーダルで出す。main thread で
    /// 呼ぶ。
    pub fn show_overwrite(
        window: Option<*mut c_void>,
        dialog: &OverwriteConfirmation,
        answer: impl FnOnce(OverwriteAnswer) + Send + 'static,
    ) {
        let Some(mtm) = MainThreadMarker::new() else {
            eprintln!("上書きの確かめは main thread で出す");
            answer(OverwriteAnswer::Cancel);
            return;
        };
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str(&dialog.title));
        alert.setInformativeText(&NSString::from_str(dialog.body));
        // 足した順に右から並び、3 つ目は左端に離れる。失われる操作を既定にしないよう、「キャンセル」を既定（Return）にする。
        let cancel = alert.addButtonWithTitle(&NSString::from_str(dialog.cancel));
        cancel.setKeyEquivalent(&NSString::from_str("\r"));
        alert.addButtonWithTitle(&NSString::from_str(dialog.overwrite));
        alert.addButtonWithTitle(&NSString::from_str(dialog.use_disk));
        let monitor = escape_presses(mtm, &alert, cancel);

        let pending = RefCell::new(Some((answer, Retained::clone(&alert), monitor)));
        let handler = RcBlock::new(move |response: NSModalResponse| {
            if let Some((answer, _alert, monitor)) = pending.borrow_mut().take() {
                if let Some(monitor) = monitor {
                    // SAFETY: `addLocalMonitorForEventsMatchingMask_handler` が返したもの。
                    unsafe { NSEvent::removeMonitor(&monitor) };
                }
                answer(overwrite_answer_of(response));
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

    /// 1 つのボタンにはキーを 1 つしか割り当てられないので、Return を既定のボタンに割り当てたアラートでは、Esc は
    /// シートが前にある間だけキーの入力を見て `cancel` を押す。返した監視は、答えたら外す。
    fn escape_presses(
        mtm: MainThreadMarker,
        alert: &NSAlert,
        cancel: Retained<NSButton>,
    ) -> Option<Retained<AnyObject>> {
        let alert_window = alert.window();
        let escape = RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit は生きているイベントを渡す。
            let event_ref = unsafe { event.as_ref() };
            let on_alert = event_ref
                .window(mtm)
                .is_some_and(|w| Retained::as_ptr(&w) == Retained::as_ptr(&alert_window));
            if on_alert && event_ref.keyCode() == ESCAPE_KEY_CODE {
                // SAFETY: シートの「キャンセル」のボタンは、アラートが生きている間はある。
                unsafe { cancel.performClick(None) };
                return std::ptr::null_mut();
            }
            event.as_ptr()
        });
        // SAFETY: 渡すブロックはイベントを返すか null を返す。
        unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &escape)
        }
    }

    /// `alert` を `window`（`NSWindow` のポインタ）のシートで出し、答えたら `handler` を呼ぶ。なければアプリのモーダルで
    /// 出す。
    fn present(
        alert: &NSAlert,
        window: Option<*mut c_void>,
        handler: &block2::Block<dyn Fn(NSModalResponse)>,
    ) {
        let sheet = window.and_then(|window| {
            // SAFETY: Tauri の `ns_window` は、生きている文書のウィンドウの `NSWindow` を指す。
            unsafe { Retained::retain(window.cast::<NSWindow>()) }
        });
        match sheet {
            Some(sheet) => alert.beginSheetModalForWindow_completionHandler(&sheet, Some(handler)),
            None => handler.call((alert.runModal(),)),
        }
    }

    /// 未保存の文書を開き直す前の確かめを `window` のシートで出す。ボタンは右に「キャンセル」（既定。Return・Esc）、
    /// その左に「開き直す」（取り返せない操作を既定にしない）。main thread で呼ぶ。
    pub fn show_reopen(
        window: Option<*mut c_void>,
        dialog: &ReopenConfirmation,
        answer: impl FnOnce(bool) + Send + 'static,
    ) {
        let Some(mtm) = MainThreadMarker::new() else {
            eprintln!("開き直す前の確かめは main thread で出す");
            answer(false);
            return;
        };
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str(&dialog.title));
        alert.setInformativeText(&NSString::from_str(dialog.body));
        // 足した順に右から並ぶ。1 つ目が既定のボタン。
        let cancel = alert.addButtonWithTitle(&NSString::from_str(dialog.cancel));
        cancel.setKeyEquivalent(&NSString::from_str("\r"));
        let reopen = alert.addButtonWithTitle(&NSString::from_str(dialog.reopen));
        reopen.setKeyEquivalent(&NSString::from_str(""));
        let monitor = escape_presses(mtm, &alert, cancel);

        let pending = RefCell::new(Some((answer, Retained::clone(&alert), monitor)));
        let handler = RcBlock::new(move |response: NSModalResponse| {
            if let Some((answer, _alert, monitor)) = pending.borrow_mut().take() {
                if let Some(monitor) = monitor {
                    // SAFETY: `addLocalMonitorForEventsMatchingMask_handler` が返したもの。
                    unsafe { NSEvent::removeMonitor(&monitor) };
                }
                answer(response == NSAlertSecondButtonReturn);
            }
        });
        present(&alert, window, &handler);
    }

    /// 題名 `title`・本文 `body`・ボタン「OK」（Return・Esc）の知らせを `window` のシートで出し、閉じたら `then` を呼ぶ。
    /// なければアプリのモーダルで出す。main thread で呼ぶ。
    pub fn show_notice(
        window: Option<*mut c_void>,
        title: &str,
        body: &str,
        then: impl FnOnce() + 'static,
    ) {
        let Some(mtm) = MainThreadMarker::new() else {
            eprintln!("知らせのシートは main thread で出す: {title}");
            then();
            return;
        };
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(body));
        let ok = alert.addButtonWithTitle(&NSString::from_str("OK"));
        ok.setKeyEquivalent(&NSString::from_str("\r"));
        // ボタンが 1 つなので、Esc でも閉じる（押すと閉じ、ほかには何も変わらない）。
        let monitor = escape_presses(mtm, &alert, ok);
        // 答えるまでアラートを持ち続け、答えたら放す。
        let pending = RefCell::new(Some((then, Retained::clone(&alert), monitor)));
        let handler = RcBlock::new(move |_: NSModalResponse| {
            if let Some((then, _alert, monitor)) = pending.borrow_mut().take() {
                if let Some(monitor) = monitor {
                    // SAFETY: `addLocalMonitorForEventsMatchingMask_handler` が返したもの。
                    unsafe { NSEvent::removeMonitor(&monitor) };
                }
                then();
            }
        });
        present(&alert, window, &handler);
    }

    /// 閉じられないときのダイアログを `window` のシートで出す。ボタンは右に「保存せずに閉じる」（Return）、その左に
    /// 「キャンセル」（Esc）。なければアプリのモーダルで出す。main thread で呼ぶ。
    pub fn show_cannot_close(
        window: Option<*mut c_void>,
        dialog: &CannotClose,
        answer: impl FnOnce(bool) + 'static,
    ) {
        let Some(mtm) = MainThreadMarker::new() else {
            eprintln!("閉じられないときのダイアログは main thread で出す");
            answer(false);
            return;
        };
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str(dialog.title));
        alert.setInformativeText(&NSString::from_str(&dialog.body));
        // 足した順に右から並ぶ。1 つ目が既定のボタン。
        let discard = alert.addButtonWithTitle(&NSString::from_str(dialog.discard));
        discard.setKeyEquivalent(&NSString::from_str("\r"));
        let cancel = alert.addButtonWithTitle(&NSString::from_str(dialog.cancel));
        cancel.setKeyEquivalent(&NSString::from_str("\u{1b}"));
        let pending = RefCell::new(Some((answer, Retained::clone(&alert))));
        let handler = RcBlock::new(move |response: NSModalResponse| {
            if let Some((answer, _alert)) = pending.borrow_mut().take() {
                answer(response == NSAlertFirstButtonReturn);
            }
        });
        present(&alert, window, &handler);
    }

    fn overwrite_answer_of(response: NSModalResponse) -> OverwriteAnswer {
        if response == NSAlertFirstButtonReturn {
            OverwriteAnswer::Cancel
        } else if response == NSAlertSecondButtonReturn {
            OverwriteAnswer::Overwrite
        } else {
            // 3 つ目（NSAlertThirdButtonReturn）。
            OverwriteAnswer::UseDisk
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
