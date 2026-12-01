//! 受け入れテスト: `docs/spec/chat.md` のメッセージ・受け取り・履歴・チャットの MCP のツール・イベントの流れ。
//!
//! 次のように読み替える。
//!
//! - 「人が送る」: 画面から送る入口（IPC のコマンド `chat_send`。`src-tauri/src/commands/chat.rs`）がすることを
//!   本体の関数で行う。最後に前面にあった文書のウィンドウの選んでいるタブ（`chat::focused_document`）と、開いている
//!   文書（`ChatContext::capture`）を手がかりにして `Chat::send_human` を呼ぶ
//! - 「エージェントに知らせる」（Cmd+Shift+Enter）: 画面が選んでいるタブの文書の ID とエディタで選んでいる範囲を作って
//!   送る入口（IPC のコマンド `chat_notify`）がすることを本体の関数で行う。押した文書のウィンドウの選んでいるタブを
//!   手がかりにして `Chat::notify_human` を呼ぶ。範囲の行と列（後ろ向きの選択を含む）を画面がエディタから作ることは
//!   `src/chat/notify.test.ts` と `e2e/chat.spec.ts` で確かめる
//! - 「開く」「タブを選ぶ」「タブを閉じる」: `tabs.rs` の受け入れテストと同じく `DocumentWindows`・`Tabs` で行う
//! - 「差し替えた時計」: `ManualClock`。時刻と 15 秒・10 分は実時間を待たずに時計を進める
//! - 「`/events` につなぐ」「`curl -N`」: 本体の HTTP に実際につなぐ `EventStream`
//! - 「相手が消え、本体がまだ知らない接続」: `TestServer::serve_cuttable` の待ち受けにつなぎ、`Cuttable::cut` で
//!   読み込みを止めて書き込みを失敗させる（本物の RST は本体が読み込みですぐに気づくので、その間を作れない）
//! - 「1 秒以内」: 1 秒のあいだに届くのを待つ。「届かない」は短い時間（`QUIET`）待って届かないことで確かめる

use std::{path::Path, sync::MutexGuard, time::Duration};

use serde_json::{Value, json};
use with_editor_core::{
    chat::{
        Author, ChatContext, ChatMessage, ChatNotice, ChatSelection, NotifyError, TextError,
        focused_document,
    },
    clock::ManualClock,
    closing::Step,
    document::Registry,
    mcp::McpOptions,
    server::McpServerController,
    session::SessionEvent,
    settings::FILE_NAME,
    sync::DocumentWindows,
    tabs::Tabs,
};

use crate::support::{
    Client, Closer, EventStream, FakeWindow, SharedTabs, TOKEN, TestServer, call, client_info,
    connect_url, error_text, eventually, free_port, structured, watch_selection,
};

/// 「1 秒以内」。
const WITHIN: Duration = Duration::from_secs(1);

/// 「届かない」を確かめるのに待つ時間。
const QUIET: Duration = Duration::from_millis(300);

/// SPEC の例の時刻。
const START: &str = "2026-11-29T10:15:30+09:00";

/// 文書のウィンドウとそのタブ（本体の 2 つの状態）。
struct App {
    windows: DocumentWindows,
    tabs: SharedTabs,
    opened: Vec<FakeWindow>,
}

impl App {
    fn new() -> Self {
        Self {
            windows: DocumentWindows::new(),
            tabs: SharedTabs::default(),
            opened: Vec::new(),
        }
    }

    fn tabs(&self) -> MutexGuard<'_, Tabs> {
        self.tabs.lock().unwrap()
    }

    /// `path` を開き（Cmd+O）、最後に前面にあった文書のウィンドウのタブに置いて選ぶ。文書の ID を返す。
    fn open(&mut self, server: &TestServer, path: &Path) -> anyhow::Result<String> {
        let window = FakeWindow::open(&self.windows, server, path)?;
        watch_selection(server, &self.tabs, &self.windows);
        self.tabs().place(&window.label);
        let id = window.label.clone();
        self.opened.push(window);
        Ok(id)
    }

    /// `path` を開き、新しい文書のウィンドウのタブに置く。文書の ID を返す。
    fn open_in_new_window(&mut self, server: &TestServer, path: &Path) -> anyhow::Result<String> {
        let window = FakeWindow::open(&self.windows, server, path)?;
        watch_selection(server, &self.tabs, &self.windows);
        self.tabs().place_in_new_window(&window.label);
        let id = window.label.clone();
        self.opened.push(window);
        Ok(id)
    }

    /// 変更のない文書 `document` のタブを閉じる（Cmd+W）。
    fn close_tab(&mut self, registry: &Registry, document: &str) {
        let step = Closer::new(&self.windows, registry, &[document]).next();
        assert_eq!(step, Step::Close);
        self.tabs().close(document).expect("タブがある");
    }

    /// 人がアプリから `text` を送る（IPC のコマンド `chat_send` と同じ手順）。
    fn send(&self, server: &TestServer, text: &str) -> Result<ChatMessage, TextError> {
        let context = ChatContext::capture(
            &server.registry,
            &self.windows,
            focused_document(&self.tabs()),
        );
        server.mcp.chat().send_human(text, context)
    }

    /// 人が文書のウィンドウの選んでいるタブ `document` で「エージェントに知らせる」を押す（IPC のコマンド
    /// `chat_notify` と同じ手順）。`selection` は画面がエディタで選んでいる範囲から作ったもの。
    fn notify(
        &self,
        server: &TestServer,
        document: &str,
        selection: Option<ChatSelection>,
    ) -> Result<ChatMessage, NotifyError> {
        let context =
            ChatContext::capture(&server.registry, &self.windows, Some(document.to_owned()));
        server.mcp.chat().notify_human(document, selection, context)
    }
}

/// 選んでいる範囲（画面が作るもの）。
fn selection(start: (usize, usize), end: (usize, usize), text: Option<&str>) -> ChatSelection {
    ChatSelection {
        start_line: start.0,
        start_column: start.1,
        end_line: end.0,
        end_column: end.1,
        text: text.map(str::to_owned),
    }
}

async fn read_chat(client: &Client, arguments: Value) -> anyhow::Result<Value> {
    Ok(structured(
        &call(client, "read_chat_messages", arguments).await?,
    ))
}

async fn list_documents(client: &Client) -> anyhow::Result<Vec<Value>> {
    Ok(
        structured(&call(client, "list_documents", json!({})).await?)["documents"]
            .as_array()
            .unwrap()
            .clone(),
    )
}

/// RFC 3339 の時差付きの時刻か。
fn is_rfc3339_with_offset(value: &Value) -> bool {
    value.as_str().is_some_and(|text| {
        chrono::DateTime::parse_from_rfc3339(text).is_ok() && !text.ends_with('Z')
    })
}

/// `wait` のあいだに届いた `data: ` で始まる行（`grep --line-buffered "^data: "` に当たる）。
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

/// `/events` につなぎ、200 と最初の `retry: 3000` を確かめる。
async fn open_events(server: &TestServer, extra: &[(&str, &str)]) -> anyhow::Result<EventStream> {
    let mut stream = EventStream::open(server, TOKEN, extra).await?;
    anyhow::ensure!(stream.status == 200, "/events の応答: {}", stream.status);
    anyhow::ensure!(stream.expect_line(WITHIN).await? == "retry: 3000");
    anyhow::ensure!(stream.expect_line(WITHIN).await?.is_empty());
    Ok(stream)
}

#[tokio::test]
async fn chat_001_message_has_text_author_open_documents_focus_and_times() -> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let mut app = App::new();
    let a = server.write("a.md", "# A\n")?;
    let b = server.write("b.md", "# B\n")?;
    let a_id = app.open(&server, &a)?;
    let b_id = app.open(&server, &b)?;
    assert_eq!(
        focused_document(&app.tabs()).as_deref(),
        Some(b_id.as_str())
    );
    let client = server.connect().await?;
    let listed = list_documents(&client).await?;

    let sent = app.send(&server, "この節を直して").unwrap();

    let read = read_chat(&client, json!({})).await?;
    let messages = read["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    let message = &messages[0];
    assert_eq!(message["text"], "この節を直して");
    assert_eq!(message["author"], json!({"kind": "human"}));
    // 同じ時点の list_documents は b.md を選んでいる（active・focused）。
    assert_eq!(listed[0]["active"], false);
    assert_eq!(listed[0]["focused"], false);
    assert_eq!(listed[1]["active"], true);
    assert_eq!(listed[1]["focused"], true);
    let expected: Vec<Value> = listed
        .iter()
        .zip([&a_id, &b_id])
        .map(|(document, id)| {
            let mut document = document.clone();
            let object = document.as_object_mut().unwrap();
            for key in ["version", "active", "focused"] {
                object.remove(key);
            }
            document["documentId"] = json!(id);
            document
        })
        .collect();
    assert_eq!(message["openDocuments"], json!(expected));
    for document in message["openDocuments"].as_array().unwrap() {
        for key in ["version", "active", "focused"] {
            assert!(document.get(key).is_none(), "{key}: {document}");
        }
    }
    assert_eq!(message["openDocuments"][0]["name"], "a.md");
    assert_eq!(message["openDocuments"][1]["name"], "b.md");
    assert_eq!(message["focusedDocumentId"], json!(b_id));
    assert_eq!(message["messageId"], json!(sent.message_id));
    assert!(is_rfc3339_with_offset(&message["sentAt"]), "{message}");
    assert!(is_rfc3339_with_offset(&message["receivedAt"]), "{message}");
    assert_eq!(read["hasMore"], false);

    let again = read_chat(&client, json!({})).await?;
    assert_eq!(again["messages"], json!([]));
    assert_eq!(again["hasMore"], false);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_002_sent_at_and_received_at_follow_the_clock() -> anyhow::Result<()> {
    let clock = ManualClock::at("2026-11-29T10:15:30+09:00");
    let server = TestServer::start_with_clock(&clock).await?;
    let app = App::new();
    let client = server.connect().await?;
    app.send(&server, "見て").unwrap();

    clock.set_rfc3339("2026-11-29T10:16:00+09:00");
    let read = read_chat(&client, json!({})).await?;
    let message = &read["messages"][0];
    assert_eq!(message["sentAt"], "2026-11-29T10:15:30+09:00");
    assert_eq!(message["receivedAt"], "2026-11-29T10:16:00+09:00");

    clock.set_rfc3339("2026-11-29T10:20:00+09:00");
    let again = read_chat(&client, json!({"includeReceived": true})).await?;
    assert_eq!(
        again["messages"][0]["receivedAt"],
        "2026-11-29T10:16:00+09:00"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_003_text_is_normalized_and_blank_or_too_long_is_rejected() -> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let app = App::new();
    let client = server.connect().await?;

    let sent = app.send(&server, "\r\n  直して\r\n").unwrap();
    assert_eq!(sent.text, "直して");
    assert_eq!(app.send(&server, "  \n "), Err(TextError::Empty));
    assert_eq!(
        app.send(&server, &"あ".repeat(10001)),
        Err(TextError::TooLong(10001))
    );

    let read = read_chat(&client, json!({"includeReceived": true})).await?;
    let texts: Vec<&str> = read["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["text"].as_str().unwrap())
        .collect();
    assert_eq!(texts, ["直して"]);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_004_without_open_documents_context_is_empty_and_null() -> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let app = App::new();
    let client = server.connect().await?;

    app.send(&server, "見て").unwrap();

    let message = read_chat(&client, json!({})).await?["messages"][0].clone();
    assert_eq!(message["openDocuments"], json!([]));
    assert_eq!(message["focusedDocumentId"], Value::Null);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_005_closing_a_tab_keeps_the_message_and_its_snapshot() -> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let mut app = App::new();
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    app.open(&server, &a)?;
    let b_id = app.open(&server, &b)?;
    let client = server.connect().await?;
    let sent = app.send(&server, "見て").unwrap();
    let snapshot = serde_json::to_value(&sent)?["openDocuments"][1].clone();
    assert_eq!(snapshot["documentId"], json!(b_id));

    app.close_tab(&server.registry, &b_id);
    assert_eq!(list_documents(&client).await?.len(), 1);

    let read = read_chat(&client, json!({"includeReceived": true})).await?;
    let message = &read["messages"][0];
    assert_eq!(message["messageId"], json!(sent.message_id));
    assert_eq!(message["openDocuments"][1], snapshot);
    assert_eq!(message["focusedDocumentId"], json!(b_id));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_006_more_than_a_hundred_unreceived_messages_are_read_in_pages() -> anyhow::Result<()>
{
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let app = App::new();
    let client = server.connect().await?;
    for i in 1..=101 {
        app.send(&server, &i.to_string()).unwrap();
    }

    let first = read_chat(&client, json!({})).await?;
    let texts: Vec<&str> = first["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["text"].as_str().unwrap())
        .collect();
    let expected: Vec<String> = (1..=100).map(|i| i.to_string()).collect();
    assert_eq!(texts, expected);
    assert_eq!(first["hasMore"], true);

    let second = read_chat(&client, json!({})).await?;
    assert_eq!(second["messages"].as_array().unwrap().len(), 1);
    assert_eq!(second["messages"][0]["text"], "101");
    assert_eq!(second["hasMore"], false);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_007_agent_reply_is_in_the_history_but_not_unreceived() -> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let mut app = App::new();
    let a = server.write("a.md", "一\n")?;
    app.open(&server, &a)?;
    let client = server.connect_as("claude-code").await?;
    let before = list_documents(&client).await?;

    let posted =
        structured(&call(&client, "post_chat_message", json!({"text": "直しました"})).await?);

    assert!(posted["messageId"].as_str().unwrap().starts_with("msg-"));
    assert!(is_rfc3339_with_offset(&posted["sentAt"]));
    let all = read_chat(&client, json!({"includeReceived": true})).await?;
    assert_eq!(
        all["messages"],
        json!([{
            "messageId": posted["messageId"],
            "author": {"kind": "agent", "name": "claude-code"},
            "text": "直しました",
            "sentAt": posted["sentAt"],
            "openDocuments": null,
            "focusedDocumentId": null,
            "selection": null,
            "receivedAt": null,
        }])
    );
    assert_eq!(read_chat(&client, json!({})).await?["messages"], json!([]));
    assert_eq!(list_documents(&client).await?, before);
    let document = server.registry.find(&a).unwrap();
    assert_eq!(document.content(), "一\n");
    assert!(document.lock().agent_edits().is_empty());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_008_wrong_inputs_are_invalid_argument() -> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let client = server.connect().await?;

    let blank = call(&client, "post_chat_message", json!({"text": "  "})).await?;
    assert_eq!(
        error_text(&blank),
        "INVALID_ARGUMENT: text は空でない文字列で指定してください。"
    );
    let long = call(
        &client,
        "post_chat_message",
        json!({"text": "あ".repeat(10001)}),
    )
    .await?;
    assert_eq!(
        error_text(&long),
        "INVALID_ARGUMENT: text は 10000 文字までにしてください（10001 文字）。"
    );
    let flag = call(
        &client,
        "read_chat_messages",
        json!({"includeReceived": "yes"}),
    )
    .await?;
    assert_eq!(
        error_text(&flag),
        "INVALID_ARGUMENT: includeReceived は true か false で指定してください。"
    );
    assert_eq!(
        read_chat(&client, json!({"includeReceived": true})).await?["messages"],
        json!([])
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_009_events_stream_delivers_a_human_message_and_marks_it_received()
-> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let app = App::new();
    let client = server.connect().await?;
    let mut stream = EventStream::open(&server, TOKEN, &[]).await?;
    assert_eq!(stream.status, 200);
    assert_eq!(
        stream.header("content-type"),
        Some("text/event-stream; charset=utf-8")
    );
    assert_eq!(stream.header("cache-control"), Some("no-cache"));
    assert_eq!(stream.expect_line(WITHIN).await?, "retry: 3000");

    let sent = app.send(&server, "見て").unwrap();

    let event = stream.event(WITHIN).await?;
    assert_eq!(event.event.as_deref(), Some("chat.message"));
    let data = event.json();
    assert_eq!(
        data["eventId"].to_string(),
        event.id.clone().expect("id: の行")
    );
    assert_eq!(data["type"], "chat.message");
    assert_eq!(data["message"]["messageId"], json!(sent.message_id));
    assert_eq!(read_chat(&client, json!({})).await?["messages"], json!([]));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_010_curl_and_grep_get_one_data_line_and_replies_are_not_streamed()
-> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let mut app = App::new();
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    app.open(&server, &a)?;
    let b_id = app.open(&server, &b)?;
    let client = server.connect_as("claude-code").await?;
    // curl -N -H "Authorization: Bearer {トークン}" http://127.0.0.1:{ポート}/events と同じ要求。
    let host = format!("127.0.0.1:{}", server.port());
    let authorization = format!("Bearer {TOKEN}");
    let mut curl = EventStream::connect(
        server.addr(),
        &[
            ("Host", host.as_str()),
            ("User-Agent", "curl/8.7.1"),
            ("Accept", "*/*"),
            ("Authorization", authorization.as_str()),
        ],
    )
    .await?;
    assert_eq!(curl.status, 200);
    assert_eq!(data_lines(&mut curl, QUIET).await?, Vec::<String>::new());

    app.send(&server, "見て").unwrap();

    let lines = data_lines(&mut curl, WITHIN).await?;
    assert_eq!(lines.len(), 1, "{lines:?}");
    let data: Value = serde_json::from_str(lines[0].strip_prefix("data: ").unwrap())?;
    assert_eq!(data["type"], "chat.message");
    assert_eq!(data["message"]["text"], "見て");
    assert_eq!(data["message"]["focusedDocumentId"], json!(b_id));

    call(&client, "post_chat_message", json!({"text": "直しました"})).await?;
    let all = read_chat(&client, json!({"includeReceived": true})).await?;
    let last = all["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["text"], "直しました");
    assert_eq!(last["author"]["name"], "claude-code");
    assert_eq!(data_lines(&mut curl, QUIET).await?, Vec::<String>::new());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_011_unreceived_messages_are_replayed_and_last_event_id_resumes() -> anyhow::Result<()>
{
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let app = App::new();
    let first = app.send(&server, "一").unwrap();
    let second = app.send(&server, "二").unwrap();

    let mut stream = open_events(&server, &[]).await?;
    let one = stream.event(WITHIN).await?;
    let two = stream.event(WITHIN).await?;
    assert_eq!(one.id.as_deref(), Some("1"));
    assert_eq!(one.json()["message"]["messageId"], json!(first.message_id));
    assert_eq!(two.id.as_deref(), Some("2"));
    assert_eq!(two.json()["message"]["messageId"], json!(second.message_id));
    for i in 3..=5 {
        app.send(&server, &i.to_string()).unwrap();
        assert_eq!(stream.event(WITHIN).await?.id, Some(i.to_string()));
    }
    drop(stream);
    app.send(&server, "6").unwrap();
    app.send(&server, "7").unwrap();

    let mut resumed = open_events(&server, &[("Last-Event-ID", "5")]).await?;
    let six = resumed.event(WITHIN).await?;
    let seven = resumed.event(WITHIN).await?;
    assert_eq!(six.id.as_deref(), Some("6"));
    assert_eq!(six.json()["message"]["text"], "6");
    assert_eq!(seven.id.as_deref(), Some("7"));
    assert_eq!(data_lines(&mut resumed, QUIET).await?, Vec::<String>::new());
    server.stop().await
}

#[tokio::test]
async fn chat_012_ping_comes_after_fifteen_seconds() -> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let mut stream = open_events(&server, &[]).await?;

    clock.advance(Duration::from_secs(14));
    assert_eq!(stream.line(QUIET).await?, None);

    clock.advance(Duration::from_secs(1));
    assert_eq!(stream.expect_line(WITHIN).await?, ": ping");
    assert_eq!(stream.expect_line(WITHIN).await?, "");
    server.stop().await
}

#[tokio::test]
async fn chat_013_seventeenth_connection_is_503_until_one_is_closed() -> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let mut streams = Vec::new();
    for _ in 0..16 {
        streams.push(open_events(&server, &[]).await?);
    }

    let host = format!("127.0.0.1:{}", server.port());
    let authorization = format!("Bearer {TOKEN}");
    let refused = server
        .http(
            "GET",
            "/events",
            &[("Host", &host), ("Authorization", &authorization)],
            "",
        )
        .await?;
    assert_eq!(refused.status, 503);
    assert_eq!(refused.body, "Too Many Connections");

    drop(streams.pop());
    // 切れたことは、次に書いたとき（15 秒ごとの `: ping`）に本体が知る。
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        clock.advance(Duration::from_secs(15));
        if eventually(Duration::from_millis(200), || {
            server.mcp.chat().connection_count() < 16
        })
        .await
        {
            break;
        }
        anyhow::ensure!(
            tokio::time::Instant::now() < deadline,
            "切った接続が残っている"
        );
    }
    let again = EventStream::open(&server, TOKEN, &[]).await?;
    assert_eq!(again.status, 200);
    server.stop().await
}

/// `port`・`token` の設定ファイルで、時計を差し替えて始めた MCP サーバ。
async fn controller(
    dir: &tempfile::TempDir,
    port: u16,
    token: &str,
    clock: &ManualClock,
) -> anyhow::Result<McpServerController> {
    std::fs::write(
        dir.path().join(FILE_NAME),
        json!({"port": port, "token": token}).to_string(),
    )?;
    Ok(McpServerController::start_with_options(
        Registry::new(),
        dir.path().join(FILE_NAME),
        McpOptions {
            clock: std::sync::Arc::new(clock.clone()),
            ..McpOptions::default()
        },
    )
    .await?)
}

fn loopback(port: u16) -> std::net::SocketAddr {
    std::net::SocketAddr::from(([127, 0, 0, 1], port))
}

#[tokio::test]
async fn chat_014_regenerating_the_token_or_changing_the_port_cuts_connections()
-> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let dir = tempfile::tempdir()?;
    let old_token = "ef".repeat(32);
    let port = free_port();
    let controller = controller(&dir, port, &old_token, &clock).await?;
    let mut stream = EventStream::open_at(loopback(port), &old_token, &[]).await?;
    assert_eq!(stream.status, 200);

    let new_token = controller.regenerate_token().await?;

    assert!(stream.closed_within(WITHIN).await, "トークンで切れる");
    let old = EventStream::open_at(loopback(port), &old_token, &[]).await?;
    assert_eq!(old.status, 401);
    let mut current = EventStream::open_at(loopback(port), &new_token, &[]).await?;
    assert_eq!(current.status, 200);

    let new_port = free_port();
    controller.change_port(&new_port.to_string()).await?;

    assert!(current.closed_within(WITHIN).await, "ポートで切れる");
    let moved = EventStream::open_at(loopback(new_port), &new_token, &[]).await?;
    assert_eq!(moved.status, 200);
    drop(moved);
    controller.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn chat_015_events_connection_is_not_a_session_and_has_no_idle_timeout() -> anyhow::Result<()>
{
    let clock = ManualClock::at(START);
    // SPEC の「10 分」のセッションの時間切れは、短いリクエストのない時間に読み替える。
    let server = TestServer::start_with_options(McpOptions {
        idle_timeout: Duration::from_millis(300),
        clock: std::sync::Arc::new(clock.clone()),
    })
    .await?;
    let app = App::new();
    let mut stream = open_events(&server, &[]).await?;

    let client = connect_url(
        &format!("http://127.0.0.1:{}/mcp", server.port()),
        TOKEN,
        client_info("claude-code"),
    )
    .await?;
    assert_eq!(server.session_names(), ["claude-code"]);

    assert!(
        eventually(Duration::from_secs(5), || server
            .mcp
            .sessions()
            .list()
            .is_empty())
        .await,
        "MCP のセッションは時間切れで終わる"
    );
    clock.advance(Duration::from_secs(10 * 60));
    assert_eq!(server.mcp.chat().connection_count(), 1);
    let sent = app.send(&server, "見て").unwrap();
    let event = loop {
        let event = stream.event(WITHIN).await?;
        if event.event.as_deref() == Some("chat.message") {
            break event;
        }
    };
    assert_eq!(event.json()["message"]["messageId"], json!(sent.message_id));
    drop(client);
    server.stop().await
}

#[tokio::test]
async fn chat_016_event_written_to_a_dead_connection_is_not_received() -> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let app = App::new();
    let client = server.connect().await?;
    let cuttable = server.serve_cuttable().await?;
    let mut stream = EventStream::open_at(cuttable.addr(), TOKEN, &[]).await?;
    assert_eq!(stream.status, 200);
    assert_eq!(stream.expect_line(WITHIN).await?, "retry: 3000");
    assert_eq!(server.mcp.chat().connection_count(), 1);

    // 相手が消えた。本体は書き込みでしか切れたことを知らないので、接続はまだ残っている。
    cuttable.cut();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(server.mcp.chat().connection_count(), 1);
    let sent = app.send(&server, "見て").unwrap();
    assert!(
        eventually(Duration::from_secs(5), || server
            .mcp
            .chat()
            .connection_count()
            == 0)
        .await,
        "書けなかった接続は外れる"
    );
    drop(stream);
    let history = server.mcp.chat().messages();
    assert_eq!(history.len(), 1);
    assert_eq!(
        history[0].received_at, None,
        "書けなかったので受け取り済みでない"
    );

    let mut again = open_events(&server, &[]).await?;
    let event = again.event(WITHIN).await?;
    assert_eq!(event.event.as_deref(), Some("chat.message"));
    assert_eq!(event.json()["message"]["messageId"], json!(sent.message_id));
    assert!(
        eventually(WITHIN, || server.mcp.chat().messages()[0]
            .received_at
            .is_some())
        .await
    );
    assert_eq!(read_chat(&client, json!({})).await?["messages"], json!([]));
    client.cancel().await?;
    server.stop().await
}

// ---- チャットの欄（CHAT-018・CHAT-021・CHAT-023・CHAT-024・CHAT-029・CHAT-035）の本体の側 ----
//
// 画面に知らせること（`Chat::subscribe` の `ChatNotice`、`Sessions::subscribe` の `SessionEvent`）と、そのときの
// 本体の状態で確かめる。知らせを受けて画面がどう出すかは `e2e/chat.spec.ts` で確かめる。

/// 「0.5 秒以内」。
const NOTICE_WITHIN: Duration = Duration::from_millis(500);

/// `wait` のあいだに届いた知らせのうち、`matches` に合う最初のもの。
async fn notice_within<T: Clone>(
    receiver: &mut tokio::sync::broadcast::Receiver<T>,
    wait: Duration,
    mut matches: impl FnMut(&T) -> bool,
) -> Option<T> {
    tokio::time::timeout(wait, async {
        loop {
            match receiver.recv().await {
                Ok(notice) if matches(&notice) => return Some(notice),
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
            }
        }
    })
    .await
    .ok()
    .flatten()
}

#[tokio::test]
async fn chat_018_sent_message_is_unreceived_and_read_marks_it_received_within_half_a_second()
-> anyhow::Result<()> {
    let clock = ManualClock::at("2026-11-29T10:15:30+09:00");
    let server = TestServer::start_with_clock(&clock).await?;
    let app = App::new();
    let client = server.connect().await?;
    let mut notices = server.mcp.chat().subscribe();

    let sent = app.send(&server, "直して").unwrap();

    let added = notice_within(
        &mut notices,
        NOTICE_WITHIN,
        |n| matches!(n, ChatNotice::Added(m) if m.message_id == sent.message_id),
    )
    .await;
    let Some(ChatNotice::Added(added)) = added else {
        panic!("送ったメッセージが画面に知らされない");
    };
    assert_eq!(added.author, Author::Human);
    assert_eq!(added.text, "直して");
    assert_eq!(added.sent_at, "2026-11-29T10:15:30+09:00");
    assert_eq!(added.received_at, None, "送った直後は未受け取り");

    clock.advance(Duration::from_secs(30));
    read_chat(&client, json!({})).await?;

    let received = notice_within(
        &mut notices,
        NOTICE_WITHIN,
        |n| matches!(n, ChatNotice::Received { message_id, .. } if *message_id == sent.message_id),
    )
    .await;
    let Some(ChatNotice::Received { received_at, .. }) = received else {
        panic!("read_chat_messages のあと 0.5 秒以内に受け取り済みが知らされない");
    };
    assert_eq!(received_at, "2026-11-29T10:16:00+09:00");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_021_agent_reply_at_nine_oh_five_is_notified_without_receipt_or_context()
-> anyhow::Result<()> {
    let clock = ManualClock::at("2026-11-29T09:05:00+09:00");
    let server = TestServer::start_with_clock(&clock).await?;
    let client = server.connect_as("claude-code").await?;
    let mut notices = server.mcp.chat().subscribe();

    let posted =
        structured(&call(&client, "post_chat_message", json!({"text": "直しました"})).await?);

    let added = notice_within(
        &mut notices,
        NOTICE_WITHIN,
        |n| matches!(n, ChatNotice::Added(m) if json!(m.message_id) == posted["messageId"]),
    )
    .await;
    let Some(ChatNotice::Added(message)) = added else {
        panic!("エージェントのメッセージが 0.5 秒以内に画面に知らされない");
    };
    assert_eq!(
        message.author,
        Author::Agent {
            name: "claude-code".to_owned()
        }
    );
    assert_eq!(message.text, "直しました");
    assert_eq!(message.sent_at, "2026-11-29T09:05:00+09:00");
    assert_eq!(message.open_documents, None, "手がかりはない");
    assert_eq!(message.focused_document_id, None);
    assert_eq!(message.received_at, None, "受け取りの対象ではない");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_035_message_from_a_window_panel_points_at_that_windows_selected_tab()
-> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let mut app = App::new();
    let a = server.write("a.md", "# A\n")?;
    let b = server.write("b.md", "# B\n")?;
    let c = server.write("c.md", "# C\n")?;
    // 文書のウィンドウ A（a.md・b.md）と B（c.md）。
    let a_id = app.open(&server, &a)?;
    let b_id = app.open(&server, &b)?;
    let c_id = app.open_in_new_window(&server, &c)?;
    let window_a = app.tabs().window_of(&b_id).expect("b.md のタブ").to_owned();
    let window_b = app.tabs().window_of(&c_id).expect("c.md のタブ").to_owned();
    assert_ne!(window_a, window_b);
    assert_eq!(app.tabs().window_of(&a_id), Some(window_a.as_str()));
    app.tabs().select(&b_id);

    // A のチャットの欄から送る（送るとき、その欄のウィンドウが前面）。
    app.tabs().focused(&window_a);
    let sent = app.send(&server, "見て").unwrap();

    assert_eq!(sent.focused_document_id.as_deref(), Some(b_id.as_str()));
    let names: Vec<&str> = sent
        .open_documents
        .as_ref()
        .expect("人のメッセージには開いていた文書がある")
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(names, ["a.md", "b.md", "c.md"]);
    server.stop().await
}

#[tokio::test]
async fn chat_023_five_open_documents_and_none_are_captured_as_sent() -> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let mut app = App::new();

    let none = app.send(&server, "見て").unwrap();
    assert_eq!(none.open_documents.as_deref(), Some(&[][..]));
    assert_eq!(none.focused_document_id, None);

    let mut ids = Vec::new();
    for name in ["a.md", "b.md", "c.md", "d.md", "e.md"] {
        let path = server.write(name, "一\n")?;
        ids.push(app.open(&server, &path)?);
    }
    let window = app.tabs().window_of(&ids[4]).unwrap().to_owned();
    app.tabs().focused(&window);
    app.tabs().select(&ids[4]);

    let sent = app.send(&server, "見て").unwrap();
    let names: Vec<&str> = sent
        .open_documents
        .as_ref()
        .unwrap()
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(names, ["a.md", "b.md", "c.md", "d.md", "e.md"]);
    assert_eq!(sent.focused_document_id.as_deref(), Some(ids[4].as_str()));
    server.stop().await
}

#[tokio::test]
async fn chat_024_connections_and_sessions_are_notified_within_half_a_second() -> anyhow::Result<()>
{
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    assert!(server.mcp.sessions().list().is_empty());
    assert_eq!(server.mcp.chat().connection_count(), 0);
    let mut notices = server.mcp.chat().subscribe();

    let stream = open_events(&server, &[]).await?;
    assert!(
        notice_within(&mut notices, NOTICE_WITHIN, |n| matches!(
            n,
            ChatNotice::Connections(1)
        ))
        .await
        .is_some(),
        "/events につないで 0.5 秒以内に接続の数が知らされる"
    );
    assert_eq!(server.mcp.chat().connection_count(), 1);

    drop(stream);
    assert!(
        notice_within(&mut notices, NOTICE_WITHIN, |n| matches!(
            n,
            ChatNotice::Connections(0)
        ))
        .await
        .is_some(),
        "/events の接続を切って 0.5 秒以内に接続の数が知らされる"
    );
    assert_eq!(server.mcp.chat().connection_count(), 0);

    let mut sessions = server.mcp.sessions().subscribe();
    let session = server.start_session("claude-code").await?;
    assert!(
        notice_within(&mut sessions, NOTICE_WITHIN, |e| matches!(
            e,
            SessionEvent::Started(s) if s.id == session
        ))
        .await
        .is_some(),
        "MCP のセッションを初期化して 0.5 秒以内に知らされる"
    );
    assert_eq!(server.mcp.sessions().list().len(), 1);
    server.stop().await
}

#[tokio::test]
async fn chat_029_history_over_a_thousand_drops_the_oldest() -> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let app = App::new();
    let mut first = None;
    for i in 1..=1000 {
        let sent = app.send(&server, &format!("m-{i:04}")).unwrap();
        first.get_or_insert(sent.message_id);
    }
    assert_eq!(server.mcp.chat().messages().len(), 1000);
    let mut notices = server.mcp.chat().subscribe();

    let last = app.send(&server, "m-1001").unwrap();

    let history = server.mcp.chat().messages();
    assert_eq!(history.len(), 1000);
    assert_eq!(history[0].text, "m-0002");
    assert_eq!(history[999].message_id, last.message_id);
    assert!(
        !history
            .iter()
            .any(|m| Some(&m.message_id) == first.as_ref())
    );
    assert!(
        notice_within(&mut notices, NOTICE_WITHIN, |n| matches!(
            n,
            ChatNotice::Added(m) if m.message_id == last.message_id
        ))
        .await
        .is_some()
    );
    server.stop().await
}

#[tokio::test]
async fn chat_038_notify_agent_sends_an_empty_text_with_the_document_and_selection()
-> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let mut app = App::new();
    let a = server.write("a.md", "一\n古い文\n三\n")?;
    let a_id = app.open(&server, &a)?;
    let client = server.connect().await?;
    let before = structured(&call(&client, "read_document", json!({"documentId": a_id})).await?);
    let expected_selection =
        json!({"startLine": 2, "startColumn": 1, "endLine": 2, "endColumn": 4, "text": "古い文"});

    app.notify(
        &server,
        &a_id,
        Some(selection((2, 1), (2, 4), Some("古い文"))),
    )
    .unwrap();

    let read = read_chat(&client, json!({})).await?;
    let messages = read["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    let message = &messages[0];
    assert_eq!(message["text"], "");
    assert_eq!(message["author"], json!({"kind": "human"}));
    assert_eq!(message["focusedDocumentId"], json!(a_id));
    let open = message["openDocuments"].as_array().unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0]["documentId"], json!(a_id));
    assert_eq!(open[0]["name"], "a.md");
    assert_eq!(message["selection"], expected_selection);

    // /events につないでいる間に同じ操作をすると、1 秒以内に chat.message の data: の行が届く。
    let mut stream = open_events(&server, &[]).await?;
    app.notify(
        &server,
        &a_id,
        Some(selection((2, 1), (2, 4), Some("古い文"))),
    )
    .unwrap();
    let lines = data_lines(&mut stream, WITHIN).await?;
    assert_eq!(lines.len(), 1, "{lines:?}");
    let data: Value = serde_json::from_str(lines[0].strip_prefix("data: ").unwrap())?;
    assert_eq!(data["type"], "chat.message");
    assert_eq!(data["message"]["text"], "");
    assert_eq!(data["message"]["focusedDocumentId"], json!(a_id));
    assert_eq!(data["message"]["selection"], expected_selection);

    // チャットの欄の送る欄から送ったメッセージの selection は null。
    app.send(&server, "見て").unwrap();
    let all = read_chat(&client, json!({"includeReceived": true})).await?;
    let sent = all["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(sent["text"], "見て");
    assert!(sent.get("selection").is_some_and(Value::is_null), "{sent}");

    // 本文と版は変わらない。
    let after = structured(&call(&client, "read_document", json!({"documentId": a_id})).await?);
    assert_eq!(after["content"], before["content"]);
    assert_eq!(after["version"], before["version"]);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_039_backward_selection_cursor_only_and_over_ten_thousand_chars() -> anyhow::Result<()>
{
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let mut app = App::new();
    let a = server.write("a.md", "一\n古い文\n三\n")?;
    let a_id = app.open(&server, &a)?;
    let client = server.connect().await?;

    // 後ろ向きに選んだ範囲も、画面は前の端を start にして送る。
    app.notify(
        &server,
        &a_id,
        Some(selection((2, 1), (3, 2), Some("古い文\n三"))),
    )
    .unwrap();
    // カーソルだけ。
    app.notify(&server, &a_id, None).unwrap();
    // 10001 文字の行を全部選んだ（画面が文字を付けて送っても、本体は 10000 文字を超える文字を null にする）。
    let long = "あ".repeat(10001);
    app.notify(
        &server,
        &a_id,
        Some(selection((1, 1), (1, 10002), Some(&long))),
    )
    .unwrap();

    let read = read_chat(&client, json!({})).await?;
    let messages = read["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 3);
    assert_eq!(
        messages[0]["selection"],
        json!({"startLine": 2, "startColumn": 1, "endLine": 3, "endColumn": 2, "text": "古い文\n三"})
    );
    assert_eq!(messages[1]["text"], "");
    assert!(messages[1]["selection"].is_null(), "{}", messages[1]);
    assert_eq!(
        messages[2]["selection"],
        json!({"startLine": 1, "startColumn": 1, "endLine": 1, "endColumn": 10002, "text": null})
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn chat_041_notify_error_is_not_put_in_the_history() -> anyhow::Result<()> {
    let clock = ManualClock::at(START);
    let server = TestServer::start_with_clock(&clock).await?;
    let mut app = App::new();
    let a = server.write("a.md", "一\n古い文\n三\n")?;
    let a_id = app.open(&server, &a)?;
    let client = server.connect().await?;

    // 開いていない文書・正しくない範囲は、本体がエラーを返す（画面は「知らせられませんでした: {理由}」を出す）。
    let not_open = app.notify(&server, "doc-999", None).unwrap_err();
    assert_eq!(not_open, NotifyError::NotOpen);
    assert_eq!(not_open.to_string(), "文書が開いていません。");
    let wrong = app
        .notify(&server, &a_id, Some(selection((3, 1), (2, 1), Some("x"))))
        .unwrap_err();
    assert_eq!(wrong, NotifyError::InvalidSelection);

    let read = read_chat(&client, json!({"includeReceived": true})).await?;
    assert_eq!(read["messages"], json!([]));
    client.cancel().await?;
    server.stop().await
}
