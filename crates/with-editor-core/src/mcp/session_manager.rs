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

    /// 初期化が済んだ `id` のセッションを [`Sessions`] に足す。
    ///
    /// rmcp はセッションの worker を `initialize_session` より先に動かすため、worker が初期化の応答を
    /// 返した直後に終わり（リクエストのない時間の超過・サーバの停止など）、`close_session` が
    /// ここより先に走ることがある。そのときは `Sessions::end` が空振りし、あとから足したセッションが
    /// 一覧に残り続ける。足したあとで `inner` にまだあるかを確かめ、なければ終える。
    ///
    /// `close_session` は `inner` から外してから `Sessions::end` を呼ぶので、`inner` から外れるのが
    /// ここで確かめるより前ならここで終え、後なら `close_session` の `end` が足したものを終える。
    async fn record_start(&self, id: &SessionId, name: Option<&str>) {
        self.sessions.start(id, name);
        if !self.inner.has_session(id).await.unwrap_or(false) {
            self.sessions.end(id);
        }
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
            self.record_start(id, name.as_deref()).await;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_session_closed_before_its_start_is_recorded_does_not_stay_listed() {
        let sessions = Sessions::new();
        let manager = TrackedSessionManager::new(LocalSessionManager::default(), sessions.clone());
        let (id, _transport) = manager.create_session().await.unwrap();

        // worker が初期化の応答のあとすぐ終わり、close_session が先に走った順番。
        manager.close_session(&id).await.unwrap();
        manager.record_start(&id, Some("x")).await;

        assert!(sessions.list().is_empty());
    }

    #[tokio::test]
    async fn a_live_session_is_listed_and_ends_on_close() {
        let sessions = Sessions::new();
        let manager = TrackedSessionManager::new(LocalSessionManager::default(), sessions.clone());
        let (id, _transport) = manager.create_session().await.unwrap();

        manager.record_start(&id, Some("x")).await;
        assert_eq!(sessions.get(&id).map(|s| s.name), Some("x".to_owned()));

        manager.close_session(&id).await.unwrap();
        assert!(sessions.list().is_empty());
    }
}
