//! 開発用のビルドだけが持つ WebDriver の口（`docs/spec/app.md` の「開発用のビルドのテストの口」）。
//!
//! `webdriver` の feature を付けたデバッグのビルドでだけ組み込む（`lib.rs` の `cfg`。リリースのビルドで feature を
//! 付けると `compile_error!` で止まる）。待ち受けは `tauri-plugin-webdriver` が `127.0.0.1` だけに開く。
//! ほかのプログラムが [`ADDRESS`] を使っているときは口を開かずに起動を続ける（プラグインは待ち受けに失敗すると
//! 自分のスレッドで panic するので、先に確かめて登録しない）。
//!
//! 口は認証も Host・Origin の検査もない（プラグインの axum のサーバに層を足せない）。開いていると、手元のブラウザで
//! 開いた Web のページが DNS の rebinding で `127.0.0.1:4445` に届き、WebView でスクリプトを動かせる。そのため
//! 環境変数 [`ENABLE_ENV`] が `1` のときだけ開く（`make e2e-app` のテストが起動するときに付ける。`make dev` では
//! 付けない）。決定の理由は `docs/adr/2026-11-30-webdriver-port-opt-in-env.md`。
//! 決定の理由は `docs/adr/2026-11-30-macos-e2e-embedded-webdriver-and-ax.md`。

use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener},
};

use tauri::{Builder, Runtime};

/// WebDriver の口の待ち受け（`127.0.0.1` だけ）。
pub const ADDRESS: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 4445);

/// `1` のときだけ WebDriver の口を開く環境変数。
pub const ENABLE_ENV: &str = "WITH_EDITOR_WEBDRIVER";

/// テストのときだけ、Cmd+O の開く画面（NSOpenPanel）の最初のフォルダを決める環境変数。[`ENABLE_ENV`] が `1` の
/// ときだけ読む。開く画面の「フォルダへ移動」の欄にパスを打つ経路は macOS 15 のホストの runner で確定が効かないため、
/// E2E は最初のフォルダの一覧から選ぶ（`docs/adr/2026-12-01-test-open-panel-directory-env.md`）。
pub const OPEN_PANEL_DIR_ENV: &str = "WITH_EDITOR_TEST_OPEN_PANEL_DIR";

/// 環境変数 [`ENABLE_ENV`] の値 `value` が口を開く指示か（`1` だけ）。
fn requested(value: Option<&str>) -> bool {
    value == Some("1")
}

/// [`ENABLE_ENV`] が `1` で、[`ADDRESS`] で待ち受けられれば WebDriver の口のプラグインを登録する。環境変数がなければ
/// 何もしない。待ち受けられなければ理由を出し、口を持たずに起動する（MCP・ウィンドウ・文書の扱いは変わらない）。
pub fn register<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    if !requested(std::env::var(ENABLE_ENV).ok().as_deref()) {
        return builder;
    }
    match available(ADDRESS) {
        Ok(()) => builder.plugin(tauri_plugin_webdriver::init_with_port(ADDRESS.port())),
        Err(e) => {
            eprintln!("WebDriver の口を開かない（{ADDRESS} で待ち受けられない: {e}）");
            builder
        }
    }
}

/// テストが決めた開く画面の最初のフォルダ（[`ENABLE_ENV`] が `1` で [`OPEN_PANEL_DIR_ENV`] が空でないとき）。
pub fn open_panel_directory() -> Option<std::path::PathBuf> {
    open_panel_directory_from(
        std::env::var(ENABLE_ENV).ok().as_deref(),
        std::env::var_os(OPEN_PANEL_DIR_ENV),
    )
}

fn open_panel_directory_from(
    enable: Option<&str>,
    directory: Option<std::ffi::OsString>,
) -> Option<std::path::PathBuf> {
    directory
        .filter(|directory| requested(enable) && !directory.is_empty())
        .map(std::path::PathBuf::from)
}

/// `address` で待ち受けられるか（いったん待ち受けて、すぐに閉じる）。
fn available(address: SocketAddr) -> io::Result<()> {
    TcpListener::bind(address).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listens_only_on_loopback_port_4445() {
        assert_eq!(ADDRESS.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!(ADDRESS.port(), 4445);
    }

    #[test]
    fn opens_only_when_env_is_1() {
        assert!(requested(Some("1")));
        assert!(!requested(None));
        assert!(!requested(Some("")));
        assert!(!requested(Some("0")));
        assert!(!requested(Some("true")));
    }

    #[test]
    fn open_panel_directory_only_with_webdriver_env() {
        let dir = || Some(std::ffi::OsString::from("/tmp/docs"));
        assert_eq!(
            open_panel_directory_from(Some("1"), dir()),
            Some(std::path::PathBuf::from("/tmp/docs"))
        );
        assert_eq!(open_panel_directory_from(None, dir()), None);
        assert_eq!(open_panel_directory_from(Some("0"), dir()), None);
        assert_eq!(open_panel_directory_from(Some("1"), None), None);
        assert_eq!(
            open_panel_directory_from(Some("1"), Some(std::ffi::OsString::new())),
            None
        );
    }

    #[test]
    fn address_in_use_by_another_program_is_not_available() -> io::Result<()> {
        let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        assert!(available(other.local_addr()?).is_err());
        Ok(())
    }

    #[test]
    fn free_address_is_available_and_left_free() -> io::Result<()> {
        let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?;
        available(free)?;
        // 確かめたあとは閉じているので、プラグインが同じアドレスで待ち受けられる。
        TcpListener::bind(free)?;
        Ok(())
    }
}
