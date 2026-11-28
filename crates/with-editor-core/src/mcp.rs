//! MCP サーバ（Streamable HTTP）。
//!
//! いまは骨組みだけで、ツールを持たない。認証・Origin の検査・ツールは
//! `docs/spec/mcp.md` の Issue で足す。アプリの起動からはまだ呼ばない。

use axum::Router;
use rmcp::{
    ServerHandler,
    model::{Implementation, ServerCapabilities, ServerConfig},
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

/// MCP の `initialize` の応答で名乗るサーバの名前。
pub const SERVER_NAME: &str = "with-editor";

/// MCP の 1 つのセッションを受け持つハンドラ。
#[derive(Debug, Clone, Default)]
pub struct WithEditorServer;

impl ServerHandler for WithEditorServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")))
    }
}

/// `/mcp` で Streamable HTTP を受け付ける axum の Router を作る。
pub fn router(cancellation_token: CancellationToken) -> Router {
    let service: StreamableHttpService<WithEditorServer, LocalSessionManager> =
        StreamableHttpService::new(
            || Ok(WithEditorServer),
            Default::default(),
            StreamableHttpServerConfig::default().with_cancellation_token(cancellation_token),
        );
    Router::new().nest_service("/mcp", service)
}

/// `listener` で MCP サーバを動かし、`cancellation_token` が取り消されるまで待ち受ける。
pub async fn serve(
    listener: TcpListener,
    cancellation_token: CancellationToken,
) -> std::io::Result<()> {
    let app = router(cancellation_token.child_token());
    axum::serve(listener, app)
        .with_graceful_shutdown(async move { cancellation_token.cancelled_owned().await })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_info_names_the_server_and_enables_tools() {
        let info = WithEditorServer.get_info();

        assert_eq!(info.server_info.name, SERVER_NAME);
        assert!(info.capabilities.tools.is_some());
    }
}
