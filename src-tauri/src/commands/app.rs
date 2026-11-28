//! アプリの起動・設定（`docs/spec/app.md`）のコマンド: 接続情報・ポートの変更・トークンの作り直し。
//!
//! 接続情報が変わったら、本体から開いているすべてのウィンドウに [`CONNECTION_INFO_CHANGED`] を送る
//! （[`forward_connection_info`]）。画面はコマンドの戻り値とイベントのどちらでも出し直せる。

use tauri::{AppHandle, Emitter, Runtime, State};
use with_editor_core::server::{ConnectionInfo, McpServerController};

/// 接続情報が変わったときに、すべてのウィンドウに送るイベント。中身は [`ConnectionInfo`]。
pub const CONNECTION_INFO_CHANGED: &str = "connection-info-changed";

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

/// トークンを作り直し、作り直したあとの接続情報を返す。
#[tauri::command]
pub async fn regenerate_token(
    controller: State<'_, McpServerController>,
) -> Result<ConnectionInfo, String> {
    controller
        .regenerate_token()
        .await
        .map_err(|e| e.to_string())?;
    Ok(controller.info())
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
