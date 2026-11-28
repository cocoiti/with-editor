//! 受け入れテストの共通の部品。

use std::path::{Path, PathBuf};

use rmcp::{
    RoleClient, ServiceExt,
    model::{CallToolRequestParams, CallToolResult, ClientConfig},
    service::RunningService,
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::Value;
use tokio::{net::TcpListener, task::JoinHandle};
use tokio_util::sync::CancellationToken;
use with_editor_core::document::Registry;

/// テストのために 127.0.0.1 の空いているポートで動かす本体の MCP サーバ。
///
/// 開いている文書の登録簿（`registry`）を直接触れる。文書は一時フォルダ（`dir`）に書いて開く。
pub struct TestServer {
    pub registry: Registry,
    dir: tempfile::TempDir,
    url: String,
    cancellation_token: CancellationToken,
    handle: JoinHandle<std::io::Result<()>>,
}

impl TestServer {
    pub async fn start() -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/mcp", listener.local_addr()?);
        let cancellation_token = CancellationToken::new();
        let registry = Registry::new();
        let handle = tokio::spawn(with_editor_core::mcp::serve(
            listener,
            registry.clone(),
            cancellation_token.clone(),
        ));
        Ok(Self {
            registry,
            dir: tempfile::tempdir()?,
            url,
            cancellation_token,
            handle,
        })
    }

    /// エージェントの代わりに MCP のクライアントとして接続し、`initialize` を済ませる。
    pub async fn connect(&self) -> anyhow::Result<RunningService<RoleClient, ClientConfig>> {
        let transport = StreamableHttpClientTransport::from_config(
            StreamableHttpClientTransportConfig::with_uri(self.url.clone()),
        );
        Ok(ClientConfig::default().serve(transport).await?)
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
}

/// ツールを呼ぶ。`arguments` は JSON のオブジェクト。
pub async fn call(
    client: &RunningService<RoleClient, ClientConfig>,
    name: &str,
    arguments: Value,
) -> anyhow::Result<CallToolResult> {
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

/// パスを結果の JSON の文字列と比べる形にする。
pub fn path_str(path: &Path) -> String {
    path.display().to_string()
}
