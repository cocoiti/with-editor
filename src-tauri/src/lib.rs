//! with-editor のデスクトップアプリ。Tauri に依存する部分（ウィンドウ・IPC）だけを置き、
//! 本体のロジックは `with-editor-core` に置く。

use tauri::{Manager, RunEvent};
use with_editor_core::{document::Registry, server::McpServerController, settings::FILE_NAME};

/// アプリを起動する。設定ファイルを読み、MCP サーバの待ち受けを始める。
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // macOS では ~/Library/Application Support/local.with-editor.app（`identifier`）。
            let settings_path = app.path().app_data_dir()?.join(FILE_NAME);
            let registry = Registry::new();
            let controller = tauri::async_runtime::block_on(McpServerController::start(
                registry.clone(),
                settings_path,
            ))?;
            app.manage(registry);
            app.manage(controller);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("with-editor を起動できない")
        .run(|app, event| {
            if let RunEvent::Exit = event
                && let Some(controller) = app.try_state::<McpServerController>()
            {
                tauri::async_runtime::block_on(controller.shutdown());
            }
        });
}
