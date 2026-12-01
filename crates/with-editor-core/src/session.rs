//! MCP のセッションと、エージェントの名前（`docs/spec/mcp.md` の「セッション」「エージェントの名前」）。
//!
//! 接続中のセッションを始まった順に持つ。名前の番号は、始まったときに同時にあるセッションの名前から決め、
//! そのセッションが終わるまで変えない。
//!
//! エージェントの色（`docs/spec/agent-edits.md` の「エージェントの色」）も、ここで名前のもと（番号を付ける前の名前）
//! ごとに割り当てる。割り当ては [`Sessions`] が生きている間（アプリを終了するまで）残し、セッションが終わっても
//! 消さない。

use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::SystemTime,
};

use tokio::sync::broadcast;

/// `clientInfo.name` が空のときの名前。
pub const DEFAULT_AGENT_NAME: &str = "agent";

/// 名前の前後から除く空白（スペース・タブ・改行）。
const NAME_TRIM: &[char] = &[' ', '\t', '\n', '\r'];

/// エージェントの色の並び（`docs/spec/agent-edits.md` の「エージェントの色」）。
pub const AGENT_COLORS: [&str; 8] = [
    "#2563eb", "#dc2626", "#16a34a", "#9333ea", "#ea580c", "#0891b2", "#db2777", "#65a30d",
];

/// セッションの変化を受け取る側が取りこぼしてもよい数。
const EVENT_CAPACITY: usize = 64;

/// 接続中の 1 つのセッション。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// `Mcp-Session-Id`。
    pub id: String,
    /// エージェントの名前（番号を含む）。
    pub name: String,
    /// エージェントの色（名前のもとに割り当てた色。[`AGENT_COLORS`] のどれか）。
    pub color: &'static str,
    /// 始まった時刻。
    pub started_at: SystemTime,
}

/// セッションが始まった・終わったこと。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    Started(Session),
    Ended(Session),
}

/// 接続中のセッションの一覧と、名前のもとごとの色の割り当て。複製しても同じ一覧を指す。
#[derive(Debug, Clone)]
pub struct Sessions {
    state: Arc<Mutex<State>>,
    events: broadcast::Sender<SessionEvent>,
}

#[derive(Debug, Default)]
struct State {
    /// 接続中のセッション。始まった順。
    sessions: Vec<Session>,
    /// 色を割り当てた名前のもと。割り当てた順（`i` 番目の色は `AGENT_COLORS[i % 8]`）。
    colored: Vec<String>,
}

impl State {
    /// 名前のもと `base` の色。まだなければ次の色を割り当てる。
    fn color_for(&mut self, base: &str) -> &'static str {
        let index = match self.colored.iter().position(|b| b == base) {
            Some(index) => index,
            None => {
                self.colored.push(base.to_owned());
                self.colored.len() - 1
            }
        };
        AGENT_COLORS[index % AGENT_COLORS.len()]
    }
}

impl Default for Sessions {
    fn default() -> Self {
        Self::new()
    }
}

impl Sessions {
    pub fn new() -> Self {
        Self {
            state: Arc::default(),
            events: broadcast::channel(EVENT_CAPACITY).0,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `id` のセッションを `clientInfo.name`（`client_name`）で始め、決めた名前と色のセッションを返す。
    /// 同じ `id` のセッションがすでにあれば、それを返す。
    pub fn start(&self, id: &str, client_name: Option<&str>) -> Session {
        let session = {
            let mut state = self.lock();
            if let Some(existing) = state.sessions.iter().find(|s| s.id == id) {
                return existing.clone();
            }
            let base = base_name(client_name);
            let name = numbered_name(&base, state.sessions.iter().map(|s| s.name.as_str()));
            let session = Session {
                id: id.to_owned(),
                name,
                color: state.color_for(&base),
                started_at: SystemTime::now(),
            };
            state.sessions.push(session.clone());
            session
        };
        let _ = self.events.send(SessionEvent::Started(session.clone()));
        session
    }

    /// `id` のセッションを終える。終えたセッションを返し、すでに終わっていれば `None`。
    pub fn end(&self, id: &str) -> Option<Session> {
        let session = {
            let mut state = self.lock();
            let index = state.sessions.iter().position(|s| s.id == id)?;
            state.sessions.remove(index)
        };
        let _ = self.events.send(SessionEvent::Ended(session.clone()));
        Some(session)
    }

    /// 接続中のセッション。始まった順。
    pub fn list(&self) -> Vec<Session> {
        self.lock().sessions.clone()
    }

    /// `id` のセッション。
    pub fn get(&self, id: &str) -> Option<Session> {
        self.lock().sessions.iter().find(|s| s.id == id).cloned()
    }

    /// 名前のもと `base`（[`base_name`] で決めたもの）の色。まだなければ次の色を割り当てる。
    /// セッションの外からの呼び出し（名前 [`DEFAULT_AGENT_NAME`]）の色に使う。
    pub fn color_for(&self, base: &str) -> &'static str {
        self.lock().color_for(base)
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

    fn colors(sessions: &Sessions) -> Vec<&'static str> {
        sessions.list().into_iter().map(|s| s.color).collect()
    }

    #[test]
    fn colors_go_to_name_bases_in_start_order_and_wrap_after_eight() {
        let sessions = Sessions::new();
        for i in 1..=9 {
            sessions.start(&format!("s{i}"), Some(&format!("agent-{i}")));
        }

        let assigned = colors(&sessions);
        assert_eq!(assigned[..8], AGENT_COLORS);
        assert_eq!(assigned[8], "#2563eb");
    }

    #[test]
    fn a_name_base_keeps_its_color_after_its_sessions_end() {
        let sessions = Sessions::new();
        let a = sessions.start("a", Some("claude-code"));
        sessions.end("a");
        let codex = sessions.start("c", Some("codex"));
        let b = sessions.start("b", Some(" claude-code "));

        assert_eq!(a.color, "#2563eb");
        assert_eq!(b.color, "#2563eb");
        assert_eq!(codex.color, "#dc2626");
        // 空いた色をほかの名前のもとに回さない。
        assert_eq!(sessions.start("d", Some("gemini")).color, "#16a34a");
    }

    #[test]
    fn numbered_sessions_of_one_name_base_share_its_color() {
        let sessions = Sessions::new();
        let first = sessions.start("a", Some("claude-code"));
        let second = sessions.start("b", Some("claude-code"));
        let codex = sessions.start("c", Some("codex"));

        assert_eq!(second.name, "claude-code #2");
        assert_eq!(second.color, first.color);
        assert_eq!(codex.color, "#dc2626");
    }

    #[test]
    fn color_for_uses_the_same_assignment_as_sessions() {
        let sessions = Sessions::new();
        sessions.start("a", Some("claude-code"));

        assert_eq!(sessions.color_for("claude-code"), "#2563eb");
        assert_eq!(sessions.color_for(DEFAULT_AGENT_NAME), "#dc2626");
        assert_eq!(sessions.start("b", None).color, "#dc2626");
        // 複製した一覧も同じ割り当てを使う。
        assert_eq!(sessions.clone().color_for("codex"), "#16a34a");
    }

    #[test]
    fn a_new_list_starts_the_assignment_over() {
        let first = Sessions::new();
        first.start("a", Some("codex"));
        first.start("b", Some("claude-code"));

        assert_eq!(
            Sessions::new().start("c", Some("claude-code")).color,
            "#2563eb"
        );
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
