//! 受け入れテスト: `docs/spec/comments.md` のスレッド・範囲・解決・寿命・コメントの MCP のツール・イベント。
//!
//! 次のように読み替える。
//!
//! - 「人の操作」（スレッドを作る・返信する・解決する・再び開く）: 画面の IPC のコマンドに当たる本体の関数
//!   （`Comments::add_human`・`reply_human`・`resolve_human`・`reopen_human`）を呼ぶ。範囲は正本の `Y.Text` の
//!   UTF-16 の位置で指す
//! - 「人間が打つ」: 文書のウィンドウの代わりの yrs の `Doc`（[`FakeWindow`]）で打ち、正本に送る
//! - 「開く」「タブを閉じる」「保存」「別の場所に保存」: `DocumentWindows` と閉じる確かめ（[`Closer`]）で行う
//! - 「別のプログラムが書き換える」「取り込んだあと」: ファイルを監視せずに開き、テストからファイルを書いてから
//!   `DocumentWindows::check_file` を呼ぶ（監視の知らせが届いたことにする）
//! - 「`/events` につなぐ」: 本体の HTTP に実際につなぐ `EventStream`
//! - 「1 秒以内」: 1 秒のあいだに届くのを待つ。「届かない」は短い時間（`QUIET`）待って届かないことで確かめる
//! - 「時刻が変わらない」: 時計を差し替え（`ManualClock`）、進めてから確かめる

use std::{fs, path::Path, sync::Arc, time::Duration};

use serde_json::{Value, json};
use with_editor_core::{
    clock::ManualClock,
    closing::Step,
    comments::{Comments, MAX_COMMENTS, MAX_THREADS},
    document::Document,
    sync::DocumentWindows,
};

use crate::support::{
    Client, Closer, EventStream, FakeWindow, TOKEN, TestServer, call, error_text, path_str,
    structured,
};

/// 「1 秒以内」。
const WITHIN: Duration = Duration::from_secs(1);

/// 「届かない」を確かめるのに待つ時間。
const QUIET: Duration = Duration::from_millis(300);

/// SPEC の例の時刻。
const START: &str = "2026-11-29T10:15:30+09:00";

/// COMMENT-001 の文書の中身。
const CONTENT: &str = "一\n古い文\n三\n";

/// 正本の `古い文` の範囲（UTF-16）。
const OLD_SENTENCE: std::ops::Range<u32> = 2..5;

/// 開いている 1 つの文書のウィンドウ。
struct Opened {
    windows: DocumentWindows,
    window: FakeWindow,
    path: std::path::PathBuf,
}

impl Opened {
    /// `name` を `content` で書き、文書のウィンドウで開く。`watch` が偽ならファイルを監視しない。
    fn new(server: &TestServer, name: &str, content: &str, watch: bool) -> anyhow::Result<Self> {
        let windows = if watch {
            DocumentWindows::new()
        } else {
            DocumentWindows::new().without_watching()
        };
        let path = server.write(name, content)?;
        let window = FakeWindow::open(&windows, server, &path)?;
        Ok(Self {
            windows,
            window,
            path,
        })
    }

    fn document(&self) -> Arc<Document> {
        self.windows
            .document(&self.window.label)
            .expect("開いている")
    }

    fn path(&self) -> String {
        path_str(&self.path)
    }

    /// 人間が UTF-16 で `index` の位置に `s` を打つ（本体からの変更を先に入れる）。
    fn type_at(&self, index: u32, s: &str) -> anyhow::Result<()> {
        self.window.process(&self.windows)?;
        let update = self.window.type_locally(index, s);
        self.window.send(&self.windows, &update)
    }
}

fn comments(server: &TestServer) -> &Comments {
    server.mcp.comments()
}

async fn list(client: &Client, arguments: Value) -> anyhow::Result<Vec<Value>> {
    Ok(
        structured(&call(client, "list_comments", arguments).await?)["threads"]
            .as_array()
            .expect("threads は配列")
            .clone(),
    )
}

async fn only_thread(client: &Client) -> anyhow::Result<Value> {
    let threads = list(client, json!({"includeResolved": true})).await?;
    anyhow::ensure!(threads.len() == 1, "スレッドが 1 つ: {threads:?}");
    Ok(threads[0].clone())
}

async fn add_comment(
    client: &Client,
    path: &str,
    anchor_text: &str,
    text: &str,
) -> anyhow::Result<Value> {
    Ok(structured(
        &call(
            client,
            "add_comment",
            json!({"path": path, "anchorText": anchor_text, "text": text}),
        )
        .await?,
    ))
}

async fn read_document(client: &Client, path: &str) -> anyhow::Result<Value> {
    Ok(structured(
        &call(client, "read_document", json!({"path": path})).await?,
    ))
}

/// RFC 3339 の時差付きの時刻か。
fn is_rfc3339_with_offset(value: &Value) -> bool {
    value.as_str().is_some_and(|text| {
        chrono::DateTime::parse_from_rfc3339(text).is_ok() && !text.ends_with('Z')
    })
}

/// `/events` につなぎ、200 と最初の `retry: 3000` を確かめる。
async fn open_events(server: &TestServer, extra: &[(&str, &str)]) -> anyhow::Result<EventStream> {
    let mut stream = EventStream::open(server, TOKEN, extra).await?;
    anyhow::ensure!(stream.status == 200, "/events の応答: {}", stream.status);
    anyhow::ensure!(stream.expect_line(WITHIN).await? == "retry: 3000");
    anyhow::ensure!(stream.expect_line(WITHIN).await?.is_empty());
    Ok(stream)
}

/// `wait` のあいだに届いた `data: ` で始まる行。
async fn data_lines(stream: &mut EventStream, wait: Duration) -> anyhow::Result<Vec<String>> {
    let deadline = tokio::time::Instant::now() + wait;
    let mut lines = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        match stream.line(left).await? {
            None => return Ok(lines),
            Some(line) if line.starts_with("data: ") => lines.push(line),
            Some(_) => {}
        }
    }
}

#[tokio::test]
async fn comment_001_add_comment_creates_a_thread_without_changing_the_document()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let opened = Opened::new(&server, "a.md", CONTENT, true)?;
    let client = server.connect_as("claude-code").await?;
    let before = read_document(&client, &opened.path()).await?;

    let added = add_comment(&client, &opened.path(), "古い文", "言い換えたい").await?;

    let thread_id = added["threadId"].as_str().unwrap().to_owned();
    assert!(thread_id.starts_with("thread-"), "{added}");
    assert!(
        added["commentId"].as_str().unwrap().starts_with("comment-"),
        "{added}"
    );
    assert_eq!(added["startLine"], 2);
    assert_eq!(added["endLine"], 2);
    let after = read_document(&client, &opened.path()).await?;
    assert_eq!(after["content"], before["content"]);
    assert_eq!(after["version"], before["version"]);
    assert_eq!(after["unsaved"], false);
    assert!(opened.document().lock().agent_edits().is_empty());

    let threads = list(&client, json!({})).await?;
    assert_eq!(threads.len(), 1);
    let thread = &threads[0];
    assert_eq!(thread["threadId"], thread_id.as_str());
    assert_eq!(thread["path"], opened.path());
    assert!(
        thread["documentId"].as_str().unwrap().starts_with("doc-"),
        "{thread}"
    );
    assert_eq!(thread["quotedText"], "古い文");
    assert_eq!(thread["currentText"], "古い文");
    assert_eq!(thread["state"], "open");
    assert_eq!(thread["rangeDeleted"], false);
    assert_eq!(thread["resolvedAt"], Value::Null);
    let comments = thread["comments"].as_array().unwrap();
    assert_eq!(comments.len(), 1);
    assert_eq!(
        comments[0]["author"],
        json!({"kind": "agent", "name": "claude-code"})
    );
    assert_eq!(comments[0]["text"], "言い換えたい");
    assert!(is_rfc3339_with_offset(&comments[0]["createdAt"]));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_002_range_follows_human_typing_and_excludes_the_outside() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let opened = Opened::new(&server, "a.md", CONTENT, true)?;
    let client = server.connect_as("claude-code").await?;
    add_comment(&client, &opened.path(), "古い文", "言い換えたい").await?;

    opened.type_at(0, "x\ny\n")?;
    let thread = only_thread(&client).await?;
    assert_eq!(thread["startLine"], 4);
    assert_eq!(thread["endLine"], 4);

    // 「x\ny\n一\n」の後ろが「古」（6）、「い」の後ろ（8）が「文」の前。
    opened.type_at(8, "とても")?;
    let thread = only_thread(&client).await?;
    assert_eq!(thread["currentText"], "古いとても文");
    assert_eq!(thread["quotedText"], "古い文");

    opened.type_at(6, "[")?;
    opened.type_at(13, "]")?;
    assert_eq!(opened.window.content(), "x\ny\n一\n[古いとても文]\n三\n");
    let thread = only_thread(&client).await?;
    assert_eq!(thread["currentText"], "古いとても文");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_003_deleted_range_stays_deleted_after_retyping() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let opened = Opened::new(&server, "a.md", CONTENT, true)?;
    let client = server.connect_as("claude-code").await?;
    add_comment(&client, &opened.path(), "古い文", "言い換えたい").await?;

    structured(
        &call(
            &client,
            "replace_text",
            json!({"path": opened.path(), "oldText": "古い文", "newText": ""}),
        )
        .await?,
    );
    let thread = only_thread(&client).await?;
    assert_eq!(thread["rangeDeleted"], true);
    assert_eq!(thread["currentText"], "");
    assert_eq!(thread["startLine"], 2);
    assert_eq!(thread["endLine"], 2);
    assert_eq!(thread["quotedText"], "古い文");

    opened.type_at(2, "古い文")?;
    assert_eq!(opened.document().content(), CONTENT);
    let thread = only_thread(&client).await?;
    assert_eq!(thread["rangeDeleted"], true);
    assert_eq!(thread["currentText"], "");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_004_range_follows_an_imported_external_change() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let opened = Opened::new(&server, "a.md", CONTENT, false)?;
    let client = server.connect_as("claude-code").await?;
    add_comment(&client, &opened.path(), "古い文", "言い換えたい").await?;

    fs::write(&opened.path, format!("追加\n{CONTENT}"))?;
    opened.windows.check_file(&opened.window.label);

    assert_eq!(opened.document().content(), format!("追加\n{CONTENT}"));
    let thread = only_thread(&client).await?;
    assert_eq!(thread["startLine"], 3);
    assert_eq!(thread["endLine"], 3);
    assert_eq!(thread["currentText"], "古い文");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_005_resolve_hides_the_thread_and_reply_reopens_it() -> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let opened = Opened::new(&server, "a.md", CONTENT, true)?;
    let client = server.connect_as("claude-code").await?;
    let added = add_comment(&client, &opened.path(), "古い文", "言い換えたい").await?;
    let thread_id = added["threadId"].clone();

    clock.advance(Duration::from_secs(60));
    let resolved =
        structured(&call(&client, "resolve_comment", json!({"threadId": thread_id})).await?);
    assert_eq!(
        resolved,
        json!({"threadId": thread_id, "state": "resolved"})
    );
    assert_eq!(list(&client, json!({})).await?, Vec::<Value>::new());
    let thread = only_thread(&client).await?;
    assert_eq!(thread["state"], "resolved");
    assert!(is_rfc3339_with_offset(&thread["resolvedAt"]), "{thread}");
    let resolved_at = thread["resolvedAt"].clone();

    clock.advance(Duration::from_secs(60));
    structured(&call(&client, "resolve_comment", json!({"threadId": thread_id})).await?);
    assert_eq!(only_thread(&client).await?["resolvedAt"], resolved_at);

    let replied = structured(
        &call(
            &client,
            "reply_comment",
            json!({"threadId": thread_id, "text": "やはり直す"}),
        )
        .await?,
    );
    assert_eq!(replied["state"], "open");
    assert!(
        replied["commentId"]
            .as_str()
            .unwrap()
            .starts_with("comment-")
    );
    let threads = list(&client, json!({})).await?;
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0]["state"], "open");
    assert_eq!(threads[0]["resolvedAt"], Value::Null);
    let comments = threads[0]["comments"].as_array().unwrap();
    assert_eq!(comments.len(), 2);
    assert_eq!(comments[1]["text"], "やはり直す");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_006_human_thread_is_an_event_and_agent_operations_are_not() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let opened = Opened::new(&server, "a.md", CONTENT, true)?;
    let client = server.connect_as("claude-code").await?;
    let mut stream = open_events(&server, &[]).await?;

    let added = comments(&server).add_human(&opened.document(), OLD_SENTENCE, "ここを見て")?;

    let event = stream.event(WITHIN).await?;
    assert_eq!(event.event.as_deref(), Some("comment.added"));
    let data = event.json();
    assert_eq!(data["type"], "comment.added");
    assert_eq!(data["thread"]["threadId"], added.thread.thread_id.as_str());
    assert_eq!(
        data["thread"]["comments"][0]["author"],
        json!({"kind": "human"})
    );
    assert_eq!(data["thread"]["comments"][0]["text"], "ここを見て");
    assert_eq!(
        data["commentId"],
        data["thread"]["comments"][0]["commentId"]
    );

    let agent = add_comment(&client, &opened.path(), "三", "エージェント").await?;
    structured(
        &call(
            &client,
            "reply_comment",
            json!({"threadId": added.thread.thread_id, "text": "返信"}),
        )
        .await?,
    );
    structured(
        &call(
            &client,
            "resolve_comment",
            json!({"threadId": agent["threadId"]}),
        )
        .await?,
    );
    assert_eq!(data_lines(&mut stream, QUIET).await?, Vec::<String>::new());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_007_threads_are_gone_after_closing_and_reopening() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let path = server.write("a.md", CONTENT)?;
    let window = FakeWindow::open(&windows, &server, &path)?;
    let client = server.connect_as("claude-code").await?;
    let document = windows.document(&window.label).unwrap();
    let mut before =
        vec![add_comment(&client, &path_str(&path), "古い文", "a").await?["threadId"].clone()];
    before.push(json!(
        comments(&server)
            .add_human(&document, 0..1, "b")?
            .thread
            .thread_id
    ));
    drop(document);

    let step = Closer::new(&windows, &server.registry, &[window.label.as_str()]).next();
    assert_eq!(step, Step::Close);
    let _reopened = FakeWindow::open(&windows, &server, &path)?;

    assert_eq!(
        list(&client, json!({"includeResolved": true})).await?,
        Vec::<Value>::new()
    );
    let old = before[0].as_str().unwrap();
    let result = call(
        &client,
        "reply_comment",
        json!({"threadId": old, "text": "まだ？"}),
    )
    .await?;
    assert_eq!(
        error_text(&result),
        format!(
            "THREAD_NOT_FOUND: {old} はありません。list_comments で今のスレッドを確かめてください。"
        )
    );
    let added = add_comment(&client, &path_str(&path), "古い文", "c").await?;
    assert!(!before.contains(&added["threadId"]), "{added}");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_008_threads_and_comments_have_limits() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = Opened::new(&server, "a.md", CONTENT, true)?;
    let b = Opened::new(&server, "b.md", CONTENT, true)?;
    let client = server.connect_as("claude-code").await?;
    let document = a.document();
    let first = comments(&server).add_agent(&document, "古い文", "1", "x")?;
    comments(&server).resolve_agent(&first.thread.thread_id, "x")?;
    for _ in 1..MAX_THREADS {
        comments(&server).add_agent(&document, "古い文", "n", "x")?;
    }

    let result = call(
        &client,
        "add_comment",
        json!({"path": a.path(), "anchorText": "古い文", "text": "もう 1 つ"}),
    )
    .await?;
    assert_eq!(
        error_text(&result),
        "INVALID_ARGUMENT: この文書のスレッドは 500 個までです。"
    );
    assert_eq!(
        list(&client, json!({"path": a.path(), "includeResolved": true}))
            .await?
            .len(),
        500
    );

    let thread = comments(&server).add_agent(&b.document(), "古い文", "1", "x")?;
    let thread_id = thread.thread.thread_id;
    for _ in 1..MAX_COMMENTS {
        comments(&server).reply_agent(&thread_id, "r", "x")?;
    }
    let result = call(
        &client,
        "reply_comment",
        json!({"threadId": thread_id, "text": "もう 1 つ"}),
    )
    .await?;
    assert_eq!(
        error_text(&result),
        "INVALID_ARGUMENT: このスレッドのコメントは 200 個までです。"
    );
    let threads = list(&client, json!({"path": b.path()})).await?;
    assert_eq!(threads[0]["comments"].as_array().unwrap().len(), 200);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_009_comment_text_is_trimmed_and_limited() -> anyhow::Result<()> {
    const TEXT_ERROR: &str =
        "INVALID_ARGUMENT: text は空でない 5000 文字までの文字列で指定してください。";
    let server = TestServer::start().await?;
    let opened = Opened::new(&server, "a.md", CONTENT, true)?;
    let client = server.connect_as("claude-code").await?;

    let added = add_comment(&client, &opened.path(), "古い文", "\r\n  直して\r\n").await?;
    assert_eq!(only_thread(&client).await?["comments"][0]["text"], "直して");

    let too_long = "あ".repeat(5001);
    for text in ["  \n ", too_long.as_str()] {
        let result = call(
            &client,
            "add_comment",
            json!({"path": opened.path(), "anchorText": "三", "text": text}),
        )
        .await?;
        assert_eq!(error_text(&result), TEXT_ERROR);
        let result = call(
            &client,
            "reply_comment",
            json!({"threadId": added["threadId"], "text": text}),
        )
        .await?;
        assert_eq!(error_text(&result), TEXT_ERROR);
        let human = comments(&server)
            .add_human(&opened.document(), OLD_SENTENCE, text)
            .unwrap_err();
        assert_eq!(human.to_string(), TEXT_ERROR);
        let thread_id = added["threadId"].as_str().unwrap();
        assert_eq!(
            comments(&server)
                .reply_human(thread_id, text)
                .unwrap_err()
                .to_string(),
            TEXT_ERROR
        );
    }
    let thread = only_thread(&client).await?;
    assert_eq!(thread["comments"].as_array().unwrap().len(), 1);

    let longest = "あ".repeat(5000);
    let accepted = add_comment(&client, &opened.path(), "三", &longest).await?;
    assert!(accepted["threadId"].is_string());
    let threads = list(&client, json!({})).await?;
    assert_eq!(threads.len(), 2);
    assert_eq!(threads[1]["comments"][0]["text"], longest.as_str());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_010_thread_id_must_be_an_existing_string() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let client = server.connect_as("claude-code").await?;
    for tool in ["reply_comment", "resolve_comment"] {
        for thread_id in [None, Some(json!(1)), Some(json!(""))] {
            let mut arguments = json!({"text": "返信"});
            if let Some(thread_id) = thread_id {
                arguments["threadId"] = thread_id;
            }
            let result = call(&client, tool, arguments).await?;
            assert_eq!(
                error_text(&result),
                "INVALID_ARGUMENT: threadId は list_comments が返した文字列で指定してください。",
                "{tool}"
            );
        }
        let result = call(
            &client,
            tool,
            json!({"threadId": "thread-999", "text": "返信"}),
        )
        .await?;
        assert_eq!(
            error_text(&result),
            "THREAD_NOT_FOUND: thread-999 はありません。list_comments で今のスレッドを確かめてください。",
            "{tool}"
        );
    }
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_011_list_comments_checks_path_and_include_resolved() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let client = server.connect_as("claude-code").await?;

    assert_eq!(
        structured(&call(&client, "list_comments", json!({})).await?),
        json!({"threads": []})
    );
    let not_open = call(&client, "list_comments", json!({"path": "/Users/u/c.md"})).await?;
    assert!(
        error_text(&not_open).starts_with("NOT_OPEN: "),
        "{not_open:?}"
    );
    let bad = call(&client, "list_comments", json!({"includeResolved": "yes"})).await?;
    assert_eq!(
        error_text(&bad),
        "INVALID_ARGUMENT: includeResolved は true か false で指定してください。"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_012_threads_are_ordered_by_document_then_range() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = Opened::new(&server, "a.md", "一\n二\n三\n", true)?;
    let b = Opened::new(&server, "b.md", "B\n", true)?;
    let client = server.connect_as("claude-code").await?;
    let b1 = add_comment(&client, &b.path(), "B", "B1").await?["threadId"].clone();
    let a2 = add_comment(&client, &a.path(), "三", "A2").await?["threadId"].clone();
    let a1 = add_comment(&client, &a.path(), "一", "A1").await?["threadId"].clone();
    let a3 = add_comment(&client, &a.path(), "二", "A3").await?["threadId"].clone();
    structured(
        &call(
            &client,
            "replace_text",
            json!({"path": a.path(), "oldText": "二", "newText": ""}),
        )
        .await?,
    );

    let ids = |threads: Vec<Value>| -> Vec<Value> {
        threads.into_iter().map(|t| t["threadId"].clone()).collect()
    };
    assert_eq!(
        ids(list(&client, json!({})).await?),
        [a1, a2, a3, b1.clone()]
    );
    assert_eq!(ids(list(&client, json!({"path": b.path()})).await?), [b1]);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_013_add_comment_works_on_a_table_document() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let content = "名前,数\nりんご,3\n";
    let opened = Opened::new(&server, "a.csv", content, true)?;
    let client = server.connect_as("claude-code").await?;

    let added = add_comment(&client, &opened.path(), "りんご", "数を確かめて").await?;

    assert_eq!(added["startLine"], 2);
    assert_eq!(added["endLine"], 2);
    assert_eq!(only_thread(&client).await?["currentText"], "りんご");
    assert_eq!(opened.document().content(), content);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_014_human_operations_are_events_in_order() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let opened = Opened::new(&server, "a.md", CONTENT, true)?;
    let mut stream = open_events(&server, &[]).await?;
    let comments = comments(&server);

    let added = comments.add_human(&opened.document(), OLD_SENTENCE, "ここを見て")?;
    let id = added.thread.thread_id.as_str();
    comments.reply_human(id, "返信")?;
    comments.resolve_human(id)?;
    comments.reopen_human(id)?;

    let mut kinds = Vec::new();
    let mut data = Vec::new();
    for _ in 0..4 {
        let event = stream.event(WITHIN).await?;
        kinds.push(event.event.clone().unwrap());
        data.push(event.json());
    }
    assert_eq!(
        kinds,
        [
            "comment.added",
            "comment.replied",
            "comment.resolved",
            "comment.reopened"
        ]
    );
    assert_eq!(data[2]["thread"]["state"], "resolved");
    assert_eq!(data[2]["commentId"], Value::Null);
    assert_eq!(data[3]["thread"]["state"], "open");
    assert_eq!(data[3]["thread"]["resolvedAt"], Value::Null);
    assert_eq!(data[3]["commentId"], Value::Null);

    comments.resolve_human(id)?;
    comments.resolve_human(id)?;
    let event = stream.event(WITHIN).await?;
    assert_eq!(event.event.as_deref(), Some("comment.resolved"));
    assert_eq!(data_lines(&mut stream, QUIET).await?, Vec::<String>::new());

    comments.reply_human(id, "やはり")?;
    let event = stream.event(WITHIN).await?;
    assert_eq!(event.event.as_deref(), Some("comment.replied"));
    assert_eq!(event.json()["thread"]["state"], "open");
    assert_eq!(data_lines(&mut stream, QUIET).await?, Vec::<String>::new());
    server.stop().await
}

#[tokio::test]
async fn comment_015_comment_events_are_replayed_only_with_last_event_id() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let opened = Opened::new(&server, "a.md", CONTENT, true)?;
    let comments = comments(&server);

    comments.add_human(&opened.document(), OLD_SENTENCE, "つなぐ前")?;
    let mut stream = open_events(&server, &[]).await?;
    assert_eq!(data_lines(&mut stream, QUIET).await?, Vec::<String>::new());

    comments.add_human(&opened.document(), 0..1, "つないでいる間")?;
    let seen = stream.event(WITHIN).await?;
    let n = seen.id.clone().expect("番号がある");
    drop(stream);

    let added = comments.add_human(&opened.document(), 6..7, "切ったあと")?;
    let mut again = open_events(&server, &[("Last-Event-ID", n.as_str())]).await?;
    let event = again.event(WITHIN).await?;
    assert_eq!(event.event.as_deref(), Some("comment.added"));
    assert_eq!(
        event.json()["thread"]["threadId"],
        added.thread.thread_id.as_str()
    );
    server.stop().await
}

#[tokio::test]
async fn comment_016_an_empty_range_is_refused() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let opened = Opened::new(&server, "a.md", CONTENT, true)?;
    let client = server.connect_as("claude-code").await?;
    let mut stream = open_events(&server, &[]).await?;

    let error = comments(&server)
        .add_human(&opened.document(), 2..2, "空")
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        "INVALID_ARGUMENT: コメントを付ける範囲を 1 文字以上選んでください。"
    );
    assert_eq!(
        list(&client, json!({"includeResolved": true})).await?,
        Vec::<Value>::new()
    );
    assert_eq!(data_lines(&mut stream, QUIET).await?, Vec::<String>::new());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn comment_017_threads_survive_saving_and_save_as() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    fs::create_dir(server.dir().join("y"))?;
    let opened = Opened::new(&server, "x/a.md", CONTENT, false)?;
    let client = server.connect_as("claude-code").await?;
    add_comment(&client, &opened.path(), "古い文", "言い換えたい").await?;
    let before = only_thread(&client).await?;

    opened.type_at(0, "前\n")?;
    opened.windows.save(&opened.window.label)?;
    assert_eq!(fs::read_to_string(&opened.path)?, format!("前\n{CONTENT}"));
    let saved = only_thread(&client).await?;
    assert_eq!(saved["threadId"], before["threadId"]);
    assert_eq!(saved["currentText"], "古い文");

    fs::remove_file(&opened.path)?;
    opened.windows.check_file(&opened.window.label);
    assert!(
        opened
            .windows
            .save_status(&opened.window.label)
            .is_some_and(|status| status.missing)
    );
    let b = server.dir().join("y/b.md");
    opened
        .windows
        .save_as(&server.registry, &opened.window.label, &b)?;

    let moved = only_thread(&client).await?;
    assert_eq!(moved["path"], path_str(&b));
    assert_eq!(moved["threadId"], before["threadId"]);
    assert_eq!(moved["documentId"], before["documentId"]);
    assert_eq!(moved["currentText"], "古い文");
    assert!(!Path::new(&opened.path).exists());
    client.cancel().await?;
    server.stop().await
}
