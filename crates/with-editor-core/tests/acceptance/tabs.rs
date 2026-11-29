//! 受け入れテスト: `docs/spec/app.md` の「タブ」と、タブで読み替える `files.md` の「開く」「閉じる」の本体の側。
//!
//! タブの並び・選んでいるタブ・最後に前面にあった文書のウィンドウは本体の `with_editor_core::tabs::Tabs` が持つ
//! （docs/adr/2026-11-29-tabs-address-documents-by-id.md）。ここでは次のように読み替える。
//!
//! - 「開く」（Cmd+O・新規作成）: `DocumentWindows::open` で文書を開き、その文書の ID を `Tabs::place` に置く
//! - 「タブを押す」: `Tabs::select`。「Ctrl+Tab・Cmd+Shift+]」「Ctrl+Shift+Tab・Cmd+Shift+[」: `Tabs::step`。
//!   「Cmd+数字」: `Tabs::select_number`。「次のタブを表示」を押せるか: `Tabs::can_step`
//! - 「Cmd+W」「タブの閉じるボタン」: その文書の `DocumentWindows::close_saving` が成功したら `Tabs::close`。
//!   ダイアログの「保存せずに閉じる」は `DocumentWindows::close` と `Tabs::close`、「キャンセル」は何もしないこと
//! - 「ウィンドウの閉じるボタン」: そのウィンドウのタブを左から順に閉じる（書けない文書があったらそこで止めて尋ねる）
//! - 「人間が打つ」: その文書の [`FakeWindow`]（画面の Yjs の複製）に入れた変更を正本に送る
//! - ウィンドウの題名: 選んでいるタブの文書の名前と保存の状態から `autosave::window_title` で作ったもの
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
    autosave::window_title,
    sync::DocumentWindows,
    tabs::{Placement, Tabs},
};

use crate::support::{Client, FakeWindow, TestServer, call, path_str, structured};

const NO_PERMISSION: &str = "保存できません: 書き込みの権限がありません";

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

    /// 文書 `document` のタブを閉じる（Cmd+W・タブの閉じるボタン）。書けなければ閉じずに理由を返す。
    fn close_tab(&mut self, server: &TestServer, document: &str) -> Result<bool, String> {
        match self.windows.close_saving(&server.registry, document) {
            Ok(_) => {
                let closed = self.tabs.close(document).expect("タブがある");
                Ok(closed.window_closed)
            }
            Err(error) => Err(error.message()),
        }
    }

    /// ウィンドウ `label` の選んでいるタブの文書の名前と、題名。
    fn title(&self, label: &str) -> String {
        let window = self.tabs.window(label).expect("ウィンドウがある");
        let selected = window.selected();
        let document = self.windows.document(selected).expect("文書がある");
        let dirty = self.windows.save_status(selected).expect("状態").dirty;
        window_title(&document.name(), dirty)
    }
}

/// `path` の書き込みの権限を外す。権限を外しても書けてしまう（root で動いている）ときは偽を返す。
#[cfg(unix)]
fn remove_write_permission(path: &Path) -> anyhow::Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o444))?;
    Ok(fs::OpenOptions::new().append(true).open(path).is_err())
}

#[cfg(unix)]
fn restore_write_permission(path: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o644))?;
    Ok(())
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
    assert_eq!(window.selected(), wb.label);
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
    assert_eq!(app.close_tab(&server, &wb.label), Ok(false));

    let window = app.tabs.window(&label).unwrap();
    assert_eq!(window.tabs(), [wa.label.clone(), wc.label.clone()]);
    assert_eq!(window.selected(), wc.label);
    assert_eq!(listed_names(&client).await?, ["a.md", "c.md"]);

    // 続けて c.md（選んでいる、いちばん右のタブ）を閉じると、左の a.md が選ばれる。
    assert_eq!(app.close_tab(&server, &wc.label), Ok(false));
    let window = app.tabs.window(&label).unwrap();
    assert_eq!(window.tabs(), std::slice::from_ref(&wa.label));
    assert_eq!(window.selected(), wa.label);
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

    assert_eq!(app.close_tab(&server, &wa.label), Ok(true));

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

    assert_eq!(app.close_tab(&server, &wb.label), Ok(false));
    assert_eq!(app.close_tab(&server, &wa.label), Ok(true));

    assert!(app.tabs.is_empty());
    assert!(app.windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

/// ウィンドウの閉じるボタン: タブを左から順に閉じ、書けない `a.md` で止めて尋ねる。ダイアログの前に `a.md` の
/// タブを選ぶ（`Tabs::select`）。ネイティブのダイアログと順番は docs/manual-tests/app.md で確かめる。
#[cfg(unix)]
#[tokio::test]
async fn app_041_closing_a_window_with_an_unwritable_tab_asks_and_cancel_keeps_every_tab()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let c = server.write("c.md", "c\n")?;
    if !remove_write_permission(&a)? {
        eprintln!("権限を外しても書けるので確かめない（root で動いている）");
        return server.stop().await;
    }
    let mut app = App::new();
    let client = server.connect().await?;
    let (wa, placed) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;
    let (wc, _) = app.open(&server, &c)?;
    let label = placed.window().to_owned();
    for w in [&wa, &wb, &wc] {
        w.type_at_end(&app.windows, "追記")?;
    }
    let order = app.tabs.window(&label).unwrap().tabs().to_vec();
    assert_eq!(
        order,
        [wa.label.clone(), wb.label.clone(), wc.label.clone()]
    );

    // 1 回目の閉じるボタン: 左から閉じていき、a.md が書けずに止まる。
    let first = order[0].clone();
    let error = app
        .windows
        .close_saving(&server.registry, &first)
        .unwrap_err();
    assert_eq!(error.message(), NO_PERMISSION);
    assert_eq!(app.tabs.select(&first).as_deref(), Some(label.as_str()));
    assert_eq!(app.tabs.window(&label).unwrap().selected(), wa.label);

    // 「キャンセル」: 3 つのタブがすべて残る。
    assert_eq!(app.tabs.window(&label).unwrap().tabs(), order.as_slice());
    assert_eq!(listed_names(&client).await?, ["a.md", "b.md", "c.md"]);

    // 2 回目の閉じるボタン: a.md でまた尋ね、「保存せずに閉じる」。残りのタブは書いてから閉じる。
    assert!(app.windows.close_saving(&server.registry, &first).is_err());
    assert!(app.windows.close(&server.registry, &first).is_some());
    for document in &order[1..] {
        app.windows.close_saving(&server.registry, document)?;
    }
    let removed = app.tabs.remove_window(&label);
    let bytes = fs::read(&a)?;
    restore_write_permission(&a)?;

    assert_eq!(removed, order);
    assert!(app.tabs.is_empty());
    assert_eq!(read(&b), "b\n追記");
    assert_eq!(read(&c), "c\n追記");
    assert_eq!(bytes, b"a\n");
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
    let selected = |tabs: &Tabs| tabs.window(&window).unwrap().selected().to_owned();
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
        app.tabs.window(placed.window()).unwrap().selected(),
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
    assert_eq!(window.selected(), wa.label);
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
    assert_eq!(app.tabs.window(&label).unwrap().selected(), wb.label);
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
    assert_eq!(app.close_tab(&server, &labels[0]), Ok(false));

    let w = app.tabs.window(&window).unwrap();
    assert_eq!(w.tabs(), [labels[1].clone(), labels[2].clone()]);
    assert_eq!(w.selected(), labels[1]);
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

/// FILE-013 をタブで: 打った直後に Cmd+W で閉じたタブの文書だけが書かれて一覧から消え、ほかのタブは残る。
#[tokio::test]
async fn file_013_cmd_w_on_a_tab_right_after_typing_writes_and_removes_only_that_document()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "二\n")?;
    let mut app = App::new();
    let client = server.connect().await?;
    let (wa, placed) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;

    // 打った直後（自動保存の 1 秒を待たずに）、選んでいる b.md のタブを Cmd+W。
    wb.type_at_end(&app.windows, "追記")?;
    assert_eq!(app.close_tab(&server, &wb.label), Ok(false));

    assert_eq!(read(&b), "二\n追記");
    assert_eq!(listed_names(&client).await?, ["a.md"]);
    assert_eq!(
        app.tabs.window(placed.window()).unwrap().tabs(),
        std::slice::from_ref(&wa.label)
    );
    client.cancel().await?;
    server.stop().await
}

/// FILE-038 をすべてのタブで: 打った直後にウィンドウの閉じるボタンで閉じると、すべてのタブの文書に打った内容が入る。
#[tokio::test]
async fn file_038_closing_a_window_right_after_typing_writes_every_tab() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "二\n")?;
    let mut app = App::new();
    let client = server.connect().await?;
    let (wa, placed) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;
    let label = placed.window().to_owned();

    wa.type_at_end(&app.windows, "あ")?;
    wb.type_at_end(&app.windows, "い")?;
    for document in app.tabs.window(&label).unwrap().tabs().to_vec() {
        app.windows.close_saving(&server.registry, &document)?;
    }
    app.tabs.remove_window(&label);

    assert_eq!(read(&a), "一\nあ");
    assert_eq!(read(&b), "二\nい");
    assert!(app.tabs.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

/// FILE-039 をタブで: 書けない a.md のタブを Cmd+W で閉じようとすると尋ね、「キャンセル」でタブが残る。
/// 「保存せずに閉じる」で a.md のタブだけが閉じ、ほかのタブとウィンドウは残る。
#[cfg(unix)]
#[tokio::test]
async fn file_039_unwritable_tab_on_cmd_w_asks_and_only_that_tab_closes_without_saving()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "二\n")?;
    if !remove_write_permission(&a)? {
        eprintln!("権限を外しても書けるので確かめない（root で動いている）");
        return server.stop().await;
    }
    let mut app = App::new();
    let client = server.connect().await?;
    let (wa, placed) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;
    let label = placed.window().to_owned();
    app.tabs.select(&wa.label);
    wa.type_at_end(&app.windows, "追記")?;

    assert_eq!(
        app.close_tab(&server, &wa.label),
        Err(NO_PERMISSION.to_owned())
    );
    // 「キャンセル」: 2 つのタブが残り、a.md の編集した内容も残る。
    assert_eq!(
        app.tabs.window(&label).unwrap().tabs(),
        [wa.label.clone(), wb.label.clone()]
    );
    assert_eq!(
        app.windows.document(&wa.label).unwrap().content(),
        "一\n追記"
    );
    assert_eq!(listed_names(&client).await?, ["a.md", "b.md"]);

    // もう一度 Cmd+W から「保存せずに閉じる」。
    assert!(app.close_tab(&server, &wa.label).is_err());
    assert!(app.windows.close(&server.registry, &wa.label).is_some());
    let closed = app.tabs.close(&wa.label).unwrap();
    let bytes = fs::read(&a)?;
    restore_write_permission(&a)?;

    assert!(!closed.window_closed);
    assert_eq!(bytes, "一\n".as_bytes());
    let window = app.tabs.window(&label).unwrap();
    assert_eq!(window.tabs(), std::slice::from_ref(&wb.label));
    assert_eq!(window.selected(), wb.label);
    assert_eq!(listed_names(&client).await?, ["b.md"]);
    client.cancel().await?;
    server.stop().await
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
    assert_eq!(app.tabs.window(&label).unwrap().selected(), wb.label);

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
    assert_eq!(window.selected(), wa.label);
    assert_eq!(app.title(&label), "a.md");
    server.stop().await
}

#[tokio::test]
async fn file_060_title_shows_only_the_selected_tab_and_cmd_s_writes_the_selected_document()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "二\n")?;
    // 更新日時を古くしておき、書いたら新しくなることを、時間を待たずに確かめる。
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    fs::File::options()
        .write(true)
        .open(&b)?
        .set_modified(old)?;
    let mut app = App::new();
    let (wa, placed) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;
    let label = placed.window().to_owned();
    assert_eq!(app.tabs.window(&label).unwrap().selected(), wb.label);
    let client = server.connect().await?;

    structured(
        &call(
            &client,
            "insert_text",
            json!({"path": path_str(&a), "at": "end", "text": "追加"}),
        )
        .await?,
    );

    // 直後（書き終わる前）: a.md は未保存（タブに ●）、題名は b.md のまま。
    let a_dirty = app.windows.save_status(&wa.label).unwrap().dirty;
    let a_written = read(&a) != "一\n";
    assert!(a_dirty || a_written, "a.md は書き終わるまで未保存");
    if !a_written {
        assert!(a_dirty);
    }
    assert!(!app.windows.save_status(&wb.label).unwrap().dirty);
    assert_eq!(app.title(&label), "b.md");

    // b.md のタブを選んで Cmd+S: b.md のファイルが今書かれる。
    assert_eq!(fs::metadata(&b)?.modified()?, old);
    app.windows
        .save(app.tabs.window(&label).unwrap().selected())?;
    assert!(fs::metadata(&b)?.modified()? > old);
    assert_eq!(read(&b), "二\n");
    client.cancel().await?;
    server.stop().await
}

/// APP-033 をすべてのタブで: 打った直後の終了（まだ書いていない自動保存をすべて書く）で、背景のタブの文書も書かれる。
#[tokio::test]
async fn app_033_quitting_right_after_typing_writes_every_tab() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "二\n")?;
    let mut app = App::new();
    let (wa, _) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;

    wa.type_at_end(&app.windows, "あ")?;
    wb.type_at_end(&app.windows, "い")?;
    let failed = app.windows.write_all_pending();

    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(read(&a), "一\nあ");
    assert_eq!(read(&b), "二\nい");
    server.stop().await
}

/// APP-034 をタブで: 終了のときに書けない背景のタブの文書を、ダイアログの前に選ぶ。
#[cfg(unix)]
#[tokio::test]
async fn app_034_quitting_with_an_unwritable_background_tab_selects_it_before_asking()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "二\n")?;
    if !remove_write_permission(&a)? {
        eprintln!("権限を外しても書けるので確かめない（root で動いている）");
        return server.stop().await;
    }
    let mut app = App::new();
    let (wa, placed) = app.open(&server, &a)?;
    let (wb, _) = app.open(&server, &b)?;
    let label = placed.window().to_owned();
    wa.type_at_end(&app.windows, "追記")?;
    wb.type_at_end(&app.windows, "追記")?;
    assert_eq!(app.tabs.window(&label).unwrap().selected(), wb.label);

    let failed = app.windows.write_all_pending();

    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(failed[0].0, wa.label);
    assert_eq!(failed[0].1.message(), NO_PERMISSION);
    assert_eq!(
        app.tabs.select(&failed[0].0).as_deref(),
        Some(label.as_str())
    );
    assert_eq!(app.tabs.window(&label).unwrap().selected(), wa.label);
    // 「キャンセル」: 2 つのタブが残る。b.md は書けている。
    assert_eq!(
        app.tabs.window(&label).unwrap().tabs(),
        [wa.label.clone(), wb.label.clone()]
    );
    let bytes = fs::read(&a)?;
    restore_write_permission(&a)?;
    assert_eq!(bytes, "一\n".as_bytes());
    assert_eq!(read(&b), "二\n追記");
    server.stop().await
}
