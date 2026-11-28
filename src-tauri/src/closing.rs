//! 文書を保存する・閉じる・アプリを終了するとき（`docs/spec/files.md` の「自動保存」「閉じる」、`docs/spec/app.md` の
//! 「起動と終了」）の、ウィンドウとダイアログの扱い。
//!
//! 閉じる・保存・終了の前に、文書のウィンドウに [`DOCUMENT_FLUSH`] を送り、画面で打ったばかりでまだ本体に届いて
//! いない変更を送り切らせる。画面は送り切ったら `document_flushed` を呼ぶ。[`FLUSH_TIMEOUT`] たっても返事がなければ
//! 待たずに進む。そのあと自動保存を待たずに書き（`with_editor_core::sync::DocumentWindows`）、書けなかったら
//! 閉じずにダイアログを出す。
//!
//! Dock のメニューの「終了」は macOS が終了を決めてから知らせるため止められない。そのときは `RunEvent::Exit` で
//! まだ書いていない自動保存を書くだけにする（`docs/adr/2026-11-28-flush-before-close-and-exit.md`）。

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use with_editor_core::{
    autosave::{CANCEL, CANNOT_CLOSE_TITLE, CLOSE_WITHOUT_SAVING, SaveError},
    document::Registry,
    sync::DocumentWindows,
};

/// 文書のウィンドウに、まだ本体に送っていない変更を送り切らせるイベント。
pub const DOCUMENT_FLUSH: &str = "document-flush";

/// 文書のウィンドウに、保存の状態（`with_editor_core::autosave::SaveStatus`）を送るイベント。
pub const DOCUMENT_SAVE_STATUS: &str = "document-save-status";

/// 文書のウィンドウに、外部の変更を取り込んだことを知らせるイベント。
pub const DOCUMENT_IMPORTED: &str = "document-imported";

/// 送り切った返事を待つ長さ。画面が応えないときも、閉じる・終了を止めない。
pub const FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

/// 送り切った返事を待っている文書のウィンドウ。
#[derive(Default)]
pub struct Flushes(Mutex<HashMap<String, Vec<mpsc::Sender<()>>>>);

impl Flushes {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Vec<mpsc::Sender<()>>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// ウィンドウ `label` が送り切った。
    pub fn done(&self, label: &str) {
        for waiter in self.lock().remove(label).unwrap_or_default() {
            let _ = waiter.send(());
        }
    }
}

/// 閉じている途中の文書のウィンドウと、終了している途中か。同じ操作を重ねて始めないために見る。
#[derive(Default)]
pub struct Closing {
    windows: Mutex<HashSet<String>>,
    quitting: AtomicBool,
}

impl Closing {
    fn windows(&self) -> MutexGuard<'_, HashSet<String>> {
        self.windows.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 終了している途中か（Cmd+Q を押してから、終わるかキャンセルされるまで）。
    pub fn quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }

    /// ウィンドウ `label` が閉じた。
    pub fn closed(&self, label: &str) {
        self.windows().remove(label);
    }
}

/// `labels` の文書のウィンドウに送り切らせ、すべて返事が来たら（または [`FLUSH_TIMEOUT`] たったら）main thread で
/// `then` を呼ぶ。正本につながっていないウィンドウは待たない。
pub fn flush_then<R: Runtime>(
    app: &AppHandle<R>,
    labels: Vec<String>,
    then: impl FnOnce(&AppHandle<R>) + Send + 'static,
) {
    let document_windows = app.state::<DocumentWindows>();
    let flushes = app.state::<Flushes>();
    let mut waiting = Vec::new();
    for label in labels {
        if !document_windows.is_connected(&label) {
            continue;
        }
        let (tx, rx) = mpsc::channel();
        flushes.lock().entry(label.clone()).or_default().push(tx);
        if app.emit_to(label.as_str(), DOCUMENT_FLUSH, ()).is_ok() {
            waiting.push(rx);
        } else {
            flushes.lock().remove(&label);
        }
    }
    let handle = app.clone();
    std::thread::spawn(move || {
        let deadline = Instant::now() + FLUSH_TIMEOUT;
        for rx in waiting {
            let left = deadline.saturating_duration_since(Instant::now());
            let _ = rx.recv_timeout(left);
        }
        let app = handle.clone();
        if let Err(e) = handle.run_on_main_thread(move || then(&app)) {
            eprintln!("閉じる・保存の続きを始められない: {e}");
        }
    });
}

/// 前にある（フォーカスのある）文書のウィンドウのラベル。
pub fn front_document_label<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    app.webview_windows()
        .into_iter()
        .find(|(label, window)| {
            crate::windows::is_document_label(label) && window.is_focused().unwrap_or(false)
        })
        .map(|(label, _)| label)
}

/// 文書のウィンドウ `label` を、送り切らせてからすぐ書く（メニューの「保存」・帯の「元の場所に保存」）。ファイルが
/// なくなっていれば作る。書けなかったことは帯で知らせる。
pub fn save<R: Runtime>(app: &AppHandle<R>, label: String) {
    flush_then(app, vec![label.clone()], move |app| {
        if let Err(e) = app.state::<DocumentWindows>().save(&label) {
            eprintln!("{label} を保存できない: {e}");
        }
    });
}

/// 文書のウィンドウ `label` を閉じる（メニューの「閉じる」・閉じるボタン）。送り切らせ、まだ書いていない自動保存を
/// すぐ書いてから閉じる。書けなかったら閉じずにダイアログを出す。
pub fn request_close<R: Runtime>(app: &AppHandle<R>, label: String) {
    if !app.state::<Closing>().windows().insert(label.clone()) {
        return;
    }
    flush_then(app, vec![label.clone()], move |app| {
        match app.state::<DocumentWindows>().write_pending(&label) {
            Ok(()) => destroy(app, &label),
            Err(error) => {
                let handle = app.clone();
                let target = label.clone();
                ask_close_without_saving(app, &target, &error, move |discard| {
                    handle.state::<Closing>().closed(&label);
                    if discard {
                        discard_and_destroy(&handle, &label);
                    }
                });
            }
        }
    });
}

/// アプリを終了する（Cmd+Q）。すべての文書のウィンドウに送り切らせ、まだ書いていない自動保存を書いてから終わる。
/// 書けなかった文書ごとにダイアログを出し、「キャンセル」なら終了をやめる。
pub fn request_quit<R: Runtime>(app: &AppHandle<R>) {
    let closing = app.state::<Closing>();
    if closing.quitting.swap(true, Ordering::SeqCst) {
        return;
    }
    let labels = app.state::<DocumentWindows>().labels();
    flush_then(app, labels, |app| {
        let failed = app.state::<DocumentWindows>().write_all_pending();
        ask_each_then_quit(app, failed.into_iter());
    });
}

/// 書けなかった文書を 1 つずつ尋ね、すべて「保存せずに閉じる」なら終わる。
fn ask_each_then_quit<R: Runtime>(
    app: &AppHandle<R>,
    mut failed: impl Iterator<Item = (String, SaveError)> + Send + 'static,
) {
    let Some((label, error)) = failed.next() else {
        app.exit(0);
        return;
    };
    let handle = app.clone();
    let target = label.clone();
    ask_close_without_saving(app, &target, &error, move |discard| {
        if discard {
            discard_and_destroy(&handle, &label);
            ask_each_then_quit(&handle, failed);
        } else {
            handle
                .state::<Closing>()
                .quitting
                .store(false, Ordering::SeqCst);
        }
    });
}

/// 題名 `閉じられません`・本文 `保存できません: {理由}`・ボタン「保存せずに閉じる」「キャンセル」のダイアログを出す。
/// 「保存せずに閉じる」なら `answer(true)`。
fn ask_close_without_saving<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    error: &SaveError,
    answer: impl FnOnce(bool) + Send + 'static,
) {
    let mut dialog = app
        .dialog()
        .message(error.message())
        .title(CANNOT_CLOSE_TITLE)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            CLOSE_WITHOUT_SAVING.into(),
            CANCEL.into(),
        ));
    if let Some(window) = app.get_webview_window(label) {
        dialog = dialog.parent(&window);
    }
    dialog.show(answer);
}

/// 書かずに文書を閉じ、ウィンドウを壊す。
fn discard_and_destroy<R: Runtime>(app: &AppHandle<R>, label: &str) {
    app.state::<DocumentWindows>()
        .close(&app.state::<Registry>(), label);
    destroy(app, label);
}

/// 閉じる要求を経ずにウィンドウを壊す（`Destroyed` で同期の窓口と登録簿から外す）。
fn destroy<R: Runtime>(app: &AppHandle<R>, label: &str) {
    match app.get_webview_window(label) {
        Some(window) => destroy_window(&window),
        None => app.state::<Closing>().closed(label),
    }
}

fn destroy_window<R: Runtime>(window: &WebviewWindow<R>) {
    if let Err(e) = window.destroy() {
        eprintln!("{} を閉じられない: {e}", window.label());
    }
}

/// 終わるとき（`RunEvent::Exit`）に、まだ書いていない自動保存をすべて書く。Dock のメニューの「終了」は止められないので、
/// 書けなかった文書はダイアログを出さずに記録に残す。
pub fn write_all_on_exit<R: Runtime>(app: &AppHandle<R>) {
    if let Some(document_windows) = app.try_state::<DocumentWindows>() {
        for (label, e) in document_windows.write_all_pending() {
            eprintln!("終了のときに {label} を保存できない: {e}");
        }
    }
}
