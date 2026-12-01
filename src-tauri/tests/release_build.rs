//! 受け入れテスト: 配るビルドは WebDriver の口を持たない（`docs/spec/app.md` の「開発用のビルドのテストの口」、
//! APP-141）。
//!
//! `npx tauri build` で作った `with-editor.app`（環境変数 `WITH_EDITOR_RELEASE_APP`。既定はリポジトリの
//! `target/release/bundle/macos/with-editor.app`）を一時の `HOME` で起動して確かめる。ビルドに数分かかるので
//! `make check-release-app` から流す（`#[ignore]`）。依存に `tauri-plugin-webdriver` が入っていないことは、同じ
//! make のターゲットが `cargo tree` で確かめる。
//!
//! 読み替え:
//! - 「MCP のポート（既定 `39217`）」は、手元で動いているアプリとぶつからないよう、設定ファイルに書いた空いている
//!   ポートにする
//! - 「実行ファイルに WebDriver の口の処理が入っていない」は、実行ファイルに `tauri-plugin-webdriver` の名前・
//!   待ち受けの文言が含まれないことで確かめる
#![cfg(target_os = "macos")]

mod support;

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use support::{
    App, Home, IDENTIFIER, Launch, RELEASE_IDENTIFIER, WAIT, WEBDRIVER_PORT, accepts, ax::Ax,
    document_names, eventually, listening, mcp_status, read_settings,
};

/// 配るビルドの既定のポートと、開発用のビルドの既定のポート（APP-168・APP-169）。
const RELEASE_PORT: u16 = 39217;
const DEV_PORT: u16 = 39218;

/// `tauri-plugin-webdriver` が実行ファイルに入っていれば残る文字列（クレートの名前・待ち受けの文言）。
const WEBDRIVER_MARKERS: [&str; 3] = [
    "tauri_plugin_webdriver",
    "tauri-plugin-webdriver",
    "WebDriver server listening",
];

fn release_app() -> PathBuf {
    std::env::var_os("WITH_EDITOR_RELEASE_APP")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../target/release/bundle/macos/with-editor.app")
        })
}

/// `bytes` に含まれる `markers` の文字列。
fn found_markers<'a>(bytes: &[u8], markers: &[&'a str]) -> Vec<&'a str> {
    markers
        .iter()
        .copied()
        .filter(|marker| {
            bytes
                .windows(marker.len())
                .any(|window| window == marker.as_bytes())
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "配るビルド（npx tauri build）を起動する。make check-release-app で流す"]
async fn app_141_release_build_has_no_webdriver_port_and_listens_only_on_mcp_port()
-> anyhow::Result<()> {
    let app_bundle = release_app();
    let binary = app_bundle.join("Contents/MacOS/with-editor");
    anyhow::ensure!(
        binary.exists(),
        "{} がない（npx tauri build で作る）",
        binary.display()
    );
    let found = found_markers(&fs::read(&binary)?, &WEBDRIVER_MARKERS);
    assert!(
        found.is_empty(),
        "実行ファイルに WebDriver の口の処理がある: {found:?}"
    );

    anyhow::ensure!(
        !accepts(WEBDRIVER_PORT),
        "127.0.0.1:{WEBDRIVER_PORT} をほかのプログラムが使っている（開発用のビルドのアプリが動いていないか確かめる）"
    );
    // 配るビルドのアプリのデータのフォルダ（local.with-editor.desktop）に設定ファイルを置く。
    let home = Home::for_identifier(RELEASE_IDENTIFIER)?;
    // 開発用のビルドが口を開く環境変数（WITH_EDITOR_WEBDRIVER=1）は付けて起動する（付けても口がないことを確かめる）。
    let mut app = App::start_binary(
        &home,
        &binary,
        Launch {
            without_webdriver: true,
            ..Launch::default()
        },
    )
    .await?;
    // 開始ウィンドウが出た（MCP が応え、文書がない。tests/launch.rs と同じ読み替え）。
    let documents = eventually(
        "MCP の list_documents が成功しない",
        Duration::from_secs(30),
        || async { Ok(app.list_documents().await.ok()) },
    )
    .await?;
    assert!(
        documents.is_empty(),
        "出ているのは開始ウィンドウだけ: {documents:?}"
    );
    app.assert_running()?;

    assert!(
        !accepts(WEBDRIVER_PORT),
        "127.0.0.1:{WEBDRIVER_PORT} への接続は拒まれる"
    );
    assert_eq!(
        listening(app.pid())?,
        vec![format!("127.0.0.1:{}", app.port)],
        "待ち受けているのは MCP のポートだけ"
    );
    Ok(())
}

#[test]
fn markers_are_found_only_when_present() {
    assert_eq!(
        found_markers(b"..tauri_plugin_webdriver::init..", &WEBDRIVER_MARKERS),
        ["tauri_plugin_webdriver"]
    );
    assert!(found_markers(b"with-editor", &WEBDRIVER_MARKERS).is_empty());
}

/// `Info.plist` の `key` の値（`plutil`）。
fn plist_value(app_bundle: &Path, key: &str) -> anyhow::Result<String> {
    let output = std::process::Command::new("plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(app_bundle.join("Contents/Info.plist"))
        .output()?;
    anyhow::ensure!(output.status.success(), "plutil: {output:?}");
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn ensure_free(port: u16) -> anyhow::Result<()> {
    anyhow::ensure!(
        !accepts(port),
        "127.0.0.1:{port} をほかのプログラムが使っている（配るビルドの with-editor.app・別の開発用のビルドが動いていないか確かめる）"
    );
    Ok(())
}

fn is_token(token: &str) -> bool {
    token.len() == 64 && token.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "配るビルド（npx tauri build）を起動する。make check-release-app で流す"]
async fn app_168_release_build_keeps_identifier_data_dir_port_and_names() -> anyhow::Result<()> {
    let app_bundle = release_app();
    let binary = app_bundle.join("Contents/MacOS/with-editor");
    anyhow::ensure!(
        binary.exists(),
        "{} がない（npx tauri build で作る）",
        binary.display()
    );
    assert_eq!(
        plist_value(&app_bundle, "CFBundleIdentifier")?,
        "local.with-editor.desktop"
    );
    assert_eq!(plist_value(&app_bundle, "CFBundleName")?, "with-editor");

    ensure_free(RELEASE_PORT)?;
    let home = Home::bare(RELEASE_IDENTIFIER)?;
    let mut app = App::start_binary(
        &home,
        &binary,
        Launch {
            without_webdriver: true,
            ..Launch::default()
        },
    )
    .await?;
    app.port = RELEASE_PORT;
    let data_dir = home.data_dir_of("local.with-editor.desktop");
    let (port, token) = eventually("settings.json ができない", WAIT, || async {
        Ok(read_settings(&data_dir).ok())
    })
    .await?;
    assert_eq!(port, RELEASE_PORT);
    assert!(is_token(&token), "{token}");
    assert!(
        eventually("MCP が応えない", Duration::from_secs(30), || async {
            Ok(app.list_documents_with_token(&token).await.ok())
        })
        .await?
        .is_empty()
    );
    assert!(
        !home.data_dir_of("local.with-editor.desktop.dev").exists(),
        ".dev のフォルダを作った"
    );

    // 開始ウィンドウの題名・URL・登録するコマンドは、ウィンドウの中身を読めるとき（アクセシビリティの許可）に確かめる。
    if let Some(ax) = Ax::get("APP-168")? {
        let pid = app.pid().to_string();
        let windows = eventually("ウィンドウが出ない", WAIT, || async {
            let windows = ax.run(&["windows", &pid])?;
            let shown = windows.as_array().is_some_and(|w| !w.is_empty());
            Ok(shown.then_some(windows))
        })
        .await?;
        assert!(
            windows
                .as_array()
                .unwrap()
                .iter()
                .any(|w| w["title"] == "with-editor"),
            "開始ウィンドウの題名が with-editor: {windows}"
        );
        let tree = eventually("接続情報が出ない", WAIT, || async {
            // URL と登録するコマンドは WebView の中の文なので、AXWebArea の下もたどる（web）。
            let tree = ax.run(&["tree", &pid, "web"])?.to_string();
            Ok(tree.contains("127.0.0.1").then_some(tree))
        })
        .await?;
        assert!(
            tree.contains(&format!("http://127.0.0.1:{RELEASE_PORT}/mcp")),
            "{tree}"
        );
        assert!(
            tree.contains("claude mcp add --transport http with-editor "),
            "{tree}"
        );
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "配るビルド（npx tauri build）と開発用のビルドを同時に起動する。make check-release-app で流す"]
async fn app_169_release_and_dev_builds_run_side_by_side_without_collisions() -> anyhow::Result<()>
{
    let app_bundle = release_app();
    let binary = app_bundle.join("Contents/MacOS/with-editor");
    anyhow::ensure!(
        binary.exists(),
        "{} がない（npx tauri build で作る）",
        binary.display()
    );
    ensure_free(RELEASE_PORT)?;
    ensure_free(DEV_PORT)?;
    // 同じ HOME（どちらの設定ファイルもない状態）。
    let home = Home::bare(IDENTIFIER)?;
    let mut release = App::start_binary(
        &home,
        &binary,
        Launch {
            without_webdriver: true,
            ..Launch::default()
        },
    )
    .await?;
    release.port = RELEASE_PORT;
    let release_dir = home.data_dir_of(RELEASE_IDENTIFIER);
    let (release_port, release_token) = eventually(
        "配るビルドの settings.json ができない",
        WAIT,
        || async { Ok(read_settings(&release_dir).ok()) },
    )
    .await?;
    let a = home.write_doc("a.md", "# 開発用のビルドで開く\n")?;
    // check-release-app は webdriver の feature を付けずに組むので、開発用のビルドも WebDriver の口を待たない。
    let mut dev = App::start(
        &home,
        Launch {
            open: Some(&a),
            without_webdriver: true,
            ..Launch::default()
        },
    )
    .await?;
    dev.port = DEV_PORT;
    let dev_dir = home.data_dir_of(IDENTIFIER);
    let (dev_port, dev_token) = eventually(
        "開発用のビルドの settings.json ができない",
        WAIT,
        || async { Ok(read_settings(&dev_dir).ok()) },
    )
    .await?;

    release.assert_running()?;
    dev.assert_running()?;
    assert_eq!((release_port, dev_port), (RELEASE_PORT, DEV_PORT));
    assert_ne!(release_token, dev_token);
    assert!(
        listening(release.pid())?.contains(&format!("127.0.0.1:{RELEASE_PORT}")),
        "配るビルドが 39217 で待ち受ける"
    );
    assert!(
        listening(dev.pid())?.contains(&format!("127.0.0.1:{DEV_PORT}")),
        "開発用のビルドが 39218 で待ち受ける"
    );

    // それぞれのポートにそれぞれのトークンで list_documents が成功する。
    let dev_docs = eventually("開発用のビルドの list_documents", WAIT, || async {
        let docs = dev.list_documents_with_token(&dev_token).await.ok();
        Ok(docs.filter(|d| !document_names(d).is_empty()))
    })
    .await?;
    let release_docs = release.list_documents_with_token(&release_token).await?;
    // 開発用のビルドで開いたファイルは配るビルドに出ない。
    assert_eq!(document_names(&dev_docs), ["a.md"]);
    assert!(
        !document_names(&release_docs).contains(&"a.md".to_owned()),
        "{release_docs:?}"
    );
    // 取り違えたトークンは HTTP 401（逆も同じ）。
    assert_eq!(mcp_status(DEV_PORT, &release_token).await?, 401);
    assert_eq!(mcp_status(RELEASE_PORT, &dev_token).await?, 401);
    Ok(())
}
