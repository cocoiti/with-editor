//! コメントのスレッド（`docs/spec/comments.md`）: 本文の範囲に付けるコメントの並びと返信・解決・寿命・イベント。
//!
//! スレッドは文書ごとに [`CommentStore`]（[`crate::document::DocumentState`] の隣）に持ち、本文（`Y.Text`）には
//! 入れない。範囲は yrs の `StickyIndex` で持ち、人・エージェント・アプリの外の変更・取り消しのどれにも追従させる
//! （始まりは `Assoc::After`、終わりは `Assoc::Before`。エージェントの編集の記録と同じ付け方）。範囲の文字が
//! すべて消えたことは本文の変更の知らせ（[`CommentStore::observe`]）の中で確かめて覚え、戻さない。
//!
//! 保存はメモリだけ。保持は [`CommentStore`] の後ろに置き、スレッドは serde で直列化できる形（[`StoredThread`]。
//! 範囲は `StickyIndex` に加えて付けたときの文字と行を持つ）にして、後で保存先を差し替えられるようにする
//! （`docs/adr/2026-11-29-comments-in-memory-sticky-range.md`）。
//!
//! 操作の入口は [`Comments`]。番号（`thread-{番号}`・`comment-{番号}`）はアプリを起動してから文書をまたいで振る。
//! 操作は文書のロックの中で行うので、本文の変更と同じ順序で 1 つずつ扱う。人の操作（`*_human`）だけを
//! イベントの流れ（[`Chat::publish`]）に出す。
//!
//! 文書のウィンドウ（`docs/spec/comments.md` の「画面」）には、スレッドを [`ThreadPayload`]（範囲の始まり・終わりを
//! Yjs の `RelativePosition` の符号化にしたもの）で送り、画面からは選んだ範囲を同じ符号化で受け取る
//! （[`Comments::add_human_at`]。`docs/adr/2026-11-29-comment-ranges-as-relative-positions.md`）。

use std::{
    fmt,
    ops::Range,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::broadcast;
use yrs::{
    Assoc, GetString, IndexedSequence, Observable, ReadTxn, StickyIndex, TextRef, Transact,
    updates::{decoder::Decode, encoder::Encode},
};

use crate::{
    agent_edits::base64,
    chat::{Author, Chat},
    clock::rfc3339,
    document::{CONTENT, Document, DocumentState, Registry},
    edit::{self, EditError},
    lines,
};

/// 1 つの文書のスレッドの最大の数（解決済みを含む）。
pub const MAX_THREADS: usize = 500;

/// 1 つのスレッドのコメントの最大の数（最初のコメントを含む）。
pub const MAX_COMMENTS: usize = 200;

/// コメントの文の最大の長さ（Unicode のコードポイント）。
pub const MAX_TEXT_CHARS: usize = 5000;

/// スレッドの ID の頭（ID は `thread-{番号}`）。
pub const THREAD_ID_PREFIX: &str = "thread-";

/// コメントの ID の頭（ID は `comment-{番号}`）。
pub const COMMENT_ID_PREFIX: &str = "comment-";

/// 人がスレッドを作ったイベントの種類。
pub const COMMENT_ADDED_EVENT: &str = "comment.added";
/// 人が返信したイベントの種類。
pub const COMMENT_REPLIED_EVENT: &str = "comment.replied";
/// 人が解決したイベントの種類。
pub const COMMENT_RESOLVED_EVENT: &str = "comment.resolved";
/// 人が「再び開く」で開き直したイベントの種類。
pub const COMMENT_REOPENED_EVENT: &str = "comment.reopened";

/// 変更の知らせを受け取るときの名前。
const OBSERVER: &str = "comments";

/// スレッドの状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ThreadState {
    /// 解決済みでない。
    Open,
    /// 解決済み。
    Resolved,
}

/// スレッドの 1 件の発言。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    /// コメントの ID（`comment-{番号}`）。
    pub comment_id: String,
    /// 書いた人。人なら `{"kind": "human"}`、エージェントなら `{"kind": "agent", "name"}`。
    pub author: Author,
    /// コメントの文（CRLF を LF にし、前後の空白を除いたもの）。
    pub text: String,
    /// 書いた時刻（RFC 3339、時差付き・秒まで）。
    pub created_at: String,
}

/// スレッドを付けたときの範囲。`start`・`end` は本文の変更に追従し、`quoted_text`・`start_line`・`end_line` は
/// 付けたときの値のまま（後で保存先を広げたときに、範囲を付け直す手がかりにする）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Anchor {
    /// 範囲の始まり（最初の文字に付く）。
    pub start: StickyIndex,
    /// 範囲の終わり（最後の文字に付く）。
    pub end: StickyIndex,
    /// 付けたときの範囲の文字。
    pub quoted_text: String,
    /// 付けたときの範囲の最初の文字の行。
    pub start_line: usize,
    /// 付けたときの範囲の最後の文字の行。
    pub end_line: usize,
}

/// 保持する 1 つのスレッド（文書の ID・パスは持たず、文書から読む）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredThread {
    /// スレッドの ID（`thread-{番号}`）。
    pub thread_id: String,
    pub anchor: Anchor,
    pub state: ThreadState,
    /// 範囲の文字がすべて消えたか。一度 `true` になったら戻さない。
    pub range_deleted: bool,
    /// 古い順。1 件以上。
    pub comments: Vec<Comment>,
    /// 作った時刻（最初のコメントの時刻）。
    pub created_at: String,
    /// 解決した時刻。解決済みでなければ `None`。
    pub resolved_at: Option<String>,
}

/// スレッドの今の形（`list_comments`・イベントの `thread`。`docs/spec/comments.md` の「スレッド」）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    /// スレッドの ID（`thread-{番号}`）。`reply_comment`・`resolve_comment` に渡す。
    pub thread_id: String,
    /// スレッドの付いた文書の ID（`doc-{番号}`）。
    pub document_id: String,
    /// 文書の今のパス。
    pub path: String,
    /// `open` か `resolved`。
    pub state: ThreadState,
    /// 範囲の文字がすべて消えたか。
    pub range_deleted: bool,
    /// 今の範囲の最初の文字の行（1 から）。範囲がなくなったら、なくなった位置の行。
    pub start_line: usize,
    /// 今の範囲の最後の文字の行（範囲が改行で終わるときは、その改行を除いた最後の文字の行）。
    pub end_line: usize,
    /// スレッドを作ったときの範囲の文字。
    pub quoted_text: String,
    /// 今の範囲の文字。範囲がなくなったら空。
    pub current_text: String,
    /// コメント。古い順。
    pub comments: Vec<Comment>,
    /// 作った時刻（RFC 3339、時差付き・秒まで）。
    pub created_at: String,
    /// 解決した時刻（RFC 3339）。解決済みでなければ null。
    pub resolved_at: Option<String>,
}

/// 文書のウィンドウ（画面）に送るスレッド: [`Thread`] に、今の範囲の始まり・終わりを足したもの。始まり・終わりは
/// `StickyIndex` を Yjs の `RelativePosition` と同じ形（`encode_v1`）で符号化して base64 にしたもので、画面は
/// 自分の `Y.Doc` で位置に直し、本文の変更に合わせて強調を動かす（エージェントの編集の記録と同じ形）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadPayload {
    #[serde(flatten)]
    pub thread: Thread,
    /// 範囲の始まり（最初の文字に付く）。
    pub start: String,
    /// 範囲の終わり（最後の文字に付く）。
    pub end: String,
}

/// スレッドの操作のエラー。どれも何も変えない。文は MCP のツールのエラーと人の操作で同じ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentError {
    /// コメントの文がない・文字列でない・規則に合わない。
    Text,
    /// 人の操作で空の範囲を指した。
    EmptyRange,
    /// 人の操作で本文の外の範囲を指した。
    RangeOutside,
    /// `anchorText` が一致しない・1 か所に決まらない。
    Anchor(EditError),
    /// `threadId` のスレッドがない（閉じた文書のスレッドを含む）。
    ThreadNotFound(String),
    /// 文書のスレッドが上限に達している。
    TooManyThreads,
    /// スレッドのコメントが上限に達している。
    TooManyComments,
}

impl fmt::Display for CommentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text => write!(
                f,
                "INVALID_ARGUMENT: text は空でない {MAX_TEXT_CHARS} 文字までの文字列で指定してください。"
            ),
            Self::EmptyRange => {
                f.write_str("INVALID_ARGUMENT: コメントを付ける範囲を 1 文字以上選んでください。")
            }
            Self::RangeOutside => {
                f.write_str("INVALID_ARGUMENT: コメントを付ける範囲が本文の外にあります。")
            }
            Self::Anchor(error) => f.write_str(&crate::mcp::edit_error(error.clone(), "")),
            Self::ThreadNotFound(id) => write!(
                f,
                "THREAD_NOT_FOUND: {id} はありません。list_comments で今のスレッドを確かめてください。"
            ),
            Self::TooManyThreads => write!(
                f,
                "INVALID_ARGUMENT: この文書のスレッドは {MAX_THREADS} 個までです。"
            ),
            Self::TooManyComments => write!(
                f,
                "INVALID_ARGUMENT: このスレッドのコメントは {MAX_COMMENTS} 個までです。"
            ),
        }
    }
}

impl std::error::Error for CommentError {}

/// コメントの文を整える: CRLF を LF にし、前後の空白（スペース・タブ・改行）を除く。除いたあとが 1〜5000 文字で
/// なければエラー。
pub fn normalize_text(text: &str) -> Result<String, CommentError> {
    let text = text.replace("\r\n", "\n");
    let trimmed = text.trim_matches([' ', '\t', '\n', '\r']);
    let chars = trimmed.chars().count();
    if chars == 0 || chars > MAX_TEXT_CHARS {
        Err(CommentError::Text)
    } else {
        Ok(trimmed.to_owned())
    }
}

/// 1 つの文書のスレッド（作った順）。`clone` しても同じものを指す（正本の変更の知らせの中から書くため）。
///
/// 今はメモリだけに持つ。後で保存先を広げるときは、[`CommentStore::threads`] で直列化できる形を取り出し、
/// [`CommentStore::restore`] で戻す。
#[derive(Debug, Clone, Default)]
pub struct CommentStore(Arc<Mutex<Vec<StoredThread>>>);

impl CommentStore {
    fn lock(&self) -> MutexGuard<'_, Vec<StoredThread>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `text` の変更の知らせを受け取り、範囲の文字がすべて消えたスレッドを `range_deleted` にする。変更の
    /// トランザクションごとに確かめるので、あとから同じ位置に文字が入っても、取り消しで文字が戻っても戻さない。
    pub fn observe(&self, text: &TextRef) {
        let store = self.clone();
        text.observe(OBSERVER, move |txn, _event| {
            // 範囲が空になるのは文字が消えたときだけ。挿入だけのトランザクション（ふつうの入力）では、
            // スレッドごとに位置を辿り直さない（ロックを持ったまま打鍵ごとに走るため）。
            if txn.delete_set().is_empty() {
                return;
            }
            for thread in store.lock().iter_mut().filter(|t| !t.range_deleted) {
                if current_range(&thread.anchor, txn).is_none() {
                    thread.range_deleted = true;
                }
            }
        });
    }

    /// スレッドの数（解決済みを含む）。
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// スレッドがないか。
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// 保持しているスレッドの写し（作った順）。直列化して残すときに使う。
    pub fn threads(&self) -> Vec<StoredThread> {
        self.lock().clone()
    }

    /// `threads` を保持しているスレッドにする（残したものを読み戻すとき）。
    pub fn restore(&self, threads: Vec<StoredThread>) {
        *self.lock() = threads;
    }

    fn contains(&self, thread_id: &str) -> bool {
        self.lock().iter().any(|t| t.thread_id == thread_id)
    }
}

/// 範囲の今の位置（`Y.Text` の UTF-16 の位置）。範囲の文字がすべて消えた・辿れないときは `None`。
fn current_range<T: ReadTxn>(anchor: &Anchor, txn: &T) -> Option<Range<u32>> {
    let start = anchor.start.get_offset(txn)?.index;
    let end = anchor.end.get_offset(txn)?.index;
    (start < end).then_some(start..end)
}

/// 範囲がなくなった位置（始まりの今の位置）。辿れなければ文書の先頭。
fn collapsed_at<T: ReadTxn>(anchor: &Anchor, txn: &T) -> u32 {
    anchor
        .start
        .get_offset(txn)
        .map_or(0, |offset| offset.index)
}

/// `content` の UTF-16 の位置 `offsets` ごとの、バイトの位置。本文を 1 回だけ辿る。本文の外の位置は末尾にする。
fn byte_offsets(content: &str, offsets: &[u32]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..offsets.len()).collect();
    order.sort_by_key(|&i| offsets[i]);
    let mut result = vec![content.len(); offsets.len()];
    let mut chars = content.char_indices().peekable();
    let mut utf16 = 0u32;
    for i in order {
        while utf16 < offsets[i] {
            let Some((_, c)) = chars.next() else { break };
            utf16 += u32::try_from(c.len_utf16()).expect("1 文字の長さ");
        }
        result[i] = chars.peek().map_or(content.len(), |&(byte, _)| byte);
    }
    result
}

/// 本文 `content` のバイトの範囲 `range` の最初の文字と最後の文字の行（1 から）。範囲が改行で終わるときは、その
/// 改行を除いた最後の文字の行。空の範囲なら、その位置の行を両方に返す（`Edit::lines` と同じ数え方）。
fn lines_of(content: &str, range: Range<usize>) -> (usize, usize) {
    let line_count = lines::count(content);
    let start_line = (1 + content[..range.start].matches('\n').count()).min(line_count);
    let text = &content[range];
    let body = text.strip_suffix('\n').unwrap_or(text);
    let end_line = (start_line + body.matches('\n').count()).min(line_count);
    (start_line, end_line)
}

/// UTF-16 での長さ。
fn utf16_len(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).expect("文書の長さは u32 に収まる")
}

/// 文書 `document`（ロックは `state`）のスレッドのうち `include` に当たるものの今の形を、範囲の始まりの順
/// （同じなら作った順）、範囲がなくなったものは最後に作った順で返す。
fn views(
    document: &Document,
    state: &DocumentState,
    include: impl Fn(&StoredThread) -> bool,
) -> Vec<ThreadPayload> {
    let document_id = document.id().unwrap_or_default().to_owned();
    let path = document.path().display().to_string();
    let doc = state.doc();
    let text = doc.get_or_insert_text(CONTENT);
    let txn = doc.transact();
    let content = text.get_string(&txn);
    let mut threads = state.comments().lock();
    // 範囲（UTF-16）を先に決め、本文を 1 回だけ辿ってバイトの位置にする。
    let mut chosen: Vec<(usize, Range<u32>)> = Vec::new();
    for (index, thread) in threads.iter_mut().enumerate() {
        if !include(thread) {
            continue;
        }
        let range = if thread.range_deleted {
            None
        } else {
            current_range(&thread.anchor, &txn)
        };
        let range = match range {
            Some(range) => range,
            None => {
                thread.range_deleted = true;
                let at = collapsed_at(&thread.anchor, &txn);
                at..at
            }
        };
        chosen.push((index, range));
    }
    let flat: Vec<u32> = chosen.iter().flat_map(|(_, r)| [r.start, r.end]).collect();
    let bytes = byte_offsets(&content, &flat);
    let mut placed: Vec<(bool, u32, usize, ThreadPayload)> = chosen
        .iter()
        .enumerate()
        .map(|(i, (index, range))| {
            let thread = &threads[*index];
            let byte_range = bytes[2 * i]..bytes[2 * i + 1];
            let (start_line, end_line) = lines_of(&content, byte_range.clone());
            let current_text = if thread.range_deleted {
                String::new()
            } else {
                content[byte_range].to_owned()
            };
            let thread_view = Thread {
                thread_id: thread.thread_id.clone(),
                document_id: document_id.clone(),
                path: path.clone(),
                state: thread.state,
                range_deleted: thread.range_deleted,
                start_line,
                end_line,
                quoted_text: thread.anchor.quoted_text.clone(),
                current_text,
                comments: thread.comments.clone(),
                created_at: thread.created_at.clone(),
                resolved_at: thread.resolved_at.clone(),
            };
            let view = ThreadPayload {
                thread: thread_view,
                start: base64(&thread.anchor.start.encode_v1()),
                end: base64(&thread.anchor.end.encode_v1()),
            };
            (thread.range_deleted, range.start, *index, view)
        })
        .collect();
    placed.sort_by_key(|(deleted, start, index, _)| {
        if *deleted {
            (true, 0, *index)
        } else {
            (false, *start, *index)
        }
    });
    placed.into_iter().map(|(_, _, _, view)| view).collect()
}

/// 1 つのスレッドの今の形。
fn view(document: &Document, state: &DocumentState, thread_id: &str) -> ThreadPayload {
    views(document, state, |t| t.thread_id == thread_id)
        .pop()
        .expect("スレッドがある")
}

/// スレッドを作った・返信した結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    /// 操作のあとのスレッド。
    pub thread: Thread,
    /// 入れたコメントの ID。
    pub comment_id: String,
}

/// 画面に知らせること。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentNotice {
    /// スレッドが作られた・返信された・解決された・開き直された（人とエージェントのどちらの操作も）。
    Changed(ThreadPayload),
}

/// 操作した側。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Actor {
    Human,
    Agent(String),
}

impl Actor {
    fn author(&self) -> Author {
        match self {
            Self::Human => Author::Human,
            Self::Agent(name) => Author::Agent { name: name.clone() },
        }
    }
}

#[derive(Debug)]
struct Inner {
    registry: Registry,
    chat: Chat,
    next_thread: AtomicU64,
    next_comment: AtomicU64,
    notices: broadcast::Sender<CommentNotice>,
}

/// コメントのスレッドの操作の入口（MCP のツールと人の操作）。複製しても同じものを指す。
#[derive(Debug, Clone)]
pub struct Comments {
    inner: Arc<Inner>,
}

impl Comments {
    /// `registry` の文書のスレッドを扱う。時刻は `chat` の時計で決め、人の操作のイベントは `chat` のイベントの
    /// 流れに出す。
    pub fn new(registry: Registry, chat: Chat) -> Self {
        Self {
            inner: Arc::new(Inner {
                registry,
                chat,
                next_thread: AtomicU64::new(0),
                next_comment: AtomicU64::new(0),
                notices: broadcast::Sender::new(256),
            }),
        }
    }

    /// 画面に知らせることを受け取る。
    pub fn subscribe(&self) -> broadcast::Receiver<CommentNotice> {
        self.inner.notices.subscribe()
    }

    fn now(&self) -> String {
        rfc3339(&self.inner.chat.clock().now())
    }

    fn next_comment_id(&self) -> String {
        let number = self.inner.next_comment.fetch_add(1, Ordering::SeqCst) + 1;
        format!("{COMMENT_ID_PREFIX}{number}")
    }

    /// 操作のあとの知らせ。人の操作なら `kind` のイベントを出す。
    fn changed(
        &self,
        actor: &Actor,
        kind: &'static str,
        payload: &ThreadPayload,
        comment_id: Option<&str>,
    ) {
        let thread = &payload.thread;
        if *actor == Actor::Human {
            self.inner.chat.publish(kind, |event_id| {
                json!({
                    "eventId": event_id,
                    "type": kind,
                    "thread": thread,
                    "commentId": comment_id,
                })
            });
        }
        // 受け取る画面がないときは捨てる。
        let _ = self
            .inner
            .notices
            .send(CommentNotice::Changed(payload.clone()));
    }

    /// `document` のスレッド、`None` なら開いているすべての文書のスレッド（`list_comments`）。`include_resolved` が
    /// 偽なら解決済みでないものだけ。並びは文書の開いた順、文書の中は範囲の始まりの順（範囲がなくなったものは最後）。
    pub fn list(&self, document: Option<&Arc<Document>>, include_resolved: bool) -> Vec<Thread> {
        let documents = match document {
            Some(document) => vec![Arc::clone(document)],
            None => self.inner.registry.list(),
        };
        let include = |t: &StoredThread| include_resolved || t.state == ThreadState::Open;
        documents
            .iter()
            .flat_map(|document| {
                let state = document.lock();
                views(document, &state, include)
            })
            .map(|payload| payload.thread)
            .collect()
    }

    /// 文書 `document` のすべてのスレッド（解決済みを含む）を、画面に送る形で返す。並びは [`Comments::list`] と同じ。
    pub fn payloads(&self, document: &Arc<Document>) -> Vec<ThreadPayload> {
        let state = document.lock();
        views(document, &state, |_| true)
    }

    /// `thread_id` のスレッドを、画面に送る形で返す。ないときは [`CommentError::ThreadNotFound`]。
    pub fn payload(&self, thread_id: &str) -> Result<ThreadPayload, CommentError> {
        self.with_thread(thread_id, |document, state| {
            Ok(view(document, state, thread_id))
        })
    }

    /// エージェント `name` が `document` の本文で `anchor_text` にちょうど 1 か所一致した範囲に、`text` を最初の
    /// コメントとしてスレッドを作る（`add_comment`）。
    pub fn add_agent(
        &self,
        document: &Arc<Document>,
        anchor_text: &str,
        text: &str,
        name: &str,
    ) -> Result<Added, CommentError> {
        let text = normalize_text(text)?;
        let anchor_text = anchor_text.replace("\r\n", "\n");
        let state = document.lock();
        let content = state.content();
        let range = edit::find_unique(&content, &anchor_text, "anchorText")
            .map_err(CommentError::Anchor)?;
        let start = utf16_len(&content[..range.start]);
        let end = start + utf16_len(&content[range]);
        self.add(
            document,
            &state,
            start..end,
            text,
            &Actor::Agent(name.to_owned()),
        )
    }

    /// 人が `document` の本文の `range`（`Y.Text` の UTF-16 の位置）に、`text` を最初のコメントとしてスレッドを作る。
    /// `comment.added` を出す。
    pub fn add_human(
        &self,
        document: &Arc<Document>,
        range: Range<u32>,
        text: &str,
    ) -> Result<Added, CommentError> {
        let text = normalize_text(text)?;
        if range.start >= range.end {
            return Err(CommentError::EmptyRange);
        }
        let state = document.lock();
        self.add(document, &state, range, text, &Actor::Human)
    }

    /// 人が文書のウィンドウで選んだ範囲に、`text` を最初のコメントとしてスレッドを作る。範囲の始まり・終わりは、
    /// 画面の `Y.Doc` で作った Yjs の `RelativePosition` の符号化（`encodeRelativePosition`）。位置の番号ではなく
    /// 本文の文字に付いた参照で受け取るので、画面で選んでから本体に届くまでに本文が変わっても同じ文字の間に付く。
    /// 今の本文で辿れないときは [`CommentError::RangeOutside`]、範囲の文字がなくなっていれば
    /// [`CommentError::EmptyRange`]。`comment.added` を出す。
    pub fn add_human_at(
        &self,
        document: &Arc<Document>,
        start: &[u8],
        end: &[u8],
        text: &str,
    ) -> Result<Added, CommentError> {
        let text = normalize_text(text)?;
        let (Ok(start), Ok(end)) = (StickyIndex::decode_v1(start), StickyIndex::decode_v1(end))
        else {
            return Err(CommentError::RangeOutside);
        };
        let state = document.lock();
        let range = {
            let txn = state.doc().transact();
            match (start.get_offset(&txn), end.get_offset(&txn)) {
                (Some(start), Some(end)) => start.index..end.index,
                _ => return Err(CommentError::RangeOutside),
            }
        };
        if range.start >= range.end {
            return Err(CommentError::EmptyRange);
        }
        self.add(document, &state, range, text, &Actor::Human)
    }

    fn add(
        &self,
        document: &Arc<Document>,
        state: &DocumentState,
        range: Range<u32>,
        text: String,
        actor: &Actor,
    ) -> Result<Added, CommentError> {
        let doc = state.doc();
        let y_text = doc.get_or_insert_text(CONTENT);
        let txn = doc.transact();
        let content = y_text.get_string(&txn);
        if range.end > utf16_len(&content) {
            return Err(CommentError::RangeOutside);
        }
        if state.comments().len() >= MAX_THREADS {
            return Err(CommentError::TooManyThreads);
        }
        let (start, end) = match (
            y_text.sticky_index(&txn, range.start, Assoc::After),
            y_text.sticky_index(&txn, range.end, Assoc::Before),
        ) {
            (Some(start), Some(end)) => (start, end),
            _ => return Err(CommentError::RangeOutside),
        };
        drop(txn);
        let bytes = byte_offsets(&content, &[range.start, range.end]);
        let byte_range = bytes[0]..bytes[1];
        let (start_line, end_line) = lines_of(&content, byte_range.clone());
        let number = self.inner.next_thread.fetch_add(1, Ordering::SeqCst) + 1;
        let thread_id = format!("{THREAD_ID_PREFIX}{number}");
        let comment_id = self.next_comment_id();
        let created_at = self.now();
        state.comments().lock().push(StoredThread {
            thread_id: thread_id.clone(),
            anchor: Anchor {
                start,
                end,
                quoted_text: content[byte_range].to_owned(),
                start_line,
                end_line,
            },
            state: ThreadState::Open,
            range_deleted: false,
            comments: vec![Comment {
                comment_id: comment_id.clone(),
                author: actor.author(),
                text,
                created_at: created_at.clone(),
            }],
            created_at,
            resolved_at: None,
        });
        let payload = view(document, state, &thread_id);
        self.changed(actor, COMMENT_ADDED_EVENT, &payload, Some(&comment_id));
        Ok(Added {
            thread: payload.thread,
            comment_id,
        })
    }

    /// `thread_id` のスレッドの文書のロックを取って `f` を呼ぶ。ないときは [`CommentError::ThreadNotFound`]。
    fn with_thread<T>(
        &self,
        thread_id: &str,
        f: impl FnOnce(&Arc<Document>, &DocumentState) -> Result<T, CommentError>,
    ) -> Result<T, CommentError> {
        for document in self.inner.registry.list() {
            let state = document.lock();
            if state.comments().contains(thread_id) {
                return f(&document, &state);
            }
        }
        Err(CommentError::ThreadNotFound(thread_id.to_owned()))
    }

    /// エージェント `name` が `thread_id` のスレッドに `text` を返信する（`reply_comment`）。解決済みなら開き直す。
    pub fn reply_agent(
        &self,
        thread_id: &str,
        text: &str,
        name: &str,
    ) -> Result<Added, CommentError> {
        self.reply(thread_id, text, &Actor::Agent(name.to_owned()))
    }

    /// 人が `thread_id` のスレッドに `text` を返信する。解決済みなら開き直す。`comment.replied` を出す。
    pub fn reply_human(&self, thread_id: &str, text: &str) -> Result<Added, CommentError> {
        self.reply(thread_id, text, &Actor::Human)
    }

    fn reply(&self, thread_id: &str, text: &str, actor: &Actor) -> Result<Added, CommentError> {
        let text = normalize_text(text)?;
        self.with_thread(thread_id, |document, state| {
            let comment_id = {
                let mut threads = state.comments().lock();
                let thread = threads
                    .iter_mut()
                    .find(|t| t.thread_id == thread_id)
                    .expect("スレッドがある");
                if thread.comments.len() >= MAX_COMMENTS {
                    return Err(CommentError::TooManyComments);
                }
                let comment_id = self.next_comment_id();
                thread.comments.push(Comment {
                    comment_id: comment_id.clone(),
                    author: actor.author(),
                    text,
                    created_at: self.now(),
                });
                thread.state = ThreadState::Open;
                thread.resolved_at = None;
                comment_id
            };
            let payload = view(document, state, thread_id);
            self.changed(actor, COMMENT_REPLIED_EVENT, &payload, Some(&comment_id));
            Ok(Added {
                thread: payload.thread,
                comment_id,
            })
        })
    }

    /// エージェントが `thread_id` のスレッドを解決する（`resolve_comment`）。解決済みなら何も変えない。
    pub fn resolve_agent(&self, thread_id: &str, name: &str) -> Result<Thread, CommentError> {
        self.set_state(
            thread_id,
            ThreadState::Resolved,
            &Actor::Agent(name.to_owned()),
        )
    }

    /// 人が `thread_id` のスレッドを解決する。解決済みなら何も変えず、イベントも出さない。`comment.resolved` を出す。
    pub fn resolve_human(&self, thread_id: &str) -> Result<Thread, CommentError> {
        self.set_state(thread_id, ThreadState::Resolved, &Actor::Human)
    }

    /// 人が「再び開く」で `thread_id` のスレッドを開き直す。解決済みでなければ何も変えず、イベントも出さない。
    /// `comment.reopened` を出す。
    pub fn reopen_human(&self, thread_id: &str) -> Result<Thread, CommentError> {
        self.set_state(thread_id, ThreadState::Open, &Actor::Human)
    }

    fn set_state(
        &self,
        thread_id: &str,
        to: ThreadState,
        actor: &Actor,
    ) -> Result<Thread, CommentError> {
        self.with_thread(thread_id, |document, state| {
            let changed = {
                let mut threads = state.comments().lock();
                let thread = threads
                    .iter_mut()
                    .find(|t| t.thread_id == thread_id)
                    .expect("スレッドがある");
                let changed = thread.state != to;
                if changed {
                    thread.state = to;
                    thread.resolved_at = match to {
                        ThreadState::Resolved => Some(self.now()),
                        ThreadState::Open => None,
                    };
                }
                changed
            };
            let payload = view(document, state, thread_id);
            if changed {
                let kind = match to {
                    ThreadState::Resolved => COMMENT_RESOLVED_EVENT,
                    ThreadState::Open => COMMENT_REOPENED_EVENT,
                };
                self.changed(actor, kind, &payload, None);
            }
            Ok(payload.thread)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio_util::sync::CancellationToken;
    use yrs::{Text, updates::decoder::Decode};

    use super::*;
    use crate::{clock::ManualClock, document::EXTERNAL_ORIGIN};

    const START: &str = "2026-11-29T10:15:30+09:00";

    struct Fixture {
        _dir: tempfile::TempDir,
        registry: Registry,
        chat: Chat,
        clock: ManualClock,
        comments: Comments,
    }

    impl Fixture {
        fn new() -> Self {
            let clock = ManualClock::at(START);
            let chat = Chat::new(Arc::new(clock.clone()));
            let registry = Registry::new();
            Self {
                _dir: tempfile::tempdir().unwrap(),
                comments: Comments::new(registry.clone(), chat.clone()),
                registry,
                chat,
                clock,
            }
        }

        fn open(&self, name: &str, content: &str) -> Arc<Document> {
            let path = self._dir.path().join(name);
            std::fs::write(&path, content).unwrap();
            let (document, _) = self.registry.open(&path).unwrap();
            document.set_id(&format!("doc-{}", self.registry.list().len()));
            document
        }
    }

    /// 人間の編集の代わりに、出どころなしのトランザクションで本文を変える。
    fn edit(document: &Document, f: impl FnOnce(&TextRef, &mut yrs::TransactionMut<'_>)) {
        let state = document.lock();
        let text = state.doc().get_or_insert_text(CONTENT);
        let mut txn = state.doc().transact_mut();
        f(&text, &mut txn);
    }

    fn only(comments: &Comments, document: &Arc<Document>) -> Thread {
        let mut threads = comments.list(Some(document), true);
        assert_eq!(threads.len(), 1);
        threads.pop().unwrap()
    }

    #[test]
    fn normalize_text_trims_and_limits_to_5000_chars() {
        assert_eq!(normalize_text("\r\n  直して\r\n").unwrap(), "直して");
        assert_eq!(normalize_text("一\r\n二").unwrap(), "一\n二");
        assert_eq!(normalize_text("  \n "), Err(CommentError::Text));
        assert_eq!(
            normalize_text(&"あ".repeat(5000)).unwrap().chars().count(),
            5000
        );
        assert_eq!(normalize_text(&"あ".repeat(5001)), Err(CommentError::Text));
    }

    #[test]
    fn errors_have_the_spec_wording() {
        assert_eq!(
            CommentError::Text.to_string(),
            "INVALID_ARGUMENT: text は空でない 5000 文字までの文字列で指定してください。"
        );
        assert_eq!(
            CommentError::EmptyRange.to_string(),
            "INVALID_ARGUMENT: コメントを付ける範囲を 1 文字以上選んでください。"
        );
        assert_eq!(
            CommentError::ThreadNotFound("thread-9".into()).to_string(),
            "THREAD_NOT_FOUND: thread-9 はありません。list_comments で今のスレッドを確かめてください。"
        );
        assert_eq!(
            CommentError::TooManyThreads.to_string(),
            "INVALID_ARGUMENT: この文書のスレッドは 500 個までです。"
        );
        assert_eq!(
            CommentError::TooManyComments.to_string(),
            "INVALID_ARGUMENT: このスレッドのコメントは 200 個までです。"
        );
        assert!(
            CommentError::Anchor(EditError::NotFound {
                input: "anchorText"
            })
            .to_string()
            .starts_with("NOT_FOUND: anchorText に一致する箇所がありません。")
        );
        assert!(
            CommentError::Anchor(EditError::Ambiguous {
                input: "anchorText",
                count: 3
            })
            .to_string()
            .starts_with("AMBIGUOUS: anchorText が 3 か所に一致します。")
        );
    }

    #[test]
    fn byte_offsets_map_utf16_positions() {
        let content = "a日😀b";
        assert_eq!(
            byte_offsets(content, &[0, 1, 2, 4, 5, 9]),
            [0, 1, 4, 8, 9, 9]
        );
        assert_eq!(byte_offsets(content, &[4, 0]), [8, 0]);
    }

    #[test]
    fn lines_exclude_a_trailing_newline() {
        let content = "a\nb\nc\n";
        assert_eq!(lines_of(content, 0..1), (1, 1));
        assert_eq!(lines_of(content, 0..2), (1, 1));
        assert_eq!(lines_of(content, 0..3), (1, 2));
        assert_eq!(lines_of(content, 2..2), (2, 2));
        assert_eq!(lines_of(content, 6..6), (3, 3));
    }

    #[test]
    fn agent_thread_keeps_the_text_and_follows_edits() {
        let f = Fixture::new();
        let document = f.open("a.md", "一\n古い文\n三\n");
        let version = document.lock().version();
        let added = f
            .comments
            .add_agent(&document, "古い文", " 言い換えたい ", "claude-code")
            .unwrap();
        assert_eq!(added.thread.thread_id, "thread-1");
        assert_eq!(added.comment_id, "comment-1");
        assert_eq!((added.thread.start_line, added.thread.end_line), (2, 2));
        assert_eq!(document.content(), "一\n古い文\n三\n");
        assert_eq!(document.lock().version(), version);
        assert!(!document.lock().unsaved());
        assert!(document.lock().agent_edits().is_empty());

        let thread = only(&f.comments, &document);
        assert_eq!(thread.document_id, "doc-1");
        assert_eq!(thread.quoted_text, "古い文");
        assert_eq!(thread.current_text, "古い文");
        assert_eq!(thread.state, ThreadState::Open);
        assert_eq!(thread.created_at, START);
        assert_eq!(thread.comments[0].text, "言い換えたい");
        assert_eq!(
            thread.comments[0].author,
            Author::Agent {
                name: "claude-code".into()
            }
        );

        // 先頭に 2 行、範囲の中に「とても」、範囲のすぐ外に「[」「]」。
        edit(&document, |t, txn| t.insert(txn, 0, "x\ny\n"));
        assert_eq!(only(&f.comments, &document).start_line, 4);
        edit(&document, |t, txn| t.insert(txn, 8, "とても"));
        assert_eq!(only(&f.comments, &document).current_text, "古いとても文");
        edit(&document, |t, txn| {
            t.insert(txn, 12, "]");
            t.insert(txn, 6, "[");
        });
        let thread = only(&f.comments, &document);
        assert_eq!(thread.current_text, "古いとても文");
        assert_eq!(thread.quoted_text, "古い文");
        assert_eq!((thread.start_line, thread.end_line), (4, 4));
    }

    #[test]
    fn observer_rechecks_ranges_only_when_the_transaction_deletes() {
        let doc = yrs::Doc::new();
        let text = doc.get_or_insert_text(CONTENT);
        text.insert(&mut doc.transact_mut(), 0, "abcdef");
        let store = CommentStore::default();
        store.observe(&text);
        // 始まりと終わりが同じ位置を指す（範囲がもう空の）スレッド。確かめれば range_deleted になる。
        let anchor = {
            let txn = doc.transact();
            Anchor {
                start: text.sticky_index(&txn, 3, Assoc::After).unwrap(),
                end: text.sticky_index(&txn, 3, Assoc::Before).unwrap(),
                quoted_text: String::new(),
                start_line: 1,
                end_line: 1,
            }
        };
        store.restore(vec![StoredThread {
            thread_id: "thread-1".into(),
            anchor,
            state: ThreadState::Open,
            range_deleted: false,
            comments: Vec::new(),
            created_at: START.into(),
            resolved_at: None,
        }]);

        // 挿入だけのトランザクションでは確かめない。
        text.insert(&mut doc.transact_mut(), 6, "gh");
        text.insert(&mut doc.transact_mut(), 0, "z");
        assert!(!store.threads()[0].range_deleted);

        // 文字を消すトランザクションでは確かめる（範囲の外を消しても）。
        text.remove_range(&mut doc.transact_mut(), 0, 1);
        assert!(store.threads()[0].range_deleted);
    }

    #[test]
    fn deleted_range_stays_deleted_even_if_text_comes_back() {
        let f = Fixture::new();
        let document = f.open("a.md", "一\n古い文\n三\n");
        f.comments.add_agent(&document, "古い文", "a", "x").unwrap();
        edit(&document, |t, txn| t.remove_range(txn, 2, 3));
        // 一覧を読む前に同じ位置へ打ち直しても、消えたことは覚えている。
        edit(&document, |t, txn| t.insert(txn, 2, "古い文"));
        let thread = only(&f.comments, &document);
        assert!(thread.range_deleted);
        assert_eq!(thread.current_text, "");
        assert_eq!((thread.start_line, thread.end_line), (2, 2));
        assert_eq!(thread.quoted_text, "古い文");
    }

    #[test]
    fn external_changes_move_the_range() {
        let f = Fixture::new();
        let document = f.open("a.md", "一\n古い文\n三\n");
        f.comments.add_agent(&document, "古い文", "a", "x").unwrap();
        let path = document.path();
        assert!(
            document
                .lock()
                .import_external(&path, "追加\n一\n古い文\n三\n")
        );
        let thread = only(&f.comments, &document);
        assert_eq!((thread.start_line, thread.end_line), (3, 3));
        assert_eq!(thread.current_text, "古い文");
        // 出どころが外部の変更でも、範囲の中の書き換えは範囲に入る。
        {
            let state = document.lock();
            let text = state.doc().get_or_insert_text(CONTENT);
            text.insert(&mut state.doc().transact_mut_with(EXTERNAL_ORIGIN), 7, "の");
        }
        assert_eq!(only(&f.comments, &document).current_text, "古いの文");
    }

    #[test]
    fn list_orders_by_document_then_range_then_deleted() {
        let f = Fixture::new();
        let a = f.open("a.md", "一\n二\n三\n");
        let b = f.open("b.md", "B\n");
        let b1 = f.comments.add_agent(&b, "B", "b1", "x").unwrap();
        let a2 = f.comments.add_agent(&a, "三", "a2", "x").unwrap();
        let a1 = f.comments.add_agent(&a, "一", "a1", "x").unwrap();
        let a3 = f.comments.add_agent(&a, "二", "a3", "x").unwrap();
        edit(&a, |t, txn| t.remove_range(txn, 2, 1));
        let ids: Vec<String> = f
            .comments
            .list(None, false)
            .into_iter()
            .map(|t| t.thread_id)
            .collect();
        let expected: Vec<String> = [a1, a2, a3, b1]
            .into_iter()
            .map(|added| added.thread.thread_id)
            .collect();
        assert_eq!(ids, expected);
        assert_eq!(f.comments.list(Some(&b), false).len(), 1);
    }

    #[test]
    fn resolve_reply_and_reopen() {
        let f = Fixture::new();
        let document = f.open("a.md", "一\n");
        let id = f
            .comments
            .add_agent(&document, "一", "a", "x")
            .unwrap()
            .thread
            .thread_id;
        f.clock.advance(Duration::from_secs(10));
        let resolved = f.comments.resolve_agent(&id, "x").unwrap();
        assert_eq!(resolved.state, ThreadState::Resolved);
        assert_eq!(
            resolved.resolved_at.as_deref(),
            Some("2026-11-29T10:15:40+09:00")
        );
        assert!(f.comments.list(None, false).is_empty());
        f.clock.advance(Duration::from_secs(10));
        let again = f.comments.resolve_agent(&id, "x").unwrap();
        assert_eq!(again.resolved_at, resolved.resolved_at);

        let replied = f.comments.reply_agent(&id, "やはり", "x").unwrap();
        assert_eq!(replied.comment_id, "comment-2");
        assert_eq!(replied.thread.state, ThreadState::Open);
        assert_eq!(replied.thread.resolved_at, None);
        assert_eq!(replied.thread.comments.len(), 2);

        assert_eq!(
            f.comments.reopen_human(&id).unwrap().state,
            ThreadState::Open
        );
        f.comments.resolve_human(&id).unwrap();
        let reopened = f.comments.reopen_human(&id).unwrap();
        assert_eq!(reopened.state, ThreadState::Open);
        assert_eq!(reopened.resolved_at, None);

        assert_eq!(
            f.comments.reply_agent("thread-9", "a", "x"),
            Err(CommentError::ThreadNotFound("thread-9".into()))
        );
    }

    #[test]
    fn limits_and_errors_change_nothing() {
        let f = Fixture::new();
        let document = f.open("a.md", "あ\n");
        for _ in 0..MAX_THREADS {
            f.comments.add_agent(&document, "あ", "a", "x").unwrap();
        }
        assert_eq!(
            f.comments.add_agent(&document, "あ", "a", "x"),
            Err(CommentError::TooManyThreads)
        );
        assert_eq!(
            f.comments.add_agent(&document, "ない", "a", "x"),
            Err(CommentError::Anchor(EditError::NotFound {
                input: "anchorText"
            }))
        );
        assert_eq!(document.lock().comments().len(), MAX_THREADS);

        let other = f.open("b.md", "い\n");
        let id = f
            .comments
            .add_human(&other, 0..1, "a")
            .unwrap()
            .thread
            .thread_id;
        for _ in 1..MAX_COMMENTS {
            f.comments.reply_human(&id, "r").unwrap();
        }
        assert_eq!(
            f.comments.reply_human(&id, "r"),
            Err(CommentError::TooManyComments)
        );
        assert_eq!(
            f.comments.add_human(&other, 1..1, "a"),
            Err(CommentError::EmptyRange)
        );
        assert_eq!(
            f.comments.add_human(&other, 0..9, "a"),
            Err(CommentError::RangeOutside)
        );
        assert_eq!(
            f.comments.add_human(&other, 0..1, " "),
            Err(CommentError::Text)
        );
    }

    #[tokio::test]
    async fn only_human_changes_are_events() {
        let f = Fixture::new();
        let document = f.open("a.md", "一\n");
        let root = CancellationToken::new();
        let mut subscription = f.chat.connect(None, &root).unwrap();
        let mut notices = f.comments.subscribe();

        f.comments.add_agent(&document, "一", "a", "x").unwrap();
        assert!(matches!(
            notices.recv().await,
            Ok(CommentNotice::Changed(_))
        ));
        let added = f.comments.add_human(&document, 0..1, "見て").unwrap();
        let event = subscription.next().await.unwrap();
        assert_eq!(event.kind, COMMENT_ADDED_EVENT);
        let data: serde_json::Value = serde_json::from_str(&event.data).unwrap();
        assert_eq!(data["eventId"], 1);
        assert_eq!(data["type"], COMMENT_ADDED_EVENT);
        assert_eq!(data["thread"]["threadId"], added.thread.thread_id.as_str());
        assert_eq!(
            data["thread"]["comments"][0]["author"],
            json!({"kind": "human"})
        );
        assert_eq!(data["commentId"], added.comment_id.as_str());

        let id = added.thread.thread_id;
        f.comments.resolve_human(&id).unwrap();
        f.comments.resolve_human(&id).unwrap();
        f.comments.reply_human(&id, "返信").unwrap();
        let kinds = [
            subscription.next().await.unwrap(),
            subscription.next().await.unwrap(),
        ];
        assert_eq!(kinds[0].kind, COMMENT_RESOLVED_EVENT);
        assert!(kinds[0].data.contains("\"commentId\":null"));
        assert_eq!(kinds[1].kind, COMMENT_REPLIED_EVENT);
        assert!(kinds[1].data.contains("\"state\":\"open\""));
    }

    #[test]
    fn stored_threads_round_trip_through_serde() {
        let f = Fixture::new();
        let document = f.open("a.md", "一\n古い文\n");
        f.comments.add_agent(&document, "古い文", "a", "x").unwrap();
        let stored = document.lock().comments().threads();
        let json = serde_json::to_string(&stored).unwrap();
        assert!(json.contains("\"quotedText\":\"古い文\""));
        assert!(json.contains("\"startLine\":2"));
        let back: Vec<StoredThread> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, stored);
        let other = CommentStore::default();
        other.restore(back);
        assert_eq!(other.threads(), stored);
    }

    /// 本文の UTF-16 の位置 `range` を、画面が送るのと同じ `RelativePosition` の符号化にする。
    fn encoded(document: &Document, range: Range<u32>) -> (Vec<u8>, Vec<u8>) {
        let state = document.lock();
        let text = state.doc().get_or_insert_text(CONTENT);
        let txn = state.doc().transact();
        let start = text.sticky_index(&txn, range.start, Assoc::After).unwrap();
        let end = text.sticky_index(&txn, range.end, Assoc::Before).unwrap();
        (start.encode_v1(), end.encode_v1())
    }

    #[test]
    fn add_human_at_follows_edits_made_after_the_range_was_chosen() {
        let f = Fixture::new();
        let document = f.open("a.md", "一\n古い文\n三\n");
        let (start, end) = encoded(&document, 2..5);
        // 画面で選んでから本体に届くまでに、前に文字が入った。
        edit(&document, |text, txn| text.insert(txn, 0, "x\n"));
        let added = f
            .comments
            .add_human_at(&document, &start, &end, "言い換えたい")
            .unwrap();
        assert_eq!(added.thread.quoted_text, "古い文");
        assert_eq!((added.thread.start_line, added.thread.end_line), (3, 3));
        assert_eq!(added.thread.comments[0].author, Author::Human);
    }

    /// 画面の yjs（13.6）が作る符号化をそのまま読めること。バイト列は、`clientID` を 7 にした `Y.Doc` の
    /// `getText("content")` に「一\n古い文\n三\n」を入れ、`encodeStateAsUpdate` と、`draftFor` と同じく
    /// `createRelativePositionFromTypeIndex`（始まりは assoc 0、終わりは assoc -1）を `encodeRelativePosition` した
    /// もの。逆向き（yrs が作る符号化が yjs と同じバイト列になること）も確かめる。yjs か yrs を上げて v1 の符号化（末尾の assoc の符号付き varint など）がずれたら、ここで落ちる。
    #[test]
    fn add_human_at_reads_positions_encoded_by_yjs() {
        const UPDATE: [u8; 34] = [
            1, 1, 7, 0, 4, 1, 7, 99, 111, 110, 116, 101, 110, 116, 18, 228, 184, 128, 10, 229, 143,
            164, 227, 129, 132, 230, 150, 135, 10, 228, 184, 137, 10, 0,
        ];
        // 「古い文」（2..5）と、本文の終わりまでの「三\n」（6..8）。
        const OLD_START: [u8; 4] = [0, 7, 2, 0];
        const OLD_END: [u8; 4] = [0, 7, 4, 65];
        const LAST_START: [u8; 4] = [0, 7, 6, 0];
        const LAST_END: [u8; 4] = [0, 7, 7, 65];
        let f = Fixture::new();
        let document = f.open("a.md", "");
        {
            let state = document.lock();
            let mut txn = state.doc().transact_mut();
            txn.apply_update(yrs::Update::decode_v1(&UPDATE).unwrap())
                .unwrap();
        }
        assert_eq!(document.lock().content(), "一\n古い文\n三\n");
        // 本体から画面へ送る範囲（`ThreadPayload`）も、yjs と同じバイト列になる。
        assert_eq!(
            encoded(&document, 2..5),
            (OLD_START.to_vec(), OLD_END.to_vec())
        );
        assert_eq!(
            encoded(&document, 6..8),
            (LAST_START.to_vec(), LAST_END.to_vec())
        );
        // 画面で選んでから本体に届くまでに、前に文字が入った。
        edit(&document, |text, txn| text.insert(txn, 0, "x\n"));
        let added = f
            .comments
            .add_human_at(&document, &OLD_START, &OLD_END, "言い換えたい")
            .unwrap();
        assert_eq!(added.thread.quoted_text, "古い文");
        assert_eq!((added.thread.start_line, added.thread.end_line), (3, 3));
        let added = f
            .comments
            .add_human_at(&document, &LAST_START, &LAST_END, "消したい")
            .unwrap();
        assert_eq!(added.thread.quoted_text, "三\n");
        assert_eq!((added.thread.start_line, added.thread.end_line), (4, 4));
    }

    #[test]
    fn add_human_at_rejects_a_vanished_or_unreadable_range() {
        let f = Fixture::new();
        let document = f.open("a.md", "一\n古い文\n");
        let (start, end) = encoded(&document, 2..5);
        edit(&document, |text, txn| text.remove_range(txn, 2, 3));
        assert_eq!(
            f.comments.add_human_at(&document, &start, &end, "直して"),
            Err(CommentError::EmptyRange)
        );
        assert_eq!(
            f.comments
                .add_human_at(&document, &[0xff], &[0xff], "直して"),
            Err(CommentError::RangeOutside)
        );
        assert_eq!(
            f.comments.add_human_at(&document, &start, &end, " "),
            Err(CommentError::Text)
        );
        assert!(document.lock().comments().is_empty());
    }

    #[tokio::test]
    async fn payloads_carry_the_range_as_relative_positions() {
        let f = Fixture::new();
        let document = f.open("a.md", "一\n古い文\n");
        let mut notices = f.comments.subscribe();
        let added = f.comments.add_agent(&document, "古い文", "x", "a").unwrap();
        let Ok(CommentNotice::Changed(notice)) = notices.recv().await else {
            panic!("知らせが届く");
        };
        assert_eq!(notice.thread, added.thread);
        let (start, end) = encoded(&document, 2..5);
        assert_eq!(notice.start, base64(&start));
        assert_eq!(notice.end, base64(&end));
        let id = added.thread.thread_id.clone();
        f.comments.resolve_agent(&id, "a").unwrap();
        let payloads = f.comments.payloads(&document);
        assert_eq!(payloads.len(), 1, "解決済みも含む");
        assert_eq!(payloads[0].thread.state, ThreadState::Resolved);
        assert_eq!(f.comments.payload(&id).unwrap(), payloads[0]);
        let json = serde_json::to_value(&payloads[0]).unwrap();
        assert_eq!(json["threadId"], id.as_str());
        assert_eq!(json["start"], notice.start.as_str());
        assert_eq!(
            f.comments.payload("thread-99"),
            Err(CommentError::ThreadNotFound("thread-99".into()))
        );
    }
}
