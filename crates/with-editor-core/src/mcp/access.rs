//! MCP の接続の検査（`docs/spec/mcp.md` の「接続」）。
//!
//! すべてのリクエストを、MCP として扱う前に `Host` → `Origin` → `Authorization` の順に検査し、
//! 最初に外れたもので応答する。トークンはリクエストのたびに今のものを読む。

use std::sync::{Arc, RwLock};

use axum::{
    extract::{Request, State},
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE, HOST, ORIGIN, WWW_AUTHENTICATE},
    },
    middleware::Next,
    response::{IntoResponse, Response},
};

/// 接続を受け付けるホスト名（ポートを除く）。
const LOOPBACK_HOSTS: [&str; 2] = ["127.0.0.1", "localhost"];

/// 検査に外れた理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    /// `Host` が 127.0.0.1／localhost のそのポートでない。
    Host,
    /// `Origin` があり、`http://127.0.0.1:{ポート}`・`http://localhost:{ポート}` のどちらでもない。
    Origin,
    /// トークンがない・違う。
    Unauthorized,
}

impl IntoResponse for Rejection {
    fn into_response(self) -> Response {
        let text_plain = [(CONTENT_TYPE, HeaderValue::from_static("text/plain"))];
        match self {
            Self::Host => (StatusCode::FORBIDDEN, text_plain, "Forbidden: Host").into_response(),
            Self::Origin => {
                (StatusCode::FORBIDDEN, text_plain, "Forbidden: Origin").into_response()
            }
            Self::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                text_plain,
                [(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"))],
                "Unauthorized",
            )
                .into_response(),
        }
    }
}

/// 接続の検査に使う、待ち受けているポートと今のトークン。
#[derive(Debug, Clone)]
pub struct Access {
    port: u16,
    token: Arc<RwLock<String>>,
}

impl Access {
    pub fn new(port: u16, token: Arc<RwLock<String>>) -> Self {
        Self { port, token }
    }

    /// リクエストのヘッダを `Host` → `Origin` → `Authorization` の順に検査する。
    pub fn check(&self, headers: &HeaderMap) -> Result<(), Rejection> {
        if !headers
            .get(HOST)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|host| self.is_allowed_host(host))
        {
            return Err(Rejection::Host);
        }
        if let Some(origin) = headers.get(ORIGIN)
            && !origin.to_str().is_ok_and(|o| self.is_allowed_origin(o))
        {
            return Err(Rejection::Origin);
        }
        let token = self.token.read().unwrap_or_else(|e| e.into_inner());
        let authorized = headers
            .get(AUTHORIZATION)
            .and_then(|v| v.as_bytes().strip_prefix(b"Bearer "))
            .is_some_and(|given| token_matches(given, token.as_bytes()));
        if !authorized {
            return Err(Rejection::Unauthorized);
        }
        Ok(())
    }

    /// `{ホスト名}:{ポート}` のホスト名が 127.0.0.1／localhost（大文字・小文字を区別しない）で、ポートが待ち受けているもの。
    fn is_allowed_host(&self, host: &str) -> bool {
        let Some((name, port)) = host.rsplit_once(':') else {
            return false;
        };
        port == self.port.to_string()
            && LOOPBACK_HOSTS
                .iter()
                .any(|allowed| name.eq_ignore_ascii_case(allowed))
    }

    /// `http://127.0.0.1:{ポート}`・`http://localhost:{ポート}` のどちらかに完全に一致するもの。
    fn is_allowed_origin(&self, origin: &str) -> bool {
        LOOPBACK_HOSTS
            .iter()
            .any(|host| origin == format!("http://{host}:{}", self.port))
    }
}

/// トークンを比べる。かかる時間は `expected` の長さだけで決まり、どこが違うかに依らない。
fn token_matches(given: &[u8], expected: &[u8]) -> bool {
    let mut diff = usize::from(given.len() != expected.len());
    for (i, byte) in expected.iter().enumerate() {
        let other = given.get(i).copied().unwrap_or(!byte);
        diff |= usize::from(other ^ byte);
    }
    diff == 0
}

/// axum のミドルウェア。検査に外れたリクエストは、MCP にもほかのパスにも渡さずに応答する。
pub async fn guard(State(access): State<Access>, request: Request, next: Next) -> Response {
    match access.check(request.headers()) {
        Ok(()) => next.run(request).await,
        Err(rejection) => rejection.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORT: u16 = 39217;

    fn access(token: &str) -> Access {
        Access::new(PORT, Arc::new(RwLock::new(token.to_owned())))
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(*name, HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    fn check(pairs: &[(&'static str, &str)]) -> Result<(), Rejection> {
        access("secret").check(&headers(pairs))
    }

    #[test]
    fn accepts_loopback_host_with_port_in_any_case() {
        for host in ["127.0.0.1:39217", "localhost:39217", "LOCALHOST:39217"] {
            assert_eq!(
                check(&[("host", host), ("authorization", "Bearer secret")]),
                Ok(()),
                "{host}"
            );
        }
    }

    #[test]
    fn rejects_other_hosts() {
        for host in [
            "example.com:39217",
            "127.0.0.1:1",
            "127.0.0.1",
            "localhost",
            "[::1]:39217",
            "127.0.0.1:39217x",
        ] {
            assert_eq!(
                check(&[("host", host), ("authorization", "Bearer secret")]),
                Err(Rejection::Host),
                "{host}"
            );
        }
        assert_eq!(
            check(&[("authorization", "Bearer secret")]),
            Err(Rejection::Host)
        );
    }

    #[test]
    fn checks_origin_only_when_present() {
        let ok = [
            ("host", "127.0.0.1:39217"),
            ("authorization", "Bearer secret"),
        ];
        assert_eq!(check(&ok), Ok(()));
        for origin in ["http://localhost:39217", "http://127.0.0.1:39217"] {
            assert_eq!(
                check(&[ok[0], ok[1], ("origin", origin)]),
                Ok(()),
                "{origin}"
            );
        }
        for origin in [
            "null",
            "https://127.0.0.1:39217",
            "https://example.com",
            "http://localhost:1",
            "http://LOCALHOST:39217",
            "http://localhost:39217/",
        ] {
            assert_eq!(
                check(&[ok[0], ok[1], ("origin", origin)]),
                Err(Rejection::Origin),
                "{origin}"
            );
        }
    }

    #[test]
    fn checks_host_then_origin_then_token() {
        assert_eq!(
            check(&[("host", "example.com:39217"), ("origin", "null")]),
            Err(Rejection::Host)
        );
        assert_eq!(
            check(&[("host", "127.0.0.1:39217"), ("origin", "null")]),
            Err(Rejection::Origin)
        );
        assert_eq!(
            check(&[("host", "127.0.0.1:39217")]),
            Err(Rejection::Unauthorized)
        );
    }

    #[test]
    fn rejects_missing_or_wrong_token() {
        let host = ("host", "127.0.0.1:39217");
        for authorization in [
            "Bearer wrong",
            "Bearer secre",
            "Bearer secrets",
            "Bearer ",
            "bearer secret",
            "Basic secret",
            "secret",
        ] {
            assert_eq!(
                check(&[host, ("authorization", authorization)]),
                Err(Rejection::Unauthorized),
                "{authorization}"
            );
        }
    }

    #[test]
    fn reads_the_current_token_on_each_check() {
        let token = Arc::new(RwLock::new("old".to_owned()));
        let access = Access::new(PORT, token.clone());
        let with = |t: &str| {
            headers(&[
                ("host", "127.0.0.1:39217"),
                ("authorization", &format!("Bearer {t}")),
            ])
        };
        assert_eq!(access.check(&with("old")), Ok(()));

        *token.write().unwrap() = "new".to_owned();

        assert_eq!(access.check(&with("old")), Err(Rejection::Unauthorized));
        assert_eq!(access.check(&with("new")), Ok(()));
    }

    #[test]
    fn token_matches_only_identical_bytes() {
        assert!(token_matches(b"abc", b"abc"));
        assert!(!token_matches(b"abd", b"abc"));
        assert!(!token_matches(b"ab", b"abc"));
        assert!(!token_matches(b"abcd", b"abc"));
        assert!(!token_matches(b"", b"abc"));
        assert!(!token_matches(b"\0", b""));
    }
}
