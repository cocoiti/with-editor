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
use with_editor_core::{
    i18n::{self, Language},
    save::window_title,
    sync::DocumentWindows,
};

use support::{TOKEN, TestServer, borrow, call, error_text, path_str, structured};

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

#[tokio::test]
async fn app_137_untitled_name_stays_japanese_for_agents_in_english() -> anyhow::Result<()> {
    english();
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    // Cmd+N で名称未設定の文書を 2 つ開く。
    let first = windows.open_untitled(&server.registry);
    let second = windows.open_untitled(&server.registry);

    // 人に見せるウィンドウのタイトルは英語。
    let name = |label: &str| windows.document(label).expect("開いている").name();
    assert_eq!(window_title(&name(&first.label), false), "Untitled");
    assert_eq!(window_title(&name(&second.label), false), "Untitled 2");

    // エージェントに見せる名前は日本語のまま。
    let result = call(&client, "list_documents", json!({})).await?;
    let documents = structured(&result)["documents"].clone();
    let names: Vec<_> = documents
        .as_array()
        .expect("documents は配列")
        .iter()
        .map(|d| (d["path"].clone(), d["name"].clone()))
        .collect();
    assert_eq!(
        names,
        [
            (json!(null), json!("名称未設定")),
            (json!(null), json!("名称未設定 2"))
        ]
    );

    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_102_created_untitled_name_stays_japanese_in_english() -> anyhow::Result<()> {
    english();
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let tabs = support::SharedTabs::default();
    let quitting = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let created = support::watch_untitled(&server, &tabs, &windows, &quitting);
    let client = server.connect().await?;

    let result = call(&client, "create_untitled_document", json!({})).await?;

    // エージェントに見せる名前は日本語のまま、人に見せるウィンドウのタイトルは英語。
    assert_eq!(structured(&result)["name"], "名称未設定");
    let opened = created.lock().unwrap().last().cloned().expect("作った");
    assert_eq!(window_title(&opened.document.name(), false), "Untitled");
    client.cancel().await?;
    server.stop().await
}
