//! 受け入れテスト（開発用のビルドの E2E）: 本物のアプリを起動し、開発用のビルドだけが持つ WebDriver の口
//! （`docs/spec/app.md` の「開発用のビルドのテストの口」）で画面を、MCP のクライアントでエージェントを操作する。
//!
//! `webdriver` の feature を付けたデバッグのビルドでだけビルドする。ウィンドウを出し、`127.0.0.1:4445` を使うので、
//! `make e2e-app` から 1 つずつ流す（`#[ignore]`、`--test-threads=1`）。CI では Mac mini の macOS 本体の runner の
//! `e2e-app` のジョブ（`.github/workflows/ci.yml`）。メニュー・シート・NSOpenPanel を使う条件は `tests/native_ui.rs`。
//!
//! 読み替え（`tests/support/mod.rs` の先頭も）:
//! - APP-038 の「APP-037 のあと」（Cmd+O の NSOpenPanel で `b.md` を開いたあと）は、`a.md`・`b.md` のタブがある
//!   ウィンドウの記録（`session.json`）を置いて起動することに読み替える（NSOpenPanel は `tests/native_ui.rs` の
//!   APP-037 で確かめる）
//! - FILE-061 のうち Cmd+S の保存（メニューのショートカット）は `tests/native_ui.rs` で確かめる。ここでは打ってから
//!   3 秒たっても書かれず、未保存の印が出ることを確かめる
//! - APP-072 は、終了のときに書いた形の `session.json` を置いて起動し直す後半を確かめる（前半の Cmd+Q は
//!   `tests/native_ui.rs`）
//! - ウィンドウの題名・位置・大きさは、画面から Tauri の IPC（`core:default` の権限で読める `title`・
//!   `outer_position`・`inner_size`）で読む
#![cfg(all(target_os = "macos", feature = "webdriver"))]

mod support;

use std::{
    fs,
    net::{IpAddr, Ipv4Addr, TcpListener, TcpStream},
    os::unix::fs::PermissionsExt,
    process::Command,
    time::Duration,
};

use serde_json::{Value, json};
use support::{
    App, Home, Launch, WAIT, WEBDRIVER_PORT, call, document_window, eventually, listening,
    wait_lines, write_session,
};

/// `127.0.0.1` 以外の、このマシンの IPv4 のアドレス（`ifconfig` の `inet`）。
fn other_addresses() -> anyhow::Result<Vec<Ipv4Addr>> {
    let output = Command::new("ifconfig").output()?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.trim().strip_prefix("inet "))
        .filter_map(|rest| rest.split_whitespace().next()?.parse::<Ipv4Addr>().ok())
        .filter(|address| !address.is_loopback())
        .collect())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn app_140_development_build_serves_webdriver_on_loopback_only() -> anyhow::Result<()> {
    let home = Home::new()?;
    let mut app = App::start(&home, Launch::default()).await?;

    let wd = app.webdriver().await?;
    eventually("開始ウィンドウが出ない", WAIT, || async {
        Ok(wd
            .handles()
            .await?
            .contains(&"main".to_owned())
            .then_some(()))
    })
    .await?;
    wd.switch_to("main").await?;
    eventually(
        "「ファイルを開く」のボタンが見つからない",
        WAIT,
        || async {
            Ok(wd
                .find_xpath("//button[normalize-space()='ファイルを開く']")
                .await
                .ok())
        },
    )
    .await?;

    // 待ち受けているのは 127.0.0.1 の 4445 だけで、ほかのアドレスの 4445 には繋がらない。
    let webdriver: Vec<String> = listening(app.pid())?
        .into_iter()
        .filter(|address| address.ends_with(&format!(":{WEBDRIVER_PORT}")))
        .collect();
    assert_eq!(webdriver, vec![format!("127.0.0.1:{WEBDRIVER_PORT}")]);
    let others = other_addresses()?;
    if others.is_empty() {
        println!(
            "\n::warning title=APP-140::127.0.0.1 以外の IPv4 のアドレスがないので、ほかのアドレスへの接続は確かめない"
        );
    }
    for address in others {
        let refused = TcpStream::connect_timeout(
            &(IpAddr::V4(address), WEBDRIVER_PORT).into(),
            Duration::from_secs(1),
        )
        .is_err();
        assert!(refused, "{address}:{WEBDRIVER_PORT} に繋がった");
    }
    app.list_documents().await?;
    wd.close().await?;
    app.assert_running()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn app_140_port_4445_in_use_still_starts_with_start_window_and_mcp() -> anyhow::Result<()> {
    // ほかのプログラムが 4445 を使っている状態にする。
    let other = TcpListener::bind((Ipv4Addr::LOCALHOST, WEBDRIVER_PORT))?;
    let home = Home::new()?;
    let mut app = App::start(
        &home,
        Launch {
            without_webdriver: true,
            ..Launch::default()
        },
    )
    .await?;

    // MCP が応え、文書がない（出ているのは開始ウィンドウだけ。tests/launch.rs と同じ読み替え）。
    let documents = eventually("MCP の list_documents が成功しない", WAIT, || async {
        Ok(app.list_documents().await.ok())
    })
    .await?;
    assert_eq!(
        documents,
        Vec::<Value>::new(),
        "出ているのは開始ウィンドウだけ"
    );
    // 起動の途中で落ちていない（口を開けないことで止まらない）。
    app.assert_running()?;
    assert_eq!(
        other.local_addr()?.port(),
        WEBDRIVER_PORT,
        "ほかのプログラムの待ち受けはそのまま"
    );
    app.list_documents().await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn app_140_without_env_development_build_does_not_open_webdriver_port() -> anyhow::Result<()>
{
    anyhow::ensure!(
        !support::accepts(WEBDRIVER_PORT),
        "127.0.0.1:{WEBDRIVER_PORT} をほかのプログラムが使っている（開発用のビルドのアプリが動いていないか確かめる）"
    );
    let home = Home::new()?;
    let mut app = App::start(
        &home,
        Launch {
            without_webdriver: true,
            without_webdriver_env: true,
            ..Launch::default()
        },
    )
    .await?;

    // 開始ウィンドウが出た（MCP が応え、文書がない。tests/launch.rs と同じ読み替え）。
    let documents = eventually("MCP の list_documents が成功しない", WAIT, || async {
        Ok(app.list_documents().await.ok())
    })
    .await?;
    assert_eq!(
        documents,
        Vec::<Value>::new(),
        "出ているのは開始ウィンドウだけ"
    );
    app.assert_running()?;
    assert!(
        !support::accepts(WEBDRIVER_PORT),
        "環境変数なしで 127.0.0.1:{WEBDRIVER_PORT} に繋がった"
    );
    let webdriver: Vec<String> = listening(app.pid())?
        .into_iter()
        .filter(|address| address.ends_with(&format!(":{WEBDRIVER_PORT}")))
        .collect();
    assert!(webdriver.is_empty(), "4445 で待ち受けている: {webdriver:?}");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn file_001_opening_a_md_shows_window_titled_a_md_with_its_content() -> anyhow::Result<()> {
    let home = Home::new()?;
    let a = home.write_doc("a.md", "# 見出し\n本文\n")?;
    let app = App::start(
        &home,
        Launch {
            open: Some(&a),
            ..Launch::default()
        },
    )
    .await?;
    let wd = app.webdriver().await?;

    let label = document_window(&wd).await?;
    wait_lines(&wd, &["# 見出し", "本文", ""]).await?;
    assert_eq!(wd.native_title(&label).await?, "a.md");
    wd.close().await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn app_038_switching_tabs_keeps_cursor_and_scroll_of_a_md() -> anyhow::Result<()> {
    let home = Home::new()?;
    let a_text: String = (1..=200).map(|n| format!("元の{n}行目\n")).collect();
    let a = home.write_doc("a.md", &a_text)?;
    let b = home.write_doc("b.md", "ビー\n")?;
    // APP-037 のあと（a.md・b.md のタブ）の状態で起動する。a.md を選んでおく。
    write_session(&home, (100.0, 80.0, 800.0, 600.0), &[&a, &b], 0)?;
    let app = App::start(&home, Launch::default()).await?;
    let wd = app.webdriver().await?;
    document_window(&wd).await?;
    eventually(
        "a.md・b.md のタブで a.md が選ばれない",
        WAIT,
        || async {
            let (names, selected) = wd.tab_names().await?;
            Ok((names == ["a.md", "b.md"] && selected.as_deref() == Some("a.md")).then_some(()))
        },
    )
    .await?;
    eventually("a.md の内容が出ない", WAIT, || async {
        Ok(wd
            .editor_lines()
            .await?
            .first()
            .is_some_and(|l| l == "元の1行目")
            .then_some(()))
    })
    .await?;

    // 5 行目にカーソルを置き、エディタをスクロールする。
    wd.move_caret_down(4, "行 5、列 1").await?;
    let hidden = wd
        .execute("return document.visibilityState === 'hidden';", json!([]))
        .await?
        == Value::Bool(true);
    let scroll = "const scroller = document.querySelector('.cm-scroller');\
        if (arguments[0] !== null) scroller.scrollTop = arguments[0];\
        return scroller.scrollTop;";
    wd.execute(scroll, json!([600])).await?;
    let before = eventually("スクロールしない", WAIT, || async {
        let top = wd
            .execute(scroll, json!([null]))
            .await?
            .as_f64()
            .unwrap_or(0.0);
        Ok((top > 0.0).then_some(top))
    })
    .await?;

    // b.md を選び、また a.md を選ぶ。
    let select = |name: &'static str| {
        let wd = &wd;
        async move {
            wd.execute(
                "const tab = [...document.querySelectorAll('[role=tab]')]\
                    .find((t) => t.querySelector('.tab-name').textContent === arguments[0]);\
                tab.click();",
                json!([name]),
            )
            .await?;
            eventually(&format!("{name} が選ばれない"), WAIT, || async {
                Ok((wd.tab_names().await?.1.as_deref() == Some(name)).then_some(()))
            })
            .await
        }
    };
    select("b.md").await?;
    wait_lines(&wd, &["ビー", ""]).await?;
    select("a.md").await?;

    eventually(
        "a.md に戻ってもカーソルが 5 行目にない",
        WAIT,
        || async { Ok(wd.status_text().await?.contains("行 5、列 1").then_some(())) },
    )
    .await?;
    // ウィンドウが画面に出ていない（`document.visibilityState` が `hidden`。画面がロックされている・ほかの
    // ウィンドウに隠れているなど）と WebKit は requestAnimationFrame を止め、エディタはスクロールの位置を測れない。
    // そのときはスクロールの位置の確かめを理由を ::warning:: で出して飛ばす（カーソルの位置は上で確かめた）。
    if hidden {
        println!(
            "::warning title=APP-038::スクロールの位置の確かめを飛ばした: ウィンドウが画面に出ていない（document.visibilityState が hidden で、requestAnimationFrame が動かない）"
        );
        return wd.close().await;
    }
    eventually(
        &format!("a.md に戻ってもスクロールの位置が {before} にならない"),
        WAIT,
        || async {
            let top = wd
                .execute(scroll, json!([null]))
                .await?
                .as_f64()
                .unwrap_or(0.0);
            Ok(((top - before).abs() <= 1.0).then_some(()))
        },
    )
    .await?;
    wd.close().await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn file_061_typing_marks_title_and_tab_unsaved_without_writing_the_file() -> anyhow::Result<()>
{
    let home = Home::new()?;
    let a = home.write_doc("a.md", "# 見出し\n本文\n")?;
    let app = App::start(
        &home,
        Launch {
            open: Some(&a),
            ..Launch::default()
        },
    )
    .await?;
    let wd = app.webdriver().await?;
    let label = document_window(&wd).await?;
    wait_lines(&wd, &["# 見出し", "本文", ""]).await?;

    // 末尾（3 行目の空の行）に動かす。
    wd.move_caret_down(2, "行 3、列 1").await?;
    let content = wd.find(".cm-content").await?;
    wd.send_keys(&content, "追記").await?;
    wait_lines(&wd, &["# 見出し", "本文", "追記"]).await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    assert_eq!(
        fs::read_to_string(&a)?,
        "# 見出し\n本文\n",
        "保存するまで書かない"
    );
    assert_eq!(wd.native_title(&label).await?, "a.md ●");
    let tabs = wd.tabs().await?;
    assert_eq!(tabs.len(), 1);
    assert!(tabs[0].dirty, "タブの × の位置に ● が出る: {tabs:?}");
    wd.close().await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn agent_001_insert_text_by_claude_code_is_highlighted_with_cursor_label_and_presence()
-> anyhow::Result<()> {
    let home = Home::new()?;
    let a = home.write_doc("a.md", "一\n二\n")?;
    let app = App::start(
        &home,
        Launch {
            open: Some(&a),
            ..Launch::default()
        },
    )
    .await?;
    let wd = app.webdriver().await?;
    document_window(&wd).await?;
    wait_lines(&wd, &["一", "二", ""]).await?;

    let agent = app.mcp("claude-code").await?;
    eventually("下端に claude-code が出ない", WAIT, || async {
        Ok(wd
            .status_text()
            .await?
            .contains("claude-code")
            .then_some(()))
    })
    .await?;
    call(
        &agent,
        "insert_text",
        json!({"path": a, "at": "end", "text": "追加の文"}),
    )
    .await?;

    // 強調: 追加の文 の背景がエージェントの 1 色目（#2563eb）。
    let highlight = eventually("追加の文 が強調されない", WAIT, || async {
        let background = wd
            .execute(
                "const span = [...document.querySelectorAll('.cm-content span')]\
                    .find((s) => s.textContent === '追加の文' && getComputedStyle(s).backgroundColor !== 'rgba(0, 0, 0, 0)');\
                return span ? getComputedStyle(span).backgroundColor : null;",
                json!([]),
            )
            .await?;
        Ok(background.as_str().map(str::to_owned))
    })
    .await?;
    assert!(
        highlight.starts_with("rgba(37, 99, 235"),
        "エージェントの色の背景: {highlight}"
    );
    // その終わりに claude-code の札のカーソル。
    let around = eventually(
        "claude-code の札のカーソルが出ない",
        WAIT,
        || async {
            let around = wd
                .execute(
                    "const label = [...document.querySelectorAll('.cm-content *')]\
                    .find((e) => e.childElementCount === 0 && e.textContent === 'claude-code');\
                if (!label) return null;\
                const cursor = label.parentElement;\
                const line = cursor.closest('.cm-line');\
                const before = document.createRange();\
                before.setStart(line, 0);\
                before.setEndBefore(cursor);\
                const after = document.createRange();\
                after.setStartAfter(cursor);\
                after.setEnd(line, line.childNodes.length);\
                return {before: before.toString(), after: after.toString()};",
                    json!([]),
                )
                .await?;
            Ok((!around.is_null()).then_some(around))
        },
    )
    .await?;
    assert_eq!(around, json!({"before": "追加の文", "after": ""}));
    assert!(wd.status_text().await?.contains("claude-code"));
    agent.cancel().await?;
    wd.close().await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn app_072_relaunch_restores_window_frame_tabs_and_documents_from_session_json()
-> anyhow::Result<()> {
    let home = Home::new()?;
    let a = home.write_doc("a.md", "エー\n")?;
    let b = home.write_doc("b.md", "ビー\n")?;
    write_session(&home, (100.0, 80.0, 1000.0, 700.0), &[&a, &b], 1)?;
    assert_eq!(
        fs::metadata(home.session_file())?.permissions().mode() & 0o777,
        0o600
    );
    let app = App::start(
        &home,
        Launch {
            keep_windows: true,
            ..Launch::default()
        },
    )
    .await?;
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
    let (x, y, width, height) = wd.frame(&label).await?;
    for (got, want) in [(x, 100.0), (y, 80.0), (width, 1000.0), (height, 700.0)] {
        assert!(
            (got - want).abs() <= 1.0,
            "位置 (100, 80)・大きさ 1000×700: ({x}, {y}) {width}×{height}"
        );
    }
    let handles = wd.handles().await?;
    assert!(
        !handles.contains(&"main".to_owned()),
        "開始ウィンドウは出ない: {handles:?}"
    );

    let documents = app.list_documents().await?;
    let summary: Vec<(String, String, bool)> = documents
        .iter()
        .map(|d| {
            (
                d["name"].as_str().unwrap_or_default().to_owned(),
                d["documentId"].as_str().unwrap_or_default().to_owned(),
                d["unsaved"].as_bool().unwrap_or(true),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("a.md".to_owned(), "doc-1".to_owned(), false),
            ("b.md".to_owned(), "doc-2".to_owned(), false),
        ]
    );
    wd.close().await
}
