//! アプリの起動・設定（`docs/spec/app.md`）のコマンド: 接続情報・ポートの変更・トークンの作り直しと、エディタの
//! 表示の設定（文字の種類と大きさ・行の折り返し。`docs/spec/editor.md` の「表示」）。
//!
//! 接続情報が変わったら、本体から開いているすべてのウィンドウに [`CONNECTION_INFO_CHANGED`] を送る
//! （[`forward_connection_info`]）。エディタの表示の設定が変わったら [`EDITOR_SETTINGS_CHANGED`] を送り、メニューの
//! 「拡大」「縮小」「行を折り返す」を合わせる（[`forward_editor_settings`]）。画面はコマンドの戻り値とイベントの
//! どちらでも出し直せる。

use tauri::{AppHandle, Emitter, Runtime, State, WebviewWindow};
use with_editor_core::{
    server::{ConnectionInfo, EditorSettingsChange, McpServerController},
    settings::{self, EditorSettings},
};

/// 接続情報が変わったときに、すべてのウィンドウに送るイベント。中身は [`ConnectionInfo`]。
pub const CONNECTION_INFO_CHANGED: &str = "connection-info-changed";

/// エディタの表示の設定が変わったときに、すべてのウィンドウに送るイベント。中身は [`EditorSettings`]。
pub const EDITOR_SETTINGS_CHANGED: &str = "editor-settings-changed";

/// 今の接続情報。
#[tauri::command]
pub fn connection_info(controller: State<'_, McpServerController>) -> ConnectionInfo {
    controller.info()
}

/// ポートを `input`（設定のウィンドウの入力）に変え、変えたあとの接続情報を返す。
/// 変えられなかったときは理由の文（「1024〜65535 の整数を入れてください」など）を返す。
#[tauri::command]
pub async fn change_port(
    controller: State<'_, McpServerController>,
    input: String,
) -> Result<ConnectionInfo, String> {
    controller
        .change_port(&input)
        .await
        .map_err(|e| e.to_string())?;
    Ok(controller.info())
}

/// 呼んだウィンドウ（設定のウィンドウ）のシートで確かめ（`docs/spec/app.md` の「トークンの作り直し」）、「作り直す」を
/// 選んだらトークンを作り直して、作り直したあとの接続情報を返す。「キャンセル」（Return・Esc）なら何もせず `None` を返す。
#[tauri::command]
pub async fn regenerate_token<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    controller: State<'_, McpServerController>,
) -> Result<Option<ConnectionInfo>, String> {
    let (sender, confirmed) = tokio::sync::oneshot::channel();
    let parent = window.label().to_owned();
    app.run_on_main_thread({
        let app = app.clone();
        move || {
            crate::alert::confirm_reopen(
                &app,
                Some(&parent),
                &settings::regenerate_confirmation(),
                move |confirmed| {
                    let _ = sender.send(confirmed);
                },
            );
        }
    })
    .map_err(|e| e.to_string())?;
    // シートを出せずに答えが来ないときは、作り直さない。
    if !confirmed.await.unwrap_or(false) {
        return Ok(None);
    }
    controller
        .regenerate_token()
        .await
        .map_err(|e| e.to_string())?;
    Ok(Some(controller.info()))
}

/// 今のエディタの表示の設定。
#[tauri::command]
pub fn editor_settings(controller: State<'_, McpServerController>) -> EditorSettings {
    controller.editor_settings()
}

/// 設定のウィンドウの「フォント」のポップアップで選んだ `family` にする。
#[tauri::command]
pub async fn set_editor_font_family(
    controller: State<'_, McpServerController>,
    family: String,
) -> Result<EditorSettings, String> {
    change(&controller, EditorSettingsChange::FontFamily(family)).await
}

/// 設定のウィンドウの「大きさ」の欄の入力 `input` にする。9〜36 の整数でなければ理由の文を返す。
#[tauri::command]
pub async fn set_editor_font_size(
    controller: State<'_, McpServerController>,
    input: String,
) -> Result<EditorSettings, String> {
    change(&controller, EditorSettingsChange::FontSize(input)).await
}

/// 大きさを `delta` だけ変える（設定のウィンドウの増減のボタンと、画面で受けた Cmd++）。9〜36 の端で止める。
#[tauri::command]
pub async fn step_editor_font_size(
    controller: State<'_, McpServerController>,
    delta: i32,
) -> Result<EditorSettings, String> {
    change(&controller, EditorSettingsChange::StepFontSize(delta)).await
}

async fn change(
    controller: &McpServerController,
    change: EditorSettingsChange,
) -> Result<EditorSettings, String> {
    controller
        .change_editor_settings(change)
        .await
        .map_err(|e| e.to_string())
}

/// メニューの「拡大」「縮小」「実際のサイズ」「行を折り返す」から、エディタの表示の設定を変える（待たない）。
pub fn change_editor_settings<R: Runtime>(app: &AppHandle<R>, change: EditorSettingsChange) {
    use tauri::Manager;
    let controller = app.state::<McpServerController>().inner().clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = controller.change_editor_settings(change).await {
            eprintln!("エディタの表示の設定を変えられない: {e}");
        }
    });
}

/// エディタの表示の設定が変わるたびに、すべてのウィンドウに [`EDITOR_SETTINGS_CHANGED`] を送り、メニューを合わせる。
pub fn forward_editor_settings<R: Runtime>(app: AppHandle<R>, controller: &McpServerController) {
    let mut receiver = controller.subscribe_editor_settings();
    crate::menu::set_editor_display_items(&app, controller.editor_settings());
    tauri::async_runtime::spawn(async move {
        while receiver.changed().await.is_ok() {
            let settings = *receiver.borrow_and_update();
            // 送れないのはウィンドウがないときだけで、次に開いたウィンドウはコマンドで取り直す。
            let _ = app.emit(EDITOR_SETTINGS_CHANGED, settings);
            let handle = app.clone();
            if let Err(e) = app.run_on_main_thread(move || {
                crate::menu::set_editor_display_items(&handle, settings);
            }) {
                eprintln!("表示のメニューを合わせられない: {e}");
            }
        }
    });
}

/// 接続情報が変わるたびに、すべてのウィンドウに [`CONNECTION_INFO_CHANGED`] を送り続ける。
pub fn forward_connection_info<R: Runtime>(app: AppHandle<R>, controller: &McpServerController) {
    let mut receiver = controller.subscribe();
    tauri::async_runtime::spawn(async move {
        while receiver.changed().await.is_ok() {
            let info = receiver.borrow_and_update().clone();
            // 送れないのはウィンドウがないときだけで、次に開いたウィンドウはコマンドで取り直す。
            let _ = app.emit(CONNECTION_INFO_CHANGED, info);
        }
    });
}
