//! ファイルを開く・新しく作る（`docs/spec/files.md` の「開く」「新しく作る」「知らせのダイアログ」）の OS の画面。
//!
//! メニューの「開く…」「新規作成」と、開始ウィンドウのボタン（`commands::files`）から呼ぶ。OS のファイルを選ぶ画面・
//! 保存先を決める画面・警告のダイアログは、本体（Rust）から dialog のプラグインで出す。画面（WebView）には
//! dialog のプラグインの権限を与えない（`docs/adr/2026-11-28-file-dialogs-from-rust.md`）。
//! 名前の決め方・空のファイルを作ること・ダイアログの文は `with_editor_core::files` に置く。

use std::path::PathBuf;

use tauri::{AppHandle, Runtime};
use tauri_plugin_dialog::{DialogExt, FilePath, MessageDialogButtons, MessageDialogKind};
use with_editor_core::files::{DEFAULT_NEW_FILE_NAME, EXTENSIONS, FILTER_NAME, Notice};

use crate::commands::document::{create_document_window_at, open_document_window_at};

/// ファイルを選ぶ画面を出し、選んだファイル（1 つだけ）を文書のウィンドウで開く。取り消したら何もしない。
pub fn open_file<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    app.dialog()
        .file()
        .add_filter(FILTER_NAME, &EXTENSIONS)
        .pick_file(move |chosen| {
            let Some(path) = chosen.and_then(local_path) else {
                return;
            };
            if let Err(notice) = open_document_window_at(&handle, &path) {
                show_notice(&handle, &notice);
            }
        });
}

/// 保存先を決める画面を出し、決めたパスに空のファイルを作って文書のウィンドウで開く。取り消したら何も作らない。
/// すでにあるファイルを選んだときの置き換えの確かめは OS の画面が出す。
pub fn new_file<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    app.dialog()
        .file()
        .set_file_name(DEFAULT_NEW_FILE_NAME)
        .set_can_create_directories(true)
        .add_filter(FILTER_NAME, &EXTENSIONS)
        .save_file(move |chosen| {
            let Some(path) = chosen.and_then(local_path) else {
                return;
            };
            if let Err(notice) = create_document_window_at(&handle, &path) {
                show_notice(&handle, &notice);
            }
        });
}

/// 選んだファイルのパス。デスクトップの dialog のプラグインは、いつもローカルのパスを返す。
fn local_path(chosen: FilePath) -> Option<PathBuf> {
    match chosen.into_path() {
        Ok(path) => Some(path),
        Err(e) => {
            eprintln!("選んだファイルのパスを読めない: {e}");
            None
        }
    }
}

/// 開けない・作れないことを OS の警告のダイアログで知らせる。ボタンは「OK」の 1 つ。
pub fn show_notice<R: Runtime>(app: &AppHandle<R>, notice: &Notice) {
    app.dialog()
        .message(notice.body.clone())
        .title(notice.title)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCustom("OK".into()))
        .show(|_| {});
}
