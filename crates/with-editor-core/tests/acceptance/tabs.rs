//! 受け入れテスト: `docs/spec/app.md` の「タブ」と、タブで読み替える `files.md` の「開く」「閉じる」の本体の側。
//!
//! タブの並び・選んでいるタブ・最後に前面にあった文書のウィンドウは本体の `with_editor_core::tabs::Tabs` が持つ
//! （docs/adr/2026-11-29-tabs-address-documents-by-id.md）。ここでは次のように読み替える。
//!
//! - 「開く」（Cmd+O・新規作成）: `DocumentWindows::open` で文書を開き、その文書の ID を `Tabs::place` に置く
//! - 「タブを押す」: `Tabs::select`。「Ctrl+Tab・Cmd+Shift+]」「Ctrl+Shift+Tab・Cmd+Shift+[」: `Tabs::step`。
//!   「Cmd+数字」: `Tabs::select_number`。「次のタブを表示」を押せるか: `Tabs::can_step`
//! - 「Cmd+W」「タブの閉じるボタン」: その文書を対象にした閉じる確かめ（`closing::CloseFlow`）を [`Closer`] で進め、
//!   閉じてよいと決まったら `Tabs::close`。ダイアログのボタンを押すのは `Closer::confirm`・`Closer::cannot_close`
//! - 「ウィンドウの閉じるボタン」: そのウィンドウのすべてのタブの文書を対象にした閉じる確かめ。閉じてよいと
//!   決まったら `Tabs::remove_window`
//! - 「人間が打つ」: その文書の [`FakeWindow`]（画面の Yjs の複製）に入れた変更を正本に送る
//! - ウィンドウの題名: 選んでいるタブの文書の名前と保存の状態から `save::window_title` で作ったもの。タブの `●` は
//!   その文書の保存の状態の `dirty`
//!
//! 画面の側（タブの列の見た目・読み上げ・カーソルとスクロールの保持・検索の欄・取り消しの履歴・帯）は
//! `e2e/tabs.spec.ts` で、OS のウィンドウ（大きさ・最小化・前に出す）・ネイティブのダイアログ・メニューは
//! `docs/manual-tests/app.md`・`docs/manual-tests/files.md` の手順で確かめる。

use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

use serde_json::{Value, json};
use with_editor_core::{
    closing::{Answer, Step},
    save::window_title,
    sync::DocumentWindows,
    tabs::{Placement, Tabs},
};

use crate::support::{Client, Closer, FakeWindow, TestServer, call, path_str, structured};

/// 「3 秒たっても」の長さ。
const QUIET: Duration = Duration::from_secs(3);

/// 更新日時を古くしておき、書いたら新しくなることを、時間を待たずに確かめる。
fn make_old(path: &Path) -> anyhow::Result<SystemTime> {
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    fs::File::options()
        .write(true)
        .open(path)?
        .set_modified(old)?;
    Ok(old)
}

async fn list_documents(client: &Client) -> anyhow::Result<Value> {
    Ok(structured(&call(client, "list_documents", json!({})).await?)["documents"].clone())
}

/// `list_documents` の `name` を返した順に。
async fn listed_names(client: &Client) -> anyhow::Result<Vec<String>> {
    Ok(list_documents(client)
        .await?
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].as_str().unwrap().to_owned())
        .collect())
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("ファイルを読める")
}

/// 文書のウィンドウとそのタブ（本体の 2 つの状態）。
struct App {
    windows: DocumentWindows,
    tabs: Tabs,
}

impl App {
    fn new() -> Self {
        Self {
            windows: DocumentWindows::new(),
            tabs: Tabs::new(),
        }
    }

    /// `path` を開き（Cmd+O）、最後に前面にあった文書のウィンドウのタブに置く。
    fn open(
        &mut self,
        server: &TestServer,
        path: &Path,
    ) -> anyhow::Result<(FakeWindow, Placement)> {
        let window = FakeWindow::open(&self.windows, server, path)?;
        let placement = self.tabs.place(&window.label);
        Ok((window, placement))
    }

    /// 変更のない文書 `document` のタブを閉じる（Cmd+W・タブの閉じるボタン）。確かめずに閉じたら、ウィンドウも
    /// なくなったかを返す。確かめのダイアログなどが出るときは閉じずに `None`。
    fn close_tab(&mut self, server: &TestServer, document: &str) -> Option<bool> {
        let step = Closer::new(&self.windows, &server.registry, &[document]).next();
        (step == Step::Close).then(|| self.tabs.close(document).expect("タブがある").window_closed)
    }

    /// ウィンドウ `label` の閉じるボタン: すべてのタブの文書を対象にした閉じる確かめ。
    fn close_window<'a>(&'a self, server: &'a TestServer, label: &str) -> Closer<'a> {
        let tabs = self
            .tabs
            .window(label)
            .expect("ウィンドウがある")
            .tabs()
            .to_vec();
        let tabs: Vec<&str> = tabs.iter().map(String::as_str).collect();
        Closer::new(&self.windows, &server.registry, &tabs)
    }

    /// ウィンドウ `label` の選んでいるタブの文書の名前と、題名。
    fn title(&self, label: &str) -> String {
        let window = self.tabs.window(label).expect("ウィンドウがある");
        let selected = window.selected().unwrap();
        let document = self.windows.document(selected).expect("文書がある");
        let dirty = self.windows.save_status(selected).expect("状態").dirty;
        window_title(&document.name(), dirty)
    }
}

#[tokio::test]
async fn app_037_cmd_o_opens_b_as_a_second_tab_of_the_same_window() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let mut app = App::new();
    let client = server.connect().await?;

    let (wa, first) = app.open(&server, &a)?;
    let (wb, second) = app.open(&server, &b)?;

    assert!(matches!(first, Placement::NewWindow { .. }), "{first:?}");
    assert!(matches!(second, Placement::Added { .. }), "{second:?}");
    // ウィンドウは増えない。
    assert_eq!(app.tabs.windows().len(), 1);
    assert_eq!(first.window(), second.window());
    let window = app.tabs.window(first.window()).unwrap();
    assert_eq!(window.tabs(), [wa.label.clone(), wb.label.clone()]);
    assert_eq!(window.selected().unwrap(), wb.label);
    assert_eq!(app.title(first.window()), "b.md");
    assert_eq!(listed_names(&client).await?, ["a.md", "b.md"]);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn app_039_closing_the_selected_tab_selects_the_right_one_then_the_left_one()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let c = server.write("c.md", "c\n")?;
    let mut app = App::new();
    let client = server.connect().await?;
    let (wa, placed) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;
    let (wc, _) = app.open(&server, &c)?;
    let label = placed.window().to_owned();
    assert_eq!(
        app.tabs.window(&label).unwrap().tabs(),
        [wa.label.clone(), wb.label.clone(), wc.label.clone()]
    );

    // b.md を選んで Cmd+W。
    app.tabs.select(&wb.label);
    assert_eq!(app.close_tab(&server, &wb.label), Some(false));

    let window = app.tabs.window(&label).unwrap();
    assert_eq!(window.tabs(), [wa.label.clone(), wc.label.clone()]);
    assert_eq!(window.selected().unwrap(), wc.label);
    assert_eq!(listed_names(&client).await?, ["a.md", "c.md"]);

    // 続けて c.md（選んでいる、いちばん右のタブ）を閉じると、左の a.md が選ばれる。
    assert_eq!(app.close_tab(&server, &wc.label), Some(false));
    let window = app.tabs.window(&label).unwrap();
    assert_eq!(window.tabs(), std::slice::from_ref(&wa.label));
    assert_eq!(window.selected().unwrap(), wa.label);
    assert_eq!(listed_names(&client).await?, ["a.md"]);
    client.cancel().await?;
    server.stop().await
}

/// 開始ウィンドウを出すのは `src-tauri/`（docs/manual-tests/files.md の APP-008 で確かめる）。ここでは、最後の
/// タブを閉じるとウィンドウもなくなり、文書のウィンドウが 1 つも残らないことを確かめる。
#[tokio::test]
async fn app_040_closing_the_only_tab_closes_the_window() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let mut app = App::new();
    let (wa, placed) = app.open(&server, &a)?;

    assert_eq!(app.close_tab(&server, &wa.label), Some(true));

    assert!(app.tabs.window(placed.window()).is_none());
    assert!(app.tabs.is_empty());
    assert!(app.windows.is_empty());
    server.stop().await
}

/// APP-008 をタブを閉じる手順で: 2 つのタブを Cmd+W で 1 つずつ閉じると、ウィンドウがなくなり一覧が空になる。
#[tokio::test]
async fn app_008_closing_every_tab_leaves_no_window_and_empties_list_documents()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let mut app = App::new();
    let client = server.connect().await?;
    let (wa, _) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;

    assert_eq!(app.close_tab(&server, &wb.label), Some(false));
    assert_eq!(app.close_tab(&server, &wa.label), Some(true));

    assert!(app.tabs.is_empty());
    assert!(app.windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn app_042_next_previous_and_number_select_tabs_and_wrap_around() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let mut app = App::new();
    let mut labels = Vec::new();
    let mut window = String::new();
    for name in ["a.md", "b.md", "c.md"] {
        let path = server.write(name, "x\n")?;
        let (w, placed) = app.open(&server, &path)?;
        labels.push(w.label);
        window = placed.window().to_owned();
    }
    let selected = |tabs: &Tabs| tabs.window(&window).unwrap().selected().unwrap().to_owned();
    app.tabs.select(&labels[0]);

    // Ctrl+Tab（右へ）・Cmd+Shift+]（右へ）・Ctrl+Tab（右端から左端へ回る）。
    assert!(app.tabs.step(&window, true));
    assert_eq!(selected(&app.tabs), labels[1]);
    assert!(app.tabs.step(&window, true));
    assert_eq!(selected(&app.tabs), labels[2]);
    assert!(app.tabs.step(&window, true));
    assert_eq!(selected(&app.tabs), labels[0]);
    // Ctrl+Shift+Tab（左端から右端へ回る）・Cmd+Shift+[（左へ）。
    assert!(app.tabs.step(&window, false));
    assert_eq!(selected(&app.tabs), labels[2]);
    assert!(app.tabs.step(&window, false));
    assert_eq!(selected(&app.tabs), labels[1]);
    // Cmd+1 で 1 つ目、Cmd+9 でいちばん右、Cmd+5（タブが 3 つ）は変えない。
    assert!(app.tabs.select_number(&window, 1));
    assert_eq!(selected(&app.tabs), labels[0]);
    assert!(app.tabs.select_number(&window, 9));
    assert_eq!(selected(&app.tabs), labels[2]);
    assert!(!app.tabs.select_number(&window, 5));
    assert_eq!(selected(&app.tabs), labels[2]);
    server.stop().await
}

#[tokio::test]
async fn app_045_replace_text_on_a_background_tab_reaches_its_document_and_is_recorded()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一行目\n二行目\n")?;
    let b = server.write("b.md", "b\n")?;
    let mut app = App::new();
    let (wa, placed) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;
    assert_eq!(
        app.tabs
            .window(placed.window())
            .unwrap()
            .selected()
            .unwrap(),
        wb.label
    );
    let client = server.connect_as("claude-code").await?;

    structured(
        &call(
            &client,
            "replace_text",
            json!({"path": path_str(&a), "oldText": "二行目", "newText": "書き換えた行"}),
        )
        .await?,
    );

    // ファイルに書くかどうか・いつ書くかは保存の決まり（files.md）に任せ、ここでは正本に入ったことを確かめる。
    let read_a = structured(&call(&client, "read_document", json!({"path": path_str(&a)})).await?);
    assert_eq!(
        read_a["content"], "1\t一行目\n2\t書き換えた行",
        "{read_a:?}"
    );
    let read_b = structured(&call(&client, "read_document", json!({"path": path_str(&b)})).await?);
    assert_eq!(read_b["content"], "1\tb", "{read_b:?}");
    // 選んでいない間も a.md の文書に届き、その記録を保っている（選んだときに画面が強調と一覧に出す）。
    wa.process(&app.windows)?;
    assert_eq!(wa.content(), "一行目\n書き換えた行\n");
    let (records, _) = app
        .windows
        .document(&wa.label)
        .expect("文書")
        .agent_edits_and_subscribe();
    assert_eq!(records.len(), 1, "{records:?}");
    client.cancel().await?;
    server.stop().await
}

/// ウィンドウの大きさ（960×720）とタブの列の高さは docs/manual-tests/files.md・`e2e/` で確かめる。
#[tokio::test]
async fn app_047_opening_without_a_document_window_makes_one_window_with_one_tab()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let mut app = App::new();
    assert!(app.tabs.is_empty());

    let (wa, placed) = app.open(&server, &a)?;

    assert!(matches!(placed, Placement::NewWindow { .. }), "{placed:?}");
    assert_eq!(app.tabs.windows().len(), 1);
    let window = app.tabs.window(placed.window()).unwrap();
    assert_eq!(window.tabs(), std::slice::from_ref(&wa.label));
    assert_eq!(window.selected().unwrap(), wa.label);
    server.stop().await
}

#[tokio::test]
async fn app_048_settings_in_front_still_opens_in_the_last_focused_document_window()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let mut app = App::new();
    let (_, placed) = app.open(&server, &a)?;
    let label = placed.window().to_owned();
    app.tabs.focused(&label);

    // 設定のウィンドウ・接続情報のウィンドウ・開始ウィンドウが前面になる。
    for other in ["settings", "connection", "main"] {
        app.tabs.focused(other);
    }
    assert_eq!(app.tabs.last_focused(), Some(label.as_str()));
    let (wb, second) = app.open(&server, &b)?;

    assert_eq!(
        second,
        Placement::Added {
            window: label.clone()
        }
    );
    assert_eq!(
        app.tabs.window(&label).unwrap().selected().unwrap(),
        wb.label
    );
    assert_eq!(app.tabs.windows().len(), 1);
    server.stop().await
}

#[tokio::test]
async fn app_051_next_and_previous_tab_are_disabled_with_one_tab_or_no_document_window()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let mut app = App::new();
    let (_, placed) = app.open(&server, &a)?;
    let label = placed.window().to_owned();

    assert!(!app.tabs.can_step(&label));
    // 前にあるのが文書のウィンドウでない（設定のウィンドウ）。
    assert!(!app.tabs.can_step("settings"));
    app.open(&server, &b)?;
    assert!(app.tabs.can_step(&label));
    server.stop().await
}

#[tokio::test]
async fn app_052_closing_an_unselected_tab_keeps_the_selected_tab() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let mut app = App::new();
    let mut labels = Vec::new();
    let mut window = String::new();
    for name in ["a.md", "b.md", "c.md"] {
        let path = server.write(name, "x\n")?;
        let (w, placed) = app.open(&server, &path)?;
        labels.push(w.label);
        window = placed.window().to_owned();
    }
    app.tabs.select(&labels[1]);

    // a.md のタブの閉じるボタン。
    assert_eq!(app.close_tab(&server, &labels[0]), Some(false));

    let w = app.tabs.window(&window).unwrap();
    assert_eq!(w.tabs(), [labels[1].clone(), labels[2].clone()]);
    assert_eq!(w.selected().unwrap(), labels[1]);
    server.stop().await
}

/// FILE-002 をタブで: すでにタブで開いている a.md をもう一度開いても、タブもウィンドウも増えない。
#[tokio::test]
async fn file_002_opening_an_open_file_again_adds_no_tab() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let mut app = App::new();
    let client = server.connect().await?;
    let (wa, placed) = app.open(&server, &a)?;

    let again = app.windows.open(&server.registry, &a)?;
    let placement = app.tabs.place(&again.label);

    assert!(!again.new);
    assert_eq!(again.label, wa.label);
    assert_eq!(
        placement,
        Placement::Selected {
            window: placed.window().to_owned()
        }
    );
    assert_eq!(app.tabs.windows().len(), 1);
    assert_eq!(
        app.tabs.window(placed.window()).unwrap().tabs(),
        std::slice::from_ref(&wa.label)
    );
    assert_eq!(listed_names(&client).await?, ["a.md"]);
    client.cancel().await?;
    server.stop().await
}

/// APP-060: 3 つのタブのうち 2 つを編集したウィンドウの閉じるボタンで、2 個の確かめを 1 回だけ出す。
#[tokio::test]
async fn app_060_closing_a_window_with_two_edited_tabs_asks_once_and_save_all_writes_both()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let c = server.write("c.md", "c\n")?;
    let old = make_old(&b)?;
    let mut app = App::new();
    let client = server.connect().await?;
    let (wa, placed) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;
    let (wc, _) = app.open(&server, &c)?;
    let label = placed.window().to_owned();
    wa.type_at_end(&app.windows, "追記")?;
    wc.type_at_end(&app.windows, "追記")?;
    let order = app.tabs.window(&label).unwrap().tabs().to_vec();

    // 1 回目の閉じるボタンから「キャンセル」: 3 つのタブがすべて残る。
    let mut closer = app.close_window(&server, &label);
    let Step::Confirm { documents, dialog } = closer.next() else {
        panic!("確かめのダイアログが出る");
    };
    assert_eq!(documents, [wa.label.clone(), wc.label.clone()]);
    assert_eq!(dialog.title, "保存していない変更のある文書が 2 個あります");
    assert_eq!(
        dialog.body,
        "保存しないと、変更は失われます。\n\na.md\nc.md"
    );
    closer.confirm(Answer::Cancel);
    assert_eq!(closer.next(), Step::Cancelled);
    assert_eq!(app.tabs.window(&label).unwrap().tabs(), order.as_slice());
    assert_eq!(listed_names(&client).await?, ["a.md", "b.md", "c.md"]);

    // 2 回目の閉じるボタンから「すべて保存」: 2 つを書いてウィンドウを閉じる。
    let mut closer = app.close_window(&server, &label);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::Save);
    assert_eq!(closer.next(), Step::Close);
    app.tabs.remove_window(&label);

    assert_eq!(read(&a), "a\n追記");
    assert_eq!(read(&c), "c\n追記");
    assert_eq!(read(&b), "b\n");
    assert_eq!(
        fs::metadata(&b)?.modified()?,
        old,
        "編集していないファイルは書かない"
    );
    assert!(app.tabs.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
    drop(wb);
    client.cancel().await?;
    server.stop().await
}

/// FILE-074: 確かめのダイアログが出ている間にエージェントが b.md を書き換えたとき、ウィンドウを閉じるなら
/// 押したあとに b.md だけで確かめ直し、a.md のタブを閉じる（Cmd+W）なら b.md は数えない。
#[tokio::test]
async fn file_074_agent_edit_during_the_dialog_is_asked_again_only_when_closing_the_window()
-> anyhow::Result<()> {
    for closing_window in [true, false] {
        let server = TestServer::start().await?;
        let a = server.write("a.md", "一\n")?;
        let b = server.write("b.md", "古い\n")?;
        let mut app = App::new();
        let client = server.connect().await?;
        let (wa, placed) = app.open(&server, &a)?;
        let (wb, _) = app.open(&server, &b)?;
        let label = placed.window().to_owned();
        app.tabs.select(&wa.label);
        wa.type_at_end(&app.windows, "追記")?;

        let mut closer = if closing_window {
            app.close_window(&server, &label)
        } else {
            Closer::new(&app.windows, &server.registry, &[&wa.label])
        };
        let Step::Confirm { documents, .. } = closer.next() else {
            panic!("a.md の確かめのダイアログが出る");
        };
        assert_eq!(documents, std::slice::from_ref(&wa.label));
        // ダイアログが出ている間に、エージェントが b.md を書き換える。
        structured(
            &call(
                &client,
                "replace_text",
                json!({"path": path_str(&b), "oldText": "古い", "newText": "新しい"}),
            )
            .await?,
        );
        closer.confirm(Answer::Save);
        assert_eq!(read(&a), "一\n追記");

        if closing_window {
            let Step::Confirm { documents, dialog } = closer.next() else {
                panic!("b.md の確かめのダイアログが出る");
            };
            assert_eq!(documents, std::slice::from_ref(&wb.label));
            assert_eq!(dialog.title, "“b.md” への変更を保存しますか？");
        } else {
            assert_eq!(closer.next(), Step::Close, "b.md のダイアログは出ない");
            app.tabs.close(&wa.label);
            assert_eq!(
                app.tabs.window(&label).unwrap().tabs(),
                std::slice::from_ref(&wb.label)
            );
            assert!(
                app.windows.save_status(&wb.label).unwrap().dirty,
                "b.md の ● が残る"
            );
            assert_eq!(read(&b), "古い\n");
        }
        client.cancel().await?;
        server.stop().await?;
    }
    Ok(())
}

/// FILE-058 の本体の側: 背景のタブの a.md をもう一度開くと、タブは増えず a.md が選ばれる。最小化から戻して
/// 前に出すのは `src-tauri/`（docs/manual-tests/app.md で確かめる）。
#[tokio::test]
async fn file_058_opening_a_background_tab_again_selects_it_without_adding_a_tab()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let mut app = App::new();
    let (wa, placed) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;
    let label = placed.window().to_owned();
    assert_eq!(
        app.tabs.window(&label).unwrap().selected().unwrap(),
        wb.label
    );

    let again = app.windows.open(&server.registry, &a)?;
    let placement = app.tabs.place(&again.label);

    assert!(!again.new);
    assert_eq!(
        placement,
        Placement::Selected {
            window: label.clone()
        }
    );
    let window = app.tabs.window(&label).unwrap();
    assert_eq!(window.tabs(), [wa.label.clone(), wb.label.clone()]);
    assert_eq!(window.selected().unwrap(), wa.label);
    assert_eq!(app.title(&label), "a.md");
    server.stop().await
}

#[tokio::test]
async fn file_060_title_shows_only_the_selected_tab_and_cmd_s_writes_the_selected_document()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "二\n")?;
    let old = make_old(&b)?;
    let mut app = App::new();
    let (wa, placed) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;
    let label = placed.window().to_owned();
    assert_eq!(
        app.tabs.window(&label).unwrap().selected().unwrap(),
        wb.label
    );
    let client = server.connect().await?;

    structured(
        &call(
            &client,
            "insert_text",
            json!({"path": path_str(&a), "at": "end", "text": "追加"}),
        )
        .await?,
    );

    // a.md は未保存（タブに ●）、題名は b.md のまま。
    assert!(app.windows.save_status(&wa.label).unwrap().dirty);
    assert!(!app.windows.save_status(&wb.label).unwrap().dirty);
    assert_eq!(app.title(&label), "b.md");

    // b.md のタブを選んで Cmd+S: b.md のファイルが今書かれる。
    assert_eq!(fs::metadata(&b)?.modified()?, old);
    app.windows
        .save(app.tabs.window(&label).unwrap().selected().unwrap())?;
    assert!(fs::metadata(&b)?.modified()? > old);
    assert_eq!(read(&b), "二\n");
    assert_eq!(read(&a), "一\n");
    client.cancel().await?;
    server.stop().await
}

/// APP-061 の本体の側: a.md に打つと a.md のタブに ● が出て、3 秒たっても消えず、Cmd+S で消える。`×` と `●` の
/// 出し分け（ポインタを置いたときだけ `×`）は画面の側（`e2e/tabs.spec.ts`）で確かめる。
#[tokio::test]
async fn app_061_typed_tab_keeps_its_dirty_mark_until_cmd_s() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "二\n")?;
    let mut app = App::new();
    let (wa, _) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;
    app.tabs.select(&wa.label);

    wa.type_at_end(&app.windows, "追記")?;
    tokio::time::sleep(QUIET).await;

    assert!(app.windows.save_status(&wa.label).unwrap().dirty);
    assert!(!app.windows.save_status(&wb.label).unwrap().dirty);
    app.windows.save(&wa.label)?;
    assert!(!app.windows.save_status(&wa.label).unwrap().dirty);
    server.stop().await
}

/// APP-062: b.md を選んでいる間にエージェントが a.md を編集しても、a.md のファイルは書かず、a.md のタブに ● が出て、
/// 題名は b.md のまま。
#[tokio::test]
async fn app_062_agent_edit_on_a_background_tab_is_not_written_and_marks_only_that_tab()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一行目\n二行目\n")?;
    let b = server.write("b.md", "b\n")?;
    let mut app = App::new();
    let (wa, placed) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;
    let label = placed.window().to_owned();
    let client = server.connect_as("claude-code").await?;

    structured(
        &call(
            &client,
            "replace_text",
            json!({"path": path_str(&a), "oldText": "二行目", "newText": "書き換えた行"}),
        )
        .await?,
    );
    tokio::time::sleep(QUIET).await;

    assert_eq!(read(&a), "一行目\n二行目\n");
    assert!(app.windows.save_status(&wa.label).unwrap().dirty);
    assert!(!app.windows.save_status(&wb.label).unwrap().dirty);
    assert_eq!(app.title(&label), "b.md");
    client.cancel().await?;
    server.stop().await
}
