//! 文字コードを指定して開き直す（`docs/spec/files.md` の「文字コード」の「開き直す」）の、タブ・ウィンドウとシートの
//! 扱い。入口はメニューの「ファイル」の「文字コードを指定して開き直す」（`crate::menu`）と、下端の欄の文字コードの
//! 要素（コマンド `document_reopen`）。
//!
//! 選んだら、保存と同じく画面に送り切らせてから（`crate::closing::flush_then`）未保存かを見て、未保存ならその文書の
//! ウィンドウのシートで確かめる。読み直すのは `with_editor_core::save::Saver::reopen`。読めたらそのウィンドウに
//! [`DOCUMENT_REOPENED`] を送って知らせを出させ、読めなければシートで知らせる。

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use with_editor_core::{reopen, sync::DocumentWindows, text::Charset};

use crate::{closing, tabs::TabState};

/// 文書のウィンドウに、ある文書を開き直したことを知らせるイベント。中身は [`Reopened`]。選んでいるタブの文書なら、
/// 画面が右下に知らせ `{表示の名前} で開き直しました` を出す。
pub const DOCUMENT_REOPENED: &str = "document-reopened";

/// [`DOCUMENT_REOPENED`] の中身。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reopened {
    pub document_id: String,
    /// 開き直したあとの文書の文字コードの表示の名前（例 `UTF-8（BOM 付き）`）。
    pub display_name: String,
}

/// 文書 `document` を `charset` で開き直す。送り切らせてから、未保存ならシートで確かめ、「開き直す」なら読み直す。
/// `ファイルが見つかりません` の帯が出ている文書では何もしない。
pub fn request<R: Runtime>(app: &AppHandle<R>, document: String, charset: Charset) {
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
            perform(app, &document, charset);
            return;
        }
        let parent = app.state::<TabState>().window_of(&document);
        let handle = app.clone();
        crate::alert::confirm_reopen(
            app,
            parent.as_deref(),
            &reopen::confirmation(&opened.name(), charset),
            move |confirmed| {
                if confirmed {
                    closing::on_main(&handle, move |app| perform(app, &document, charset));
                }
            },
        );
    });
}

/// 文書 `document` を `charset` で読み直す。読めたら知らせを出させ、読めなければシートで知らせる。
fn perform<R: Runtime>(app: &AppHandle<R>, document: &str, charset: Charset) {
    let windows = app.state::<DocumentWindows>();
    let Some(opened) = windows.document(document) else {
        return;
    };
    let window = app.state::<TabState>().window_of(document);
    match windows.reopen(document, charset) {
        Ok(()) => {
            // 文書の文字コードは選んだものになり、BOM の有無はファイルの先頭で決まる。
            let bom = windows.save_status(document).is_some_and(|s| s.bom);
            let display_name = charset.display_name(bom);
            if let Some(window) = window {
                let event = Reopened {
                    document_id: document.to_owned(),
                    display_name,
                };
                // 送れないのはウィンドウがないときだけ。
                let _ = app.emit_to(window.as_str(), DOCUMENT_REOPENED, event);
            }
        }
        Err(e) => {
            if let Some(failure) = e.failure(&opened.name()) {
                crate::alert::notify_reopen_failure(app, window.as_deref(), &failure);
            } else {
                eprintln!("{document} を開き直せない: {e}");
            }
        }
    }
}
