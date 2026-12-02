//! 受け入れテスト: `docs/spec/mcp.md` の接続の規則・セッション・エージェントの名前・読み取りと編集のツール。
//!
//! SPEC の `/Users/u` は、テストごとの一時フォルダ（`TestServer::dir`）に読み替える。
//! SPEC の「10 分」は、テストでは短いリクエストのない時間（`TestServer::start_with_idle_timeout`）に読み替える。

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde_json::{Value, json};
use tokio::sync::broadcast;
use with_editor_core::{
    closing::{Answer, Step},
    document::Registry,
    save::window_title,
    server::McpServerController,
    session::SessionEvent,
    settings::FILE_NAME,
    sync::DocumentWindows,
};

use crate::agent_edits::revert_in_window;
use crate::support::{
    Client, Closer, CreatedUntitled, FakeWindow, SharedTabs, TOKEN, TestServer, borrow, call,
    client_info, connect_url, error_text, eventually, free_port, path_str, structured,
    watch_selection, watch_untitled, without_versions_and_selection,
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
    let hook_sibling = server
        .http(
            "POST",
            "/hooks/claude-code/other",
            &borrow(&server.headers(Some(TOKEN))),
            "{}",
        )
        .await?;

    let hook_deeper = server
        .http(
            "POST",
            "/hooks/claude-code/pre-tool-use/extra",
            &borrow(&server.headers(Some(TOKEN))),
            "{}",
        )
        .await?;

    assert_eq!(found.status, 404);
    assert_eq!(hook_sibling.status, 404);
    assert_eq!(hook_deeper.status, 404);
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
        without_versions_and_selection(structured(&result)),
        json!({"documents": [
            {"documentId": "doc-1", "path": path_str(&a), "name": "a.md", "lineCount": 3, "kind": "text", "unsaved": false},
            {"documentId": "doc-2", "path": path_str(&b), "name": "b.md", "lineCount": 1, "kind": "text", "unsaved": false},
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
    assert_eq!(value["unsaved"], false);
    // version が足されても、ほかの項目の意味は変わらない（MCP-065）。
    assert!(value["version"].as_u64().is_some_and(|v| v >= 1), "{value}");
    // 読み取りのツールは記録しない。
    assert!(edit_ids(&server, &a).is_empty());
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
        without_versions_and_selection(structured(&result)),
        json!({"headings": [
            {"level": 1, "text": "企画", "line": 1, "path": "企画"},
            {"level": 2, "text": "目的", "line": 2, "path": "企画 > 目的"},
            {"level": 2, "text": "リスク", "line": 4, "path": "企画 > リスク"},
        ]})
    );
    assert!(edit_ids(&server, &a).is_empty());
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
        without_versions_and_selection(structured(&result)),
        json!({"headings": [
            {"level": 1, "text": "A", "line": 1, "path": "A"},
            {"level": 3, "text": "C", "line": 2, "path": "A > C"},
        ]})
    );
    client.cancel().await?;
    server.stop().await
}

/// MCP-006 の文書。
const PLAN: &str = "# 企画\n## 目的\n本文\n## リスク\n```\n# コード\n```\n";

/// 開いている `path` の文書の今の内容。
fn content(server: &TestServer, path: &std::path::Path) -> String {
    server.registry.find(path).expect("開いている").content()
}

/// 開いている `path` の文書のエージェントの編集の記録の `editId`。受け取った順。
fn edit_ids(server: &TestServer, path: &std::path::Path) -> Vec<String> {
    server
        .registry
        .find(path)
        .expect("開いている")
        .lock()
        .agent_edits()
        .iter()
        .map(|edit| edit.id.clone())
        .collect()
}

#[tokio::test]
async fn mcp_080_tools_list_has_nineteen_tools_and_chat_and_comments_point_to_events()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let client = server.connect().await?;

    let tools = client.list_all_tools().await?;
    let mut names: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
    names.sort();

    assert_eq!(
        names,
        [
            "add_comment",
            "create_untitled_document",
            "delete_columns",
            "delete_rows",
            "get_outline",
            "insert_columns",
            "insert_rows",
            "insert_text",
            "list_comments",
            "list_documents",
            "post_chat_message",
            "read_chat_messages",
            "read_document",
            "read_table",
            "replace_section",
            "replace_text",
            "reply_comment",
            "resolve_comment",
            "set_cells"
        ]
    );
    for tool in &tools {
        assert!(
            tool.description.as_ref().is_some_and(|d| !d.is_empty()),
            "{} の説明",
            tool.name
        );
        assert!(
            tool.output_schema.is_some(),
            "{} の outputSchema",
            tool.name
        );
    }
    let description = |name: &str| {
        tools
            .iter()
            .find(|t| t.name == name)
            .and_then(|t| t.description.as_deref())
            .unwrap()
            .to_owned()
    };
    let events = format!("http://127.0.0.1:{}/events", server.port());
    for name in ["read_chat_messages", "list_comments"] {
        assert!(description(name).contains(&events), "{name} の説明");
    }
    assert!(description("list_comments").contains("comment.added"));
    let add = description("add_comment");
    assert!(add.contains("本文は変えず"), "{add}");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_081_add_comment_anchor_text_must_match_exactly_once() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "目標 目標 目標\n")?;
    let client = server.connect().await?;
    let add = |anchor: &str| json!({"path": path_str(&a), "anchorText": anchor, "text": "見て"});

    let missing = error_text(&call(&client, "add_comment", add("ない文")).await?);
    let repeated = error_text(&call(&client, "add_comment", add("目標")).await?);
    let empty = error_text(&call(&client, "add_comment", add("")).await?);

    assert!(
        missing.starts_with("NOT_FOUND: anchorText に一致する箇所がありません。"),
        "{missing}"
    );
    assert!(repeated.starts_with("AMBIGUOUS: "), "{repeated}");
    assert!(
        repeated.contains('3') && repeated.contains("anchorText"),
        "{repeated}"
    );
    assert!(empty.starts_with("INVALID_ARGUMENT: "), "{empty}");
    let threads =
        structured(&call(&client, "list_comments", json!({"includeResolved": true})).await?);
    assert_eq!(threads, json!({"threads": []}));
    assert_eq!(content(&server, &a), "目標 目標 目標\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_058_events_is_checked_like_mcp_and_only_accepts_get() -> anyhow::Result<()> {
    let server = TestServer::start().await?;

    let no_token = server.headers(None);
    let unauthorized = server
        .http("GET", "/events", &borrow(&no_token), "")
        .await?;
    assert_eq!(unauthorized.status, 401);
    assert_eq!(unauthorized.header("www-authenticate"), Some("Bearer"));
    assert_eq!(unauthorized.body, "Unauthorized");

    let origin = with_token(&server, &[("Origin", "https://example.com")]);
    let foreign = server.http("GET", "/events", &borrow(&origin), "").await?;
    assert_eq!(foreign.status, 403);
    assert_eq!(foreign.body, "Forbidden: Origin");

    let host = format!("example.com:{}", server.port());
    let authorization = format!("Bearer {TOKEN}");
    let wrong_host = server
        .http(
            "GET",
            "/events",
            &[("Host", &host), ("Authorization", &authorization)],
            "",
        )
        .await?;
    assert_eq!(wrong_host.status, 403);
    assert_eq!(wrong_host.body, "Forbidden: Host");

    let token = server.headers(Some(TOKEN));
    let post = server.http("POST", "/events", &borrow(&token), "").await?;
    assert_eq!(post.status, 405);
    assert_eq!(post.header("allow"), Some("GET"));
    assert_eq!(post.body, "Method Not Allowed");
    server.stop().await
}

#[tokio::test]
async fn mcp_007_replace_text_replaces_the_single_match() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n古い文\n三\n")?;
    let client = server.connect_as("claude-code").await?;

    let result = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "古い文", "newText": "新しい文"}),
    )
    .await?;

    let value = structured(&result);
    assert!(value["editId"].as_str().is_some_and(|id| !id.is_empty()));
    assert_eq!(value["startLine"], 2);
    assert_eq!(value["endLine"], 2);
    assert_eq!(content(&server, &a), "一\n新しい文\n三\n");
    // 呼び出したセッションのエージェントの名前で記録する（mcp.md の「セッション」）。
    let edits = server
        .registry
        .find(&a)
        .unwrap()
        .lock()
        .agent_edits()
        .to_vec();
    let [edit] = edits.as_slice() else {
        panic!("記録が 1 つ: {edits:?}");
    };
    assert_eq!(edit.editor.name, "claude-code");
    assert_eq!(Some(edit.id.as_str()), value["editId"].as_str());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_008_missing_or_repeated_old_text_fails() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "目標 目標 目標\n")?;
    let client = server.connect().await?;

    let missing = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "ない文", "newText": "x"}),
    )
    .await?;
    let repeated = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "目標", "newText": "x"}),
    )
    .await?;

    assert!(error_text(&missing).starts_with("NOT_FOUND: "));
    let repeated = error_text(&repeated);
    assert!(repeated.starts_with("AMBIGUOUS: "), "{repeated}");
    assert!(repeated.contains('3'), "{repeated}");
    assert_eq!(content(&server, &a), "目標 目標 目標\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_009_insert_text_after_anchor_and_at_end() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "## 目的\n本文\n")?;
    let client = server.connect().await?;

    let after = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "after": "## 目的\n", "text": "追加\n"}),
    )
    .await?;
    structured(&after);
    assert_eq!(content(&server, &a), "## 目的\n追加\n本文\n");
    let end = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "at": "end", "text": "末尾\n"}),
    )
    .await?;
    structured(&end);
    assert_eq!(content(&server, &a), "## 目的\n追加\n本文\n末尾\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_010_before_and_at_together_is_invalid_argument() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "本文\n")?;
    let client = server.connect().await?;

    let result = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "before": "本文", "at": "end", "text": "x"}),
    )
    .await?;

    assert!(error_text(&result).starts_with("INVALID_ARGUMENT: "));
    assert_eq!(content(&server, &a), "本文\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_011_replace_section_replaces_only_the_body() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", PLAN)?;
    let client = server.connect().await?;

    let result = call(
        &client,
        "replace_section",
        json!({"path": path_str(&a), "heading": "目的", "content": "新しい目的\n"}),
    )
    .await?;

    structured(&result);
    assert_eq!(
        content(&server, &a),
        "# 企画\n## 目的\n新しい目的\n## リスク\n```\n# コード\n```\n"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_012_ambiguous_heading_lists_paths_and_parent_disambiguates() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "# A\n## まとめ\nx\n# B\n## まとめ\ny\n")?;
    let client = server.connect().await?;

    let ambiguous = call(
        &client,
        "replace_section",
        json!({"path": path_str(&a), "heading": "まとめ", "content": "z\n"}),
    )
    .await?;
    let ambiguous = error_text(&ambiguous);
    assert!(ambiguous.starts_with("HEADING_AMBIGUOUS: "), "{ambiguous}");
    assert!(ambiguous.contains("A > まとめ"), "{ambiguous}");
    assert!(ambiguous.contains("B > まとめ"), "{ambiguous}");
    let parent = call(
        &client,
        "replace_section",
        json!({"path": path_str(&a), "heading": "B > まとめ", "content": "z\n"}),
    )
    .await?;
    structured(&parent);
    assert_eq!(
        content(&server, &a),
        "# A\n## まとめ\nx\n# B\n## まとめ\nz\n"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_013_section_end_inserts_before_next_heading() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", PLAN)?;
    let client = server.connect().await?;

    let result = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "sectionEnd": "企画 > 目的", "text": "追加\n"}),
    )
    .await?;

    structured(&result);
    assert_eq!(
        content(&server, &a),
        "# 企画\n## 目的\n本文\n追加\n## リスク\n```\n# コード\n```\n"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_017_crlf_in_new_text_becomes_lf() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "古い文\n")?;
    let client = server.connect().await?;

    let result = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "古い文", "newText": "a\r\nb"}),
    )
    .await?;

    structured(&result);
    assert_eq!(content(&server, &a), "a\nb\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_033_overlapping_matches_are_ambiguous() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "aaa")?;
    let client = server.connect().await?;

    let result = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "aa", "newText": "b"}),
    )
    .await?;

    let text = error_text(&result);
    assert!(text.starts_with("AMBIGUOUS: "), "{text}");
    assert!(text.contains('2'), "{text}");
    assert_eq!(content(&server, &a), "aaa");
    // エラーになった呼び出しは記録しない。
    assert!(edit_ids(&server, &a).is_empty());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_034_insert_at_end_reports_the_inserted_line() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n二\n")?;
    let client = server.connect().await?;

    let result = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "at": "end", "text": "追加\n"}),
    )
    .await?;

    let value = structured(&result);
    assert_eq!(content(&server, &a), "一\n二\n追加\n");
    assert_eq!(value["startLine"], 3);
    assert_eq!(value["endLine"], 3);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_035_edit_ids_are_numbered_and_errors_do_not_skip() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n")?;
    let client = server.connect().await?;
    let insert = |text: &str| json!({"path": path_str(&a), "at": "end", "text": text});

    let first = structured(&call(&client, "insert_text", insert("二\n")).await?);
    let second = structured(&call(&client, "insert_text", insert("三\n")).await?);
    let failed = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "ない", "newText": "x"}),
    )
    .await?;
    let third = structured(&call(&client, "insert_text", insert("四\n")).await?);

    assert_eq!(first["editId"], "edit-1");
    assert_eq!(second["editId"], "edit-2");
    assert!(error_text(&failed).starts_with("NOT_FOUND: "));
    assert_eq!(third["editId"], "edit-3");
    assert_ne!(first["editId"], second["editId"]);
    // エラーになった呼び出しは記録しない。
    assert_eq!(edit_ids(&server, &a), ["edit-1", "edit-2", "edit-3"]);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_036_bad_positions_and_empty_old_text_are_invalid_argument() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "本文\n")?;
    let client = server.connect().await?;

    let middle = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "at": "middle", "text": "x"}),
    )
    .await?;
    let none = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "text": "x"}),
    )
    .await?;
    let empty = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "", "newText": "x"}),
    )
    .await?;

    for result in [&middle, &none, &empty] {
        let text = error_text(result);
        assert!(text.starts_with("INVALID_ARGUMENT: "), "{text}");
    }
    assert_eq!(content(&server, &a), "本文\n");
    assert!(edit_ids(&server, &a).is_empty());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_037_heading_parts_must_match_whole_and_are_trimmed() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", PLAN)?;
    let client = server.connect().await?;
    let replace = |heading: &str| json!({"path": path_str(&a), "heading": heading, "content": "新しいリスク\n"});

    let partial = call(&client, "replace_section", replace("スク")).await?;
    let empty_part = call(&client, "replace_section", replace("企画 > ")).await?;
    assert!(error_text(&partial).starts_with("HEADING_NOT_FOUND: "));
    assert!(error_text(&empty_part).starts_with("INVALID_ARGUMENT: "));
    assert_eq!(content(&server, &a), PLAN);
    assert!(edit_ids(&server, &a).is_empty());
    let spaced = call(&client, "replace_section", replace(" 企画 >  リスク ")).await?;

    structured(&spaced);
    assert_eq!(
        content(&server, &a),
        "# 企画\n## 目的\n本文\n## リスク\n新しいリスク\n"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_038_section_end_adds_newline_when_document_lacks_one() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "## 目的\n本文")?;
    let client = server.connect().await?;

    let result = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "sectionEnd": "目的", "text": "追加\n"}),
    )
    .await?;

    structured(&result);
    assert_eq!(content(&server, &a), "## 目的\n本文\n追加\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_039_replacing_with_same_text_succeeds_without_change() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n古い文\n")?;
    let client = server.connect().await?;

    let result = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "古い文", "newText": "古い文"}),
    )
    .await?;

    let value = structured(&result);
    assert!(
        value["editId"]
            .as_str()
            .is_some_and(|id| id.starts_with("edit-"))
    );
    assert_eq!(content(&server, &a), "一\n古い文\n");
    // 内容が変わらなくてもエージェントの編集として記録する。
    assert_eq!(
        edit_ids(&server, &a),
        [value["editId"].as_str().unwrap().to_owned()]
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_040_changing_the_port_ends_sessions_on_the_old_port() -> anyhow::Result<()> {
    let token = "ab".repeat(32);
    let old = free_port();
    let dir = tempfile::tempdir()?;
    std::fs::write(
        dir.path().join(FILE_NAME),
        json!({"port": old, "token": token}).to_string(),
    )?;
    let controller =
        McpServerController::start(Registry::new(), dir.path().join(FILE_NAME)).await?;
    let url = |port: u16| format!("http://127.0.0.1:{port}/mcp");
    let old_client = connect_url(&url(old), &token, client_info("old")).await?;
    let sessions = controller.mcp().sessions().clone();
    let old_id = sessions.list()[0].id.clone();
    let new = free_port();

    controller.change_port(&new.to_string()).await?;

    assert!(sessions.list().is_empty());
    assert!(
        call(&old_client, "list_documents", json!({}))
            .await
            .is_err()
    );
    let new_client = connect_url(&url(new), &token, client_info("new")).await?;
    let listed = sessions.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "new");
    assert_ne!(listed[0].id, old_id);
    new_client.cancel().await?;
    controller.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn mcp_040_shutting_down_the_server_ends_sessions() -> anyhow::Result<()> {
    let token = "cd".repeat(32);
    let port = free_port();
    let dir = tempfile::tempdir()?;
    std::fs::write(
        dir.path().join(FILE_NAME),
        json!({"port": port, "token": token}).to_string(),
    )?;
    let controller =
        McpServerController::start(Registry::new(), dir.path().join(FILE_NAME)).await?;
    let client = connect_url(
        &format!("http://127.0.0.1:{port}/mcp"),
        &token,
        client_info("agent-a"),
    )
    .await?;
    let sessions = controller.mcp().sessions().clone();
    assert_eq!(sessions.list().len(), 1);

    controller.shutdown().await;

    assert!(sessions.list().is_empty());
    assert!(call(&client, "list_documents", json!({})).await.is_err());
    Ok(())
}

/// MCP-045 の `a.csv`。
const FRUITS: &str = "名前,数\nりんご,3\nみかん,5\n";

/// `name` のツールを呼び、成功したら `structuredContent` を返す。
async fn call_ok(
    client: &crate::support::Client,
    name: &str,
    arguments: serde_json::Value,
) -> anyhow::Result<serde_json::Value> {
    let result = call(client, name, arguments).await?;
    anyhow::ensure!(
        result.is_error != Some(true),
        "{name} が失敗: {}",
        error_text(&result)
    );
    Ok(structured(&result))
}

/// `name` のツールを呼び、エラーになったらその text を返す。
async fn call_err(
    client: &crate::support::Client,
    name: &str,
    arguments: serde_json::Value,
) -> anyhow::Result<String> {
    let result = call(client, name, arguments).await?;
    anyhow::ensure!(result.is_error == Some(true), "{name} が成功した");
    Ok(error_text(&result))
}

/// `read_table` の `rows`。
async fn table_rows(
    client: &crate::support::Client,
    path: &std::path::Path,
) -> anyhow::Result<serde_json::Value> {
    Ok(call_ok(client, "read_table", json!({"path": path_str(path)})).await?["rows"].clone())
}

#[tokio::test]
async fn mcp_045_set_cells_rewrites_the_cell_and_returns_the_rows() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.csv", FRUITS)?;
    let client = server.connect().await?;

    let value = call_ok(
        &client,
        "set_cells",
        json!({"path": path_str(&a), "cells": [{"row": 2, "column": 2, "oldValue": "3", "value": "4"}]}),
    )
    .await?;

    assert_eq!(content(&server, &a), "名前,数\nりんご,4\nみかん,5\n");
    assert!(value["editId"].as_str().is_some_and(|id| !id.is_empty()));
    assert_eq!(value["startRow"], 2);
    assert_eq!(value["endRow"], 2);
    assert_eq!(table_rows(&client, &a).await?[1][1], "4");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_046_wrong_old_value_is_value_mismatch_and_nothing_changes() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.csv", FRUITS)?;
    let client = server.connect().await?;

    let message = call_err(
        &client,
        "set_cells",
        json!({"path": path_str(&a), "cells": [{"row": 2, "column": 2, "oldValue": "9", "value": "4"}]}),
    )
    .await?;
    assert!(message.starts_with("VALUE_MISMATCH: "), "{message}");
    assert!(message.contains("「3」"), "今の値 3 を含む: {message}");
    assert_eq!(content(&server, &a), FRUITS);

    // 2 つのセルのうち 1 つだけが外れても、どちらも変わらない。
    let message = call_err(
        &client,
        "set_cells",
        json!({"path": path_str(&a), "cells": [
            {"row": 2, "column": 2, "oldValue": "3", "value": "4"},
            {"row": 3, "column": 2, "oldValue": "9", "value": "6"},
        ]}),
    )
    .await?;
    assert!(message.starts_with("VALUE_MISMATCH: "), "{message}");
    assert_eq!(content(&server, &a), FRUITS);
    assert!(edit_ids(&server, &a).is_empty());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_047_old_numbers_after_a_human_row_insert_are_value_mismatch() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.csv", FRUITS)?;
    let windows = with_editor_core::sync::DocumentWindows::new();
    let window = crate::support::FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    // 人間が 1 行目の下に `ぶどう,7` の行を足す（「名前,数\n」は UTF-16 で 5）。
    let typed = window.type_locally(5, "ぶどう,7\n");
    window.send(&windows, &typed)?;
    assert_eq!(
        content(&server, &a),
        "名前,数\nぶどう,7\nりんご,3\nみかん,5\n"
    );

    let message = call_err(
        &client,
        "set_cells",
        json!({"path": path_str(&a), "cells": [{"row": 2, "column": 2, "oldValue": "3", "value": "4"}]}),
    )
    .await?;

    assert!(message.starts_with("VALUE_MISMATCH: "), "{message}");
    assert_eq!(
        content(&server, &a),
        "名前,数\nぶどう,7\nりんご,3\nみかん,5\n"
    );
    window.process(&windows)?;
    assert_eq!(window.content(), "名前,数\nぶどう,7\nりんご,3\nみかん,5\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_048_insert_rows_at_end_and_after_a_checked_row() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.csv", FRUITS)?;
    let b = server.open("b.csv", FRUITS)?;
    let client = server.connect().await?;

    call_ok(
        &client,
        "insert_rows",
        json!({"path": path_str(&a), "at": "end", "rows": [["ぶどう"]]}),
    )
    .await?;
    assert_eq!(content(&server, &a), format!("{FRUITS}ぶどう,\n"));

    let value = call_ok(
        &client,
        "insert_rows",
        json!({"path": path_str(&b), "after": {"row": 2, "values": ["りんご", "3"]}, "rows": [["ぶどう", "7"]]}),
    )
    .await?;
    assert_eq!(
        content(&server, &b),
        "名前,数\nりんご,3\nぶどう,7\nみかん,5\n"
    );
    assert_eq!(value["startRow"], 3);
    assert_eq!(value["endRow"], 3);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_049_delete_rows_removes_the_checked_row() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.csv", FRUITS)?;
    let client = server.connect().await?;

    let value = call_ok(
        &client,
        "delete_rows",
        json!({"path": path_str(&a), "rows": [{"row": 3, "values": ["みかん", "5"]}]}),
    )
    .await?;

    assert_eq!(content(&server, &a), "名前,数\nりんご,3\n");
    assert_eq!(value["deletedCount"], 1);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_050_insert_columns_then_delete_columns_restores_the_table() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.csv", FRUITS)?;
    let client = server.connect().await?;

    let inserted = call_ok(
        &client,
        "insert_columns",
        json!({"path": path_str(&a), "after": {"column": 1, "firstRowValue": "名前"}, "columns": [["色", "赤"]]}),
    )
    .await?;
    assert_eq!(content(&server, &a), "名前,色,数\nりんご,赤,3\nみかん,,5\n");
    assert_eq!(inserted["startColumn"], 2);
    assert_eq!(inserted["endColumn"], 2);

    let deleted = call_ok(
        &client,
        "delete_columns",
        json!({"path": path_str(&a), "columns": [{"column": 2, "firstRowValue": "色"}]}),
    )
    .await?;
    assert_eq!(content(&server, &a), FRUITS);
    assert_eq!(deleted["deletedCount"], 1);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_051_out_of_range_unsupported_and_repeated_rows_fail_without_change()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.csv", FRUITS)?;
    let md = server.open("a.md", "# 見出し\n")?;
    let client = server.connect().await?;

    let message = call_err(
        &client,
        "set_cells",
        json!({"path": path_str(&a), "cells": [{"row": 10, "column": 1, "oldValue": "", "value": "x"}]}),
    )
    .await?;
    assert!(message.starts_with("OUT_OF_RANGE: "), "{message}");
    assert!(
        message.contains('3'),
        "今の rowCount の 3 を含む: {message}"
    );

    let message = call_err(
        &client,
        "set_cells",
        json!({"path": path_str(&md), "cells": [{"row": 1, "column": 1, "oldValue": "", "value": "x"}]}),
    )
    .await?;
    assert!(message.starts_with("UNSUPPORTED_DOCUMENT: "), "{message}");

    let message = call_err(
        &client,
        "delete_rows",
        json!({"path": path_str(&a), "rows": [
            {"row": 2, "values": ["りんご", "3"]},
            {"row": 2, "values": ["りんご", "3"]},
        ]}),
    )
    .await?;
    assert!(message.starts_with("INVALID_ARGUMENT: "), "{message}");

    assert_eq!(content(&server, &a), FRUITS);
    assert_eq!(content(&server, &md), "# 見出し\n");
    assert!(edit_ids(&server, &a).is_empty());
    assert!(edit_ids(&server, &md).is_empty());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_052_value_with_comma_and_quotes_is_quoted_and_reads_back() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.csv", FRUITS)?;
    let client = server.connect().await?;

    call_ok(
        &client,
        "set_cells",
        json!({"path": path_str(&a), "cells": [{"row": 2, "column": 1, "oldValue": "りんご", "value": "a,\"b\""}]}),
    )
    .await?;

    // そのセルのテキストだけが変わり、ほかのセルのテキストは変わらない。
    assert_eq!(
        content(&server, &a),
        "名前,数\n\"a,\"\"b\"\"\",3\nみかん,5\n"
    );
    let rows = table_rows(&client, &a).await?;
    assert_eq!(rows[1][0], "a,\"b\"");
    assert_eq!(
        rows,
        json!([["名前", "数"], ["a,\"b\"", "3"], ["みかん", "5"]])
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_054_concurrent_human_and_set_cells_edits_converge() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.csv", FRUITS)?;
    let windows = with_editor_core::sync::DocumentWindows::new();
    let window = crate::support::FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    // 人間が 2 行 1 列の `りんご` を `青りんご` にしている（まだ正本に届いていない）間に、エージェントが
    // 3 行 2 列を書き換える（「名前,数\n」は UTF-16 で 5）。
    let typed = window.type_locally(5, "青");
    call_ok(
        &client,
        "set_cells",
        json!({"path": path_str(&a), "cells": [{"row": 3, "column": 2, "oldValue": "5", "value": "6"}]}),
    )
    .await?;
    window.send(&windows, &typed)?;
    window.process(&windows)?;

    let canonical = content(&server, &a);
    assert_eq!(canonical, "名前,数\n青りんご,3\nみかん,6\n");
    assert_eq!(
        window.content(),
        canonical,
        "ウィンドウと正本が同じ内容に収束する"
    );
    client.cancel().await?;
    server.stop().await
}

/// `list_documents` の各文書の `unsaved`（開いた順）。
async fn unsaved_list(client: &crate::support::Client) -> anyhow::Result<Vec<serde_json::Value>> {
    let listed = call(client, "list_documents", json!({})).await?;
    Ok(structured(&listed)["documents"]
        .as_array()
        .expect("documents")
        .iter()
        .map(|document| json!([document["name"], document["unsaved"]]))
        .collect())
}

#[tokio::test]
async fn mcp_055_list_documents_reports_unsaved_until_cmd_s() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "b\n")?;
    let windows = with_editor_core::sync::DocumentWindows::new();
    let window = crate::support::FakeWindow::open(&windows, &server, &a)?;
    crate::support::FakeWindow::open(&windows, &server, &b)?;
    let client = server.connect().await?;

    window.type_at_end(&windows, "追記")?;

    assert_eq!(
        unsaved_list(&client).await?,
        [json!(["a.md", true]), json!(["b.md", false])]
    );

    // Cmd+S（保存を書き終えてから戻る）。
    windows.save(&window.label)?;

    assert_eq!(std::fs::read_to_string(&a)?, "一\n追記");
    assert_eq!(
        unsaved_list(&client).await?,
        [json!(["a.md", false]), json!(["b.md", false])]
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_056_agent_edit_is_unsaved_and_reverting_it_clears_unsaved() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n三\n")?;
    let windows = with_editor_core::sync::DocumentWindows::new();
    let window = crate::support::FakeWindow::open(&windows, &server, &a)?;
    let document = windows.document(&window.label).expect("文書");
    let (_, mut events) = document.agent_edits_and_subscribe();
    let client = server.connect().await?;
    let read_first_line = || {
        call(
            &client,
            "read_document",
            json!({"path": path_str(&a), "startLine": 1, "endLine": 1}),
        )
    };

    call_ok(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "三", "newText": "参"}),
    )
    .await?;
    let read = structured(&read_first_line().await?);

    assert_eq!(read["content"], "1\t一");
    assert_eq!(read["unsaved"], true, "範囲の外の編集でも文書全体の状態");
    assert_eq!(
        std::fs::read_to_string(&a)?,
        "一\n二\n三\n",
        "ファイルには書かない"
    );

    // 人間がウィンドウでそのエージェントの編集を取り消す。
    let payload = events.try_recv()?.payload();
    window.process(&windows)?;
    crate::agent_edits::revert_in_window(&window, &windows, &payload)?;
    window.process(&windows)?;

    assert_eq!(content(&server, &a), "一\n二\n三\n");
    assert_eq!(structured(&read_first_line().await?)["unsaved"], false);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_057_list_and_read_document_schemas_and_descriptions_have_unsaved() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let client = server.connect().await?;

    let tools = client.list_all_tools().await?;
    let tool = |name: &str| tools.iter().find(|t| t.name == name).expect(name);
    let schema = |name: &str| {
        serde_json::Value::Object(
            tool(name)
                .output_schema
                .as_deref()
                .expect("outputSchema")
                .clone(),
        )
    };

    let list = schema("list_documents");
    let item = &list["properties"]["documents"]["items"];
    // 要素の型は定義への参照のこともある。
    let item = match item["$ref"].as_str() {
        Some(reference) => {
            let pointer = reference.trim_start_matches('#');
            list.pointer(pointer).expect("documents の要素の定義")
        }
        None => item,
    };
    let read = schema("read_document");
    for (name, object) in [("list_documents", item), ("read_document", &read)] {
        assert_eq!(object["properties"]["unsaved"]["type"], "boolean", "{name}");
        assert!(
            object["required"]
                .as_array()
                .is_some_and(|required| required.contains(&json!("unsaved"))),
            "{name} の unsaved は必須"
        );
        let description = tool(name).description.as_deref().unwrap_or_default();
        assert!(description.contains("unsaved"), "{name}: {description}");
        assert!(
            description.contains("保存は人間が行う"),
            "{name}: {description}"
        );
    }
    client.cancel().await?;
    server.stop().await
}

/// 正しい `Host`・トークンで、フックの問い合わせに `input` を POST する。
async fn ask_hook(
    server: &TestServer,
    input: &serde_json::Value,
) -> anyhow::Result<crate::support::HttpResponse> {
    let mut headers = server.headers(Some(TOKEN));
    headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
    server
        .http(
            "POST",
            "/hooks/claude-code/pre-tool-use",
            &borrow(&headers),
            &input.to_string(),
        )
        .await
}

/// フックの問い合わせの応答の本文の JSON（HTTP 200 で `application/json` であることも確かめる）。
async fn hook_output(
    server: &TestServer,
    input: serde_json::Value,
) -> anyhow::Result<serde_json::Value> {
    let response = ask_hook(server, &input).await?;
    anyhow::ensure!(response.status == 200, "応答: {response:?}");
    anyhow::ensure!(
        response.header("content-type") == Some("application/json"),
        "応答: {response:?}"
    );
    Ok(serde_json::from_str(&response.body)?)
}

/// 止める応答の理由の文。止めない応答なら失敗にする。
fn deny_reason(output: &serde_json::Value) -> String {
    let hook = &output["hookSpecificOutput"];
    assert_eq!(hook["hookEventName"], "PreToolUse", "{output}");
    assert_eq!(hook["permissionDecision"], "deny", "{output}");
    hook["permissionDecisionReason"]
        .as_str()
        .expect("permissionDecisionReason")
        .to_owned()
}

const STALE_DISK: &str = "ディスクのファイルはアプリの内容より古いです。";

#[tokio::test]
async fn mcp_060_hook_denies_writing_tools_on_open_documents() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n")?;
    let b = server.write("b.md", "b\n")?;
    let a_str = path_str(&a);

    for tool in ["Edit", "Write", "MultiEdit"] {
        let output = hook_output(
            &server,
            json!({"tool_name": tool, "tool_input": {"file_path": a_str}}),
        )
        .await?;
        let reason = deny_reason(&output);
        assert!(
            reason.starts_with(&format!("{a_str} は with-editor で開いている文書で")),
            "{tool}: {reason}"
        );
        assert!(reason.contains("replace_text"), "{tool}: {reason}");
    }
    let notebook = hook_output(
        &server,
        json!({"tool_name": "NotebookEdit", "tool_input": {"notebook_path": a_str}}),
    )
    .await?;
    assert!(
        deny_reason(&notebook).starts_with(&format!("{a_str} は with-editor で開いている文書で"))
    );

    let unopened = hook_output(
        &server,
        json!({"tool_name": "Edit", "tool_input": {"file_path": path_str(&b)}}),
    )
    .await?;
    let read = hook_output(
        &server,
        json!({"tool_name": "Read", "tool_input": {"file_path": a_str}}),
    )
    .await?;
    assert_eq!(unopened, json!({}));
    assert_eq!(read, json!({}));
    server.stop().await
}

#[tokio::test]
async fn mcp_061_hook_reason_says_the_disk_is_stale_until_saved() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let windows = with_editor_core::sync::DocumentWindows::new();
    let window = crate::support::FakeWindow::open(&windows, &server, &a)?;
    let input = json!({"tool_name": "Edit", "tool_input": {"file_path": path_str(&a)}});

    window.type_at_end(&windows, "追記")?;
    let unsaved = deny_reason(&hook_output(&server, input.clone()).await?);

    assert!(unsaved.ends_with(STALE_DISK), "{unsaved}");

    // Cmd+S（保存を書き終えてから戻る）。
    windows.save(&window.label)?;
    let saved = deny_reason(&hook_output(&server, input).await?);

    assert!(!saved.contains(STALE_DISK), "{saved}");
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn mcp_062_hook_resolves_symlinks_and_relative_paths() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "中身\n")?;
    let link = server.dir().join("link.md");
    std::os::unix::fs::symlink(&a, &link)?;
    let prefix = format!("{} は", path_str(&a));

    let via_link = hook_output(
        &server,
        json!({"tool_name": "Edit", "tool_input": {"file_path": path_str(&link)}}),
    )
    .await?;
    let relative = hook_output(
        &server,
        json!({"tool_name": "Edit", "tool_input": {"file_path": "a.md"}, "cwd": path_str(&server.dir())}),
    )
    .await?;
    let without_cwd = hook_output(
        &server,
        json!({"tool_name": "Edit", "tool_input": {"file_path": "a.md"}}),
    )
    .await?;

    let reason = deny_reason(&via_link);
    assert!(reason.starts_with(&prefix), "{reason}");
    let reason = deny_reason(&relative);
    assert!(reason.starts_with(&prefix), "{reason}");
    assert_eq!(without_cwd, json!({}));
    server.stop().await
}

#[tokio::test]
async fn mcp_063_hook_checks_token_body_and_method_without_a_session() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n")?;
    let input = json!({"tool_name": "Edit", "tool_input": {"file_path": path_str(&a)}}).to_string();
    let path = "/hooks/claude-code/pre-tool-use";

    let missing = server
        .http("POST", path, &borrow(&server.headers(None)), &input)
        .await?;
    let wrong = server
        .http(
            "POST",
            path,
            &borrow(&server.headers(Some("wrong"))),
            &input,
        )
        .await?;
    let not_json = server
        .http(
            "POST",
            path,
            &borrow(&server.headers(Some(TOKEN))),
            "not json",
        )
        .await?;
    let not_object = server
        .http("POST", path, &borrow(&server.headers(Some(TOKEN))), "[]")
        .await?;
    let get = server
        .http("GET", path, &borrow(&server.headers(Some(TOKEN))), "")
        .await?;
    deny_reason(&hook_output(&server, serde_json::from_str(&input)?).await?);

    assert_eq!(missing.status, 401);
    assert_eq!(missing.body, "Unauthorized");
    // MCP-002: 違うトークンも 401。
    assert_eq!(wrong.status, 401);
    assert_eq!(wrong.body, "Unauthorized");
    assert_eq!(not_json.status, 400);
    assert_eq!(not_json.body, "Bad Request");
    assert_eq!(not_object.status, 400);
    assert_eq!(get.status, 405);
    assert_eq!(get.header("allow"), Some("POST"));
    assert_eq!(get.body, "Method Not Allowed");
    // 問い合わせはセッションを作らない（「エージェントの接続なし」のまま）。
    assert!(server.session_names().is_empty());
    assert!(server.mcp.sessions().list().is_empty());
    assert!(edit_ids(&server, &a).is_empty());
    server.stop().await
}

/// スクリプトの終了コードと標準出力・標準エラー。
struct HookRun {
    code: Option<i32>,
    stdout: String,
    stderr: String,
    /// 標準入力を書き終える前にスクリプトが管を閉じた（書き込みが `BrokenPipe` になった）。
    stdin_broken: bool,
}

/// `settings` を `WITH_EDITOR_SETTINGS` に指して `scripts/claude-code/pre-tool-use.sh` を起動し、`input` を標準入力に渡す。
async fn run_hook_script(
    settings: &std::path::Path,
    input: &serde_json::Value,
) -> anyhow::Result<HookRun> {
    run_hook_script_with(None, settings, input).await
}

/// `shell` があればそのシェルで（なければスクリプトを直接）`scripts/claude-code/pre-tool-use.sh` を起動する。
async fn run_hook_script_with(
    shell: Option<&str>,
    settings: &std::path::Path,
    input: &serde_json::Value,
) -> anyhow::Result<HookRun> {
    let settings = settings.to_owned();
    spawn_hook_script(
        &repo_hook_script(),
        shell,
        move |command| {
            command.env("WITH_EDITOR_SETTINGS", settings);
        },
        input,
    )
    .await
}

/// `WITH_EDITOR_SETTINGS` を付けず、`HOME` を `home` にして `scripts/claude-code/pre-tool-use.sh` を起動する。
async fn run_hook_script_in_home(
    home: &std::path::Path,
    input: &serde_json::Value,
) -> anyhow::Result<HookRun> {
    let home = home.to_owned();
    spawn_hook_script(
        &repo_hook_script(),
        None,
        move |command| {
            command.env_remove("WITH_EDITOR_SETTINGS").env("HOME", home);
        },
        input,
    )
    .await
}

/// リポジトリのルート。
fn repo_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// リポジトリの `scripts/claude-code/pre-tool-use.sh`。
fn repo_hook_script() -> std::path::PathBuf {
    repo_root().join("scripts/claude-code/pre-tool-use.sh")
}

/// `configure` で環境変数を決めて `script` を起動し、`input` を標準入力に渡す。
async fn spawn_hook_script(
    script: &std::path::Path,
    shell: Option<&str>,
    configure: impl FnOnce(&mut std::process::Command) + Send + 'static,
    input: &serde_json::Value,
) -> anyhow::Result<HookRun> {
    use std::io::Write;
    let script = script.to_owned();
    let input = input.to_string();
    let shell = shell.map(str::to_owned);
    // 本体は同じランタイムで動いているので、待つあいだも止めないよう別のスレッドで起動する。
    tokio::task::spawn_blocking(move || {
        let mut command = match shell {
            Some(shell) => {
                let mut command = std::process::Command::new(shell);
                command.arg(script);
                command
            }
            None => std::process::Command::new(script),
        };
        configure(&mut command);
        let mut child = command
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        // スクリプトが先に終わって管が閉じていても、終了コードと出力の判定を続ける（#132）。
        let stdin_broken = match child
            .stdin
            .take()
            .expect("標準入力")
            .write_all(input.as_bytes())
        {
            Ok(()) => false,
            Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => true,
            Err(error) => return Err(error.into()),
        };
        let output = child.wait_with_output()?;
        Ok(HookRun {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout)?,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            stdin_broken,
        })
    })
    .await?
}

#[tokio::test]
async fn mcp_064_hook_script_prints_the_answer_or_nothing() -> anyhow::Result<()> {
    let token = "0123456789abcdef".repeat(4);
    let server = TestServer::start().await?;
    server.mcp.replace_token(token.clone()).await;
    let a = server.open("a.md", "一\n")?;
    let input = json!({"tool_name": "Edit", "tool_input": {"file_path": path_str(&a)}});
    let settings_dir = tempfile::tempdir()?;
    let write_settings = |name: &str, port: u16, token: &str| -> anyhow::Result<_> {
        let path = settings_dir.path().join(name);
        // キーと値の間の改行・空白に依らずに読めること。
        std::fs::write(
            &path,
            format!("{{\n  \"port\":\n    {port},\n  \"token\" : \"{token}\"\n}}\n"),
        )?;
        Ok(path)
    };

    let current = write_settings("current.json", server.port(), &token)?;
    let ok = run_hook_script(&current, &input).await?;

    assert_eq!(ok.code, Some(0));
    let output: serde_json::Value = serde_json::from_str(&ok.stdout)?;
    deny_reason(&output);
    assert!(!ok.stdout.contains(&token));
    assert!(!ok.stderr.contains(&token));
    // HTTP 200 の本文をそのまま出す（同じ問い合わせを直接送った本文と同じ）。
    let direct = {
        let mut headers = server.headers(Some(&token));
        headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
        server
            .http(
                "POST",
                "/hooks/claude-code/pre-tool-use",
                &borrow(&headers),
                &input.to_string(),
            )
            .await?
    };
    assert_eq!(direct.status, 200);
    assert_eq!(ok.stdout, direct.body);
    // 止めない応答（HTTP 200・`{}`）もそのまま出す。
    let b = server.write("b.md", "b\n")?;
    let pass = run_hook_script(
        &current,
        &json!({"tool_name": "Edit", "tool_input": {"file_path": path_str(&b)}}),
    )
    .await?;
    assert_eq!(pass.code, Some(0));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&pass.stdout)?,
        json!({})
    );
    // POSIX sh（dash があればそれでも）で同じように動く。
    for shell in ["/bin/sh", "/bin/dash"] {
        if !std::path::Path::new(shell).exists() {
            continue;
        }
        let run = run_hook_script_with(Some(shell), &current, &input).await?;
        assert_eq!(run.code, Some(0), "{shell}: {}", run.stderr);
        assert_eq!(run.stdout, direct.body, "{shell}");
    }

    let not_listening = write_settings("closed.json", free_port(), &token)?;
    let missing = settings_dir.path().join("missing.json");
    let wrong_token = write_settings("wrong.json", server.port(), &"f".repeat(64))?;
    for (case, settings) in [
        ("待ち受けていない", &not_listening),
        ("設定ファイルがない", &missing),
        ("トークンが違う", &wrong_token),
    ] {
        let run = run_hook_script(settings, &input).await?;
        assert_eq!(run.code, Some(0), "{case}");
        assert_eq!(run.stdout, "", "{case}");
        assert!(!run.stderr.contains(&token), "{case}");
    }
    assert!(server.session_names().is_empty());
    server.stop().await
}

#[tokio::test]
async fn mcp_095_hook_script_falls_back_to_the_legacy_settings_file() -> anyhow::Result<()> {
    let token = "0123456789abcdef".repeat(4);
    let server = TestServer::start().await?;
    server.mcp.replace_token(token.clone()).await;
    let a = server.open("a.md", "一\n")?;
    let input = json!({"tool_name": "Edit", "tool_input": {"file_path": path_str(&a)}});
    let home = tempfile::tempdir()?;
    let support = home.path().join("Library/Application Support");
    let write_settings = |identifier: &str, token: &str| -> anyhow::Result<()> {
        let dir = support.join(identifier);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(
            dir.join("settings.json"),
            format!("{{\"port\": {}, \"token\": \"{token}\"}}\n", server.port()),
        )?;
        Ok(())
    };
    let wrong = "f".repeat(64);

    // 新しい場所がなく、以前の場所だけに今のポートとトークンがある（引き継げなかった起動の間）。
    write_settings("local.with-editor.app", &token)?;
    let legacy_only = run_hook_script_in_home(home.path(), &input).await?;
    assert_eq!(legacy_only.code, Some(0), "{}", legacy_only.stderr);
    deny_reason(&serde_json::from_str(&legacy_only.stdout)?);
    assert!(!legacy_only.stdout.contains(&token));
    assert!(!legacy_only.stderr.contains(&token));

    // 両方にあれば新しい場所を先に読む。
    write_settings("local.with-editor.app", &wrong)?;
    write_settings("local.with-editor.desktop", &token)?;
    let both = run_hook_script_in_home(home.path(), &input).await?;
    assert_eq!(both.code, Some(0), "{}", both.stderr);
    deny_reason(&serde_json::from_str(&both.stdout)?);

    write_settings("local.with-editor.app", &token)?;
    write_settings("local.with-editor.desktop", &wrong)?;
    let new_wins = run_hook_script_in_home(home.path(), &input).await?;
    assert_eq!(new_wins.code, Some(0), "{}", new_wins.stderr);
    assert_eq!(new_wins.stdout, "");
    assert!(server.session_names().is_empty());
    server.stop().await
}

#[tokio::test]
async fn mcp_098_hook_script_reads_the_dev_build_settings_only_when_given() -> anyhow::Result<()> {
    let token = "0123456789abcdef".repeat(4);
    let server = TestServer::start().await?;
    server.mcp.replace_token(token.clone()).await;
    let a = server.open("a.md", "一\n")?;
    let input = json!({"tool_name": "Edit", "tool_input": {"file_path": path_str(&a)}});
    let home = tempfile::tempdir()?;
    let support = home.path().join("Library/Application Support");
    // 開発用のビルドのアプリのデータのフォルダにだけ、今のポートとトークンがある。
    let dev = support.join("local.with-editor.desktop.dev");
    std::fs::create_dir_all(&dev)?;
    let dev_settings = dev.join("settings.json");
    std::fs::write(
        &dev_settings,
        format!("{{\"port\": {}, \"token\": \"{token}\"}}\n", server.port()),
    )?;

    // 環境変数がなければ、開発用のビルドのフォルダは読まない（止めない）。
    let default = run_hook_script_in_home(home.path(), &input).await?;
    assert_eq!(default.code, Some(0), "{}", default.stderr);
    assert_eq!(default.stdout, "");

    // WITH_EDITOR_SETTINGS で開発用のビルドの設定ファイルを渡すと、開発用のビルドに問い合わせる。
    let given = run_hook_script(&dev_settings, &input).await?;
    assert_eq!(given.code, Some(0), "{}", given.stderr);
    deny_reason(&serde_json::from_str(&given.stdout)?);
    assert!(!support.join("local.with-editor.desktop").exists());
    assert!(!support.join("local.with-editor.app").exists());
    server.stop().await
}

/// アプリのバンドルに同梱するフックのスクリプトの置き場所（バンドルの中の `Contents/Resources/` からのパス）。
const BUNDLED_HOOK_SCRIPT: &str = "scripts/claude-code/pre-tool-use.sh";

#[tokio::test]
async fn mcp_096_hook_script_is_bundled_and_manual_points_to_it() -> anyhow::Result<()> {
    // Tauri の設定が、リポジトリのスクリプトをバンドルの `Contents/Resources/scripts/claude-code/` に写す。
    let config: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(
        repo_root().join("src-tauri/tauri.conf.json"),
    )?)?;
    assert_eq!(
        config["bundle"]["resources"]["../scripts/claude-code/pre-tool-use.sh"],
        json!(BUNDLED_HOOK_SCRIPT),
        "{}",
        config["bundle"]
    );
    assert_eq!(config["productName"], json!("with-editor"));

    // マニュアルのフックのページの設定例の `command` が `/Applications` に入れたアプリの同梱のパスを指す。
    let usage = std::fs::read_to_string(repo_root().join("docs/manual/ja/claude-code-hook.md"))?;
    let bundled = format!("/Applications/with-editor.app/Contents/Resources/{BUNDLED_HOOK_SCRIPT}");
    assert!(
        usage.contains(&format!("\"command\": \"{bundled}\"")),
        "docs/manual/ja/claude-code-hook.md の設定例の command が {bundled} でない"
    );

    // ビルドしたバンドルを確かめる（`npx tauri build --debug --bundles app` のあと、
    // `WITH_EDITOR_APP_BUNDLE` にバンドルのパスを渡したときだけ。CI の Linux ではビルドしない）。
    let Some(bundle) = std::env::var_os("WITH_EDITOR_APP_BUNDLE").filter(|v| !v.is_empty()) else {
        return Ok(());
    };
    let script = std::path::Path::new(&bundle)
        .join("Contents/Resources")
        .join(BUNDLED_HOOK_SCRIPT);
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&script)?.permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "{}: {mode:o}", script.display());
    }
    assert_eq!(std::fs::read(&script)?, std::fs::read(repo_hook_script())?);

    let token = "0123456789abcdef".repeat(4);
    let server = TestServer::start().await?;
    server.mcp.replace_token(token.clone()).await;
    let a = server.open("a.md", "一\n")?;
    let input = json!({"tool_name": "Edit", "tool_input": {"file_path": path_str(&a)}});
    let settings_dir = tempfile::tempdir()?;
    let settings = settings_dir.path().join("settings.json");
    std::fs::write(
        &settings,
        format!("{{\"port\": {}, \"token\": \"{token}\"}}\n", server.port()),
    )?;
    let run = spawn_hook_script(
        &script,
        None,
        move |command| {
            command.env("WITH_EDITOR_SETTINGS", settings);
        },
        &input,
    )
    .await?;
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    deny_reason(&serde_json::from_str(&run.stdout)?);
    assert!(!run.stdout.contains(&token));
    assert!(!run.stderr.contains(&token));
    server.stop().await
}

/// マニュアルのページの最初の `json` の囲みのコードを JSON として読む。
fn manual_json_example(page: &str) -> anyhow::Result<serde_json::Value> {
    let text = std::fs::read_to_string(repo_root().join(page))?;
    let block = text
        .split("```json\n")
        .nth(1)
        .and_then(|rest| rest.split("\n```").next())
        .ok_or_else(|| anyhow::anyhow!("{page} に json の設定例がない"))?;
    Ok(serde_json::from_str(block)?)
}

/// 設定例の PreToolUse のフックの `command` の一覧。
fn pre_tool_use_commands(settings: &serde_json::Value) -> Vec<String> {
    settings["hooks"]["PreToolUse"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|entry| entry["hooks"].as_array().into_iter().flatten())
        .filter_map(|hook| hook["command"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn mcp_097_english_manual_hook_example_is_json_with_bundled_command() -> anyhow::Result<()> {
    let bundled = format!("/Applications/with-editor.app/Contents/Resources/{BUNDLED_HOOK_SCRIPT}");
    let en = manual_json_example("docs/manual/en/claude-code-hook.md")?;
    assert_eq!(pre_tool_use_commands(&en), vec![bundled.clone()], "{en}");
    // 日本語のページと同じ。
    let ja = manual_json_example("docs/manual/ja/claude-code-hook.md")?;
    assert_eq!(pre_tool_use_commands(&ja), vec![bundled]);
    assert_eq!(en, ja);
    Ok(())
}

#[tokio::test]
async fn mcp_092_hook_script_reads_all_of_a_large_input_before_passing() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    server.mcp.replace_token("0123456789abcdef".repeat(4)).await;
    let a = server.open("a.md", "一\n")?;
    let settings_dir = tempfile::tempdir()?;
    let missing = settings_dir.path().join("missing.json");
    let wrong_token = settings_dir.path().join("wrong.json");
    std::fs::write(
        &wrong_token,
        format!(
            "{{\"port\": {}, \"token\": \"{}\"}}\n",
            server.port(),
            "f".repeat(64)
        ),
    )?;
    // 管の容量（64 KiB）より大きい入力（「あ」は UTF-8 で 3 バイト、約 768 KB）。
    let large = json!({
        "tool_name": "Edit",
        "tool_input": {"file_path": path_str(&a), "new_string": "あ".repeat(1 << 18)},
    });
    assert!(large.to_string().len() > 64 * 1024);
    for (case, settings) in [
        ("設定ファイルがない", &missing),
        ("トークンが違う", &wrong_token),
    ] {
        let run = run_hook_script(settings, &large).await?;
        assert!(!run.stdin_broken, "{case}: 標準入力を読まずに終わった");
        assert_eq!(run.code, Some(0), "{case}: {}", run.stderr);
        assert_eq!(run.stdout, "", "{case}");
    }
    assert!(server.session_names().is_empty());
    server.stop().await
}

#[tokio::test]
async fn mcp_063_agent_014_hook_queries_do_not_start_sessions_nor_shift_colors()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n")?;
    let b = server.write("b.md", "b\n")?;
    let mut events = server.mcp.sessions().subscribe();

    // 止める問い合わせ・止めない問い合わせ・断られる問い合わせを送る。
    deny_reason(
        &hook_output(
            &server,
            json!({"tool_name": "Edit", "tool_input": {"file_path": path_str(&a)}}),
        )
        .await?,
    );
    hook_output(
        &server,
        json!({"tool_name": "Write", "tool_input": {"file_path": path_str(&b)}}),
    )
    .await?;
    server
        .http(
            "POST",
            "/hooks/claude-code/pre-tool-use",
            &borrow(&server.headers(Some(TOKEN))),
            "not json",
        )
        .await?;

    // AGENT-014: 接続中のエージェントはいないまま（下端は「エージェントの接続なし」）。
    assert!(server.session_names().is_empty());
    assert!(matches!(
        events.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    ));

    // AGENT-055: 問い合わせのあとに始めたセッションが 1 番目の色（問い合わせは色を使わない）。
    let first = server.start_session("claude-code").await?;
    let second = server.start_session("claude-code").await?;
    assert_eq!(server.session_names(), ["claude-code", "claude-code #2"]);
    let colors: Vec<_> = server
        .mcp
        .sessions()
        .list()
        .iter()
        .map(|s| s.color)
        .collect();
    assert_eq!(colors, ["#2563eb", "#2563eb"]);
    let started: Vec<String> = std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|event| match event {
            SessionEvent::Started(session) => Some(session.id),
            SessionEvent::Ended(_) => None,
        })
        .collect();
    assert_eq!(started, [first, second]);
    server.stop().await
}

/// 開いている `path` の `read_document` の `version`。
async fn read_version(client: &Client, path: &std::path::Path) -> anyhow::Result<u64> {
    let result = call(client, "read_document", json!({"path": path_str(path)})).await?;
    structured(&result)["version"]
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("version は整数: {result:?}"))
}

#[tokio::test]
async fn mcp_065_read_tools_return_the_same_version_and_typing_advances_it() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", PLAN)?;
    let windows = DocumentWindows::default();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    let before = read_version(&client, &a).await?;
    assert!(before >= 1);
    window.type_at_end(&windows, "x")?;
    let after = read_version(&client, &a).await?;
    let list = structured(&call(&client, "list_documents", json!({})).await?);
    let outline = structured(&call(&client, "get_outline", json!({"path": path_str(&a)})).await?);

    assert!(after > before, "{after} > {before}");
    assert_eq!(list["documents"][0]["version"], after);
    assert_eq!(outline["version"], after);
    let tools = client.list_all_tools().await?;
    let tool = |name: &str| tools.iter().find(|t| t.name == name).expect(name);
    let output = |name: &str| {
        serde_json::Value::Object(tool(name).output_schema.as_deref().unwrap().clone())
    };
    let requires = |object: &serde_json::Value, field: &str| {
        object["required"]
            .as_array()
            .is_some_and(|required| required.contains(&json!(field)))
    };
    let documents = output("list_documents");
    let item = &documents["properties"]["documents"]["items"];
    let item = match item["$ref"].as_str() {
        Some(reference) => documents
            .pointer(reference.trim_start_matches('#'))
            .expect("documents の要素の定義"),
        None => item,
    };
    assert_eq!(item["properties"]["version"]["type"], "integer");
    assert!(requires(item, "version"));
    for name in [
        "read_document",
        "get_outline",
        "replace_text",
        "insert_text",
        "replace_section",
    ] {
        let schema = output(name);
        assert_eq!(schema["properties"]["version"]["type"], "integer", "{name}");
        assert!(requires(&schema, "version"), "{name} の version は必須");
    }
    for name in ["replace_text", "insert_text", "replace_section"] {
        let input = serde_json::Value::Object((*tool(name).input_schema).clone());
        let base = &input["properties"]["baseVersion"];
        let types: Vec<&str> = match &base["type"] {
            serde_json::Value::String(t) => vec![t.as_str()],
            serde_json::Value::Array(ts) => ts.iter().filter_map(|t| t.as_str()).collect(),
            _ => vec![],
        };
        assert!(types.contains(&"integer"), "{name} の baseVersion: {base}");
        assert!(
            !requires(&input, "baseVersion"),
            "{name} の baseVersion は任意"
        );
    }
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_066_change_elsewhere_after_base_version_does_not_block() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n古い文\n三\n")?;
    let windows = DocumentWindows::default();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    let v = read_version(&client, &a).await?;

    // 3 行目の「三」（UTF-16 で 6）を「参」に書き換える。
    window.delete_at(&windows, 6, 1)?;
    window.send(&windows, &window.type_locally(6, "参"))?;
    let result = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "古い文", "newText": "新しい文", "baseVersion": v}),
    )
    .await?;

    let value = structured(&result);
    assert_eq!(content(&server, &a), "一\n新しい文\n参\n");
    assert_eq!(value["version"], read_version(&client, &a).await?);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_067_typed_and_undone_text_in_the_range_is_a_conflict() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n古い文\n三\n")?;
    let windows = DocumentWindows::default();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    let v = read_version(&client, &a).await?;

    // 「古い」と「文」の間（UTF-16 で 4）に打ってから取り消す。
    window.send(&windows, &window.type_locally(4, "とても"))?;
    window.delete_at(&windows, 4, 3)?;
    assert_eq!(content(&server, &a), "一\n古い文\n三\n");
    let args = json!({"path": path_str(&a), "oldText": "古い文", "newText": "新しい文"});
    let mut with_base = args.clone();
    with_base["baseVersion"] = json!(v);
    let result = call(&client, "replace_text", with_base).await?;

    let message = error_text(&result);
    assert!(
        message.starts_with(&format!(
            "CONFLICT: oldText に一致した範囲を、version {v} のあとに人間が変更しました"
        )),
        "{message}"
    );
    assert_eq!(content(&server, &a), "一\n古い文\n三\n");
    assert!(edit_ids(&server, &a).is_empty());
    structured(&call(&client, "replace_text", args).await?);
    assert_eq!(content(&server, &a), "一\n新しい文\n三\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_068_own_changes_do_not_conflict_and_other_sessions_do() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n古い文\n三\n")?;
    let b = server.open("b.md", "一\n古い文\n三\n")?;
    let first = server.connect_as("first").await?;
    let second = server.connect_as("second").await?;
    let insert = |path: &std::path::Path, v: u64| json!({"path": path_str(path), "at": "end", "text": "追加\n", "baseVersion": v});
    let replace = |path: &std::path::Path, v: u64| json!({"path": path_str(path), "oldText": "追加", "newText": "足した", "baseVersion": v});

    // A が v を読んで足したあと、A が同じ v で書き換える。
    let v = read_version(&first, &a).await?;
    structured(&call(&first, "insert_text", insert(&a, v)).await?);
    structured(&call(&first, "replace_text", replace(&a, v)).await?);
    assert_eq!(content(&server, &a), "一\n古い文\n三\n足した\n");
    // A が足したあとに、B が同じ v で書き換える。
    let v = read_version(&first, &b).await?;
    structured(&call(&first, "insert_text", insert(&b, v)).await?);
    let result = call(&second, "replace_text", replace(&b, v)).await?;

    let message = error_text(&result);
    assert!(message.starts_with("CONFLICT: "), "{message}");
    assert!(message.contains("エージェント「first」"), "{message}");
    assert_eq!(content(&server, &b), "一\n古い文\n三\n追加\n");
    first.cancel().await?;
    second.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_069_bad_or_too_large_base_version_is_invalid_argument() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n古い文\n三\n")?;
    let client = server.connect().await?;
    let replace = |base: serde_json::Value| json!({"path": path_str(&a), "oldText": "古い文", "newText": "新しい文", "baseVersion": base});

    for bad in [json!(0), json!("3"), json!(1.5)] {
        let result = call(&client, "replace_text", replace(bad.clone())).await?;
        assert_eq!(
            error_text(&result),
            "INVALID_ARGUMENT: baseVersion は read_document などが返した version（1 以上の整数）で指定してください。",
            "{bad}"
        );
    }
    let version = read_version(&client, &a).await?;
    let result = call(&client, "replace_text", replace(json!(version + 1000))).await?;

    let message = error_text(&result);
    assert!(message.starts_with("INVALID_ARGUMENT: "), "{message}");
    assert!(
        message.contains(&format!("今の version（{version}）")),
        "{message}"
    );
    assert_eq!(content(&server, &a), "一\n古い文\n三\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_070_version_before_reopening_cannot_be_checked() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n古い文\n三\n")?;
    let client = server.connect().await?;
    let v = read_version(&client, &a).await?;

    assert!(server.registry.close(&a));
    server.registry.open(&a)?;
    let result = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "古い文", "newText": "新しい文", "baseVersion": v}),
    )
    .await?;

    let message = error_text(&result);
    assert!(
        message.starts_with(&format!(
            "CONFLICT: version {v} のあとの変更を確かめられません"
        )),
        "{message}"
    );
    assert_eq!(content(&server, &a), "一\n古い文\n三\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_071_replace_section_conflicts_only_with_the_changed_section() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", PLAN)?;
    let windows = DocumentWindows::default();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    let v = read_version(&client, &a).await?;

    // `# コード` の後ろに `2` を打つ。
    let at = PLAN.find("# コード\n").unwrap() + "# コード".len();
    let at = PLAN[..at].encode_utf16().count() as u32;
    window.send(&windows, &window.type_locally(at, "2"))?;
    let purpose = call(
        &client,
        "replace_section",
        json!({"path": path_str(&a), "heading": "目的", "content": "新しい目的\n", "baseVersion": v}),
    )
    .await?;
    let risk = call(
        &client,
        "replace_section",
        json!({"path": path_str(&a), "heading": "リスク", "content": "なし\n", "baseVersion": v}),
    )
    .await?;

    structured(&purpose);
    let message = error_text(&risk);
    assert!(message.starts_with("CONFLICT: "), "{message}");
    assert!(message.contains("節「企画 > リスク」の本文"), "{message}");
    assert_eq!(
        content(&server, &a),
        "# 企画\n## 目的\n新しい目的\n## リスク\n```\n# コード2\n```\n"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_072_imported_external_change_is_a_conflict_from_outside_the_app() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n古い文\n三\n")?;
    let windows = DocumentWindows::default().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    let v = read_version(&client, &a).await?;

    // アプリの外で 2 行目が変わり、監視の知らせで取り込まれる。
    std::fs::write(&a, "一\n古い本文\n三\n")?;
    windows.check_file(&window.label);
    assert_eq!(content(&server, &a), "一\n古い本文\n三\n");
    let result = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "古い本文", "newText": "新しい文", "baseVersion": v}),
    )
    .await?;

    let message = error_text(&result);
    assert!(message.starts_with("CONFLICT: "), "{message}");
    assert!(message.contains("アプリの外"), "{message}");
    assert_eq!(content(&server, &a), "一\n古い本文\n三\n");
    client.cancel().await?;
    server.stop().await
}

/// 開いている `path` の `read_table` の `version`。
async fn table_version(client: &Client, path: &std::path::Path) -> anyhow::Result<u64> {
    call_ok(client, "read_table", json!({"path": path_str(path)})).await?["version"]
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("read_table の version は整数"))
}

/// MCP-045 の `a.csv` を画面で開き、人間が 2 行 2 列の `3`（UTF-16 で 9）を `value` に書き換える。
fn human_sets_apple_count(
    windows: &DocumentWindows,
    window: &FakeWindow,
    value: &str,
) -> anyhow::Result<()> {
    window.delete_at(windows, 9, 1)?;
    window.send(windows, &window.type_locally(9, value))
}

#[tokio::test]
async fn mcp_073_table_tools_have_version_and_base_version_in_their_schemas() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.open("a.csv", FRUITS)?;
    let client = server.connect().await?;

    let tools = client.list_all_tools().await?;
    let tool = |name: &str| tools.iter().find(|t| t.name == name).expect(name);
    let requires = |object: &serde_json::Value, field: &str| {
        object["required"]
            .as_array()
            .is_some_and(|required| required.contains(&json!(field)))
    };
    for name in [
        "read_table",
        "set_cells",
        "insert_rows",
        "delete_rows",
        "insert_columns",
        "delete_columns",
    ] {
        let schema =
            serde_json::Value::Object(tool(name).output_schema.as_deref().unwrap().clone());
        assert_eq!(schema["properties"]["version"]["type"], "integer", "{name}");
        assert!(requires(&schema, "version"), "{name} の version は必須");
    }
    for name in [
        "set_cells",
        "insert_rows",
        "delete_rows",
        "insert_columns",
        "delete_columns",
    ] {
        let input = serde_json::Value::Object((*tool(name).input_schema).clone());
        let base = &input["properties"]["baseVersion"];
        let types: Vec<&str> = match &base["type"] {
            serde_json::Value::String(t) => vec![t.as_str()],
            serde_json::Value::Array(ts) => ts.iter().filter_map(|t| t.as_str()).collect(),
            _ => vec![],
        };
        assert!(types.contains(&"integer"), "{name} の baseVersion: {base}");
        assert!(
            !requires(&input, "baseVersion"),
            "{name} の baseVersion は任意"
        );
    }
    let ranged = call_ok(
        &client,
        "read_table",
        json!({"path": path_str(&a), "startRow": 2, "endRow": 2}),
    )
    .await?;
    assert_eq!(ranged["version"], table_version(&client, &a).await?);
    assert_eq!(ranged["version"], read_version(&client, &a).await?);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_074_change_in_another_cell_after_base_version_does_not_block() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.csv", FRUITS)?;
    let windows = DocumentWindows::default();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    let v = table_version(&client, &a).await?;

    // 2 行 1 列の「りんご」（UTF-16 で 5 から）を「青りんご」にする。
    window.send(&windows, &window.type_locally(5, "青"))?;
    let value = call_ok(
        &client,
        "set_cells",
        json!({"path": path_str(&a), "cells": [{"row": 3, "column": 2, "oldValue": "5", "value": "6"}], "baseVersion": v}),
    )
    .await?;

    assert_eq!(content(&server, &a), "名前,数\n青りんご,3\nみかん,6\n");
    assert_eq!(value["version"], table_version(&client, &a).await?);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_075_cell_changed_and_restored_after_base_version_is_a_conflict() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.csv", FRUITS)?;
    let windows = DocumentWindows::default();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    let v = table_version(&client, &a).await?;

    human_sets_apple_count(&windows, &window, "4")?;
    human_sets_apple_count(&windows, &window, "3")?;
    assert_eq!(content(&server, &a), FRUITS);
    let args = json!({"path": path_str(&a), "cells": [{"row": 2, "column": 2, "oldValue": "3", "value": "9"}]});
    let mut with_base = args.clone();
    with_base["baseVersion"] = json!(v);
    let message = call_err(&client, "set_cells", with_base).await?;

    assert!(
        message.starts_with(&format!(
            "CONFLICT: 2 行 2 列を、version {v} のあとに人間が変更しました"
        )),
        "{message}"
    );
    assert_eq!(content(&server, &a), FRUITS);
    assert!(edit_ids(&server, &a).is_empty());
    call_ok(&client, "set_cells", args).await?;
    assert_eq!(content(&server, &a), "名前,数\nりんご,9\nみかん,5\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_076_delete_rows_conflicts_after_value_check_passes() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.csv", FRUITS)?;
    let windows = DocumentWindows::default();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    let v = table_version(&client, &a).await?;

    // 3 行 1 列の「みかん」（UTF-16 で 11 から）を「夏みかん」にする。
    window.send(&windows, &window.type_locally(11, "夏"))?;
    let changed = "名前,数\nりんご,3\n夏みかん,5\n";
    assert_eq!(content(&server, &a), changed);
    let message = call_err(
        &client,
        "delete_rows",
        json!({"path": path_str(&a), "rows": [{"row": 3, "values": ["夏みかん", "5"]}], "baseVersion": v}),
    )
    .await?;
    assert!(message.starts_with("CONFLICT: 3 行を"), "{message}");
    assert_eq!(content(&server, &a), changed);

    let message = call_err(
        &client,
        "delete_rows",
        json!({"path": path_str(&a), "rows": [{"row": 3, "values": ["みかん", "5"]}], "baseVersion": v}),
    )
    .await?;
    assert!(message.starts_with("VALUE_MISMATCH: "), "{message}");
    assert_eq!(content(&server, &a), changed);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_077_insert_rows_after_a_changed_row_conflicts_and_at_end_does_not()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.csv", FRUITS)?;
    let windows = DocumentWindows::default();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    let v = table_version(&client, &a).await?;

    human_sets_apple_count(&windows, &window, "4")?;
    let changed = "名前,数\nりんご,4\nみかん,5\n";
    assert_eq!(content(&server, &a), changed);
    let message = call_err(
        &client,
        "insert_rows",
        json!({"path": path_str(&a), "after": {"row": 2, "values": ["りんご", "4"]}, "rows": [["ぶどう", "7"]], "baseVersion": v}),
    )
    .await?;
    assert!(message.starts_with("CONFLICT: 2 行を"), "{message}");
    assert_eq!(content(&server, &a), changed);

    call_ok(
        &client,
        "insert_rows",
        json!({"path": path_str(&a), "at": "end", "rows": [["ぶどう", "7"]], "baseVersion": v}),
    )
    .await?;
    assert_eq!(content(&server, &a), format!("{changed}ぶどう,7\n"));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_078_delete_columns_over_a_changed_cell_conflicts_and_insert_before_does_not()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.csv", FRUITS)?;
    let windows = DocumentWindows::default();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    let v = table_version(&client, &a).await?;

    human_sets_apple_count(&windows, &window, "4")?;
    let changed = "名前,数\nりんご,4\nみかん,5\n";
    let message = call_err(
        &client,
        "delete_columns",
        json!({"path": path_str(&a), "columns": [{"column": 2, "firstRowValue": "数"}], "baseVersion": v}),
    )
    .await?;
    assert!(message.starts_with("CONFLICT: 2 列を"), "{message}");
    assert_eq!(content(&server, &a), changed);

    call_ok(
        &client,
        "insert_columns",
        json!({"path": path_str(&a), "before": {"column": 1, "firstRowValue": "名前"}, "columns": [["番号", "1", "2"]], "baseVersion": v}),
    )
    .await?;
    assert_eq!(
        content(&server, &a),
        "番号,名前,数\n1,りんご,4\n2,みかん,5\n"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_079_bad_too_large_or_unverifiable_base_version_on_table_tools() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.csv", FRUITS)?;
    let client = server.connect().await?;
    let set = |base: serde_json::Value| json!({"path": path_str(&a), "cells": [{"row": 2, "column": 2, "oldValue": "3", "value": "4"}], "baseVersion": base});

    for bad in [json!(0), json!("3")] {
        assert_eq!(
            call_err(&client, "set_cells", set(bad.clone())).await?,
            "INVALID_ARGUMENT: baseVersion は read_document などが返した version（1 以上の整数）で指定してください。",
            "{bad}"
        );
    }
    let version = table_version(&client, &a).await?;
    let message = call_err(&client, "set_cells", set(json!(version + 1000))).await?;
    assert!(message.starts_with("INVALID_ARGUMENT: "), "{message}");
    assert!(
        message.contains(&format!("今の version（{version}）")),
        "{message}"
    );
    assert_eq!(content(&server, &a), FRUITS);

    assert!(server.registry.close(&a));
    server.registry.open(&a)?;
    let message = call_err(&client, "set_cells", set(json!(version))).await?;
    assert!(
        message.starts_with(&format!(
            "CONFLICT: version {version} のあとの変更を確かめられません"
        )),
        "{message}"
    );
    assert!(message.contains("read_table"), "{message}");
    assert_eq!(content(&server, &a), FRUITS);
    client.cancel().await?;
    server.stop().await
}

// ---- active と focused（MCP-082〜MCP-084） ----
//
// 「タブを選ぶ」「ウィンドウを前面にする」「設定のウィンドウを前面にする」: アプリの IPC のコマンド（`tab_select`）・
// ウィンドウの `Focused(true)` がすることを、共有したタブの状態（`SharedTabs`）に行う。`list_documents` はアプリと同じく
// 呼ばれるたびにタブの状態から `active`・`focused` を決める（`watch_selection`）。「2 つ目の文書のウィンドウ」は
// `Tabs::place_in_new_window` で作る。「0.5 秒以内」は、選んだあと待たずに呼ぶ。

/// `list_documents` の各文書の (`name`, `active`, `focused`)。開いた順。
async fn selection_of(client: &Client) -> anyhow::Result<Vec<(String, bool, bool)>> {
    let listed = structured(&call(client, "list_documents", json!({})).await?);
    Ok(listed["documents"]
        .as_array()
        .expect("documents は配列")
        .iter()
        .map(|d| {
            (
                d["name"].as_str().unwrap().to_owned(),
                d["active"].as_bool().expect("active は真偽値"),
                d["focused"].as_bool().expect("focused は真偽値"),
            )
        })
        .collect())
}

fn row(name: &str, active: bool, focused: bool) -> (String, bool, bool) {
    (name.to_owned(), active, focused)
}

#[tokio::test]
async fn mcp_082_active_and_focused_follow_the_selected_tab() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let tabs = SharedTabs::default();
    watch_selection(&server, &tabs, &windows);
    let a = FakeWindow::open(&windows, &server, &server.write("a.md", "a\n")?)?;
    tabs.lock().unwrap().place(&a.label);
    let b = FakeWindow::open(&windows, &server, &server.write("b.md", "b\n")?)?;
    tabs.lock().unwrap().place(&b.label);
    let client = server.connect().await?;

    assert_eq!(
        selection_of(&client).await?,
        [row("a.md", false, false), row("b.md", true, true)]
    );

    tabs.lock().unwrap().select(&a.label);
    assert_eq!(
        selection_of(&client).await?,
        [row("a.md", true, true), row("b.md", false, false)]
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_083_focused_is_the_selected_tab_of_the_last_focused_document_window()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let tabs = SharedTabs::default();
    watch_selection(&server, &tabs, &windows);
    let a = FakeWindow::open(&windows, &server, &server.write("a.md", "a\n")?)?;
    let b = FakeWindow::open(&windows, &server, &server.write("b.md", "b\n")?)?;
    let c = FakeWindow::open(&windows, &server, &server.write("c.md", "c\n")?)?;
    let second = {
        let mut tabs = tabs.lock().unwrap();
        let first = tabs.place(&a.label).window().to_owned();
        tabs.place(&b.label);
        tabs.select(&a.label);
        let second = tabs.place_in_new_window(&c.label).window().to_owned();
        assert_ne!(first, second);
        tabs.focused(&first);
        second
    };
    let client = server.connect().await?;

    tabs.lock().unwrap().focused(&second);
    assert_eq!(
        selection_of(&client).await?,
        [
            row("a.md", true, false),
            row("b.md", false, false),
            row("c.md", true, true),
        ]
    );

    // 設定のウィンドウが前面になっても、最後に前面にあった文書のウィンドウは変わらない。
    tabs.lock().unwrap().focused("settings");
    assert_eq!(
        selection_of(&client).await?,
        [
            row("a.md", true, false),
            row("b.md", false, false),
            row("c.md", true, true),
        ]
    );

    // ウィンドウ 2 を閉じる（閉じるボタン。c.md は変更がないので確かめずに閉じる）。
    assert_eq!(
        Closer::new(&windows, &server.registry, &[&c.label]).next(),
        Step::Close
    );
    assert_eq!(
        tabs.lock().unwrap().remove_window(&second),
        std::slice::from_ref(&c.label)
    );
    assert_eq!(
        selection_of(&client).await?,
        [row("a.md", true, true), row("b.md", false, false)]
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_084_output_schema_and_description_have_active_and_focused() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let tabs = SharedTabs::default();
    watch_selection(&server, &tabs, &windows);
    let client = server.connect().await?;

    let tools = client.list_all_tools().await?;
    let tool = tools
        .iter()
        .find(|t| t.name == "list_documents")
        .expect("list_documents");
    let schema = serde_json::Value::Object(tool.output_schema.as_deref().unwrap().clone());
    let item = &schema["properties"]["documents"]["items"];
    let item = match item["$ref"].as_str() {
        Some(reference) => schema
            .pointer(reference.trim_start_matches('#'))
            .expect("documents の要素の定義"),
        None => item,
    };
    for field in ["active", "focused"] {
        assert_eq!(item["properties"][field]["type"], "boolean", "{field}");
        assert!(
            item["required"]
                .as_array()
                .is_some_and(|required| required.contains(&json!(field))),
            "{field} は必須"
        );
    }
    let description = tool.description.as_deref().unwrap_or_default();
    assert!(description.contains("focused"), "{description}");
    assert!(
        description.contains("人間が最後に見ていた文書"),
        "{description}"
    );

    let listed = structured(&call(&client, "list_documents", json!({})).await?);
    assert_eq!(listed["documents"], json!([]));
    client.cancel().await?;
    server.stop().await
}

/// `list_documents` の `documents`。
async fn listed_documents(client: &Client) -> anyhow::Result<Vec<serde_json::Value>> {
    let listed = structured(&call(client, "list_documents", json!({})).await?);
    Ok(listed["documents"].as_array().expect("documents").clone())
}

/// `list_documents` の `path` の文書の `documentId`。
async fn document_id_of(client: &Client, path: &std::path::Path) -> anyhow::Result<String> {
    let documents = listed_documents(client).await?;
    let document = documents
        .iter()
        .find(|d| d["path"] == path_str(path))
        .unwrap_or_else(|| panic!("{} が一覧にある", path.display()));
    Ok(document["documentId"]
        .as_str()
        .expect("documentId は文字列")
        .to_owned())
}

#[tokio::test]
async fn mcp_085_document_ids_are_numbered_in_opened_order_and_not_reused() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "a\n")?;
    let b = server.open("b.md", "b\n")?;
    let client = server.connect().await?;

    let first = listed_documents(&client).await?;
    assert_eq!(first.len(), 2);
    assert_eq!(first[0]["path"], path_str(&a));
    assert_eq!(first[0]["documentId"], "doc-1");
    assert_eq!(first[1]["path"], path_str(&b));
    assert_eq!(first[1]["documentId"], "doc-2");

    assert!(server.registry.close(&b));
    server.registry.open(&b)?;

    let again = listed_documents(&client).await?;
    let id = |path: &std::path::Path| {
        again
            .iter()
            .find(|d| d["path"] == path_str(path))
            .map(|d| d["documentId"].clone())
    };
    assert_eq!(id(&a), Some(json!("doc-1")));
    assert_eq!(id(&b), Some(json!("doc-3")));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_086_read_document_and_insert_text_accept_document_id() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n二\n三\n")?;
    let client = server.connect().await?;

    let by_path = structured(&call(&client, "read_document", json!({"path": path_str(&a)})).await?);
    let by_id = structured(&call(&client, "read_document", json!({"documentId": "doc-1"})).await?);

    assert_eq!(by_id["content"], by_path["content"]);
    assert_eq!(by_id["lineCount"], by_path["lineCount"]);
    assert_eq!(by_id["lineCount"], 3);
    assert_eq!(by_id["documentId"], "doc-1");
    assert_eq!(by_id["path"], path_str(&a));
    assert_eq!(by_path["documentId"], "doc-1");

    let inserted = call(
        &client,
        "insert_text",
        json!({"documentId": "doc-1", "at": "end", "text": "四\n"}),
    )
    .await?;
    structured(&inserted);
    assert_eq!(content(&server, &a), "一\n二\n三\n四\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_088_path_and_document_id_must_be_exactly_one_and_id_a_nonempty_string()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n")?;
    let client = server.connect().await?;

    let both = error_text(
        &call(
            &client,
            "read_document",
            json!({"path": path_str(&a), "documentId": "doc-1"}),
        )
        .await?,
    );
    let neither = error_text(&call(&client, "read_document", json!({})).await?);
    let empty = error_text(&call(&client, "read_document", json!({"documentId": ""})).await?);
    let number = error_text(&call(&client, "read_document", json!({"documentId": 1})).await?);

    assert!(
        both.starts_with("INVALID_ARGUMENT: path と documentId を同時に指定できません。"),
        "{both}"
    );
    assert_eq!(
        neither,
        "INVALID_ARGUMENT: path か documentId のどちらかを指定してください。"
    );
    for message in [&empty, &number] {
        assert_eq!(
            message,
            "INVALID_ARGUMENT: documentId は list_documents が返した文字列で指定してください。"
        );
    }
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_089_closed_or_unknown_document_id_is_not_open_and_changes_nothing()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n")?;
    let b = server.open("b.md", "一\n")?;
    let client = server.connect().await?;
    let d = document_id_of(&client, &b).await?;
    assert!(server.registry.close(&b));

    let closed = error_text(
        &call(
            &client,
            "replace_text",
            json!({"documentId": d, "oldText": "一", "newText": "壱"}),
        )
        .await?,
    );
    let unknown = error_text(
        &call(
            &client,
            "replace_text",
            json!({"documentId": "x-1", "oldText": "一", "newText": "壱"}),
        )
        .await?,
    );

    assert!(
        closed.starts_with(&format!("NOT_OPEN: {d} はアプリで開いていません。")),
        "{closed}"
    );
    assert!(unknown.starts_with("NOT_OPEN: "), "{unknown}");
    assert_eq!(content(&server, &a), "一\n");
    assert!(edit_ids(&server, &a).is_empty());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_090_schemas_have_document_id_and_optional_path_or_document_id() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let client = server.connect().await?;

    let tools = client.list_all_tools().await?;
    let tool = |name: &str| tools.iter().find(|t| t.name == name).expect(name);
    let output = |name: &str| {
        serde_json::Value::Object(tool(name).output_schema.as_deref().unwrap().clone())
    };
    let requires = |object: &serde_json::Value, field: &str| {
        object["required"]
            .as_array()
            .is_some_and(|required| required.contains(&json!(field)))
    };
    let types = |property: &serde_json::Value| -> Vec<String> {
        match &property["type"] {
            serde_json::Value::String(t) => vec![t.clone()],
            serde_json::Value::Array(ts) => ts
                .iter()
                .filter_map(|t| t.as_str().map(str::to_owned))
                .collect(),
            _ => vec![],
        }
    };

    let documents = output("list_documents");
    let item = &documents["properties"]["documents"]["items"];
    let item = match item["$ref"].as_str() {
        Some(reference) => documents
            .pointer(reference.trim_start_matches('#'))
            .expect("documents の要素の定義"),
        None => item,
    };
    assert_eq!(item["properties"]["documentId"]["type"], "string");
    assert!(
        requires(item, "documentId"),
        "list_documents の要素の documentId は必須"
    );
    let read = output("read_document");
    assert_eq!(read["properties"]["documentId"]["type"], "string");
    assert!(
        requires(&read, "documentId"),
        "read_document の documentId は必須"
    );

    for name in [
        "read_document",
        "get_outline",
        "replace_text",
        "insert_text",
        "replace_section",
        "read_table",
        "set_cells",
        "insert_rows",
        "delete_rows",
        "insert_columns",
        "delete_columns",
        "list_comments",
        "add_comment",
    ] {
        let input = serde_json::Value::Object((*tool(name).input_schema).clone());
        for field in ["path", "documentId"] {
            let property = &input["properties"][field];
            assert!(
                types(property).iter().any(|t| t == "string"),
                "{name} の {field}: {property}"
            );
            assert!(!requires(&input, field), "{name} の {field} は必須でない");
        }
    }
    let description = tool("list_documents")
        .description
        .as_deref()
        .unwrap_or_default();
    assert!(description.contains("documentId"), "{description}");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_091_comment_tools_accept_document_id_and_reject_both_or_neither() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n古い文\n三\n")?;
    let b = server.open("b.md", "別の文\n")?;
    let client = server.connect().await?;
    let d = document_id_of(&client, &a).await?;
    // b.md にもスレッドを置き、documentId で絞れることを見る。
    structured(
        &call(
            &client,
            "add_comment",
            json!({"path": path_str(&b), "anchorText": "別の文", "text": "b のコメント"}),
        )
        .await?,
    );

    let added = structured(
        &call(
            &client,
            "add_comment",
            json!({"documentId": d, "anchorText": "古い文", "text": "言い換えたい"}),
        )
        .await?,
    );
    let listed = structured(&call(&client, "list_comments", json!({"documentId": d})).await?);

    let threads = listed["threads"].as_array().expect("threads");
    assert_eq!(threads.len(), 1, "{listed}");
    assert_eq!(threads[0]["threadId"], added["threadId"]);
    assert_eq!(threads[0]["documentId"], json!(d));
    assert_eq!(threads[0]["path"], path_str(&a));

    let both = error_text(
        &call(
            &client,
            "list_comments",
            json!({"path": path_str(&a), "documentId": d}),
        )
        .await?,
    );
    let neither = error_text(
        &call(
            &client,
            "add_comment",
            json!({"anchorText": "古い文", "text": "もう一つ"}),
        )
        .await?,
    );

    assert!(
        both.starts_with("INVALID_ARGUMENT: path と documentId を同時に指定できません。"),
        "{both}"
    );
    assert_eq!(
        neither,
        "INVALID_ARGUMENT: path か documentId のどちらかを指定してください。"
    );
    let all = structured(&call(&client, "list_comments", json!({"includeResolved": true})).await?);
    assert_eq!(all["threads"].as_array().map(Vec::len), Some(2), "{all}");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_093_untitled_is_listed_with_a_null_path_and_edited_by_document_id()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open_untitled(&windows, &server.registry)?;
    let client = server.connect().await?;

    let documents = listed_documents(&client).await?;
    assert_eq!(documents.len(), 1);
    assert_eq!(documents[0]["path"], serde_json::Value::Null);
    assert_eq!(documents[0]["name"], "名称未設定");
    assert_eq!(documents[0]["kind"], "text");
    let id = documents[0]["documentId"].as_str().unwrap().to_owned();
    assert_eq!(id, window.label);

    let inserted = call(
        &client,
        "insert_text",
        json!({"documentId": id, "at": "end", "text": "追記\n"}),
    )
    .await?;
    assert_ne!(inserted.is_error, Some(true), "{inserted:?}");
    let read = structured(&call(&client, "read_document", json!({"documentId": id})).await?);
    assert!(read["content"].as_str().unwrap().contains("追記"));
    assert_eq!(read["path"], serde_json::Value::Null);
    assert_eq!(read["unsaved"], true);
    // タブの `●`（保存の状態の dirty）と、エージェントの編集の一覧。
    assert_eq!(windows.save_status(&id).map(|s| s.dirty), Some(true));
    let document = windows.document(&id).unwrap();
    let edits = document.lock().agent_edits().to_vec();
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].path, None);
    assert_eq!(
        std::fs::read_dir(server.dir())?.count(),
        0,
        "ファイルは作られない"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_094_path_is_string_or_null_and_errors_name_the_document_id() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open_untitled(&windows, &server.registry)?;
    let client = server.connect().await?;

    let tools = client.list_all_tools().await?;
    let schema_of = |name: &str| {
        let tool = tools.iter().find(|t| t.name == name).expect("ツールがある");
        serde_json::Value::Object(tool.output_schema.as_deref().unwrap().clone())
    };
    let list = schema_of("list_documents");
    let item = &list["properties"]["documents"]["items"];
    let item = match item["$ref"].as_str() {
        Some(reference) => list
            .pointer(reference.trim_start_matches('#'))
            .expect("documents の要素の定義"),
        None => item,
    };
    let read = schema_of("read_document");
    for (name, object) in [("list_documents", item), ("read_document", &read)] {
        assert_eq!(
            object["properties"]["path"]["type"],
            json!(["string", "null"]),
            "{name} の path"
        );
        assert!(
            object["required"]
                .as_array()
                .is_some_and(|required| required.contains(&json!("path"))),
            "{name} の path は必須"
        );
        let description = object["properties"]["path"]["description"]
            .as_str()
            .unwrap_or_default();
        assert!(description.contains("null"), "{name}: {description}");
        assert!(description.contains("documentId"), "{name}: {description}");
    }

    let id = window.label.clone();
    let result = call(&client, "read_table", json!({"documentId": id})).await?;
    let message = error_text(&result);
    assert!(
        message.starts_with(&format!(
            "UNSUPPORTED_DOCUMENT: {id} は表の文書ではありません"
        )),
        "{message}"
    );

    window.type_at_end(&windows, "n\n")?;
    let n = server.dir().join("n.md");
    windows.save_untitled(&server.registry, &id, &n)?;
    let n = std::fs::canonicalize(&n)?;
    let by_id = structured(&call(&client, "read_document", json!({"documentId": id})).await?);
    assert_eq!(by_id["path"], path_str(&n));
    let by_path = structured(&call(&client, "read_document", json!({"path": path_str(&n)})).await?);
    assert_eq!(by_path["documentId"], id);
    client.cancel().await?;
    server.stop().await
}

/// 文書のウィンドウ 1 つ（タブ `a.md`）と、`create_untitled_document` をアプリと同じ手順で開くようにしたサーバ。
struct UntitledSetup {
    server: TestServer,
    windows: DocumentWindows,
    tabs: SharedTabs,
    quitting: Arc<AtomicBool>,
    created: CreatedUntitled,
}

impl UntitledSetup {
    async fn start() -> anyhow::Result<Self> {
        let server = TestServer::start().await?;
        let windows = DocumentWindows::new();
        let tabs = SharedTabs::default();
        let quitting = Arc::new(AtomicBool::new(false));
        watch_selection(&server, &tabs, &windows);
        let created = watch_untitled(&server, &tabs, &windows, &quitting);
        Ok(Self {
            server,
            windows,
            tabs,
            quitting,
            created,
        })
    }

    /// 人間が `name` を開いて、タブに置く。
    fn open(&self, name: &str, content: &str) -> anyhow::Result<FakeWindow> {
        let path = self.server.write(name, content)?;
        let window = FakeWindow::open(&self.windows, &self.server, &path)?;
        self.tabs.lock().unwrap().place(&window.label);
        Ok(window)
    }

    /// 人間が「新規作成」で名称未設定の文書を開いて、タブに置く。
    fn open_untitled(&self) -> anyhow::Result<FakeWindow> {
        let window = FakeWindow::open_untitled(&self.windows, &self.server.registry)?;
        self.tabs.lock().unwrap().place(&window.label);
        Ok(window)
    }

    /// `create_untitled_document` で最後に作った文書の画面のウィンドウを正本につなぐ。
    fn connect_last(&self) -> anyhow::Result<FakeWindow> {
        let opened = self
            .created
            .lock()
            .unwrap()
            .last()
            .cloned()
            .expect("作った");
        FakeWindow::connect(&self.windows, opened)
    }
}

/// フォルダの中のファイル・フォルダの数（下の階層も数える）。
fn count_entries(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| {
        entries
            .map(|e| e.expect("読める").path())
            .map(|path| {
                1 + if path.is_dir() {
                    count_entries(&path)
                } else {
                    0
                }
            })
            .sum()
    })
}

#[tokio::test]
async fn mcp_099_create_untitled_document_lists_it_and_makes_no_file() -> anyhow::Result<()> {
    let setup = UntitledSetup::start().await?;
    setup.open("a.md", "a\n")?;
    let client = setup.server.connect().await?;
    let before = count_entries(&setup.server.dir());

    let created = structured(&call(&client, "create_untitled_document", json!({})).await?);
    assert_eq!(created["name"], "名称未設定");
    assert!(created["version"].as_u64().is_some(), "{created}");
    let id = created["documentId"]
        .as_str()
        .expect("documentId")
        .to_owned();

    let documents = listed_documents(&client).await?;
    let listed = documents
        .iter()
        .find(|d| d["documentId"] == id.as_str())
        .expect("一覧に出る");
    assert_eq!(listed["path"], Value::Null);
    assert_eq!(listed["name"], "名称未設定");
    assert_eq!(listed["kind"], "text");
    assert_eq!(listed["lineCount"], 1);
    assert_eq!(listed["unsaved"], false);
    assert_eq!(listed["focused"], true);

    let inserted = call(
        &client,
        "insert_text",
        json!({"documentId": id, "at": "end", "text": "下書き\n"}),
    )
    .await?;
    structured(&inserted);
    let read = structured(&call(&client, "read_document", json!({"documentId": id})).await?);
    assert_eq!(read["content"], "1\t下書き");
    assert_eq!(read["unsaved"], true);
    assert_eq!(
        count_entries(&setup.server.dir()),
        before,
        "ファイルは増えない"
    );
    client.cancel().await?;
    setup.server.stop().await
}

#[tokio::test]
async fn mcp_100_first_text_is_one_agent_edit_that_can_be_reverted() -> anyhow::Result<()> {
    let setup = UntitledSetup::start().await?;
    let client = setup.server.connect_as("claude-code").await?;

    let created = structured(
        &call(
            &client,
            "create_untitled_document",
            json!({"text": "# 案\r\n本文\r\n"}),
        )
        .await?,
    );
    let id = created["documentId"]
        .as_str()
        .expect("documentId")
        .to_owned();
    let read = structured(&call(&client, "read_document", json!({"documentId": id})).await?);
    assert_eq!(read["content"], "1\t# 案\n2\t本文");
    assert_eq!(read["unsaved"], true);
    assert_eq!(read["version"], created["version"]);
    // エージェントの編集の一覧とタブの `●`（保存の状態の dirty）。
    let document = setup.windows.document(&id).expect("開いている");
    let edits = document.lock().agent_edits().to_vec();
    assert_eq!(edits.len(), 1);
    let payload = edits[0].payload();
    assert_eq!(payload.agent_name, "claude-code");
    assert_eq!(payload.tool, "create_untitled_document");
    assert_eq!(payload.deleted_text, "");
    assert!(payload.inserted_text.contains("# 案"), "{payload:?}");
    assert_eq!(setup.windows.save_status(&id).map(|s| s.dirty), Some(true));

    // 人間が画面で「取り消す」。
    let window = setup.connect_last()?;
    revert_in_window(&window, &setup.windows, &payload)?;
    window.process(&setup.windows)?;
    let read = structured(&call(&client, "read_document", json!({"documentId": id})).await?);
    assert_eq!(read["content"], "1\t");
    assert_eq!(read["unsaved"], false);
    assert_eq!(setup.windows.save_status(&id).map(|s| s.dirty), Some(false));

    // 結果の version を baseVersion に使える。
    let other = structured(
        &call(
            &client,
            "create_untitled_document",
            json!({"text": "# 案\n"}),
        )
        .await?,
    );
    let inserted = call(
        &client,
        "insert_text",
        json!({
            "documentId": other["documentId"],
            "at": "end",
            "text": "続き\n",
            "baseVersion": other["version"],
        }),
    )
    .await?;
    structured(&inserted);
    client.cancel().await?;
    setup.server.stop().await
}

#[tokio::test]
async fn mcp_101_names_take_the_smallest_unused_number_and_bad_text_adds_nothing()
-> anyhow::Result<()> {
    let setup = UntitledSetup::start().await?;
    let first = setup.open_untitled()?;
    let second = setup.open_untitled()?;
    let third = setup.open_untitled()?;
    // `名称未設定 2` を閉じ、`名称未設定` と `名称未設定 3` を残す。
    setup.tabs.lock().unwrap().close(&second.label);
    setup.windows.close(&setup.server.registry, &second.label);
    let client = setup.server.connect().await?;

    let a = structured(&call(&client, "create_untitled_document", json!({})).await?);
    let b = structured(&call(&client, "create_untitled_document", json!({})).await?);

    assert_eq!(a["name"], "名称未設定 2");
    assert_eq!(b["name"], "名称未設定 4");
    let given = [&first.label, &second.label, &third.label];
    for created in [&a, &b] {
        let id = created["documentId"].as_str().expect("documentId");
        assert!(given.iter().all(|label| label.as_str() != id), "{id}");
    }
    assert_ne!(a["documentId"], b["documentId"]);

    let count = listed_documents(&client).await?.len();
    let bad = call(&client, "create_untitled_document", json!({"text": 1})).await?;
    assert_eq!(
        error_text(&bad),
        "INVALID_ARGUMENT: text は文字列で指定してください。"
    );
    assert_eq!(listed_documents(&client).await?.len(), count);
    client.cancel().await?;
    setup.server.stop().await
}

#[tokio::test]
async fn mcp_102_create_untitled_document_describes_itself_and_its_schemas() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let client = server.connect().await?;

    let tools = client.list_all_tools().await?;
    let tool = tools
        .iter()
        .find(|t| t.name == "create_untitled_document")
        .expect("ツールがある");
    let description = tool.description.as_deref().unwrap_or_default();
    assert!(description.contains("ファイルを作らず"), "{description}");
    assert!(description.contains("保存は人間"), "{description}");
    assert!(description.contains("documentId"), "{description}");
    let output = Value::Object(tool.output_schema.as_deref().expect("outputSchema").clone());
    for (name, kind) in [
        ("documentId", "string"),
        ("name", "string"),
        ("version", "integer"),
    ] {
        assert_eq!(output["properties"][name]["type"], kind, "{name}");
        assert!(
            output["required"]
                .as_array()
                .is_some_and(|required| required.contains(&json!(name))),
            "{name} は必須"
        );
    }
    let input = Value::Object(tool.input_schema.as_ref().clone());
    let text_type = &input["properties"]["text"]["type"];
    assert!(
        text_type == "string"
            || text_type
                .as_array()
                .is_some_and(|t| t.contains(&json!("string"))),
        "{text_type}"
    );
    assert!(
        !input["required"]
            .as_array()
            .is_some_and(|required| required.contains(&json!("text"))),
        "text は必須でない"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_103_unavailable_while_quit_is_being_confirmed_and_works_after_cancel()
-> anyhow::Result<()> {
    let setup = UntitledSetup::start().await?;
    let a = setup.open("a.md", "a\n")?;
    a.type_at_end(&setup.windows, "打った")?;
    let client = setup.server.connect().await?;
    let count = listed_documents(&client).await?.len();

    // Cmd+Q: 終了の手順を始め、未保存の a.md の確かめのダイアログを出す。
    setup.quitting.store(true, Ordering::SeqCst);
    let mut closer = Closer::new(&setup.windows, &setup.server.registry, &[&a.label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));

    let refused = call(&client, "create_untitled_document", json!({})).await?;
    let message = error_text(&refused);
    assert!(
        message.starts_with("UNAVAILABLE: 名称未設定の文書を作れません"),
        "{message}"
    );
    assert_eq!(listed_documents(&client).await?.len(), count);

    // 「キャンセル」で終了をやめる。
    closer.confirm(Answer::Cancel);
    assert_eq!(closer.next(), Step::Cancelled);
    setup.quitting.store(false, Ordering::SeqCst);

    let created = call(&client, "create_untitled_document", json!({})).await?;
    assert_eq!(structured(&created)["name"], "名称未設定");
    assert_eq!(listed_documents(&client).await?.len(), count + 1);
    client.cancel().await?;
    setup.server.stop().await
}

/// 文書のウィンドウ `label` のタブの文書の名前（左から順）と、選んでいるタブの文書の名前。
fn tab_names(setup: &UntitledSetup, label: &str) -> (Vec<String>, Option<String>) {
    let tabs = setup.tabs.lock().unwrap();
    let window = tabs.window(label).expect("文書のウィンドウ");
    let name = |id: &str| setup.windows.document(id).expect("開いている").name();
    (
        window.tabs().iter().map(|id| name(id)).collect(),
        window.selected().map(name),
    )
}

#[tokio::test]
async fn app_171_created_untitled_is_added_right_of_the_selected_tab_and_selected()
-> anyhow::Result<()> {
    let setup = UntitledSetup::start().await?;
    let a = setup.open("a.md", "a\n")?;
    setup.open("b.md", "b\n")?;
    let window = setup.tabs.lock().unwrap().select(&a.label).expect("選べる");
    let client = setup.server.connect().await?;

    let created = structured(&call(&client, "create_untitled_document", json!({})).await?);

    assert_eq!(setup.tabs.lock().unwrap().windows().len(), 1);
    assert_eq!(
        tab_names(&setup, &window),
        (
            vec![
                "a.md".to_owned(),
                "名称未設定".to_owned(),
                "b.md".to_owned()
            ],
            Some("名称未設定".to_owned())
        )
    );
    // 題名は選んでいるタブの文書の名前。
    let id = created["documentId"].as_str().expect("documentId");
    let name = setup.windows.document(id).expect("開いている").name();
    assert_eq!(window_title(&name, false), "名称未設定");
    client.cancel().await?;
    setup.server.stop().await
}

#[tokio::test]
async fn app_172_created_untitled_opens_a_new_document_window_when_there_is_none()
-> anyhow::Result<()> {
    let setup = UntitledSetup::start().await?;
    let client = setup.server.connect().await?;

    call(&client, "create_untitled_document", json!({})).await?;

    let label = {
        let tabs = setup.tabs.lock().unwrap();
        assert_eq!(tabs.windows().len(), 1);
        tabs.windows()[0].label().to_owned()
    };
    assert_eq!(
        tab_names(&setup, &label),
        (vec!["名称未設定".to_owned()], Some("名称未設定".to_owned()))
    );
    client.cancel().await?;
    setup.server.stop().await
}
