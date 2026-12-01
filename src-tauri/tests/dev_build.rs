//! 受け入れテスト（開発用のビルドの E2E）: 開発用のビルドを配るビルドと分けること（`docs/spec/app.md` の
//! 「開発用のビルドと配るビルドの分け方」、APP-164〜167）。
//!
//! 開発用のビルド（デバッグのバイナリ）を、設定ファイルのない空の `HOME` で本当に起動し、WebDriver の口（開始ウィンドウの
//! 接続情報とウィンドウの題名）とアクセシビリティの API のツール（メニュー・「について」の枠）で確かめる。配るビルドを
//! 起動する APP-168・APP-169 は `tests/release_build.rs`。`make e2e-app` から 1 つずつ流す（`#[ignore]`）。
//!
//! 読み替え:
//! - 既定のポート `39218` を使うので、そのポートをほかのプログラムが使っていないこと（別の開発用のビルドが動いて
//!   いないこと）を先に確かめる
//! - 「開始ウィンドウの題名」は WebDriver の口で読むウィンドウの題名（Tauri の `title`）
#![cfg(all(target_os = "macos", feature = "webdriver"))]

mod support;

use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use support::{
    App, Home, IDENTIFIER, Launch, RELEASE_IDENTIFIER, WAIT, accepts, ax::Ax, eventually,
    read_settings, start_window_value,
};

/// 開発用のビルドの既定のポート。
const DEV_PORT: u16 = 39218;
/// 以前のデータのフォルダの名前（`local.with-editor.app`）。
const LEGACY_IDENTIFIER: &str = "local.with-editor.desktop";
const LEGACY_OLD: &str = "local.with-editor.app";
const OLD_TOKEN: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const LEGACY_TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn ensure_dev_port_free() -> anyhow::Result<()> {
    anyhow::ensure!(
        !accepts(DEV_PORT),
        "127.0.0.1:{DEV_PORT} をほかのプログラムが使っている（別の開発用のビルドが動いていないか確かめる）"
    );
    Ok(())
}

/// 空の `HOME` で開発用のビルドを起動する（`Launch` は呼び出し側が決める）。
async fn start_bare(launch: Launch<'_>) -> anyhow::Result<(Home, App)> {
    ensure_dev_port_free()?;
    let home = Home::bare(IDENTIFIER)?;
    let mut app = App::start(&home, launch).await?;
    app.port = DEV_PORT;
    Ok((home, app))
}

/// `dir` の下のファイルの（相対パス, 中身, 更新日時）。並びは相対パスの順。
fn snapshot(dir: &Path) -> anyhow::Result<Vec<(PathBuf, Vec<u8>, SystemTime)>> {
    fn walk(
        root: &Path,
        dir: &Path,
        out: &mut Vec<(PathBuf, Vec<u8>, SystemTime)>,
    ) -> anyhow::Result<()> {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            let meta = fs::metadata(&path)?;
            if meta.is_dir() {
                walk(root, &path, out)?;
            } else {
                out.push((
                    path.strip_prefix(root)?.to_owned(),
                    fs::read(&path)?,
                    meta.modified()?,
                ));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn is_token(token: &str) -> bool {
    token.len() == 64 && token.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn app_164_dev_build_creates_dev_data_dir_with_port_39218_and_nothing_else()
-> anyhow::Result<()> {
    let (home, app) = start_bare(Launch::default()).await?;
    let wd = app.webdriver().await?;

    let url = start_window_value(&wd, "URL").await?;
    assert_eq!(url, format!("http://127.0.0.1:{DEV_PORT}/mcp"));
    let data_dir = home.data_dir_of("local.with-editor.desktop.dev");
    let (port, token) = eventually("settings.json ができない", WAIT, || async {
        Ok(read_settings(&data_dir).ok())
    })
    .await?;
    assert_eq!(port, DEV_PORT);
    assert!(is_token(&token), "64 文字の小文字の 16 進数: {token}");
    let support_dir = home.path().join("Library/Application Support");
    assert!(!support_dir.join(RELEASE_IDENTIFIER).exists());
    assert!(!support_dir.join(LEGACY_OLD).exists());
    wd.close().await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn app_165_dev_build_does_not_read_copy_or_touch_release_and_legacy_data()
-> anyhow::Result<()> {
    ensure_dev_port_free()?;
    let home = Home::bare(IDENTIFIER)?;
    let release = home.data_dir_of(LEGACY_IDENTIFIER);
    let legacy = home.data_dir_of(LEGACY_OLD);
    fs::create_dir_all(&release)?;
    fs::create_dir_all(&legacy)?;
    fs::write(
        release.join("settings.json"),
        format!("{{\"port\": 41001, \"token\": \"{OLD_TOKEN}\"}}"),
    )?;
    fs::write(
        release.join("session.json"),
        r#"{"version":1,"keepWindows":false,"windows":[]}"#,
    )?;
    fs::write(release.join("recent.json"), r#"{"version":1,"paths":[]}"#)?;
    fs::write(
        legacy.join("settings.json"),
        format!("{{\"port\": 41002, \"token\": \"{LEGACY_TOKEN}\"}}"),
    )?;
    let before = (snapshot(&release)?, snapshot(&legacy)?);

    let mut app = App::start(&home, Launch::default()).await?;
    app.port = DEV_PORT;
    let wd = app.webdriver().await?;
    let url = start_window_value(&wd, "URL").await?;
    let token = start_window_value(&wd, "トークン").await?;
    assert_eq!(url, format!("http://127.0.0.1:{DEV_PORT}/mcp"));
    assert_ne!(token, OLD_TOKEN);
    assert_ne!(token, LEGACY_TOKEN);
    wd.close().await?;

    let dev = home.data_dir_of(IDENTIFIER);
    assert!(!dev.join("session.json").exists(), "session.json を写した");
    assert!(!dev.join("recent.json").exists(), "recent.json を写した");
    assert_eq!(
        (snapshot(&release)?, snapshot(&legacy)?),
        before,
        "配るビルドと以前のデータのフォルダの一覧・中身・更新日時が変わった"
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn app_166_dev_build_register_command_uses_with_editor_dev_name() -> anyhow::Result<()> {
    let (_home, app) = start_bare(Launch::default()).await?;
    let wd = app.webdriver().await?;

    let token = start_window_value(&wd, "トークン").await?;
    let command = start_window_value(&wd, "Claude Code に登録するコマンド").await?;
    assert_eq!(
        command,
        format!(
            "claude mcp add --transport http with-editor-dev http://127.0.0.1:{DEV_PORT}/mcp --header \"Authorization: Bearer {token}\""
        )
    );
    wd.close().await
}

/// アプリのメニュー（アップルのメニューの次）の項目の題名。メニューバーの題名はバンドルの名前かプロセスの名前で
/// （`cargo test` で組んだバンドルのないバイナリでは `with-editor`）、Tauri で付けた題名とは限らないので、位置で取る。
const APP_MENU: &str = "@app";

fn app_menu_titles(ax: &Ax, pid: u32) -> anyhow::Result<Vec<String>> {
    Ok(ax
        .menu(pid, APP_MENU)?
        .iter()
        .filter_map(|item| item["title"].as_str().map(str::to_owned))
        .collect())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn app_167_dev_build_names_window_menu_and_about_panel_with_editor_dev_in_japanese()
-> anyhow::Result<()> {
    let (_home, app) = start_bare(Launch::default()).await?;
    let wd = app.webdriver().await?;
    start_window_value(&wd, "URL").await?;
    assert_eq!(wd.native_title("main").await?, "with-editor Dev");
    // メニューと「について」の枠はアクセシビリティの許可がないと確かめられない（題名は上で確かめた）。
    let Some(ax) = Ax::get("APP-167")? else {
        return wd.close().await;
    };

    ax.activate(app.pid())?;
    let titles = eventually("アプリのメニューが取れない", WAIT, || async {
        let titles = app_menu_titles(&ax, app.pid()).unwrap_or_default();
        Ok((!titles.is_empty()).then_some(titles))
    })
    .await?;
    for want in [
        "with-editor Dev について",
        "with-editor Dev を隠す",
        "with-editor Dev を終了",
    ] {
        assert!(
            titles.iter().any(|t| t == want),
            "「{want}」がない: {titles:?}"
        );
    }
    ax.press_menu(app.pid(), APP_MENU, "with-editor Dev について")?;
    about_panel_names_app(&ax, &app).await?;
    wd.close().await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make e2e-app で流す"]
async fn app_167_dev_build_names_menu_and_about_panel_with_editor_dev_in_english()
-> anyhow::Result<()> {
    let Some(ax) = Ax::get("APP-167")? else {
        return Ok(());
    };
    let (_home, app) = start_bare(Launch {
        english: true,
        ..Launch::default()
    })
    .await?;
    let wd = app.webdriver().await?;
    start_window_value(&wd, "URL").await?;

    ax.activate(app.pid())?;
    let titles = eventually("アプリのメニューが取れない", WAIT, || async {
        let titles = app_menu_titles(&ax, app.pid()).unwrap_or_default();
        Ok((!titles.is_empty()).then_some(titles))
    })
    .await?;
    for want in [
        "About with-editor Dev",
        "Hide with-editor Dev",
        "Quit with-editor Dev",
    ] {
        assert!(
            titles.iter().any(|t| t == want),
            "「{want}」がない: {titles:?}"
        );
    }
    ax.press_menu(app.pid(), APP_MENU, "About with-editor Dev")?;
    about_panel_names_app(&ax, &app).await?;
    wd.close().await
}

/// 「について」の枠に、アプリの名前 `with-editor Dev` が出るまで待つ。
async fn about_panel_names_app(ax: &Ax, app: &App) -> anyhow::Result<()> {
    eventually(
        "「について」の枠にアプリの名前が出ない",
        WAIT,
        || async {
            let tree = ax
                .run(&["tree", &app.pid().to_string()])
                .unwrap_or_default();
            Ok(tree.to_string().contains("with-editor Dev").then_some(()))
        },
    )
    .await
}
