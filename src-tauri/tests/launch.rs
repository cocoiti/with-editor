//! 受け入れテスト: `docs/spec/app.md` の「起動と終了」の、起動してから落ちないこと（APP-127）。
//!
//! アプリ（このクレートの `with-editor` のバイナリ）を本当に起動し、10 秒待ってからプロセスが動いていること・
//! ウィンドウが出ていること・MCP の `list_documents` が成功することを確かめる。ウィンドウを出してキーにするので、
//! `make check-launch` からだけ流す（`#[ignore]`）。手元の macOS では `make check` の段の 1 つ、CI では Mac mini の
//! macOS 本体の runner の `launch` のジョブ（`.github/workflows/ci.yml`）。CI の Linux のジョブは Tauri のクレートを
//! ビルドしない（`docs/adr/2026-11-28-ci-excludes-tauri-crate.md`）。`make check-launch` は
//! `tauri/custom-protocol` を付けてビルドし、画面のビルド（`dist/`）を埋め込む（付けないと開発用の URL を開く）。
//!
//! 読み替え:
//! - アプリのデータのフォルダは、`HOME` を一時のフォルダにして分ける（手元で動いているアプリの設定・記録・控えに
//!   触れない）。設定ファイルには空いているポートとテストのトークンを先に書く
//! - 「既存の Markdown のファイルを渡して起動」は、デバッグのビルドの `WITH_EDITOR_OPEN` でそのファイルを開くことに
//!   読み替える（Finder・`open -a` から渡すには .app の束を LaunchServices に登録することになり、手元のアプリと
//!   同じ ID でぶつかる）
//! - ウィンドウが出ていることは、CoreGraphics の画面に出ているウィンドウの一覧に、そのプロセスの通常の層の
//!   ウィンドウがあることで確かめる。文書のウィンドウが出たままであることは、`list_documents` の一覧にその文書が
//!   あることで確かめる（文書のウィンドウを閉じると、その文書は登録簿から閉じる）。ファイルを渡さないときに
//!   出ているのが開始ウィンドウであることは、文書が 1 つもないことで確かめる
#![cfg(target_os = "macos")]

use std::{
    ffi::{c_char, c_void},
    fs,
    io::Write,
    net::TcpListener,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use rmcp::{
    ServiceExt,
    model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation},
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::{Value, json};
use tempfile::TempDir;

/// 起動してから落ちていないことを確かめるまでの時間（APP-127）。
const ALIVE_FOR: Duration = Duration::from_secs(10);
/// テストのトークン（設定ファイルのトークンの形: 16 進の 64 文字）。
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
/// `tauri.conf.json` の `identifier`。アプリのデータのフォルダの名前になる。
const IDENTIFIER: &str = "local.with-editor.desktop";

/// 一時の `HOME` で起動したアプリ。落としたらプロセスを止める。
struct LaunchedApp {
    child: Child,
    started: Instant,
    port: u16,
    log: PathBuf,
    /// プロセスが終わるまで消さない。
    _home: TempDir,
}

impl LaunchedApp {
    /// 空いているポートを設定ファイルに書いてから起動する。`open` があればデバッグのビルドの `WITH_EDITOR_OPEN` で開く。
    fn start(open: Option<&Path>) -> anyhow::Result<Self> {
        let home = tempfile::tempdir()?;
        let port = free_port()?;
        let data_dir = home
            .path()
            .join("Library/Application Support")
            .join(IDENTIFIER);
        fs::create_dir_all(&data_dir)?;
        let mut settings = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(data_dir.join("settings.json"))?;
        settings.write_all(json!({"port": port, "token": TOKEN}).to_string().as_bytes())?;
        let log = home.path().join("with-editor.log");
        // stdout と stderr に同じ記述子を複製して渡す（オフセットを共有し、互いの出力を上書きしない）。
        let output = fs::File::create(&log)?;
        let mut command = Command::new(env!("CARGO_BIN_EXE_with-editor"));
        command
            .env("HOME", home.path())
            .env_remove("WITH_EDITOR_OPEN")
            .stdin(Stdio::null())
            .stdout(output.try_clone()?)
            .stderr(output);
        if let Some(open) = open {
            command.env("WITH_EDITOR_OPEN", open);
        }
        let child = command.spawn()?;
        Ok(Self {
            child,
            started: Instant::now(),
            port,
            log,
            _home: home,
        })
    }

    /// 起動してから `ALIVE_FOR` たつまで、プロセスが終わらないことを確かめながら待つ。
    async fn stay_alive(&mut self) -> anyhow::Result<()> {
        while self.started.elapsed() < ALIVE_FOR {
            self.assert_running()?;
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        self.assert_running()
    }

    fn assert_running(&mut self) -> anyhow::Result<()> {
        if let Some(status) = self.child.try_wait()? {
            anyhow::bail!(
                "起動してから {:?} でプロセスが終わった（{status}）。出力:\n{}",
                self.started.elapsed(),
                fs::read_to_string(&self.log).unwrap_or_default()
            );
        }
        Ok(())
    }

    /// 画面に出ているこのプロセスのウィンドウが 1 つ以上になるまで、`ALIVE_FOR` まで待つ。
    async fn wait_for_window(&mut self) -> anyhow::Result<()> {
        while self.started.elapsed() < ALIVE_FOR {
            self.assert_running()?;
            if on_screen_windows(self.child.id()) > 0 {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        anyhow::bail!("起動してから {ALIVE_FOR:?} たってもウィンドウが出ない");
    }

    /// MCP の `list_documents` を呼び、成功の結果の `structuredContent` を返す。
    async fn list_documents(&self) -> anyhow::Result<Value> {
        let url = format!("http://127.0.0.1:{}/mcp", self.port);
        let transport = StreamableHttpClientTransport::from_config(
            StreamableHttpClientTransportConfig::with_uri(url).auth_header(TOKEN),
        );
        let client = ClientConfig::new(
            ClientCapabilities::default(),
            Implementation::new("launch-test", "0"),
        )
        .serve(transport)
        .await?;
        let result = client
            .call_tool(CallToolRequestParams::new("list_documents"))
            .await?;
        client.cancel().await?;
        anyhow::ensure!(result.is_error != Some(true), "成功の結果: {result:?}");
        result
            .structured_content
            .clone()
            .ok_or_else(|| anyhow::anyhow!("structuredContent がない: {result:?}"))
    }
}

impl Drop for LaunchedApp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> std::io::Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

/// `list_documents` の一覧の `path`（実体のパスにしたもの）。
fn document_paths(list: &Value) -> Vec<PathBuf> {
    list["documents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| d["path"].as_str())
        .map(|p| fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p)))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make check-launch で流す"]
async fn app_127_launch_without_file_stays_alive_with_start_window() -> anyhow::Result<()> {
    let mut app = LaunchedApp::start(None)?;

    app.wait_for_window().await?;
    app.stay_alive().await?;

    assert!(
        on_screen_windows(app.child.id()) > 0,
        "開始ウィンドウが出たまま"
    );
    let list = app.list_documents().await?;
    assert_eq!(
        list["documents"],
        json!([]),
        "出ているのは開始ウィンドウだけ"
    );
    app.assert_running()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "アプリのウィンドウを出す。make check-launch で流す"]
async fn app_127_launch_with_markdown_file_stays_alive_with_document_window() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("a.md");
    fs::write(&file, "# 見出し\n\n本文\n")?;
    let mut app = LaunchedApp::start(Some(&file))?;

    app.wait_for_window().await?;
    app.stay_alive().await?;

    assert!(
        on_screen_windows(app.child.id()) > 0,
        "ウィンドウが出たまま"
    );
    let list = app.list_documents().await?;
    assert!(
        document_paths(&list).contains(&fs::canonicalize(&file)?),
        "文書のウィンドウの文書が一覧にある: {list}"
    );
    app.assert_running()
}

/// 画面に出ている、プロセス `pid` の通常の層（0）のウィンドウの数。
fn on_screen_windows(pid: u32) -> usize {
    // SAFETY: CoreGraphics・CoreFoundation の関数を、文書のとおりの型で呼ぶ。作ったものは CFRelease で放す。
    unsafe {
        let list = CGWindowListCopyWindowInfo(
            K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY | K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS,
            K_CG_NULL_WINDOW_ID,
        );
        if list.is_null() {
            return 0;
        }
        let owner_key = cf_string(c"kCGWindowOwnerPID".as_ptr());
        let layer_key = cf_string(c"kCGWindowLayer".as_ptr());
        let count = (0..CFArrayGetCount(list))
            .map(|i| CFArrayGetValueAtIndex(list, i))
            .filter(|&window| {
                cf_i64(CFDictionaryGetValue(window, owner_key)) == Some(i64::from(pid))
                    && cf_i64(CFDictionaryGetValue(window, layer_key)) == Some(0)
            })
            .count();
        CFRelease(owner_key);
        CFRelease(layer_key);
        CFRelease(list);
        count
    }
}

/// # Safety
///
/// `text` は NUL で終わる UTF-8 の文字列。
unsafe fn cf_string(text: *const c_char) -> *const c_void {
    // SAFETY: 呼ぶ側が守る。
    unsafe { CFStringCreateWithCString(std::ptr::null(), text, K_CF_STRING_ENCODING_UTF8) }
}

/// # Safety
///
/// `number` は null か CFNumber。
unsafe fn cf_i64(number: *const c_void) -> Option<i64> {
    if number.is_null() {
        return None;
    }
    let mut value = 0i64;
    // SAFETY: 呼ぶ側が守る。`value` は kCFNumberSInt64Type の大きさ。
    let ok = unsafe {
        CFNumberGetValue(
            number,
            K_CF_NUMBER_SINT64_TYPE,
            (&raw mut value).cast::<c_void>(),
        )
    };
    ok.then_some(value)
}

const K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY: u32 = 1 << 0;
const K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS: u32 = 1 << 4;
const K_CG_NULL_WINDOW_ID: u32 = 0;
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CF_NUMBER_SINT64_TYPE: isize = 4;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    fn CFDictionaryGetValue(dictionary: *const c_void, key: *const c_void) -> *const c_void;
    fn CFStringCreateWithCString(
        allocator: *const c_void,
        text: *const c_char,
        encoding: u32,
    ) -> *const c_void;
    fn CFNumberGetValue(number: *const c_void, kind: isize, value: *mut c_void) -> bool;
    fn CFRelease(object: *const c_void);
}
