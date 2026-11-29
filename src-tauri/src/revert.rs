//! 最後に保存した版に戻す（`docs/spec/files.md` の「最後に保存した版に戻す」）の、タブ・ウィンドウとシートの扱い。
//! 入口はメニューの「ファイル」の「最後に保存した版に戻す」（`crate::menu`）だけ。
//!
//! 選んだら、保存と同じく画面に送り切らせてから（`crate::closing::flush_then`）未保存かを見て、未保存ならその文書の
//! ウィンドウのシートで確かめる。未保存でなくなっていれば確かめずに読み直す。読み直すのは
//! `with_editor_core::save::Saver::revert`。読めたら知らせは出さず（未保存の印が消える）、読めなければシートで知らせる
//! （ファイルがないときはシートを出さず、`ファイルが見つかりません` の帯が出る）。

use tauri::{AppHandle, Manager, Runtime};
use with_editor_core::{revert, sync::DocumentWindows};

use crate::{closing, tabs::TabState};

/// 文書 `document` を最後に保存した版に戻す。送り切らせてから、未保存ならシートで確かめ、「戻す」なら読み直す。
/// `ファイルが見つかりません` の帯が出ている文書では何もしない。
pub fn request<R: Runtime>(app: &AppHandle<R>, document: String) {
    closing::flush_then(app, vec![document.clone()], move |app, _| {
        let windows = app.state::<DocumentWindows>();
        let (Some(status), Some(opened)) =
            (windows.save_status(&document), windows.document(&document))
        else {
            return;
        };
        if status.missing {
            return;
        }
        if !status.dirty {
            perform(app, &document);
            return;
        }
        let parent = app.state::<TabState>().window_of(&document);
        let handle = app.clone();
        crate::alert::confirm_reopen(
            app,
            parent.as_deref(),
            &revert::confirmation(&opened.name()),
            move |confirmed| {
                if confirmed {
                    closing::on_main(&handle, move |app| perform(app, &document));
                }
            },
        );
    });
}

/// 文書 `document` を読み直す。読めなければシートで知らせる。
fn perform<R: Runtime>(app: &AppHandle<R>, document: &str) {
    let windows = app.state::<DocumentWindows>();
    let Some(opened) = windows.document(document) else {
        return;
    };
    if let Err(e) = windows.revert(document) {
        match e.failure(&opened.name()) {
            Some(failure) => {
                let window = app.state::<TabState>().window_of(document);
                crate::alert::notify_reopen_failure(app, window.as_deref(), &failure);
            }
            None => eprintln!("{document} を最後に保存した版に戻せない: {e}"),
        }
    }
}
