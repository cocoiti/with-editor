//! 受け入れテスト（開発用のビルドの E2E）: 本物のアプリを起動し、開発用のビルドだけが持つ WebDriver の口
//! （`docs/spec/app.md` の「開発用のビルドのテストの口」）で画面を、MCP のクライアントでエージェントを操作する。
//!
//! `webdriver` の feature を付けたデバッグのビルドでだけビルドする。ウィンドウを出し、`127.0.0.1:4445` を使うので、
//! `make e2e-app`（macOS）と `make e2e-app-linux`（Linux の Docker のイメージの xvfb の中）から 1 つずつ流す
//! （`#[ignore]`、`--test-threads=1`）。CI では macOS の runner（`macos-15`）の `launch` のジョブと、Linux の runner
//! （`ubuntu-latest`）の `linux-app` のジョブ（`.github/workflows/ci.yml`）。同じテストを両方で流し、OS で分けるのは、メニューの
//! ショートカットを送る道具（macOS はアクセシビリティの API のツール `tests/support/ax.rs`、Linux は `xdotool`
//! の `tests/support/xdo.rs`）と、macOS の部品に頼る条件（APP-072 のウィンドウを残す設定）・Linux だけの条件
//! （APP-143）だけ。メニュー・シート・NSOpenPanel を使う条件は `tests/native_ui.rs`（macOS だけ）。
//!
//! 読み替え（`tests/support/mod.rs` の先頭も）:
//! - APP-038 の「APP-037 のあと」（Cmd+O の NSOpenPanel で `b.md` を開いたあと）は、`a.md`・`b.md` のタブがある
//!   ウィンドウの記録（`session.json`）を置いて起動することに読み替える（NSOpenPanel は `tests/native_ui.rs` の
//!   APP-037 で確かめる）
//! - FILE-061 のうち Cmd+S の保存（メニューのショートカット）は、macOS では `tests/native_ui.rs` で確かめる。
//!   ここでは打ってから 3 秒たっても書かれず、未保存の印が出ることを確かめ、Linux ではそのあとに Ctrl+S
//!   （`CmdOrCtrl+S`）を `xdotool` で送って保存を確かめる
//! - CHAT-018 のチャットのウィンドウは、macOS ではメニューの「表示」の「チャット」をアクセシビリティの API のツールで
//!   押して開き（許可がなければ飛ばす）、Linux ではそのショートカット（`Ctrl+Cmd+I`）を `xdotool` で送って開く
//! - Linux の APP-142 の「マシンの 127.0.0.1 以外のアドレス」は、コンテナのアドレス（`ip -4 addr show`）
//! - APP-072 は、終了のときに書いた形の `session.json` を置いて起動し直す後半を確かめる（前半の Cmd+Q は
//!   `tests/native_ui.rs`）
//! - ウィンドウの題名・位置・大きさは、画面から Tauri の IPC（`core:default` の権限で読める `title`・
//!   `outer_position`・`inner_size`）で読む
#![cfg(feature = "webdriver")]

mod support;

use std::{
    fs,
    net::{IpAddr, Ipv4Addr, TcpListener, TcpStream},
    process::Command,
    time::Duration,
};

use serde_json::{Value, json};
use support::{
    App, Home, Launch, WAIT, WEBDRIVER_PORT, WebDriver, call, document_window, eventually,
    listening, wait_lines, write_session,
};

/// `127.0.0.1` 以外の、このマシンの IPv4 のアドレス（macOS は `ifconfig`、Linux は `ip -4 addr show` の `inet`）。
fn other_addresses() -> anyhow::Result<Vec<Ipv4Addr>> {
    let output = if cfg!(target_os = "macos") {
        Command::new("ifconfig").output()?
    } else {
        Command::new("ip").args(["-4", "addr", "show"]).output()?
    };
    Ok(inet_addresses(&String::from_utf8_lossy(&output.stdout)))
}

/// `ifconfig`・`ip addr show` の出力の `inet` の行のアドレスのうち、`127.0.0.1` 以外のもの。
fn inet_addresses(output: &str) -> Vec<Ipv4Addr> {
    output
        .lines()
        .filter_map(|line| line.trim().strip_prefix("inet "))
        .filter_map(|rest| {
            let address = rest.split_whitespace().next()?;
            // `ip` は `172.17.0.2/16` のように接頭辞の長さを付ける。
            address.split('/').next()?.parse::<Ipv4Addr>().ok()
        })
        .filter(|address| !address.is_loopback())
        .collect()
}

#[test]
fn inet_addresses_reads_ifconfig_and_ip_output() {
    let ifconfig = "lo0: flags=8049<UP>\n\tinet 127.0.0.1 netmask 0xff000000\nen0: flags=8863<UP>\n\tinet 192.168.1.5 netmask 0xffffff00 broadcast 192.168.1.255\n";
    assert_eq!(inet_addresses(ifconfig), [Ipv4Addr::new(192, 168, 1, 5)]);
    let ip = "1: lo: <LOOPBACK,UP>\n    inet 127.0.0.1/8 scope host lo\n2: eth0@if5: <UP>\n    inet 172.17.0.2/16 brd 172.17.255.255 scope global eth0\n";
    assert_eq!(inet_addresses(ip), [Ipv4Addr::new(172, 17, 0, 2)]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app・make e2e-app-linux で流す"]
async fn app_142_development_build_serves_webdriver_on_loopback_only() -> anyhow::Result<()> {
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
            "\n::warning title=APP-142::127.0.0.1 以外の IPv4 のアドレスがないので、ほかのアドレスへの接続は確かめない"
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
#[ignore = "アプリのウィンドウを出す。make e2e-app・make e2e-app-linux で流す"]
async fn app_142_port_4445_in_use_still_starts_with_start_window_and_mcp() -> anyhow::Result<()> {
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
#[ignore = "アプリのウィンドウを出す。make e2e-app・make e2e-app-linux で流す"]
async fn app_142_without_env_development_build_does_not_open_webdriver_port() -> anyhow::Result<()>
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
#[ignore = "アプリのウィンドウを出す。make e2e-app・make e2e-app-linux で流す"]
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
#[ignore = "アプリのウィンドウを出す。make e2e-app・make e2e-app-linux で流す"]
async fn app_038_switching_tabs_keeps_cursor_and_scroll_of_a_md() -> anyhow::Result<()> {
    let home = Home::new()?;
    let a_text: String = (1..=200).map(|n| format!("元の{n}行目\n")).collect();
    let a = home.write_doc("a.md", &a_text)?;
    let b = home.write_doc("b.md", "ビー\n")?;
    // APP-037 のあと（a.md・b.md のタブ）の状態で起動する。a.md を選んでおく。枠は APP-072 と同じく、ホストの runner の
    // macOS の画面（1024×768 ほど）に収まる 800×560 にする（収まらないと 960×720 で開き、画面からはみ出して
    // スクロールの量が変わる）。
    write_session(&home, (100.0, 80.0, 800.0, 560.0), &[&a, &b], 0)?;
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
    // CodeMirror が行の高さを測り直すまで、スクロールの位置は動くことがある。600 に落ち着くのを待つ。
    let before = eventually(
        &format!("スクロールが 600 にならない: {}", scroll_state(&wd).await),
        WAIT,
        || async {
            let top = wd
                .execute(scroll, json!([null]))
                .await?
                .as_f64()
                .unwrap_or(0.0);
            if (top - 600.0).abs() > 1.0 {
                // 測り直しで最大の量が増えたあとに、もう一度送る。
                wd.execute(scroll, json!([600])).await?;
                return Ok(None);
            }
            Ok(Some(top))
        },
    )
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
    let seen = std::sync::Mutex::new(Vec::<f64>::new());
    let restored = eventually(
        &format!("a.md に戻ってもスクロールの位置が {before} にならない"),
        WAIT,
        || async {
            let top = wd
                .execute(scroll, json!([null]))
                .await?
                .as_f64()
                .unwrap_or(0.0);
            let mut seen = seen.lock().unwrap();
            if seen.last() != Some(&top) {
                seen.push(top);
            }
            Ok(((top - before).abs() <= 1.0).then_some(()))
        },
    )
    .await;
    if let Err(e) = restored {
        // 落ちたときに原因が分かるよう、スクロールできる最大の量・ウィンドウの大きさ・測り直しの状態を添える。
        let moves = format!("{:?}", seen.lock().unwrap());
        let state = scroll_state(&wd).await;
        return Err(e.context(format!("スクロールの位置の移り変わり {moves}、{state}")));
    }
    wd.close().await
}

/// スクロールの診断（落ちたときの原因の手がかり）: 位置・スクロールできる最大の量・表示の高さ・ウィンドウの大きさ・
/// 画面に出ているか・CodeMirror の測り直しの状態（`.cm-content` の高さ）。
async fn scroll_state(wd: &WebDriver) -> String {
    let script = "const s = document.querySelector('.cm-scroller');\
        if (!s) return {scroller: null};\
        return {\
            scrollTop: s.scrollTop,\
            maxScroll: s.scrollHeight - s.clientHeight,\
            scrollHeight: s.scrollHeight,\
            clientHeight: s.clientHeight,\
            contentHeight: document.querySelector('.cm-content')?.getBoundingClientRect().height,\
            window: [window.innerWidth, window.innerHeight],\
            screen: [screen.availWidth, screen.availHeight],\
            visibility: document.visibilityState,\
        };";
    match wd.execute(script, json!([])).await {
        Ok(state) => format!("状態 {state}"),
        Err(e) => format!("状態を読めない: {e:#}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app・make e2e-app-linux で流す"]
async fn file_061_typing_marks_title_and_tab_unsaved_until_saved() -> anyhow::Result<()> {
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

    // Linux では続けて保存のショートカット（CmdOrCtrl+S）を送る（macOS の Cmd+S は tests/native_ui.rs）。
    #[cfg(target_os = "linux")]
    {
        support::xdo::key(app.pid(), "a.md ●", "ctrl+s")?;
        eventually(
            "1 秒以内にファイルの末尾が 追記 にならない",
            Duration::from_secs(1),
            || async {
                Ok((fs::read_to_string(&a)? == "# 見出し\n本文\n追記").then_some(()))
            },
        )
        .await?;
        eventually("題名が a.md に戻らない", WAIT, || async {
            Ok((wd.native_title(&label).await? == "a.md").then_some(()))
        })
        .await?;
        eventually("タブの ● が消えない", WAIT, || async {
            Ok((!wd.tabs().await?[0].dirty).then_some(()))
        })
        .await?;
    }
    wd.close().await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app・make e2e-app-linux で流す"]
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

// ウィンドウを残す設定（macOS の NSQuitAlwaysKeepsWindows）を使うので macOS だけ。
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app・make e2e-app-linux で流す"]
async fn app_072_relaunch_restores_window_frame_tabs_and_documents_from_session_json()
-> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let home = Home::new()?;
    let a = home.write_doc("a.md", "エー\n")?;
    let b = home.write_doc("b.md", "ビー\n")?;
    // 枠は画面の見える範囲に収まらないと 960×720 で中央に開く（APP-080）。SPEC の 1000×700 は例で、ホストの runner の
    // macOS の画面（1024×768 ほど）には収まらない。session.json は起動の前に書くので画面の大きさを読めず、小さな画面にも
    // 収まる 800×560 にする（Linux の仮想の画面は 1920×1080）。
    const FRAME: (f64, f64, f64, f64) = (100.0, 80.0, 800.0, 560.0);
    write_session(&home, FRAME, &[&a, &b], 1)?;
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
    let (want_x, want_y, want_width, want_height) = FRAME;
    for (got, want) in [
        (x, want_x),
        (y, want_y),
        (width, want_width),
        (height, want_height),
    ] {
        assert!(
            (got - want).abs() <= 1.0,
            "位置 ({want_x}, {want_y})・大きさ {want_width}×{want_height}: ({x}, {y}) {width}×{height}"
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

// Linux の Docker のイメージ（xvfb の仮想の画面）の中で流す（make e2e-app-linux）。
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app-linux で流す"]
async fn app_143_linux_development_build_keeps_running_with_webdriver_and_mcp() -> anyhow::Result<()>
{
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
    let documents = eventually("MCP の list_documents が成功しない", WAIT, || async {
        Ok(app.list_documents().await.ok())
    })
    .await?;
    assert_eq!(documents, Vec::<Value>::new(), "0 件");
    // 落ちずに動き続ける（起動のテスト APP-127 と同じく、しばらく待ってからも確かめる）。
    tokio::time::sleep(Duration::from_secs(3)).await;
    app.assert_running()?;
    app.list_documents().await?;
    wd.close().await
}

/// チャットのウィンドウを開く（メニューの「表示」の「チャット」、`Ctrl+Cmd+I`）。macOS ではアクセシビリティの API の
/// ツールでメニューを押す（許可がなければ理由を `::warning::` で出して `false` を返す）。Linux ではそのショートカットを
/// 開始ウィンドウに `xdotool` で送る。
async fn open_chat(app: &App, wd: &WebDriver) -> anyhow::Result<bool> {
    #[cfg(target_os = "macos")]
    {
        let _ = wd;
        let Some(ax) = support::ax::Ax::get("CHAT-018")? else {
            return Ok(false);
        };
        ax.activate(app.pid())?;
        ax.press_menu(app.pid(), "表示", "チャット")?;
    }
    #[cfg(target_os = "linux")]
    {
        // 開始ウィンドウ（題名 with-editor）が出てから送る。
        eventually("開始ウィンドウが出ない", WAIT, || async {
            Ok(wd
                .handles()
                .await?
                .contains(&"main".to_owned())
                .then_some(()))
        })
        .await?;
        support::xdo::key(app.pid(), "with-editor", CHAT_SHORTCUT)?;
    }
    Ok(true)
}

/// メニューの「チャット」のショートカット（`Ctrl+Cmd+I`）の、Linux の xdotool の書き方（`Cmd` は `Meta_L`。
/// `tests/support/xdo.rs`）。
#[cfg(target_os = "linux")]
const CHAT_SHORTCUT: &str = "ctrl+Meta_L+i";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app・make e2e-app-linux で流す"]
async fn chat_018_enter_sends_message_and_read_chat_messages_marks_it_received()
-> anyhow::Result<()> {
    let home = Home::new()?;
    let app = App::start(&home, Launch::default()).await?;
    let wd = app.webdriver().await?;
    if !open_chat(&app, &wd).await? {
        return wd.close().await;
    }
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
    // 履歴に出るのと欄が空になるのは同じ時機とは限らないので、両方がそろうのを待つ。落ちたときは、Enter が届いたか
    // （欄の値が残っているか・フォーカス）、送りの結果と履歴の中身を添える。
    let latest = std::sync::Mutex::new(Value::Null);
    let state = eventually(
        "履歴の一番下に 直して が出て、欄が空になる、がそろわない",
        WAIT,
        || async {
            let state = wd.execute(last, json!([])).await?;
            *latest.lock().unwrap() = state.clone();
            Ok(
                (state["last"].as_str().is_some_and(|t| t.contains("直して"))
                    && state["value"] == "")
                    .then_some(state),
            )
        },
    )
    .await
    .map_err(|e| {
        e.context(format!(
            "最後に読んだ状態（last: 履歴の一番下、value: 欄の値、focused: 欄にフォーカスがあるか）: {}",
            latest.lock().unwrap()
        ))
    })?;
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
