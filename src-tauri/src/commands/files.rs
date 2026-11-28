//! ファイルを開く・新しく作る（`docs/spec/files.md`）のコマンド。開始ウィンドウの「ファイルを開く」
//! 「新規作成」のボタンから呼び、メニューの「開く…」「新規作成」と同じ動きにする（`crate::files`）。
//! 画面を出したらすぐに戻る。選んだあとの処理は本体が続ける。

use tauri::{AppHandle, Runtime};

/// ファイルを選ぶ画面を出す（メニューの「開く…」と同じ）。
#[tauri::command]
pub fn open_file_dialog<R: Runtime>(app: AppHandle<R>) {
    crate::files::open_file(&app);
}

/// 保存先を決める画面を出す（メニューの「新規作成」と同じ）。
#[tauri::command]
pub fn new_file_dialog<R: Runtime>(app: AppHandle<R>) {
    crate::files::new_file(&app);
}
