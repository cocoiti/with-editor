//! with-editor のデスクトップアプリ。Tauri に依存する部分（ウィンドウ・メニュー・IPC）だけを置き、
//! 本体のロジックは `with-editor-core` に置く。この関数は組み立てと登録だけを行う。

mod commands;
mod files;
mod menu;
mod windows;

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{Manager, RunEvent, WindowEvent};
use with_editor_core::{
    document::Registry, server::McpServerController, settings::FILE_NAME, sync::DocumentWindows,
};

use crate::windows::{AppWindow, is_document_label};

/// デバッグのビルドだけ、起動のときにこのパスの文書のウィンドウを開く（手の確かめ用）。
#[cfg(debug_assertions)]
const OPEN_ON_START_ENV: &str = "WITH_EDITOR_OPEN";

/// 終了を始めたか。終了のときに閉じた文書のウィンドウのあとで開始ウィンドウを出さないために見る。
#[derive(Default)]
struct Exiting(AtomicBool);

/// アプリを起動する。設定ファイルを読み、MCP サーバの待ち受けを始め、開始ウィンドウを出す。
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .menu(menu::build)
        .on_menu_event(menu::handle_menu_event)
        .invoke_handler(tauri::generate_handler![
            commands::app::connection_info,
            commands::app::change_port,
            commands::app::regenerate_token,
            commands::document::open_document_window,
            commands::files::open_file_dialog,
            commands::files::new_file_dialog,
            commands::document::document_sync_connect,
            commands::document::document_sync,
        ])
        .on_window_event(|window, event| {
            // 文書のウィンドウを閉じたら、同期の窓口を外し、文書を登録簿から閉じる。
            // 文書のウィンドウがすべて閉じたら開始ウィンドウを出す（終了するときを除く）。
            if let WindowEvent::Destroyed = event
                && is_document_label(window.label())
            {
                let app = window.app_handle();
                let document_windows = app.state::<DocumentWindows>();
                document_windows.close(&app.state::<Registry>(), window.label());
                if document_windows.is_empty()
                    && !app.state::<Exiting>().0.load(Ordering::SeqCst)
                    && let Err(e) = AppWindow::Start.show(app)
                {
                    eprintln!("開始ウィンドウを開けない: {e}");
                }
            }
        })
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
            app.manage(DocumentWindows::new());
            app.manage(Exiting::default());
            AppWindow::Start.show(app.handle())?;
            #[cfg(debug_assertions)]
            if let Some(path) = std::env::var_os(OPEN_ON_START_ENV)
                && let Err(notice) =
                    commands::document::open_document_window_at(app.handle(), path.as_ref())
            {
                eprintln!("{OPEN_ON_START_ENV} の文書を開けない: {}", notice.body);
            }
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
            RunEvent::ExitRequested { code: Some(_), .. } => {
                if let Some(exiting) = app.try_state::<Exiting>() {
                    exiting.0.store(true, Ordering::SeqCst);
                }
            }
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
