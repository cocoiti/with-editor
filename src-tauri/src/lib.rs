//! with-editor のデスクトップアプリ。Tauri に依存する部分（ウィンドウ・メニュー・IPC）だけを置き、
//! 本体のロジックは `with-editor-core` に置く。この関数は組み立てと登録だけを行う。

mod alert;
mod closing;
mod commands;
mod file_drop;
mod files;
mod folder_panel;
mod folders;
mod language;
mod menu;
mod opening;
mod print;
mod recent;
mod recovery;
mod relaunch;
mod reopen;
mod revert;
mod tabs;
mod terminate;
// 開発用のビルドだけが持つ WebDriver の口（docs/spec/app.md の「開発用のビルドのテストの口」）。
#[cfg(all(feature = "webdriver", debug_assertions))]
mod webdriver;
mod windows;

// 配るビルド（リリースのビルド）に WebDriver の口を入れない（docs/spec/app.md、APP-141）。
#[cfg(all(feature = "webdriver", not(debug_assertions)))]
compile_error!(
    "webdriver の feature はデバッグのビルドでだけ付ける（配るビルドに WebDriver の口を入れない。docs/spec/app.md）"
);

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, RunEvent, Runtime, WindowEvent};
use with_editor_core::{
    build::BuildKind,
    clock::SystemClock,
    data_dir,
    document::Registry,
    mcp::McpOptions,
    opening::LaunchRequests,
    recovery::{Backups, RecoveryDir},
    save::SaveStatus,
    server::McpServerController,
    settings::FILE_NAME,
    sync::DocumentWindows,
};

use crate::{
    tabs::TabState,
    windows::{AppWindow, is_document_label},
};

/// このビルドが配るビルドか開発用のビルドか（`docs/spec/app.md` の「開発用のビルドと配るビルドの分け方」）。
/// デバッグのビルドが開発用のビルド。アプリの ID と名前は、同じ条件で `build.rs` が `tauri.dev.conf.json` を重ねて決める。
pub(crate) const BUILD: BuildKind = if cfg!(debug_assertions) {
    BuildKind::Dev
} else {
    BuildKind::Release
};

/// デバッグのビルドだけ、起動のときにこのパスの文書を開く（手の確かめ用）。
#[cfg(debug_assertions)]
const OPEN_ON_START_ENV: &str = "WITH_EDITOR_OPEN";

/// 終了を始めたか。終了のときに閉じた文書のウィンドウのあとで開始ウィンドウを出さないために見る。
#[derive(Default)]
struct Exiting(AtomicBool);

/// アプリを起動する。設定ファイルを読み、MCP サーバの待ち受けを始め、開始ウィンドウを出す。
pub fn run() {
    // メニュー・ウィンドウの文言は、ここで決めた言語で作る（終了するまで変えない）。
    language::decide();
    let builder = tauri::Builder::default();
    #[cfg(all(feature = "webdriver", debug_assertions))]
    let builder = webdriver::register(builder);
    builder
        .plugin(tauri_plugin_dialog::init())
        // プレビューの http・https・mailto のリンクを既定のアプリで開く（scope は capabilities/document.json で絞る）。
        .plugin(tauri_plugin_opener::init())
        // macOS から開くように頼まれたファイルは、setup より前に届くことがある（起動のときの Finder・`open -a`）。
        // 起動の順を済ませるまで控える（docs/spec/app.md の「起動と終了」）。
        .manage(LaunchRequests::default())
        .menu(menu::build)
        .on_menu_event(menu::handle_menu_event)
        .invoke_handler(tauri::generate_handler![
            commands::app::connection_info,
            commands::app::change_port,
            commands::app::regenerate_token,
            commands::app::editor_settings,
            commands::app::set_editor_font_family,
            commands::app::set_editor_font_size,
            commands::app::step_editor_font_size,
            commands::document::open_document_window,
            commands::files::open_file_dialog,
            commands::files::new_document,
            commands::folders::open_folder_dialog,
            commands::folders::folder_list,
            commands::folders::folder_watch,
            commands::folders::folder_open_file,
            commands::document::document_sync_connect,
            commands::document::document_sync,
            commands::document::document_flushed,
            commands::document::document_unsent,
            commands::document::document_save_in_place,
            commands::document::document_save_as,
            commands::document::document_rename,
            commands::document::document_use_disk,
            commands::document::document_keep_mine,
            commands::document::document_dismiss_line_endings,
            commands::document::document_reopen,
            commands::document::window_print,
            commands::agent_edits::agent_edits_connect,
            commands::agent_edits::agent_edit_target,
            commands::tabs::document_window_tabs,
            commands::tabs::tab_select,
            commands::tabs::tab_select_number,
            commands::tabs::tab_step,
            commands::tabs::tab_close,
            commands::tabs::document_view_mode,
            commands::tabs::document_preview_mode,
            commands::preview::preview_image,
            commands::preview::preview_open_link,
            commands::table::table_context_menu,
            commands::chat::chat_send,
            commands::chat::chat_notify,
            commands::chat::chat_messages,
            commands::chat::chat_connections,
            commands::chat::chat_presence,
            commands::chat::chat_panel_settings,
            commands::chat::chat_set_panel_settings,
            commands::comments::comments_connect,
            commands::comments::comment_add,
            commands::comments::comment_reply,
            commands::comments::comment_resolve,
            commands::comments::comment_reopen,
            commands::comments::comment_target,
            commands::comments::editor_context_menu,
            commands::relaunch::window_session_state,
            commands::relaunch::window_restore_state,
        ])
        .on_window_event(|window, event| {
            let app = window.app_handle();
            let label = window.label();
            // 「次のタブを表示」「前のタブを表示」は前のウィンドウで押せるかが決まる。前に出た文書のウィンドウは、
            // 次に開く文書の開く先になる（docs/spec/app.md の「開く先」）。
            if let WindowEvent::Focused(true) = event {
                let front = is_document_label(label).then_some(label);
                if let Some(front) = front {
                    app.state::<TabState>().lock().focused(front);
                    // 前面のウィンドウが変わったら、ウィンドウの記録の並びも変わる。
                    app.state::<relaunch::SessionState>().touch();
                }
                tabs::update_menu(app, front);
                // ウィンドウを残す設定はアプリの外で変わるので、前に戻ってきたら Option+Cmd+Q の項目の名前を合わせ直す。
                menu::update_alternate_quit(app);
            }
            // Finder などからのファイルのドロップは Tauri の受け口（WindowEvent::DragDrop）を切り、crate::file_drop で
            // 受ける（文字のドラッグを WebView に渡すため。docs/spec/files.md の「ほかの開く手段」）。
            if !is_document_label(label) {
                return;
            }
            match event {
                // 動かした・大きさを変えたら、ウィンドウの記録の位置と大きさを覚え直す（docs/spec/app.md の「書く時点」）。
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    if let Some(window) = app.get_webview_window(label) {
                        app.state::<relaunch::SessionState>()
                            .remember_frame(&window);
                    }
                }
                // 閉じるボタンは「ウィンドウを閉じる」と同じく、すべてのタブの文書の未保存を確かめてから閉じる
                // （docs/spec/files.md の「閉じる」）。
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    closing::request_close_window(app, label.to_owned());
                }
                // 文書のウィンドウ（フォルダのウィンドウを含む）を閉じたら、残っているタブの文書の同期の窓口を外し、登録簿から書かずに閉じる
                // （ファイルに書くのは人間が保存したときだけ）。文書のウィンドウがすべて閉じたら開始ウィンドウを出す
                // （終了するときを除く）。
                WindowEvent::Destroyed => {
                    let document_windows = app.state::<DocumentWindows>();
                    let registry = app.state::<Registry>();
                    let documents = app.state::<TabState>().lock().remove_window(label);
                    for document in documents {
                        document_windows.close(&registry, &document);
                        app.state::<closing::Flushes>().done(&document, false);
                        app.state::<closing::Closing>().closed(&document);
                    }
                    app.state::<closing::Closing>().closed(label);
                    app.state::<tabs::ViewModes>().remove(label);
                    app.state::<tabs::PreviewModes>().remove(label);
                    app.state::<commands::comments::CommentTargets>()
                        .remove(label);
                    app.state::<commands::agent_edits::AgentEditTargets>()
                        .remove(label);
                    // フォルダのウィンドウを閉じたら、そのフォルダの監視をやめ、サイドバーの状態を忘れる。
                    app.state::<folders::FolderWatches>().remove(label);
                    app.state::<folders::SidebarHidden>().remove(label);
                    app.state::<relaunch::SessionState>().remove(label);
                    let no_windows = app.state::<TabState>().lock().is_empty();
                    if no_windows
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
            // macOS では ~/Library/Application Support/local.with-editor.desktop（`identifier`）。なければ以前のデータの
            // フォルダ（local.with-editor.app）から写して引き継ぎ、写せなければこの起動の間は以前のデータのフォルダを使う
            // （docs/spec/app.md の「アプリのデータのフォルダ」）。設定・記録・控えはどれもこのフォルダから読む。
            // 開発用のビルドは local.with-editor.desktop.dev を使い、引き継がない（「開発用のビルドと配るビルドの分け方」）。
            // どちらのビルドかは、データのフォルダの名前になるアプリの ID で見分ける。
            let build = BuildKind::from_identifier(&app.config().identifier);
            debug_assert_eq!(build, BUILD, "tauri.dev.conf.json が重なっていない");
            let app_data = app.path().app_data_dir()?;
            let resolved = data_dir::resolve_for(build, &app_data);
            let data_dir = resolved.path;
            let settings_path = data_dir.join(FILE_NAME);
            let registry = Registry::new();
            let controller = tauri::async_runtime::block_on(async {
                let controller = McpServerController::start_for_build(
                    registry.clone(),
                    settings_path,
                    McpOptions::default(),
                    build,
                )
                .await?;
                if let Some(e) = &resolved.migration_error {
                    eprintln!("{}", data_dir::migration_error_message(e));
                    controller.report_migration_error(e).await;
                }
                std::io::Result::Ok(controller)
            })?;
            commands::app::forward_connection_info(app.handle().clone(), &controller);
            commands::app::forward_editor_settings(app.handle().clone(), &controller);
            commands::agent_edits::forward_sessions(app.handle().clone(), &controller);
            commands::chat::forward_chat(app.handle().clone(), &controller);
            commands::comments::forward_comments(app.handle().clone(), &controller);
            app.manage(commands::agent_edits::AgentEditForwards::default());
            app.manage(registry);
            app.manage(controller);
            let document_windows = DocumentWindows::with_save_status_listener(
                save_status_listener(app.handle().clone()),
            )
            .with_imported_listener(imported_listener(app.handle().clone()))
            .with_followed_listener(followed_listener(app.handle().clone()));
            // 控えを書けなくても、編集と保存は続けられる（docs/spec/files.md の「消す時点」）。
            let document_windows =
                match Backups::start(RecoveryDir::in_data_dir(&data_dir), Arc::new(SystemClock)) {
                    Ok(backups) => document_windows.with_backups(backups),
                    Err(e) => {
                        eprintln!("未保存の変更の控えを書き始められない: {e}");
                        document_windows
                    }
                };
            app.manage(document_windows);
            app.manage(TabState::default());
            app.state::<McpServerController>()
                .mcp()
                .set_selection_source(tabs::selection_source(app.handle().clone()));
            app.state::<McpServerController>()
                .mcp()
                .set_untitled_opener(commands::document::untitled_opener(app.handle().clone()));
            app.manage(tabs::ViewModes::default());
            app.manage(tabs::PreviewModes::default());
            app.manage(commands::comments::CommentTargets::default());
            app.manage(commands::agent_edits::AgentEditTargets::default());
            app.manage(folders::FolderWatches::default());
            app.manage(folders::SidebarHidden::default());
            app.manage(closing::Flushes::default());
            app.manage(closing::Closing::default());
            app.manage(Exiting::default());
            app.manage(relaunch::SessionState::default());
            // 最近使った項目の記録を読み、メニューの「最近使った項目を開く」を出す（docs/spec/files.md の「記録」）。
            recent::manage(app.handle(), &data_dir);
            terminate::install(app.handle());
            // ウィンドウを残す設定と前回の終わり方で、前回のウィンドウを開き直すかを決める（docs/spec/app.md の
            // 「起動と終了」）。開き直すときは、控えがあればウィンドウを開く前に復元を尋ねる。開き直さないときは、
            // 開始ウィンドウを出したあとに尋ねる（ファイル・フォルダを渡されて起動したときは開始ウィンドウを出さない）。
            // どちらも済ませてから、起動の途中に届いた開く頼みを開く（opening::finish_launch）。
            let handle = app.handle().clone();
            match relaunch::start(app.handle(), &data_dir) {
                Some(record) => app
                    .handle()
                    .run_on_main_thread(move || relaunch::reopen_on_launch(&handle, record))?,
                None => {
                    if !app.state::<LaunchRequests>().has_pending() {
                        AppWindow::Start.show(app.handle())?;
                    }
                    app.handle().run_on_main_thread(move || {
                        recovery::offer(&handle, opening::finish_launch);
                    })?;
                }
            }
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
            // 終了（Cmd+Q・Dock のメニューの「終了」・ログアウト）は、未保存を確かめてからここに来る
            // （closing::request_quit・terminate）。MCP サーバを止める。
            RunEvent::Ready => {
                menu::update_alternate_quit(app);
                menu::set_help_menu(app);
                // 起動のときに読んだ最近使った項目を、OS に渡したメニューに入れる。
                recent::update_menu(app);
            }
            RunEvent::Exit => {
                relaunch::finish(app);
                recovery::finish(app);
                if let Some(controller) = app.try_state::<McpServerController>() {
                    tauri::async_runtime::block_on(controller.shutdown());
                }
            }
            // Finder の「このアプリケーションで開く」・ダブルクリック・`open -a`・Dock のアイコンへのドロップ
            // （docs/spec/files.md の「ほかの開く手段」）。
            #[cfg(target_os = "macos")]
            RunEvent::Opened { urls } => opening::opened(app, &urls),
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

/// [`closing::DOCUMENT_SAVE_STATUS`] の中身。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DocumentSaveStatus {
    document_id: String,
    /// 文書の（今の）ファイル名。
    name: String,
    #[serde(flatten)]
    status: SaveStatus,
}

/// 保存の状態が変わったら、その文書のタブがあるウィンドウの画面に状態を送り（帯とタブの未保存の印を出し入れする）、
/// main thread でタブと題名を出し直す（題名には選んでいるタブの文書の印だけを付ける）。
///
/// 知らせは文書のロックの中から来るので、ここでは文書の登録（`DocumentWindows`）を触らない。
fn save_status_listener<R: Runtime>(
    app: AppHandle<R>,
) -> with_editor_core::sync::SaveStatusListener {
    Arc::new(move |document: &str, name: &str, status: &SaveStatus| {
        let Some(window) = app.state::<TabState>().window_of(document) else {
            return;
        };
        let event = DocumentSaveStatus {
            document_id: document.to_owned(),
            name: name.to_owned(),
            status: status.clone(),
        };
        // 送れないのはウィンドウがないときだけで、つなぎ直すときに今の状態を取り直す。
        let _ = app.emit_to(window.as_str(), closing::DOCUMENT_SAVE_STATUS, event);
        let handle = app.clone();
        if let Err(e) = app.run_on_main_thread(move || tabs::refresh(&handle, &window)) {
            eprintln!("タブを出し直せない: {e}");
        }
    })
}

/// 外部の変更を取り込んだら、その文書のタブがあるウィンドウに知らせる（選んでいるタブなら画面が右下に知らせを出す）。
fn imported_listener<R: Runtime>(app: AppHandle<R>) -> with_editor_core::sync::ImportedListener {
    Arc::new(move |document: &str| {
        let Some(window) = app.state::<TabState>().window_of(document) else {
            return;
        };
        let event = closing::DocumentRef {
            document_id: document.to_owned(),
        };
        // 送れないのはウィンドウがないときだけ。
        let _ = app.emit_to(window.as_str(), closing::DOCUMENT_IMPORTED, event);
    })
}

/// [`closing::DOCUMENT_FOLLOWED`] の中身。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DocumentFollowed {
    document_id: String,
    /// 新しいファイル名。
    name: String,
}

/// アプリの外での名前の変更・移動を追いかけたら、最近使った項目の元のパスを同じ位置のまま新しいパスに置き換え、その
/// 文書のタブがあるウィンドウに知らせる（選んでいるタブなら画面が右下に知らせを出す）。タブ・題名・ウィンドウの記録は
/// 保存の状態の知らせ（[`save_status_listener`]）で出し直す（`docs/spec/files.md` の「名前の変更・移動を追いかける」）。
fn followed_listener<R: Runtime>(app: AppHandle<R>) -> with_editor_core::sync::FollowedListener {
    Arc::new(move |document: &str, from: &Path, to: &Path| {
        if let Some(recent) = app.try_state::<with_editor_core::recent::RecentItems>() {
            recent.replace(from, to);
        }
        let Some(window) = app.state::<TabState>().window_of(document) else {
            return;
        };
        let event = DocumentFollowed {
            document_id: document.to_owned(),
            name: to
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        // 送れないのはウィンドウがないときだけ。
        let _ = app.emit_to(window.as_str(), closing::DOCUMENT_FOLLOWED, event);
    })
}
