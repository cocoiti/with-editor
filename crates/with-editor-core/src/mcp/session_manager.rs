//! rmcp の `LocalSessionManager` を包み、セッションの始まり・終わりを [`Sessions`] に伝える。
//!
//! rmcp は、初期化（`initialize_session`）と、終わり（DELETE・リクエストのない時間の超過・
//! サーバの停止のどれでも `close_session`）をここに通す。

use futures::Stream;
use rmcp::{
    model::{ClientJsonRpcMessage, ClientRequest, ServerJsonRpcMessage},
    transport::streamable_http_server::{
        SessionId, SessionManager,
        session::{
            ServerSseMessage,
            local::{LocalSessionManager, LocalSessionManagerError},
        },
    },
};

use crate::session::Sessions;

/// セッションの始まり・終わりを [`Sessions`] に記録する `SessionManager`。
#[derive(Debug)]
pub struct TrackedSessionManager {
    inner: LocalSessionManager,
    sessions: Sessions,
}

impl TrackedSessionManager {
    pub fn new(inner: LocalSessionManager, sessions: Sessions) -> Self {
        Self { inner, sessions }
    }
}

/// 初期化のメッセージの `clientInfo.name`。
fn client_name(message: &ClientJsonRpcMessage) -> Option<String> {
    match message {
        ClientJsonRpcMessage::Request(request) => match &request.request {
            ClientRequest::InitializeRequest(init) => Some(init.params.client_info.name.clone()),
            _ => None,
        },
        _ => None,
    }
}

impl SessionManager for TrackedSessionManager {
    type Error = LocalSessionManagerError;
    type Transport = <LocalSessionManager as SessionManager>::Transport;

    async fn create_session(&self) -> Result<(SessionId, Self::Transport), Self::Error> {
        self.inner.create_session().await
    }

    async fn initialize_session(
        &self,
        id: &SessionId,
        message: ClientJsonRpcMessage,
    ) -> Result<ServerJsonRpcMessage, Self::Error> {
        let name = client_name(&message);
        let response = self.inner.initialize_session(id, message).await?;
        if matches!(response, ServerJsonRpcMessage::Response(_)) {
            self.sessions.start(id, name.as_deref());
        }
        Ok(response)
    }

    async fn has_session(&self, id: &SessionId) -> Result<bool, Self::Error> {
        self.inner.has_session(id).await
    }

    async fn close_session(&self, id: &SessionId) -> Result<(), Self::Error> {
        let result = self.inner.close_session(id).await;
        self.sessions.end(id);
        result
    }

    async fn create_stream(
        &self,
        id: &SessionId,
        message: ClientJsonRpcMessage,
    ) -> Result<impl Stream<Item = ServerSseMessage> + Send + Sync + 'static, Self::Error> {
        self.inner.create_stream(id, message).await
    }

    async fn accept_message(
        &self,
        id: &SessionId,
        message: ClientJsonRpcMessage,
    ) -> Result<(), Self::Error> {
        self.inner.accept_message(id, message).await
    }

    async fn create_standalone_stream(
        &self,
        id: &SessionId,
    ) -> Result<impl Stream<Item = ServerSseMessage> + Send + Sync + 'static, Self::Error> {
        self.inner.create_standalone_stream(id).await
    }

    async fn resume(
        &self,
        id: &SessionId,
        last_event_id: String,
    ) -> Result<impl Stream<Item = ServerSseMessage> + Send + Sync + 'static, Self::Error> {
        self.inner.resume(id, last_event_id).await
    }
}
