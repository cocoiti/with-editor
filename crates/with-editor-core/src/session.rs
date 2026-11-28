//! MCP のセッションと、エージェントの名前（`docs/spec/mcp.md` の「セッション」「エージェントの名前」）。
//!
//! 接続中のセッションを始まった順に持つ。名前の番号は、始まったときに同時にあるセッションの名前から決め、
//! そのセッションが終わるまで変えない。

use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::SystemTime,
};

use tokio::sync::broadcast;

/// `clientInfo.name` が空のときの名前。
pub const DEFAULT_AGENT_NAME: &str = "agent";

/// 名前の前後から除く空白（スペース・タブ・改行）。
const NAME_TRIM: &[char] = &[' ', '\t', '\n', '\r'];

/// セッションの変化を受け取る側が取りこぼしてもよい数。
const EVENT_CAPACITY: usize = 64;

/// 接続中の 1 つのセッション。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// `Mcp-Session-Id`。
    pub id: String,
    /// エージェントの名前（番号を含む）。
    pub name: String,
    /// 始まった時刻。
    pub started_at: SystemTime,
}

/// セッションが始まった・終わったこと。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    Started(Session),
    Ended(Session),
}

/// 接続中のセッションの一覧。複製しても同じ一覧を指す。
#[derive(Debug, Clone)]
pub struct Sessions {
    sessions: Arc<Mutex<Vec<Session>>>,
    events: broadcast::Sender<SessionEvent>,
}

impl Default for Sessions {
    fn default() -> Self {
        Self::new()
    }
}

impl Sessions {
    pub fn new() -> Self {
        Self {
            sessions: Arc::default(),
            events: broadcast::channel(EVENT_CAPACITY).0,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Session>> {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `id` のセッションを `clientInfo.name`（`client_name`）で始め、決めた名前のセッションを返す。
    /// 同じ `id` のセッションがすでにあれば、それを返す。
    pub fn start(&self, id: &str, client_name: Option<&str>) -> Session {
        let session = {
            let mut sessions = self.lock();
            if let Some(existing) = sessions.iter().find(|s| s.id == id) {
                return existing.clone();
            }
            let name = numbered_name(
                &base_name(client_name),
                sessions.iter().map(|s| s.name.as_str()),
            );
            let session = Session {
                id: id.to_owned(),
                name,
                started_at: SystemTime::now(),
            };
            sessions.push(session.clone());
            session
        };
        let _ = self.events.send(SessionEvent::Started(session.clone()));
        session
    }

    /// `id` のセッションを終える。終えたセッションを返し、すでに終わっていれば `None`。
    pub fn end(&self, id: &str) -> Option<Session> {
        let session = {
            let mut sessions = self.lock();
            let index = sessions.iter().position(|s| s.id == id)?;
            sessions.remove(index)
        };
        let _ = self.events.send(SessionEvent::Ended(session.clone()));
        Some(session)
    }

    /// 接続中のセッション。始まった順。
    pub fn list(&self) -> Vec<Session> {
        self.lock().clone()
    }

    /// `id` のセッション。
    pub fn get(&self, id: &str) -> Option<Session> {
        self.lock().iter().find(|s| s.id == id).cloned()
    }

    /// セッションが始まった・終わったことを受け取る。
    pub fn subscribe(&self) -> broadcast::Receiver<SessionEvent> {
        self.events.subscribe()
    }
}

/// `clientInfo.name` の前後の空白を除いたもの。空なら [`DEFAULT_AGENT_NAME`]。
pub fn base_name(client_name: Option<&str>) -> String {
    match client_name.map(|name| name.trim_matches(NAME_TRIM)) {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => DEFAULT_AGENT_NAME.to_owned(),
    }
}

/// `in_use` の名前とぶつからない名前。`base` が空いていれば `base`、なければ ` #2` 以上の空いている最小の番号を付ける。
fn numbered_name<'a>(base: &str, in_use: impl Iterator<Item = &'a str> + Clone) -> String {
    let taken = |name: &str| in_use.clone().any(|used| used == name);
    if !taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base} #{n}"))
        .find(|name| !taken(name))
        .expect("空いている番号がある")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(sessions: &Sessions) -> Vec<String> {
        sessions.list().into_iter().map(|s| s.name).collect()
    }

    #[test]
    fn base_name_trims_whitespace_and_defaults_to_agent() {
        assert_eq!(base_name(Some(" claude-code ")), "claude-code");
        assert_eq!(base_name(Some("\tclaude code\r\n")), "claude code");
        assert_eq!(base_name(Some("  ")), "agent");
        assert_eq!(base_name(Some("")), "agent");
        assert_eq!(base_name(None), "agent");
    }

    #[test]
    fn same_names_get_smallest_free_number_and_keep_it() {
        let sessions = Sessions::new();
        sessions.start("a", Some("claude-code"));
        sessions.start("b", Some("claude-code"));
        sessions.start("c", Some("claude-code"));
        assert_eq!(
            names(&sessions),
            ["claude-code", "claude-code #2", "claude-code #3"]
        );

        sessions.end("b");
        assert_eq!(
            sessions.start("d", Some("claude-code")).name,
            "claude-code #2"
        );
        sessions.end("a");
        assert_eq!(sessions.start("e", Some("claude-code")).name, "claude-code");
        assert_eq!(sessions.get("c").unwrap().name, "claude-code #3");
        assert_eq!(
            names(&sessions),
            ["claude-code #3", "claude-code #2", "claude-code"]
        );
    }

    #[test]
    fn different_names_do_not_get_numbers() {
        let sessions = Sessions::new();
        sessions.start("a", Some("claude-code"));
        sessions.start("b", Some("codex"));
        sessions.start("c", None);

        assert_eq!(names(&sessions), ["claude-code", "codex", "agent"]);
    }

    #[test]
    fn a_session_ends_only_once() {
        let sessions = Sessions::new();
        let mut events = sessions.subscribe();
        let started = sessions.start("a", Some("x"));

        assert_eq!(sessions.start("a", Some("y")), started);
        assert_eq!(sessions.end("a"), Some(started.clone()));
        assert_eq!(sessions.end("a"), None);
        assert!(sessions.list().is_empty());
        assert_eq!(
            events.try_recv().unwrap(),
            SessionEvent::Started(started.clone())
        );
        assert_eq!(events.try_recv().unwrap(), SessionEvent::Ended(started));
        assert!(events.try_recv().is_err());
    }
}
