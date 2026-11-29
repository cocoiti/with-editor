//! チャット（`docs/spec/chat.md`）のコマンド: 人がアプリからメッセージを送る入口と、履歴の読み出し。
//!
//! 送ったメッセージには、送った時点の開いている文書の一覧と、最後に前面にあった文書のウィンドウの選んでいるタブの
//! 文書の ID を付ける。履歴・受け取り・イベントの流れの接続の数が変わったら、すべてのウィンドウに知らせる
//! （[`forward_chat`]）。チャットのウィンドウ（`src/chat/`）は、読み込んだときに履歴・接続しているエージェントの数・
//! 送る欄の打ちかけの文字を取り、そのあとはイベントで受け取る。打ちかけの文字はウィンドウを閉じても残すため、
//! 本体（[`ChatDraft`]）に持つ（アプリを終了したら忘れる）。

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime, State};
use tokio::sync::broadcast::error::RecvError;
use with_editor_core::{
    chat::{ChatContext, ChatMessage, ChatNotice, focused_document},
    document::Registry,
    server::McpServerController,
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

/// チャットの送る欄に打ちかけの文字。アプリを起動している間だけ持つ。
#[derive(Debug, Default)]
pub struct ChatDraft(Mutex<String>);

impl ChatDraft {
    fn get(&self) -> String {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, text: String) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = text;
    }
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

/// 送る欄に打ちかけの文字（チャットのウィンドウを開き直したときに出す）。
#[tauri::command]
pub fn chat_draft(draft: State<'_, ChatDraft>) -> String {
    draft.get()
}

/// 送る欄に打ちかけの文字を覚える。画面は欄が変わるたびに呼ぶ。
#[tauri::command]
pub fn chat_set_draft(draft: State<'_, ChatDraft>, text: String) {
    draft.set(text);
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
