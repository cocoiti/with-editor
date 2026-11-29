//! ファイルを開く・新しく作る（`docs/spec/files.md`）のコマンド。開始ウィンドウの「ファイルを開く」
//! 「新規作成」のボタンから呼び、メニューの「開く…」「新規作成」と同じ動きにする（`crate::files`）。
//! 「ファイルを開く」は画面を出したらすぐに戻り、選んだあとの処理は本体が続ける。「新規作成」は名称未設定の文書を開く。

use tauri::{AppHandle, Runtime, WebviewWindow};

/// ファイルを選ぶ画面を出す（メニューの「開く…」と同じ）。開けなかったことは呼んだウィンドウ（開始ウィンドウ）の
/// シートで知らせる。
#[tauri::command]
pub fn open_file_dialog<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) {
    crate::files::open_file(&app, Some(window.label().to_owned()));
}

/// 空の名称未設定の文書を開く（メニューの「新規作成」と同じ。`docs/spec/files.md` の「新しく作る」）。
#[tauri::command]
pub fn new_document<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) {
    crate::files::new_file(&app, Some(window.label().to_owned()));
}
