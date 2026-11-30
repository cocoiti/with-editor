//! 開発用のビルドだけが持つ WebDriver の口（`docs/spec/app.md` の「開発用のビルドのテストの口」）。
//!
//! `webdriver` の feature を付けたデバッグのビルドでだけ組み込む（`lib.rs` の `cfg`。リリースのビルドで feature を
//! 付けると `compile_error!` で止まる）。待ち受けは `tauri-plugin-webdriver` が `127.0.0.1` だけに開く。
//! ほかのプログラムが [`ADDRESS`] を使っているときは口を開かずに起動を続ける（プラグインは待ち受けに失敗すると
//! 自分のスレッドで panic するので、先に確かめて登録しない）。
//! 決定の理由は `docs/adr/2026-11-30-macos-e2e-embedded-webdriver-and-ax.md`。

use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener},
};

use tauri::{Builder, Runtime};

/// WebDriver の口の待ち受け（`127.0.0.1` だけ）。
pub const ADDRESS: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 4445);

/// [`ADDRESS`] で待ち受けられれば WebDriver の口のプラグインを登録する。待ち受けられなければ理由を出し、口を持たずに
/// 起動する（MCP・ウィンドウ・文書の扱いは変わらない）。
pub fn register<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    match available(ADDRESS) {
        Ok(()) => builder.plugin(tauri_plugin_webdriver::init_with_port(ADDRESS.port())),
        Err(e) => {
            eprintln!("WebDriver の口を開かない（{ADDRESS} で待ち受けられない: {e}）");
            builder
        }
    }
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
