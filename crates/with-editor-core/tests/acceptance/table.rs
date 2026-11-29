//! 受け入れテスト: `docs/spec/table.md` の表の文書と、`docs/spec/mcp.md` の `read_table`。
//!
//! 「開く」は `files.rs` と同じく、パスを文書のウィンドウの登録（`DocumentWindows::open`）に渡すことに読み替える。
//! 「題名が a.csv のウィンドウ」はウィンドウの文書の名前で確かめる。ハイライトなしで出ることは画面の側
//! （`.md`・`.markdown` だけをハイライトする。EDIT-008）で、ここでは確かめない。
//! 帯の「別の場所に保存」は `DocumentWindows::save_as` に、ファイルがなくなったことを知るのは
//! `DocumentWindows::check_file` に、Cmd+S は `DocumentWindows::save` に読み替える（監視を待たない）。

use std::{fs, path::Path};

use serde_json::{Value, json};
use with_editor_core::sync::DocumentWindows;
use yrs::{
    GetString, ReadTxn, StateVector, Text, Transact, sync::SyncMessage, updates::encoder::Encode,
};

use crate::support::{
    Client, FakeWindow, TestServer, call, error_text, path_str, structured,
    without_versions_and_selection,
};

async fn list_documents(client: &Client) -> anyhow::Result<Value> {
    Ok(without_versions_and_selection(
        structured(&call(client, "list_documents", json!({})).await?)["documents"].clone(),
    ))
}

async fn read_table(client: &Client, path: &Path, extra: Value) -> anyhow::Result<Value> {
    let mut arguments = json!({"path": path_str(path)});
    arguments
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().cloned().unwrap_or_default());
    let result = call(client, "read_table", arguments).await?;
    anyhow::ensure!(
        result.is_error != Some(true),
        "read_table が失敗: {}",
        error_text(&result)
    );
    Ok(structured(&result))
}

async fn read_table_error(client: &Client, path: &Path, extra: Value) -> anyhow::Result<String> {
    let mut arguments = json!({"path": path_str(path)});
    arguments
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().cloned().unwrap_or_default());
    let result = call(client, "read_table", arguments).await?;
    anyhow::ensure!(result.is_error == Some(true), "read_table が成功した");
    Ok(error_text(&result))
}

const FRUITS: &str = "名前,数\nりんご,3\n";

#[tokio::test]
async fn table_024_csv_is_listed_as_table_and_md_as_text() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.csv", FRUITS)?;
    let md = server.write("a.md", "# 見出し\n")?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let opened = windows.open(&server.registry, &a)?;
    windows.open(&server.registry, &md)?;

    assert!(opened.new);
    assert_eq!(opened.document.name(), "a.csv");
    assert_eq!(opened.document.content(), FRUITS);
    assert_eq!(
        list_documents(&client).await?,
        json!([
            {"documentId": "doc-1", "path": path_str(&a), "name": "a.csv", "lineCount": 2, "kind": "table", "unsaved": false},
            {"documentId": "doc-2", "path": path_str(&md), "name": "a.md", "lineCount": 1, "kind": "text", "unsaved": false},
        ])
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn table_002_read_table_returns_rows() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.csv", FRUITS)?;
    let client = server.connect().await?;

    let value = without_versions_and_selection(read_table(&client, &a, json!({})).await?);

    assert_eq!(
        value,
        json!({
            "path": path_str(&a),
            "rowCount": 2,
            "columnCount": 2,
            "rows": [["名前", "数"], ["りんご", "3"]],
            "startRow": 1,
            "endRow": 2,
            "truncated": false,
            "unclosedQuoteLine": null,
        })
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn table_003_quoted_cells_and_short_rows() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.csv", "a,\"b,c\",\"d\"\"e\"\n\"f\ng\",h\n")?;
    let client = server.connect().await?;

    let value = read_table(&client, &a, json!({})).await?;

    assert_eq!(
        value["rows"],
        json!([["a", "b,c", "d\"e"], ["f\ng", "h", ""]])
    );
    assert_eq!(value["columnCount"], 3);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn table_004_delimiter_follows_the_extension() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let tsv = server.open("b.tsv", "x\ty\n1\t2\n")?;
    let csv = server.open("b.csv", "x\ty\n1\t2\n")?;
    let client = server.connect().await?;

    let tsv = read_table(&client, &tsv, json!({})).await?;
    let csv = read_table(&client, &csv, json!({})).await?;

    assert_eq!(tsv["rows"], json!([["x", "y"], ["1", "2"]]));
    assert_eq!(csv["rows"], json!([["x\ty"], ["1\t2"]]));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn table_005_unclosed_quote_is_reported_not_an_error() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.open("a.csv", "a,b\n\"c,d\n")?;
    let client = server.connect().await?;

    let value = read_table(&client, &a, json!({})).await?;

    assert_eq!(value["unclosedQuoteLine"], 2);
    assert_eq!(value["rows"][1][0], "c,d\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn table_006_returns_at_most_1000_rows() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let content: String = (1..=2500).map(|n| format!("{n},x\n")).collect();
    let a = server.open("a.csv", &content)?;
    let client = server.connect().await?;

    let first = read_table(&client, &a, json!({})).await?;
    let last = read_table(&client, &a, json!({"startRow": 2001})).await?;
    let beyond = read_table_error(&client, &a, json!({"startRow": 3000})).await?;

    let rows = first["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1000);
    assert_eq!(rows[0], json!(["1", "x"]));
    assert_eq!(rows[999], json!(["1000", "x"]));
    assert_eq!(first["startRow"], 1);
    assert_eq!(first["endRow"], 1000);
    assert_eq!(first["truncated"], true);
    assert_eq!(first["rowCount"], 2500);
    let rows = last["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 500);
    assert_eq!(rows[0], json!(["2001", "x"]));
    assert_eq!(rows[499], json!(["2500", "x"]));
    assert_eq!(last["startRow"], 2001);
    assert_eq!(last["endRow"], 2500);
    assert_eq!(last["truncated"], false);
    assert!(beyond.starts_with("INVALID_ARGUMENT: "), "{beyond}");
    assert!(beyond.contains("2500"), "{beyond}");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn table_007_empty_csv_has_no_rows() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let e = server.open("e.csv", "")?;
    let client = server.connect().await?;

    let value = read_table(&client, &e, json!({})).await?;

    assert_eq!(value["rowCount"], 0);
    assert_eq!(value["columnCount"], 0);
    assert_eq!(value["rows"], json!([]));
    assert_eq!(value["truncated"], false);
    assert_eq!(value["startRow"], Value::Null);
    assert_eq!(value["endRow"], Value::Null);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn table_008_tools_that_do_not_fit_the_kind_are_unsupported() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let md = server.open("a.md", "# 目的\n本文\n")?;
    let csv = server.open("a.csv", FRUITS)?;
    let client = server.connect().await?;

    let table_of_md = read_table_error(&client, &md, json!({})).await?;
    let outline = call(&client, "get_outline", json!({"path": path_str(&csv)})).await?;
    let section_end = call(
        &client,
        "insert_text",
        json!({"path": path_str(&csv), "text": "x\n", "sectionEnd": "目的"}),
    )
    .await?;

    assert!(
        table_of_md.starts_with("UNSUPPORTED_DOCUMENT: "),
        "{table_of_md}"
    );
    for result in [&outline, &section_end] {
        assert_eq!(result.is_error, Some(true));
        let text = error_text(result);
        assert!(text.starts_with("UNSUPPORTED_DOCUMENT: "), "{text}");
    }
    let content = |path: &Path| server.registry.find(path).unwrap().content();
    assert_eq!(content(&md), "# 目的\n本文\n");
    assert_eq!(content(&csv), FRUITS);

    let replaced = call(
        &client,
        "replace_text",
        json!({"path": path_str(&csv), "oldText": "3", "newText": "4"}),
    )
    .await?;
    assert_ne!(replaced.is_error, Some(true), "{}", error_text(&replaced));
    assert_eq!(content(&csv), "名前,数\nりんご,4\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn table_009_bom_and_crlf_are_kept_after_replace_text_and_cmd_s() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let excel = server.dir().join("excel.csv");
    fs::write(&excel, b"\xEF\xBB\xBFa,b\r\n1,2\r\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &excel)?;
    let client = server.connect().await?;

    let result = call(
        &client,
        "replace_text",
        json!({"path": path_str(&excel), "oldText": "1,2", "newText": "3,4"}),
    )
    .await?;
    assert_ne!(result.is_error, Some(true), "{}", error_text(&result));
    // Cmd+S。
    windows.save(&window.label)?;

    assert_eq!(fs::read(&excel)?, b"\xEF\xBB\xBFa,b\r\n3,4\r\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn table_010_save_as_md_makes_it_a_text_document() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.csv", FRUITS)?;
    let md = server.dir().join("a.md");
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    fs::remove_file(&a)?;
    windows.check_file(&window.label);
    assert!(windows.save_status(&window.label).unwrap().missing);

    windows.save_as(&server.registry, &window.label, &md)?;

    let list = list_documents(&client).await?;
    assert_eq!(list[0]["path"], path_str(&md));
    assert_eq!(list[0]["kind"], "text");
    let error = read_table_error(&client, &md, json!({})).await?;
    assert!(error.starts_with("UNSUPPORTED_DOCUMENT: "), "{error}");
    client.cancel().await?;
    server.stop().await
}

/// 画面の表で B2 の `3` を `5` にして確定したときに画面が送る変更（そのセルのテキストの範囲の置き換え 1 回）を、
/// ウィンドウから人間の編集として正本に送る。
fn replace_cell_in_window(
    window: &FakeWindow,
    windows: &DocumentWindows,
    old: &str,
    new: &str,
) -> anyhow::Result<()> {
    let content = window.text.get_string(&window.doc.transact());
    let byte = content.find(old).expect("置き換えるテキストがない");
    let start = content[..byte].encode_utf16().count() as u32;
    let len = old.encode_utf16().count() as u32;
    let before: StateVector = window.doc.transact().state_vector();
    {
        let mut txn = window.doc.transact_mut();
        window.text.remove_range(&mut txn, start, len);
        window.text.insert(&mut txn, start, new);
    }
    let update = window.doc.transact().encode_diff_v1(&before);
    window.send(windows, &SyncMessage::Update(update).encode_v1())
}

#[tokio::test]
async fn table_012_cell_edit_reaches_read_document_and_file_on_save() -> anyhow::Result<()> {
    // 画面の側（B2 に 5 と打って Enter で B3 が選ばれ、正本が 名前,数\nりんご,5\n になる）は e2e/table.spec.ts で
    // 確かめる。ここでは、画面が送ったセルの置き換えを本体が受けて read_document に入り、Cmd+S で保存したときファイルに入ることを確かめる。
    let server = TestServer::start().await?;
    let a = server.write("a.csv", FRUITS)?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    replace_cell_in_window(&window, &windows, "3", "5")?;

    // read_document の content は `{行番号}\t{行}` を `\n` でつないだ形（末尾の改行は付かない。docs/spec/mcp.md）。
    let read = call(&client, "read_document", json!({"path": path_str(&a)})).await?;
    assert_ne!(read.is_error, Some(true), "{}", error_text(&read));
    assert_eq!(
        without_versions_and_selection(structured(&read)),
        json!({"documentId": "doc-1", "path": path_str(&a), "lineCount": 2, "content": "1\t名前,数\n2\tりんご,5", "unsaved": true})
    );
    // Cmd+S で保存するまでは、ファイルは変わらない（docs/spec/files.md）。
    assert_eq!(fs::read_to_string(&a)?, FRUITS);
    // Cmd+S。
    windows.save(&window.label)?;
    assert_eq!(fs::read_to_string(&a)?, "名前,数\nりんご,5\n");
    client.cancel().await?;
    server.stop().await
}
