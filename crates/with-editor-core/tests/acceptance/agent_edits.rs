//! 受け入れテスト: `docs/spec/agent-edits.md` の、本体の側（記録・セッションを画面に送る形）。
//!
//! 文書のウィンドウの代わりに yrs の `Doc` を同期の窓口（`with_editor_core::sync::DocumentWindows`）につなぐ。
//! 画面に送る記録のイベントは、`Document::agent_edits_and_subscribe` の購読（Tauri のコマンド
//! `agent_edits_connect` がウィンドウに送るもの）で確かめる（docs/adr/2026-11-28-agent-edit-events-to-window.md）。
//! 画面での見え方（強調・カーソル・一覧・下端の一覧）は `e2e/agent-edits.spec.ts` で確かめる。
//!
//! 取り消し（AGENT-005・006・009・010・026・027）は画面が人間の編集として入れる（SPEC の「取り消し」）。ここでは
//! ウィンドウが SPEC の形の変更（範囲を消して始まりに消したテキストを入れる 1 回の変更）を送ったことにし、
//! エージェントが `read_document` で読む本文と、本体の記録が増えないことを確かめる。

use serde_json::json;
use tokio::sync::broadcast::error::TryRecvError;
use with_editor_core::agent_edits::AgentEditPayload;
use with_editor_core::{
    agent_edits::AgentSessionPayload,
    closing::{Answer, Step},
    sync::DocumentWindows,
};
use yrs::{
    ReadTxn, StateVector, StickyIndex, Text, Transact,
    sync::SyncMessage,
    updates::{decoder::Decode, encoder::Encode},
};

use std::time::Duration;

use crate::support::{
    Client, Closer, FakeWindow, TOKEN, TestServer, call, eventually, path_str, structured,
};

/// 標準の base64 を戻す。
fn unbase64(text: &str) -> Vec<u8> {
    const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let values: Vec<u32> = text
        .trim_end_matches('=')
        .chars()
        .map(|c| ALPHABET.find(c).expect("base64 の文字") as u32)
        .collect();
    let mut bytes = Vec::new();
    for chunk in values.chunks(4) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0, |n, (i, v)| n | v << (18 - 6 * i));
        for i in 0..chunk.len() - 1 {
            bytes.push((n >> (16 - 8 * i)) as u8);
        }
    }
    bytes
}

/// 画面に送った位置（base64 の相対位置）を、ウィンドウの `Doc` で絶対位置（UTF-16）に直す。
pub(crate) fn offset_in_window(window: &FakeWindow, encoded: &str) -> u32 {
    let index = StickyIndex::decode_v1(&unbase64(encoded)).expect("相対位置の符号化");
    let txn = window.doc.transact();
    index
        .get_offset(&txn)
        .expect("ウィンドウで位置が分かる")
        .index
}

#[tokio::test]
async fn agent_004_read_document_only_adds_no_record_nor_cursor_event() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let document = windows.document(&window.label).expect("文書");
    let (records, mut events) = document.agent_edits_and_subscribe();
    assert!(records.is_empty());
    let client = server.connect_as("claude-code").await?;

    let read = call(&client, "read_document", json!({"path": path_str(&a)})).await?;
    structured(&read);

    // 記録は増えず、画面に送る記録のイベント（強調・カーソル・一覧のもと）も出ない。
    assert!(document.lock().agent_edits().is_empty());
    assert!(matches!(events.try_recv(), Err(TryRecvError::Empty)));
    // 本文も変わらない。
    window.process(&windows)?;
    assert_eq!(window.content(), "一\n二\n");

    // 比べるため: 編集のツールなら記録のイベントが 1 つ出る。
    let inserted = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "at": "end", "text": "追加の文"}),
    )
    .await?;
    structured(&inserted);
    assert_eq!(events.try_recv()?.tool.as_str(), "insert_text");
    assert!(matches!(events.try_recv(), Err(TryRecvError::Empty)));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_001_record_event_carries_name_tool_texts_and_range_that_decodes_in_the_window()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let document = windows.document(&window.label).expect("文書");
    let (_, mut events) = document.agent_edits_and_subscribe();
    let client = server.connect_as("claude-code").await?;
    let session_id = server.mcp.sessions().list()[0].id.clone();

    let inserted = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "at": "end", "text": "追加の文"}),
    )
    .await?;
    let edit_id = structured(&inserted)["editId"]
        .as_str()
        .expect("editId")
        .to_owned();

    let record = events.try_recv()?;
    // 記録のイベントより前に、その編集の更新はウィンドウへ送り出されている。
    assert!(
        !window.inbox.lock().unwrap().is_empty(),
        "記録のイベントの前に更新がウィンドウへ送られる"
    );
    let payload = record.payload();
    assert_eq!(payload.edit_id, edit_id);
    assert_eq!(payload.session_id.as_deref(), Some(session_id.as_str()));
    assert_eq!(payload.agent_name, "claude-code");
    assert_eq!(payload.tool, "insert_text");
    assert_eq!(payload.deleted_text, "");
    assert_eq!(payload.inserted_text, "追加の文");
    assert!(
        payload.at.len() == "2026-11-28T00:05:00.000Z".len() && payload.at.ends_with('Z'),
        "RFC 3339（UTC）: {}",
        payload.at
    );

    // 画面に当たるウィンドウの Doc で戻すと、入れたテキストの範囲を指す。
    window.process(&windows)?;
    assert_eq!(window.content(), "一\n二\n追加の文");
    let (start, end) = (
        offset_in_window(&window, &payload.start),
        offset_in_window(&window, &payload.end),
    );
    let utf16: Vec<u16> = window.content().encode_utf16().collect();
    assert_eq!(
        String::from_utf16(&utf16[start as usize..end as usize])?,
        "追加の文"
    );

    // 人間が前に打っても、同じ文字の間を指す。
    let typed = window.type_locally(0, "人間の");
    window.send(&windows, &typed)?;
    let utf16: Vec<u16> = window.content().encode_utf16().collect();
    let (start, end) = (
        offset_in_window(&window, &payload.start),
        offset_in_window(&window, &payload.end),
    );
    assert_eq!(
        String::from_utf16(&utf16[start as usize..end as usize])?,
        "追加の文"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_019_deleting_edit_event_is_a_single_point_at_the_deleted_place() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n前消す文後\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let document = windows.document(&window.label).expect("文書");
    let (_, mut events) = document.agent_edits_and_subscribe();
    let client = server.connect_as("claude-code").await?;

    let replaced = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "消す文", "newText": ""}),
    )
    .await?;
    structured(&replaced);

    let payload = events.try_recv()?.payload();
    assert_eq!(payload.tool, "replace_text");
    assert_eq!(payload.deleted_text, "消す文");
    assert_eq!(payload.inserted_text, "");
    window.process(&windows)?;
    assert_eq!(window.content(), "一\n前後\n");
    // 「一\n前」は UTF-16 で 3。
    assert_eq!(offset_in_window(&window, &payload.start), 3);
    assert_eq!(offset_in_window(&window, &payload.end), 3);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_013_records_are_gone_after_closing_and_reopening_the_window() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect_as("claude-code").await?;
    let inserted = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "at": "end", "text": "追加の文"}),
    )
    .await?;
    structured(&inserted);
    window.process(&windows)?;
    let (records, _) = windows
        .document(&window.label)
        .expect("文書")
        .agent_edits_and_subscribe();
    assert_eq!(records.len(), 1);

    // 閉じる（`docs/spec/files.md` の「閉じる」: 確かめのダイアログで「保存」を押し、書いてから閉じる）。
    let mut closer = Closer::new(&windows, &server.registry, &[&window.label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::Save);
    assert_eq!(closer.next(), Step::Close);
    let reopened = FakeWindow::open(&windows, &server, &a)?;

    // 開き直したウィンドウがつないだときに受け取る記録は空（強調も一覧も出ない）。
    let (records, _) = windows
        .document(&reopened.label)
        .expect("文書")
        .agent_edits_and_subscribe();
    assert!(records.is_empty(), "{records:?}");
    assert_eq!(reopened.content(), "一\n二\n追加の文");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_016_two_claude_code_sessions_are_sent_to_the_window_as_claude_code_and_claude_code_2()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let first = server.connect_as("claude-code").await?;
    let second = server.connect_as("claude-code").await?;

    // 文書のウィンドウがつないだときに受け取る、接続中のセッション（始まった順）。
    let sessions: Vec<AgentSessionPayload> = server
        .mcp
        .sessions()
        .list()
        .iter()
        .map(AgentSessionPayload::from)
        .collect();
    let names: Vec<_> = sessions.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["claude-code", "claude-code #2"]);
    assert_ne!(sessions[0].session_id, sessions[1].session_id);
    assert!(sessions[0].started_at <= sessions[1].started_at);
    first.cancel().await?;
    second.cancel().await?;
    server.stop().await
}

/// ウィンドウで `[start, end)`（UTF-16）を消して `start` に `text` を入れる 1 回の変更を、人間の編集として正本に送る。
pub(crate) fn replace_in_window(
    window: &FakeWindow,
    windows: &DocumentWindows,
    start: u32,
    end: u32,
    text: &str,
) -> anyhow::Result<()> {
    let before: StateVector = window.doc.transact().state_vector();
    {
        let mut txn = window.doc.transact_mut();
        if end > start {
            window.text.remove_range(&mut txn, start, end - start);
        }
        if !text.is_empty() {
            window.text.insert(&mut txn, start, text);
        }
    }
    let update = window.doc.transact().encode_diff_v1(&before);
    window.send(windows, &SyncMessage::Update(update).encode_v1())
}

/// 画面の「取り消す」に当たる変更: 記録の範囲を消して、範囲の始まりに消したテキストを入れる。
/// 戻り値は、取り消しのあとの、戻したテキストの範囲（Cmd+Z で戻すときに使う）。
pub(crate) fn revert_in_window(
    window: &FakeWindow,
    windows: &DocumentWindows,
    payload: &AgentEditPayload,
) -> anyhow::Result<(u32, u32)> {
    let start = offset_in_window(window, &payload.start);
    let end = offset_in_window(window, &payload.end);
    replace_in_window(window, windows, start, end, &payload.deleted_text)?;
    let restored = payload.deleted_text.encode_utf16().count() as u32;
    Ok((start, start + restored))
}

/// `read_document` の本文（行番号の付いた形）から、行番号を外した本文を作る。
async fn read_body(
    client: &crate::support::Client,
    path: &std::path::Path,
) -> anyhow::Result<String> {
    let read = call(client, "read_document", json!({"path": path_str(path)})).await?;
    let content = structured(&read)["content"]
        .as_str()
        .expect("content")
        .to_owned();
    Ok(content
        .lines()
        .map(|line| line.split_once('\t').map_or(line, |(_, text)| text))
        .collect::<Vec<_>>()
        .join("\n"))
}

#[tokio::test]
async fn agent_005_027_after_reverting_in_the_window_read_document_returns_old_text_and_records_do_not_grow()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n古い文\n二\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let document = windows.document(&window.label).expect("文書");
    let (_, mut events) = document.agent_edits_and_subscribe();
    let client = server.connect_as("claude-code").await?;

    let replaced = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "古い文", "newText": "新しい文"}),
    )
    .await?;
    structured(&replaced);
    let payload = events.try_recv()?.payload();
    assert_eq!(payload.deleted_text, "古い文");
    assert_eq!(payload.inserted_text, "新しい文");
    window.process(&windows)?;
    assert_eq!(window.content(), "一\n新しい文\n二\n");
    let before = document.lock().agent_edits().len();
    assert_eq!(before, 1);

    revert_in_window(&window, &windows, &payload)?;
    window.process(&windows)?;

    // AGENT-027: 取り消しのあとの read_document は 古い文 を含む本文を返す。
    let body = read_body(&client, &a).await?;
    assert!(body.contains("古い文"), "{body}");
    assert!(!body.contains("新しい文"), "{body}");
    assert_eq!(body, "一\n古い文\n二");
    // 取り消しは記録に入らない（件数は変わらず、記録のイベントも出ない）。
    assert_eq!(document.lock().agent_edits().len(), before);
    assert!(matches!(events.try_recv(), Err(TryRecvError::Empty)));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_006_reverting_edit_a_in_the_window_leaves_edit_b() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "古い甲\n古い乙\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let document = windows.document(&window.label).expect("文書");
    let (_, mut events) = document.agent_edits_and_subscribe();
    let client = server.connect_as("claude-code").await?;

    for (old, new) in [("古い甲", "新しい甲"), ("古い乙", "新しい乙")] {
        let replaced = call(
            &client,
            "replace_text",
            json!({"path": path_str(&a), "oldText": old, "newText": new}),
        )
        .await?;
        structured(&replaced);
    }
    let edit_a = events.try_recv()?.payload();
    let edit_b = events.try_recv()?.payload();
    assert_eq!(edit_a.inserted_text, "新しい甲");
    assert_eq!(edit_b.inserted_text, "新しい乙");
    window.process(&windows)?;
    assert_eq!(window.content(), "新しい甲\n新しい乙\n");

    revert_in_window(&window, &windows, &edit_a)?;
    window.process(&windows)?;

    assert_eq!(read_body(&client, &a).await?, "古い甲\n新しい乙");
    assert_eq!(document.lock().agent_edits().len(), 2);
    // B の範囲はそのまま 新しい乙 を指す。
    let utf16: Vec<u16> = window.content().encode_utf16().collect();
    let (start, end) = (
        offset_in_window(&window, &edit_b.start),
        offset_in_window(&window, &edit_b.end),
    );
    assert_eq!(
        String::from_utf16(&utf16[start as usize..end as usize])?,
        "新しい乙"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_009_undoing_the_revert_in_the_window_brings_back_new_text_for_read_document()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n古い文\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let document = windows.document(&window.label).expect("文書");
    let (_, mut events) = document.agent_edits_and_subscribe();
    let client = server.connect_as("claude-code").await?;

    let replaced = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "古い文", "newText": "新しい文"}),
    )
    .await?;
    structured(&replaced);
    let payload = events.try_recv()?.payload();
    window.process(&windows)?;
    let (start, end) = revert_in_window(&window, &windows, &payload)?;
    window.process(&windows)?;
    assert_eq!(read_body(&client, &a).await?, "一\n古い文");

    // 人間の Cmd+Z: 取り消しの変更を逆にした変更が、人間の編集として届く。
    replace_in_window(&window, &windows, start, end, &payload.inserted_text)?;
    window.process(&windows)?;

    assert_eq!(read_body(&client, &a).await?, "一\n新しい文");
    assert_eq!(document.lock().agent_edits().len(), 1);
    assert!(matches!(events.try_recv(), Err(TryRecvError::Empty)));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_010_reverting_a_deleting_edit_puts_deleted_text_back_at_the_point()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n前消す文後\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let document = windows.document(&window.label).expect("文書");
    let (_, mut events) = document.agent_edits_and_subscribe();
    let client = server.connect_as("claude-code").await?;

    let replaced = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "消す文", "newText": ""}),
    )
    .await?;
    structured(&replaced);
    let payload = events.try_recv()?.payload();
    assert_eq!(payload.deleted_text, "消す文");
    window.process(&windows)?;
    assert_eq!(read_body(&client, &a).await?, "一\n前後");

    // AGENT-010: 取り消すと消した位置に 消す文 が戻る。
    revert_in_window(&window, &windows, &payload)?;
    window.process(&windows)?;
    assert_eq!(read_body(&client, &a).await?, "一\n前消す文後");
    assert_eq!(document.lock().agent_edits().len(), 1);
    assert!(matches!(events.try_recv(), Err(TryRecvError::Empty)));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_026_after_human_types_at_the_deleted_point_the_point_is_still_between_the_neighbours()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n前消す文後\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let document = windows.document(&window.label).expect("文書");
    let (_, mut events) = document.agent_edits_and_subscribe();
    let client = server.connect_as("claude-code").await?;

    let replaced = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "消す文", "newText": ""}),
    )
    .await?;
    structured(&replaced);
    let payload = events.try_recv()?.payload();
    window.process(&windows)?;

    // 人間が消した位置（「前」と「後」の間）に打つ。
    let typed = window.type_locally("一\n前".encode_utf16().count() as u32, "人");
    window.send(&windows, &typed)?;
    window.process(&windows)?;
    assert_eq!(read_body(&client, &a).await?, "一\n前人後");

    revert_in_window(&window, &windows, &payload)?;
    window.process(&windows)?;

    // 消した位置（打った「人」のどちら側かは決めていない）に 消す文 が戻り、人間の文字は残る。
    let body = read_body(&client, &a).await?;
    assert!(
        body == "一\n前人消す文後" || body == "一\n前消す文人後",
        "{body}"
    );
    assert_eq!(document.lock().agent_edits().len(), 1);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_028_one_set_cells_call_is_one_edit_and_reverting_it_restores_both_cells()
-> anyhow::Result<()> {
    let initial = "名前,数\nりんご,3\nみかん,5\n";
    let server = TestServer::start().await?;
    let a = server.write("a.csv", initial)?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let document = windows.document(&window.label).expect("文書");
    let (_, mut events) = document.agent_edits_and_subscribe();
    let client = server.connect_as("claude-code").await?;

    let set = call(
        &client,
        "set_cells",
        json!({"path": path_str(&a), "cells": [
            {"row": 2, "column": 2, "oldValue": "3", "value": "4"},
            {"row": 3, "column": 2, "oldValue": "5", "value": "6"},
        ]}),
    )
    .await?;
    structured(&set);

    // 記録は set_cells の 1 件だけ。
    let payload = events.try_recv()?.payload();
    assert!(matches!(events.try_recv(), Err(TryRecvError::Empty)));
    assert_eq!(document.lock().agent_edits().len(), 1);
    assert_eq!(payload.tool, "set_cells");
    window.process(&windows)?;
    assert_eq!(window.content(), "名前,数\nりんご,4\nみかん,6\n");

    // 「取り消す」で、2 つのセルが元の値に戻る。
    revert_in_window(&window, &windows, &payload)?;
    window.process(&windows)?;
    assert_eq!(window.content(), initial);
    assert_eq!(
        read_body(&client, &a).await?,
        initial.trim_end_matches('\n')
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_030_records_remain_after_saving_and_reverting_makes_the_document_unsaved()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let document = windows.document(&window.label).expect("文書");
    let (_, mut events) = document.agent_edits_and_subscribe();
    let client = server.connect_as("claude-code").await?;
    let inserted = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "at": "end", "text": "新しい文"}),
    )
    .await?;
    structured(&inserted);
    let payload = events.try_recv()?.payload();
    window.process(&windows)?;
    window.type_at_end(&windows, "x")?;

    // Cmd+S で保存する。
    windows.save(&window.label)?;
    assert!(!windows.save_status(&window.label).unwrap().dirty);

    // 編集の一覧と強調（つなぎ直したウィンドウが受け取る記録も）は残る。
    assert_eq!(document.lock().agent_edits().len(), 1);
    let (records, _) = document.agent_edits_and_subscribe();
    assert_eq!(records.len(), 1);
    // 「取り消す」が効き、`新しい文` が消えて ● が出る。
    revert_in_window(&window, &windows, &payload)?;
    window.process(&windows)?;
    assert_eq!(window.content(), "一\nx");
    assert!(windows.save_status(&window.label).unwrap().dirty);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_031_records_are_gone_after_closing_without_saving_and_reopening()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect_as("claude-code").await?;
    let inserted = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "at": "end", "text": "新しい文"}),
    )
    .await?;
    structured(&inserted);
    window.process(&windows)?;
    window.type_at_end(&windows, "x")?;
    windows.save(&window.label)?;
    window.type_at_end(&windows, "y")?;

    // Cmd+W で「保存しない」。
    let mut closer = Closer::new(&windows, &server.registry, &[&window.label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::DontSave);
    assert_eq!(closer.next(), Step::Close);
    let reopened = FakeWindow::open(&windows, &server, &a)?;

    let (records, _) = windows
        .document(&reopened.label)
        .expect("文書")
        .agent_edits_and_subscribe();
    assert!(records.is_empty(), "{records:?}");
    assert_eq!(reopened.content(), "一\n新しい文x");
    client.cancel().await?;
    server.stop().await
}

// ---- 選んでいないタブの印（AGENT-039〜AGENT-042 の本体の側） ----
// 画面はタブの文書ごとの記録のイベント（`Document::agent_edits_and_subscribe` の購読）で印を出す。ここでは、
// 印を出すもとになるイベントがどの文書に・どの名前で・いつ届くかを確かめる。丸の見え方・選ぶと消えることは
// `e2e/tabs.spec.ts` で確かめる。

/// 購読に届いたイベント（届いた順）。
fn drain(
    events: &mut tokio::sync::broadcast::Receiver<with_editor_core::agent_edits::AgentEdit>,
) -> Vec<AgentEditPayload> {
    let mut sent = Vec::new();
    while let Ok(edit) = events.try_recv() {
        sent.push(edit.payload());
    }
    sent
}

#[tokio::test]
async fn agent_040_read_document_and_failing_replace_text_on_a_send_no_record_event_and_b_edits_reach_only_b()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "エー\n")?;
    let b = server.write("b.md", "ビー\n")?;
    let windows = DocumentWindows::new();
    let window_a = FakeWindow::open(&windows, &server, &a)?;
    let window_b = FakeWindow::open(&windows, &server, &b)?;
    let doc_a = windows.document(&window_a.label).expect("a.md");
    let doc_b = windows.document(&window_b.label).expect("b.md");
    let (_, mut events_a) = doc_a.agent_edits_and_subscribe();
    let (_, mut events_b) = doc_b.agent_edits_and_subscribe();
    let client = server.connect_as("claude-code").await?;

    // 選んでいない a.md を読むだけ。
    structured(&call(&client, "read_document", json!({"path": path_str(&a)})).await?);
    // oldText が本文にない replace_text はエラーになる。
    let failed = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "本文にない文", "newText": "新しい文"}),
    )
    .await?;
    crate::support::error_text(&failed);

    assert!(
        drain(&mut events_a).is_empty(),
        "a.md に記録のイベントは出ない"
    );
    assert!(doc_a.lock().agent_edits().is_empty());
    window_a.process(&windows)?;
    assert_eq!(window_a.content(), "エー\n");

    // 選んでいる b.md への編集のイベントは b.md にだけ届く。
    structured(
        &call(
            &client,
            "insert_text",
            json!({"path": path_str(&b), "at": "end", "text": "追加"}),
        )
        .await?,
    );
    let sent_b = drain(&mut events_b);
    assert_eq!(sent_b.len(), 1, "{sent_b:?}");
    assert_eq!(sent_b[0].tool, "insert_text");
    assert!(
        drain(&mut events_a).is_empty(),
        "b.md への編集は a.md に届かない"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_039_041_edits_by_a_then_b_on_a_reach_a_in_order_with_their_names()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "エー\n")?;
    let b = server.write("b.md", "ビー\n")?;
    let windows = DocumentWindows::new();
    let window_a = FakeWindow::open(&windows, &server, &a)?;
    let _window_b = FakeWindow::open(&windows, &server, &b)?;
    let doc_a = windows.document(&window_a.label).expect("a.md");
    let (_, mut events_a) = doc_a.agent_edits_and_subscribe();
    let first = server.connect_as("agent-a").await?;
    let second = server.connect_as("agent-b").await?;

    for (client, text) in [(&first, "エーの文"), (&second, "ビーの文")] {
        structured(
            &call(
                client,
                "insert_text",
                json!({"path": path_str(&a), "at": "end", "text": text}),
            )
            .await?,
        );
    }

    let sent = drain(&mut events_a);
    let names: Vec<_> = sent.iter().map(|p| p.agent_name.as_str()).collect();
    assert_eq!(names, ["agent-a", "agent-b"], "最後に届くのは B の編集");
    assert!(sent.iter().all(|p| p.session_id.is_some() && !p.external));
    first.cancel().await?;
    second.cancel().await?;
    server.stop().await
}

// エージェントの色（docs/spec/agent-edits.md の「エージェントの色」）。色は本体が名前のもとごとに割り当て、
// 接続中のセッション（AgentSessionPayload）と記録（AgentEditPayload）に載せて画面に送る。画面がその色で
// 下端の印・強調・カーソル・タブの丸を出すことは e2e/agent-edits.spec.ts・e2e/tabs.spec.ts で確かめる。

const BLUE: &str = "#2563eb";
const RED: &str = "#dc2626";
const GREEN: &str = "#16a34a";

/// 文書のウィンドウがつないだときに受け取る、接続中のセッション（始まった順）。
fn session_payloads(server: &TestServer) -> Vec<AgentSessionPayload> {
    server
        .mcp
        .sessions()
        .list()
        .iter()
        .map(AgentSessionPayload::from)
        .collect()
}

/// 接続中のセッションのうち、名前が `name` のものの色。
fn session_color(server: &TestServer, name: &str) -> Option<&'static str> {
    session_payloads(server)
        .into_iter()
        .find(|s| s.name == name)
        .map(|s| s.color)
}

/// `client` で `path` の終わりに `text` を入れる。
async fn insert_at_end(client: &Client, path: &std::path::Path, text: &str) -> anyhow::Result<()> {
    structured(
        &call(
            client,
            "insert_text",
            json!({"path": path_str(path), "at": "end", "text": text}),
        )
        .await?,
    );
    Ok(())
}

#[tokio::test]
async fn agent_003_two_agents_with_different_names_edit_in_different_colors() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "エー\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let (_, mut events) = windows
        .document(&window.label)
        .expect("文書")
        .agent_edits_and_subscribe();
    let claude = server.connect_as("claude-code").await?;
    let codex = server.connect_as("codex").await?;

    insert_at_end(&claude, &a, "一つ目").await?;
    insert_at_end(&codex, &a, "二つ目").await?;

    let sent = drain(&mut events);
    let colors: Vec<_> = sent
        .iter()
        .map(|p| (p.agent_name.as_str(), p.color))
        .collect();
    assert_eq!(colors, [("claude-code", BLUE), ("codex", RED)]);
    claude.cancel().await?;
    codex.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_055_nine_name_bases_get_the_colors_in_order_and_the_ninth_wraps_to_the_first()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    for i in 1..=9 {
        server.start_session(&format!("agent-{i}")).await?;
    }

    let colors: Vec<_> = session_payloads(&server).iter().map(|s| s.color).collect();
    assert_eq!(colors.len(), 9);
    assert_eq!(colors[0], BLUE);
    assert_eq!(colors[1], RED);
    assert_eq!(colors[2], GREEN);
    assert_eq!(colors[8], BLUE);
    server.stop().await
}

/// セッション A の終わらせ方（AGENT-056）。
#[derive(Debug, Clone, Copy)]
enum Ending {
    Delete,
    IdleTimeout,
    TokenRegenerated,
}

/// AGENT-056: `claude-code` の A が編集して終わった後に `codex`、` claude-code ` の B の順に始めると、B は A と同じ色。
async fn agent_056_with(ending: Ending) -> anyhow::Result<()> {
    // 時間切れは、SPEC の「10 分」を短いリクエストのない時間に読み替える（MCP-029 と同じ）。
    let server = match ending {
        Ending::IdleTimeout => {
            TestServer::start_with_idle_timeout(Duration::from_millis(300)).await?
        }
        _ => TestServer::start().await?,
    };
    let path = server.write("a.md", "エー\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &path)?;
    let (_, mut events) = windows
        .document(&window.label)
        .expect("文書")
        .agent_edits_and_subscribe();

    let a = server.connect_as("claude-code").await?;
    let a_id = server.mcp.sessions().list()[0].id.clone();
    insert_at_end(&a, &path, "A の文").await?;
    match ending {
        Ending::Delete => {
            let ended = server.end_session(&a_id).await?;
            assert!(ended.status < 300, "{ended:?}");
        }
        Ending::IdleTimeout => {}
        Ending::TokenRegenerated => server.mcp.replace_token(TOKEN).await,
    }
    assert!(
        eventually(Duration::from_secs(10), || server
            .mcp
            .sessions()
            .get(&a_id)
            .is_none())
        .await,
        "{ending:?} で A が終わる"
    );
    drop(a);

    server.start_session("codex").await?;
    let b = server.connect_as(" claude-code ").await?;
    insert_at_end(&b, &path, "B の文").await?;

    let sent = drain(&mut events);
    let colors: Vec<_> = sent
        .iter()
        .map(|p| (p.agent_name.as_str(), p.color))
        .collect();
    assert_eq!(
        colors,
        [("claude-code", BLUE), ("claude-code", BLUE)],
        "{ending:?}"
    );
    assert_eq!(
        session_color(&server, "claude-code"),
        Some(BLUE),
        "{ending:?}"
    );
    assert_eq!(session_color(&server, "codex"), Some(RED), "{ending:?}");
    b.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_056_reconnecting_name_base_keeps_its_color_after_delete() -> anyhow::Result<()> {
    agent_056_with(Ending::Delete).await
}

#[tokio::test]
async fn agent_056_reconnecting_name_base_keeps_its_color_after_idle_timeout() -> anyhow::Result<()>
{
    agent_056_with(Ending::IdleTimeout).await
}

#[tokio::test]
async fn agent_056_reconnecting_name_base_keeps_its_color_after_token_regeneration()
-> anyhow::Result<()> {
    agent_056_with(Ending::TokenRegenerated).await
}

#[tokio::test]
async fn agent_057_two_claude_code_sessions_share_one_color_and_codex_gets_the_next()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let path = server.write("a.md", "エー\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &path)?;
    let (_, mut events) = windows
        .document(&window.label)
        .expect("文書")
        .agent_edits_and_subscribe();
    let first = server.connect_as("claude-code").await?;
    let second = server.connect_as("claude-code").await?;

    insert_at_end(&first, &path, "一つ目").await?;
    insert_at_end(&second, &path, "二つ目").await?;

    let sent = drain(&mut events);
    let colors: Vec<_> = sent
        .iter()
        .map(|p| (p.agent_name.as_str(), p.color))
        .collect();
    assert_eq!(colors, [("claude-code", BLUE), ("claude-code #2", BLUE)]);
    assert_eq!(session_color(&server, "claude-code"), Some(BLUE));
    assert_eq!(session_color(&server, "claude-code #2"), Some(BLUE));

    server.start_session("codex").await?;
    assert_eq!(session_color(&server, "codex"), Some(RED));
    first.cancel().await?;
    second.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_058_one_name_base_has_the_same_color_in_every_document() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    // 文書を開く前に始まったセッション。
    let client = server.connect_as("claude-code").await?;
    let a = server.write("a.md", "エー\n")?;
    let b = server.write("b.md", "ビー\n")?;
    let windows = DocumentWindows::new();
    let window_a = FakeWindow::open(&windows, &server, &a)?;
    let window_b = FakeWindow::open(&windows, &server, &b)?;
    let (_, mut events_a) = windows
        .document(&window_a.label)
        .expect("a.md")
        .agent_edits_and_subscribe();
    let (_, mut events_b) = windows
        .document(&window_b.label)
        .expect("b.md")
        .agent_edits_and_subscribe();

    insert_at_end(&client, &a, "エーの文").await?;
    insert_at_end(&client, &b, "ビーの文").await?;

    let sent_a = drain(&mut events_a);
    let sent_b = drain(&mut events_b);
    assert_eq!(sent_a.len(), 1);
    assert_eq!(sent_b.len(), 1);
    assert_eq!(sent_a[0].color, BLUE);
    assert_eq!(sent_b[0].color, BLUE);
    // どのタブの文書がつないでも、接続中のセッションは同じ色で届く。
    assert_eq!(session_color(&server, "claude-code"), Some(BLUE));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn agent_059_relaunching_the_app_starts_the_assignment_over() -> anyhow::Result<()> {
    let before = TestServer::start().await?;
    before.start_session("codex").await?;
    before.start_session("claude-code").await?;
    assert_eq!(session_color(&before, "claude-code"), Some(RED));
    before.stop().await?;

    // 起動し直したアプリ（新しい本体）。
    let after = TestServer::start().await?;
    after.start_session("claude-code").await?;
    assert_eq!(session_color(&after, "claude-code"), Some(BLUE));
    after.stop().await
}
