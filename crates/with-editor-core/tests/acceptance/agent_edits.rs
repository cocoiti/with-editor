//! 受け入れテスト: `docs/spec/agent-edits.md` の、本体の側（記録・セッションを画面に送る形）。
//!
//! 文書のウィンドウの代わりに yrs の `Doc` を同期の窓口（`with_editor_core::sync::DocumentWindows`）につなぐ。
//! 画面に送る記録のイベントは、`Document::agent_edits_and_subscribe` の購読（Tauri のコマンド
//! `agent_edits_connect` がウィンドウに送るもの）で確かめる（docs/adr/2026-11-28-agent-edit-events-to-window.md）。
//! 画面での見え方（強調・カーソル・一覧・下端の一覧）は `e2e/agent-edits.spec.ts` で確かめる。

use serde_json::json;
use tokio::sync::broadcast::error::TryRecvError;
use with_editor_core::{agent_edits::AgentSessionPayload, sync::DocumentWindows};
use yrs::{StickyIndex, Transact, updates::decoder::Decode};

use crate::support::{FakeWindow, TestServer, call, path_str, structured};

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
fn offset_in_window(window: &FakeWindow, encoded: &str) -> u32 {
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

    // 閉じる（`docs/spec/files.md` の「閉じる」: 書いてから閉じる）。
    assert!(
        windows
            .close_saving(&server.registry, &window.label)?
            .is_some()
    );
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
