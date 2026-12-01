//! MCP サーバ（Streamable HTTP）と、そのツール（`docs/spec/mcp.md`）。
//!
//! ツールは読み取りの `list_documents`・`read_document`・`get_outline`・`read_table` と、名称未設定の文書を作る
//! `create_untitled_document`（文書のウィンドウに出すのはアプリが [`McpServer::set_untitled_opener`] で入れる関数）と、
//! 編集の `replace_text`・
//! `insert_text`・`replace_section`、表のツール（編集）の `set_cells`・`insert_rows`・`delete_rows`・`insert_columns`・
//! `delete_columns`、チャットのツールの `read_chat_messages`・`post_chat_message`（`docs/spec/chat.md`。履歴は
//! [`crate::chat`]）、コメントのツールの `list_comments`・`add_comment`・`reply_comment`・`resolve_comment`
//! （`docs/spec/comments.md`。スレッドは [`crate::comments`]、入力の検査は [`comment_tools`]）。表の文書の読み方は [`crate::table`]、表のツールの検査と照合は [`table_tools`]。
//! 編集の位置の探し方は [`crate::edit`]、記録は [`crate::agent_edits`]、版と `baseVersion` の重なりの確かめは
//! [`crate::versions`]。
//! 起動・ポートの変更は [`crate::server`] が受け持つ。
//!
//! 接続の検査（`Host`・`Origin`・トークン）は [`access`]、セッションの記録は [`session_manager`] で行う。
//! 同じ待ち受けの `GET /events`（イベントの流れの SSE）は [`events`]、`POST /hooks/claude-code/pre-tool-use`
//! （Claude Code のフックの問い合わせ）は [`hook`] が受け持つ。
//!
//! ツールの入力は rmcp の型付きの逆シリアライズに任せず、ここで検査して `INVALID_ARGUMENT` の
//! ツールの結果で返す（`docs/adr/2026-11-28-mcp-tool-argument-validation.md`）。

mod access;
mod comment_tools;
pub mod events;
pub mod hook;
mod session_manager;
mod table_tools;

use std::{
    ops::Range,
    path::Path,
    sync::{Arc, RwLock},
    time::Duration,
};

use axum::{
    Router,
    http::{HeaderMap, Method, StatusCode, request::Parts},
    middleware,
    routing::any,
};
use rmcp::{
    Json, ServerHandler,
    handler::server::{common::schema_for_input, router::tool::ToolRouter},
    model::{Extensions, Implementation, JsonObject, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
    transport::common::http_header::HEADER_SESSION_ID,
    transport::streamable_http_server::{
        SessionId, SessionManager, StreamableHttpServerConfig, StreamableHttpService,
        session::local::LocalSessionManager,
    },
};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::{
    agent_edits::{EditTool, Editor},
    chat::{Chat, ChatMessage, TextError},
    clock::{Clock, SystemClock},
    comments::Comments,
    document::{Document, Registry},
    edit::{self, Edit, EditError, HeadingQuery, Position},
    lines, outline,
    session::{Session, Sessions},
    sync::{DocumentWindows, UntitledUnavailable},
    table::{self, Delimiter, Table},
    tabs::SelectedDocuments,
    versions::Conflict,
};
use access::Access;
use comment_tools::{AddCommentArgs, ListCommentsArgs, ReplyCommentArgs, thread_id_arg};
pub use comment_tools::{
    AddCommentInput, AddCommentOutput, ListCommentsInput, ListCommentsOutput, ReplyCommentInput,
    ReplyCommentOutput, ResolveCommentInput, ResolveCommentOutput, list_comments_description,
};
use session_manager::TrackedSessionManager;
pub use table_tools::{
    CellInput, ColumnRefInput, ColumnsEditOutput, DeleteColumnsInput, DeleteEditOutput,
    DeleteRowsInput, InsertColumnsInput, InsertRowsInput, MAX_TABLE_COLUMNS_PER_CALL,
    MAX_TABLE_ROWS_PER_CALL, RowRefInput, RowsEditOutput, SetCellsInput, TableAtInput,
};
use table_tools::{
    DeleteColumnsArgs, DeleteRowsArgs, InsertColumnsArgs, InsertRowsArgs, Plan, SetCellsArgs,
};

/// MCP の `initialize` の応答で名乗るサーバの名前。
pub const SERVER_NAME: &str = "with-editor";

/// リクエストのないまま、この時間たったセッションを終える。
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// ツールのエラーのコード（`docs/spec/mcp.md` の「エラー」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    NotOpen,
    NotFound,
    Ambiguous,
    HeadingNotFound,
    HeadingAmbiguous,
    InvalidArgument,
    UnsupportedDocument,
    OutOfRange,
    ValueMismatch,
    ThreadNotFound,
    Unavailable,
    Conflict,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotOpen => "NOT_OPEN",
            Self::NotFound => "NOT_FOUND",
            Self::Ambiguous => "AMBIGUOUS",
            Self::HeadingNotFound => "HEADING_NOT_FOUND",
            Self::HeadingAmbiguous => "HEADING_AMBIGUOUS",
            Self::InvalidArgument => "INVALID_ARGUMENT",
            Self::UnsupportedDocument => "UNSUPPORTED_DOCUMENT",
            Self::OutOfRange => "OUT_OF_RANGE",
            Self::ValueMismatch => "VALUE_MISMATCH",
            Self::ThreadNotFound => "THREAD_NOT_FOUND",
            Self::Unavailable => "UNAVAILABLE",
            Self::Conflict => "CONFLICT",
        }
    }
}

/// ツールのエラー。`isError: true` の結果の text の内容（`{コード}: {説明}`）になる。
type ToolError = String;

fn tool_error(code: ErrorCode, message: impl AsRef<str>) -> ToolError {
    format!("{}: {}", code.as_str(), message.as_ref())
}

fn invalid_argument(message: impl AsRef<str>) -> ToolError {
    tool_error(ErrorCode::InvalidArgument, message)
}

/// `read_table` で 1 回に返す最大の行の数。
pub const MAX_TABLE_ROWS: usize = 1000;

/// 表の文書に見出しを扱うツール・入力を使ったときのエラー。
fn table_has_no_headings(path: &str) -> ToolError {
    tool_error(
        ErrorCode::UnsupportedDocument,
        format!("{path} は表の文書のため見出しがありません。read_table を使ってください。"),
    )
}

/// 表の文書でない文書に `read_table`・表のツールを使ったときのエラー。
fn not_a_table(path: &str) -> ToolError {
    tool_error(
        ErrorCode::UnsupportedDocument,
        format!(
            "{path} は表の文書ではありません（.csv・.tsv だけ）。read_document を使ってください。"
        ),
    )
}

/// 位置が見つからない・1 つに決まらないことを、ツールのエラーにする。`heading` は指定された見出し。
pub(crate) fn edit_error(error: EditError, heading: &str) -> ToolError {
    match error {
        EditError::NotFound { input } => tool_error(
            ErrorCode::NotFound,
            format!(
                "{input} に一致する箇所がありません。read_document で今の本文を読み直してください。"
            ),
        ),
        EditError::Ambiguous { input, count } => tool_error(
            ErrorCode::Ambiguous,
            format!(
                "{input} が {count} か所に一致します。前後の文を足して 1 か所に一致するようにしてください。"
            ),
        ),
        EditError::HeadingNotFound => tool_error(
            ErrorCode::HeadingNotFound,
            format!(
                "見出し「{heading}」が見つかりません。get_outline で見出しを確かめてください。"
            ),
        ),
        EditError::HeadingAmbiguous { paths } => tool_error(
            ErrorCode::HeadingAmbiguous,
            format!(
                "見出し「{heading}」が {} つに当たります（{}）。親の見出しを \" > \" でつないで足してください。",
                paths.len(),
                paths.join("、")
            ),
        ),
    }
}

/// `baseVersion` のあとのほかの人の変更が書く範囲に重なる（または確かめられない）ことを、ツールのエラーにする。
/// `target` は書く範囲の言い方、`version` は文書の今の版。`table` なら表のツールの文（読み直すのは read_table）。
fn conflict_error(
    conflict: Conflict,
    target: &str,
    base: u64,
    version: u64,
    table: bool,
) -> ToolError {
    let (reread, reader) = if table {
        ("read_table で読み直し", "read_table")
    } else {
        ("read_document で今の本文を読み直し", "read_document")
    };
    match conflict {
        Conflict::Overlap { author } => tool_error(
            ErrorCode::Conflict,
            format!(
                "{target}を、version {base} のあとに{}が変更しました（今の version は {version}）。{reread}、新しい version で呼び直してください。",
                author.describe()
            ),
        ),
        Conflict::Unverifiable => tool_error(
            ErrorCode::Conflict,
            format!(
                "version {base} のあとの変更を確かめられません（今の version は {version}）。{reader} で読み直し、新しい version で呼び直してください。"
            ),
        ),
    }
}

/// `baseVersion` が今のアプリ全体の通し番号より大きいときのエラー。`reader` は読み直すツールの名前。
fn base_version_too_large(base: u64, version: u64, reader: &str) -> ToolError {
    invalid_argument(format!(
        "baseVersion（{base}）が今の version（{version}）より大きいです。{reader} で読み直してください。"
    ))
}

/// 文書の種類。今のパスの拡張子で決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum DocumentKind {
    /// 表の文書（拡張子 `.csv`・`.tsv`）。`read_table` で表として読める。見出しを扱うツールは使えない。
    Table,
    /// それ以外の文書。
    Text,
}

impl DocumentKind {
    /// パス `path` の文書の種類。名称未設定の文書（パスがない）は表の文書でない。
    fn of(path: Option<&Path>) -> Self {
        match path.and_then(Delimiter::for_path) {
            Some(_) => Self::Table,
            None => Self::Text,
        }
    }
}

/// `list_documents` の 1 つの文書。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocumentSummary {
    /// 文書の ID（`doc-{番号}`）。文書のパスが変わっても変わらず、どのツールでも path の代わりに documentId に渡せる。
    pub document_id: String,
    /// 開いている文書のパス（解決した先）。名称未設定の文書（まだ保存していない文書）は null で、documentId で指す。
    pub path: Option<String>,
    /// ファイル名。名称未設定の文書は `名称未設定`・`名称未設定 2` などの名前。
    pub name: String,
    /// 行の数。
    pub line_count: usize,
    /// 文書の種類。表の文書（.csv・.tsv）なら `table`、それ以外は `text`。
    pub kind: DocumentKind,
    /// 未保存か（今の内容が最後にファイルに書いた内容と違う）。`true` のとき、ディスクのファイルはアプリの内容より古い。
    pub unsaved: bool,
    /// 文書の版。編集のツールの baseVersion に渡せる。
    pub version: u64,
    /// その文書のタブが、そのタブのある文書のウィンドウで選んでいるタブか。文書のウィンドウごとにちょうど 1 つが `true`。
    pub active: bool,
    /// 人間が最後に見ていた文書（最後に前面にあった文書のウィンドウの、選んでいるタブの文書）か。開いている文書が
    /// あれば、ちょうど 1 つが `true`。
    pub focused: bool,
}

/// 結果に入れる文書のパス（解決した先）。名称未設定の文書は `None`（`null`）。
fn shown_path(document: &Document) -> Option<String> {
    document.path().map(|path| path.display().to_string())
}

/// `list_documents` の 1 つの文書の今の状態。`active`・`focused` は `selection` で決める。
pub fn document_summary(document: &Arc<Document>, selection: &HumanSelection) -> DocumentSummary {
    let (content, unsaved, version) = {
        let state = document.lock();
        (state.content(), state.unsaved(), state.version())
    };
    DocumentSummary {
        document_id: document.id().to_owned(),
        path: shown_path(document),
        name: document.agent_name(),
        line_count: lines::count(&content),
        kind: DocumentKind::of(document.path().as_deref()),
        unsaved,
        version,
        active: selection.is_active(document),
        focused: selection.is_focused(document),
    }
}

/// 人間が選んでいる文書（`docs/spec/mcp.md` の「`active` と `focused`」）。呼ばれた時点のタブとウィンドウの状態の写し。
#[derive(Debug, Clone, Default)]
pub struct HumanSelection {
    /// 文書のウィンドウごとの、選んでいるタブの文書。
    pub active: Vec<Arc<Document>>,
    /// 最後に前面にあった文書のウィンドウの、選んでいるタブの文書。
    pub focused: Option<Arc<Document>>,
}

impl HumanSelection {
    /// タブの選び（文書の ID）を、文書のウィンドウの文書に引き当てる。引き当てられない ID は捨てる。
    pub fn resolve(selected: &SelectedDocuments, windows: &DocumentWindows) -> Self {
        Self {
            active: selected
                .active
                .iter()
                .filter_map(|id| windows.document(id))
                .collect(),
            focused: selected
                .focused
                .as_deref()
                .and_then(|id| windows.document(id)),
        }
    }

    fn is_active(&self, document: &Arc<Document>) -> bool {
        self.active.iter().any(|d| Arc::ptr_eq(d, document))
    }

    fn is_focused(&self, document: &Arc<Document>) -> bool {
        self.focused
            .as_ref()
            .is_some_and(|d| Arc::ptr_eq(d, document))
    }
}

/// 呼ばれた時点の [`HumanSelection`] を返す関数。アプリはタブの状態から作る。
pub type SelectionSource = Arc<dyn Fn() -> HumanSelection + Send + Sync>;

/// [`SelectionSource`] の置き場。MCP サーバを作ったあと（タブの状態を作ったあと）に入れる。複製しても同じものを指す。
#[derive(Clone, Default)]
struct Selection(Arc<RwLock<Option<SelectionSource>>>);

impl Selection {
    fn set(&self, source: SelectionSource) {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = Some(source);
    }

    /// 今の選び。置き場が空なら、どの文書も選んでいない。
    fn current(&self) -> HumanSelection {
        let source = self.0.read().unwrap_or_else(|e| e.into_inner()).clone();
        source.map(|source| source()).unwrap_or_default()
    }
}

impl std::fmt::Debug for Selection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Selection").finish_non_exhaustive()
    }
}

/// `create_untitled_document` で開いた名称未設定の文書に、タブに置く前に最初の本文を入れる関数。
pub type UntitledPrepare = Box<dyn FnOnce(&Arc<Document>) + Send>;

/// `create_untitled_document` の名称未設定の文書を開き、渡された [`UntitledPrepare`] を呼んでから、最後に前面にあった
/// 文書のウィンドウのタブに出す関数（`docs/spec/app.md` の「開く先」）。アプリは
/// [`DocumentWindows::open_untitled_for_agent`] で開く。作れなければその理由を返す。ウィンドウを作るので、ツールは
/// tokio の実行時の外（`spawn_blocking`）で呼ぶ。
pub type UntitledOpener =
    Arc<dyn Fn(UntitledPrepare) -> Result<Arc<Document>, UntitledUnavailable> + Send + Sync>;

/// [`UntitledOpener`] の置き場。MCP サーバを作ったあと（文書のウィンドウの状態を作ったあと）に入れる。複製しても
/// 同じものを指す。
#[derive(Clone, Default)]
struct Untitled(Arc<RwLock<Option<UntitledOpener>>>);

impl Untitled {
    fn set(&self, opener: UntitledOpener) {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = Some(opener);
    }

    /// 今の開き方。置き場が空なら、文書のウィンドウを開けない。
    fn current(&self) -> Option<UntitledOpener> {
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl std::fmt::Debug for Untitled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Untitled").finish_non_exhaustive()
    }
}

/// `create_untitled_document` の入力（`inputSchema` を示すためのもの。検査は [`untitled_text_arg`] で行う）。
#[derive(Debug, JsonSchema)]
pub struct CreateUntitledDocumentInput {
    /// 最初の本文（Markdown）。省略・空の文字列なら本文は空。入れた本文はエージェントの編集として記録する。
    pub text: Option<String>,
}

/// `create_untitled_document` の結果。
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateUntitledDocumentOutput {
    /// 作った文書の ID（`doc-{番号}`）。この文書には path がないので、ほかのツールには documentId で渡す。
    pub document_id: String,
    /// 文書の名前（`名称未設定`・`名称未設定 2` など。list_documents の name と同じ）。
    pub name: String,
    /// text を入れたあとの文書の版。編集のツールの baseVersion に渡せる。
    pub version: u64,
}

/// `create_untitled_document` の `text` を取り出し、`\r\n` を `\n` にする。ない・null なら空。文字列でなければエラー。
fn untitled_text_arg(args: &JsonObject) -> Result<String, ToolError> {
    match args.get("text") {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(text)) => Ok(text.replace("\r\n", "\n")),
        Some(_) => Err(invalid_argument("text は文字列で指定してください。")),
    }
}

/// 名称未設定の文書を作れなかったときのエラー。
fn untitled_unavailable(reason: UntitledUnavailable) -> ToolError {
    tool_error(
        ErrorCode::Unavailable,
        format!(
            "名称未設定の文書を作れません（{}）。少し待ってから呼び直してください。",
            reason.reason()
        ),
    )
}

/// `list_documents` の結果。
#[derive(Debug, Serialize, JsonSchema)]
pub struct ListDocumentsOutput {
    /// 開いている文書。開いた順。
    pub documents: Vec<DocumentSummary>,
}

/// 文書を受けるツールの入力の、文書の指し方（`inputSchema` を示すためのもの。検査は [`document_arg`] で行う）。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocumentInput {
    /// 文書のファイルの絶対パス。path か documentId のどちらか 1 つを指定する。
    pub path: Option<String>,
    /// list_documents が返した文書の ID（例 doc-1。文書のパスが変わっても変わらない）。path か documentId のどちらか 1 つを指定する。
    pub document_id: Option<String>,
}

/// `read_document` の入力（`inputSchema` を示すためのもの。検査は [`ReadDocumentArgs`] で行う）。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadDocumentInput {
    /// 文書（path か documentId のどちらか 1 つを指定する）。
    #[serde(flatten)]
    pub document: DocumentInput,
    /// 読み始める行（1 から。含む）。省略すると 1 行目から。
    #[schemars(range(min = 1))]
    pub start_line: Option<u64>,
    /// 読み終える行（含む）。省略すると末尾まで。行の数より大きければ末尾までにする。
    #[schemars(range(min = 1))]
    pub end_line: Option<u64>,
}

/// `read_document` の結果。
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadDocumentOutput {
    /// 文書の ID（`doc-{番号}`）。
    pub document_id: String,
    /// 開いている文書のパス（解決した先）。名称未設定の文書（まだ保存していない文書）は null で、documentId で指す。
    pub path: Option<String>,
    /// 文書全体の行の数。
    pub line_count: usize,
    /// 各行を `{行番号}\t{行の内容}` にして `\n` でつないだもの。
    pub content: String,
    /// 文書全体が未保存か（今の内容が最後にファイルに書いた内容と違う）。範囲を指定しても文書全体の状態。
    /// `true` のとき、ディスクのファイルはアプリの内容より古い。
    pub unsaved: bool,
    /// 文書の版（範囲に依らない）。編集のツールの baseVersion に渡せる。
    pub version: u64,
}

/// `get_outline` の入力。
#[derive(Debug, JsonSchema)]
pub struct GetOutlineInput {
    /// 文書（path か documentId のどちらか 1 つを指定する）。
    #[serde(flatten)]
    pub document: DocumentInput,
}

/// `get_outline` の 1 つの見出し。
#[derive(Debug, Serialize, JsonSchema)]
pub struct OutlineHeading {
    /// 見出しのレベル（`#` の数）。
    pub level: usize,
    /// 見出しの文。
    pub text: String,
    /// 見出しの行の番号。
    pub line: usize,
    /// 上位の見出しから ` > ` でつないだ見出しのパス。
    pub path: String,
}

/// `get_outline` の結果。
#[derive(Debug, Serialize, JsonSchema)]
pub struct GetOutlineOutput {
    /// 見出し。文書の中の順。
    pub headings: Vec<OutlineHeading>,
    /// 文書の版。編集のツールの baseVersion に渡せる。
    pub version: u64,
}

/// `read_table` の入力（`inputSchema` を示すためのもの。検査は [`ReadTableArgs`] で行う）。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadTableInput {
    /// 文書（path か documentId のどちらか 1 つを指定する）。
    #[serde(flatten)]
    pub document: DocumentInput,
    /// 読み始める行（1 から。含む）。省略すると 1 行目から。
    #[schemars(range(min = 1))]
    pub start_row: Option<u64>,
    /// 読み終える行（含む）。省略すると末尾まで。行の数より大きければ末尾までにする。
    #[schemars(range(min = 1))]
    pub end_row: Option<u64>,
}

/// `read_table` の結果。
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadTableOutput {
    /// 開いている文書のパス（解決した先）。
    pub path: String,
    /// 表の行の数。
    pub row_count: usize,
    /// 表の列の数（いちばんセルの多い行のセルの数）。
    pub column_count: usize,
    /// 返した最初の行の番号（1 から）。0 行の表では null。
    pub start_row: Option<usize>,
    /// 返した最後の行の番号。0 行の表では null。
    pub end_row: Option<usize>,
    /// 行ごとのセルの値。各行は columnCount まで空の文字列で埋める。
    pub rows: Vec<Vec<String>>,
    /// 範囲が 1 回に返す最大の行の数（1000）を超えて、途中までを返したか。
    pub truncated: bool,
    /// 閉じない引用符の開きの `"` があるテキストの行番号。形が正しい表では null。
    pub unclosed_quote_line: Option<usize>,
    /// 文書の版（範囲に依らない）。編集のツールの baseVersion に渡せる。
    pub version: u64,
}

/// `replace_text` の入力（`inputSchema` を示すためのもの。検査は [`ReplaceTextArgs`] で行う）。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceTextInput {
    /// 文書（path か documentId のどちらか 1 つを指定する）。
    #[serde(flatten)]
    pub document: DocumentInput,
    /// 置き換える元のテキスト。今の本文のちょうど 1 か所に完全に一致しなければならない。空にできない。
    pub old_text: String,
    /// 置き換えた後のテキスト。空なら消すだけ。
    pub new_text: String,
    /// その文書の読み取りで返った version。渡すと、その版のあとにほかの人が変えた範囲に重なるときは何も書かずに CONFLICT になる。
    #[schemars(range(min = 1))]
    pub base_version: Option<u64>,
}

/// `insert_text` の `at`。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AtInput {
    /// 文書の先頭。
    Start,
    /// 文書の末尾。
    End,
}

/// `insert_text` の入力。位置は `before`・`after`・`at`・`sectionEnd` のうちちょうど 1 つ。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InsertTextInput {
    /// 文書（path か documentId のどちらか 1 つを指定する）。
    #[serde(flatten)]
    pub document: DocumentInput,
    /// 入れるテキスト。空にできない。
    pub text: String,
    /// このテキスト（ちょうど 1 か所に一致するもの）の直前に入れる。
    pub before: Option<String>,
    /// このテキスト（ちょうど 1 か所に一致するもの）の直後に入れる。
    pub after: Option<String>,
    /// `start` なら文書の先頭、`end` なら末尾に入れる。
    pub at: Option<AtInput>,
    /// この見出しのパス（末尾の部分だけでもよい。例 `企画 > 目的`）の節の本文の末尾に入れる。
    pub section_end: Option<String>,
    /// その文書の読み取りで返った version。渡すと、その版のあとにほかの人が変えた範囲に重なるときは何も書かずに CONFLICT になる。
    #[schemars(range(min = 1))]
    pub base_version: Option<u64>,
}

/// `replace_section` の入力。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceSectionInput {
    /// 文書（path か documentId のどちらか 1 つを指定する）。
    #[serde(flatten)]
    pub document: DocumentInput,
    /// 見出しのパス（末尾の部分だけでもよい。例 `企画 > リスク`・`リスク`）。
    pub heading: String,
    /// 節の本文の新しい内容。見出しの行は残る。空なら本文を消す。
    pub content: String,
    /// その文書の読み取りで返った version。渡すと、その版のあとにほかの人が変えた範囲に重なるときは何も書かずに CONFLICT になる。
    #[schemars(range(min = 1))]
    pub base_version: Option<u64>,
}

/// 編集のツールの結果。
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EditOutput {
    /// 編集の ID（`edit-{番号}`）。
    pub edit_id: String,
    /// 入れたテキストの最初の文字の行。
    pub start_line: usize,
    /// 入れたテキストの最後の文字の行（末尾の改行は数えない）。消しただけなら消した位置の行。
    pub end_line: usize,
    /// 編集を入れたあとの文書の版。続けて編集するときの baseVersion に使える。
    pub version: u64,
}

/// 編集のツールが今の本文から決めた編集と、`baseVersion` の重なりを確かめる書く範囲。
struct Planned {
    edit: Edit,
    /// 書く範囲（今の本文のバイトの範囲。空なら 1 点）。
    target: Range<usize>,
    /// 書く範囲のエラーの文での言い方。
    target_name: String,
}

impl Planned {
    fn new(edit: Edit, target: Range<usize>, target_name: impl Into<String>) -> Self {
        Self {
            edit,
            target,
            target_name: target_name.into(),
        }
    }
}

/// 検査した `replace_text` の入力。
#[derive(Debug, PartialEq, Eq)]
struct ReplaceTextArgs {
    document: DocumentRef,
    old_text: String,
    new_text: String,
    base_version: Option<u64>,
}

impl ReplaceTextArgs {
    fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        Ok(Self {
            document: document_arg(args)?,
            old_text: non_empty(text_arg(args, "oldText")?, "oldText")?,
            new_text: text_arg(args, "newText")?,
            base_version: base_version_arg(args)?,
        })
    }
}

/// `baseVersion` の入力を取り出す。ないときは `None`。1 以上の整数でなければエラー。
fn base_version_arg(args: &JsonObject) -> Result<Option<u64>, ToolError> {
    match args.get("baseVersion") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_u64().filter(|n| *n >= 1).map(Some).ok_or_else(|| {
            invalid_argument(
                "baseVersion は read_document などが返した version（1 以上の整数）で指定してください。",
            )
        }),
    }
}

/// 検査した `insert_text` の入力。
#[derive(Debug, PartialEq, Eq)]
struct InsertTextArgs {
    document: DocumentRef,
    text: String,
    position: Position,
    /// `sectionEnd` の指定のまま（エラーの文に出す）。ほかの位置なら空。
    heading: String,
    base_version: Option<u64>,
}

/// `insert_text` の位置の入力の名前。エラーの文に出す順。
const POSITION_NAMES: [&str; 4] = ["before", "after", "at", "sectionEnd"];

impl InsertTextArgs {
    fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        let document = document_arg(args)?;
        let text = non_empty(text_arg(args, "text")?, "text")?;
        let given: Vec<&str> = POSITION_NAMES
            .into_iter()
            .filter(|name| !matches!(args.get(*name), None | Some(Value::Null)))
            .collect();
        let name = match given.as_slice() {
            [name] => *name,
            [] => {
                return Err(invalid_argument(
                    "位置がありません。before・after・at・sectionEnd のうちちょうど 1 つを指定してください。",
                ));
            }
            many => {
                return Err(invalid_argument(format!(
                    "{} を同時に指定できません。位置はちょうど 1 つにしてください。",
                    many.join(" と ")
                )));
            }
        };
        let value = text_arg(args, name).and_then(|value| non_empty(value, name));
        let mut heading = String::new();
        let position = match name {
            "before" => Position::Before(value?),
            "after" => Position::After(value?),
            "at" => match value.as_deref() {
                Ok("start") => Position::Start,
                Ok("end") => Position::End,
                _ => {
                    return Err(invalid_argument(format!(
                        "at は \"start\" か \"end\" で指定してください: {}",
                        args[name]
                    )));
                }
            },
            _ => {
                heading = value?;
                Position::SectionEnd(heading_query(&heading, name)?)
            }
        };
        Ok(Self {
            document,
            text,
            position,
            heading,
            base_version: base_version_arg(args)?,
        })
    }
}

/// 検査した `replace_section` の入力。
#[derive(Debug, PartialEq, Eq)]
struct ReplaceSectionArgs {
    document: DocumentRef,
    /// 見出しの指定のまま（エラーの文に出す）。
    heading: String,
    query: HeadingQuery,
    content: String,
    base_version: Option<u64>,
}

impl ReplaceSectionArgs {
    fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        let document = document_arg(args)?;
        let heading = text_arg(args, "heading")?;
        let query = heading_query(&heading, "heading")?;
        Ok(Self {
            document,
            heading,
            query,
            content: text_arg(args, "content")?,
            base_version: base_version_arg(args)?,
        })
    }
}

/// テキストの入力を取り出し、`\r\n` を `\n` にする。ない・文字列でなければエラー。
fn text_arg(args: &JsonObject, name: &str) -> Result<String, ToolError> {
    match args.get(name) {
        None | Some(Value::Null) => Err(invalid_argument(format!("{name} がありません。"))),
        Some(Value::String(text)) => Ok(text.replace("\r\n", "\n")),
        Some(other) => Err(invalid_argument(format!(
            "{name} は文字列で指定してください: {other}"
        ))),
    }
}

/// 空のテキストの入力をエラーにする。
fn non_empty(text: String, name: &str) -> Result<String, ToolError> {
    if text.is_empty() {
        Err(invalid_argument(format!("{name} は空にできません。")))
    } else {
        Ok(text)
    }
}

/// 見出しの指定を区切る。空の部分があればエラー。
fn heading_query(query: &str, name: &str) -> Result<HeadingQuery, ToolError> {
    HeadingQuery::parse(query).ok_or_else(|| {
        invalid_argument(format!(
            "{name}（{query}）に空の部分があります。見出しのパスを \" > \" でつないで指定してください。"
        ))
    })
}

/// 検査した `read_document` の入力。
#[derive(Debug, PartialEq, Eq)]
struct ReadDocumentArgs {
    document: DocumentRef,
    start_line: Option<usize>,
    end_line: Option<usize>,
}

impl ReadDocumentArgs {
    fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        let document = document_arg(args)?;
        let (start_line, end_line) = range_args(args, "startLine", "endLine")?;
        Ok(Self {
            document,
            start_line,
            end_line,
        })
    }
}

/// 検査した `read_table` の入力。
#[derive(Debug, PartialEq, Eq)]
struct ReadTableArgs {
    document: DocumentRef,
    start_row: Option<usize>,
    end_row: Option<usize>,
}

impl ReadTableArgs {
    fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        let document = document_arg(args)?;
        let (start_row, end_row) = range_args(args, "startRow", "endRow")?;
        Ok(Self {
            document,
            start_row,
            end_row,
        })
    }
}

/// 範囲（両端を含む）の入力を取り出す。始まりが終わりより大きければエラー。
fn range_args(
    args: &JsonObject,
    start_name: &str,
    end_name: &str,
) -> Result<(Option<usize>, Option<usize>), ToolError> {
    let start = line_arg(args, start_name)?;
    let end = line_arg(args, end_name)?;
    if let (Some(start), Some(end)) = (start, end)
        && start > end
    {
        return Err(invalid_argument(format!(
            "{start_name}（{start}）が {end_name}（{end}）より大きいです。"
        )));
    }
    Ok((start, end))
}

/// ツールの入力で指した文書（`docs/spec/mcp.md` の「文書の指し方」）。入力の形は検査済みで、開いているかは
/// [`WithEditorServer::find`] で調べる。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DocumentRef {
    /// ファイルの絶対パス（`path`）。
    Path(String),
    /// 文書の ID（`documentId`）。
    Id(String),
}

impl DocumentRef {
    /// エラーの文に入れる、文書の言い方。`path` で指したときはそのパス、`documentId` で指したときは見つけた文書の
    /// パス（解決した先）。名称未設定の文書（パスがない）を `documentId` で指したときは、その `documentId`。
    fn shown(&self, document: &Document) -> String {
        match self {
            Self::Path(path) => path.clone(),
            Self::Id(id) => document
                .path()
                .map_or_else(|| id.clone(), |path| path.display().to_string()),
        }
    }
}

/// `path` か `documentId` のちょうど 1 つを取り出す。両方ある・どちらもない・形が違うときはエラー。
pub(crate) fn document_arg(args: &JsonObject) -> Result<DocumentRef, ToolError> {
    optional_document_arg(args)?
        .ok_or_else(|| invalid_argument("path か documentId のどちらかを指定してください。"))
}

/// `path` か `documentId` のどちらか 1 つを取り出す。どちらもなければ `None`。両方ある・形が違うときはエラー。
pub(crate) fn optional_document_arg(args: &JsonObject) -> Result<Option<DocumentRef>, ToolError> {
    let given = |name: &str| !matches!(args.get(name), None | Some(Value::Null));
    match (given("path"), given("documentId")) {
        (true, true) => Err(invalid_argument(
            "path と documentId を同時に指定できません。どちらか 1 つにしてください。",
        )),
        (true, false) => path_arg(&args["path"]).map(|path| Some(DocumentRef::Path(path))),
        (false, true) => match &args["documentId"] {
            Value::String(id) if !id.is_empty() => Ok(Some(DocumentRef::Id(id.clone()))),
            _ => Err(invalid_argument(
                "documentId は list_documents が返した文字列で指定してください。",
            )),
        },
        (false, false) => Ok(None),
    }
}

/// `path` の入力の値を取り出す。絶対パスの文字列でなければエラー。
fn path_arg(value: &Value) -> Result<String, ToolError> {
    match value {
        Value::String(path) if Path::new(path).is_absolute() => Ok(path.clone()),
        Value::String(path) => Err(invalid_argument(format!(
            "path は絶対パスで指定してください: {path}"
        ))),
        other => Err(invalid_argument(format!(
            "path は文字列で指定してください: {other}"
        ))),
    }
}

/// 行番号の入力を取り出す。1 以上の整数でなければエラー。
fn line_arg(args: &JsonObject, name: &str) -> Result<Option<usize>, ToolError> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .filter(|n| *n >= 1)
            .and_then(|n| usize::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| {
                invalid_argument(format!("{name} は 1 以上の整数で指定してください: {value}"))
            }),
    }
}

/// `read_chat_messages` の入力（`inputSchema` を示すためのもの。検査は [`include_received_arg`] で行う）。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadChatMessagesInput {
    /// true なら、受け取り済みの人のメッセージとエージェントのメッセージも含めて、履歴の最新の 100 件を返す。
    /// 省略すると false（まだ受け取っていない人のメッセージだけ）。
    pub include_received: Option<bool>,
}

/// `read_chat_messages` の結果。
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadChatMessagesOutput {
    /// メッセージ。古い順。
    pub messages: Vec<ChatMessage>,
    /// 1 回に返す最大の数（100）を超えて、返しきれなかったものがあるか。
    pub has_more: bool,
}

/// `post_chat_message` の入力。
#[derive(Debug, JsonSchema)]
pub struct PostChatMessageInput {
    /// 返事の文（前後の空白を除いて 1〜10000 文字）。
    pub text: String,
}

/// `post_chat_message` の結果。
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PostChatMessageOutput {
    /// 書いたメッセージの ID（`msg-{番号}`）。
    pub message_id: String,
    /// 本体が受け取った時刻（RFC 3339、時差付き・秒まで）。
    pub sent_at: String,
}

/// `includeReceived` の入力。ないときは偽。真偽でなければエラー。
fn include_received_arg(args: &JsonObject) -> Result<bool, ToolError> {
    match args.get("includeReceived") {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(invalid_argument(
            "includeReceived は true か false で指定してください。",
        )),
    }
}

/// `post_chat_message` の `text` の入力。ない・文字列でなければ空と同じエラー。
fn chat_text_arg(args: &JsonObject) -> Result<&str, ToolError> {
    match args.get("text") {
        Some(Value::String(text)) => Ok(text),
        _ => Err(invalid_argument(TextError::Empty.to_string())),
    }
}

/// `read_chat_messages` の説明。`port` は待ち受けているポート。
pub fn read_chat_messages_description(port: u16) -> String {
    format!(
        "人がアプリのチャットから送った、まだ受け取っていないメッセージを古い順に返し（各メッセージには送ったときに開いていた文書の一覧 openDocuments と人が選んでいた文書の ID focusedDocumentId が付き、text が空のメッセージは「エージェントに知らせる」で送られたもので、その文書で選んでいた範囲 selection が付く。includeReceived が true なら受け取り済みのものとエージェントの返事を含む最新の 100 件）、返したものは受け取り済みになります。同じものは http://127.0.0.1:{port}/events の SSE（同じトークンの Authorization: Bearer）でも届きます。"
    )
}

/// MCP の 1 つのセッションを受け持つハンドラ。
#[derive(Debug, Clone)]
pub struct WithEditorServer {
    registry: Registry,
    sessions: Sessions,
    chat: Chat,
    comments: Comments,
    selection: Selection,
    untitled: Untitled,
    tool_router: ToolRouter<Self>,
}

#[tool_router(router = tool_router)]
impl WithEditorServer {
    /// `port` で待ち受けているサーバのハンドラ（`read_chat_messages`・`list_comments` の説明に `port` の `/events` を
    /// 入れる）。
    pub fn new(
        registry: Registry,
        sessions: Sessions,
        chat: Chat,
        comments: Comments,
        port: u16,
    ) -> Self {
        let mut tool_router = Self::tool_router();
        if let Some(route) = tool_router.map.get_mut("read_chat_messages") {
            route.attr.description = Some(read_chat_messages_description(port).into());
        }
        if let Some(route) = tool_router.map.get_mut("list_comments") {
            route.attr.description = Some(list_comments_description(port).into());
        }
        Self {
            registry,
            sessions,
            chat,
            comments,
            selection: Selection::default(),
            untitled: Untitled::default(),
            tool_router,
        }
    }

    /// `list_documents` の `active`・`focused` を `selection` で決めるハンドラにする。
    fn with_selection(mut self, selection: Selection) -> Self {
        self.selection = selection;
        self
    }

    /// `create_untitled_document` の文書を `untitled` の関数で開くハンドラにする。
    fn with_untitled(mut self, untitled: Untitled) -> Self {
        self.untitled = untitled;
        self
    }

    /// ツールを呼び出したセッション（ID とエージェントの名前）。`extensions` はツールの呼び出しの
    /// `RequestContext::extensions`（rmcp が HTTP のリクエストの `Parts` を入れる）。
    /// `Mcp-Session-Id` がない・接続中のセッションにないときは `None`。
    pub fn caller(&self, extensions: &Extensions) -> Option<Session> {
        let parts = extensions.get::<Parts>()?;
        let id = parts.headers.get(HEADER_SESSION_ID)?.to_str().ok()?;
        self.sessions.get(id)
    }

    /// 入力で指した文書を登録簿から探す。テキスト・表・コメントのツールはすべてここで文書を決める。`documentId` は
    /// 登録簿が振った文書の ID（画面と本体のやりとりの ID と同じ値）と比べる。開いていなければ `NOT_OPEN`。
    fn find(&self, target: &DocumentRef) -> Result<Arc<Document>, ToolError> {
        let (found, given) = match target {
            DocumentRef::Path(path) => (self.registry.find(path), path),
            DocumentRef::Id(id) => (self.registry.find_by_id(id), id),
        };
        found.ok_or_else(|| {
            tool_error(
                ErrorCode::NotOpen,
                format!(
                    "{given} はアプリで開いていません。list_documents で開いている文書を確かめてください。"
                ),
            )
        })
    }

    #[tool(
        description = "アプリで開いている文書の一覧を開いた順に返し、各文書の ID（documentId。文書のパスが変わっても変わらず、どのツールでも path の代わりに使える）・パス・ファイル名・行の数、種類（kind。表の文書の .csv・.tsv なら \"table\"、それ以外は \"text\"）、未保存かどうか（unsaved）、文書の版（version。編集のツールの baseVersion に渡せる）と、人間が選んでいるかどうか（active はその文書のウィンドウで選んでいるタブの文書なら true、focused が true の 1 つの文書は人間が最後に見ていた文書）がわかります。unsaved が true のときディスクのファイルはアプリの内容より古く、保存は人間が行うため、エージェントの編集は人間が保存するまでファイルに書かれません。",
        annotations(read_only_hint = true)
    )]
    fn list_documents(&self) -> Result<Json<ListDocumentsOutput>, ToolError> {
        let selection = self.selection.current();
        let documents = self
            .registry
            .list()
            .iter()
            .map(|document| document_summary(document, &selection))
            .collect();
        Ok(Json(ListDocumentsOutput { documents }))
    }

    #[tool(
        description = "ファイルを作らずに、人間と下書きする名称未設定の文書（Markdown）をアプリの新しいタブに作り、任意の text を最初の本文として入れます。結果の documentId を path の代わりにほかのツールに渡して読み書きでき（list_documents の path は null）、ファイルにする保存は人間が行います。",
        input_schema = schema_for_input::<CreateUntitledDocumentInput>().expect("create_untitled_document の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false)
    )]
    async fn create_untitled_document(
        &self,
        extensions: Extensions,
        args: JsonObject,
    ) -> Result<Json<CreateUntitledDocumentOutput>, ToolError> {
        let text = untitled_text_arg(&args)?;
        let Some(opener) = self.untitled.current() else {
            return Err(untitled_unavailable(UntitledUnavailable::NoWindow));
        };
        let editor = self.editor(&extensions);
        let registry = self.registry.clone();
        let (version_tx, version_rx) = std::sync::mpsc::channel();
        let prepare: UntitledPrepare = Box::new(move |document| {
            let mut state = document.lock();
            if !text.is_empty() {
                let edit = Edit {
                    start: 0,
                    end: 0,
                    insert: text,
                    lead: 0,
                };
                let edit_id = registry.edit_ids().next();
                state.apply_agent_edit(
                    None,
                    edit_id,
                    editor,
                    EditTool::CreateUntitledDocument,
                    &edit,
                );
            }
            let _ = version_tx.send(state.version());
        });
        let document = tokio::task::spawn_blocking(move || opener(prepare))
            .await
            .unwrap_or(Err(UntitledUnavailable::NoWindow))
            .map_err(untitled_unavailable)?;
        let version = version_rx
            .try_recv()
            .unwrap_or_else(|_| document.lock().version());
        Ok(Json(CreateUntitledDocumentOutput {
            document_id: document.id().to_owned(),
            name: document.agent_name(),
            version,
        }))
    }

    #[tool(
        description = "開いている文書の今の内容（保存前の編集を含む）を各行に行番号を付けて返し、startLine・endLine で読む行の範囲を絞れ、unsaved で文書全体が未保存かどうか、version で文書の版がわかり、version を編集のツールの baseVersion に渡すと読んだあとに変わった範囲への書き込みを断れます。unsaved が true のときディスクのファイルはアプリの内容より古く、保存は人間が行うため、エージェントの編集は人間が保存するまでファイルに書かれません。",
        input_schema = schema_for_input::<ReadDocumentInput>().expect("read_document の inputSchema"),
        annotations(read_only_hint = true)
    )]
    fn read_document(&self, args: JsonObject) -> Result<Json<ReadDocumentOutput>, ToolError> {
        let args = ReadDocumentArgs::parse(&args)?;
        let document = self.find(&args.document)?;
        let (content, unsaved, version) = {
            let state = document.lock();
            (state.content(), state.unsaved(), state.version())
        };
        let lines = lines::split(&content);
        let line_count = lines.len();
        let start = args.start_line.unwrap_or(1);
        if start > line_count {
            return Err(invalid_argument(format!(
                "startLine（{start}）が文書の行の数（{line_count}）より大きいです。{line_count} 以下で指定してください。"
            )));
        }
        let end = args.end_line.unwrap_or(line_count).min(line_count);
        let content = lines[start - 1..end]
            .iter()
            .zip(start..)
            .map(|(line, number)| format!("{number}\t{line}"))
            .collect::<Vec<_>>()
            .join("\n");
        Ok(Json(ReadDocumentOutput {
            document_id: document.id().to_owned(),
            path: shown_path(&document),
            line_count,
            content,
            unsaved,
            version,
        }))
    }

    #[tool(
        description = "開いている文書の Markdown の見出しの一覧（目次）を、文書の中の順に返します。各見出しのレベル・文・行・見出しのパスと、文書の版（version。編集のツールの baseVersion に渡せる）がわかります。",
        input_schema = schema_for_input::<GetOutlineInput>().expect("get_outline の inputSchema"),
        annotations(read_only_hint = true)
    )]
    fn get_outline(&self, args: JsonObject) -> Result<Json<GetOutlineOutput>, ToolError> {
        let target = document_arg(&args)?;
        let document = self.find(&target)?;
        if DocumentKind::of(document.path().as_deref()) == DocumentKind::Table {
            return Err(table_has_no_headings(&target.shown(&document)));
        }
        let (content, version) = {
            let state = document.lock();
            (state.content(), state.version())
        };
        let headings = outline::headings(&content)
            .into_iter()
            .map(|heading| OutlineHeading {
                level: heading.level,
                text: heading.text,
                line: heading.line,
                path: heading.path,
            })
            .collect();
        Ok(Json(GetOutlineOutput { headings, version }))
    }

    #[tool(
        description = "開いている表の文書（.csv・.tsv）の今の内容（保存前の編集を含む）を表として読み、行ごとのセルの値を返します。行・列の番号は 1 から数え、1 行目も見出しとして特別に扱わない（ほかの行と同じに数える）。1 回に返すのは最大 1000 行で、startRow・endRow で読む行の範囲を絞れます。閉じない引用符があってもエラーにせず、その行番号を unclosedQuoteLine に返します。version（文書の版）を編集のツールの baseVersion に渡すと、読んだあとに変わった範囲への書き込みを断れます。",
        input_schema = schema_for_input::<ReadTableInput>().expect("read_table の inputSchema"),
        annotations(read_only_hint = true)
    )]
    fn read_table(&self, args: JsonObject) -> Result<Json<ReadTableOutput>, ToolError> {
        let args = ReadTableArgs::parse(&args)?;
        let document = self.find(&args.document)?;
        let path = document.path();
        let Some((path, delimiter)) = path
            .as_deref()
            .and_then(|path| Some((path, Delimiter::for_path(path)?)))
        else {
            return Err(not_a_table(&args.document.shown(&document)));
        };
        let (content, version) = {
            let state = document.lock();
            (state.content(), state.version())
        };
        let table = table::parse(&content, delimiter);
        let row_count = table.row_count();
        let mut output = ReadTableOutput {
            path: path.display().to_string(),
            row_count,
            column_count: table.column_count,
            start_row: None,
            end_row: None,
            rows: Vec::new(),
            truncated: false,
            unclosed_quote_line: table.unclosed_quote_line,
            version,
        };
        if row_count == 0 {
            return Ok(Json(output));
        }
        let start = args.start_row.unwrap_or(1);
        if start > row_count {
            return Err(invalid_argument(format!(
                "startRow（{start}）が表の行の数（{row_count}）より大きいです。{row_count} 以下で指定してください。"
            )));
        }
        let end = args.end_row.unwrap_or(row_count).min(row_count);
        let last = end.min(start + MAX_TABLE_ROWS - 1);
        let mut values = table.values();
        values.truncate(last);
        output.rows = values.split_off(start - 1);
        output.start_row = Some(start);
        output.end_row = Some(last);
        output.truncated = last < end;
        Ok(Json(output))
    }

    /// `target` の文書のロックを取ったまま、今の内容から `plan` で編集を決めて正本に入れ、記録する。
    /// `base_version` があれば、その版のあとのほかの人の変更が書く範囲に重ならないかを確かめてから入れる
    /// （`docs/spec/mcp.md` の「版と重なりの確かめ」）。`plan` がエラー・重なるときは、文書も記録も変えない。
    /// `uses_headings` の編集は表の文書には使えない。
    fn edit(
        &self,
        extensions: &Extensions,
        target: &DocumentRef,
        tool: EditTool,
        uses_headings: bool,
        base_version: Option<u64>,
        plan: impl FnOnce(&str) -> Result<Planned, ToolError>,
    ) -> Result<Json<EditOutput>, ToolError> {
        let document = self.find(target)?;
        if uses_headings && DocumentKind::of(document.path().as_deref()) == DocumentKind::Table {
            return Err(table_has_no_headings(&target.shown(&document)));
        }
        let editor = self.editor(extensions);
        let mut state = document.lock();
        if let Some(base) = base_version
            && base > state.current_version_overall()
        {
            return Err(base_version_too_large(
                base,
                state.version(),
                "read_document",
            ));
        }
        let content = state.content();
        let Planned {
            edit,
            target,
            target_name,
        } = plan(&content)?;
        if let Some(base) = base_version {
            state
                .check_since(base, editor.session_id.as_deref(), target)
                .map_err(|conflict| {
                    conflict_error(conflict, &target_name, base, state.version(), false)
                })?;
        }
        let (start_line, end_line) = edit.lines(&content);
        let edit_id = self.registry.edit_ids().next();
        let path = document.path();
        state.apply_agent_edit(path.as_deref(), edit_id.clone(), editor, tool, &edit);
        Ok(Json(EditOutput {
            edit_id,
            start_line,
            end_line,
            version: state.version(),
        }))
    }

    /// ツールを呼び出したエージェント。セッションの外からの呼び出しなら既定の名前。
    fn editor(&self, extensions: &Extensions) -> Editor {
        match self.caller(extensions) {
            Some(session) => Editor {
                session_id: Some(session.id),
                name: session.name,
                color: session.color,
            },
            None => Editor {
                session_id: None,
                name: crate::session::DEFAULT_AGENT_NAME.to_owned(),
                color: self.sessions.color_for(crate::session::DEFAULT_AGENT_NAME),
            },
        }
    }

    /// 表のツール: `target` の表の文書のロックを取ったまま、今の表から `plan` で照合して変更を決め、正本に
    /// 1 回の変更として入れ、1 つのエージェントの編集として記録する（`docs/spec/mcp.md` の「表のツールの細部」）。
    /// `base_version` があれば、照合のあとに、その版のあとのほかの人の変更が書く範囲に重ならないかを確かめる。
    /// `plan` がエラー・重なるときは、文書も記録も変えない。`editId` と `plan` の結果と、編集を入れたあとの版を返す。
    fn table_edit<T>(
        &self,
        extensions: &Extensions,
        target: &DocumentRef,
        tool: EditTool,
        base_version: Option<u64>,
        plan: impl FnOnce(&Table) -> Result<Plan<T>, ToolError>,
    ) -> Result<(String, T, u64), ToolError> {
        let document = self.find(target)?;
        let path = document.path();
        let Some(delimiter) = path.as_deref().and_then(Delimiter::for_path) else {
            return Err(not_a_table(&target.shown(&document)));
        };
        let editor = self.editor(extensions);
        let mut state = document.lock();
        if let Some(base) = base_version
            && base > state.current_version_overall()
        {
            return Err(base_version_too_large(base, state.version(), "read_table"));
        }
        let table = table::parse(&state.content(), delimiter);
        let Plan {
            changes,
            result,
            targets,
        } = plan(&table)?;
        if let Some(base) = base_version {
            // 言い方ごとの書く範囲を 1 つの並びにし、重なった範囲の番号から言い方に戻す。
            let mut owners = Vec::new();
            let mut ranges = Vec::new();
            for (index, (_, group)) in targets.iter().enumerate() {
                owners.extend(std::iter::repeat_n(index, group.len()));
                ranges.extend(group.iter().cloned());
            }
            state
                .check_since_any(base, editor.session_id.as_deref(), &ranges)
                .map_err(|(hit, conflict)| {
                    let name = owners
                        .get(hit)
                        .map_or("", |&owner| targets[owner].0.as_str());
                    conflict_error(conflict, name, base, state.version(), true)
                })?;
        }
        let edit_id = self.registry.edit_ids().next();
        state.apply_agent_changes(path.as_deref(), edit_id.clone(), editor, tool, &changes);
        Ok((edit_id, result, state.version()))
    }

    #[tool(
        description = "開いている文書の今の本文で oldText にちょうど 1 か所で完全に一致する箇所を newText に置き換えます。一致が 0 か所なら NOT_FOUND、2 か所以上なら AMBIGUOUS になり、文書は変わりません。baseVersion にその文書の読み取りで返った version を渡すと、その版のあとにほかの人が変えた範囲に重なるときは何も書かずに CONFLICT になります。",
        input_schema = schema_for_input::<ReplaceTextInput>().expect("replace_text の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = true, idempotent_hint = false)
    )]
    fn replace_text(
        &self,
        extensions: Extensions,
        args: JsonObject,
    ) -> Result<Json<EditOutput>, ToolError> {
        let args = ReplaceTextArgs::parse(&args)?;
        self.edit(
            &extensions,
            &args.document,
            EditTool::ReplaceText,
            false,
            args.base_version,
            |content| {
                let edit = edit::replace_text(content, &args.old_text, &args.new_text)
                    .map_err(|e| edit_error(e, ""))?;
                let target = edit.start..edit.end;
                Ok(Planned::new(edit, target, "oldText に一致した範囲"))
            },
        )
    }

    #[tool(
        description = "開いている文書に text を入れます。位置は before・after（ちょうど 1 か所に一致するテキストの直前・直後）、at（\"start\"・\"end\"）、sectionEnd（見出しのパスの節の本文の末尾）のうちちょうど 1 つで指定します。baseVersion にその文書の読み取りで返った version を渡すと、その版のあとにほかの人が変えた範囲に重なるときは何も書かずに CONFLICT になります。",
        input_schema = schema_for_input::<InsertTextInput>().expect("insert_text の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false)
    )]
    fn insert_text(
        &self,
        extensions: Extensions,
        args: JsonObject,
    ) -> Result<Json<EditOutput>, ToolError> {
        let args = InsertTextArgs::parse(&args)?;
        let uses_headings = matches!(args.position, Position::SectionEnd(_));
        self.edit(
            &extensions,
            &args.document,
            EditTool::InsertText,
            uses_headings,
            args.base_version,
            |content| {
                let error = |e| edit_error(e, &args.heading);
                let edit = edit::insert_text(content, &args.position, &args.text).map_err(error)?;
                let at = edit.start;
                let (target, name) = match &args.position {
                    Position::Before(anchor) => {
                        (at..at + anchor.len(), "before に一致した範囲".to_owned())
                    }
                    Position::After(anchor) => {
                        (at - anchor.len()..at, "after に一致した範囲".to_owned())
                    }
                    Position::Start => (at..at, "文書の先頭".to_owned()),
                    Position::End => (at..at, "文書の末尾".to_owned()),
                    Position::SectionEnd(query) => {
                        let path = edit::section_path(content, query).map_err(error)?;
                        (at..at, format!("節「{path}」の末尾"))
                    }
                };
                Ok(Planned::new(edit, target, name))
            },
        )
    }

    #[tool(
        description = "開いている文書の見出し（見出しのパスの全体か末尾の部分。例 \"企画 > リスク\"・\"リスク\"）の節の本文を content に置き換えます。見出しの行は残ります。baseVersion にその文書の読み取りで返った version を渡すと、その版のあとにほかの人が変えた範囲に重なるときは何も書かずに CONFLICT になります。",
        input_schema = schema_for_input::<ReplaceSectionInput>().expect("replace_section の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = true, idempotent_hint = false)
    )]
    fn replace_section(
        &self,
        extensions: Extensions,
        args: JsonObject,
    ) -> Result<Json<EditOutput>, ToolError> {
        let args = ReplaceSectionArgs::parse(&args)?;
        self.edit(
            &extensions,
            &args.document,
            EditTool::ReplaceSection,
            true,
            args.base_version,
            |content| {
                let error = |e| edit_error(e, &args.heading);
                let edit =
                    edit::replace_section(content, &args.query, &args.content).map_err(error)?;
                let path = edit::section_path(content, &args.query).map_err(error)?;
                let target = edit.start..edit.end;
                Ok(Planned::new(edit, target, format!("節「{path}」の本文")))
            },
        )
    }

    #[tool(
        description = "開いている表の文書（.csv・.tsv）のセルを value に書き換えます。行・列の番号は read_table で読んだ番号（1 から）で、指した場所の今の値の照合が要るため、各セルの今の値を oldValue に渡し、1 つでも違えば何も書かずに VALUE_MISMATCH を返します。baseVersion にその文書の読み取りで返った version を渡すと、その版のあとにほかの人が変えた範囲に重なるときは何も書かずに CONFLICT になります。",
        input_schema = schema_for_input::<SetCellsInput>().expect("set_cells の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = true, idempotent_hint = false)
    )]
    fn set_cells(
        &self,
        extensions: Extensions,
        args: JsonObject,
    ) -> Result<Json<RowsEditOutput>, ToolError> {
        let args = SetCellsArgs::parse(&args)?;
        let (edit_id, (start_row, end_row), version) = self.table_edit(
            &extensions,
            &args.document,
            EditTool::SetCells,
            args.base_version,
            |t| args.plan(t),
        )?;
        Ok(Json(RowsEditOutput {
            edit_id,
            start_row,
            end_row,
            version,
        }))
    }

    #[tool(
        description = "開いている表の文書（.csv・.tsv）に rows の行を入れます（列を足すときは insert_columns を使う）。位置は at（\"start\"・\"end\"）か before・after（{row, values}）のちょうど 1 つで、行・列の番号は read_table で読んだ番号（1 から）で、指した場所の今の値の照合が要るため、指した行の今の値の並びを values に渡します。baseVersion にその文書の読み取りで返った version を渡すと、その版のあとにほかの人が変えた範囲に重なるときは何も書かずに CONFLICT になります。",
        input_schema = schema_for_input::<InsertRowsInput>().expect("insert_rows の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false)
    )]
    fn insert_rows(
        &self,
        extensions: Extensions,
        args: JsonObject,
    ) -> Result<Json<RowsEditOutput>, ToolError> {
        let args = InsertRowsArgs::parse(&args)?;
        let (edit_id, (start_row, end_row), version) = self.table_edit(
            &extensions,
            &args.document,
            EditTool::InsertRows,
            args.base_version,
            |t| args.plan(t),
        )?;
        Ok(Json(RowsEditOutput {
            edit_id,
            start_row,
            end_row,
            version,
        }))
    }

    #[tool(
        description = "開いている表の文書（.csv・.tsv）の行を消します。行・列の番号は read_table で読んだ番号（1 から）で、指した場所の今の値の照合が要るため、各行の番号（row）と今の値の並び（values）を渡し、1 つでも違えば何も消さずに VALUE_MISMATCH を返します。baseVersion にその文書の読み取りで返った version を渡すと、その版のあとにほかの人が変えた範囲に重なるときは何も書かずに CONFLICT になります。",
        input_schema = schema_for_input::<DeleteRowsInput>().expect("delete_rows の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = true, idempotent_hint = false)
    )]
    fn delete_rows(
        &self,
        extensions: Extensions,
        args: JsonObject,
    ) -> Result<Json<DeleteEditOutput>, ToolError> {
        let args = DeleteRowsArgs::parse(&args)?;
        let (edit_id, deleted_count, version) = self.table_edit(
            &extensions,
            &args.document,
            EditTool::DeleteRows,
            args.base_version,
            |t| args.plan(t),
        )?;
        Ok(Json(DeleteEditOutput {
            edit_id,
            deleted_count,
            version,
        }))
    }

    #[tool(
        description = "開いている表の文書（.csv・.tsv）に columns の列（各列は 1 行目から下への値）を入れます（行を足すときは insert_rows を使う）。位置は at（\"start\"・\"end\"）か before・after（{column, firstRowValue}）のちょうど 1 つで、行・列の番号は read_table で読んだ番号（1 から）で、指した場所の今の値の照合が要るため、指した列の 1 行目の今の値を firstRowValue に渡します。baseVersion にその文書の読み取りで返った version を渡すと、その版のあとにほかの人が変えた範囲に重なるときは何も書かずに CONFLICT になります。",
        input_schema = schema_for_input::<InsertColumnsInput>().expect("insert_columns の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false)
    )]
    fn insert_columns(
        &self,
        extensions: Extensions,
        args: JsonObject,
    ) -> Result<Json<ColumnsEditOutput>, ToolError> {
        let args = InsertColumnsArgs::parse(&args)?;
        let (edit_id, (start_column, end_column), version) = self.table_edit(
            &extensions,
            &args.document,
            EditTool::InsertColumns,
            args.base_version,
            |t| args.plan(t),
        )?;
        Ok(Json(ColumnsEditOutput {
            edit_id,
            start_column,
            end_column,
            version,
        }))
    }

    #[tool(
        description = "開いている表の文書（.csv・.tsv）の列を消します。行・列の番号は read_table で読んだ番号（1 から）で、指した場所の今の値の照合が要るため、各列の番号（column）と 1 行目の今の値（firstRowValue）を渡し、1 つでも違えば何も消さずに VALUE_MISMATCH を返します。baseVersion にその文書の読み取りで返った version を渡すと、その版のあとにほかの人が変えた範囲に重なるときは何も書かずに CONFLICT になります。",
        input_schema = schema_for_input::<DeleteColumnsInput>().expect("delete_columns の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = true, idempotent_hint = false)
    )]
    fn delete_columns(
        &self,
        extensions: Extensions,
        args: JsonObject,
    ) -> Result<Json<DeleteEditOutput>, ToolError> {
        let args = DeleteColumnsArgs::parse(&args)?;
        let (edit_id, deleted_count, version) = self.table_edit(
            &extensions,
            &args.document,
            EditTool::DeleteColumns,
            args.base_version,
            |t| args.plan(t),
        )?;
        Ok(Json(DeleteEditOutput {
            edit_id,
            deleted_count,
            version,
        }))
    }

    // 説明は待ち受けているポートを入れたものに `new` で差し替える。
    #[tool(
        description = "人がアプリのチャットから送った、まだ受け取っていないメッセージを返します。",
        input_schema = schema_for_input::<ReadChatMessagesInput>().expect("read_chat_messages の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false)
    )]
    fn read_chat_messages(
        &self,
        args: JsonObject,
    ) -> Result<Json<ReadChatMessagesOutput>, ToolError> {
        let include_received = include_received_arg(&args)?;
        let read = self.chat.read(include_received);
        Ok(Json(ReadChatMessagesOutput {
            messages: read.messages,
            has_more: read.has_more,
        }))
    }

    #[tool(
        description = "人のメッセージへの返事を、呼んだエージェントの名前でアプリのチャットに書きます（文書は変えず、/events の SSE にも流れません）。",
        input_schema = schema_for_input::<PostChatMessageInput>().expect("post_chat_message の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false)
    )]
    fn post_chat_message(
        &self,
        extensions: Extensions,
        args: JsonObject,
    ) -> Result<Json<PostChatMessageOutput>, ToolError> {
        let text = chat_text_arg(&args)?;
        let name = self.editor(&extensions).name;
        let message = self
            .chat
            .post_agent(text, &name)
            .map_err(|e| invalid_argument(e.to_string()))?;
        Ok(Json(PostChatMessageOutput {
            message_id: message.message_id,
            sent_at: message.sent_at,
        }))
    }

    // 説明は待ち受けているポートを入れたものに `new` で差し替える。
    #[tool(
        description = "開いている文書の本文の範囲に付いたコメントのスレッドを返します。",
        input_schema = schema_for_input::<ListCommentsInput>().expect("list_comments の inputSchema"),
        annotations(read_only_hint = true)
    )]
    fn list_comments(&self, args: JsonObject) -> Result<Json<ListCommentsOutput>, ToolError> {
        let args = ListCommentsArgs::parse(&args)?;
        let document = args
            .document
            .as_ref()
            .map(|target| self.find(target))
            .transpose()?;
        Ok(Json(ListCommentsOutput {
            threads: self.comments.list(document.as_ref(), args.include_resolved),
        }))
    }

    #[tool(
        description = "開いている文書の本文で anchorText にちょうど 1 か所一致した範囲に、text を最初のコメントとして呼んだエージェントの名前でコメントのスレッドを付けます。本文は変えず（version も進まず）、エージェントの編集としても記録しません。",
        input_schema = schema_for_input::<AddCommentInput>().expect("add_comment の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false)
    )]
    fn add_comment(
        &self,
        extensions: Extensions,
        args: JsonObject,
    ) -> Result<Json<AddCommentOutput>, ToolError> {
        let args = AddCommentArgs::parse(&args)?;
        let document = self.find(&args.document)?;
        let name = self.editor(&extensions).name;
        let added = self
            .comments
            .add_agent(&document, &args.anchor_text, &args.text, &name)
            .map_err(|e| e.to_string())?;
        Ok(Json(AddCommentOutput {
            thread_id: added.thread.thread_id,
            comment_id: added.comment_id,
            start_line: added.thread.start_line,
            end_line: added.thread.end_line,
        }))
    }

    #[tool(
        description = "threadId のコメントのスレッドの最後に、text を呼んだエージェントの名前で返信として足します（本文は変えません）。解決済みのスレッドは返信で開き直ります。",
        input_schema = schema_for_input::<ReplyCommentInput>().expect("reply_comment の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false)
    )]
    fn reply_comment(
        &self,
        extensions: Extensions,
        args: JsonObject,
    ) -> Result<Json<ReplyCommentOutput>, ToolError> {
        let args = ReplyCommentArgs::parse(&args)?;
        let name = self.editor(&extensions).name;
        let replied = self
            .comments
            .reply_agent(&args.thread_id, &args.text, &name)
            .map_err(|e| e.to_string())?;
        Ok(Json(ReplyCommentOutput {
            comment_id: replied.comment_id,
            state: replied.thread.state,
        }))
    }

    #[tool(
        description = "threadId のコメントのスレッドを解決します（本文は変えません。解決済みなら何も変えずに成功します）。解決済みのスレッドは list_comments の includeResolved: true で読めます。",
        input_schema = schema_for_input::<ResolveCommentInput>().expect("resolve_comment の inputSchema"),
        annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = true)
    )]
    fn resolve_comment(
        &self,
        extensions: Extensions,
        args: JsonObject,
    ) -> Result<Json<ResolveCommentOutput>, ToolError> {
        let thread_id = thread_id_arg(&args)?;
        let name = self.editor(&extensions).name;
        let thread = self
            .comments
            .resolve_agent(&thread_id, &name)
            .map_err(|e| e.to_string())?;
        Ok(Json(ResolveCommentOutput {
            thread_id: thread.thread_id,
            state: thread.state,
        }))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for WithEditorServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")))
    }
}

/// [`McpServer`] の作り方。
#[derive(Debug, Clone)]
pub struct McpOptions {
    /// リクエストのないまま、この時間たったセッションを終える。
    pub idle_timeout: Duration,
    /// チャットの時刻とイベントの流れの `: ping` の間隔に使う時計。
    pub clock: Arc<dyn Clock>,
}

impl Default for McpOptions {
    fn default() -> Self {
        Self {
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            clock: Arc::new(SystemClock),
        }
    }
}

/// MCP サーバ。開いている文書の登録簿・今のトークン・接続中のセッション・チャット・コメントを持つ。複製しても同じものを指す。
#[derive(Debug, Clone)]
pub struct McpServer {
    registry: Registry,
    token: Arc<RwLock<String>>,
    sessions: Sessions,
    session_manager: Arc<TrackedSessionManager>,
    chat: Chat,
    comments: Comments,
    selection: Selection,
    untitled: Untitled,
}

impl McpServer {
    /// `token` を受け付ける MCP サーバを作る。ツールは `registry` の文書を扱う。
    pub fn new(registry: Registry, token: impl Into<String>) -> Self {
        Self::with_idle_timeout(registry, token, DEFAULT_IDLE_TIMEOUT)
    }

    /// リクエストのないまま `idle_timeout` たったセッションを終える MCP サーバを作る。
    pub fn with_idle_timeout(
        registry: Registry,
        token: impl Into<String>,
        idle_timeout: Duration,
    ) -> Self {
        Self::with_options(
            registry,
            token,
            McpOptions {
                idle_timeout,
                ..McpOptions::default()
            },
        )
    }

    /// `options` で MCP サーバを作る。
    pub fn with_options(registry: Registry, token: impl Into<String>, options: McpOptions) -> Self {
        let sessions = Sessions::new();
        let mut local = LocalSessionManager::default();
        local.session_config.keep_alive = Some(options.idle_timeout);
        let chat = Chat::new(options.clock);
        let comments = Comments::new(registry.clone(), chat.clone());
        Self {
            registry,
            token: Arc::new(RwLock::new(token.into())),
            session_manager: Arc::new(TrackedSessionManager::new(local, sessions.clone())),
            sessions,
            chat,
            comments,
            selection: Selection::default(),
            untitled: Untitled::default(),
        }
    }

    /// `list_documents` の `active`・`focused` を、呼ばれるたびに `source` で決める（すでにあるセッションにも効く）。
    /// 入れるまでは、どの文書も `active`・`focused` が `false`。
    pub fn set_selection_source(&self, source: SelectionSource) {
        self.selection.set(source);
    }

    /// `create_untitled_document` の文書を `opener` で開く（すでにあるセッションにも効く）。入れるまでは、
    /// `create_untitled_document` は `UNAVAILABLE`（文書のウィンドウを開けない）になる。
    pub fn set_untitled_opener(&self, opener: UntitledOpener) {
        self.untitled.set(opener);
    }

    /// 接続中のセッション。
    pub fn sessions(&self) -> &Sessions {
        &self.sessions
    }

    /// チャットの履歴とイベントの流れ。
    pub fn chat(&self) -> &Chat {
        &self.chat
    }

    /// コメントのスレッドの操作の入口（人の操作と MCP のツール）。
    pub fn comments(&self) -> &Comments {
        &self.comments
    }

    /// トークンを `token` に替え、その時点のすべてのセッションとイベントの流れの接続を終える。
    /// 替えた直後のリクエストから、新しいトークンだけを受け付ける。
    pub async fn replace_token(&self, token: impl Into<String>) {
        *self.token.write().unwrap_or_else(|e| e.into_inner()) = token.into();
        self.chat.disconnect_all();
        self.end_all_sessions().await;
    }

    pub(crate) async fn end_all_sessions(&self) {
        for session in self.sessions.list() {
            let id: SessionId = session.id.into();
            // 閉じるのに失敗しても、一覧からは消す（`close_session` が一覧から消す）。
            let _ = self.session_manager.close_session(&id).await;
        }
    }

    /// `port` で待ち受けるときの axum の Router を作る。`/mcp` で Streamable HTTP を、`/events` でイベントの流れを、
    /// `/hooks/claude-code/pre-tool-use` でフックの問い合わせを受け付け、どのパスも先に接続の検査をする。`cancellation_token` が取り消されたら、イベントの流れの接続も切る。
    pub fn router(&self, port: u16, cancellation_token: CancellationToken) -> Router {
        let registry = self.registry.clone();
        let hook_registry = self.registry.clone();
        let sessions = self.sessions.clone();
        let chat = self.chat.clone();
        let comments = self.comments.clone();
        let selection = self.selection.clone();
        let untitled = self.untitled.clone();
        let events_chat = self.chat.clone();
        let events_shutdown = cancellation_token.clone();
        let service: StreamableHttpService<WithEditorServer, TrackedSessionManager> =
            StreamableHttpService::new(
                move || {
                    Ok(WithEditorServer::new(
                        registry.clone(),
                        sessions.clone(),
                        chat.clone(),
                        comments.clone(),
                        port,
                    )
                    .with_selection(selection.clone())
                    .with_untitled(untitled.clone()))
                },
                self.session_manager.clone(),
                // Host・Origin は access で検査する（rmcp の検査はポートと大文字・小文字の扱いが SPEC と違う）。
                StreamableHttpServerConfig::default()
                    .disable_allowed_hosts()
                    .with_cancellation_token(cancellation_token),
            );
        Router::new()
            .route_service("/mcp", service)
            .route(
                "/events",
                any(move |method: Method, headers: HeaderMap| {
                    events::handle(
                        events_chat.clone(),
                        events_shutdown.clone(),
                        method,
                        headers,
                    )
                }),
            )
            .route(
                hook::PATH,
                any(move |method: Method, body: axum::body::Body| {
                    hook::handle(hook_registry.clone(), method, body)
                }),
            )
            .fallback(|| async { StatusCode::NOT_FOUND })
            .layer(middleware::from_fn_with_state(
                Access::new(port, self.token.clone()),
                access::guard,
            ))
    }

    /// `listener` で MCP サーバを動かし、`cancellation_token` が取り消されるまで待ち受ける。
    /// 止まったら、すべてのセッションを終える。
    pub async fn serve(
        &self,
        listener: TcpListener,
        cancellation_token: CancellationToken,
    ) -> std::io::Result<()> {
        let port = listener.local_addr()?.port();
        let app = self.router(port, cancellation_token.child_token());
        let result = axum::serve(listener, app)
            .with_graceful_shutdown(async move { cancellation_token.cancelled_owned().await })
            .await;
        self.end_all_sessions().await;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TEST_PORT: u16 = 39217;

    fn test_chat() -> Chat {
        Chat::new(Arc::new(crate::clock::ManualClock::at(
            "2026-11-29T10:15:30+09:00",
        )))
    }

    /// `registry`・`sessions`・`chat` のハンドラ。コメントは `registry` と `chat` で作る。
    fn test_server(registry: Registry, sessions: Sessions, chat: Chat) -> WithEditorServer {
        let comments = Comments::new(registry.clone(), chat.clone());
        WithEditorServer::new(registry, sessions, chat, comments, TEST_PORT)
    }

    fn object(value: Value) -> JsonObject {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn get_info_names_the_server_and_enables_tools() {
        let info = test_server(Registry::new(), Sessions::new(), test_chat()).get_info();

        assert_eq!(info.server_info.name, SERVER_NAME);
        assert!(info.capabilities.tools.is_some());
    }

    fn extensions_with_session_id(id: Option<&str>) -> Extensions {
        let mut request = axum::http::Request::builder();
        if let Some(id) = id {
            request = request.header(HEADER_SESSION_ID, id);
        }
        let (parts, ()) = request.body(()).unwrap().into_parts();
        let mut extensions = Extensions::new();
        extensions.insert(parts);
        extensions
    }

    #[test]
    fn caller_is_the_session_of_the_request() {
        let sessions = Sessions::new();
        sessions.start("a", Some("claude-code"));
        let b = sessions.start("b", Some("claude-code"));
        let server = test_server(Registry::new(), sessions, test_chat());

        assert_eq!(
            server.caller(&extensions_with_session_id(Some("b"))),
            Some(b)
        );
        assert_eq!(
            server
                .caller(&extensions_with_session_id(Some("b")))
                .map(|s| s.name),
            Some("claude-code #2".to_owned())
        );
        assert_eq!(server.caller(&extensions_with_session_id(Some("x"))), None);
        assert_eq!(server.caller(&extensions_with_session_id(None)), None);
        assert_eq!(server.caller(&Extensions::new()), None);
    }

    #[test]
    fn tools_have_descriptions_and_output_schemas() {
        let tools = test_server(Registry::new(), Sessions::new(), test_chat())
            .tool_router
            .list_all();
        let mut names: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
        names.sort();

        assert_eq!(
            names,
            [
                "add_comment",
                "create_untitled_document",
                "delete_columns",
                "delete_rows",
                "get_outline",
                "insert_columns",
                "insert_rows",
                "insert_text",
                "list_comments",
                "list_documents",
                "post_chat_message",
                "read_chat_messages",
                "read_document",
                "read_table",
                "replace_section",
                "replace_text",
                "reply_comment",
                "resolve_comment",
                "set_cells"
            ]
        );
        let list_comments = tools.iter().find(|t| t.name == "list_comments").unwrap();
        let list_comments_text = list_comments.description.as_deref().unwrap();
        assert!(list_comments_text.contains("http://127.0.0.1:39217/events"));
        assert!(list_comments_text.contains("comment.added"));
        let chat = tools
            .iter()
            .find(|t| t.name == "read_chat_messages")
            .unwrap();
        assert!(
            chat.description
                .as_deref()
                .unwrap()
                .contains("http://127.0.0.1:39217/events")
        );
        // chat.md: 本文なしのメッセージの selection を説明に書く。
        assert!(chat.description.as_deref().unwrap().contains("selection"));
        for tool in &tools {
            assert!(tool.description.as_ref().is_some_and(|d| !d.is_empty()));
            assert!(
                tool.output_schema.is_some(),
                "{} の outputSchema",
                tool.name
            );
        }
        let read = tools.iter().find(|t| t.name == "read_document").unwrap();
        assert!(read.input_schema["properties"]["startLine"].is_object());
        let required = |name: &str| {
            let tool = tools.iter().find(|t| t.name == name).unwrap();
            let mut required: Vec<String> = match tool.input_schema.get("required") {
                Some(value) => serde_json::from_value(value.clone()).unwrap(),
                None => Vec::new(),
            };
            required.sort();
            required
        };
        assert!(required("read_document").is_empty());
        assert_eq!(required("replace_text"), ["newText", "oldText"]);
        assert_eq!(required("insert_text"), ["text"]);
        assert_eq!(required("replace_section"), ["content", "heading"]);
        assert_eq!(required("post_chat_message"), ["text"]);
        assert_eq!(required("add_comment"), ["anchorText", "text"]);
        assert_eq!(required("reply_comment"), ["text", "threadId"]);
        assert_eq!(required("resolve_comment"), ["threadId"]);
        // MCP-090: 文書を受けるツールは、必須でない path・documentId（string）を受け、説明に「どちらか 1 つ」を書く。
        for name in [
            "read_document",
            "get_outline",
            "replace_text",
            "insert_text",
            "replace_section",
            "read_table",
            "set_cells",
            "insert_rows",
            "delete_rows",
            "insert_columns",
            "delete_columns",
            "list_comments",
            "add_comment",
        ] {
            let tool = tools.iter().find(|t| t.name == name).unwrap();
            for field in ["path", "documentId"] {
                let property = &tool.input_schema["properties"][field];
                assert!(
                    property["type"]
                        .as_array()
                        .is_some_and(|types| types.contains(&json!("string"))),
                    "{name} の {field}: {property}"
                );
                assert!(
                    property["description"]
                        .as_str()
                        .is_some_and(|d| d.contains("path か documentId のどちらか 1 つ")),
                    "{name} の {field} の説明"
                );
                assert!(!required(name).contains(&field.to_owned()), "{name}");
            }
        }
        let table = tools.iter().find(|t| t.name == "read_table").unwrap();
        assert!(table.input_schema["properties"]["startRow"].is_object());
        assert!(table.input_schema["properties"]["endRow"].is_object());
        assert!(
            table
                .description
                .as_ref()
                .unwrap()
                .contains("行・列の番号は 1 から数え、1 行目も見出しとして特別に扱わない")
        );
        let list = tools.iter().find(|t| t.name == "list_documents").unwrap();
        let summary = &list.output_schema.as_ref().unwrap();
        assert!(
            serde_json::to_string(summary).unwrap().contains("\"kind\""),
            "list_documents の outputSchema に kind"
        );
        // MCP-057: unsaved は boolean で必須。
        let list_schema = serde_json::Value::Object(list.output_schema.as_deref().unwrap().clone());
        let summary_ref = list_schema["properties"]["documents"]["items"]["$ref"]
            .as_str()
            .and_then(|r| r.rsplit('/').next())
            .expect("documents の各要素の $ref");
        let item = list_schema
            .get("$defs")
            .or_else(|| list_schema.get("definitions"))
            .and_then(|defs| defs.get(summary_ref))
            .expect("DocumentSummary の定義");
        assert_eq!(item["properties"]["unsaved"]["type"], "boolean");
        assert!(
            item["required"]
                .as_array()
                .unwrap()
                .contains(&json!("unsaved"))
        );
        // MCP-090: documentId は string で必須（list_documents の各要素と read_document の最上位）。
        assert_eq!(item["properties"]["documentId"]["type"], "string");
        assert!(
            item["required"]
                .as_array()
                .unwrap()
                .contains(&json!("documentId"))
        );
        let read_output = serde_json::Value::Object(read.output_schema.as_deref().unwrap().clone());
        assert_eq!(read_output["properties"]["documentId"]["type"], "string");
        assert!(
            read_output["required"]
                .as_array()
                .unwrap()
                .contains(&json!("documentId"))
        );
        assert!(list.description.as_deref().unwrap().contains(
            "documentId。文書のパスが変わっても変わらず、どのツールでも path の代わりに使える"
        ));
        // MCP-084: active・focused は boolean で必須。
        for field in ["active", "focused"] {
            assert_eq!(item["properties"][field]["type"], "boolean", "{field}");
            assert!(
                item["required"].as_array().unwrap().contains(&json!(field)),
                "{field} は必須"
            );
        }
        // chat.md: read_chat_messages の openDocuments の要素は list_documents の要素から version・active・focused
        // を除き、documentId を足したもの。
        let chat = tools
            .iter()
            .find(|t| t.name == "read_chat_messages")
            .unwrap();
        let chat_schema = serde_json::Value::Object(chat.output_schema.as_deref().unwrap().clone());
        let chat_defs = chat_schema
            .get("$defs")
            .or_else(|| chat_schema.get("definitions"))
            .expect("read_chat_messages の outputSchema の定義");
        let open_document = &chat_defs["OpenDocument"];
        let mut open_keys: Vec<&str> = open_document["properties"]
            .as_object()
            .expect("OpenDocument の properties")
            .keys()
            .map(String::as_str)
            .collect();
        open_keys.sort_unstable();
        assert_eq!(
            open_keys,
            ["documentId", "kind", "lineCount", "name", "path", "unsaved"]
        );
        // chat.md: 本文なしのメッセージの selection は {startLine, startColumn, endLine, endColumn, text}。
        let mut selection_keys: Vec<&str> = chat_defs["ChatSelection"]["properties"]
            .as_object()
            .expect("ChatSelection の properties")
            .keys()
            .map(String::as_str)
            .collect();
        selection_keys.sort_unstable();
        assert_eq!(
            selection_keys,
            ["endColumn", "endLine", "startColumn", "startLine", "text"]
        );
        assert!(
            chat_defs["ChatMessage"]["properties"]
                .as_object()
                .expect("ChatMessage の properties")
                .contains_key("selection")
        );
        let read_schema = serde_json::Value::Object(read.output_schema.as_deref().unwrap().clone());
        assert_eq!(read_schema["properties"]["unsaved"]["type"], "boolean");
        assert!(
            read_schema["required"]
                .as_array()
                .unwrap()
                .contains(&json!("unsaved"))
        );
        assert_eq!(required("set_cells"), ["cells"]);
        assert_eq!(required("insert_rows"), ["rows"]);
        assert_eq!(required("delete_rows"), ["rows"]);
        assert_eq!(required("insert_columns"), ["columns"]);
        assert_eq!(required("delete_columns"), ["columns"]);
        let description = |name: &str| {
            tools
                .iter()
                .find(|t| t.name == name)
                .unwrap()
                .description
                .as_ref()
                .unwrap()
                .to_string()
        };
        for name in [
            "set_cells",
            "insert_rows",
            "delete_rows",
            "insert_columns",
            "delete_columns",
        ] {
            assert!(
                description(name).contains(
                    "行・列の番号は read_table で読んだ番号（1 から）で、指した場所の今の値の照合が要る"
                ),
                "{name} の説明"
            );
        }
        for name in ["list_documents", "read_document"] {
            let text = description(name);
            assert!(text.contains("unsaved"), "{name} の説明に unsaved");
            assert!(
                text.contains("保存は人間が行う"),
                "{name} の説明に保存は人間"
            );
        }
        // MCP-065: version は integer で必須、baseVersion は必須でない integer。
        let schema_of = |schema: &JsonObject| serde_json::Value::Object(schema.clone());
        let summary_version = &item["properties"]["version"];
        assert_eq!(summary_version["type"], "integer");
        assert!(
            item["required"]
                .as_array()
                .unwrap()
                .contains(&json!("version"))
        );
        for name in [
            "read_document",
            "get_outline",
            "replace_text",
            "insert_text",
            "replace_section",
            "read_table",
            "set_cells",
            "insert_rows",
            "delete_rows",
            "insert_columns",
            "delete_columns",
        ] {
            let tool = tools.iter().find(|t| t.name == name).unwrap();
            let output = schema_of(tool.output_schema.as_deref().unwrap());
            assert_eq!(output["properties"]["version"]["type"], "integer", "{name}");
            assert!(
                output["required"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("version")),
                "{name} の version は必須"
            );
        }
        for name in [
            "replace_text",
            "insert_text",
            "replace_section",
            "set_cells",
            "insert_rows",
            "delete_rows",
            "insert_columns",
            "delete_columns",
        ] {
            let tool = tools.iter().find(|t| t.name == name).unwrap();
            let base = &tool.input_schema["properties"]["baseVersion"];
            assert!(
                base["type"] == "integer" || base["type"] == json!(["integer", "null"]),
                "{name} の baseVersion: {base}"
            );
            assert!(!required(name).contains(&"baseVersion".to_owned()));
            let text = description(name);
            assert!(text.contains("baseVersion"), "{name} の説明");
            assert!(text.contains("CONFLICT"), "{name} の説明");
            assert!(
                text.contains("その文書の読み取りで返った version"),
                "{name} の説明"
            );
        }
        for name in ["read_document", "read_table"] {
            let read_text = description(name);
            assert!(
                read_text.contains("version") && read_text.contains("baseVersion"),
                "{name} の説明"
            );
        }
        assert!(description("insert_rows").contains("列を足すときは insert_columns を使う"));
        assert!(description("insert_columns").contains("行を足すときは insert_rows を使う"));
        let insert = tools.iter().find(|t| t.name == "insert_text").unwrap();
        for name in POSITION_NAMES {
            assert!(
                insert.input_schema["properties"][name].is_object(),
                "insert_text の {name}"
            );
        }
    }

    #[test]
    fn replace_text_args_normalize_crlf_and_reject_empty_old_text() {
        let args = ReplaceTextArgs::parse(&object(
            json!({"path": "/a.md", "oldText": "x\r\ny", "newText": "a\r\nb"}),
        ))
        .unwrap();

        assert_eq!(
            args,
            ReplaceTextArgs {
                document: DocumentRef::Path("/a.md".into()),
                old_text: "x\ny".into(),
                new_text: "a\nb".into(),
                base_version: None,
            }
        );
        let error = |value| ReplaceTextArgs::parse(&object(value)).unwrap_err();
        assert_eq!(
            error(json!({"path": "/a.md", "oldText": "", "newText": "x"})),
            "INVALID_ARGUMENT: oldText は空にできません。"
        );
        assert_eq!(
            error(json!({"path": "/a.md", "oldText": "x"})),
            "INVALID_ARGUMENT: newText がありません。"
        );
        assert!(
            error(json!({"path": "/a.md", "oldText": 1, "newText": "x"}))
                .starts_with("INVALID_ARGUMENT: oldText は文字列で")
        );
        assert!(
            ReplaceTextArgs::parse(&object(
                json!({"path": "/a.md", "oldText": "x", "newText": ""})
            ))
            .is_ok()
        );
    }

    #[test]
    fn insert_text_args_take_exactly_one_position() {
        let parse = |value| InsertTextArgs::parse(&object(value));
        let position = |value| parse(value).unwrap().position;

        assert_eq!(
            position(json!({"path": "/a.md", "text": "t", "before": "a\r\n"})),
            Position::Before("a\n".into())
        );
        assert_eq!(
            position(json!({"path": "/a.md", "text": "t", "after": "a"})),
            Position::After("a".into())
        );
        assert_eq!(
            position(json!({"path": "/a.md", "text": "t", "at": "start"})),
            Position::Start
        );
        assert_eq!(
            position(json!({"path": "/a.md", "text": "t", "at": "end", "before": null})),
            Position::End
        );
        let section =
            parse(json!({"path": "/a.md", "text": "t", "sectionEnd": " 企画 > 目的"})).unwrap();
        assert_eq!(
            section.position,
            Position::SectionEnd(HeadingQuery::parse("企画 > 目的").unwrap())
        );
        assert_eq!(section.heading, " 企画 > 目的");
    }

    #[test]
    fn insert_text_args_reject_bad_positions() {
        let error = |value| InsertTextArgs::parse(&object(value)).unwrap_err();

        assert_eq!(
            error(json!({"path": "/a.md", "text": "t", "before": "a", "at": "end"})),
            "INVALID_ARGUMENT: before と at を同時に指定できません。位置はちょうど 1 つにしてください。"
        );
        assert!(
            error(json!({"path": "/a.md", "text": "t"}))
                .starts_with("INVALID_ARGUMENT: 位置がありません。")
        );
        assert_eq!(
            error(json!({"path": "/a.md", "text": "t", "at": "middle"})),
            "INVALID_ARGUMENT: at は \"start\" か \"end\" で指定してください: \"middle\""
        );
        assert_eq!(
            error(json!({"path": "/a.md", "text": "t", "after": ""})),
            "INVALID_ARGUMENT: after は空にできません。"
        );
        assert_eq!(
            error(json!({"path": "/a.md", "text": "", "at": "end"})),
            "INVALID_ARGUMENT: text は空にできません。"
        );
        assert!(
            error(json!({"path": "/a.md", "text": "t", "sectionEnd": "企画 > "}))
                .starts_with("INVALID_ARGUMENT: sectionEnd（企画 > ）に空の部分があります。")
        );
    }

    #[test]
    fn replace_section_args_reject_empty_heading_parts() {
        let error = |value| ReplaceSectionArgs::parse(&object(value)).unwrap_err();

        assert!(
            error(json!({"path": "/a.md", "heading": "企画 > ", "content": ""}))
                .starts_with("INVALID_ARGUMENT: heading（企画 > ）に空の部分があります。")
        );
        assert_eq!(
            error(json!({"path": "/a.md", "heading": "a"})),
            "INVALID_ARGUMENT: content がありません。"
        );
    }

    #[test]
    fn edit_errors_follow_the_spec_messages() {
        assert_eq!(
            edit_error(EditError::NotFound { input: "oldText" }, ""),
            "NOT_FOUND: oldText に一致する箇所がありません。read_document で今の本文を読み直してください。"
        );
        assert_eq!(
            edit_error(
                EditError::Ambiguous {
                    input: "before",
                    count: 3
                },
                ""
            ),
            "AMBIGUOUS: before が 3 か所に一致します。前後の文を足して 1 か所に一致するようにしてください。"
        );
        assert_eq!(
            edit_error(EditError::HeadingNotFound, "スク"),
            "HEADING_NOT_FOUND: 見出し「スク」が見つかりません。get_outline で見出しを確かめてください。"
        );
        assert_eq!(
            edit_error(
                EditError::HeadingAmbiguous {
                    paths: vec!["A > まとめ".into(), "B > まとめ".into()]
                },
                "まとめ"
            ),
            "HEADING_AMBIGUOUS: 見出し「まとめ」が 2 つに当たります（A > まとめ、B > まとめ）。親の見出しを \" > \" でつないで足してください。"
        );
    }

    fn open(content: &str) -> (tempfile::TempDir, Registry, String) {
        open_named("a.md", content)
    }

    fn open_named(name: &str, content: &str) -> (tempfile::TempDir, Registry, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        let registry = Registry::new();
        let (document, _) = registry.open(&path).unwrap();
        (
            dir,
            registry,
            document.path().unwrap().display().to_string(),
        )
    }

    #[test]
    fn list_documents_marks_active_and_focused_from_the_selection_source() {
        let (dir, registry, _) = open_named("a.md", "a\n");
        let b = dir.path().join("b.md");
        std::fs::write(&b, "b\n").unwrap();
        registry.open(&b).unwrap();
        let documents = registry.list();
        let server = test_server(registry.clone(), Sessions::new(), test_chat());
        let flags = |server: &WithEditorServer| {
            let Json(output) = server.list_documents().unwrap();
            output
                .documents
                .into_iter()
                .map(|d| (d.name, d.active, d.focused))
                .collect::<Vec<_>>()
        };
        // 選びを入れるまでは、どれも選んでいない。
        assert_eq!(
            flags(&server),
            [
                ("a.md".to_owned(), false, false),
                ("b.md".to_owned(), false, false)
            ]
        );

        let selection = Selection::default();
        let (first, second) = (documents[0].clone(), documents[1].clone());
        selection.set(Arc::new(move || HumanSelection {
            active: vec![first.clone(), second.clone()],
            focused: Some(second.clone()),
        }));
        let server = server.with_selection(selection);
        assert_eq!(
            flags(&server),
            [
                ("a.md".to_owned(), true, false),
                ("b.md".to_owned(), true, true)
            ]
        );
    }

    #[test]
    fn list_documents_description_says_focused_is_the_last_seen_document() {
        let server = test_server(Registry::new(), Sessions::new(), test_chat());
        let tools = server.tool_router.list_all();
        let list = tools.iter().find(|t| t.name == "list_documents").unwrap();
        let description = list.description.as_deref().unwrap();
        assert!(description.contains("active"), "{description}");
        assert!(
            description.contains("focused が true の 1 つの文書は人間が最後に見ていた文書"),
            "{description}"
        );
    }

    #[test]
    fn edit_records_only_successful_calls_and_numbers_them() {
        let (_dir, registry, path) = open("古い文\n");
        let target = DocumentRef::Path(path.clone());
        let server = test_server(registry.clone(), Sessions::new(), test_chat());
        let extensions = Extensions::new();
        let plan = |old: &'static str| {
            move |content: &str| {
                let edit =
                    edit::replace_text(content, old, "新しい文").map_err(|e| edit_error(e, ""))?;
                let target = edit.start..edit.end;
                Ok(Planned::new(edit, target, "oldText に一致した範囲"))
            }
        };

        let first = server
            .edit(
                &extensions,
                &target,
                EditTool::ReplaceText,
                false,
                None,
                plan("古い文"),
            )
            .unwrap();
        let failed = server.edit(
            &extensions,
            &target,
            EditTool::ReplaceText,
            false,
            None,
            plan("古い文"),
        );
        let second = server
            .edit(
                &extensions,
                &target,
                EditTool::ReplaceText,
                false,
                None,
                plan("新しい文"),
            )
            .unwrap();

        assert_eq!(first.0.edit_id, "edit-1");
        assert!(failed.err().unwrap().starts_with("NOT_FOUND: "));
        assert_eq!(second.0.edit_id, "edit-2");
        let document = registry.find(&path).unwrap();
        let state = document.lock();
        let ids: Vec<_> = state.agent_edits().iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["edit-1", "edit-2"]);
        assert_eq!(state.agent_edits()[0].editor.name, "agent");
        assert_eq!(state.agent_edits()[0].editor.session_id, None);
    }

    #[test]
    fn untitled_text_arg_defaults_to_empty_normalizes_crlf_and_rejects_non_strings() {
        assert_eq!(untitled_text_arg(&object(json!({}))).unwrap(), "");
        assert_eq!(
            untitled_text_arg(&object(json!({"text": null}))).unwrap(),
            ""
        );
        assert_eq!(
            untitled_text_arg(&object(json!({"text": "# 案\r\n本文\r\n"}))).unwrap(),
            "# 案\n本文\n"
        );
        for bad in [json!(1), json!(["a"]), json!(true)] {
            assert_eq!(
                untitled_text_arg(&object(json!({"text": bad}))).unwrap_err(),
                "INVALID_ARGUMENT: text は文字列で指定してください。"
            );
        }
    }

    #[test]
    fn untitled_unavailable_names_the_reason() {
        assert_eq!(
            untitled_unavailable(UntitledUnavailable::Quitting),
            "UNAVAILABLE: 名称未設定の文書を作れません（アプリが終了の途中です）。少し待ってから呼び直してください。"
        );
        assert_eq!(
            untitled_unavailable(UntitledUnavailable::NoWindow),
            "UNAVAILABLE: 名称未設定の文書を作れません（文書のウィンドウを開けませんでした）。少し待ってから呼び直してください。"
        );
    }

    /// `windows` で開く（タブには置かない）[`UntitledOpener`]。`quitting` なら断る。
    fn opener(windows: &DocumentWindows, registry: &Registry, quitting: bool) -> UntitledOpener {
        let (windows, registry) = (windows.clone(), registry.clone());
        Arc::new(move |prepare: UntitledPrepare| {
            windows
                .open_untitled_for_agent(&registry, quitting, prepare)
                .map(|opened| opened.document)
        })
    }

    #[tokio::test]
    async fn create_untitled_document_records_the_first_text_as_one_agent_edit() {
        let registry = Registry::new();
        let windows = DocumentWindows::new();
        let server = test_server(registry.clone(), Sessions::new(), test_chat());
        server.untitled.set(opener(&windows, &registry, false));

        let empty = server
            .create_untitled_document(Extensions::new(), object(json!({})))
            .await
            .unwrap()
            .0;
        let filled = server
            .create_untitled_document(Extensions::new(), object(json!({"text": "a\r\nb"})))
            .await
            .unwrap()
            .0;

        assert_eq!(empty.name, "名称未設定");
        assert_eq!(filled.name, "名称未設定 2");
        assert_ne!(empty.document_id, filled.document_id);
        let empty_doc = registry.find_by_id(&empty.document_id).unwrap();
        let state = empty_doc.lock();
        assert_eq!(state.content(), "");
        assert!(!state.unsaved());
        assert!(state.agent_edits().is_empty());
        assert_eq!(empty.version, state.version());
        drop(state);
        let filled_doc = registry.find_by_id(&filled.document_id).unwrap();
        let state = filled_doc.lock();
        assert_eq!(state.content(), "a\nb");
        assert!(state.unsaved());
        assert_eq!(filled.version, state.version());
        let edits = state.agent_edits();
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].tool, EditTool::CreateUntitledDocument);
        assert_eq!(edits[0].path, None);
        assert_eq!(edits[0].editor.name, "agent");
    }

    #[tokio::test]
    async fn create_untitled_document_checks_arguments_first_and_is_unavailable_otherwise() {
        let registry = Registry::new();
        let windows = DocumentWindows::new();
        let without_app = test_server(registry.clone(), Sessions::new(), test_chat());
        let quitting = test_server(registry.clone(), Sessions::new(), test_chat());
        quitting.untitled.set(opener(&windows, &registry, true));

        let bad = quitting
            .create_untitled_document(Extensions::new(), object(json!({"text": 1})))
            .await
            .err()
            .unwrap();
        let refused = quitting
            .create_untitled_document(Extensions::new(), object(json!({"text": "x"})))
            .await
            .err()
            .unwrap();
        let no_window = without_app
            .create_untitled_document(Extensions::new(), object(json!({})))
            .await
            .err()
            .unwrap();

        assert_eq!(bad, "INVALID_ARGUMENT: text は文字列で指定してください。");
        assert!(refused.contains("アプリが終了の途中です"), "{refused}");
        assert!(
            no_window.contains("文書のウィンドウを開けませんでした"),
            "{no_window}"
        );
        assert!(registry.list().is_empty());
    }

    #[test]
    fn read_document_args_accept_range() {
        let args = ReadDocumentArgs::parse(&object(
            json!({"path": "/u/a.md", "startLine": 2, "endLine": 3}),
        ))
        .unwrap();

        assert_eq!(
            args,
            ReadDocumentArgs {
                document: DocumentRef::Path("/u/a.md".into()),
                start_line: Some(2),
                end_line: Some(3),
            }
        );
    }

    #[test]
    fn read_document_args_reject_bad_input() {
        let error = |value| ReadDocumentArgs::parse(&object(value)).unwrap_err();

        assert_eq!(
            error(json!({"path": "a.md"})),
            "INVALID_ARGUMENT: path は絶対パスで指定してください: a.md"
        );
        assert_eq!(
            error(json!({"path": "/a.md", "startLine": 5, "endLine": 3})),
            "INVALID_ARGUMENT: startLine（5）が endLine（3）より大きいです。"
        );
        for bad in [json!(0), json!(-1), json!(1.5), json!("2")] {
            let message = error(json!({"path": "/a.md", "startLine": bad}));
            assert!(
                message.starts_with("INVALID_ARGUMENT: startLine "),
                "{message}"
            );
        }
        assert!(
            error(json!({"path": "/a.md", "endLine": 0})).starts_with("INVALID_ARGUMENT: endLine ")
        );
        assert_eq!(
            error(json!({})),
            "INVALID_ARGUMENT: path か documentId のどちらかを指定してください。"
        );
        assert!(error(json!({"path": 1})).starts_with("INVALID_ARGUMENT: path "));
    }

    #[test]
    fn read_table_args_accept_range_and_reject_bad_input() {
        let args = ReadTableArgs::parse(&object(json!({"path": "/u/a.csv", "endRow": 1}))).unwrap();
        assert_eq!(
            args,
            ReadTableArgs {
                document: DocumentRef::Path("/u/a.csv".into()),
                start_row: None,
                end_row: Some(1),
            }
        );

        let error = |value| ReadTableArgs::parse(&object(value)).unwrap_err();
        assert_eq!(
            error(json!({"path": "/a.csv", "startRow": 2, "endRow": 1})),
            "INVALID_ARGUMENT: startRow（2）が endRow（1）より大きいです。"
        );
        for bad in [json!(0), json!(-1), json!(1.5), json!("2")] {
            let message = error(json!({"path": "/a.csv", "startRow": bad}));
            assert!(
                message.starts_with("INVALID_ARGUMENT: startRow "),
                "{message}"
            );
            let message = error(json!({"path": "/a.csv", "endRow": bad}));
            assert!(
                message.starts_with("INVALID_ARGUMENT: endRow "),
                "{message}"
            );
        }
        assert!(error(json!({"path": "a.csv"})).starts_with("INVALID_ARGUMENT: path "));
    }

    #[test]
    fn read_table_follows_the_range_rules() {
        let (_dir, registry, path) = open_named("a.csv", "a,1\nb,2\nc,3\n");
        let server = test_server(registry, Sessions::new(), test_chat());
        let read = |extra: Value| {
            let mut args = object(json!({"path": path}));
            args.extend(object(extra));
            server.read_table(args)
        };

        let end_only = read(json!({"endRow": 1})).unwrap().0;
        assert_eq!(end_only.rows, [["a", "1"]]);
        assert_eq!(end_only.start_row, Some(1));
        assert_eq!(end_only.end_row, Some(1));
        assert!(!end_only.truncated);

        let cut = read(json!({"startRow": 2, "endRow": 99})).unwrap().0;
        assert_eq!(cut.rows, [["b", "2"], ["c", "3"]]);
        assert_eq!(cut.start_row, Some(2));
        assert_eq!(cut.end_row, Some(3));
        assert!(!cut.truncated);
        assert_eq!(cut.row_count, 3);

        for bad in [json!({"startRow": 2, "endRow": 1}), json!({"startRow": 0})] {
            let message = read(bad.clone()).err().unwrap();
            assert!(
                message.starts_with("INVALID_ARGUMENT: "),
                "{bad}: {message}"
            );
        }
    }

    #[test]
    fn table_tools_record_one_edit_spanning_every_change() {
        let content = "名前,数\nりんご,3\nみかん,5\n";
        let (_dir, registry, path) = open_named("a.csv", content);
        let server = test_server(registry.clone(), Sessions::new(), test_chat());

        let output = server
            .set_cells(
                Extensions::new(),
                object(json!({"path": path, "cells": [
                    {"row": 3, "column": 2, "oldValue": "5", "value": "6"},
                    {"row": 2, "column": 2, "oldValue": "3", "value": "4"},
                ]})),
            )
            .unwrap()
            .0;

        assert_eq!(output.edit_id, "edit-1");
        assert_eq!((output.start_row, output.end_row), (2, 3));
        let document = registry.find(&path).unwrap();
        assert_eq!(document.content(), "名前,数\nりんご,4\nみかん,6\n");
        let state = document.lock();
        let [edit] = state.agent_edits() else {
            panic!("記録が 1 つ");
        };
        assert_eq!(edit.tool, EditTool::SetCells);
        // 範囲は最初の変更から最後の変更まで（間の変えていないテキストを含む）。
        assert_eq!(edit.deleted, "3\nみかん,5");
        assert_eq!(edit.inserted, "4\nみかん,6");
    }

    #[test]
    fn deleting_one_row_is_a_delete_only_edit() {
        let content = "名前,数\nりんご,3\nみかん,5\n";
        let (_dir, registry, path) = open_named("a.csv", content);
        let server = test_server(registry.clone(), Sessions::new(), test_chat());

        let output = server
            .delete_rows(
                Extensions::new(),
                object(json!({"path": path, "rows": [{"row": 2, "values": ["りんご", "3"]}]})),
            )
            .unwrap()
            .0;

        assert_eq!(output.deleted_count, 1);
        let document = registry.find(&path).unwrap();
        assert_eq!(document.content(), "名前,数\nみかん,5\n");
        let state = document.lock();
        assert_eq!(state.agent_edits()[0].deleted, "りんご,3\n");
        assert_eq!(state.agent_edits()[0].inserted, "");
    }

    #[test]
    fn table_tools_fail_without_changes_in_the_spec_order() {
        let content = "名前,数\nりんご,3\n";
        let (_dir, registry, path) = open_named("a.csv", content);
        let (_md_dir, md_registry, md) = open_named("a.md", "# a\n");
        let server = test_server(registry.clone(), Sessions::new(), test_chat());
        let md_server = test_server(md_registry, Sessions::new(), test_chat());
        let cells = |path: &str, row: u64| {
            object(
                json!({"path": path, "cells": [{"row": row, "column": 1, "oldValue": "x", "value": "y"}]}),
            )
        };

        let message = md_server
            .set_cells(Extensions::new(), cells(&md, 1))
            .err()
            .unwrap();
        assert!(message.starts_with("UNSUPPORTED_DOCUMENT: "), "{message}");
        let message = server
            .set_cells(Extensions::new(), cells("/nowhere/b.csv", 1))
            .err()
            .unwrap();
        assert!(message.starts_with("NOT_OPEN: "), "{message}");
        let message = server
            .set_cells(Extensions::new(), cells(&path, 9))
            .err()
            .unwrap();
        assert!(message.starts_with("OUT_OF_RANGE: "), "{message}");
        let message = server
            .set_cells(Extensions::new(), cells(&path, 1))
            .err()
            .unwrap();
        assert!(message.starts_with("VALUE_MISMATCH: "), "{message}");
        let document = registry.find(&path).unwrap();
        assert_eq!(document.content(), content);
        assert!(document.lock().agent_edits().is_empty());
    }

    #[test]
    fn replace_section_on_a_table_is_unsupported_and_keeps_the_document() {
        let content = "名前,数\nりんご,3\n";
        let (_dir, registry, path) = open_named("a.csv", content);
        let server = test_server(registry.clone(), Sessions::new(), test_chat());

        let result = server.replace_section(
            Extensions::new(),
            object(json!({"path": path, "heading": "名前", "content": "x\n"})),
        );

        let message = result.err().unwrap();
        assert!(message.starts_with("UNSUPPORTED_DOCUMENT: "), "{message}");
        let document = registry.find(&path).unwrap();
        assert_eq!(document.content(), content);
        assert!(document.lock().agent_edits().is_empty());
    }

    #[test]
    fn base_version_must_be_a_positive_integer() {
        let parse = |value: Value| base_version_arg(&object(json!({ "baseVersion": value })));
        assert_eq!(base_version_arg(&object(json!({}))), Ok(None));
        assert_eq!(parse(Value::Null), Ok(None));
        assert_eq!(parse(json!(3)), Ok(Some(3)));
        for bad in [json!(0), json!(-1), json!(1.5), json!("3"), json!(true)] {
            assert_eq!(
                parse(bad),
                Err("INVALID_ARGUMENT: baseVersion は read_document などが返した version（1 以上の整数）で指定してください。".to_owned())
            );
        }
    }

    /// 人間が `index`（UTF-16）に `chunk` を打ったことにする。
    fn human_types(registry: &Registry, path: &str, index: u32, chunk: &str) {
        use yrs::{Text, Transact};
        let document = registry.find(path).unwrap();
        let state = document.lock();
        let text = state.doc().get_or_insert_text(crate::document::CONTENT);
        text.insert(
            &mut state.doc().transact_mut_with("human:doc-1"),
            index,
            chunk,
        );
    }

    fn version_of(registry: &Registry, path: &str) -> u64 {
        registry.find(path).unwrap().lock().version()
    }

    #[test]
    fn base_version_checks_overlap_with_changes_after_it() {
        let (_dir, registry, path) = open("一\n古い文\n三\n");
        let server = test_server(registry.clone(), Sessions::new(), test_chat());
        let base = version_of(&registry, &path);
        // 「古い」と「文」の間に打つ。
        human_types(&registry, &path, 4, "とても");
        let replace = |old: &str, base: u64| {
            server.replace_text(
                Extensions::new(),
                object(json!({"path": path, "oldText": old, "newText": "x", "baseVersion": base})),
            )
        };

        let message = replace("古いとても文", base).err().unwrap();
        assert_eq!(
            message,
            format!(
                "CONFLICT: oldText に一致した範囲を、version {base} のあとに人間が変更しました（今の version は {}）。read_document で今の本文を読み直し、新しい version で呼び直してください。",
                base + 1
            )
        );
        // 位置が見つからないときは、重なりより先に NOT_FOUND。
        assert!(
            replace("ない", base)
                .err()
                .unwrap()
                .starts_with("NOT_FOUND: ")
        );
        // 重ならない所は書ける。結果の version は書いたあとの版。
        let output = replace("三", base).unwrap().0;
        assert_eq!(output.version, version_of(&registry, &path));
        assert_eq!(output.version, base + 2);
        assert_eq!(
            registry.find(&path).unwrap().content(),
            "一\n古いとても文\nx\n"
        );
    }

    #[test]
    fn base_version_beyond_the_current_number_is_invalid_and_checked_before_not_found() {
        let (_dir, registry, path) = open("一\n");
        let server = test_server(registry.clone(), Sessions::new(), test_chat());
        let version = version_of(&registry, &path);

        let message = server
            .replace_text(
                Extensions::new(),
                object(json!({"path": path, "oldText": "ない", "newText": "x", "baseVersion": version + 1000})),
            )
            .err()
            .unwrap();

        assert_eq!(
            message,
            format!(
                "INVALID_ARGUMENT: baseVersion（{}）が今の version（{version}）より大きいです。read_document で読み直してください。",
                version + 1000
            )
        );
    }

    #[test]
    fn insert_and_section_conflicts_name_the_target() {
        let content = "# 企画\n## 目的\n本文\n## リスク\n```\n# コード\n```\n";
        let (_dir, registry, path) = open(content);
        let server = test_server(registry.clone(), Sessions::new(), test_chat());
        let base = version_of(&registry, &path);
        let len = content.encode_utf16().count() as u32;
        human_types(&registry, &path, len, "末");
        human_types(&registry, &path, 0, "前\n");
        let call = |tool: &str, extra: Value| {
            let mut args = object(json!({"path": path, "baseVersion": base}));
            args.extend(object(extra));
            let result = match tool {
                "insert_text" => server.insert_text(Extensions::new(), args),
                _ => server.replace_section(Extensions::new(), args),
            };
            result.err().unwrap_or_default()
        };

        assert!(
            call("insert_text", json!({"at": "end", "text": "x"})).starts_with(&format!(
                "CONFLICT: 文書の末尾を、version {base} のあとに人間"
            ))
        );
        assert!(
            call("insert_text", json!({"at": "start", "text": "x"}))
                .starts_with("CONFLICT: 文書の先頭を")
        );
        assert!(
            call("insert_text", json!({"before": "前\n#", "text": "x"}))
                .starts_with("CONFLICT: before に一致した範囲を")
        );
        assert!(
            call("insert_text", json!({"after": "```\n末", "text": "x"}))
                .starts_with("CONFLICT: after に一致した範囲を")
        );
        let message = call("insert_text", json!({"sectionEnd": "リスク", "text": "x"}));
        assert!(
            message.starts_with("CONFLICT: 節「企画 > リスク」の末尾を"),
            "{message}"
        );
        assert!(
            call(
                "replace_section",
                json!({"heading": "リスク", "content": "x\n"})
            )
            .starts_with("CONFLICT: 節「企画 > リスク」の本文を")
        );
        // 目的の節には重ならない。
        assert_eq!(
            call(
                "replace_section",
                json!({"heading": "目的", "content": "新\n"})
            ),
            ""
        );
    }

    /// MCP-045 の表で、人間が `from` の 1 か所を `to` に書き換えたことにする。
    fn human_replaces(registry: &Registry, path: &str, from: &str, to: &str) {
        use yrs::{Text, Transact};
        let document = registry.find(path).unwrap();
        let state = document.lock();
        let content = state.content();
        let start = content.find(from).unwrap();
        let at = content[..start].encode_utf16().count() as u32;
        let text = state.doc().get_or_insert_text(crate::document::CONTENT);
        let mut txn = state.doc().transact_mut_with("human:doc-1");
        text.remove_range(&mut txn, at, from.encode_utf16().count() as u32);
        text.insert(&mut txn, at, to);
    }

    #[test]
    fn table_tools_check_base_version_after_value_checks_and_name_the_target() {
        let content = "名前,数\nりんご,3\nみかん,5\n";
        let (_dir, registry, path) = open_named("a.csv", content);
        let server = test_server(registry.clone(), Sessions::new(), test_chat());
        let base = version_of(&registry, &path);
        human_replaces(&registry, &path, "3", "4");
        let now = version_of(&registry, &path);
        let call = |tool: &str, extra: Value| {
            let mut args = object(json!({"path": path, "baseVersion": base}));
            args.extend(object(extra));
            let result = match tool {
                "set_cells" => server.set_cells(Extensions::new(), args).map(|_| ()),
                "insert_rows" => server.insert_rows(Extensions::new(), args).map(|_| ()),
                "delete_rows" => server.delete_rows(Extensions::new(), args).map(|_| ()),
                "insert_columns" => server.insert_columns(Extensions::new(), args).map(|_| ()),
                _ => server.delete_columns(Extensions::new(), args).map(|_| ()),
            };
            result.err().unwrap_or_default()
        };

        // 重なった書く範囲のうち入力の順で最初のもの。
        assert_eq!(
            call(
                "set_cells",
                json!({"cells": [
                    {"row": 1, "column": 1, "oldValue": "名前", "value": "名"},
                    {"row": 2, "column": 2, "oldValue": "4", "value": "9"},
                ]})
            ),
            format!(
                "CONFLICT: 2 行 2 列を、version {base} のあとに人間が変更しました（今の version は {now}）。read_table で読み直し、新しい version で呼び直してください。"
            )
        );
        // 照合が先。
        assert!(
            call(
                "set_cells",
                json!({"cells": [{"row": 2, "column": 2, "oldValue": "3", "value": "9"}]})
            )
            .starts_with("VALUE_MISMATCH: ")
        );
        assert!(
            call(
                "insert_rows",
                json!({"before": {"row": 2, "values": ["りんご", "4"]}, "rows": [["x"]]})
            )
            .starts_with("CONFLICT: 2 行を")
        );
        assert!(
            call(
                "delete_rows",
                json!({"rows": [{"row": 1, "values": ["名前", "数"]}, {"row": 2, "values": ["りんご", "4"]}]})
            )
            .starts_with("CONFLICT: 2 行を")
        );
        assert!(
            call("insert_columns", json!({"at": "end", "columns": [["x"]]}))
                .starts_with("CONFLICT: 表の右端を"),
            "2 行の末尾の 1 点は人間の変えた 4 の端"
        );
        assert!(
            call(
                "delete_columns",
                json!({"columns": [{"column": 2, "firstRowValue": "数"}]})
            )
            .starts_with("CONFLICT: 2 列を")
        );
        assert_eq!(
            registry.find(&path).unwrap().content(),
            "名前,数\nりんご,4\nみかん,5\n"
        );
        assert!(
            registry
                .find(&path)
                .unwrap()
                .lock()
                .agent_edits()
                .is_empty()
        );

        // 重ならないものは書け、結果の version は書いたあとの版。
        let output = server
            .insert_rows(
                Extensions::new(),
                object(
                    json!({"path": path, "baseVersion": base, "at": "start", "rows": [["a", "b"]]}),
                ),
            )
            .unwrap()
            .0;
        assert_eq!(output.version, version_of(&registry, &path));
        assert_eq!(output.version, now + 1);
        let read = server
            .read_table(object(json!({"path": path, "startRow": 2, "endRow": 2})))
            .unwrap()
            .0;
        assert_eq!(read.version, output.version);
    }

    #[test]
    fn table_tools_reject_too_large_base_version_before_out_of_range() {
        let (_dir, registry, path) = open_named("a.csv", "a,b\n");
        let server = test_server(registry.clone(), Sessions::new(), test_chat());
        let version = version_of(&registry, &path);

        let message = server
            .set_cells(
                Extensions::new(),
                object(
                    json!({"path": path, "baseVersion": version + 1000, "cells": [
                        {"row": 9, "column": 1, "oldValue": "a", "value": "x"},
                    ]}),
                ),
            )
            .err()
            .unwrap();

        assert_eq!(
            message,
            format!(
                "INVALID_ARGUMENT: baseVersion（{}）が今の version（{version}）より大きいです。read_table で読み直してください。",
                version + 1000
            )
        );
    }

    #[test]
    fn include_received_must_be_a_boolean() {
        assert_eq!(include_received_arg(&object(json!({}))), Ok(false));
        assert_eq!(
            include_received_arg(&object(json!({"includeReceived": null}))),
            Ok(false)
        );
        assert_eq!(
            include_received_arg(&object(json!({"includeReceived": true}))),
            Ok(true)
        );
        for bad in [json!("yes"), json!(1), json!([true])] {
            assert_eq!(
                include_received_arg(&object(json!({"includeReceived": bad}))),
                Err(
                    "INVALID_ARGUMENT: includeReceived は true か false で指定してください。"
                        .to_owned()
                )
            );
        }
    }

    #[test]
    fn chat_text_must_be_a_string() {
        assert_eq!(chat_text_arg(&object(json!({"text": "a"}))), Ok("a"));
        for args in [json!({}), json!({"text": 1}), json!({"text": null})] {
            assert_eq!(
                chat_text_arg(&object(args)),
                Err("INVALID_ARGUMENT: text は空でない文字列で指定してください。".to_owned())
            );
        }
    }

    #[test]
    fn chat_tools_read_and_post_through_the_chat() {
        let chat = test_chat();
        let server = test_server(Registry::new(), Sessions::new(), chat.clone());
        chat.send_human("見て", crate::chat::ChatContext::default())
            .unwrap();

        let read = server.read_chat_messages(object(json!({}))).unwrap().0;
        assert_eq!(read.messages.len(), 1);
        assert!(!read.has_more);

        let posted = server
            .post_chat_message(Extensions::new(), object(json!({"text": " 直しました "})))
            .unwrap()
            .0;
        assert_eq!(posted.message_id, "msg-2");
        assert_eq!(posted.sent_at, "2026-11-29T10:15:30+09:00");
        let last = chat.messages().pop().unwrap();
        assert_eq!(last.text, "直しました");
        assert_eq!(
            last.author,
            crate::chat::Author::Agent {
                name: crate::session::DEFAULT_AGENT_NAME.to_owned()
            }
        );
        assert_eq!(
            server
                .post_chat_message(
                    Extensions::new(),
                    object(json!({"text": "あ".repeat(10001)}))
                )
                .err(),
            Some(
                "INVALID_ARGUMENT: text は 10000 文字までにしてください（10001 文字）。".to_owned()
            )
        );
        assert_eq!(chat.messages().len(), 2);
    }

    #[test]
    fn comment_tools_follow_the_spec_order_of_errors() {
        let (_dir, registry, path) = open("一\n古い文\n三\n");
        let server = test_server(registry.clone(), Sessions::new(), test_chat());
        let added = server
            .add_comment(
                Extensions::new(),
                object(json!({"path": path, "anchorText": "古い文", "text": "言い換えたい"})),
            )
            .unwrap()
            .0;
        assert_eq!(added.thread_id, "thread-1");
        assert_eq!(added.comment_id, "comment-1");
        assert_eq!((added.start_line, added.end_line), (2, 2));
        let document = registry.find(&path).unwrap();
        assert_eq!(document.content(), "一\n古い文\n三\n");
        assert!(document.lock().agent_edits().is_empty());

        // 入力の形 → NOT_OPEN → NOT_FOUND の順。
        let bad_text = server
            .add_comment(
                Extensions::new(),
                object(json!({"path": "/nope.md", "anchorText": "x", "text": " "})),
            )
            .err()
            .unwrap();
        assert!(bad_text.starts_with("INVALID_ARGUMENT: text"), "{bad_text}");
        let not_open = server
            .add_comment(
                Extensions::new(),
                object(json!({"path": "/nope.md", "anchorText": "x", "text": "a"})),
            )
            .err()
            .unwrap();
        assert!(not_open.starts_with("NOT_OPEN: "), "{not_open}");
        let not_found = server
            .add_comment(
                Extensions::new(),
                object(json!({"path": path, "anchorText": "ない", "text": "a"})),
            )
            .err()
            .unwrap();
        assert!(
            not_found.starts_with("NOT_FOUND: anchorText に一致する箇所がありません。"),
            "{not_found}"
        );

        let replied = server
            .reply_comment(
                Extensions::new(),
                object(json!({"threadId": "thread-1", "text": "はい"})),
            )
            .unwrap()
            .0;
        assert_eq!(replied.comment_id, "comment-2");
        assert_eq!(replied.state, crate::comments::ThreadState::Open);
        let resolved = server
            .resolve_comment(Extensions::new(), object(json!({"threadId": "thread-1"})))
            .unwrap()
            .0;
        assert_eq!(resolved.state, crate::comments::ThreadState::Resolved);
        assert!(
            server
                .list_comments(object(json!({})))
                .unwrap()
                .0
                .threads
                .is_empty()
        );
        let all = server
            .list_comments(object(json!({"path": path, "includeResolved": true})))
            .unwrap()
            .0;
        assert_eq!(all.threads.len(), 1);
        assert_eq!(
            server
                .resolve_comment(Extensions::new(), object(json!({"threadId": "thread-9"})))
                .err()
                .unwrap(),
            "THREAD_NOT_FOUND: thread-9 はありません。list_comments で今のスレッドを確かめてください。"
        );
    }

    #[test]
    fn document_arg_takes_exactly_one_of_path_and_document_id() {
        let parse = |value| document_arg(&object(value));
        assert_eq!(
            parse(json!({"path": "/a.md"})),
            Ok(DocumentRef::Path("/a.md".into()))
        );
        assert_eq!(
            parse(json!({"documentId": "doc-1", "path": null})),
            Ok(DocumentRef::Id("doc-1".into()))
        );
        assert_eq!(
            parse(json!({"path": "/a.md", "documentId": "doc-1"})),
            Err(
                "INVALID_ARGUMENT: path と documentId を同時に指定できません。どちらか 1 つにしてください。"
                    .into()
            )
        );
        for none in [json!({}), json!({"path": null, "documentId": null})] {
            assert_eq!(
                parse(none),
                Err("INVALID_ARGUMENT: path か documentId のどちらかを指定してください。".into())
            );
        }
        for bad in [json!(""), json!(1), json!(["doc-1"])] {
            assert_eq!(
                parse(json!({"documentId": bad})),
                Err(
                    "INVALID_ARGUMENT: documentId は list_documents が返した文字列で指定してください。"
                        .into()
                )
            );
        }
        // 形の違う ID も、入力の形としては受ける（開いていないので NOT_OPEN になる）。
        assert_eq!(
            parse(json!({"documentId": "x-1"})),
            Ok(DocumentRef::Id("x-1".into()))
        );
        assert_eq!(optional_document_arg(&object(json!({}))), Ok(None));
        assert!(
            optional_document_arg(&object(json!({"path": "/a.md", "documentId": "doc-1"})))
                .unwrap_err()
                .starts_with("INVALID_ARGUMENT: path と documentId を同時に")
        );
    }

    #[test]
    fn tools_find_documents_by_the_registry_document_id() {
        let (dir, registry, a) = open_named("a.md", "一\n二\n三\n");
        let b = dir.path().join("b.csv");
        std::fs::write(&b, "x,y\n").unwrap();
        let (b_document, _) = registry.open(&b).unwrap();
        let server = test_server(registry.clone(), Sessions::new(), test_chat());

        let listed = server.list_documents().unwrap().0.documents;
        let ids: Vec<&str> = listed.iter().map(|d| d.document_id.as_str()).collect();
        assert_eq!(ids, ["doc-1", "doc-2"]);
        // 文書の ID は登録簿の文書が持つ 1 つの値（画面と本体のやりとりのラベルも同じ値を使う）。
        assert_eq!(b_document.id(), "doc-2");

        let by_id = server
            .read_document(object(json!({"documentId": "doc-1"})))
            .unwrap()
            .0;
        let by_path = server.read_document(object(json!({"path": a}))).unwrap().0;
        assert_eq!(by_id.document_id, "doc-1");
        assert_eq!(by_path.document_id, "doc-1");
        assert_eq!(by_id.path.as_deref(), Some(a.as_str()));
        assert_eq!(by_id.content, by_path.content);
        assert_eq!(by_id.line_count, 3);

        server
            .insert_text(
                Extensions::new(),
                object(json!({"documentId": "doc-1", "at": "end", "text": "四\n"})),
            )
            .unwrap();
        assert_eq!(
            registry.find(&a).unwrap().lock().content(),
            "一\n二\n三\n四\n"
        );
        let table = server
            .read_table(object(json!({"documentId": "doc-2"})))
            .unwrap()
            .0;
        assert_eq!(table.rows, [["x", "y"]]);

        // documentId で指したときも、UNSUPPORTED_DOCUMENT の文は文書のパスで言う。
        let b_path = b_document.path().unwrap().display().to_string();
        assert_eq!(
            server
                .get_outline(object(json!({"documentId": "doc-2"})))
                .err()
                .unwrap(),
            format!(
                "UNSUPPORTED_DOCUMENT: {b_path} は表の文書のため見出しがありません。read_table を使ってください。"
            )
        );
        assert!(
            server
                .read_table(object(json!({"documentId": "doc-1"})))
                .err()
                .unwrap()
                .starts_with(&format!(
                    "UNSUPPORTED_DOCUMENT: {a} は表の文書ではありません"
                ))
        );
    }

    #[test]
    fn closed_and_unknown_document_ids_are_not_open_and_change_nothing() {
        let (dir, registry, a) = open_named("a.md", "一\n");
        let b = dir.path().join("b.md");
        std::fs::write(&b, "一\n").unwrap();
        let (b_document, _) = registry.open(&b).unwrap();
        let server = test_server(registry.clone(), Sessions::new(), test_chat());
        assert!(registry.remove(&b_document));

        for id in ["doc-2", "x-1", "doc-02"] {
            let error = server
                .replace_text(
                    Extensions::new(),
                    object(json!({"documentId": id, "oldText": "一", "newText": "壱"})),
                )
                .err()
                .unwrap();
            assert_eq!(
                error,
                format!(
                    "NOT_OPEN: {id} はアプリで開いていません。list_documents で開いている文書を確かめてください。"
                )
            );
        }
        let a_document = registry.find(&a).unwrap();
        assert_eq!(a_document.lock().content(), "一\n");
        assert!(a_document.lock().agent_edits().is_empty());

        // 同じファイルを開き直すと新しい番号になり、閉じた番号は使い直さない。
        let (reopened, _) = registry.open(&b).unwrap();
        assert_eq!(reopened.id(), "doc-3");
    }

    #[test]
    fn comment_tools_take_a_document_id() {
        let (dir, registry, a) = open_named("a.md", "一\n古い文\n三\n");
        let b = dir.path().join("b.md");
        std::fs::write(&b, "古い文\n").unwrap();
        registry.open(&b).unwrap();
        let server = test_server(registry.clone(), Sessions::new(), test_chat());
        server
            .add_comment(
                Extensions::new(),
                object(
                    json!({"path": b.display().to_string(), "anchorText": "古い文", "text": "b"}),
                ),
            )
            .unwrap();

        server
            .add_comment(
                Extensions::new(),
                object(
                    json!({"documentId": "doc-1", "anchorText": "古い文", "text": "言い換えたい"}),
                ),
            )
            .unwrap();
        let threads = server
            .list_comments(object(json!({"documentId": "doc-1"})))
            .unwrap()
            .0
            .threads;
        assert_eq!(threads.len(), 1);
        assert_eq!(threads[0].document_id, "doc-1");
        assert_eq!(threads[0].path.as_deref(), Some(a.as_str()));

        assert!(
            server
                .list_comments(object(json!({"path": a, "documentId": "doc-1"})))
                .err()
                .unwrap()
                .starts_with("INVALID_ARGUMENT: path と documentId を同時に指定できません。")
        );
        assert_eq!(
            server
                .add_comment(
                    Extensions::new(),
                    object(json!({"anchorText": "古い文", "text": "x"}))
                )
                .err()
                .unwrap(),
            "INVALID_ARGUMENT: path か documentId のどちらかを指定してください。"
        );
        assert!(
            server
                .list_comments(object(json!({"documentId": "doc-9"})))
                .err()
                .unwrap()
                .starts_with("NOT_OPEN: doc-9 ")
        );
        assert_eq!(
            server
                .list_comments(object(json!({})))
                .unwrap()
                .0
                .threads
                .len(),
            2
        );
    }
}
