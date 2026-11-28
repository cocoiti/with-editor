//! 受け入れテストの共通の部品。

use rmcp::{
    RoleClient, ServiceExt,
    model::ClientConfig,
    service::RunningService,
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use tokio::{net::TcpListener, task::JoinHandle};
use tokio_util::sync::CancellationToken;

/// テストのために 127.0.0.1 の空いているポートで動かす本体の MCP サーバ。
pub struct TestServer {
    url: String,
    cancellation_token: CancellationToken,
    handle: JoinHandle<std::io::Result<()>>,
}

impl TestServer {
    pub async fn start() -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/mcp", listener.local_addr()?);
        let cancellation_token = CancellationToken::new();
        let handle = tokio::spawn(with_editor_core::mcp::serve(
            listener,
            cancellation_token.clone(),
        ));
        Ok(Self {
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

    pub async fn stop(self) -> anyhow::Result<()> {
        self.cancellation_token.cancel();
        self.handle.await??;
        Ok(())
    }
}
