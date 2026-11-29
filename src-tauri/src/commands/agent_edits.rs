//! エージェントの編集の見え方（`docs/spec/agent-edits.md`）のコマンドとイベント。
//!
//! 記録とセッションを画面に送る形にするのは `with_editor_core::agent_edits` に置き、ここは IPC への橋渡しだけをする。
//!
//! - セッションが始まった・終わったら、すべてのウィンドウに [`AGENT_SESSION_STARTED`]・[`AGENT_SESSION_ENDED`] を送る
//!   （[`forward_sessions`]）。文書のウィンドウだけが受け取る
//! - 文書のウィンドウがタブの文書の ID で [`agent_edits_connect`] を呼んだら、今の接続中のセッションとその文書の
//!   今までの記録を返し、この後に足される記録を、その文書のタブがあるウィンドウに [`AGENT_EDIT_ADDED`]（文書の ID
//!   を付ける）で送り続ける。記録は正本の更新を同期で送ったあとに足されるので、イベントはその編集の更新より後に届く
//! - 文書のウィンドウは、選んでいるタブでメニューの「編集」の「エージェントの編集」の項目を押せるか（エディタの
//!   カーソルの編集の状態など）を [`agent_edit_target`] で知らせる。メニューは前にある文書のウィンドウのものに合わせる

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, State, WebviewWindow};
use tokio::sync::broadcast::error::RecvError;
use with_editor_core::{
    agent_edits::{AgentEditPayload, AgentSessionPayload},
    server::McpServerController,
    session::SessionEvent,
    sync::DocumentWindows,
};

use crate::{
    closing::front_document_label,
    tabs::{self, TabState},
};

/// セッションが始まったときに、すべてのウィンドウに送るイベント。中身は [`AgentSessionPayload`]。
pub const AGENT_SESSION_STARTED: &str = "agent-session-started";
/// セッションが終わったときに、すべてのウィンドウに送るイベント。中身は [`AgentSessionPayload`]。
pub const AGENT_SESSION_ENDED: &str = "agent-session-ended";
/// 文書にエージェントの編集の記録が足されたときに、その文書のタブがあるウィンドウに送るイベント。中身は
/// [`DocumentAgentEdit`]。
pub const AGENT_EDIT_ADDED: &str = "agent-edit-added";

/// [`AGENT_EDIT_ADDED`] の中身。[`AgentEditPayload`] に、どの文書の記録かを足したもの。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentAgentEdit {
    pub document_id: String,
    #[serde(flatten)]
    pub edit: AgentEditPayload,
}

/// [`agent_edits_connect`] の戻り値。
#[derive(Debug, Clone, Serialize)]
pub struct AgentEditsSnapshot {
    /// 接続中のセッション。始まった順。
    pub sessions: Vec<AgentSessionPayload>,
    /// その文書の今までの記録。受け取った順。
    pub edits: Vec<AgentEditPayload>,
}

/// 記録を送り続けている文書の ID。画面を読み込み直してつなぎ直しても、2 重に送らない。
#[derive(Debug, Default, Clone)]
pub struct AgentEditForwards(Arc<Mutex<HashSet<String>>>);

impl AgentEditForwards {
    /// 文書 `label` の記録を送り始めるなら `true`（まだ送っていなかった）。
    fn begin(&self, label: &str) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(label.to_owned())
    }

    /// 文書 `label` の記録を送るのをやめた（文書を閉じた）。
    pub fn end(&self, label: &str) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(label);
    }
}

/// 選んでいるタブで、メニューの「編集」の「エージェントの編集」の項目を押せるか（画面が [`agent_edit_target`] で
/// 知らせる。docs/spec/agent-edits.md の「メニューとキー」）。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct AgentEditTarget {
    /// 「次のエージェントの編集」「前のエージェントの編集」（移る先がある）。
    pub next: bool,
    /// 「確認済みにする」（カーソルの編集が `未確認`）。
    pub confirm: bool,
    /// 「取り消す」（カーソルの編集が `未確認` か `確認済み`）。
    pub revert: bool,
}

/// 文書のウィンドウごとの [`AgentEditTarget`]。
#[derive(Debug, Default)]
pub struct AgentEditTargets(Mutex<HashMap<String, AgentEditTarget>>);

impl AgentEditTargets {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, AgentEditTarget>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// ウィンドウ `label` で押せるかを `target` にする。
    pub fn set(&self, label: &str, target: AgentEditTarget) {
        self.lock().insert(label.to_owned(), target);
    }

    /// ウィンドウ `label` で押せるか。知らされていなければどれも押せない。
    pub fn get(&self, label: &str) -> AgentEditTarget {
        self.lock().get(label).copied().unwrap_or_default()
    }

    /// 閉じたウィンドウ `label` を忘れる。
    pub fn remove(&self, label: &str) {
        self.lock().remove(label);
    }
}

/// 呼んだウィンドウの選んでいるタブで「エージェントの編集」の項目を押せるか（`target`）を受け取る。前にある文書の
/// ウィンドウなら、メニューをそれに合わせる。
#[tauri::command]
pub fn agent_edit_target<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    target: AgentEditTarget,
) {
    app.state::<AgentEditTargets>().set(window.label(), target);
    let front = front_document_label(&app);
    if front.as_deref() == Some(window.label()) {
        tabs::update_menu(&app, front.as_deref());
    }
}

/// 呼んだ文書のウィンドウに、今の接続中のセッションと、タブの文書 `document_id` の今までの記録を返す。この後に
/// 足される記録を、その文書のタブがあるウィンドウに [`AGENT_EDIT_ADDED`] で送り続ける（文書を閉じたら終わる）。
#[tauri::command]
pub fn agent_edits_connect<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    document_windows: State<'_, DocumentWindows>,
    controller: State<'_, McpServerController>,
    forwards: State<'_, AgentEditForwards>,
    document_id: String,
) -> Result<AgentEditsSnapshot, String> {
    let tabs = app.state::<TabState>();
    if tabs.window_of(&document_id).as_deref() != Some(window.label()) {
        return Err(format!(
            "{} に文書 {document_id} のタブはありません",
            window.label()
        ));
    }
    let label = document_id;
    let document = document_windows
        .document(&label)
        .ok_or_else(|| format!("文書 {label} はありません"))?;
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
                        let Some(window) = app.state::<TabState>().window_of(&label) else {
                            continue;
                        };
                        let event = DocumentAgentEdit {
                            document_id: label.clone(),
                            edit: record.payload(),
                        };
                        let _ = app.emit_to(window.as_str(), AGENT_EDIT_ADDED, event);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 押せるかはウィンドウごとで_知らされていなければどれも押せない() {
        let targets = AgentEditTargets::default();
        assert_eq!(targets.get("window-1"), AgentEditTarget::default());
        let target = AgentEditTarget {
            next: true,
            confirm: false,
            revert: true,
        };
        targets.set("window-1", target);
        assert_eq!(targets.get("window-1"), target);
        assert_eq!(targets.get("window-2"), AgentEditTarget::default());
        targets.remove("window-1");
        assert_eq!(targets.get("window-1"), AgentEditTarget::default());
    }
}
