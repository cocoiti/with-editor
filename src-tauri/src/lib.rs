//! with-editor のデスクトップアプリ。Tauri に依存する部分（ウィンドウ・メニュー・IPC）だけを置き、
//! 本体のロジックは `with-editor-core` に置く。この関数は組み立てと登録だけを行う。

mod closing;
mod commands;
mod files;
mod menu;
mod windows;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use tauri::{AppHandle, Emitter, Manager, RunEvent, Runtime, WindowEvent};
use with_editor_core::{
    autosave::{SaveStatus, window_title},
    document::Registry,
    server::McpServerController,
    settings::FILE_NAME,
    sync::DocumentWindows,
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
            commands::document::document_flushed,
            commands::document::document_save_in_place,
            commands::document::document_save_as,
            commands::agent_edits::agent_edits_connect,
        ])
        .on_window_event(|window, event| {
            if !is_document_label(window.label()) {
                return;
            }
            match event {
                // 閉じるボタンも、メニューの「閉じる」と同じく、書いてから閉じる（docs/spec/files.md の「閉じる」）。
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    closing::request_close(window.app_handle(), window.label().to_owned());
                }
                // 文書のウィンドウを閉じたら、同期の窓口を外し、文書を登録簿から閉じる。閉じる・終了の手順を経ずに
                // 壊れたときも失わないよう、まだ書いていない自動保存があれば書いてみる。
                // 文書のウィンドウがすべて閉じたら開始ウィンドウを出す（終了するときを除く）。
                WindowEvent::Destroyed => {
                    let app = window.app_handle();
                    let label = window.label();
                    let document_windows = app.state::<DocumentWindows>();
                    let registry = app.state::<Registry>();
                    if let Err(e) = document_windows.close_saving(&registry, label) {
                        eprintln!("閉じた {label} を保存できない: {e}");
                        document_windows.close(&registry, label);
                    }
                    app.state::<closing::Flushes>().done(label);
                    app.state::<closing::Closing>().closed(label);
                    if document_windows.is_empty()
                        && !app.state::<Exiting>().0.load(Ordering::SeqCst)
                        && !app.state::<closing::Closing>().quitting()
                        && let Err(e) = AppWindow::Start.show(app)
                    {
                        eprintln!("開始ウィンドウを開けない: {e}");
                    }
                }
                _ => {}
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
            commands::agent_edits::forward_sessions(app.handle().clone(), &controller);
            app.manage(commands::agent_edits::AgentEditForwards::default());
            app.manage(registry);
            app.manage(controller);
            app.manage(
                DocumentWindows::with_save_status_listener(save_status_listener(
                    app.handle().clone(),
                ))
                .with_imported_listener(imported_listener(app.handle().clone())),
            );
            app.manage(closing::Flushes::default());
            app.manage(closing::Closing::default());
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
            // Cmd+Q は書いてから `app.exit` を呼ぶ（closing::request_quit）。Dock のメニューの「終了」は止められずに
            // ここに来るので、まだ書いていない自動保存をここで書く。そのあと MCP サーバを止める。
            RunEvent::Exit => {
                closing::write_all_on_exit(app);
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

/// 保存の状態が変わったら、文書のウィンドウの題名に未保存の印を付け外しし、画面に状態を送る（帯を出し入れする）。
fn save_status_listener<R: Runtime>(
    app: AppHandle<R>,
) -> with_editor_core::sync::SaveStatusListener {
    Arc::new(move |label: &str, name: &str, status: &SaveStatus| {
        if let Some(window) = app.get_webview_window(label)
            && let Err(e) = window.set_title(&window_title(name, status.dirty))
        {
            eprintln!("{label} の題名を変えられない: {e}");
        }
        // 送れないのはウィンドウがないときだけで、つなぎ直すときに今の状態を取り直す。
        let _ = app.emit_to(label, closing::DOCUMENT_SAVE_STATUS, status.clone());
    })
}

/// 外部の変更を取り込んだら、文書のウィンドウに知らせる（画面が右下に知らせを出す）。
fn imported_listener<R: Runtime>(app: AppHandle<R>) -> with_editor_core::sync::ImportedListener {
    Arc::new(move |label: &str| {
        // 送れないのはウィンドウがないときだけ。
        let _ = app.emit_to(label, closing::DOCUMENT_IMPORTED, ());
    })
}
