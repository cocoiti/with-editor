//! with-editor のデスクトップアプリ。Tauri に依存する部分（ウィンドウ・メニュー・IPC）だけを置き、
//! 本体のロジックは `with-editor-core` に置く。この関数は組み立てと登録だけを行う。

mod commands;
mod menu;
mod windows;

use tauri::{Manager, RunEvent};
use with_editor_core::{document::Registry, server::McpServerController, settings::FILE_NAME};

use crate::windows::AppWindow;

/// アプリを起動する。設定ファイルを読み、MCP サーバの待ち受けを始め、開始ウィンドウを出す。
pub fn run() {
    tauri::Builder::default()
        .menu(menu::build)
        .on_menu_event(menu::handle_menu_event)
        .invoke_handler(tauri::generate_handler![
            commands::app::connection_info,
            commands::app::change_port,
            commands::app::regenerate_token,
        ])
        .setup(|app| {
            // macOS では ~/Library/Application Support/local.with-editor.app（`identifier`）。
            let settings_path = app.path().app_data_dir()?.join(FILE_NAME);
            let registry = Registry::new();
            let controller = tauri::async_runtime::block_on(McpServerController::start(
                registry.clone(),
                settings_path,
            ))?;
            commands::app::forward_connection_info(app.handle().clone(), &controller);
            app.manage(registry);
            app.manage(controller);
            AppWindow::Start.show(app.handle())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("with-editor を起動できない")
        .run(|app, event| match event {
            // ウィンドウがすべて閉じても終わらない（macOS の慣習）。MCP サーバも待ち受けを続ける。
            // 「with-editor を終了」（`app.exit`）は終了のコードが付くので止めない。
            RunEvent::ExitRequested {
                code: None, api, ..
            } => api.prevent_exit(),
            RunEvent::Exit => {
                if let Some(controller) = app.try_state::<McpServerController>() {
                    tauri::async_runtime::block_on(controller.shutdown());
                }
            }
            // Dock のアイコンを押したとき、出ているウィンドウがなければ開始ウィンドウを出す。
            #[cfg(target_os = "macos")]
            // has_visible_windows は設定や接続情報のウィンドウが出ていても true になるため見ない。
            // 開始ウィンドウも文書のウィンドウもないときだけ開始ウィンドウを出し直す。
            RunEvent::Reopen { .. } => {
                let open = app.webview_windows();
                if windows::should_reopen_start(open.keys().map(String::as_str))
                    && let Err(e) = AppWindow::Start.show(app)
                {
                    eprintln!("開始ウィンドウを開けない: {e}");
                }
            }
            _ => {}
        });
}
