//! 受け入れテスト: 英語を選んで起動したときに、MCP がエージェントに返す文が日本語のままであること
//! （`docs/spec/app.md` の「表示の言語」の「言語によって変えないもの」）。
//!
//! 表示の言語はプロセスで 1 度だけ決める（`with_editor_core::i18n::set_language`）ので、日本語のまま動かす
//! ほかの受け入れテスト（`tests/acceptance/`）とは別のテストのプログラム（プロセス）にし、最初に英語にしてから
//! 本体を動かす。「起動したとき」は、本体の部品を英語に決めたあとで起動することに読み替える。

#[path = "acceptance/support.rs"]
#[allow(dead_code)]
mod support;

use serde_json::json;
use with_editor_core::i18n::{self, Language};

use support::{TOKEN, TestServer, borrow, call, error_text, path_str};

/// 英語にする。このプロセスのテストはどれも英語で動かす。
fn english() {
    assert_eq!(i18n::set_language(Language::En), Language::En);
}

#[tokio::test]
async fn app_137_errors_and_hook_reason_stay_japanese_in_english() -> anyhow::Result<()> {
    english();
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n")?;
    let c = server.write("c.md", "c")?;
    let client = server.connect().await?;

    // 開いていない文書の ID を指す。
    let result = call(&client, "read_document", json!({"documentId": "doc-999"})).await?;
    assert_eq!(
        error_text(&result),
        "NOT_OPEN: doc-999 はアプリで開いていません。list_documents で開いている文書を確かめてください。"
    );
    // 開いていないパスも同じ。
    let result = call(&client, "read_document", json!({"path": path_str(&c)})).await?;
    assert_eq!(
        error_text(&result),
        format!(
            "NOT_OPEN: {} はアプリで開いていません。list_documents で開いている文書を確かめてください。",
            path_str(&c)
        )
    );

    let mut headers = server.headers(Some(TOKEN));
    headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
    let response = server
        .http(
            "POST",
            "/hooks/claude-code/pre-tool-use",
            &borrow(&headers),
            &json!({"tool_name": "Edit", "tool_input": {"file_path": path_str(&a)}}).to_string(),
        )
        .await?;
    assert_eq!(response.status, 200, "{response:?}");
    let output: serde_json::Value = serde_json::from_str(&response.body)?;
    assert_eq!(output["hookSpecificOutput"]["permissionDecision"], "deny");
    assert_eq!(
        output["hookSpecificOutput"]["permissionDecisionReason"],
        format!(
            "{} は with-editor で開いている文書で、人間が同時に編集しています。Edit・Write などでファイルを書き換えず、MCP の with-editor のツールを使ってください（read_document で読み、replace_text・insert_text・replace_section で編集。表の文書は read_table・set_cells などを使う）。",
            path_str(&a)
        )
    );

    // 人に見せる文は英語になっている（このプロセスが英語で動いていることの確かめ）。
    assert_eq!(i18n::t("menu.file"), "File");
    client.cancel().await?;
    server.stop().await
}
