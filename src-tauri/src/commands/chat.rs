//! チャット（`docs/spec/chat.md`）のコマンド: 人がアプリからメッセージを送る入口と、履歴の読み出し。
//!
//! 送ったメッセージには、送った時点の開いている文書の一覧と、最後に前面にあった文書のウィンドウの選んでいるタブの
//! 文書の ID を付ける。履歴・受け取り・イベントの流れの接続の数が変わったら、すべてのウィンドウに知らせる
//! （[`forward_chat`]）。文書のウィンドウのチャットの欄（`src/chat/`）は、最初に出したときに履歴・接続している
//! エージェントの数を取り、そのあとはイベントで受け取る。送る欄の打ちかけの文字は画面がウィンドウごとに持つ
//! （ウィンドウを閉じたら捨てる。`docs/spec/chat.md` の「覚えておく状態」）。
//!
//! 新しい文書のウィンドウのチャットの欄の出す・隠すと幅は、設定ファイルの `chatPanelOpen`・`chatPanelWidth` に
//! 覚える（[`chat_panel_settings`]・[`chat_set_panel_settings`]）。

use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime, State};
use tokio::sync::broadcast::error::RecvError;
use with_editor_core::{
    chat::{ChatContext, ChatMessage, ChatNotice, ChatSelection, focused_document},
    document::Registry,
    server::McpServerController,
    settings::ChatPanelSettings,
    sync::DocumentWindows,
};

use crate::tabs::TabState;

/// 履歴にメッセージが入ったときに、すべてのウィンドウに送るイベント。中身は [`ChatMessage`]。
pub const CHAT_MESSAGE_ADDED: &str = "chat-message-added";
/// 人のメッセージが受け取り済みになったときに、すべてのウィンドウに送るイベント。中身は [`ChatReceived`]。
pub const CHAT_MESSAGE_RECEIVED: &str = "chat-message-received";
/// イベントの流れの接続の数が変わったときに、すべてのウィンドウに送るイベント。中身は [`ChatConnections`]。
pub const CHAT_CONNECTIONS_CHANGED: &str = "chat-connections-changed";

/// [`CHAT_MESSAGE_RECEIVED`] の中身。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatReceived {
    pub message_id: String,
    pub received_at: String,
}

/// [`CHAT_CONNECTIONS_CHANGED`] の中身。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatConnections {
    pub count: usize,
}

/// [`chat_presence`] の戻り値。帯（「エージェントが接続していません。」）を出すかを画面が決める。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatPresence {
    /// MCP のセッションの数。
    pub sessions: usize,
    /// イベントの流れの接続の数。
    pub connections: usize,
}

/// 人が `text` を送る。整えた文で履歴に入れたメッセージを返す。空・10000 文字を超えるときは履歴に入れず、
/// `post_chat_message` と同じ文（例「text は空でない文字列で指定してください。」）を返す。
#[tauri::command]
pub fn chat_send(
    controller: State<'_, McpServerController>,
    registry: State<'_, Registry>,
    windows: State<'_, DocumentWindows>,
    tabs: State<'_, TabState>,
    text: String,
) -> Result<ChatMessage, String> {
    // タブのロックは短く持ち、文書を読む前に外す。
    let focused = focused_document(&tabs.lock());
    let context = ChatContext::capture(&registry, &windows, focused);
    controller
        .mcp()
        .chat()
        .send_human(&text, context)
        .map_err(|e| e.to_string())
}

/// 「エージェントに知らせる」（メニューの「編集」、Cmd+Shift+Enter。`docs/spec/chat.md` の「エージェントに知らせる」）。
/// 押した文書のウィンドウの画面が、選んでいるタブの文書 `document_id` と、そのエディタで選んでいる範囲 `selection`
/// （カーソルだけ・表で表示・「プレビューだけ」なら `null`）を押した時点の本文で作って送る。本文なしのメッセージとして
/// 履歴に入れたメッセージを返す。文書が開いていない・範囲が正しくないときは履歴に入れず、説明の文を返す（画面は
/// `知らせられませんでした: {理由}` の通知にする）。
#[tauri::command]
pub fn chat_notify(
    controller: State<'_, McpServerController>,
    registry: State<'_, Registry>,
    windows: State<'_, DocumentWindows>,
    document_id: String,
    selection: Option<ChatSelection>,
) -> Result<ChatMessage, String> {
    let context = ChatContext::capture(&registry, &windows, Some(document_id.clone()));
    controller
        .mcp()
        .chat()
        .notify_human(&document_id, selection, context)
        .map_err(|e| e.to_string())
}

/// 履歴のすべてのメッセージ（古い順）。画面は読み込んだときに呼び、そのあとはイベントで受け取る。
#[tauri::command]
pub fn chat_messages(controller: State<'_, McpServerController>) -> Vec<ChatMessage> {
    controller.mcp().chat().messages()
}

/// イベントの流れの今の接続の数。
#[tauri::command]
pub fn chat_connections(controller: State<'_, McpServerController>) -> ChatConnections {
    ChatConnections {
        count: controller.mcp().chat().connection_count(),
    }
}

/// 今の MCP のセッションとイベントの流れの接続の数。画面は、セッションが始まった・終わった
/// （`agent-session-started`・`agent-session-ended`）・接続の数が変わった（[`CHAT_CONNECTIONS_CHANGED`]）ときに
/// 取り直す。
#[tauri::command]
pub fn chat_presence(controller: State<'_, McpServerController>) -> ChatPresence {
    let mcp = controller.mcp();
    ChatPresence {
        sessions: mcp.sessions().list().len(),
        connections: mcp.chat().connection_count(),
    }
}

/// 新しい文書のウィンドウのチャットの欄の出す・隠すと幅（設定ファイルの `chatPanelOpen`・`chatPanelWidth`）。
/// 開き直したのではない文書のウィンドウの画面が、開いたときに読む。
#[tauri::command]
pub async fn chat_panel_settings(
    controller: State<'_, McpServerController>,
) -> Result<ChatPanelSettings, String> {
    Ok(controller.chat_panel_settings().await)
}

/// どこかの文書のウィンドウでチャットの欄を出した・隠した・幅を変え終えたときに、そのウィンドウの今の状態で設定ファイル
/// を書き換える。幅は 280〜640 に収め、収めた値を返す。
#[tauri::command]
pub async fn chat_set_panel_settings(
    controller: State<'_, McpServerController>,
    open: bool,
    width: u16,
) -> Result<ChatPanelSettings, String> {
    Ok(controller
        .set_chat_panel_settings(ChatPanelSettings { open, width })
        .await)
}

/// チャットの変化を、すべてのウィンドウに送り続ける。
pub fn forward_chat<R: Runtime>(app: AppHandle<R>, controller: &McpServerController) {
    let mut receiver = controller.mcp().chat().subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            let sent = match receiver.recv().await {
                Ok(ChatNotice::Added(message)) => app.emit(CHAT_MESSAGE_ADDED, message),
                Ok(ChatNotice::Received {
                    message_id,
                    received_at,
                }) => app.emit(
                    CHAT_MESSAGE_RECEIVED,
                    ChatReceived {
                        message_id,
                        received_at,
                    },
                ),
                Ok(ChatNotice::Connections(count)) => {
                    app.emit(CHAT_CONNECTIONS_CHANGED, ChatConnections { count })
                }
                Err(RecvError::Lagged(missed)) => {
                    eprintln!("チャットの変化を {missed} 件送れなかった");
                    continue;
                }
                Err(RecvError::Closed) => break,
            };
            // 送れないのはウィンドウがないときだけで、次に開いたウィンドウはコマンドで取り直す。
            let _ = sent;
        }
    });
}
