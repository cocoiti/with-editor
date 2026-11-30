//! 受け入れテスト（開発用のビルドの E2E）: WebDriver の口では操作できないネイティブの部分（メニュー・メニューの
//! ショートカット・シート・NSOpenPanel・ウィンドウの閉じるボタン）を、macOS のアクセシビリティの API のツール
//! （`tests/ax/with-editor-ax.swift`）で操作し、画面は WebDriver の口で、エージェントは MCP のクライアントで確かめる。
//!
//! アクセシビリティの許可がないときは、各テストが理由と `::warning::` を出して飛ばす（`WITH_EDITOR_REQUIRE_AX=1`
//! なら失敗。`tests/support/ax.rs`）。`make e2e-app` から 1 つずつ流す（`#[ignore]`、`--test-threads=1`）。
//!
//! 読み替え（`tests/support/mod.rs` の先頭も）:
//! - キー（Cmd+S など）は、アプリを前に出してから CoreGraphics のキーの出来事をアプリのプロセスに送る
//! - 打つ・タブを選ぶのは WebDriver の口で行う（`tests/webdriver.rs` と同じ）
#![cfg(all(target_os = "macos", feature = "webdriver"))]

mod support;

use std::{fs, os::unix::fs::PermissionsExt, path::Path, time::Duration};

use serde_json::{Value, json};
use support::{
    App, Home, Launch, WAIT, WebDriver, ax::Ax, call, document_names, document_window, eventually,
    wait_lines,
};

/// `a.md`（`# 見出し\n本文\n`）を開いて起動し、文書のウィンドウを操作の対象にした WebDriver のセッションを返す。
async fn open_a_md(home: &Home) -> anyhow::Result<(App, WebDriver, String, std::path::PathBuf)> {
    let a = home.write_doc("a.md", "# 見出し\n本文\n")?;
    let app = App::start(
        home,
        Launch {
            open: Some(&a),
            ..Launch::default()
        },
    )
    .await?;
    let wd = app.webdriver().await?;
    let label = document_window(&wd).await?;
    wait_lines(&wd, &["# 見出し", "本文", ""]).await?;
    Ok((app, wd, label, a))
}

/// [`open_a_md`] で開いた `a.md` の末尾（3 行目の空の行）に `text` を打ち、エディタの行に出るまで待つ。カーソルは
/// キーで動かし、下端の欄で末尾に来たことを確かめてから打つ（アプリのウィンドウがキーのウィンドウでないと、DOM の
/// 選択を動かしてもエディタのカーソルは動かない。`WebDriver::move_caret_down`）。
async fn type_at_end(wd: &WebDriver, text: &str) -> anyhow::Result<()> {
    wd.move_caret_down(2, "行 3、列 1").await?;
    let content = wd.find(".cm-content").await?;
    wd.send_keys(&content, text).await?;
    wait_lines(wd, &["# 見出し", "本文", text]).await
}

/// ファイル `path` の中身が `want` になるまで `timeout` まで待つ。
async fn wait_file(path: &Path, want: &str, timeout: Duration) -> anyhow::Result<()> {
    eventually(
        &format!("{} が {want:?} にならない", path.display()),
        timeout,
        || async { Ok((fs::read_to_string(path)? == want).then_some(())) },
    )
    .await
}

/// 題名が `want` になるまで待つ。
async fn wait_title(wd: &WebDriver, label: &str, want: &str) -> anyhow::Result<()> {
    eventually(&format!("題名が {want} にならない"), WAIT, || async {
        Ok((wd.native_title(label).await? == want).then_some(()))
    })
    .await
}

/// メニューの項目 `title` の位置と、そのショートカット（例 `cmd+s`）。
fn shortcut(items: &[Value], title: &str) -> (usize, String) {
    let index = items
        .iter()
        .position(|item| item["title"] == title)
        .unwrap_or_else(|| panic!("メニューに「{title}」がない: {items:?}"));
    let item = &items[index];
    let mut keys: Vec<String> = item["modifiers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m.as_str().map(str::to_owned))
        .collect();
    keys.sort_by_key(|m| {
        ["cmd", "shift", "option", "ctrl"]
            .iter()
            .position(|o| o == m)
    });
    keys.push(item["key"].as_str().unwrap_or_default().to_owned());
    (index, keys.join("+"))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn file_085_file_menu_lists_items_in_order_and_save_item_saves() -> anyhow::Result<()> {
    let Some(ax) = Ax::get("FILE-085")? else {
        return Ok(());
    };
    let home = Home::new()?;
    let (app, wd, label, a) = open_a_md(&home).await?;
    ax.activate(app.pid())?;

    let items = eventually(
        "メニューの「ファイル」が取れない",
        WAIT,
        || async {
            let items = ax.menu(app.pid(), "ファイル")?;
            Ok((!items.is_empty()).then_some(items))
        },
    )
    .await?;
    let want = [
        ("新規作成", "cmd+n"),
        ("開く…", "cmd+o"),
        ("タブを閉じる", "cmd+w"),
        ("ウィンドウを閉じる", "cmd+shift+w"),
        ("保存", "cmd+s"),
        ("すべて保存", "cmd+option+s"),
    ];
    let found: Vec<(usize, String)> = want.iter().map(|(t, _)| shortcut(&items, t)).collect();
    for ((title, key), (_, got)) in want.iter().zip(&found) {
        assert_eq!(got, key, "「{title}」のショートカット");
    }
    let indexes: Vec<usize> = found.iter().map(|(i, _)| *i).collect();
    assert!(
        indexes.windows(2).all(|w| w[0] < w[1]),
        "この順で並ぶ: {indexes:?} {items:?}"
    );
    assert!(
        items[indexes[1] + 1..indexes[2]]
            .iter()
            .any(|item| item["title"] == ""),
        "「開く…」と「タブを閉じる」の間に区切り: {items:?}"
    );

    // メニューの「保存」を押すと、FILE-061 の保存が起きる。
    type_at_end(&wd, "追記").await?;
    wait_title(&wd, &label, "a.md ●").await?;
    ax.press_menu(app.pid(), "ファイル", "保存")?;
    wait_file(&a, "# 見出し\n本文\n追記", Duration::from_secs(1)).await?;
    wait_title(&wd, &label, "a.md").await?;
    wd.close().await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn file_061_cmd_s_writes_typed_text_and_clears_unsaved_marks() -> anyhow::Result<()> {
    let Some(ax) = Ax::get("FILE-061")? else {
        return Ok(());
    };
    let home = Home::new()?;
    let (app, wd, label, a) = open_a_md(&home).await?;

    type_at_end(&wd, "追記").await?;
    wait_lines(&wd, &["# 見出し", "本文", "追記"]).await?;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(fs::read_to_string(&a)?, "# 見出し\n本文\n");
    assert_eq!(wd.native_title(&label).await?, "a.md ●");
    assert!(wd.tabs().await?[0].dirty);

    ax.key(app.pid(), "cmd+s")?;
    wait_file(&a, "# 見出し\n本文\n追記", Duration::from_secs(1)).await?;
    wait_title(&wd, &label, "a.md").await?;
    eventually("タブの ● が消えない", WAIT, || async {
        Ok((!wd.tabs().await?[0].dirty).then_some(()))
    })
    .await?;
    wd.close().await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn file_064_cmd_w_right_after_typing_asks_to_save_and_save_closes_tab() -> anyhow::Result<()>
{
    let Some(ax) = Ax::get("FILE-064")? else {
        return Ok(());
    };
    let want_texts = [
        "“a.md” への変更を保存しますか？",
        "保存しないと、変更は失われます。",
    ];
    let want_buttons = ["保存", "保存しない", "キャンセル"];
    let assert_dialog = |dialog: &Value| {
        for text in want_texts {
            assert!(
                dialog["texts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|t| t == text),
                "ダイアログに「{text}」: {dialog}"
            );
        }
        let buttons: Vec<&str> = dialog["buttons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        for button in want_buttons {
            assert!(buttons.contains(&button), "ボタン「{button}」: {dialog}");
        }
    };

    let home = Home::new()?;
    let (app, wd, _, a) = open_a_md(&home).await?;
    type_at_end(&wd, "追記").await?;
    ax.key(app.pid(), "cmd+w")?;
    let dialog = ax.wait_dialog(app.pid()).await?;
    assert_dialog(&dialog);
    assert_eq!(wd.tabs().await?.len(), 1, "タブは閉じない");
    ax.press_button(app.pid(), "保存").await?;
    wait_file(&a, "# 見出し\n本文\n追記", WAIT).await?;
    eventually("list_documents から a.md が消えない", WAIT, || async {
        Ok(app.list_documents().await?.is_empty().then_some(()))
    })
    .await?;
    wd.close().await?;
    drop(app);

    // タブが 1 つのウィンドウの閉じるボタンでも同じダイアログが出る。
    let home = Home::new()?;
    let (app, wd, _, _) = open_a_md(&home).await?;
    type_at_end(&wd, "追記").await?;
    ax.activate(app.pid())?;
    ax.close_window(app.pid())?;
    assert_dialog(&ax.wait_dialog(app.pid()).await?);
    ax.press_button(app.pid(), "キャンセル").await?;
    wd.close().await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn app_037_cmd_o_opens_b_md_as_tab_in_same_window() -> anyhow::Result<()> {
    let Some(ax) = Ax::get("APP-037")? else {
        return Ok(());
    };
    let home = Home::new()?;
    let b = home.write_doc("b.md", "ビー\n")?;
    let (app, wd, label, _) = open_a_md(&home).await?;

    open_with_cmd_o(&ax, &app, &b).await?;
    eventually(
        "a.md・b.md のタブで b.md が選ばれない",
        WAIT,
        || async {
            let (names, selected) = wd.tab_names().await?;
            Ok((names == ["a.md", "b.md"] && selected.as_deref() == Some("b.md")).then_some(()))
        },
    )
    .await?;
    assert_eq!(
        wd.document_windows().await?,
        vec![label.clone()],
        "ウィンドウは増えない"
    );
    wait_title(&wd, &label, "b.md").await?;
    assert_eq!(
        document_names(&app.list_documents().await?),
        ["a.md", "b.md"]
    );
    wd.close().await
}

/// Cmd+O の開く画面で `path` を開く。
async fn open_with_cmd_o(ax: &Ax, app: &App, path: &Path) -> anyhow::Result<()> {
    ax.key(app.pid(), "cmd+o")?;
    ax.open_in_panel(app.pid(), path).await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn app_072_cmd_q_with_keep_windows_writes_session_json_and_relaunch_restores()
-> anyhow::Result<()> {
    let Some(ax) = Ax::get("APP-072")? else {
        return Ok(());
    };
    let home = Home::new()?;
    let a = home.write_doc("a.md", "エー\n")?;
    let b = home.write_doc("b.md", "ビー\n")?;
    let keep = |open| Launch {
        open,
        keep_windows: true,
        ..Launch::default()
    };
    let mut app = App::start(&home, keep(Some(&a))).await?;
    let wd = app.webdriver().await?;
    let label = document_window(&wd).await?;
    open_with_cmd_o(&ax, &app, &b).await?;
    eventually("b.md のタブが選ばれない", WAIT, || async {
        Ok((wd.tab_names().await?.1.as_deref() == Some("b.md")).then_some(()))
    })
    .await?;
    wd.set_frame(&label, (100.0, 80.0, 1000.0, 700.0)).await?;
    eventually(
        "ウィンドウが位置 (100, 80)・大きさ 1000×700 にならない",
        WAIT,
        || async {
            let (x, y, w, h) = wd.frame(&label).await?;
            Ok(((x - 100.0).abs() <= 1.0
                && (y - 80.0).abs() <= 1.0
                && (w - 1000.0).abs() <= 1.0
                && (h - 700.0).abs() <= 1.0)
                .then_some(()))
        },
    )
    .await?;

    ax.key(app.pid(), "cmd+q")?;
    app.wait_exit(WAIT).await?;
    let session = home.session_file();
    assert_eq!(fs::metadata(&session)?.permissions().mode() & 0o777, 0o600);
    let record: Value = serde_json::from_slice(&fs::read(&session)?)?;
    assert_eq!(record["keepWindows"], true);
    let tabs: Vec<String> = record["windows"][0]["tabs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["path"].as_str())
        .filter_map(|p| Path::new(p).file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .collect();
    assert_eq!(tabs, ["a.md", "b.md"]);
    assert_eq!(record["windows"][0]["selected"], 1);

    // 起動し直すと、同じ位置・大きさのウィンドウに a.md・b.md のタブが開いて b.md が選ばれる。
    let app = App::start(&home, keep(None)).await?;
    let wd = app.webdriver().await?;
    let label = document_window(&wd).await?;
    eventually(
        "a.md・b.md のタブで b.md が選ばれない",
        WAIT,
        || async {
            let (names, selected) = wd.tab_names().await?;
            Ok((names == ["a.md", "b.md"] && selected.as_deref() == Some("b.md")).then_some(()))
        },
    )
    .await?;
    let (x, y, w, h) = wd.frame(&label).await?;
    assert!(
        (x - 100.0).abs() <= 1.0
            && (y - 80.0).abs() <= 1.0
            && (w - 1000.0).abs() <= 1.0
            && (h - 700.0).abs() <= 1.0,
        "位置 (100, 80)・大きさ 1000×700: ({x}, {y}) {w}×{h}"
    );
    assert!(
        !wd.handles().await?.contains(&"main".to_owned()),
        "開始ウィンドウは出ない"
    );
    let documents = app.list_documents().await?;
    assert_eq!(document_names(&documents), ["a.md", "b.md"]);
    let ids: Vec<&str> = documents
        .iter()
        .filter_map(|d| d["documentId"].as_str())
        .collect();
    assert_eq!(ids, ["doc-1", "doc-2"]);
    wd.close().await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn chat_018_enter_sends_message_and_read_chat_messages_marks_it_received()
-> anyhow::Result<()> {
    let Some(ax) = Ax::get("CHAT-018")? else {
        return Ok(());
    };
    let home = Home::new()?;
    let app = App::start(&home, Launch::default()).await?;
    let wd = app.webdriver().await?;
    // チャットのウィンドウは、メニューの「表示」の「チャット」で開く。
    ax.activate(app.pid())?;
    ax.press_menu(app.pid(), "表示", "チャット")?;
    eventually("チャットのウィンドウが出ない", WAIT, || async {
        Ok(wd
            .handles()
            .await?
            .contains(&"chat".to_owned())
            .then_some(()))
    })
    .await?;
    wd.switch_to("chat").await?;
    let field = eventually("送る欄が出ない", WAIT, || async {
        Ok(wd.find("textarea[aria-label='メッセージ']").await.ok())
    })
    .await?;

    wd.send_keys(&field, "直して").await?;
    wd.press_key("\u{E007}").await?;
    let last = "const log = document.querySelector('[role=log][aria-label=\"チャットの履歴\"]');\
        const items = log ? [...log.children].filter((e) => e.innerText.trim() !== '') : [];\
        const field = document.querySelector(\"textarea[aria-label='メッセージ']\");\
        return {\
            last: items.length ? items[items.length - 1].innerText : '',\
            value: field.value,\
            focused: document.activeElement === field,\
        };";
    let state = eventually("履歴の一番下に 直して が出ない", WAIT, || async {
        let state = wd.execute(last, json!([])).await?;
        Ok(state["last"]
            .as_str()
            .is_some_and(|t| t.contains("直して"))
            .then_some(state))
    })
    .await?;
    assert_eq!(state["value"], "", "欄が空になる");
    assert_eq!(state["focused"], true, "フォーカスが欄に残る");
    let text = state["last"].as_str().unwrap_or_default();
    assert!(text.contains("あなた"), "{text}");
    assert!(text.contains("未受け取り"), "{text}");
    assert!(
        text.split_whitespace().any(is_hh_mm),
        "HH:MM の時刻: {text}"
    );

    let agent = app.mcp("claude-code").await?;
    let read = call(&agent, "read_chat_messages", json!({})).await?;
    let received_at = read["messages"][0]["receivedAt"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    // receivedAt はローカルの時差付き（例 2026-11-29T10:16:00+09:00）なので、その HH:MM がローカルの時刻。
    let want = format!(
        "受け取り済み {}",
        received_at.get(11..16).unwrap_or_default()
    );
    eventually(
        &format!("0.5 秒以内に {want} にならない"),
        Duration::from_millis(500),
        || async {
            let state = wd.execute(last, json!([])).await?;
            let text = state["last"].as_str().unwrap_or_default();
            Ok((text.contains(&want) && !text.contains("未受け取り")).then_some(()))
        },
    )
    .await?;
    agent.cancel().await?;
    wd.close().await
}

/// `HH:MM` の形か。
fn is_hh_mm(word: &str) -> bool {
    let bytes = word.as_bytes();
    bytes.len() == 5 && bytes[2] == b':' && [0, 1, 3, 4].iter().all(|&i| bytes[i].is_ascii_digit())
}

#[test]
fn hh_mm_is_two_digits_colon_two_digits() {
    assert!(is_hh_mm("10:15"));
    assert!(!is_hh_mm("1:15"));
    assert!(!is_hh_mm("10:1a"));
}
