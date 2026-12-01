//! 受け入れテストの共通の部品。

use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use rmcp::{
    RoleClient, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResult, ClientCapabilities, ClientConfig, Implementation,
    },
    service::RunningService,
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::Value;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;
use with_editor_core::{
    clock::ManualClock,
    closing::{Answer, CloseFlow, Step, Target},
    document::Registry,
    files::Notice,
    mcp::{HumanSelection, McpOptions, McpServer, UntitledPrepare},
    sync::{DocumentWindows, OpenedWindow, Sender},
    tabs::{Tabs, document_tab_names},
};
use yrs::{
    Doc, GetString, OffsetKind, Options, ReadTxn, StateVector, Text, TextRef, Transact, Update,
    sync::SyncMessage,
    updates::{decoder::Decode, encoder::Encode},
};

/// テストのサーバが受け付けるトークン。
pub const TOKEN: &str = "test-token";

/// MCP のクライアント。
pub type Client = RunningService<RoleClient, ClientConfig>;

/// テストのために 127.0.0.1 の空いているポートで動かす本体の MCP サーバ。
///
/// 開いている文書の登録簿（`registry`）と MCP サーバ（`mcp`）を直接触れる。文書は一時フォルダ（`dir`）に書いて開く。
pub struct TestServer {
    pub registry: Registry,
    pub mcp: McpServer,
    dir: tempfile::TempDir,
    addr: SocketAddr,
    cancellation_token: CancellationToken,
    handle: JoinHandle<std::io::Result<()>>,
}

impl TestServer {
    pub async fn start() -> anyhow::Result<Self> {
        Self::start_with_options(McpOptions::default()).await
    }

    /// リクエストのないまま `idle_timeout` たったセッションを終えるサーバを動かす。
    pub async fn start_with_idle_timeout(idle_timeout: Duration) -> anyhow::Result<Self> {
        Self::start_with_options(McpOptions {
            idle_timeout,
            ..McpOptions::default()
        })
        .await
    }

    /// 時計を `clock` に差し替えたサーバを動かす。
    pub async fn start_with_clock(clock: &ManualClock) -> anyhow::Result<Self> {
        Self::start_with_options(McpOptions {
            clock: Arc::new(clock.clone()),
            ..McpOptions::default()
        })
        .await
    }

    /// `options` のサーバを動かす。
    pub async fn start_with_options(options: McpOptions) -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let cancellation_token = CancellationToken::new();
        let registry = Registry::new();
        let mcp = McpServer::with_options(registry.clone(), TOKEN, options);
        let handle = tokio::spawn({
            let mcp = mcp.clone();
            let cancellation_token = cancellation_token.clone();
            async move { mcp.serve(listener, cancellation_token).await }
        });
        Ok(Self {
            registry,
            mcp,
            dir: tempfile::tempdir()?,
            addr,
            cancellation_token,
            handle,
        })
    }

    /// 待ち受けているポート。
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// 待ち受けているアドレス。
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    fn url(&self) -> String {
        format!("http://{}/mcp", self.addr)
    }

    /// エージェントの代わりに MCP のクライアントとして接続し、`initialize` を済ませる。
    pub async fn connect(&self) -> anyhow::Result<Client> {
        self.connect_with(TOKEN, ClientConfig::default()).await
    }

    /// `clientInfo.name` を `name` にして接続する。
    pub async fn connect_as(&self, name: &str) -> anyhow::Result<Client> {
        self.connect_with(TOKEN, client_info(name)).await
    }

    /// `token` と `info` で接続する。
    pub async fn connect_with(&self, token: &str, info: ClientConfig) -> anyhow::Result<Client> {
        connect_url(&self.url(), token, info).await
    }

    /// 接続中のセッションのエージェントの名前。始まった順。
    pub fn session_names(&self) -> Vec<String> {
        self.mcp
            .sessions()
            .list()
            .into_iter()
            .map(|s| s.name)
            .collect()
    }

    /// HTTP のリクエストを 1 つ送る。`headers` はそのまま送る（`Host` も自動では付けない）。
    pub async fn http(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> anyhow::Result<HttpResponse> {
        http(self.addr, method, path, headers, body).await
    }

    /// 正しい `Host` と、`Bearer {token}`（`None` なら付けない）のヘッダ。
    pub fn headers(&self, token: Option<&str>) -> Vec<(String, String)> {
        let mut headers = vec![("Host".to_owned(), format!("127.0.0.1:{}", self.port()))];
        if let Some(token) = token {
            headers.push(("Authorization".to_owned(), format!("Bearer {token}")));
        }
        headers
    }

    /// 生の HTTP で `/mcp` に `initialize` を送る。`headers` に `Content-Type`・`Accept` を足して送る。
    pub async fn initialize(
        &self,
        headers: &[(&str, &str)],
        client_name: &str,
    ) -> anyhow::Result<HttpResponse> {
        initialize(self.addr, headers, client_name).await
    }

    /// 正しい `Host`・トークンで初期化し、`Mcp-Session-Id` を返す。
    pub async fn start_session(&self, client_name: &str) -> anyhow::Result<String> {
        let headers = self.headers(Some(TOKEN));
        let response = self.initialize(&borrow(&headers), client_name).await?;
        anyhow::ensure!(response.status == 200, "初期化の応答: {response:?}");
        response
            .header("mcp-session-id")
            .map(str::to_owned)
            .ok_or_else(|| anyhow::anyhow!("Mcp-Session-Id がない: {response:?}"))
    }

    /// `Mcp-Session-Id` を付けた DELETE でセッションを終える。
    pub async fn end_session(&self, session_id: &str) -> anyhow::Result<HttpResponse> {
        let mut headers = self.headers(Some(TOKEN));
        headers.push(("Mcp-Session-Id".to_owned(), session_id.to_owned()));
        self.http("DELETE", "/mcp", &borrow(&headers), "").await
    }

    /// 一時フォルダの（シンボリックリンクを解決した）絶対パス。SPEC の `/Users/u` に当たる。
    pub fn dir(&self) -> PathBuf {
        std::fs::canonicalize(self.dir.path()).expect("一時フォルダを解決できる")
    }

    /// 一時フォルダに `name` のファイルを `content` で書く。開きはしない。
    pub fn write(&self, name: &str, content: &str) -> anyhow::Result<PathBuf> {
        let path = self.dir().join(name);
        std::fs::write(&path, content)?;
        Ok(path)
    }

    /// 一時フォルダに `name` のファイルを `content` で書き、アプリで開く。
    pub fn open(&self, name: &str, content: &str) -> anyhow::Result<PathBuf> {
        let path = self.write(name, content)?;
        self.registry.open(&path)?;
        Ok(path)
    }

    pub async fn stop(self) -> anyhow::Result<()> {
        self.cancellation_token.cancel();
        self.handle.await??;
        Ok(())
    }

    /// 同じ本体（同じ履歴・同じトークン）を、もう 1 つの空いているポートで、相手が黙って消えた接続を作れる
    /// 待ち受けで動かす。[`Cuttable::cut`] のあとは、本体からはそれまでの接続の読み込みが何も起きないまま、
    /// 書き込みだけが失敗する（`curl -N` が落ちたのを本体がまだ知らない間に書こうとしたときに当たる）。
    /// 待ち受けは `self` を止めると一緒に止まる。
    pub async fn serve_cuttable(&self) -> anyhow::Result<Cuttable> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let cut = Arc::new(AtomicBool::new(false));
        let app = self
            .mcp
            .router(addr.port(), self.cancellation_token.child_token());
        let shutdown = self.cancellation_token.clone();
        let listener = CuttableListener {
            listener,
            cut: cut.clone(),
        };
        tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async move { shutdown.cancelled_owned().await })
                .await
        });
        Ok(Cuttable { addr, cut })
    }
}

/// [`TestServer::serve_cuttable`] の待ち受け。
pub struct Cuttable {
    addr: SocketAddr,
    cut: Arc<AtomicBool>,
}

impl Cuttable {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// これまでとこれからの接続を、相手が黙って消えたものにする。
    pub fn cut(&self) {
        self.cut.store(true, Ordering::SeqCst);
    }
}

struct CuttableListener {
    listener: TcpListener,
    cut: Arc<AtomicBool>,
}

impl axum::serve::Listener for CuttableListener {
    type Io = CuttableIo;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            if let Ok((stream, addr)) = self.listener.accept().await {
                let io = CuttableIo {
                    stream,
                    cut: self.cut.clone(),
                };
                return (io, addr);
            }
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        self.listener.local_addr()
    }
}

/// 切ったあとは、読み込みは何も起きず（`Pending` のまま）、書き込みは `BrokenPipe` で失敗する接続。
struct CuttableIo {
    stream: TcpStream,
    cut: Arc<AtomicBool>,
}

impl CuttableIo {
    fn is_cut(&self) -> bool {
        self.cut.load(Ordering::SeqCst)
    }
}

fn broken_pipe() -> std::io::Error {
    std::io::Error::from(std::io::ErrorKind::BrokenPipe)
}

impl AsyncRead for CuttableIo {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        if self.is_cut() {
            return Poll::Pending;
        }
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for CuttableIo {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        if self.is_cut() {
            return Poll::Ready(Err(broken_pipe()));
        }
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if self.is_cut() {
            return Poll::Ready(Err(broken_pipe()));
        }
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if self.is_cut() {
            return Poll::Ready(Err(broken_pipe()));
        }
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

/// `url` に `token` と `info` で接続し、`initialize` を済ませる。
pub async fn connect_url(url: &str, token: &str, info: ClientConfig) -> anyhow::Result<Client> {
    let transport = StreamableHttpClientTransport::from_config(
        StreamableHttpClientTransportConfig::with_uri(url.to_owned()).auth_header(token),
    );
    Ok(info.serve(transport).await?)
}

/// `clientInfo.name` が `name` のクライアントの設定。
pub fn client_info(name: &str) -> ClientConfig {
    ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new(name, "0"),
    )
}

/// `addr` に HTTP のリクエストを 1 つ送る。`headers` はそのまま送る（`Host` も自動では付けない）。
pub async fn http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> anyhow::Result<HttpResponse> {
    let mut request = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    if !body.is_empty() {
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    request.push_str("\r\n");
    request.push_str(body);
    let mut stream = TcpStream::connect(addr).await?;
    stream.write_all(request.as_bytes()).await?;
    tokio::time::timeout(Duration::from_secs(10), read_response(&mut stream)).await?
}

/// 生の HTTP で `addr` の `/mcp` に `initialize` を送る。`headers` に `Content-Type`・`Accept` を足して送る。
pub async fn initialize(
    addr: SocketAddr,
    headers: &[(&str, &str)],
    client_name: &str,
) -> anyhow::Result<HttpResponse> {
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": client_name, "version": "0"},
        },
    })
    .to_string();
    let mut all = headers.to_vec();
    all.push(("Content-Type", "application/json"));
    all.push(("Accept", "application/json, text/event-stream"));
    http(addr, "POST", "/mcp", &all, &body).await
}

/// 127.0.0.1 の今空いているポート。
pub fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .expect("空いているポートを取れる")
        .port()
}

/// `(String, String)` のヘッダを [`TestServer::http`] に渡す形にする。
pub fn borrow(headers: &[(String, String)]) -> Vec<(&str, &str)> {
    headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

/// HTTP の応答。本文は `Content-Length` があるときだけ読む（SSE の応答は読まない）。
#[derive(Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl HttpResponse {
    /// 名前（大文字・小文字を区別しない）が `name` のヘッダの値。
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

async fn read_response(stream: &mut TcpStream) -> anyhow::Result<HttpResponse> {
    let mut buffer = Vec::new();
    let head_end = loop {
        if let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break end;
        }
        let mut chunk = [0; 1024];
        let n = stream.read(&mut chunk).await?;
        anyhow::ensure!(n > 0, "応答のヘッダの途中で切れた");
        buffer.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8(buffer[..head_end].to_vec())?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split(' ').nth(1))
        .ok_or_else(|| anyhow::anyhow!("状態の行がない: {head}"))?
        .parse()?;
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(n, v)| (n.trim().to_owned(), v.trim().to_owned()))
        .collect();
    let mut response = HttpResponse {
        status,
        headers,
        body: String::new(),
    };
    if let Some(length) = response.header("content-length") {
        let length: usize = length.parse()?;
        let mut body = buffer[head_end + 4..].to_vec();
        while body.len() < length {
            let mut chunk = [0; 1024];
            let n = stream.read(&mut chunk).await?;
            anyhow::ensure!(n > 0, "応答の本文の途中で切れた");
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(length);
        response.body = String::from_utf8(body)?;
    }
    Ok(response)
}

/// `condition` が真になるまで待つ。`timeout` を過ぎたら偽を返す。
pub async fn eventually(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    while tokio::time::Instant::now() < deadline {
        if condition() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    condition()
}

/// ツールを呼ぶ。`arguments` は JSON のオブジェクト。
pub async fn call(client: &Client, name: &str, arguments: Value) -> anyhow::Result<CallToolResult> {
    let mut params = CallToolRequestParams::new(name.to_owned());
    if let Value::Object(arguments) = arguments {
        params = params.with_arguments(arguments);
    }
    Ok(client.call_tool(params).await?)
}

/// 成功の結果の `structuredContent`。text の内容が同じ JSON であることも確かめる。
pub fn structured(result: &CallToolResult) -> Value {
    assert_ne!(result.is_error, Some(true), "成功の結果: {result:?}");
    let structured = result
        .structured_content
        .clone()
        .expect("structuredContent がある");
    assert_eq!(result.content.len(), 1);
    let text = result.content[0]
        .as_text()
        .expect("text の内容")
        .text
        .clone();
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), structured);
    structured
}

/// エラーの結果の text の内容。`structuredContent` がないことも確かめる。
pub fn error_text(result: &CallToolResult) -> String {
    assert_eq!(result.is_error, Some(true), "エラーの結果: {result:?}");
    assert!(result.structured_content.is_none());
    assert_eq!(result.content.len(), 1);
    result.content[0]
        .as_text()
        .expect("text の内容")
        .text
        .clone()
}

/// 結果の JSON から文書の版（`version`）と人間が選んでいるか（`list_documents` の `active`・`focused`）を除く
/// （オブジェクトの中のもの）。それらがほかの条件の確かめに関わらないときに、残りを丸ごと比べるために使う。除く前に、
/// どの `version` も 1 以上の整数で、`active`・`focused` が真偽値であることを確かめる。
pub fn without_versions_and_selection(mut value: Value) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                if let Some(version) = map.remove("version") {
                    assert!(
                        version.as_u64().is_some_and(|v| v >= 1),
                        "version は 1 以上の整数: {version}"
                    );
                }
                for key in ["active", "focused"] {
                    if let Some(flag) = map.remove(key) {
                        assert!(flag.is_boolean(), "{key} は真偽値: {flag}");
                    }
                }
                map.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut value);
    value
}

/// 本体のタブの状態（アプリの `TabState` と同じく、ロックして読み書きする）。
pub type SharedTabs = Arc<Mutex<Tabs>>;

/// `server` の `list_documents` の `active`・`focused` を、呼ばれるたびに `tabs` と `windows` から決めるようにする
/// （アプリの `src-tauri/src/tabs.rs` の `selection_source` と同じ手順）。
pub fn watch_selection(server: &TestServer, tabs: &SharedTabs, windows: &DocumentWindows) {
    let (tabs, windows) = (tabs.clone(), windows.clone());
    server.mcp.set_selection_source(Arc::new(move || {
        let selected = tabs.lock().unwrap().selected_documents();
        HumanSelection::resolve(&selected, &windows)
    }));
}

/// `create_untitled_document` で開いた文書（開いた順）。
pub type CreatedUntitled = Arc<Mutex<Vec<OpenedWindow>>>;

/// `server` の `create_untitled_document` を、アプリ（`src-tauri/src/commands/document.rs` の `untitled_opener`）と
/// 同じく `DocumentWindows::open_untitled_for_agent` で開き、`tabs` の最後に前面にあった文書のウィンドウのタブに
/// 置く（`Tabs::place`）ようにする。`quitting` が `true` の間は、終了の手順の途中として断る。開いた文書は返り値に入る。
pub fn watch_untitled(
    server: &TestServer,
    tabs: &SharedTabs,
    windows: &DocumentWindows,
    quitting: &Arc<AtomicBool>,
) -> CreatedUntitled {
    let created = CreatedUntitled::default();
    let (tabs, windows, registry, quitting, record) = (
        tabs.clone(),
        windows.clone(),
        server.registry.clone(),
        quitting.clone(),
        created.clone(),
    );
    server
        .mcp
        .set_untitled_opener(Arc::new(move |prepare: UntitledPrepare| {
            let opened = windows.open_untitled_for_agent(
                &registry,
                quitting.load(Ordering::SeqCst),
                prepare,
            )?;
            tabs.lock().unwrap().place(&opened.label);
            let document = opened.document.clone();
            record.lock().unwrap().push(opened);
            Ok(document)
        }));
    created
}

/// パスを結果の JSON の文字列と比べる形にする。
pub fn path_str(path: &Path) -> String {
    path.display().to_string()
}

/// 文書のウィンドウの代わり。画面の Yjs の複製に当たる yrs の `Doc` と、本体から届いたメッセージ。
pub struct FakeWindow {
    pub label: String,
    pub doc: Doc,
    pub text: TextRef,
    pub inbox: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl FakeWindow {
    /// `path` の文書のウィンドウを開いて正本につなぎ、SyncStep1 から同期を済ませる。
    pub fn open(
        windows: &DocumentWindows,
        server: &TestServer,
        path: &Path,
    ) -> anyhow::Result<Self> {
        Self::open_in(windows, &server.registry, path)
    }

    /// [`Self::open`] と同じ。文書は `registry` に開く。
    pub fn open_in(
        windows: &DocumentWindows,
        registry: &Registry,
        path: &Path,
    ) -> anyhow::Result<Self> {
        let opened = windows.open(registry, path)?;
        Self::connect(windows, opened)
    }

    /// 「新規作成」（Cmd+N）で名称未設定の文書のウィンドウ（タブ）を開いて正本につなぎ、同期を済ませる。
    pub fn open_untitled(windows: &DocumentWindows, registry: &Registry) -> anyhow::Result<Self> {
        Self::connect(windows, windows.open_untitled(registry))
    }

    /// 開いた文書 `opened` のウィンドウを正本につなぎ、SyncStep1 から同期を済ませる。
    pub fn connect(windows: &DocumentWindows, opened: OpenedWindow) -> anyhow::Result<Self> {
        // 画面の Yjs と同じく、位置は UTF-16 で数える。
        let doc = Doc::with_options(Options {
            client_id: yrs::block::ClientID::new(100),
            offset_kind: OffsetKind::Utf16,
            ..Options::default()
        });
        let text = doc.get_or_insert_text("content");
        let inbox = Arc::new(Mutex::new(Vec::new()));
        let send: Sender = Arc::new({
            let inbox = inbox.clone();
            move |bytes: Vec<u8>| inbox.lock().unwrap().push(bytes)
        });
        windows.connect(&opened.label, send)?;
        let window = Self {
            label: opened.label,
            doc,
            text,
            inbox,
        };
        let step1 = SyncMessage::SyncStep1(window.doc.transact().state_vector());
        windows.receive(&window.label, &step1.encode_v1())?;
        window.process(windows)?;
        Ok(window)
    }

    /// 本体から届いたメッセージを入れる。SyncStep1 には SyncStep2 を返す。
    pub fn process(&self, windows: &DocumentWindows) -> anyhow::Result<()> {
        self.process_observing(windows, |_| {})
    }

    /// [`Self::process`] と同じ。更新を 1 つ入れるたびに、その時点の内容を `observe` に渡す。
    pub fn process_observing(
        &self,
        windows: &DocumentWindows,
        mut observe: impl FnMut(String),
    ) -> anyhow::Result<()> {
        loop {
            let messages = std::mem::take(&mut *self.inbox.lock().unwrap());
            if messages.is_empty() {
                return Ok(());
            }
            for bytes in messages {
                match SyncMessage::decode_v1(&bytes)? {
                    SyncMessage::SyncStep1(sv) => {
                        let diff = self.doc.transact().encode_diff_v1(&sv);
                        windows.receive(&self.label, &SyncMessage::SyncStep2(diff).encode_v1())?;
                    }
                    SyncMessage::SyncStep2(update) | SyncMessage::Update(update) => {
                        self.doc
                            .transact_mut()
                            .apply_update(Update::decode_v1(&update)?)?;
                        observe(self.content());
                    }
                }
            }
        }
    }

    /// 人間が文書の末尾に `s` を打ったことにし、その更新を正本に送る。
    pub fn type_at_end(&self, windows: &DocumentWindows, s: &str) -> anyhow::Result<()> {
        let len = self.text.len(&self.doc.transact());
        let update = self.type_locally(len, s);
        self.send(windows, &update)
    }

    /// 人間が UTF-16 で `index` の位置に `s` を打ったことにする。正本にはまだ送らず、送るメッセージを返す。
    pub fn type_locally(&self, index: u32, s: &str) -> Vec<u8> {
        let before: StateVector = self.doc.transact().state_vector();
        {
            let mut txn = self.doc.transact_mut();
            self.text.insert(&mut txn, index, s);
        }
        let update = self.doc.transact().encode_diff_v1(&before);
        SyncMessage::Update(update).encode_v1()
    }

    /// 人間が UTF-16 で `index` の位置から `len` 文字を消したことにし（取り消し・Backspace）、その更新を正本に送る。
    pub fn delete_at(&self, windows: &DocumentWindows, index: u32, len: u32) -> anyhow::Result<()> {
        let before: StateVector = self.doc.transact().state_vector();
        {
            let mut txn = self.doc.transact_mut();
            self.text.remove_range(&mut txn, index, len);
        }
        let update = self.doc.transact().encode_diff_v1(&before);
        self.send(windows, &SyncMessage::Update(update).encode_v1())
    }

    /// [`Self::type_locally`] のメッセージを正本に送る。
    pub fn send(&self, windows: &DocumentWindows, message: &[u8]) -> anyhow::Result<()> {
        windows.receive(&self.label, message)?;
        Ok(())
    }

    pub fn content(&self) -> String {
        self.text.get_string(&self.doc.transact())
    }
}

/// 閉じる対象（同じウィンドウのタブの文書）。名前はタブの名前と同じ決め方（`tabs::document_tab_names`）にする。
pub fn targets(windows: &DocumentWindows, labels: &[&str]) -> Vec<Target> {
    let documents: Vec<(Option<PathBuf>, String)> = labels
        .iter()
        .map(|label| {
            let document = windows.document(label).expect("開いている");
            (document.path(), document.name())
        })
        .collect();
    let refs: Vec<(Option<&Path>, &str)> = documents
        .iter()
        .map(|(path, name)| (path.as_deref(), name.as_str()))
        .collect();
    labels
        .iter()
        .zip(document_tab_names(&refs))
        .map(|(label, name)| Target {
            document: (*label).to_owned(),
            file_name: windows.document(label).expect("開いている").name(),
            name,
        })
        .collect()
}

/// 閉じる・終了の確かめ（`src-tauri/src/closing.rs` が `CloseFlow` で進めるもの）を、ダイアログを出す代わりに
/// 次のダイアログを返して進める。
pub struct Closer<'a> {
    pub windows: &'a DocumentWindows,
    pub registry: &'a Registry,
    pub labels: Vec<String>,
    pub flow: CloseFlow,
}

impl<'a> Closer<'a> {
    /// `labels` の文書を閉じる（Cmd+W・閉じるボタン・終了）。送り切りの返事は来たとする。
    pub fn new(windows: &'a DocumentWindows, registry: &'a Registry, labels: &[&str]) -> Self {
        Self::unsynced(windows, registry, labels, &[])
    }

    /// [`Self::new`] と同じ。ただし `unsynced` の文書は送り切りの返事が来なかったとする。
    pub fn unsynced(
        windows: &'a DocumentWindows,
        registry: &'a Registry,
        labels: &[&str],
        unsynced: &[&str],
    ) -> Self {
        Self {
            windows,
            registry,
            labels: labels.iter().map(|l| (*l).to_owned()).collect(),
            flow: CloseFlow::new(unsynced.iter().map(|l| (*l).to_owned())),
        }
    }

    /// 次にすること。[`Step::Close`] なら、まだ開いている対象を書かずに閉じる。
    pub fn next(&mut self) -> Step {
        self.labels
            .retain(|label| self.windows.document(label).is_some());
        let labels: Vec<&str> = self.labels.iter().map(String::as_str).collect();
        let step = self
            .flow
            .next(self.windows, &targets(self.windows, &labels));
        if step == Step::Close {
            for label in &self.labels {
                self.windows.close(self.registry, label);
            }
        }
        step
    }

    /// 確かめのダイアログで押す。
    pub fn confirm(&mut self, answer: Answer) {
        self.flow.confirmed(self.windows, answer);
    }

    /// 上書きの確かめのシートで押す。
    pub fn overwrite(&mut self, answer: with_editor_core::save::OverwriteAnswer) {
        self.flow.overwrite_answered(self.windows, answer);
    }

    /// 閉じられないときのダイアログで押す（`discard` なら「保存せずに閉じる」）。
    pub fn cannot_close(&mut self, discard: bool) {
        self.flow.cannot_close_answered(discard);
    }

    /// 名称未設定の文書の最初の保存の保存先の画面（[`Step::SaveUntitled`]）で `chosen` を決める（`None` なら取り消す）。
    /// 知らせるダイアログを出すなら、その中身を返す。
    pub fn save_untitled(&mut self, chosen: Option<&Path>) -> Option<Notice> {
        let saved = chosen.map(|chosen| {
            let Step::SaveUntitled { document } = self.flow.next(self.windows, &[]) else {
                panic!("最初の保存の画面を出している");
            };
            self.windows.save_untitled(self.registry, &document, chosen)
        });
        self.flow.untitled_answered(saved)
    }
}

/// `/events` の SSE の 1 つの接続（`curl -N` に当たる）。応答の本文を `Transfer-Encoding: chunked` から戻し、行ごとに読む。
pub struct EventStream {
    stream: TcpStream,
    raw: Vec<u8>,
    decoded: Vec<u8>,
    chunked: bool,
    ended: bool,
    pub status: u16,
    pub headers: Vec<(String, String)>,
}

/// SSE の 1 つのイベント。
#[derive(Debug, Clone)]
pub struct SseEvent {
    pub id: Option<String>,
    pub event: Option<String>,
    pub data: String,
}

impl SseEvent {
    /// `data` の JSON。
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.data).expect("data は JSON")
    }
}

impl EventStream {
    /// `addr` の `/events` に `headers` だけを付けて GET し、応答のヘッダまで読む。
    pub async fn connect(addr: SocketAddr, headers: &[(&str, &str)]) -> anyhow::Result<Self> {
        let mut request = "GET /events HTTP/1.1\r\n".to_owned();
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("\r\n");
        let mut stream = TcpStream::connect(addr).await?;
        stream.write_all(request.as_bytes()).await?;
        let mut buffer = Vec::new();
        let head_end = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                    return anyhow::Ok(end);
                }
                let mut chunk = [0; 1024];
                let n = stream.read(&mut chunk).await?;
                anyhow::ensure!(n > 0, "応答のヘッダの途中で切れた");
                buffer.extend_from_slice(&chunk[..n]);
            }
        })
        .await??;
        let head = String::from_utf8(buffer[..head_end].to_vec())?;
        let mut lines = head.split("\r\n");
        let status = lines
            .next()
            .and_then(|line| line.split(' ').nth(1))
            .ok_or_else(|| anyhow::anyhow!("状態の行がない: {head}"))?
            .parse()?;
        let headers: Vec<(String, String)> = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(n, v)| (n.trim().to_owned(), v.trim().to_owned()))
            .collect();
        let chunked = headers.iter().any(|(n, v)| {
            n.eq_ignore_ascii_case("transfer-encoding") && v.eq_ignore_ascii_case("chunked")
        });
        let rest = buffer[head_end + 4..].to_vec();
        let mut this = Self {
            stream,
            raw: Vec::new(),
            decoded: Vec::new(),
            chunked,
            ended: false,
            status,
            headers,
        };
        this.take(&rest);
        Ok(this)
    }

    /// 正しい `Host` とトークン `token` で `server` の `/events` につなぐ。`extra` のヘッダを足す。
    pub async fn open(
        server: &TestServer,
        token: &str,
        extra: &[(&str, &str)],
    ) -> anyhow::Result<Self> {
        Self::open_at(server.addr(), token, extra).await
    }

    /// 正しい `Host` とトークン `token` で `addr` の `/events` につなぐ。`extra` のヘッダを足す。
    pub async fn open_at(
        addr: SocketAddr,
        token: &str,
        extra: &[(&str, &str)],
    ) -> anyhow::Result<Self> {
        let host = format!("127.0.0.1:{}", addr.port());
        let authorization = format!("Bearer {token}");
        let mut headers = vec![
            ("Host", host.as_str()),
            ("Authorization", authorization.as_str()),
        ];
        headers.extend_from_slice(extra);
        Self::connect(addr, &headers).await
    }

    /// 名前（大文字・小文字を区別しない）が `name` のヘッダの値。
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// 届いたバイト列を本文に戻す。
    fn take(&mut self, bytes: &[u8]) {
        if !self.chunked {
            self.decoded.extend_from_slice(bytes);
            return;
        }
        self.raw.extend_from_slice(bytes);
        loop {
            let Some(line_end) = self.raw.windows(2).position(|w| w == b"\r\n") else {
                return;
            };
            let size_text = String::from_utf8_lossy(&self.raw[..line_end]).to_string();
            let size_text = size_text.split(';').next().unwrap_or("").trim().to_owned();
            let size = usize::from_str_radix(&size_text, 16).expect("chunk の長さ");
            if size == 0 {
                self.ended = true;
                self.raw.clear();
                return;
            }
            let start = line_end + 2;
            if self.raw.len() < start + size + 2 {
                return;
            }
            self.decoded
                .extend_from_slice(&self.raw[start..start + size]);
            self.raw.drain(..start + size + 2);
        }
    }

    /// 次の行（`\n` を除く）。`wait` のあいだに届かなければ `Ok(None)`。接続が切れたらエラー。
    pub async fn line(&mut self, wait: Duration) -> anyhow::Result<Option<String>> {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            if let Some(end) = self.decoded.iter().position(|b| *b == b'\n') {
                let line = String::from_utf8(self.decoded[..end].to_vec())?;
                self.decoded.drain(..=end);
                return Ok(Some(line));
            }
            anyhow::ensure!(!self.ended, "接続が終わった");
            let mut chunk = [0; 4096];
            match tokio::time::timeout_at(deadline, self.stream.read(&mut chunk)).await {
                Err(_) => return Ok(None),
                Ok(Ok(0)) => anyhow::bail!("接続が切れた"),
                Ok(Ok(n)) => self.take(&chunk[..n]),
                Ok(Err(e)) => return Err(e.into()),
            }
        }
    }

    /// `wait` のあいだに必ず届く次の行。
    pub async fn expect_line(&mut self, wait: Duration) -> anyhow::Result<String> {
        self.line(wait)
            .await?
            .ok_or_else(|| anyhow::anyhow!("{wait:?} のあいだに行が届かない"))
    }

    /// 次のイベント（`id:`・`event:`・`data:` と空の行）。コメントと `retry:` の行は飛ばす。
    pub async fn event(&mut self, wait: Duration) -> anyhow::Result<SseEvent> {
        let deadline = tokio::time::Instant::now() + wait;
        let mut event = SseEvent {
            id: None,
            event: None,
            data: String::new(),
        };
        let mut has_data = false;
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            let line = self.expect_line(left).await?;
            if line.is_empty() {
                if has_data {
                    return Ok(event);
                }
                continue;
            }
            if let Some(id) = line.strip_prefix("id: ") {
                event.id = Some(id.to_owned());
            } else if let Some(kind) = line.strip_prefix("event: ") {
                event.event = Some(kind.to_owned());
            } else if let Some(data) = line.strip_prefix("data: ") {
                event.data = data.to_owned();
                has_data = true;
            }
        }
    }

    /// `wait` のあいだに接続が切れたか（届いた行は捨てる）。
    pub async fn closed_within(&mut self, wait: Duration) -> bool {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            match self.line(left).await {
                Err(_) => return true,
                Ok(None) => return false,
                Ok(Some(_)) => {}
            }
        }
    }
}

/// 名前の変更・移動の追いかけ方。`root` の `.Trash` をホームのフォルダのゴミ箱とする。macOS では OS の手がかり（NSURL の
/// ブックマーク）を使う。ほかの OS（CI の Linux）は追いかけないので、ブックマークの代わりに、ファイルを指すもの
/// （デバイスと inode）で `root` の中を探す手がかりに差し替える（名前を変えても・同じボリュームの中で動かしても同じ
/// ファイルを指し、写して元を消すと別のファイルになるのはブックマークと同じ）。
pub fn follow(root: &Path) -> with_editor_core::follow::Follow {
    use with_editor_core::follow::{Follow, SystemLocator};
    if cfg!(target_os = "macos") {
        Follow::new(Arc::new(SystemLocator), Some(root.to_owned()))
    } else {
        Follow::new(
            Arc::new(InodeLocator {
                root: root.to_owned(),
            }),
            Some(root.to_owned()),
        )
    }
}

/// ファイルを指すもの（デバイスと inode）で `root` の中を探す手がかり（[`follow`]）。
struct InodeLocator {
    root: PathBuf,
}

#[cfg(unix)]
impl with_editor_core::follow::Locator for InodeLocator {
    fn remember(&self, path: &Path) -> Option<with_editor_core::follow::Bookmark> {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::metadata(path).ok()?;
        let mut bytes = meta.dev().to_le_bytes().to_vec();
        bytes.extend(meta.ino().to_le_bytes());
        Some(with_editor_core::follow::Bookmark::new(bytes))
    }

    fn locate(&self, bookmark: &with_editor_core::follow::Bookmark) -> Option<PathBuf> {
        use std::os::unix::fs::MetadataExt;
        let bytes = bookmark.as_bytes();
        let dev = u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?);
        let ino = u64::from_le_bytes(bytes.get(8..16)?.try_into().ok()?);
        let mut dirs = vec![self.root.clone()];
        while let Some(dir) = dirs.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                    continue;
                };
                if meta.is_dir() {
                    dirs.push(entry.path());
                } else if meta.is_file() && meta.dev() == dev && meta.ino() == ino {
                    return Some(entry.path());
                }
            }
        }
        None
    }
}

#[cfg(not(unix))]
impl with_editor_core::follow::Locator for InodeLocator {
    fn remember(&self, _path: &Path) -> Option<with_editor_core::follow::Bookmark> {
        None
    }

    fn locate(&self, _bookmark: &with_editor_core::follow::Bookmark) -> Option<PathBuf> {
        None
    }
}
