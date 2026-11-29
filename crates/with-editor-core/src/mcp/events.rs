//! イベントの流れ `GET /events` の SSE（`docs/spec/chat.md` の「イベントの流れ」）。
//!
//! 接続の検査（Host → Origin → Authorization）は `/mcp` と同じミドルウェア（[`super::access`]）が先に行う。
//! ここは検査を通ったリクエストを受け、[`Chat::connect`] でつないで、送り直すイベント・新しいイベント・
//! 15 秒ごとの `: ping` を書く（`docs/adr/2026-11-29-agent-events-over-sse.md`）。

use std::{convert::Infallible, time::Duration};

use axum::{
    body::{Body, Bytes},
    http::{
        HeaderMap, HeaderValue, Method, StatusCode,
        header::{ALLOW, CACHE_CONTROL, CONTENT_TYPE},
    },
    response::{IntoResponse, Response},
};
use futures::stream;
use tokio_util::sync::CancellationToken;

use crate::{
    chat::{Chat, Event, Subscription, TooManyConnections},
    clock::Sleep,
};

/// `: ping` を送る間隔。
pub const PING_INTERVAL: Duration = Duration::from_secs(15);

/// つないだ直後に送る、つなぎ直すまでの待ち時間（ミリ秒）。
pub const RETRY_MILLIS: u64 = 3000;

/// SSE の応答の `Content-Type`。
pub const CONTENT_TYPE_EVENT_STREAM: &str = "text/event-stream; charset=utf-8";

const LAST_EVENT_ID: &str = "last-event-id";

fn text_plain(status: StatusCode, body: &'static str) -> Response {
    (
        status,
        [(CONTENT_TYPE, HeaderValue::from_static("text/plain"))],
        body,
    )
        .into_response()
}

/// `Last-Event-ID` の整数。ない・整数でなければ `None`。
fn last_event_id(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(LAST_EVENT_ID)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// 1 つのイベントを `id:`・`event:`・`data:` の 3 行と空の行にする。
pub fn format_event(event: &Event) -> String {
    format!(
        "id: {}\nevent: {}\ndata: {}\n\n",
        event.id, event.kind, event.data
    )
}

/// `/events` へのリクエスト（検査を通ったもの）に応える。GET 以外は 405。
pub async fn handle(
    chat: Chat,
    shutdown: CancellationToken,
    method: Method,
    headers: HeaderMap,
) -> Response {
    if method != Method::GET {
        let mut response = text_plain(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed");
        response
            .headers_mut()
            .insert(ALLOW, HeaderValue::from_static("GET"));
        return response;
    }
    let subscription = match chat.connect(last_event_id(&headers), &shutdown) {
        Ok(subscription) => subscription,
        Err(TooManyConnections) => {
            return text_plain(StatusCode::SERVICE_UNAVAILABLE, "Too Many Connections");
        }
    };
    // 呼んだ時点から数えるので、応答を返す前に 15 秒を数え始める。
    let ping = chat.clock().sleep(PING_INTERVAL);
    let state = Stream {
        subscription,
        ping,
        started: false,
        written: None,
    };
    let body = Body::from_stream(stream::unfold(state, |mut state| async move {
        let chunk = state.next().await?;
        Some((Ok::<_, Infallible>(Bytes::from(chunk)), state))
    }));
    (
        StatusCode::OK,
        [
            (
                CONTENT_TYPE,
                HeaderValue::from_static(CONTENT_TYPE_EVENT_STREAM),
            ),
            (CACHE_CONTROL, HeaderValue::from_static("no-cache")),
        ],
        body,
    )
        .into_response()
}

/// 1 つの接続に書くもの。捨てると接続の一覧から外れる。
struct Stream {
    subscription: Subscription,
    ping: Sleep,
    started: bool,
    /// 直前に渡したイベント。書き終えたと分かるまで受け取り済みにしない。
    written: Option<Event>,
}

impl Stream {
    /// 次に書く文字列。接続を終えるなら `None`。
    async fn next(&mut self) -> Option<String> {
        if !self.started {
            self.started = true;
            return Some(format!("retry: {RETRY_MILLIS}\n\n"));
        }
        if let Some(event) = self.written.take() {
            // hyper は渡した文字列を書き込みの buffer に入れると、送り出す前に次を求める。
            // ここで一度 Pending を返すと、hyper は buffer を接続に送り出し（flush）、そのあとで
            // もう一度求めに来る。送り出しに失敗すれば（相手から切れた接続など）この Stream は
            // 捨てられ、ここまで来ない（`docs/spec/chat.md` の「受け取り」は書き終えたら受け取り済み）。
            tokio::task::yield_now().await;
            self.subscription.chat().delivered(&event);
        }
        let cancellation = self.subscription.cancellation().clone();
        let next = tokio::select! {
            biased;
            () = cancellation.cancelled() => return None,
            event = self.subscription.next() => Next::Event(event?),
            () = &mut self.ping => Next::Ping,
        };
        let chat = self.subscription.chat();
        match next {
            Next::Event(event) => {
                let chunk = format_event(&event);
                self.written = Some(event);
                Some(chunk)
            }
            Next::Ping => {
                self.ping = chat.clock().sleep(PING_INTERVAL);
                Some(": ping\n\n".to_owned())
            }
        }
    }
}

enum Next {
    Event(Event),
    Ping,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_event_id_is_an_integer_or_none() {
        let mut headers = HeaderMap::new();
        assert_eq!(last_event_id(&headers), None);
        headers.insert(LAST_EVENT_ID, HeaderValue::from_static("5"));
        assert_eq!(last_event_id(&headers), Some(5));
        headers.insert(LAST_EVENT_ID, HeaderValue::from_static(" 7 "));
        assert_eq!(last_event_id(&headers), Some(7));
        for bad in ["abc", "-1", "1.5", ""] {
            headers.insert(LAST_EVENT_ID, HeaderValue::from_static(bad));
            assert_eq!(last_event_id(&headers), None, "{bad}");
        }
    }
}
