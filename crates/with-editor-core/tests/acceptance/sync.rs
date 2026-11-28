//! 受け入れテスト: `docs/spec/sync.md` のエージェントの編集の時点と、複数のエージェントの編集の順。
//!
//! 「同時に」は、2 つのセッションから `tokio::join!` で同時に呼ぶことに読み替える。
//!
//! ウィンドウと正本の同期が途切れたときの正本の側（SYNC-011）は、文書のウィンドウの代わりに yrs の `Doc` を
//! 同期の窓口（`with_editor_core::sync::DocumentWindows`）に y-sync のメッセージでつないで確かめる。
//! ウィンドウの側（SYNC-009・SYNC-010）は `e2e/sync.spec.ts` で確かめる。

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::json;
use with_editor_core::sync::{DocumentWindows, Sender};
use yrs::{
    Doc, GetString, ReadTxn, StateVector, Text, TextRef, Transact, Update,
    sync::SyncMessage,
    updates::{decoder::Decode, encoder::Encode},
};

use crate::support::{Client, TestServer, call, error_text, eventually, path_str, structured};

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

/// 文書のウィンドウの代わり。画面の Yjs の複製に当たる yrs の `Doc` と、本体から届いたメッセージ。
struct FakeWindow {
    label: String,
    doc: Doc,
    text: TextRef,
    inbox: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl FakeWindow {
    /// `path` の文書のウィンドウを開いて正本につなぎ、SyncStep1 から同期を済ませる。
    fn open(windows: &DocumentWindows, server: &TestServer, path: &Path) -> anyhow::Result<Self> {
        let opened = windows.open(&server.registry, path)?;
        let doc = Doc::with_client_id(100);
        let text = doc.get_or_insert_text("content");
        let inbox = Arc::new(Mutex::new(Vec::new()));
        let send: Sender = Arc::new({
            let inbox = inbox.clone();
            move |bytes: Vec<u8>| inbox.lock().unwrap().push(bytes)
        });
        windows.connect(&opened.label, send)?;
        let window = Self {
            label: opened.label,
            doc,
            text,
            inbox,
        };
        let step1 = SyncMessage::SyncStep1(window.doc.transact().state_vector());
        windows.receive(&window.label, &step1.encode_v1())?;
        window.process(windows)?;
        Ok(window)
    }

    /// 本体から届いたメッセージを入れる。SyncStep1 には SyncStep2 を返す。
    fn process(&self, windows: &DocumentWindows) -> anyhow::Result<()> {
        loop {
            let messages = std::mem::take(&mut *self.inbox.lock().unwrap());
            if messages.is_empty() {
                return Ok(());
            }
            for bytes in messages {
                match SyncMessage::decode_v1(&bytes)? {
                    SyncMessage::SyncStep1(sv) => {
                        let diff = self.doc.transact().encode_diff_v1(&sv);
                        windows.receive(&self.label, &SyncMessage::SyncStep2(diff).encode_v1())?;
                    }
                    SyncMessage::SyncStep2(update) | SyncMessage::Update(update) => {
                        self.doc
                            .transact_mut()
                            .apply_update(Update::decode_v1(&update)?)?;
                    }
                }
            }
        }
    }

    /// 人間が文書の末尾に `s` を打ったことにし、その更新を正本に送る。
    fn type_at_end(&self, windows: &DocumentWindows, s: &str) -> anyhow::Result<()> {
        let before: StateVector = self.doc.transact().state_vector();
        {
            let mut txn = self.doc.transact_mut();
            let len = self.text.len(&txn);
            self.text.insert(&mut txn, len, s);
        }
        let update = self.doc.transact().encode_diff_v1(&before);
        windows.receive(&self.label, &SyncMessage::Update(update).encode_v1())?;
        Ok(())
    }

    fn content(&self) -> String {
        self.text.get_string(&self.doc.transact())
    }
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
