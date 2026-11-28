//! エージェントの編集の見え方（`docs/spec/agent-edits.md`）のコマンドとイベント。
//!
//! 記録とセッションを画面に送る形にするのは `with_editor_core::agent_edits` に置き、ここは IPC への橋渡しだけをする。
//!
//! - セッションが始まった・終わったら、すべてのウィンドウに [`AGENT_SESSION_STARTED`]・[`AGENT_SESSION_ENDED`] を送る
//!   （[`forward_sessions`]）。文書のウィンドウだけが受け取る
//! - 文書のウィンドウが [`agent_edits_connect`] を呼んだら、今の接続中のセッションとその文書の今までの記録を返し、
//!   この後に足される記録をそのウィンドウに [`AGENT_EDIT_ADDED`] で送り続ける。記録は正本の更新を同期で送った
//!   あとに足されるので、イベントはその編集の更新より後に届く

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime, State, WebviewWindow};
use tokio::sync::broadcast::error::RecvError;
use with_editor_core::{
    agent_edits::{AgentEditPayload, AgentSessionPayload},
    server::McpServerController,
    session::SessionEvent,
    sync::DocumentWindows,
};

/// セッションが始まったときに、すべてのウィンドウに送るイベント。中身は [`AgentSessionPayload`]。
pub const AGENT_SESSION_STARTED: &str = "agent-session-started";
/// セッションが終わったときに、すべてのウィンドウに送るイベント。中身は [`AgentSessionPayload`]。
pub const AGENT_SESSION_ENDED: &str = "agent-session-ended";
/// 文書にエージェントの編集の記録が足されたときに、その文書のウィンドウに送るイベント。中身は [`AgentEditPayload`]。
pub const AGENT_EDIT_ADDED: &str = "agent-edit-added";

/// [`agent_edits_connect`] の戻り値。
#[derive(Debug, Clone, Serialize)]
pub struct AgentEditsSnapshot {
    /// 接続中のセッション。始まった順。
    pub sessions: Vec<AgentSessionPayload>,
    /// その文書の今までの記録。受け取った順。
    pub edits: Vec<AgentEditPayload>,
}

/// 記録を送り続けている文書のウィンドウのラベル。画面を読み込み直してつなぎ直しても、2 重に送らない。
#[derive(Debug, Default, Clone)]
pub struct AgentEditForwards(Arc<Mutex<HashSet<String>>>);

impl AgentEditForwards {
    /// `label` に送り始めるなら `true`（まだ送っていなかった）。
    fn begin(&self, label: &str) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(label.to_owned())
    }

    /// `label` に送るのをやめた（ウィンドウを閉じた・文書がなくなった）。
    pub fn end(&self, label: &str) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(label);
    }
}

/// 呼んだ文書のウィンドウに、今の接続中のセッションと、その文書の今までの記録を返す。この後に足される記録を
/// そのウィンドウに [`AGENT_EDIT_ADDED`] で送り続ける（文書を閉じたら終わる）。
#[tauri::command]
pub fn agent_edits_connect<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    document_windows: State<'_, DocumentWindows>,
    controller: State<'_, McpServerController>,
    forwards: State<'_, AgentEditForwards>,
) -> Result<AgentEditsSnapshot, String> {
    let label = window.label().to_owned();
    let document = document_windows
        .document(&label)
        .ok_or_else(|| format!("文書のウィンドウ {label} はありません"))?;
    let (records, mut receiver) = document.agent_edits_and_subscribe();
    let sessions = controller
        .mcp()
        .sessions()
        .list()
        .iter()
        .map(AgentSessionPayload::from)
        .collect();
    if forwards.begin(&label) {
        let forwards = forwards.inner().clone();
        tauri::async_runtime::spawn(async move {
            loop {
                match receiver.recv().await {
                    // 送れないのはウィンドウがないときだけ。
                    Ok(record) => {
                        let _ = app.emit_to(label.as_str(), AGENT_EDIT_ADDED, record.payload());
                    }
                    Err(RecvError::Lagged(missed)) => {
                        eprintln!("{label} にエージェントの編集を {missed} 件送れなかった");
                    }
                    Err(RecvError::Closed) => break,
                }
            }
            forwards.end(&label);
        });
    }
    Ok(AgentEditsSnapshot {
        sessions,
        edits: records.iter().map(|r| r.payload()).collect(),
    })
}

/// セッションが始まる・終わるたびに、すべてのウィンドウに [`AGENT_SESSION_STARTED`]・[`AGENT_SESSION_ENDED`] を送り続ける。
pub fn forward_sessions<R: Runtime>(app: AppHandle<R>, controller: &McpServerController) {
    let mut receiver = controller.mcp().sessions().subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            let (event, session) = match receiver.recv().await {
                Ok(SessionEvent::Started(session)) => (AGENT_SESSION_STARTED, session),
                Ok(SessionEvent::Ended(session)) => (AGENT_SESSION_ENDED, session),
                Err(RecvError::Lagged(missed)) => {
                    eprintln!("セッションの変化を {missed} 件送れなかった");
                    continue;
                }
                Err(RecvError::Closed) => break,
            };
            // 送れないのはウィンドウがないときだけで、次に開いたウィンドウはコマンドで取り直す。
            let _ = app.emit(event, AgentSessionPayload::from(&session));
        }
    });
}
