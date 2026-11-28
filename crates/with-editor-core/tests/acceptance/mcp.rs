//! 受け入れテスト: `docs/spec/mcp.md` の接続の規則・セッション・エージェントの名前・読み取りのツール。
//!
//! SPEC の `/Users/u` は、テストごとの一時フォルダ（`TestServer::dir`）に読み替える。
//! SPEC の「10 分」は、テストでは短いリクエストのない時間（`TestServer::start_with_idle_timeout`）に読み替える。

use std::time::Duration;

use serde_json::json;
use tokio::sync::broadcast;
use with_editor_core::session::SessionEvent;

use crate::support::{
    TOKEN, TestServer, borrow, call, error_text, eventually, path_str, structured,
};

/// 正しい `Host`・トークンに `extra` を足したヘッダ。
fn with_token(server: &TestServer, extra: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut headers = server.headers(Some(TOKEN));
    headers.extend(extra.iter().map(|(n, v)| (n.to_string(), v.to_string())));
    headers
}

/// `wait` のあいだに届いた、`id` のセッションの終わりの通知の数。
async fn count_ended(
    events: &mut broadcast::Receiver<SessionEvent>,
    id: &str,
    wait: Duration,
) -> usize {
    let deadline = tokio::time::Instant::now() + wait;
    let mut count = 0;
    while let Ok(Ok(event)) = tokio::time::timeout_at(deadline, events.recv()).await {
        if matches!(&event, SessionEvent::Ended(session) if session.id == id) {
            count += 1;
        }
    }
    count
}

#[tokio::test]
async fn mcp_002_missing_or_wrong_token_is_401() -> anyhow::Result<()> {
    let server = TestServer::start().await?;

    let missing = server
        .initialize(&borrow(&server.headers(None)), "a")
        .await?;
    let wrong = server
        .initialize(&borrow(&server.headers(Some("wrong"))), "a")
        .await?;
    let client = server
        .connect_with("wrong", rmcp::model::ClientConfig::default())
        .await;

    assert_eq!(missing.status, 401);
    assert_eq!(wrong.status, 401);
    assert!(client.is_err());
    assert!(server.session_names().is_empty());
    server.stop().await
}

#[tokio::test]
async fn mcp_003_foreign_origin_is_403_and_no_origin_succeeds() -> anyhow::Result<()> {
    let server = TestServer::start().await?;

    let foreign = server
        .initialize(
            &borrow(&with_token(&server, &[("Origin", "https://example.com")])),
            "a",
        )
        .await?;
    let without = server
        .initialize(&borrow(&server.headers(Some(TOKEN))), "a")
        .await?;

    assert_eq!(foreign.status, 403);
    assert_eq!(without.status, 200);
    server.stop().await
}

#[tokio::test]
async fn mcp_016_two_sessions_with_same_name_are_numbered() -> anyhow::Result<()> {
    let server = TestServer::start().await?;

    let first = server.connect_as("claude-code").await?;
    let second = server.connect_as("claude-code").await?;

    assert_eq!(server.session_names(), ["claude-code", "claude-code #2"]);
    first.cancel().await?;
    second.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_024_foreign_host_is_403_and_uppercase_localhost_is_accepted() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let port = server.port();
    let authorization = format!("Bearer {TOKEN}");

    let foreign_host = format!("example.com:{port}");
    let foreign = server
        .initialize(
            &[("Host", &foreign_host), ("Authorization", &authorization)],
            "a",
        )
        .await?;
    let upper_host = format!("LOCALHOST:{port}");
    let upper = server
        .initialize(
            &[("Host", &upper_host), ("Authorization", &authorization)],
            "a",
        )
        .await?;

    assert_eq!(foreign.status, 403);
    assert_eq!(foreign.body, "Forbidden: Host");
    assert_eq!(upper.status, 200);
    server.stop().await
}

#[tokio::test]
async fn mcp_025_null_and_https_origins_are_403_and_http_localhost_is_accepted()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let port = server.port();

    let https = format!("https://127.0.0.1:{port}");
    for origin in ["null", https.as_str()] {
        let response = server
            .initialize(&borrow(&with_token(&server, &[("Origin", origin)])), "a")
            .await?;
        assert_eq!(response.status, 403, "{origin}");
        assert_eq!(response.body, "Forbidden: Origin", "{origin}");
    }
    let localhost = format!("http://localhost:{port}");
    let accepted = server
        .initialize(
            &borrow(&with_token(&server, &[("Origin", &localhost)])),
            "a",
        )
        .await?;

    assert_eq!(accepted.status, 200);
    server.stop().await
}

#[tokio::test]
async fn mcp_026_host_is_checked_before_origin_before_token() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let port = server.port();

    let foreign_host = format!("example.com:{port}");
    let both_wrong = server
        .initialize(
            &[("Host", &foreign_host), ("Origin", "https://example.com")],
            "a",
        )
        .await?;
    let host = format!("127.0.0.1:{port}");
    let origin_wrong = server
        .initialize(&[("Host", &host), ("Origin", "https://example.com")], "a")
        .await?;

    assert_eq!(both_wrong.status, 403);
    assert_eq!(both_wrong.body, "Forbidden: Host");
    assert_eq!(origin_wrong.status, 403);
    assert_eq!(origin_wrong.body, "Forbidden: Origin");
    server.stop().await
}

#[tokio::test]
async fn mcp_027_unauthorized_has_www_authenticate_for_every_method() -> anyhow::Result<()> {
    let server = TestServer::start().await?;

    for token in [None, Some("wrong")] {
        for method in ["POST", "GET", "DELETE"] {
            let response = server
                .http(method, "/mcp", &borrow(&server.headers(token)), "")
                .await?;
            assert_eq!(response.status, 401, "{method} {token:?}");
            assert_eq!(response.header("www-authenticate"), Some("Bearer"));
            assert_eq!(response.body, "Unauthorized");
        }
    }
    server.stop().await
}

#[tokio::test]
async fn mcp_028_replaced_token_rejects_old_and_ends_sessions() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let old_client = server.connect_as("old").await?;
    assert_eq!(server.session_names(), ["old"]);

    server.mcp.replace_token("new-token").await;

    assert!(server.session_names().is_empty());
    let old = server
        .initialize(&borrow(&server.headers(Some(TOKEN))), "a")
        .await?;
    assert_eq!(old.status, 401);
    assert!(
        call(&old_client, "list_documents", json!({}))
            .await
            .is_err()
    );
    let info = rmcp::model::ClientConfig::new(
        Default::default(),
        rmcp::model::Implementation::new("new", "0"),
    );
    let new_client = server.connect_with("new-token", info).await?;
    assert_eq!(server.session_names(), ["new"]);
    new_client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_029_delete_ends_the_session() -> anyhow::Result<()> {
    let server = TestServer::start().await?;

    let kept = server.start_session("kept").await?;
    let deleted = server.start_session("deleted").await?;
    assert_eq!(server.session_names(), ["kept", "deleted"]);
    let mut events = server.mcp.sessions().subscribe();
    let response = server.end_session(&deleted).await?;

    assert!(response.status < 300, "{response:?}");
    assert!(
        eventually(Duration::from_secs(10), || server.session_names()
            == ["kept"])
        .await,
        "DELETE したセッションだけが消える: {:?}",
        server.session_names()
    );
    assert!(server.mcp.sessions().get(&deleted).is_none());
    assert!(server.mcp.sessions().get(&kept).is_some());
    assert_eq!(
        count_ended(&mut events, &deleted, Duration::from_millis(500)).await,
        1,
        "終わりの通知は 1 回だけ届く"
    );
    server.stop().await
}

#[tokio::test]
async fn mcp_029_idle_session_ends() -> anyhow::Result<()> {
    // SPEC の「10 分」を短いリクエストのない時間に読み替える。初期化の応答のあと一覧に足すより先に
    // 時間が切れても一覧に残らないことは、`TrackedSessionManager` の単体テストで順番を決めて確かめる。
    let server = TestServer::start_with_idle_timeout(Duration::from_millis(200)).await?;
    let mut events = server.mcp.sessions().subscribe();

    let idle = server.start_session("idle").await?;

    assert!(
        eventually(Duration::from_secs(10), || server
            .session_names()
            .is_empty())
        .await,
        "リクエストのないセッションが終わる: {:?}",
        server.session_names()
    );
    assert!(server.mcp.sessions().get(&idle).is_none());
    assert_eq!(
        count_ended(&mut events, &idle, Duration::from_millis(500)).await,
        1,
        "終わりの通知は 1 回だけ届く"
    );
    server.stop().await
}

#[tokio::test]
async fn mcp_030_name_is_trimmed_and_blank_is_agent() -> anyhow::Result<()> {
    let server = TestServer::start().await?;

    server.start_session("  ").await?;
    server.start_session(" claude-code ").await?;

    assert_eq!(server.session_names(), ["agent", "claude-code"]);
    server.stop().await
}

#[tokio::test]
async fn mcp_031_numbers_reuse_free_slots_and_never_change() -> anyhow::Result<()> {
    let server = TestServer::start().await?;

    let a = server.start_session("claude-code").await?;
    let b = server.start_session("claude-code").await?;
    let c = server.start_session("claude-code").await?;
    assert_eq!(
        server.session_names(),
        ["claude-code", "claude-code #2", "claude-code #3"]
    );
    let ended = server.end_session(&b).await?;
    assert!(ended.status < 300, "{ended:?}");
    let gone = |id: &str| server.mcp.sessions().get(id).is_none();
    assert!(eventually(Duration::from_secs(10), || gone(&b)).await);
    let d = server.start_session("claude-code").await?;
    let ended = server.end_session(&a).await?;
    assert!(ended.status < 300, "{ended:?}");
    assert!(eventually(Duration::from_secs(10), || gone(&a)).await);
    let e = server.start_session("claude-code").await?;

    let name = |id: &str| server.mcp.sessions().get(id).map(|s| s.name);
    assert_eq!(name(&d).as_deref(), Some("claude-code #2"));
    assert_eq!(name(&e).as_deref(), Some("claude-code"));
    assert_eq!(name(&c).as_deref(), Some("claude-code #3"));
    assert_eq!(
        server.session_names(),
        ["claude-code #3", "claude-code #2", "claude-code"]
    );
    server.stop().await
}

#[tokio::test]
async fn mcp_032_other_paths_are_404_after_checks() -> anyhow::Result<()> {
    let server = TestServer::start().await?;

    let found = server
        .http("GET", "/other", &borrow(&server.headers(Some(TOKEN))), "")
        .await?;
    let unauthorized = server
        .http("GET", "/other", &borrow(&server.headers(None)), "")
        .await?;

    assert_eq!(found.status, 404);
    assert_eq!(unauthorized.status, 401);
    server.stop().await
}

#[tokio::test]
async fn mcp_004_list_documents_returns_documents_in_opened_order() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n二\n三\n")?;
    let b = server.open("b.md", "b")?;
    let client = server.connect().await?;

    let result = call(&client, "list_documents", json!({})).await?;

    assert_eq!(
        structured(&result),
        json!({"documents": [
            {"path": path_str(&a), "name": "a.md", "lineCount": 3},
            {"path": path_str(&b), "name": "b.md", "lineCount": 1},
        ]})
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_005_read_document_returns_numbered_lines_in_range() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n二\n三\n")?;
    let client = server.connect().await?;

    let result = call(
        &client,
        "read_document",
        json!({"path": path_str(&a), "startLine": 2, "endLine": 3}),
    )
    .await?;

    let value = structured(&result);
    assert_eq!(value["content"], "2\t二\n3\t三");
    assert_eq!(value["lineCount"], 3);
    assert_eq!(value["path"], path_str(&a));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_006_get_outline_returns_headings_outside_code() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open(
        "a.md",
        "# 企画\n## 目的\n本文\n## リスク\n```\n# コード\n```\n",
    )?;
    let client = server.connect().await?;

    let result = call(&client, "get_outline", json!({"path": path_str(&a)})).await?;

    assert_eq!(
        structured(&result),
        json!({"headings": [
            {"level": 1, "text": "企画", "line": 1, "path": "企画"},
            {"level": 2, "text": "目的", "line": 2, "path": "企画 > 目的"},
            {"level": 2, "text": "リスク", "line": 4, "path": "企画 > リスク"},
        ]})
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_014_read_document_of_unopened_path_is_not_open() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    server.open("a.md", "a")?;
    let c = server.write("c.md", "c")?;
    let client = server.connect().await?;

    let result = call(&client, "read_document", json!({"path": path_str(&c)})).await?;

    assert_eq!(
        error_text(&result),
        format!(
            "NOT_OPEN: {} はアプリで開いていません。list_documents で開いている文書を確かめてください。",
            path_str(&c)
        )
    );
    client.cancel().await?;
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn mcp_015_read_document_via_symlink_reads_target() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "中身\n")?;
    let link = server.dir().join("link.md");
    std::os::unix::fs::symlink(&a, &link)?;
    let client = server.connect().await?;

    let result = call(&client, "read_document", json!({"path": path_str(&link)})).await?;

    let value = structured(&result);
    assert_eq!(value["content"], "1\t中身");
    assert_eq!(value["path"], path_str(&a));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_018_relative_path_is_invalid_argument() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    server.open("a.md", "a")?;
    let client = server.connect().await?;

    let result = call(&client, "read_document", json!({"path": "a.md"})).await?;

    assert_eq!(
        error_text(&result),
        "INVALID_ARGUMENT: path は絶対パスで指定してください: a.md"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_019_reversed_or_zero_range_is_invalid_argument() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n二\n三\n")?;
    let client = server.connect().await?;

    let reversed = call(
        &client,
        "read_document",
        json!({"path": path_str(&a), "startLine": 3, "endLine": 2}),
    )
    .await?;
    let zero = call(
        &client,
        "read_document",
        json!({"path": path_str(&a), "startLine": 0}),
    )
    .await?;

    assert!(error_text(&reversed).starts_with("INVALID_ARGUMENT: "));
    assert!(error_text(&zero).starts_with("INVALID_ARGUMENT: "));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_020_start_beyond_end_fails_and_end_beyond_is_truncated() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n二\n三\n")?;
    let client = server.connect().await?;

    let beyond = call(
        &client,
        "read_document",
        json!({"path": path_str(&a), "startLine": 4}),
    )
    .await?;
    let truncated = call(
        &client,
        "read_document",
        json!({"path": path_str(&a), "startLine": 2, "endLine": 10}),
    )
    .await?;

    let message = error_text(&beyond);
    assert!(message.starts_with("INVALID_ARGUMENT: "), "{message}");
    // 一時フォルダのパスに数字の 3 が入っていても誤って通らないように、パスを除いて確かめる。
    let without_path = message.replace(&path_str(&a), "");
    assert!(without_path.contains('3'), "{message}");
    assert_eq!(structured(&truncated)["content"], "2\t二\n3\t三");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_021_empty_document_has_one_empty_line() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "")?;
    let client = server.connect().await?;

    let list = call(&client, "list_documents", json!({})).await?;
    let read = call(&client, "read_document", json!({"path": path_str(&a)})).await?;

    assert_eq!(structured(&list)["documents"][0]["lineCount"], 1);
    let value = structured(&read);
    assert_eq!(value["lineCount"], 1);
    assert_eq!(value["content"], "1\t");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_022_dot_dot_in_path_resolves_to_open_document() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "中身\n")?;
    let via_dot_dot = server.dir().join("x/../a.md");
    let client = server.connect().await?;

    let result = call(
        &client,
        "read_document",
        json!({"path": path_str(&via_dot_dot)}),
    )
    .await?;

    let value = structured(&result);
    assert_eq!(value["content"], "1\t中身");
    assert_eq!(value["path"], path_str(&a));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_023_get_outline_skips_non_headings() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open(
        "a.md",
        "# A ##\n### C\n    # 字下げ\n#タグ\n#\n```\n# 閉じない\n",
    )?;
    let client = server.connect().await?;

    let result = call(&client, "get_outline", json!({"path": path_str(&a)})).await?;

    assert_eq!(
        structured(&result),
        json!({"headings": [
            {"level": 1, "text": "A", "line": 1, "path": "A"},
            {"level": 3, "text": "C", "line": 2, "path": "A > C"},
        ]})
    );
    client.cancel().await?;
    server.stop().await
}
