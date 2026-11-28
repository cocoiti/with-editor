//! with-editor のデスクトップアプリ。Tauri に依存する部分（ウィンドウ・IPC）だけを置き、
//! 本体のロジックは `with-editor-core` に置く。

/// アプリを起動する。いまは空のウィンドウを 1 つ開くだけ。
pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("with-editor を起動できない");
}
