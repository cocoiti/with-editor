//! 受け入れテスト: `docs/spec/sync.md` のエージェントの編集の時点と、複数のエージェントの編集の順。
//!
//! 「同時に」は、2 つのセッションから `tokio::join!` で同時に呼ぶことに読み替える。
//!
//! 人間のウィンドウが関わる条件（SYNC-014・SYNC-015・SYNC-005・SYNC-006・SYNC-008・SYNC-011・MCP-007 のウィンドウの側）は、
//! 文書のウィンドウの代わりに yrs の `Doc` を同期の窓口（`with_editor_core::sync::DocumentWindows`）に
//! y-sync のメッセージでつないで確かめる。「人間が打っている間に」は、ウィンドウの `Doc` に入れた変更を
//! 正本に送る前にエージェントのツールを呼ぶことに読み替える。
//! 画面の側（SYNC-002・SYNC-007・SYNC-009・SYNC-010・EDIT-004）は `e2e/sync.spec.ts` で確かめる。
//! SYNC-014 の「Cmd+S を押したあとのファイル」は `DocumentWindows::save` で書いたファイルで確かめる。SYNC-015 の
//! 「送信が続けて失敗して同期の帯が出ている間に打つ」は、打った変更を正本に送らず、画面が本体に「まだ送れていない
//! 変更がある」と知らせ（`DocumentWindows::set_unsent`）、閉じる前の送り切りの返事が来ない（`Closer::unsynced`）
//! ことに読み替える。帯とその間の送信の失敗は画面の側（`src/document/sync.test.ts`・`e2e/sync.spec.ts`）で確かめる。

use std::{path::Path, time::Duration};

use serde_json::json;
use with_editor_core::{
    closing::{Answer, Step},
    sync::DocumentWindows,
};
use yrs::{sync::SyncMessage, updates::encoder::Encode};

use crate::support::{
    Client, Closer, FakeWindow, TestServer, call, error_text, eventually, path_str, structured,
};

#[tokio::test]
async fn sync_003_concurrent_replace_section_on_different_sections_both_apply() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.open("a.md", "# 企画\n## 目的\n古い目的\n## リスク\n古いリスク\n")?;
    let first = server.connect_as("first").await?;
    let second = server.connect_as("second").await?;

    let (purpose, risk) = tokio::join!(
        call(
            &first,
            "replace_section",
            json!({"path": path_str(&a), "heading": "目的", "content": "新しい目的\n"}),
        ),
        call(
            &second,
            "replace_section",
            json!({"path": path_str(&a), "heading": "リスク", "content": "新しいリスク\n"}),
        ),
    );

    structured(&purpose?);
    structured(&risk?);
    assert_eq!(
        server.registry.find(&a).unwrap().content(),
        "# 企画\n## 目的\n新しい目的\n## リスク\n新しいリスク\n"
    );
    first.cancel().await?;
    second.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn sync_004_concurrent_replace_text_of_same_anchor_only_first_succeeds() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.open("a.md", "# 企画\n目標\n")?;
    let first = server.connect_as("first").await?;
    let second = server.connect_as("second").await?;

    let (one, two) = tokio::join!(
        call(
            &first,
            "replace_text",
            json!({"path": path_str(&a), "oldText": "目標", "newText": "一の目的"}),
        ),
        call(
            &second,
            "replace_text",
            json!({"path": path_str(&a), "oldText": "目標", "newText": "二の目的"}),
        ),
    );
    let (one, two) = (one?, two?);

    // どちらが先に受け取られるかは決まらないので、成功した方を先とする。
    let (winner, loser) = match (one.is_error, two.is_error) {
        (Some(true), _) => ("二の目的", &one),
        (_, Some(true)) => ("一の目的", &two),
        _ => panic!("片方だけが成功する: {one:?} {two:?}"),
    };
    let error = error_text(loser);
    assert!(error.starts_with("NOT_FOUND: "), "{error}");
    assert_eq!(
        server.registry.find(&a).unwrap().content(),
        format!("# 企画\n{winner}\n")
    );
    // 記録は成功した 1 回だけ。
    assert_eq!(
        server.registry.find(&a).unwrap().lock().agent_edits().len(),
        1
    );
    first.cancel().await?;
    second.cancel().await?;
    server.stop().await
}

/// `content` の `line` 行目（1 から）の行頭の、UTF-16 で数えた位置。
fn line_start_utf16(content: &str, line: usize) -> u32 {
    content
        .split_inclusive('\n')
        .take(line - 1)
        .map(|l| l.encode_utf16().count() as u32)
        .sum()
}

/// MCP の `read_document` で読んだ、行番号の付いた内容。
async fn read_document(client: &Client, path: &Path) -> anyhow::Result<String> {
    let result = call(client, "read_document", json!({"path": path_str(path)})).await?;
    Ok(structured(&result)["content"]
        .as_str()
        .expect("content は文字列")
        .to_owned())
}

#[tokio::test]
async fn sync_011_malformed_sync_data_does_not_change_document_and_later_edits_reach_both()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    assert_eq!(window.content(), "一\n二\n");
    let before = read_document(&client, &a).await?;
    assert_eq!(before, "1\t一\n2\t二");

    // 読めない同期のデータ: 知らない種類・途中で切れたもの・中身の更新が壊れたもの・後ろに余りがあるもの。
    let mut trailing = SyncMessage::Update(Vec::new()).encode_v1();
    trailing.extend_from_slice(&[0xff, 0xff]);
    let malformed: Vec<Vec<u8>> = vec![
        vec![0x07, 0x01, 0x00],
        vec![0x00],
        vec![0x02, 0x05, 0xff, 0xff],
        vec![0x02, 0x04, 0xff, 0xff, 0xff, 0xff],
        trailing,
        vec![0xff; 16],
    ];
    for bytes in &malformed {
        // 失敗として返るかどうかは問わない。文書の内容が変わらないことを確かめる。
        let _ = windows.receive(&window.label, bytes);
        assert_eq!(
            read_document(&client, &a).await?,
            before,
            "読めないデータ {bytes:?} で正本が変わった"
        );
        assert_eq!(server.registry.find(&a).unwrap().content(), "一\n二\n");
        // 本体がつなぎ直しを求めていれば、それに応える。
        window.process(&windows)?;
        assert_eq!(window.content(), "一\n二\n");
    }

    // そのあと人間が打った文字が、正本に入る。
    window.type_at_end(&windows, "人間の文")?;
    window.process(&windows)?;
    assert!(read_document(&client, &a).await?.contains("人間の文"));

    // エージェントの編集が、正本とウィンドウに入る。
    let inserted = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "after": "一\n", "text": "エージェントの文\n"}),
    )
    .await?;
    structured(&inserted);
    let expected = "一\nエージェントの文\n二\n人間の文";
    assert!(
        eventually(Duration::from_secs(2), || {
            window
                .process(&windows)
                .expect("本体のメッセージを入れられる");
            window.content() == expected
        })
        .await,
        "ウィンドウの内容: {:?}",
        window.content()
    );
    assert_eq!(server.registry.find(&a).unwrap().content(), expected);
    assert_eq!(
        read_document(&client, &a).await?,
        "1\t一\n2\tエージェントの文\n3\t二\n4\t人間の文"
    );

    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn sync_014_human_typing_and_agent_replace_text_converge_and_cmd_s_writes_both()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let initial: String = (1..=12)
        .map(|n| match n {
            2 => "古い\n".to_owned(),
            10 => "\n".to_owned(),
            n => format!("{n}行目\n"),
        })
        .collect();
    let a = server.write("a.md", &initial)?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    // 人間が 10 行目に打っている（まだ正本に届いていない）間に、エージェントが 2 行目を置き換える。
    let typed = window.type_locally(line_start_utf16(&initial, 10), "人間の文");
    let replaced = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "古い", "newText": "新しい"}),
    )
    .await?;
    structured(&replaced);
    window.send(&windows, &typed)?;
    window.process(&windows)?;

    let canonical = server.registry.find(&a).unwrap().content();
    assert_eq!(
        window.content(),
        canonical,
        "ウィンドウと正本が同じ内容に収束する"
    );
    let lines: Vec<&str> = canonical.lines().collect();
    assert_eq!(lines[1], "新しい");
    assert_eq!(lines[9], "人間の文");
    assert_eq!(lines.len(), 12);
    // Cmd+S のあとのファイルにも両方が入る。
    windows.save(&window.label)?;
    assert_eq!(std::fs::read_to_string(&a)?, canonical);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn sync_015_closing_with_unsent_changes_asks_cannot_close_after_save() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;

    // 同期の帯が出ている間に打つ: 正本には届かず、画面が送れていない変更があると知らせる。
    let _unsent = window.type_locally(2, "打った");
    windows.set_unsent(&window.label, true);
    assert!(
        windows.save_status(&window.label).unwrap().dirty,
        "● が出る"
    );

    // Cmd+W から「保存」（送り切りの返事は来ない）。
    let mut closer = Closer::unsynced(
        &windows,
        &server.registry,
        &[&window.label],
        &[&window.label],
    );
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::Save);
    let Step::CannotClose { document, dialog } = closer.next() else {
        panic!("閉じられないときのダイアログが出る");
    };
    assert_eq!(document, window.label);
    assert_eq!(dialog.title, "閉じられません");
    assert_eq!(
        dialog.body,
        "本体と同期できていない変更があります。つながってから保存してください。"
    );
    assert_eq!(
        [dialog.discard, dialog.cancel],
        ["保存せずに閉じる", "キャンセル"]
    );

    // 「キャンセル」: 閉じず、打った内容と ● が残る。
    closer.cannot_close(false);
    assert_eq!(closer.next(), Step::Cancelled);
    assert!(windows.document(&window.label).is_some());
    assert_eq!(window.content(), "一\n打った");
    assert!(windows.save_status(&window.label).unwrap().dirty);
    server.stop().await
}

#[tokio::test]
async fn sync_015_closing_with_unsent_changes_dont_save_closes_without_asking() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;

    let _unsent = window.type_locally(2, "打った");
    windows.set_unsent(&window.label, true);

    // Cmd+W から「保存しない」: 閉じられないときのダイアログは出ず、書かずに閉じる。
    let mut closer = Closer::unsynced(
        &windows,
        &server.registry,
        &[&window.label],
        &[&window.label],
    );
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::DontSave);
    assert_eq!(closer.next(), Step::Close);
    assert_eq!(std::fs::read_to_string(&a)?, "一\n");
    server.stop().await
}

#[tokio::test]
async fn sync_005_human_typing_inside_replaced_range_survives() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "abcdef\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    // 人間が abc と def の間に 123 を打つのと同時に、エージェントが abcdef を XYZ に置き換える。
    let typed = window.type_locally(3, "123");
    let replaced = call(
        &client,
        "replace_text",
        json!({"path": path_str(&a), "oldText": "abcdef", "newText": "XYZ"}),
    )
    .await?;
    structured(&replaced);
    window.send(&windows, &typed)?;
    window.process(&windows)?;

    let canonical = server.registry.find(&a).unwrap().content();
    assert_eq!(
        window.content(),
        canonical,
        "ウィンドウと正本が同じ内容に収束する"
    );
    assert!(
        canonical.contains("123"),
        "人間の 123 が残る: {canonical:?}"
    );
    assert!(
        canonical.contains("XYZ"),
        "エージェントの XYZ が入る: {canonical:?}"
    );
    assert!(
        !canonical.contains("abc"),
        "置き換えた範囲は消える: {canonical:?}"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn sync_006_replace_section_of_20_lines_appears_at_once_in_the_window() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let initial = "# 企画\n## 目的\n古い目的\n## リスク\n古いリスク\n";
    let a = server.write("a.md", initial)?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    let section: String = (1..=20).map(|n| format!("新しい目的の{n}行目\n")).collect();
    let replaced = call(
        &client,
        "replace_section",
        json!({"path": path_str(&a), "heading": "目的", "content": section}),
    )
    .await?;
    structured(&replaced);

    // ウィンドウに届いた更新を 1 つずつ入れ、各時点の内容を見る。
    let expected = format!("# 企画\n## 目的\n{section}## リスク\n古いリスク\n");
    let mut states = Vec::new();
    window.process_observing(&windows, |content| states.push(content))?;
    assert!(!states.is_empty(), "ウィンドウに更新が届く");
    for state in &states {
        assert!(
            state == initial || *state == expected,
            "途中の状態がウィンドウに出た: {state:?}"
        );
    }
    assert_eq!(window.content(), expected);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn sync_008_insert_text_reaches_the_window_before_the_result_returns() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    let inserted = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "after": "一\n", "text": "エージェントの文\n"}),
    )
    .await?;
    structured(&inserted);

    // 結果が返った時点で、更新はすでにウィンドウへ送り出されている（待たずに入れられる）。
    assert!(
        !window.inbox.lock().unwrap().is_empty(),
        "結果が返る前に更新がウィンドウへ送られる"
    );
    window.process(&windows)?;
    assert_eq!(window.content(), "一\nエージェントの文\n二\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn mcp_007_replace_text_appears_in_the_window() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n古い文\n三\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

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

    window.process(&windows)?;
    assert_eq!(window.content(), "一\n新しい文\n三\n");
    assert_eq!(
        server.registry.find(&a).unwrap().content(),
        "一\n新しい文\n三\n"
    );
    client.cancel().await?;
    server.stop().await
}
