//! チャット（`docs/spec/chat.md`）: 人とエージェントのメッセージの履歴・受け取り・イベントの流れの知らせ。
//!
//! 人がアプリから送ったメッセージ（[`Chat::send_human`]）には、送った時点の開いている文書の一覧と人が選んでいる
//! 文書の ID（[`ChatContext`]）を付ける。「エージェントに知らせる」（[`Chat::notify_human`]）は文が空の人のメッセージ
//! （本文なしのメッセージ）で、押した文書のウィンドウの選んでいるタブの文書と、そのエディタで選んでいた範囲
//! （[`ChatSelection`]）を付ける。エージェントは MCP のツール（`read_chat_messages`・`post_chat_message`。
//! [`crate::mcp`]）か、`GET /events` の SSE（[`crate::mcp`] の `events`）で受け取る。
//! 履歴とイベントの記憶はメモリだけに持つ（`docs/adr/2026-12-01-chat-side-panel-in-document-window.md`）。
//!
//! 履歴・イベントの記憶・イベントの流れの接続は 1 つのロックで持つ。人のメッセージを足すのと、接続に送り直す
//! イベントを決めて接続を足すのが同じロックの中で起きるので、送り直しと新しいイベントの間で抜けも重なりもない。

use std::{
    collections::VecDeque,
    fmt,
    sync::{Arc, Mutex, MutexGuard},
};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tokio_util::sync::CancellationToken;

use crate::{
    clock::{Clock, rfc3339},
    document::Registry,
    i18n::t,
    mcp::{DocumentKind, DocumentSummary, HumanSelection, document_summary},
    sync::DocumentWindows,
    tabs::Tabs,
};

/// 履歴に持つメッセージの数。超えたら古いものから捨てる。
pub const MAX_HISTORY: usize = 1000;

/// 本体が覚えているイベントの数（つなぎ直したときの送り直しのため）。
pub const MAX_EVENTS: usize = 1000;

/// `read_chat_messages` が 1 回に返すメッセージの最大の数。
pub const MAX_READ: usize = 100;

/// メッセージの文の最大の長さ（Unicode のコードポイント）。
pub const MAX_TEXT_CHARS: usize = 10000;

/// イベントの流れの同時の接続の最大の数。
pub const MAX_CONNECTIONS: usize = 16;

/// 1 つの接続の、送れていないイベントの最大の数。超えたら本体から切る。
pub const MAX_PENDING_EVENTS: usize = 1000;

/// メッセージの ID の頭（ID は `msg-{番号}`）。
pub const MESSAGE_ID_PREFIX: &str = "msg-";

/// 人のメッセージのイベントの種類。
pub const CHAT_MESSAGE_EVENT: &str = "chat.message";

/// メッセージを書いた人（コメントの書き手も同じ形。`docs/spec/comments.md`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Author {
    /// 人間がアプリから送った。
    Human,
    /// エージェントが `post_chat_message` で書いた。
    Agent {
        /// 書いたセッションのエージェントの名前。
        name: String,
    },
}

/// メッセージに付ける、開いている 1 つの文書。`list_documents` の要素から `version`・`active`・`focused` を除いた
/// もの。送った時点の写しなので、今の版と取り違えて `baseVersion` に渡されないよう版は持たない。
/// 送った時点に人が選んでいた文書は [`ChatContext::focused_document_id`] が示す（`docs/spec/chat.md` の「メッセージ」）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OpenDocument {
    /// 文書の ID（`doc-{番号}`）。
    pub document_id: String,
    /// 開いている文書のパス（解決した先）。名称未設定の文書（まだ保存していない文書）は null。
    pub path: Option<String>,
    /// ファイル名。
    pub name: String,
    /// 行の数。
    pub line_count: usize,
    /// 文書の種類。表の文書（.csv・.tsv）なら `table`、それ以外は `text`。
    pub kind: DocumentKind,
    /// 未保存か（今の内容が最後にファイルに書いた内容と違う）。
    pub unsaved: bool,
}

impl OpenDocument {
    /// `list_documents` の要素から作る。`version`・`active`・`focused` は捨てる。
    pub fn new(summary: DocumentSummary) -> Self {
        let DocumentSummary {
            document_id,
            path,
            name,
            line_count,
            kind,
            unsaved,
            version: _,
            active: _,
            focused: _,
        } = summary;
        Self {
            document_id,
            path,
            name,
            line_count,
            kind,
            unsaved,
        }
    }
}

/// 人のメッセージに付ける手がかり（送った時点の写し）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatContext {
    /// 開いている文書。`list_documents` と同じ並び（開いた順）。
    pub open_documents: Vec<OpenDocument>,
    /// 人が選んでいる文書（最後に前面にあった文書のウィンドウの、選んでいるタブの文書）の ID。
    pub focused_document_id: Option<String>,
}

impl ChatContext {
    /// 今の開いている文書と、人が選んでいる文書から手がかりを作る。文書の ID のない文書（文書のウィンドウで
    /// 開いていないもの）は入れない。`focused_document_id` は [`focused_document`] で決めたもの。
    pub fn capture(
        registry: &Registry,
        windows: &DocumentWindows,
        focused_document_id: Option<String>,
    ) -> Self {
        let open_documents: Vec<OpenDocument> = registry
            .list()
            .iter()
            .filter(|document| windows.id_of(document).is_some())
            // active・focused は捨てるので、選びは見ない。
            .map(|document| {
                OpenDocument::new(document_summary(document, &HumanSelection::default()))
            })
            .collect();
        let focused_document_id =
            focused_document_id.filter(|id| open_documents.iter().any(|d| &d.document_id == id));
        Self {
            open_documents,
            focused_document_id,
        }
    }
}

/// 人が選んでいる文書の ID: 最後に前面にあった文書のウィンドウの、選んでいるタブの文書。
/// `list_documents` の `focused` と同じ文書を指す。
pub fn focused_document(tabs: &Tabs) -> Option<String> {
    tabs.selected_documents().focused
}

/// 本文なしのメッセージに付ける、送った時点にエディタで選んでいた範囲（`docs/spec/chat.md` の「選んでいる範囲」）。
/// 行は `read_document` と同じく 1 から、列はその行の先頭からの Unicode のコードポイントの数で 1 から数える。
/// `start` は範囲の最初の文字の位置、`end` は最後の文字の直後の位置（後ろから前へ選んだときも前の端が `start`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChatSelection {
    /// 範囲の最初の文字の行（1 から）。
    pub start_line: usize,
    /// 範囲の最初の文字の列（1 から。Unicode のコードポイントで数える）。
    pub start_column: usize,
    /// 範囲の最後の文字の直後の行（1 から）。
    pub end_line: usize,
    /// 範囲の最後の文字の直後の列（1 から。行の末尾の改行の直前は、その行の文字の数＋1）。
    pub end_column: usize,
    /// 範囲の本文の文字そのまま（改行は LF）。10000 文字を超えるときは null（位置だけを渡す）。
    pub text: Option<String>,
}

impl ChatSelection {
    /// 位置が正しいか（どれも 1 以上で、`start` が `end` より前）。空の範囲（カーソルだけ）は選んでいる範囲にしない。
    fn is_valid(&self) -> bool {
        self.start_line >= 1
            && self.start_column >= 1
            && self.end_line >= 1
            && self.end_column >= 1
            && (self.start_line, self.start_column) < (self.end_line, self.end_column)
    }

    /// 文字が 10000 文字（Unicode のコードポイント）を超えるなら null にする。
    fn capped(mut self) -> Self {
        if self
            .text
            .as_deref()
            .is_some_and(|text| text.chars().nth(MAX_TEXT_CHARS).is_some())
        {
            self.text = None;
        }
        self
    }
}

/// 「エージェントに知らせる」を受け付けない。どのときも履歴に入れない。説明の文は通知
/// `知らせられませんでした: {理由}` の `{理由}` に入る（人に見せる文なので表示の言語の表から引く）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyError {
    /// 知らせる文書が開いていない（文書のウィンドウのタブにない）。
    NotOpen,
    /// 選んでいる範囲の位置が正しくない。
    InvalidSelection,
}

impl fmt::Display for NotifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotOpen => t("chat.notify.notOpen"),
            Self::InvalidSelection => t("chat.notify.invalidSelection"),
        })
    }
}

impl std::error::Error for NotifyError {}

/// チャットの 1 件のメッセージ（`docs/spec/chat.md` の「メッセージ」）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    /// メッセージの ID（`msg-{番号}`）。
    pub message_id: String,
    /// 書いた人。人なら `{"kind": "human"}`、エージェントなら `{"kind": "agent", "name"}`。
    pub author: Author,
    /// メッセージの文。
    pub text: String,
    /// 本体がメッセージを受け取った時刻（RFC 3339、時差付き・秒まで）。
    pub sent_at: String,
    /// 人のメッセージを受け取った時点で開いていた文書（開いた順）。エージェントのメッセージは null。
    pub open_documents: Option<Vec<OpenDocument>>,
    /// 人のメッセージを受け取った時点に人が選んでいた文書の ID。開いている文書がなければ null。
    /// エージェントのメッセージは null。
    pub focused_document_id: Option<String>,
    /// 本文なしのメッセージ（「エージェントに知らせる」）のときだけ、送った時点に `focusedDocumentId` の文書の
    /// エディタで選んでいた範囲。範囲を選んでいない（カーソルだけ）とき、チャットの欄から送った人のメッセージ、
    /// エージェントのメッセージは null。
    pub selection: Option<ChatSelection>,
    /// 人のメッセージをエージェントが受け取った時刻（RFC 3339）。まだなら null。エージェントのメッセージは null。
    pub received_at: Option<String>,
}

impl ChatMessage {
    fn is_unreceived_human(&self) -> bool {
        self.author == Author::Human && self.received_at.is_none()
    }
}

/// メッセージの文が規則に合わない。どちらのときも履歴に入れない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextError {
    /// ない・文字列でない・前後の空白を除いたら空。
    Empty,
    /// 前後の空白を除いたあとが 10000 文字を超える（除いたあとの文字の数）。
    TooLong(usize),
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("text は空でない文字列で指定してください。"),
            Self::TooLong(n) => write!(
                f,
                "text は {MAX_TEXT_CHARS} 文字までにしてください（{n} 文字）。"
            ),
        }
    }
}

impl std::error::Error for TextError {}

/// メッセージの文を整える: CRLF を LF にし、前後の空白（スペース・タブ・改行）を除く。空・長すぎればエラー。
pub fn normalize_text(text: &str) -> Result<String, TextError> {
    let text = text.replace("\r\n", "\n");
    let trimmed = text.trim_matches([' ', '\t', '\n', '\r']);
    let chars = trimmed.chars().count();
    if chars == 0 {
        Err(TextError::Empty)
    } else if chars > MAX_TEXT_CHARS {
        Err(TextError::TooLong(chars))
    } else {
        Ok(trimmed.to_owned())
    }
}

/// `read_chat_messages` の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadMessages {
    /// 古い順。
    pub messages: Vec<ChatMessage>,
    /// 返しきれなかったものがあるか。
    pub has_more: bool,
}

/// 画面に知らせること。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatNotice {
    /// 履歴にメッセージが入った。
    Added(ChatMessage),
    /// 人のメッセージが受け取り済みになった。
    Received {
        message_id: String,
        received_at: String,
    },
    /// イベントの流れの接続の数が変わった。
    Connections(usize),
}

/// イベントの流れの 1 件のイベント。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// イベントの番号（1 から）。
    pub id: u64,
    /// 種類（`chat.message` など）。
    pub kind: &'static str,
    /// `data` の JSON（改行を含まない 1 行）。
    pub data: Arc<str>,
    /// 送ったら受け取り済みにする人のメッセージの番号。
    message: Option<u64>,
}

/// イベントの流れの接続の数が上限に達している。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooManyConnections;

/// 履歴の 1 件。
#[derive(Debug)]
struct Record {
    number: u64,
    message: ChatMessage,
    /// 人のメッセージの `chat.message` のイベント（`receivedAt` は作った時点の値）。
    event: Option<Event>,
}

#[derive(Debug)]
struct Connection {
    id: u64,
    sender: mpsc::Sender<Event>,
    cancel: CancellationToken,
}

#[derive(Debug, Default)]
struct State {
    next_message: u64,
    history: VecDeque<Record>,
    next_event: u64,
    events: VecDeque<Event>,
    next_connection: u64,
    connections: Vec<Connection>,
}

impl State {
    fn record_mut(&mut self, number: u64) -> Option<&mut Record> {
        self.history.iter_mut().find(|r| r.number == number)
    }

    /// `event` を覚えているイベントに足し、接続に送る。詰まった（送れていないものが上限を超えた）接続と、もう読まれない
    /// 接続は切る。接続の数が変わったら、変わったあとの数を返す。
    fn broadcast(&mut self, event: Event) -> Option<usize> {
        self.events.push_back(event.clone());
        while self.events.len() > MAX_EVENTS {
            self.events.pop_front();
        }
        let before = self.connections.len();
        self.connections.retain(|c| {
            let sent = c.sender.try_send(event.clone()).is_ok();
            if !sent {
                c.cancel.cancel();
            }
            sent
        });
        let after = self.connections.len();
        (after != before).then_some(after)
    }

    fn push(&mut self, record: Record) {
        self.history.push_back(record);
        while self.history.len() > MAX_HISTORY {
            self.history.pop_front();
        }
    }
}

#[derive(Debug)]
struct Inner {
    clock: Arc<dyn Clock>,
    state: Mutex<State>,
    notices: broadcast::Sender<ChatNotice>,
}

/// チャットの履歴とイベントの流れ。複製しても同じものを指す。
#[derive(Debug, Clone)]
pub struct Chat {
    inner: Arc<Inner>,
}

impl Chat {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            inner: Arc::new(Inner {
                clock,
                state: Mutex::new(State::default()),
                notices: broadcast::Sender::new(256),
            }),
        }
    }

    /// 時刻と待ち時間に使う時計。
    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.inner.clock
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn notify(&self, notice: ChatNotice) {
        // 受け取る画面がないときは捨てる。
        let _ = self.inner.notices.send(notice);
    }

    fn now(&self) -> String {
        rfc3339(&self.inner.clock.now())
    }

    /// 画面に知らせることを受け取る。
    pub fn subscribe(&self) -> broadcast::Receiver<ChatNotice> {
        self.inner.notices.subscribe()
    }

    /// 履歴のすべてのメッセージ（古い順）。
    pub fn messages(&self) -> Vec<ChatMessage> {
        self.lock()
            .history
            .iter()
            .map(|r| r.message.clone())
            .collect()
    }

    /// 人がアプリから `text` を送った。`context` は送った時点の手がかり。文を整えて履歴に入れ、
    /// イベントの流れの接続に `chat.message` を送る。文が規則に合わなければ履歴に入れずにエラー。
    pub fn send_human(&self, text: &str, context: ChatContext) -> Result<ChatMessage, TextError> {
        let text = normalize_text(text)?;
        Ok(self.push_human(text, context, None))
    }

    /// 「エージェントに知らせる」: 文書 `document_id` と、そのエディタで選んでいた範囲 `selection`（カーソルだけなら
    /// `None`）を、本文なしのメッセージ（`text` が空）として履歴に入れ、イベントの流れの接続に `chat.message` を送る。
    /// `context` は送った時点の手がかりで、`focused_document_id` が `document_id` になっていること（開いている文書で
    /// なければ [`ChatContext::capture`] が外す）。範囲の文字が 10000 文字を超えるときは文字を null にして位置だけを
    /// 入れる。文書が開いていない・範囲の位置が正しくないときは履歴に入れずにエラー。
    pub fn notify_human(
        &self,
        document_id: &str,
        selection: Option<ChatSelection>,
        context: ChatContext,
    ) -> Result<ChatMessage, NotifyError> {
        if context.focused_document_id.as_deref() != Some(document_id) {
            return Err(NotifyError::NotOpen);
        }
        if selection.as_ref().is_some_and(|s| !s.is_valid()) {
            return Err(NotifyError::InvalidSelection);
        }
        Ok(self.push_human(String::new(), context, selection.map(ChatSelection::capped)))
    }

    /// 人のメッセージを履歴に入れ、イベントの流れの接続に `chat.message` を送る。
    fn push_human(
        &self,
        text: String,
        context: ChatContext,
        selection: Option<ChatSelection>,
    ) -> ChatMessage {
        let sent_at = self.now();
        let mut state = self.lock();
        state.next_message += 1;
        let number = state.next_message;
        let message = ChatMessage {
            message_id: format!("{MESSAGE_ID_PREFIX}{number}"),
            author: Author::Human,
            text,
            sent_at,
            open_documents: Some(context.open_documents),
            focused_document_id: context.focused_document_id,
            selection,
            received_at: None,
        };
        state.next_event += 1;
        let event = Event {
            id: state.next_event,
            kind: CHAT_MESSAGE_EVENT,
            data: json!({
                "eventId": state.next_event,
                "type": CHAT_MESSAGE_EVENT,
                "message": message,
            })
            .to_string()
            .into(),
            message: Some(number),
        };
        state.push(Record {
            number,
            message: message.clone(),
            event: Some(event.clone()),
        });
        let changed = state.broadcast(event);
        drop(state);
        self.notify(ChatNotice::Added(message.clone()));
        if let Some(count) = changed {
            self.notify(ChatNotice::Connections(count));
        }
        message
    }

    /// ほかの領域のイベント（`comment.added` など。`docs/spec/chat.md` の「イベントの流れ」の種類の表）を出す。
    /// `data` は振ったイベントの番号から `data` の JSON を作る。覚えているイベントに入れて `Last-Event-ID` での
    /// 送り直しに使うが、`Last-Event-ID` なしでつないだときには送らない（チャットの「受け取り」は当てない）。
    pub fn publish(&self, kind: &'static str, data: impl FnOnce(u64) -> Value) {
        let mut state = self.lock();
        state.next_event += 1;
        let id = state.next_event;
        let event = Event {
            id,
            kind,
            data: data(id).to_string().into(),
            message: None,
        };
        let changed = state.broadcast(event);
        drop(state);
        if let Some(count) = changed {
            self.notify(ChatNotice::Connections(count));
        }
    }

    /// エージェント `name` が `text` を書いた。文を整えて履歴に入れる（イベントの流れには出さない）。
    pub fn post_agent(&self, text: &str, name: &str) -> Result<ChatMessage, TextError> {
        let text = normalize_text(text)?;
        let sent_at = self.now();
        let mut state = self.lock();
        state.next_message += 1;
        let number = state.next_message;
        let message = ChatMessage {
            message_id: format!("{MESSAGE_ID_PREFIX}{number}"),
            author: Author::Agent {
                name: name.to_owned(),
            },
            text,
            sent_at,
            open_documents: None,
            focused_document_id: None,
            selection: None,
            received_at: None,
        };
        state.push(Record {
            number,
            message: message.clone(),
            event: None,
        });
        drop(state);
        self.notify(ChatNotice::Added(message.clone()));
        Ok(message)
    }

    /// `read_chat_messages`。`include_received` が偽なら、まだ受け取り済みでない人のメッセージを古い順に最大 100 件、
    /// 真なら履歴の最新の 100 件を古い順に返す。返した中のまだ受け取り済みでない人のメッセージを受け取り済みにする。
    pub fn read(&self, include_received: bool) -> ReadMessages {
        let received_at = self.now();
        let mut state = self.lock();
        let candidates: Vec<usize> = if include_received {
            (0..state.history.len()).collect()
        } else {
            (0..state.history.len())
                .filter(|&i| state.history[i].message.is_unreceived_human())
                .collect()
        };
        let has_more = candidates.len() > MAX_READ;
        let chosen: &[usize] = if include_received {
            &candidates[candidates.len().saturating_sub(MAX_READ)..]
        } else {
            &candidates[..candidates.len().min(MAX_READ)]
        };
        let mut received = Vec::new();
        let messages = chosen
            .iter()
            .map(|&i| {
                let message = &mut state.history[i].message;
                if message.is_unreceived_human() {
                    message.received_at = Some(received_at.clone());
                    received.push(message.message_id.clone());
                }
                message.clone()
            })
            .collect();
        drop(state);
        for message_id in received {
            self.notify(ChatNotice::Received {
                message_id,
                received_at: received_at.clone(),
            });
        }
        ReadMessages { messages, has_more }
    }

    /// イベントの流れに接続を足す。`last_event_id` がなければまだ受け取り済みでない人のメッセージの
    /// `chat.message` を、あればそれより大きい番号の覚えているイベントを、送り直すものとして返す。
    /// 接続は `parent` が取り消されたとき・[`Chat::disconnect_all`]・詰まったときに取り消される。
    pub fn connect(
        &self,
        last_event_id: Option<u64>,
        parent: &CancellationToken,
    ) -> Result<Subscription, TooManyConnections> {
        let mut state = self.lock();
        if state.connections.len() >= MAX_CONNECTIONS {
            return Err(TooManyConnections);
        }
        let replay: VecDeque<Event> = match last_event_id {
            Some(last) => state
                .events
                .iter()
                .filter(|e| e.id > last)
                .cloned()
                .collect(),
            None => state
                .history
                .iter()
                .filter(|r| r.message.is_unreceived_human())
                .filter_map(|r| r.event.clone())
                .collect(),
        };
        let (sender, receiver) = mpsc::channel(MAX_PENDING_EVENTS);
        let cancel = parent.child_token();
        state.next_connection += 1;
        let id = state.next_connection;
        state.connections.push(Connection {
            id,
            sender,
            cancel: cancel.clone(),
        });
        let count = state.connections.len();
        drop(state);
        self.notify(ChatNotice::Connections(count));
        Ok(Subscription {
            chat: self.clone(),
            id,
            replay,
            receiver,
            cancel,
        })
    }

    /// イベントの流れのすべての接続を切る（トークンを作り直したとき）。
    pub fn disconnect_all(&self) {
        let mut state = self.lock();
        let had = !state.connections.is_empty();
        for connection in state.connections.drain(..) {
            connection.cancel.cancel();
        }
        drop(state);
        if had {
            self.notify(ChatNotice::Connections(0));
        }
    }

    /// イベントの流れの今の接続の数。
    pub fn connection_count(&self) -> usize {
        self.lock().connections.len()
    }

    /// `event` を接続に書いた。人のメッセージのイベントなら、まだならそのメッセージを受け取り済みにする。
    pub fn delivered(&self, event: &Event) {
        let Some(number) = event.message else {
            return;
        };
        let received_at = self.now();
        let mut state = self.lock();
        let Some(record) = state.record_mut(number) else {
            return;
        };
        if !record.message.is_unreceived_human() {
            return;
        }
        record.message.received_at = Some(received_at.clone());
        let message_id = record.message.message_id.clone();
        drop(state);
        self.notify(ChatNotice::Received {
            message_id,
            received_at,
        });
    }

    fn remove_connection(&self, id: u64) {
        let mut state = self.lock();
        let before = state.connections.len();
        state.connections.retain(|c| c.id != id);
        let after = state.connections.len();
        drop(state);
        if after != before {
            self.notify(ChatNotice::Connections(after));
        }
    }
}

/// イベントの流れの 1 つの接続。捨てると接続の一覧から外れる。
#[derive(Debug)]
pub struct Subscription {
    chat: Chat,
    id: u64,
    replay: VecDeque<Event>,
    receiver: mpsc::Receiver<Event>,
    cancel: CancellationToken,
}

impl Subscription {
    /// 次に送るイベント。送り直すものを先に返し、そのあとは新しいイベントを待つ。接続が取り消された・
    /// 切られたら `None`。
    pub async fn next(&mut self) -> Option<Event> {
        if self.cancel.is_cancelled() {
            return None;
        }
        if let Some(event) = self.replay.pop_front() {
            return Some(event);
        }
        tokio::select! {
            biased;
            () = self.cancel.cancelled() => None,
            event = self.receiver.recv() => event,
        }
    }

    /// 接続が取り消されたら終わる。
    pub fn cancellation(&self) -> &CancellationToken {
        &self.cancel
    }

    /// 接続を足したチャット。
    pub fn chat(&self) -> &Chat {
        &self.chat
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.chat.remove_connection(self.id);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::clock::ManualClock;

    fn chat() -> (Chat, ManualClock) {
        let clock = ManualClock::at("2026-11-29T10:15:30+09:00");
        (Chat::new(Arc::new(clock.clone())), clock)
    }

    fn send(chat: &Chat, text: &str) -> ChatMessage {
        chat.send_human(text, ChatContext::default()).unwrap()
    }

    #[test]
    fn normalize_text_converts_crlf_and_trims() {
        assert_eq!(normalize_text("\r\n  直して\r\n").unwrap(), "直して");
        assert_eq!(normalize_text("一\r\n二").unwrap(), "一\n二");
        assert_eq!(normalize_text("\t a b \n").unwrap(), "a b");
        assert_eq!(normalize_text("  \n "), Err(TextError::Empty));
        assert_eq!(normalize_text(""), Err(TextError::Empty));
        assert_eq!(
            normalize_text(&"あ".repeat(10000)).unwrap().chars().count(),
            10000
        );
        assert_eq!(
            normalize_text(&format!(" {} ", "あ".repeat(10001))),
            Err(TextError::TooLong(10001))
        );
    }

    #[test]
    fn text_errors_have_the_spec_wording() {
        assert_eq!(
            TextError::Empty.to_string(),
            "text は空でない文字列で指定してください。"
        );
        assert_eq!(
            TextError::TooLong(10001).to_string(),
            "text は 10000 文字までにしてください（10001 文字）。"
        );
    }

    #[test]
    fn messages_are_numbered_across_humans_and_agents() {
        let (chat, _) = chat();
        assert_eq!(send(&chat, "a").message_id, "msg-1");
        assert_eq!(chat.post_agent("b", "x").unwrap().message_id, "msg-2");
        assert_eq!(send(&chat, "c").message_id, "msg-3");
        assert!(chat.post_agent(" ", "x").is_err());
        assert_eq!(send(&chat, "d").message_id, "msg-4");
    }

    #[test]
    fn read_marks_received_once_with_the_time_of_reading() {
        let (chat, clock) = chat();
        let sent = send(&chat, "見て");
        assert_eq!(sent.sent_at, "2026-11-29T10:15:30+09:00");
        clock.set_rfc3339("2026-11-29T10:16:00+09:00");

        let read = chat.read(false);
        assert_eq!(read.messages.len(), 1);
        assert_eq!(
            read.messages[0].received_at.as_deref(),
            Some("2026-11-29T10:16:00+09:00")
        );
        assert!(!read.has_more);
        assert!(chat.read(false).messages.is_empty());

        clock.advance(Duration::from_secs(60));
        let again = chat.read(true);
        assert_eq!(
            again.messages[0].received_at.as_deref(),
            Some("2026-11-29T10:16:00+09:00")
        );
    }

    #[test]
    fn read_returns_the_oldest_unreceived_hundred() {
        let (chat, _) = chat();
        for i in 1..=101 {
            send(&chat, &i.to_string());
        }
        let first = chat.read(false);
        assert_eq!(first.messages.len(), 100);
        assert_eq!(first.messages[0].text, "1");
        assert!(first.has_more);
        let second = chat.read(false);
        assert_eq!(second.messages.len(), 1);
        assert_eq!(second.messages[0].text, "101");
        assert!(!second.has_more);
    }

    #[test]
    fn read_including_received_returns_the_latest_hundred_of_both() {
        let (chat, _) = chat();
        for i in 1..=100 {
            send(&chat, &i.to_string());
        }
        chat.post_agent("返事", "claude-code").unwrap();
        let read = chat.read(true);
        assert!(read.has_more);
        assert_eq!(read.messages.len(), 100);
        assert_eq!(read.messages[0].text, "2");
        let last = read.messages.last().unwrap();
        assert_eq!(
            last.author,
            Author::Agent {
                name: "claude-code".to_owned()
            }
        );
        assert_eq!(last.received_at, None);
        // 返した人のメッセージは受け取り済みになり、返さなかった 1 件だけが残る。
        let rest = chat.read(false);
        assert_eq!(rest.messages.len(), 1);
        assert_eq!(rest.messages[0].text, "1");
    }

    #[test]
    fn history_keeps_the_latest_thousand() {
        let (chat, _) = chat();
        for i in 1..=1001 {
            chat.post_agent(&i.to_string(), "x").unwrap();
        }
        let messages = chat.messages();
        assert_eq!(messages.len(), MAX_HISTORY);
        assert_eq!(messages[0].text, "2");
    }

    #[tokio::test]
    async fn connecting_without_last_event_id_replays_unreceived_messages() {
        let (chat, _) = chat();
        send(&chat, "1");
        send(&chat, "2");
        chat.read(false);
        send(&chat, "3");
        let root = CancellationToken::new();
        let mut subscription = chat.connect(None, &root).unwrap();
        let event = subscription.next().await.unwrap();
        assert_eq!(event.id, 3);
        assert!(event.data.contains("\"text\":\"3\""));
        assert!(!event.data.contains('\n'));
        chat.delivered(&event);
        assert!(chat.read(false).messages.is_empty());

        send(&chat, "4");
        assert_eq!(subscription.next().await.unwrap().id, 4);
    }

    #[tokio::test]
    async fn connecting_with_last_event_id_replays_later_events() {
        let (chat, _) = chat();
        for i in 1..=3 {
            send(&chat, &i.to_string());
        }
        let root = CancellationToken::new();
        let mut subscription = chat.connect(Some(1), &root).unwrap();
        assert_eq!(subscription.next().await.unwrap().id, 2);
        assert_eq!(subscription.next().await.unwrap().id, 3);
        send(&chat, "4");
        assert_eq!(subscription.next().await.unwrap().id, 4);
    }

    #[tokio::test]
    async fn connections_are_limited_and_removed_when_dropped() {
        let (chat, _) = chat();
        let root = CancellationToken::new();
        let subscriptions: Vec<_> = (0..MAX_CONNECTIONS)
            .map(|_| chat.connect(None, &root).unwrap())
            .collect();
        assert_eq!(chat.connection_count(), 16);
        assert_eq!(chat.connect(None, &root).unwrap_err(), TooManyConnections);
        drop(subscriptions);
        assert_eq!(chat.connection_count(), 0);
        assert!(chat.connect(None, &root).is_ok());
    }

    #[tokio::test]
    async fn a_connection_more_than_a_thousand_events_behind_is_cut() {
        let (chat, _) = chat();
        let root = CancellationToken::new();
        let mut subscription = chat.connect(None, &root).unwrap();
        for i in 0..MAX_PENDING_EVENTS {
            send(&chat, &i.to_string());
        }
        assert_eq!(chat.connection_count(), 1);
        send(&chat, "over");
        assert_eq!(chat.connection_count(), 0);
        assert!(subscription.next().await.is_none());
    }

    #[tokio::test]
    async fn disconnect_all_and_parent_cancellation_end_connections() {
        let (chat, _) = chat();
        let root = CancellationToken::new();
        let mut a = chat.connect(None, &root).unwrap();
        chat.disconnect_all();
        assert!(a.next().await.is_none());
        assert_eq!(chat.connection_count(), 0);

        let mut b = chat.connect(None, &root).unwrap();
        root.cancel();
        assert!(b.next().await.is_none());
    }

    #[tokio::test]
    async fn notices_tell_added_received_and_connections() {
        let (chat, _) = chat();
        let mut notices = chat.subscribe();
        let sent = send(&chat, "a");
        assert_eq!(
            notices.recv().await.unwrap(),
            ChatNotice::Added(sent.clone())
        );
        chat.read(false);
        assert_eq!(
            notices.recv().await.unwrap(),
            ChatNotice::Received {
                message_id: sent.message_id,
                received_at: "2026-11-29T10:15:30+09:00".to_owned()
            }
        );
        let root = CancellationToken::new();
        let subscription = chat.connect(None, &root).unwrap();
        assert_eq!(notices.recv().await.unwrap(), ChatNotice::Connections(1));
        drop(subscription);
        assert_eq!(notices.recv().await.unwrap(), ChatNotice::Connections(0));
    }

    #[tokio::test]
    async fn published_events_are_replayed_only_after_last_event_id() {
        let (chat, _) = chat();
        let root = CancellationToken::new();
        let mut live = chat.connect(None, &root).unwrap();
        chat.publish(
            "comment.added",
            |id| json!({"eventId": id, "type": "comment.added"}),
        );
        let event = live.next().await.unwrap();
        assert_eq!(event.id, 1);
        assert_eq!(event.kind, "comment.added");
        assert_eq!(&*event.data, r#"{"eventId":1,"type":"comment.added"}"#);
        chat.delivered(&event);
        drop(live);

        // Last-Event-ID なしでは送り直さない。
        let mut fresh = chat.connect(None, &root).unwrap();
        send(&chat, "後");
        assert_eq!(fresh.next().await.unwrap().kind, CHAT_MESSAGE_EVENT);
        drop(fresh);
        // Last-Event-ID があれば送り直す。
        let mut again = chat.connect(Some(0), &root).unwrap();
        assert_eq!(again.next().await.unwrap().id, 1);
        assert_eq!(again.next().await.unwrap().id, 2);
    }

    #[test]
    fn agent_messages_are_not_events_and_have_null_context() {
        let (chat, _) = chat();
        let message = chat.post_agent("直しました", "claude-code").unwrap();
        assert_eq!(message.open_documents, None);
        assert_eq!(message.focused_document_id, None);
        let value = serde_json::to_value(&message).unwrap();
        assert_eq!(
            value["author"],
            json!({"kind": "agent", "name": "claude-code"})
        );
        assert!(value["openDocuments"].is_null());
        assert!(value["selection"].is_null());
        assert!(value["receivedAt"].is_null());
        assert!(chat.lock().events.is_empty());
    }

    fn focused_on(document_id: &str) -> ChatContext {
        ChatContext {
            open_documents: Vec::new(),
            focused_document_id: Some(document_id.to_owned()),
        }
    }

    fn selection(start: (usize, usize), end: (usize, usize), text: &str) -> ChatSelection {
        ChatSelection {
            start_line: start.0,
            start_column: start.1,
            end_line: end.0,
            end_column: end.1,
            text: Some(text.to_owned()),
        }
    }

    #[tokio::test]
    async fn notify_human_sends_an_empty_text_with_the_selection_as_a_chat_message_event() {
        let (chat, _) = chat();
        let root = CancellationToken::new();
        let mut subscription = chat.connect(None, &root).unwrap();
        let chosen = selection((2, 1), (2, 4), "古い文");
        let message = chat
            .notify_human("doc-1", Some(chosen.clone()), focused_on("doc-1"))
            .unwrap();
        assert_eq!(message.text, "");
        assert_eq!(message.author, Author::Human);
        assert_eq!(message.focused_document_id.as_deref(), Some("doc-1"));
        assert_eq!(message.selection, Some(chosen));
        let value = serde_json::to_value(&message).unwrap();
        assert_eq!(
            value["selection"],
            json!({"startLine": 2, "startColumn": 1, "endLine": 2, "endColumn": 4, "text": "古い文"})
        );
        let event = subscription.next().await.unwrap();
        let data: Value = serde_json::from_str(&event.data).unwrap();
        assert_eq!(data["message"]["text"], "");
        assert_eq!(data["message"]["selection"], value["selection"]);
        // 受け取り（read_chat_messages）はほかの人のメッセージと同じ。
        let read = chat.read(false).messages;
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].message_id, message.message_id);
        assert_eq!(read[0].selection, message.selection);
    }

    #[test]
    fn notify_human_without_a_selection_has_null_selection() {
        let (chat, _) = chat();
        let message = chat
            .notify_human("doc-1", None, focused_on("doc-1"))
            .unwrap();
        assert_eq!(message.selection, None);
        assert!(
            serde_json::to_value(&message).unwrap()["selection"].is_null(),
            "selection は null で出す"
        );
        // チャットの欄から送ったメッセージも null。
        assert_eq!(send(&chat, "見て").selection, None);
    }

    #[test]
    fn notify_human_drops_the_text_of_a_selection_over_ten_thousand_chars() {
        let (chat, _) = chat();
        let exact = selection((1, 1), (1, 10001), &"あ".repeat(10000));
        let kept = chat
            .notify_human("doc-1", Some(exact.clone()), focused_on("doc-1"))
            .unwrap();
        assert_eq!(kept.selection, Some(exact));
        let over = selection((1, 1), (1, 10002), &"あ".repeat(10001));
        let dropped = chat
            .notify_human("doc-1", Some(over), focused_on("doc-1"))
            .unwrap();
        assert_eq!(
            dropped.selection,
            Some(ChatSelection {
                start_line: 1,
                start_column: 1,
                end_line: 1,
                end_column: 10002,
                text: None,
            })
        );
    }

    #[test]
    fn notify_human_rejects_a_closed_document_and_a_wrong_selection_without_history() {
        let (chat, _) = chat();
        assert_eq!(
            chat.notify_human("doc-2", None, focused_on("doc-1")),
            Err(NotifyError::NotOpen)
        );
        assert_eq!(
            chat.notify_human("doc-1", None, ChatContext::default()),
            Err(NotifyError::NotOpen)
        );
        for wrong in [
            selection((2, 1), (2, 1), ""),
            selection((3, 1), (2, 4), "x"),
            selection((0, 1), (1, 2), "x"),
            selection((1, 0), (1, 2), "x"),
        ] {
            assert_eq!(
                chat.notify_human("doc-1", Some(wrong), focused_on("doc-1")),
                Err(NotifyError::InvalidSelection)
            );
        }
        assert!(chat.messages().is_empty());
        assert!(chat.lock().events.is_empty());
        assert_eq!(NotifyError::NotOpen.to_string(), "文書が開いていません。");
        assert_eq!(
            NotifyError::InvalidSelection.to_string(),
            "選んでいる範囲の位置が正しくありません。"
        );
    }

    #[test]
    fn focused_document_is_the_selected_tab_of_the_last_focused_window() {
        let mut tabs = Tabs::new();
        assert_eq!(focused_document(&tabs), None);
        tabs.place("doc-1");
        tabs.place("doc-2");
        assert_eq!(focused_document(&tabs).as_deref(), Some("doc-2"));
        tabs.select("doc-1");
        assert_eq!(focused_document(&tabs).as_deref(), Some("doc-1"));
    }
}
