//! 受け入れテスト: `docs/spec/mcp.md` の接続の規則・セッション・エージェントの名前・読み取りと編集のツール。
//!
//! SPEC の `/Users/u` は、テストごとの一時フォルダ（`TestServer::dir`）に読み替える。
//! SPEC の「10 分」は、テストでは短いリクエストのない時間（`TestServer::start_with_idle_timeout`）に読み替える。

use std::time::Duration;

use serde_json::json;
use tokio::sync::broadcast;
use with_editor_core::{
    document::Registry, server::McpServerController, session::SessionEvent, settings::FILE_NAME,
};

use crate::support::{
    TOKEN, TestServer, borrow, call, client_info, connect_url, error_text, eventually, free_port,
    path_str, structured,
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
            {"path": path_str(&a), "name": "a.md", "lineCount": 3, "kind": "text"},
            {"path": path_str(&b), "name": "b.md", "lineCount": 1, "kind": "text"},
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
        structured(&result),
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
        structured(&result),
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
async fn mcp_044_tools_list_has_seven_tools() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let client = server.connect().await?;

    let tools = client.list_all_tools().await?;
    let mut names: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
    names.sort();

    assert_eq!(
        names,
        [
            "get_outline",
            "insert_text",
            "list_documents",
            "read_document",
            "read_table",
            "replace_section",
            "replace_text"
        ]
    );
    client.cancel().await?;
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
