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

use support::{App, Home, Launch, WEBDRIVER_PORT, accepts, eventually, listening};

/// `tauri-plugin-webdriver` が実行ファイルに入っていれば残る文字列（クレートの名前・待ち受けの文言）。
/// テストのときだけ開く画面の最初のフォルダを決める環境変数の名前（`src-tauri/src/webdriver.rs`）も、開発用のビルドに
/// だけ入る。
const WEBDRIVER_MARKERS: [&str; 4] = [
    "tauri_plugin_webdriver",
    "tauri-plugin-webdriver",
    "WebDriver server listening",
    "WITH_EDITOR_TEST_OPEN_PANEL_DIR",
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
    let home = Home::new()?;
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
