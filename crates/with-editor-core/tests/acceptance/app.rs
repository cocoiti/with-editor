//! 受け入れテスト: `docs/spec/app.md` の設定（設定ファイル・ポートの変更・トークンの作り直し）と MCP サーバの状態。
//!
//! 画面に出ることは、本体が作る接続情報（[`ConnectionInfo`]）の値で確かめる。
//! テストでは既定のポート 39217 で待ち受けない（手元で動いているアプリや CI とぶつかる）。39217 は設定の値と
//! URL の文字列で確かめ、待ち受けは空いているポート（[`free_port`]）で確かめる。
//!
//! 終了（APP-056〜APP-058）は、アプリの終了の手順を本体の部品で行うことに読み替える。人間の文書のウィンドウは
//! yrs の `Doc`（[`FakeWindow`]）を同期の窓口につないだもの、「Cmd+Q」はすべての文書を対象にした閉じる確かめ
//! （`closing::CloseFlow`。`src-tauri/src/closing.rs` が進める）を [`Closer`] で進め、閉じてよいと決まったら
//! `McpServerController::shutdown` で止めること、ダイアログのボタンを押すのは `Closer::confirm`・
//! `Closer::cannot_close` に読み替える。Dock のメニューの「終了」（APP-059）も同じ手順を通るとする。Cmd+Q・
//! Dock のメニューの「終了」・ログアウトから本体の手順を呼ぶことと OS のダイアログは `docs/manual-tests/app.md` の
//! 手順で確かめる。

use std::{
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};
use with_editor_core::{
    closing::{Answer, Step},
    data_dir,
    document::Registry,
    server::{
        ConnectionInfo, EditorSettingsChange, EditorSettingsError, McpServerController,
        PortChangeError, ServerStatus,
    },
    settings::{BROKEN_FILE_NAME, DEFAULT_PORT, EditorSettings, FILE_NAME, Settings},
    sync::DocumentWindows,
};

use crate::support::{
    Client, Closer, EventStream, FakeWindow, SharedTabs, TestServer, borrow, call, client_info,
    connect_url, free_port, initialize, structured, watch_selection,
};

/// 正しい 64 文字の 16 進数のトークン。
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// 一時フォルダの設定ファイルで動かす本体。
struct TestApp {
    /// 設定ファイルのフォルダ。
    dir: PathBuf,
    registry: Registry,
    controller: McpServerController,
}

impl TestApp {
    /// `dir` に `settings` の設定ファイルを置いて起動する。
    async fn start(dir: &tempfile::TempDir, settings: Value) -> anyhow::Result<Self> {
        fs::write(dir.path().join(FILE_NAME), settings.to_string())?;
        Self::start_in(dir).await
    }

    /// `dir` の設定ファイル（なくてもよい）で起動する。
    async fn start_in(dir: &tempfile::TempDir) -> anyhow::Result<Self> {
        let registry = Registry::new();
        let controller =
            McpServerController::start(registry.clone(), dir.path().join(FILE_NAME)).await?;
        Ok(Self {
            dir: dir.path().to_owned(),
            registry,
            controller,
        })
    }

    fn settings_path(&self) -> PathBuf {
        self.dir.join(FILE_NAME)
    }

    fn settings_json(&self) -> Value {
        read_json(&self.settings_path())
    }

    fn info(&self) -> ConnectionInfo {
        self.controller.info()
    }

    async fn stop(self) {
        self.controller.shutdown().await;
    }
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).expect("設定ファイルがある")).expect("JSON")
}

fn is_token(token: &str) -> bool {
    token.len() == 64
        && token
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

/// `port` に `token` で生の HTTP の初期化を送り、HTTP の状態を返す。つながらなければ `None`。
async fn initialize_status(port: u16, token: &str) -> Option<u16> {
    let headers = vec![
        ("Host".to_owned(), format!("127.0.0.1:{port}")),
        ("Authorization".to_owned(), format!("Bearer {token}")),
    ];
    initialize(addr(port), &borrow(&headers), "a")
        .await
        .ok()
        .map(|response| response.status)
}

/// `port` に `token` で MCP のクライアントとして接続する。
async fn connect(port: u16, token: &str, name: &str) -> anyhow::Result<Client> {
    connect_url(
        &format!("http://127.0.0.1:{port}/mcp"),
        token,
        client_info(name),
    )
    .await
}

#[tokio::test]
async fn app_001_missing_settings_creates_default_port_and_token() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    // 設定ファイルはアプリのデータのフォルダ local.with-editor.desktop（アプリの ID の名前）の settings.json。
    let tauri_conf: Value =
        serde_json::from_str(include_str!("../../../../src-tauri/tauri.conf.json"))?;
    assert_eq!(tauri_conf["identifier"], "local.with-editor.desktop");
    assert_eq!(data_dir::APP_IDENTIFIER, "local.with-editor.desktop");
    let app_data = dir.path().join("local.with-editor.desktop");
    let resolved = data_dir::resolve(&app_data, &data_dir::legacy_dir(&app_data));
    assert_eq!(resolved.path, app_data);
    let path = resolved.path.join(FILE_NAME);

    let loaded = Settings::load(&path)?;

    assert!(loaded.save_error.is_none());
    let settings = loaded.settings;
    let info = ConnectionInfo::new(
        settings.port(),
        settings.token(),
        ServerStatus::Listening {
            port: settings.port(),
        },
        None,
    );
    assert_eq!(info.url, "http://127.0.0.1:39217/mcp");
    assert!(is_token(&info.token), "{}", info.token);
    assert_eq!(read_json(&path)["token"], info.token);
    assert_eq!(
        path,
        dir.path().join("local.with-editor.desktop/settings.json")
    );
    Ok(())
}

#[tokio::test]
async fn app_002_restart_keeps_the_token() -> anyhow::Result<()> {
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": free_port()})).await?;
    let first = app.info().token;
    app.stop().await;

    let restarted = TestApp::start_in(&app_dir).await?;

    assert_eq!(restarted.info().token, first);
    restarted.stop().await;
    Ok(())
}

#[tokio::test]
async fn app_004_changing_the_port_moves_the_server() -> anyhow::Result<()> {
    let old = free_port();
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": old, "token": TOKEN})).await?;
    assert_eq!(initialize_status(old, TOKEN).await, Some(200));
    let new = free_port();

    app.controller.change_port(&new.to_string()).await?;

    assert_eq!(app.info().url, format!("http://127.0.0.1:{new}/mcp"));
    let client = connect(new, TOKEN, "a").await?;
    structured(&call(&client, "list_documents", json!({})).await?);
    assert_eq!(initialize_status(old, TOKEN).await, None);
    client.cancel().await?;
    app.stop().await;
    Ok(())
}

#[tokio::test]
async fn app_005_out_of_range_ports_are_not_saved() -> anyhow::Result<()> {
    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;

    for input in ["80", "70000"] {
        assert_eq!(
            app.controller.change_port(input).await,
            Err(PortChangeError::Invalid)
        );
        assert_eq!(app.info().port, port);
        assert_eq!(app.settings_json()["port"], port);
    }
    assert_eq!(initialize_status(port, TOKEN).await, Some(200));
    app.stop().await;
    Ok(())
}

#[tokio::test]
async fn app_006_port_in_use_still_starts_and_shows_the_reason() -> anyhow::Result<()> {
    let blocker = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = blocker.local_addr()?.port();

    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;

    let info = app.info();
    assert!(
        info.status_message
            .starts_with("MCP サーバを起動できません: "),
        "{}",
        info.status_message
    );
    assert_eq!(info.url, format!("http://127.0.0.1:{port}/mcp"));
    let path = app.dir.join("a.md");
    fs::write(&path, "本文\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open_in(&windows, &app.registry, &path)?;
    assert_eq!(window.content(), "本文\n");

    // 打った内容が Cmd+S でファイルに入る。
    window.type_at_end(&windows, "追記")?;
    windows.save(&window.label)?;
    assert_eq!(fs::read_to_string(&path)?, "本文\n追記");
    app.stop().await;
    Ok(())
}

#[tokio::test]
async fn app_007_regenerated_token_replaces_the_old_one() -> anyhow::Result<()> {
    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;

    let new = app.controller.regenerate_token().await?;

    assert_ne!(new, TOKEN);
    assert!(is_token(&new));
    assert_eq!(app.info().token, new);
    assert_eq!(app.settings_json()["token"], new);
    assert_eq!(initialize_status(port, TOKEN).await, Some(401));
    assert_eq!(initialize_status(port, &new).await, Some(200));
    app.stop().await;
    Ok(())
}

#[tokio::test]
async fn app_010_invalid_items_are_replaced_and_unknown_items_kept() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(FILE_NAME);
    fs::write(&path, r#"{"port": 80, "token": "x", "extra": 1}"#)?;

    let settings = Settings::load(&path)?.settings;

    assert_eq!(settings.port(), DEFAULT_PORT);
    assert!(is_token(settings.token()), "{}", settings.token());
    // エディタの表示の設定の項目（APP-110）は既定値で足される。
    assert_eq!(
        read_json(&path),
        json!({
            "port": 39217,
            "token": settings.token(),
            "extra": 1,
            "editorFontFamily": "ui-monospace",
            "editorFontSize": 14,
            "lineWrapping": true,
            "chatPanelOpen": false,
            "chatPanelWidth": 360,
        })
    );
    Ok(())
}

#[tokio::test]
async fn app_011_uppercase_token_is_lowercased_and_accepted() -> anyhow::Result<()> {
    let port = free_port();
    let upper = TOKEN.to_ascii_uppercase();

    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": upper})).await?;

    assert_eq!(app.info().token, TOKEN);
    assert_eq!(initialize_status(port, TOKEN).await, Some(200));
    app.stop().await;
    Ok(())
}

#[tokio::test]
async fn app_012_unreadable_json_is_moved_aside_and_recreated() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(FILE_NAME);
    fs::write(&path, "{port:")?;

    let settings = Settings::load(&path)?.settings;

    assert_eq!(
        fs::read_to_string(dir.path().join(BROKEN_FILE_NAME))?,
        "{port:"
    );
    assert_eq!(settings.port(), DEFAULT_PORT);
    assert!(is_token(settings.token()));
    assert_eq!(
        read_json(&path),
        json!({
            "port": 39217,
            "token": settings.token(),
            "editorFontFamily": "ui-monospace",
            "editorFontSize": 14,
            "lineWrapping": true,
            "chatPanelOpen": false,
            "chatPanelWidth": 360,
        })
    );
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn app_013_unwritable_settings_still_listen_and_report() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let port = free_port();
    let dir = tempfile::tempdir()?;
    // トークンがなく書き直しが要る設定ファイルを置き、フォルダに書き込みの権限をなくす。
    fs::write(
        dir.path().join(FILE_NAME),
        json!({"port": port}).to_string(),
    )?;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500))?;
    let result = async {
        let app = TestApp::start_in(&dir).await?;
        let info = app.info();
        let save_error = info.save_error.clone().unwrap_or_default();
        assert!(save_error.starts_with("設定を保存できません: "), "{info:?}");
        assert_eq!(info.status, ServerStatus::Listening { port });
        assert_eq!(
            info.status_message,
            format!("待ち受け中（127.0.0.1:{port}）")
        );
        let old = info.token;
        assert_eq!(initialize_status(port, &old).await, Some(200));

        let new = app.controller.regenerate_token().await?;

        assert_eq!(initialize_status(port, &new).await, Some(200));
        assert_eq!(initialize_status(port, &old).await, Some(401));
        let save_error = app.info().save_error.unwrap_or_default();
        assert!(
            save_error.starts_with("設定を保存できません: "),
            "{save_error}"
        );
        assert_eq!(app.settings_json(), json!({"port": port}));
        app.stop().await;
        anyhow::Ok(())
    }
    .await;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
    result
}

#[tokio::test]
async fn app_014_non_integer_ports_are_rejected_and_spaces_trimmed() -> anyhow::Result<()> {
    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;

    for input in ["", "40a", "4e4"] {
        let error = app.controller.change_port(input).await.unwrap_err();
        assert_eq!(error.to_string(), "1024〜65535 の整数を入力してください");
        assert_eq!(app.settings_json()["port"], port);
        assert_eq!(app.info().port, port);
    }
    let new = free_port();
    app.controller.change_port(&format!(" {new} ")).await?;

    assert_eq!(app.info().port, new);
    assert_eq!(app.settings_json()["port"], new);
    app.stop().await;
    Ok(())
}

#[tokio::test]
async fn app_015_same_port_keeps_sessions() -> anyhow::Result<()> {
    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;
    let client = connect(port, TOKEN, "a").await?;
    let before = app.controller.mcp().sessions().list();

    app.controller.change_port(&port.to_string()).await?;

    assert_eq!(app.controller.mcp().sessions().list(), before);
    structured(&call(&client, "list_documents", json!({})).await?);
    client.cancel().await?;
    app.stop().await;
    Ok(())
}

#[tokio::test]
async fn app_016_port_in_use_is_not_saved_and_old_port_keeps_working() -> anyhow::Result<()> {
    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;
    let blocker = std::net::TcpListener::bind("127.0.0.1:0")?;
    let taken = blocker.local_addr()?.port();

    let error = app
        .controller
        .change_port(&taken.to_string())
        .await
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        format!("ポート {taken} はほかのプログラムが使っています")
    );
    assert_eq!(app.settings_json()["port"], port);
    assert_eq!(app.info().port, port);
    assert_eq!(initialize_status(port, TOKEN).await, Some(200));
    app.stop().await;
    Ok(())
}

#[tokio::test]
async fn app_017_free_port_after_failed_start_starts_listening() -> anyhow::Result<()> {
    let blocker = std::net::TcpListener::bind("127.0.0.1:0")?;
    let taken = blocker.local_addr()?.port();
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": taken, "token": TOKEN})).await?;
    assert!(matches!(app.info().status, ServerStatus::Failed { .. }));
    let new = free_port();

    app.controller.change_port(&new.to_string()).await?;

    assert_eq!(
        app.info().status_message,
        format!("待ち受け中（127.0.0.1:{new}）")
    );
    assert_eq!(initialize_status(new, TOKEN).await, Some(200));
    assert_eq!(app.settings_json()["port"], new);
    app.stop().await;
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn app_018_created_and_rewritten_settings_are_0600() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path| -> anyhow::Result<u32> {
        Ok(fs::metadata(path)?.permissions().mode() & 0o777)
    };
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(FILE_NAME);

    Settings::load(&path)?;
    assert_eq!(mode(&path)?, 0o600);

    fs::write(&path, r#"{"port": 80, "token": "x"}"#)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
    Settings::load(&path)?;
    assert_eq!(mode(&path)?, 0o600);

    // ポートの変更・トークンの作り直しで書き直したときも 0600 になる。
    let app = TestApp::start(&dir, json!({"port": free_port(), "token": TOKEN})).await?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
    app.controller.change_port(&free_port().to_string()).await?;
    assert_eq!(mode(&path)?, 0o600);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
    app.controller.regenerate_token().await?;
    assert_eq!(mode(&path)?, 0o600);
    app.stop().await;
    Ok(())
}

#[tokio::test]
async fn app_019_status_messages() -> anyhow::Result<()> {
    let port = free_port();
    let listening_dir = tempfile::tempdir()?;
    let listening = TestApp::start(&listening_dir, json!({"port": port, "token": TOKEN})).await?;
    assert_eq!(
        listening.info().status_message,
        format!("待ち受け中（127.0.0.1:{port}）")
    );

    let blocker = std::net::TcpListener::bind("127.0.0.1:0")?;
    let taken = blocker.local_addr()?.port();
    let failed_dir = tempfile::tempdir()?;
    let failed = TestApp::start(&failed_dir, json!({"port": taken, "token": TOKEN})).await?;
    assert_eq!(
        failed.info().status_message,
        format!("MCP サーバを起動できません: ポート {taken} はほかのプログラムが使っています")
    );
    listening.stop().await;
    failed.stop().await;
    Ok(())
}

/// 接続情報が変わったことを（開いているウィンドウに出し直すために）受け取り、`done` を満たすまで待つ。
async fn wait_for_info(
    receiver: &mut tokio::sync::watch::Receiver<ConnectionInfo>,
    mut done: impl FnMut(&ConnectionInfo) -> bool,
) -> ConnectionInfo {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            {
                let info = receiver.borrow_and_update();
                if done(&info) {
                    return info.clone();
                }
            }
            receiver
                .changed()
                .await
                .expect("接続情報の送り手が残っている");
        }
    })
    .await
    .expect("接続情報の変更が届く")
}

#[tokio::test]
async fn app_023_invalid_port_shows_the_reason_and_keeps_the_url() -> anyhow::Result<()> {
    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;
    let url = format!("http://127.0.0.1:{port}/mcp");

    let error = app
        .controller
        .change_port("80")
        .await
        .expect_err("80 は保存されない");
    assert_eq!(error.to_string(), "1024〜65535 の整数を入力してください");
    assert_eq!(app.info().url, url);

    let new = free_port();
    app.controller.change_port(&new.to_string()).await?;
    assert_eq!(app.info().port, new);
    assert_eq!(app.info().url, format!("http://127.0.0.1:{new}/mcp"));
    app.stop().await;
    Ok(())
}

/// 確かめのシートで「作り直す」を選んだあとの本体の動き。シート（題名・本文・ボタン・「キャンセル」）は
/// `docs/manual-tests/app.md` と e2e で確かめる（「キャンセル」では本体の作り直しを呼ばない）。
#[tokio::test]
async fn app_121_confirmed_regeneration_reaches_every_window_and_cuts_connections()
-> anyhow::Result<()> {
    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;
    // 開始ウィンドウ・接続情報のウィンドウ・設定のウィンドウのそれぞれが受け取る。
    let mut windows = [
        app.controller.subscribe(),
        app.controller.subscribe(),
        app.controller.subscribe(),
    ];
    let client = connect(port, TOKEN, "a").await?;
    structured(&call(&client, "list_documents", json!({})).await?);
    assert_eq!(app.controller.mcp().sessions().list().len(), 1);
    let mut events = EventStream::open_at(addr(port), TOKEN, &[]).await?;
    assert_eq!(events.status, 200);

    let new = app.controller.regenerate_token().await?;

    assert_ne!(new, TOKEN);
    for window in &mut windows {
        let info = wait_for_info(window, |info| info.token != TOKEN).await;
        assert_eq!(info.token, new);
        assert_eq!(
            info.command,
            format!(
                "claude mcp add --transport http with-editor http://127.0.0.1:{port}/mcp --header \"Authorization: Bearer {new}\""
            )
        );
    }
    assert!(app.controller.mcp().sessions().list().is_empty());
    assert!(
        call(&client, "list_documents", json!({})).await.is_err(),
        "それまでのセッションは終わる"
    );
    assert!(
        events
            .closed_within(std::time::Duration::from_secs(5))
            .await,
        "/events の接続が切れる"
    );
    app.stop().await;
    Ok(())
}

/// APP-121 の確かめの中身: 題名・本文・ボタン（「キャンセル」と「作り直す」）。シートの出し方とボタンの並び・既定は
/// `docs/manual-tests/app.md` で確かめる。
#[test]
fn app_121_confirmation_has_the_title_body_and_buttons() {
    let confirmation = with_editor_core::settings::regenerate_confirmation();
    assert_eq!(confirmation.title, "トークンを作り直しますか？");
    assert_eq!(
        confirmation.body,
        "接続中のエージェントはすべて切断され、イベントの流れ（SSE）の接続も切れます。エージェントには新しいトークンで登録し直す必要があります。この操作は取り消せません。"
    );
    assert_eq!(confirmation.cancel, "キャンセル");
    assert_eq!(confirmation.reopen, "作り直す");
}

/// APP-121・APP-122 の「キャンセル」（Return・Esc も既定の「キャンセル」）と、シートを出せずに答えが来ないとき: 答えを
/// 待ってから「作り直す」のときだけ作り直す本体の処理（`regenerate_token_if_confirmed`。Tauri のコマンドが呼ぶ）に
/// 答えを渡し、トークン・設定ファイル・それまでのセッション・`/events` の接続がそのままなことを確かめる。答えを返す前
/// （シートが出ている間）にも何も変わっていないことを確かめる。`/events` が切れていなかったことは、そのあと
/// 「作り直す」を選んだときに切れることで確かめる（実時間で待たない）。
#[tokio::test]
async fn app_121_121_cancelled_confirmation_keeps_token_sessions_and_events() -> anyhow::Result<()>
{
    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;
    let client = connect(port, TOKEN, "a").await?;
    structured(&call(&client, "list_documents", json!({})).await?);
    let mut events = EventStream::open_at(addr(port), TOKEN, &[]).await?;
    assert_eq!(events.status, 200);

    // 「キャンセル」（Some(false)）と、答えが来ない（None）。古いトークンでの initialize もセッションを 1 つ足す。
    for (sessions, answer) in (1..).zip([Some(false), None]) {
        let result = app
            .controller
            .regenerate_token_if_confirmed(async {
                assert_eq!(app.info().token, TOKEN, "答える前には作り直さない");
                assert_eq!(app.settings_json()["token"], TOKEN);
                answer
            })
            .await?;
        assert_eq!(result, None, "{answer:?}: 作り直さない");
        assert_eq!(app.info().token, TOKEN);
        assert_eq!(app.settings_json()["token"], TOKEN);
        structured(&call(&client, "list_documents", json!({})).await?);
        assert_eq!(app.controller.mcp().sessions().list().len(), sessions);
        assert_eq!(initialize_status(port, TOKEN).await, Some(200));
    }

    // もう一度押して「作り直す」（Some(true)）を選ぶと、ここまで続いていた /events の接続が切れる。
    let info = app
        .controller
        .regenerate_token_if_confirmed(async {
            assert_eq!(app.info().token, TOKEN, "答える前には作り直さない");
            Some(true)
        })
        .await?
        .expect("作り直す");
    assert_ne!(info.token, TOKEN);
    assert_eq!(app.info().token, info.token);
    assert_eq!(app.settings_json()["token"], info.token);
    assert!(
        events
            .closed_within(std::time::Duration::from_secs(5))
            .await,
        "キャンセルのあとも続いていた /events の接続が、作り直しで切れる"
    );
    assert!(call(&client, "list_documents", json!({})).await.is_err());
    app.stop().await;
    Ok(())
}

#[tokio::test]
async fn app_025_changed_port_is_sent_to_every_window() -> anyhow::Result<()> {
    let old = free_port();
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": old, "token": TOKEN})).await?;
    // 開始ウィンドウと接続情報のウィンドウ。
    let mut windows = [app.controller.subscribe(), app.controller.subscribe()];
    let new = free_port();

    app.controller.change_port(&new.to_string()).await?;

    for window in &mut windows {
        let info = wait_for_info(window, |info| info.port == new).await;
        assert_eq!(info.url, format!("http://127.0.0.1:{new}/mcp"));
        assert_eq!(
            info.command,
            format!(
                "claude mcp add --transport http with-editor http://127.0.0.1:{new}/mcp --header \"Authorization: Bearer {TOKEN}\""
            )
        );
        assert_eq!(
            info.status_message,
            format!("待ち受け中（127.0.0.1:{new}）")
        );
    }
    app.stop().await;
    Ok(())
}

// ---- 終了・すべて閉じる（APP-036・APP-056〜APP-059） ----

/// `dir` に `name` のファイルを `content` で書く。
fn write_file(dir: &tempfile::TempDir, name: &str, content: &str) -> anyhow::Result<PathBuf> {
    let path = fs::canonicalize(dir.path())?.join(name);
    fs::write(&path, content)?;
    Ok(path)
}

/// Cmd+Q: すべての文書を対象にした確かめ。
fn quit<'a>(windows: &'a DocumentWindows, registry: &'a Registry) -> Closer<'a> {
    let labels = windows.labels();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    Closer::new(windows, registry, &labels)
}

#[tokio::test]
async fn app_056_cmd_q_right_after_typing_asks_and_save_writes_then_quits() -> anyhow::Result<()> {
    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let files = tempfile::tempdir()?;
    let a = write_file(&files, "a.md", "一\n")?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open_in(&windows, &app.registry, &a)?;
    let client = connect(port, TOKEN, "a").await?;
    assert_eq!(initialize_status(port, TOKEN).await, Some(200));

    // 打った直後に Cmd+Q: 終わらず、FILE-064 と同じ確かめのダイアログを出す。
    window.type_at_end(&windows, "追記")?;
    let mut closer = quit(&windows, &app.registry);
    let Step::Confirm { dialog, .. } = closer.next() else {
        panic!("確かめのダイアログが出る");
    };
    assert_eq!(dialog.title, "“a.md” への変更を保存しますか？");
    assert_eq!(
        initialize_status(port, TOKEN).await,
        Some(200),
        "まだ終わらない"
    );

    // 「保存」: 書いてから終わる。
    closer.confirm(Answer::Save);
    assert_eq!(closer.next(), Step::Close);
    app.stop().await;

    assert_eq!(fs::read_to_string(&a)?, "一\n追記");
    assert_eq!(initialize_status(port, TOKEN).await, None);
    assert!(call(&client, "list_documents", json!({})).await.is_err());
    Ok(())
}

#[tokio::test]
async fn app_057_cmd_q_with_two_edited_documents_asks_once_for_both() -> anyhow::Result<()> {
    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let files = tempfile::tempdir()?;
    let a = write_file(&files, "a.md", "一\n")?;
    let b = write_file(&files, "b.md", "二\n")?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;
    let windows = DocumentWindows::new();
    let first = FakeWindow::open_in(&windows, &app.registry, &a)?;
    let second = FakeWindow::open_in(&windows, &app.registry, &b)?;
    let client = connect(port, TOKEN, "a").await?;
    first.type_at_end(&windows, "A")?;
    second.type_at_end(&windows, "B")?;

    // Cmd+Q から「キャンセル」: 終わらず、MCP の接続が続けてできる。
    let mut closer = quit(&windows, &app.registry);
    let Step::Confirm { documents, dialog } = closer.next() else {
        panic!("確かめのダイアログが出る");
    };
    assert_eq!(documents, [first.label.clone(), second.label.clone()]);
    assert_eq!(dialog.title, "保存していない変更のある文書が 2 個あります");
    assert_eq!(
        dialog.body,
        "保存しないと、変更は失われます。\n\na.md\nb.md"
    );
    assert_eq!(
        [dialog.save, dialog.dont_save, dialog.cancel],
        ["すべて保存", "保存しない", "キャンセル"]
    );
    closer.confirm(Answer::Cancel);
    assert_eq!(closer.next(), Step::Cancelled);
    let listed = structured(&call(&client, "list_documents", json!({})).await?);
    assert_eq!(listed["documents"].as_array().unwrap().len(), 2);

    // もう一度 Cmd+Q から「保存しない」: 両方のファイルを変えずに終わる。
    let mut closer = quit(&windows, &app.registry);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::DontSave);
    assert_eq!(closer.next(), Step::Close);
    app.stop().await;
    assert_eq!(fs::read_to_string(&a)?, "一\n");
    assert_eq!(fs::read_to_string(&b)?, "二\n");
    assert_eq!(initialize_status(port, TOKEN).await, None);

    // 開き直して同じように編集し、Cmd+Q から「すべて保存」: 両方を書いてから終わる。
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;
    let windows = DocumentWindows::new();
    let first = FakeWindow::open_in(&windows, &app.registry, &a)?;
    let second = FakeWindow::open_in(&windows, &app.registry, &b)?;
    first.type_at_end(&windows, "A")?;
    second.type_at_end(&windows, "B")?;
    let mut closer = quit(&windows, &app.registry);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::Save);
    assert_eq!(closer.next(), Step::Close);
    app.stop().await;

    assert_eq!(fs::read_to_string(&a)?, "一\nA");
    assert_eq!(fs::read_to_string(&b)?, "二\nB");
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn app_058_cmd_q_save_with_unwritable_file_asks_cannot_close_and_cancel_keeps_running()
-> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let files = tempfile::tempdir()?;
    let a = write_file(&files, "a.md", "一\n")?;
    fs::set_permissions(&a, fs::Permissions::from_mode(0o444))?;
    if fs::OpenOptions::new().append(true).open(&a).is_ok() {
        eprintln!("権限を外しても書けるので確かめない（root で動いている）");
        return Ok(());
    }
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open_in(&windows, &app.registry, &a)?;
    let client = connect(port, TOKEN, "a").await?;
    window.type_at_end(&windows, "追記")?;

    // Cmd+Q から「保存」: a.md が書けないので終わらず、閉じられないときのダイアログを出す。
    let mut closer = quit(&windows, &app.registry);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::Save);
    let Step::CannotClose { document, dialog } = closer.next() else {
        panic!("閉じられないときのダイアログが出る");
    };
    assert_eq!(document, window.label);
    assert_eq!(dialog.title, "閉じられません");
    assert_eq!(dialog.body, "保存できません: 書き込みの権限がありません");
    assert_eq!(
        [dialog.discard, dialog.cancel],
        ["保存せずに閉じる", "キャンセル"]
    );

    // 「キャンセル」: 終わらず、a.md のウィンドウが残り、MCP の接続が続けてできる。
    closer.cannot_close(false);
    assert_eq!(closer.next(), Step::Cancelled);
    assert!(windows.labels().contains(&window.label));
    let listed = structured(&call(&client, "list_documents", json!({})).await?);
    assert_eq!(listed["documents"].as_array().unwrap().len(), 1);
    assert_eq!(initialize_status(port, TOKEN).await, Some(200));

    // もう一度 Cmd+Q から「保存」・「保存せずに閉じる」: 終わる。
    let mut closer = quit(&windows, &app.registry);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::Save);
    assert!(matches!(closer.next(), Step::CannotClose { .. }));
    closer.cannot_close(true);
    assert_eq!(closer.next(), Step::Close);
    app.stop().await;
    let bytes = fs::read(&a)?;
    fs::set_permissions(&a, fs::Permissions::from_mode(0o644))?;

    assert_eq!(bytes, "一\n".as_bytes());
    assert_eq!(initialize_status(port, TOKEN).await, None);
    Ok(())
}

/// APP-059 の本体の側: Dock の「終了」は Cmd+Q と同じ終了の手順（すべての文書を対象にした確かめ）を通る。
/// Dock のメニューからこの手順を呼ぶことは `docs/manual-tests/app.md` の手順で確かめる。
#[tokio::test]
async fn app_059_dock_quit_asks_like_cmd_q_and_quits_without_asking_when_nothing_is_unsaved()
-> anyhow::Result<()> {
    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let files = tempfile::tempdir()?;
    let a = write_file(&files, "a.md", "一\n")?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open_in(&windows, &app.registry, &a)?;
    window.type_at_end(&windows, "追記")?;

    // a.md を編集して「終了」: Cmd+Q と同じ確かめのダイアログ。「キャンセル」で終わらない。
    let mut closer = quit(&windows, &app.registry);
    let Step::Confirm { dialog, .. } = closer.next() else {
        panic!("確かめのダイアログが出る");
    };
    assert_eq!(dialog.title, "“a.md” への変更を保存しますか？");
    assert_eq!(
        [dialog.save, dialog.dont_save, dialog.cancel],
        ["保存", "保存しない", "キャンセル"]
    );
    closer.confirm(Answer::Cancel);
    assert_eq!(closer.next(), Step::Cancelled);
    assert!(windows.document(&window.label).is_some());
    assert_eq!(initialize_status(port, TOKEN).await, Some(200));

    // 未保存の文書がないとき（Cmd+S で書いたあと）: 確かめを出さずに終わる。
    windows.save(&window.label)?;
    let mut closer = quit(&windows, &app.registry);
    assert_eq!(closer.next(), Step::Close, "確かめを出さない");
    app.stop().await;

    assert_eq!(fs::read_to_string(&a)?, "一\n追記");
    assert_eq!(initialize_status(port, TOKEN).await, None);
    Ok(())
}

#[tokio::test]
async fn app_036_session_keeps_working_after_closing_every_document_window() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "二\n")?;
    let windows = DocumentWindows::new();
    let tabs = SharedTabs::default();
    watch_selection(&server, &tabs, &windows);
    let first = FakeWindow::open(&windows, &server, &a)?;
    let second = FakeWindow::open(&windows, &server, &b)?;
    let window = {
        let mut tabs = tabs.lock().unwrap();
        tabs.place(&first.label);
        tabs.place(&second.label).window().to_owned()
    };
    let client = server.connect().await?;
    let listed = structured(&call(&client, "list_documents", json!({})).await?);
    assert_eq!(listed["documents"].as_array().unwrap().len(), 2);

    // 文書のウィンドウの閉じるボタン: すべてのタブの文書を閉じてから、ウィンドウをなくす。
    assert_eq!(
        Closer::new(&windows, &server.registry, &[&first.label, &second.label]).next(),
        Step::Close
    );
    tabs.lock().unwrap().remove_window(&window);

    assert!(windows.is_empty());
    assert!(tabs.lock().unwrap().is_empty());
    let listed = structured(&call(&client, "list_documents", json!({})).await?);
    assert_eq!(listed["documents"], json!([]));
    client.cancel().await?;
    server.stop().await
}

// ---- イベントの流れ（SSE）の行（APP-063）の本体の側 ----

fn events_command_of(port: u16, token: &str) -> String {
    format!(
        "curl -N -H \"Authorization: Bearer {token}\" http://127.0.0.1:{port}/events | grep --line-buffered \"^data: \""
    )
}

#[tokio::test]
async fn app_063_events_command_follows_the_port_and_the_token() -> anyhow::Result<()> {
    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;
    assert_eq!(app.info().events_command, events_command_of(port, TOKEN));
    // 39217 のときの値（SPEC の例）。待ち受けはしない。
    assert_eq!(
        with_editor_core::server::events_command(DEFAULT_PORT, TOKEN),
        format!(
            "curl -N -H \"Authorization: Bearer {TOKEN}\" http://127.0.0.1:39217/events | grep --line-buffered \"^data: \""
        )
    );
    let mut window = app.controller.subscribe();

    let new_port = free_port();
    app.controller.change_port(&new_port.to_string()).await?;
    let info = wait_for_info(&mut window, |info| info.port == new_port).await;
    assert_eq!(info.events_command, events_command_of(new_port, TOKEN));

    let token = app.controller.regenerate_token().await?;
    let info = wait_for_info(&mut window, |info| info.token == token).await;
    assert_eq!(info.events_command, events_command_of(new_port, &token));
    app.stop().await;
    Ok(())
}

// ---- エディタの表示の設定（APP-109・APP-110 と、APP-112・APP-115 の本体の側） ----
//
// 画面への当て方・設定のウィンドウ・メニューは e2e/editor.spec.ts・e2e/app.spec.ts と docs/manual-tests/editor.md で
// 確かめる。ここでは設定ファイルの読み書きと、本体が持つ値（画面に送る値）を確かめる。

/// エディタの表示の設定の既定値。
fn editor_defaults() -> EditorSettings {
    EditorSettings {
        editor_font_family: "ui-monospace",
        editor_font_size: 14,
        line_wrapping: true,
    }
}

#[tokio::test]
async fn app_109_invalid_editor_settings_are_replaced_and_port_and_token_kept() -> anyhow::Result<()>
{
    let port = free_port();
    for content in [
        json!({"port": port, "token": TOKEN, "editorFontSize": 80, "editorFontFamily": "Comic"}),
        json!({
            "port": port,
            "token": TOKEN,
            "editorFontSize": 14.5,
            "editorFontFamily": "menlo",
            "lineWrapping": "no",
        }),
    ] {
        let app_dir = tempfile::tempdir()?;
        let app = TestApp::start(&app_dir, content.clone()).await?;

        assert_eq!(
            app.controller.editor_settings(),
            editor_defaults(),
            "{content}"
        );
        assert_eq!(
            app.settings_json(),
            json!({
                "port": port,
                "token": TOKEN,
                "editorFontFamily": "ui-monospace",
                "editorFontSize": 14,
                "lineWrapping": true,
                "chatPanelOpen": false,
                "chatPanelWidth": 360,
            }),
            "{content}"
        );
        assert_eq!(app.info().port, port);
        assert_eq!(app.info().token, TOKEN);
        app.stop().await;
    }
    Ok(())
}

#[tokio::test]
async fn app_110_missing_editor_settings_are_added_and_valid_ones_are_used() -> anyhow::Result<()> {
    let port = free_port();
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": port, "token": TOKEN})).await?;

    assert_eq!(app.controller.editor_settings(), editor_defaults());
    assert_eq!(
        app.settings_json(),
        json!({
            "port": port,
            "token": TOKEN,
            "editorFontFamily": "ui-monospace",
            "editorFontSize": 14,
            "lineWrapping": true,
            "chatPanelOpen": false,
            "chatPanelWidth": 360,
        })
    );
    app.stop().await;

    let app_dir = tempfile::tempdir()?;
    let original = json!({
        "port": port,
        "token": TOKEN,
        "editorFontFamily": "Menlo",
        "editorFontSize": 20,
        "lineWrapping": false,
        "chatPanelOpen": false,
        "chatPanelWidth": 360,
    })
    .to_string();
    fs::write(app_dir.path().join(FILE_NAME), &original)?;
    let app = TestApp::start_in(&app_dir).await?;

    assert_eq!(
        app.controller.editor_settings(),
        EditorSettings {
            editor_font_family: "Menlo",
            editor_font_size: 20,
            line_wrapping: false,
        }
    );
    assert_eq!(fs::read_to_string(app.settings_path())?, original);
    app.stop().await;
    Ok(())
}

/// APP-112 の本体の側: 範囲の外の大きさは理由の文で断って保存せず、範囲の中なら保存して送り、増減のボタンは 1 ずつ変える。
#[tokio::test]
async fn app_112_font_size_input_is_checked_saved_and_stepped() -> anyhow::Result<()> {
    let app_dir = tempfile::tempdir()?;
    let app = TestApp::start(&app_dir, json!({"port": free_port(), "token": TOKEN})).await?;
    let mut windows = app.controller.subscribe_editor_settings();

    let error = app
        .controller
        .change_editor_settings(EditorSettingsChange::FontSize("40".to_owned()))
        .await
        .unwrap_err();
    assert_eq!(error, EditorSettingsError::InvalidFontSize);
    assert_eq!(error.to_string(), "9〜36 の整数を入力してください");
    assert_eq!(app.settings_json()["editorFontSize"], 14);
    assert!(!windows.has_changed()?);

    let changed = app
        .controller
        .change_editor_settings(EditorSettingsChange::FontSize("18".to_owned()))
        .await?;
    assert_eq!(changed.editor_font_size, 18);
    assert_eq!(app.settings_json()["editorFontSize"], 18);
    assert_eq!(windows.borrow_and_update().editor_font_size, 18);

    let stepped = app
        .controller
        .change_editor_settings(EditorSettingsChange::StepFontSize(1))
        .await?;
    assert_eq!(stepped.editor_font_size, 19);
    assert_eq!(app.settings_json()["editorFontSize"], 19);
    app.stop().await;
    Ok(())
}

/// APP-115 の本体の側: 設定ファイルを書けなくても、メモリの値を変えて送り、接続情報に「設定を保存できません」を出す。
#[cfg(unix)]
#[tokio::test]
async fn app_115_unwritable_settings_still_change_the_editor_settings() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let port = free_port();
    let dir = tempfile::tempdir()?;
    // 書き直しの要らない設定ファイルを置き、フォルダに書き込みの権限をなくす。
    let original = json!({
        "port": port,
        "token": TOKEN,
        "editorFontFamily": "ui-monospace",
        "editorFontSize": 14,
        "lineWrapping": true,
        "chatPanelOpen": false,
        "chatPanelWidth": 360,
    });
    fs::write(dir.path().join(FILE_NAME), original.to_string())?;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500))?;
    let result = async {
        let app = TestApp::start_in(&dir).await?;
        assert_eq!(app.info().save_error, None);
        let mut windows = app.controller.subscribe_editor_settings();

        app.controller
            .change_editor_settings(EditorSettingsChange::StepFontSize(1))
            .await?;

        assert_eq!(windows.borrow_and_update().editor_font_size, 15);
        let save_error = app.info().save_error.unwrap_or_default();
        assert!(
            save_error.starts_with("設定を保存できません: "),
            "{save_error}"
        );
        assert_eq!(app.settings_json(), original);
        app.stop().await;
        anyhow::Ok(())
    }
    .await;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
    result
}

#[test]
fn app_134_language_is_first_japanese_or_english_in_preferred_list() {
    use with_editor_core::i18n::{Language, choose_language};
    let cases: [(&[&str], Language); 7] = [
        (&["ja-JP"], Language::Ja),
        (&["ja"], Language::Ja),
        (&["en-US"], Language::En),
        (&["fr-FR", "ja-JP"], Language::Ja),
        (&["zh-Hans-CN", "en-GB", "ja-JP"], Language::En),
        (&["fr-FR"], Language::En),
        (&[], Language::En),
    ];
    for (preferred, expected) in cases {
        assert_eq!(choose_language(preferred), expected, "{preferred:?}");
    }
}

#[test]
fn app_135_english_and_japanese_tables_have_same_non_empty_keys() {
    use std::collections::BTreeSet;
    use with_editor_core::i18n::{EN_JSON, JA_JSON};
    let ja: serde_json::Map<String, Value> = serde_json::from_str(JA_JSON).unwrap();
    let en: serde_json::Map<String, Value> = serde_json::from_str(EN_JSON).unwrap();
    let ja_keys: BTreeSet<&String> = ja.keys().collect();
    let en_keys: BTreeSet<&String> = en.keys().collect();
    assert_eq!(
        ja_keys.symmetric_difference(&en_keys).collect::<Vec<_>>(),
        Vec::<&&String>::new(),
        "片方にしかないキー"
    );
    assert!(!ja_keys.is_empty());
    for (name, table) in [("ja", &ja), ("en", &en)] {
        for (key, value) in table {
            let text = value
                .as_str()
                .unwrap_or_else(|| panic!("{name}: {key} が文字列でない"));
            assert!(!text.trim().is_empty(), "{name}: {key} が空");
        }
    }
}

/// APP-137 の比べる元: 日本語のまま動かしたときの `NOT_OPEN` のエラーとフックの理由の文。
/// 英語にして動かす側は `tests/language_en.rs` で、同じ文と比べる。
#[tokio::test]
async fn app_137_japanese_baseline_of_not_open_and_hook_reason() -> anyhow::Result<()> {
    use crate::support::{TOKEN, TestServer, borrow, call, error_text, path_str};
    assert_eq!(
        with_editor_core::i18n::language(),
        with_editor_core::i18n::Language::Ja
    );
    let server = TestServer::start().await?;
    let a = server.open("a.md", "一\n")?;
    let client = server.connect().await?;

    let result = call(&client, "read_document", json!({"documentId": "doc-999"})).await?;
    assert_eq!(
        error_text(&result),
        "NOT_OPEN: doc-999 はアプリで開いていません。list_documents で開いている文書を確かめてください。"
    );

    let mut headers = server.headers(Some(TOKEN));
    headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
    let response = server
        .http(
            "POST",
            "/hooks/claude-code/pre-tool-use",
            &borrow(&headers),
            &json!({"tool_name": "Edit", "tool_input": {"file_path": path_str(&a)}}).to_string(),
        )
        .await?;
    assert_eq!(response.status, 200, "{response:?}");
    let output: Value = serde_json::from_str(&response.body)?;
    assert_eq!(output["hookSpecificOutput"]["permissionDecision"], "deny");
    assert_eq!(
        output["hookSpecificOutput"]["permissionDecisionReason"],
        format!(
            "{} は with-editor で開いている文書で、人間が同時に編集しています。Edit・Write などでファイルを書き換えず、MCP の with-editor のツールを使ってください（read_document で読み、replace_text・insert_text・replace_section で編集。表の文書は read_table・set_cells などを使う）。",
            path_str(&a)
        )
    );
    client.cancel().await?;
    server.stop().await
}
