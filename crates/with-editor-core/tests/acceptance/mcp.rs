//! 受け入れテスト: `docs/spec/mcp.md` の読み取りのツール。
//!
//! SPEC の `/Users/u` は、テストごとの一時フォルダ（`TestServer::dir`）に読み替える。

use serde_json::json;

use crate::support::{TestServer, call, error_text, path_str, structured};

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
