//! MCP サーバ（Streamable HTTP）と、そのツール（`docs/spec/mcp.md`）。
//!
//! いまのツールは読み取りの `list_documents`・`read_document`・`get_outline`。編集のツールは
//! `docs/spec/mcp.md` の Issue で足す。アプリの起動からはまだ呼ばない。
//!
//! 接続の検査（`Host`・`Origin`・トークン）は [`access`]、セッションの記録は [`session_manager`] で行う。
//!
//! ツールの入力は rmcp の型付きの逆シリアライズに任せず、ここで検査して `INVALID_ARGUMENT` の
//! ツールの結果で返す（`docs/adr/2026-11-28-mcp-tool-argument-validation.md`）。

mod access;
mod session_manager;

use std::{
    path::Path,
    sync::{Arc, RwLock},
    time::Duration,
};

use axum::{
    Router,
    http::{StatusCode, request::Parts},
    middleware,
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
    document::{Document, Registry},
    lines, outline,
    session::{Session, Sessions},
};
use access::Access;
use session_manager::TrackedSessionManager;

/// MCP の `initialize` の応答で名乗るサーバの名前。
pub const SERVER_NAME: &str = "with-editor";

/// リクエストのないまま、この時間たったセッションを終える（仮定）。
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// ツールのエラーのコード（`docs/spec/mcp.md` の「エラー」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    NotOpen,
    InvalidArgument,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotOpen => "NOT_OPEN",
            Self::InvalidArgument => "INVALID_ARGUMENT",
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

/// `list_documents` の 1 つの文書。
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocumentSummary {
    /// 開いている文書のパス（解決した先）。
    pub path: String,
    /// ファイル名。
    pub name: String,
    /// 行の数。
    pub line_count: usize,
}

/// `list_documents` の結果。
#[derive(Debug, Serialize, JsonSchema)]
pub struct ListDocumentsOutput {
    /// 開いている文書。開いた順。
    pub documents: Vec<DocumentSummary>,
}

/// `read_document` の入力（`inputSchema` を示すためのもの。検査は [`ReadDocumentArgs`] で行う）。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadDocumentInput {
    /// 文書のファイルの絶対パス。
    pub path: String,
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
    /// 開いている文書のパス（解決した先）。
    pub path: String,
    /// 文書全体の行の数。
    pub line_count: usize,
    /// 各行を `{行番号}\t{行の内容}` にして `\n` でつないだもの。
    pub content: String,
}

/// `get_outline` の入力。
#[derive(Debug, JsonSchema)]
pub struct GetOutlineInput {
    /// 文書のファイルの絶対パス。
    pub path: String,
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
}

/// 検査した `read_document` の入力。
#[derive(Debug, PartialEq, Eq)]
struct ReadDocumentArgs {
    path: String,
    start_line: Option<usize>,
    end_line: Option<usize>,
}

impl ReadDocumentArgs {
    fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        let path = path_arg(args)?;
        let start_line = line_arg(args, "startLine")?;
        let end_line = line_arg(args, "endLine")?;
        if let (Some(start), Some(end)) = (start_line, end_line)
            && start > end
        {
            return Err(invalid_argument(format!(
                "startLine（{start}）が endLine（{end}）より大きいです。"
            )));
        }
        Ok(Self {
            path,
            start_line,
            end_line,
        })
    }
}

/// `path` の入力を取り出す。絶対パスでなければエラー。
fn path_arg(args: &JsonObject) -> Result<String, ToolError> {
    match args.get("path") {
        None | Some(Value::Null) => Err(invalid_argument(
            "path がありません。文書のファイルの絶対パスを指定してください。",
        )),
        Some(Value::String(path)) if Path::new(path).is_absolute() => Ok(path.clone()),
        Some(Value::String(path)) => Err(invalid_argument(format!(
            "path は絶対パスで指定してください: {path}"
        ))),
        Some(other) => Err(invalid_argument(format!(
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

/// MCP の 1 つのセッションを受け持つハンドラ。
#[derive(Debug, Clone)]
pub struct WithEditorServer {
    registry: Registry,
    sessions: Sessions,
    tool_router: ToolRouter<Self>,
}

#[tool_router(router = tool_router)]
impl WithEditorServer {
    pub fn new(registry: Registry, sessions: Sessions) -> Self {
        Self {
            registry,
            sessions,
            tool_router: Self::tool_router(),
        }
    }

    /// ツールを呼び出したセッション（ID とエージェントの名前）。`extensions` はツールの呼び出しの
    /// `RequestContext::extensions`（rmcp が HTTP のリクエストの `Parts` を入れる）。
    /// `Mcp-Session-Id` がない・接続中のセッションにないときは `None`。
    pub fn caller(&self, extensions: &Extensions) -> Option<Session> {
        let parts = extensions.get::<Parts>()?;
        let id = parts.headers.get(HEADER_SESSION_ID)?.to_str().ok()?;
        self.sessions.get(id)
    }

    /// `path` の文書を登録簿から探す。開いていなければ `NOT_OPEN`。
    fn find(&self, path: &str) -> Result<Arc<Document>, ToolError> {
        self.registry.find(path).ok_or_else(|| {
            tool_error(
                ErrorCode::NotOpen,
                format!(
                    "{path} はアプリで開いていません。list_documents で開いている文書を確かめてください。"
                ),
            )
        })
    }

    #[tool(
        description = "アプリで開いている文書の一覧を、開いた順に返します。各文書のパス・ファイル名・行の数がわかります。",
        annotations(read_only_hint = true)
    )]
    fn list_documents(&self) -> Result<Json<ListDocumentsOutput>, ToolError> {
        let documents = self
            .registry
            .list()
            .iter()
            .map(|document| DocumentSummary {
                path: document.path().display().to_string(),
                name: document.name().to_owned(),
                line_count: lines::count(&document.content()),
            })
            .collect();
        Ok(Json(ListDocumentsOutput { documents }))
    }

    #[tool(
        description = "開いている文書の今の内容（保存前の編集を含む）を、各行に行番号を付けて返します。startLine・endLine で読む行の範囲を絞れます。",
        input_schema = schema_for_input::<ReadDocumentInput>().expect("read_document の inputSchema"),
        annotations(read_only_hint = true)
    )]
    fn read_document(&self, args: JsonObject) -> Result<Json<ReadDocumentOutput>, ToolError> {
        let args = ReadDocumentArgs::parse(&args)?;
        let document = self.find(&args.path)?;
        let content = document.content();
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
            path: document.path().display().to_string(),
            line_count,
            content,
        }))
    }

    #[tool(
        description = "開いている文書の Markdown の見出しの一覧（目次）を、文書の中の順に返します。各見出しのレベル・文・行・見出しのパスがわかります。",
        input_schema = schema_for_input::<GetOutlineInput>().expect("get_outline の inputSchema"),
        annotations(read_only_hint = true)
    )]
    fn get_outline(&self, args: JsonObject) -> Result<Json<GetOutlineOutput>, ToolError> {
        let path = path_arg(&args)?;
        let document = self.find(&path)?;
        let headings = outline::headings(&document.content())
            .into_iter()
            .map(|heading| OutlineHeading {
                level: heading.level,
                text: heading.text,
                line: heading.line,
                path: heading.path,
            })
            .collect();
        Ok(Json(GetOutlineOutput { headings }))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for WithEditorServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")))
    }
}

/// MCP サーバ。開いている文書の登録簿・今のトークン・接続中のセッションを持つ。複製しても同じものを指す。
#[derive(Debug, Clone)]
pub struct McpServer {
    registry: Registry,
    token: Arc<RwLock<String>>,
    sessions: Sessions,
    session_manager: Arc<TrackedSessionManager>,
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
        let sessions = Sessions::new();
        let mut local = LocalSessionManager::default();
        local.session_config.keep_alive = Some(idle_timeout);
        Self {
            registry,
            token: Arc::new(RwLock::new(token.into())),
            session_manager: Arc::new(TrackedSessionManager::new(local, sessions.clone())),
            sessions,
        }
    }

    /// 接続中のセッション。
    pub fn sessions(&self) -> &Sessions {
        &self.sessions
    }

    /// トークンを `token` に替え、その時点のすべてのセッションを終える（仮定）。
    /// 替えた直後のリクエストから、新しいトークンだけを受け付ける。
    pub async fn replace_token(&self, token: impl Into<String>) {
        *self.token.write().unwrap_or_else(|e| e.into_inner()) = token.into();
        self.end_all_sessions().await;
    }

    async fn end_all_sessions(&self) {
        for session in self.sessions.list() {
            let id: SessionId = session.id.into();
            // 閉じるのに失敗しても、一覧からは消す（`close_session` が一覧から消す）。
            let _ = self.session_manager.close_session(&id).await;
        }
    }

    /// `port` で待ち受けるときの axum の Router を作る。`/mcp` で Streamable HTTP を受け付け、
    /// どのパスも先に接続の検査をする。
    pub fn router(&self, port: u16, cancellation_token: CancellationToken) -> Router {
        let registry = self.registry.clone();
        let sessions = self.sessions.clone();
        let service: StreamableHttpService<WithEditorServer, TrackedSessionManager> =
            StreamableHttpService::new(
                move || Ok(WithEditorServer::new(registry.clone(), sessions.clone())),
                self.session_manager.clone(),
                // Host・Origin は access で検査する（rmcp の検査はポートと大文字・小文字の扱いが SPEC と違う）。
                StreamableHttpServerConfig::default()
                    .disable_allowed_hosts()
                    .with_cancellation_token(cancellation_token),
            );
        Router::new()
            .route_service("/mcp", service)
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

    fn object(value: Value) -> JsonObject {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn get_info_names_the_server_and_enables_tools() {
        let info = WithEditorServer::new(Registry::new(), Sessions::new()).get_info();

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
        let server = WithEditorServer::new(Registry::new(), sessions);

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
        let tools = WithEditorServer::new(Registry::new(), Sessions::new())
            .tool_router
            .list_all();
        let mut names: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
        names.sort();

        assert_eq!(names, ["get_outline", "list_documents", "read_document"]);
        for tool in &tools {
            assert!(tool.description.as_ref().is_some_and(|d| !d.is_empty()));
            assert!(
                tool.output_schema.is_some(),
                "{} の outputSchema",
                tool.name
            );
        }
        let read = tools.iter().find(|t| t.name == "read_document").unwrap();
        assert_eq!(read.input_schema["required"], json!(["path"]));
        assert!(read.input_schema["properties"]["startLine"].is_object());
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
                path: "/u/a.md".into(),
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
        assert!(error(json!({})).starts_with("INVALID_ARGUMENT: path "));
        assert!(error(json!({"path": 1})).starts_with("INVALID_ARGUMENT: path "));
    }
}
