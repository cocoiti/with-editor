//! 受け入れテスト: `docs/spec/app.md` の「起動と終了」の、起動してから落ちないこと（APP-127）。
//!
//! アプリ（このクレートの `with-editor` のバイナリ）を本当に起動し、10 秒待ってからプロセスが動いていること・
//! ウィンドウが出ていること・MCP の `list_documents` が成功することを確かめる。ウィンドウを出してキーにするので、
//! `make check-launch` からだけ流す（`#[ignore]`）。手元の macOS では `make check` の段の 1 つ、CI では GitHub が
//! ホストする macOS の runner（`macos-15`）の `launch` のジョブ（`.github/workflows/ci.yml`）。CI の Linux の `check` のジョブは Tauri の
//! クレートをビルドしない（Linux のビルドは `linux-app` のジョブ。`docs/adr/2026-12-01-ci-on-github-hosted-runners.md`）。
//! `make check-launch` は
//! `tauri/custom-protocol` を付けてビルドし、画面のビルド（`dist/`）を埋め込む（付けないと開発用の URL を開く）。
//!
//! 読み替え:
//! - アプリのデータのフォルダは、`HOME` を一時のフォルダにして分ける（手元で動いているアプリの設定・記録・控えに
//!   触れない）。設定ファイルには空いているポートとテストのトークンを先に書く
//! - 「既存の Markdown のファイルを渡して起動」は、デバッグのビルドの `WITH_EDITOR_OPEN` でそのファイルを開くことに
//!   読み替える（Finder・`open -a` から渡すには .app の束を LaunchServices に登録することになり、手元のアプリと
//!   同じ ID でぶつかる）
//! - ウィンドウが出ていることは、CoreGraphics の画面に出ているウィンドウの一覧に、そのプロセスの通常の層の
//!   ウィンドウがあることで確かめる。ウィンドウの一覧が取れない環境（`CGWindowListCopyWindowInfo` が null。CI の
//!   runner で起きうる）と、環境変数 `WITH_EDITOR_LAUNCH_NO_WINDOW_LIST=1` で一覧を取らないときは、ウィンドウの
//!   確かめだけを飛ばし、理由と `::warning::`（GitHub Actions の注記）を出して、プロセスの生死と MCP の応答で
//!   判定する（ウィンドウが出ることは、確かめられる環境で確かめる。`#150` のクラッシュはウィンドウがキーになった
//!   ときに起きたので、10 秒たってもプロセスが動いていることが一番の確かめになる）。文書のウィンドウが出たままであることは、`list_documents` の一覧にその文書が
//!   あることで確かめる（文書のウィンドウを閉じると、その文書は登録簿から閉じる）。ファイルを渡さないときに
//!   出ているのが開始ウィンドウであることは、文書が 1 つもないことで確かめる
//!
//! ビルドしたアプリのバンドル（リリースのワークフローの `npx tauri build` のあと。`docs/spec/app.md` の「リリース」）で
//! 確かめるときは、`WITH_EDITOR_LAUNCH_APP` にバンドル（`with-editor.app`）のパスを渡す（`scripts/release/check-dist.sh`）。
//! このときは `open -n -a` でそのバンドルを LaunchServices から起動し（`HOME` は `--env` で渡す）、ファイルは
//! `open` の引数で渡す（Finder・`open -a` と同じ経路。リリースのビルドには `WITH_EDITOR_OPEN` がない）。
//! プロセスはバンドルの中のバイナリのパスで探す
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
/// 開発用のビルド（このクレートのデバッグのバイナリ）のアプリの ID（`tauri.dev.conf.json` の `identifier`）。
/// アプリのデータのフォルダの名前になる（`docs/spec/app.md` の「開発用のビルドと配るビルドの分け方」）。
const IDENTIFIER: &str = "local.with-editor.desktop.dev";
/// 配るビルド（`WITH_EDITOR_LAUNCH_APP` で渡すバンドル。`npx tauri build`）のアプリの ID（`tauri.conf.json` の `identifier`）。
const RELEASE_IDENTIFIER: &str = "local.with-editor.desktop";
/// `1` にすると、ウィンドウの一覧を取らない（一覧が取れない環境の経路を手元で通す）。
const NO_WINDOW_LIST_ENV: &str = "WITH_EDITOR_LAUNCH_NO_WINDOW_LIST";

/// 起動したアプリのプロセス。テストから直に起動した子のプロセスか、`open` で LaunchServices から起動したもの。
enum Process {
    Child(Child),
    Opened(u32),
}

impl Process {
    fn id(&self) -> u32 {
        match self {
            Self::Child(child) => child.id(),
            Self::Opened(pid) => *pid,
        }
    }

    /// 終わっていれば、その様子。
    fn exited(&mut self) -> std::io::Result<Option<String>> {
        match self {
            Self::Child(child) => Ok(child.try_wait()?.map(|status| status.to_string())),
            Self::Opened(pid) => {
                let alive = Command::new("kill")
                    .args(["-0", &pid.to_string()])
                    .stderr(Stdio::null())
                    .status()?
                    .success();
                Ok((!alive)
                    .then(|| "終わった（子のプロセスでないので終了コードは分からない）".to_owned()))
            }
        }
    }

    fn kill(&mut self) {
        match self {
            Self::Child(child) => {
                let _ = child.kill();
                let _ = child.wait();
            }
            Self::Opened(pid) => {
                let _ = Command::new("kill")
                    .args(["-9", &pid.to_string()])
                    .stderr(Stdio::null())
                    .status();
            }
        }
    }
}

/// 一時の `HOME` で起動したアプリ。落としたらプロセスを止める。
struct LaunchedApp {
    child: Process,
    started: Instant,
    port: u16,
    /// アプリの標準出力・標準エラーを書くファイル。
    logs: Vec<PathBuf>,
    /// プロセスが終わるまで消さない。
    _home: TempDir,
}

impl LaunchedApp {
    /// 空いているポートを設定ファイルに書いてから起動する。`open` があればデバッグのビルドの `WITH_EDITOR_OPEN` で開く。
    fn start(open: Option<&Path>) -> anyhow::Result<Self> {
        let home = tempfile::tempdir()?;
        let port = free_port()?;
        let bundle = std::env::var_os("WITH_EDITOR_LAUNCH_APP").filter(|v| !v.is_empty());
        // バンドルは配るビルド、このクレートのバイナリは開発用のビルド。データのフォルダの名前が違う。
        let identifier = if bundle.is_some() {
            RELEASE_IDENTIFIER
        } else {
            IDENTIFIER
        };
        let data_dir = home
            .path()
            .join("Library/Application Support")
            .join(identifier);
        fs::create_dir_all(&data_dir)?;
        let mut settings = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(data_dir.join("settings.json"))?;
        settings.write_all(json!({"port": port, "token": TOKEN}).to_string().as_bytes())?;
        let log = home.path().join("with-editor.log");
        if let Some(bundle) = bundle {
            return Self::open_bundle(Path::new(&bundle), open, home, port, log);
        }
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
            child: Process::Child(child),
            started: Instant::now(),
            port,
            logs: vec![log],
            _home: home,
        })
    }

    /// ビルドしたアプリのバンドル `bundle` を `open -n -a` で起動する。`open` があれば `open` の引数で渡す。
    fn open_bundle(
        bundle: &Path,
        open: Option<&Path>,
        home: TempDir,
        port: u16,
        log: PathBuf,
    ) -> anyhow::Result<Self> {
        let binary = bundle.join("Contents/MacOS/with-editor");
        anyhow::ensure!(binary.is_file(), "{} がない", binary.display());
        // `open` は標準出力と標準エラーを別々に開くので、別のファイルにする（同じファイルだと上書きし合う）。
        let err_log = log.with_extension("err.log");
        let started = Instant::now();
        let mut command = Command::new("open");
        command
            .args(["-n", "-a"])
            .arg(bundle)
            .arg("--env")
            .arg(format!("HOME={}", home.path().display()))
            .arg("--stdout")
            .arg(&log)
            .arg("--stderr")
            .arg(&err_log);
        if let Some(open) = open {
            command.arg(open);
        }
        let output = command.output()?;
        anyhow::ensure!(
            output.status.success(),
            "open が失敗した（{}）: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        let pid = find_process(&binary, started)?;
        Ok(Self {
            child: Process::Opened(pid),
            started,
            port,
            logs: vec![log, err_log],
            _home: home,
        })
    }

    /// アプリの標準出力と標準エラー。
    fn output(&self) -> String {
        self.logs
            .iter()
            .map(|log| fs::read_to_string(log).unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n")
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
        if let Some(status) = self.child.exited()? {
            anyhow::bail!(
                "起動してから {:?} でプロセスが終わった（{status}）。出力:\n{}",
                self.started.elapsed(),
                self.output()
            );
        }
        Ok(())
    }

    /// 画面に出ているこのプロセスのウィンドウが 1 つ以上になるまで、`ALIVE_FOR` まで待つ。ウィンドウの一覧が
    /// 取れないときは、理由を出して飛ばす。
    async fn wait_for_window(&mut self) -> anyhow::Result<()> {
        while self.started.elapsed() < ALIVE_FOR {
            self.assert_running()?;
            match on_screen_windows(self.child.id()) {
                Err(reason) => {
                    skip_window_check("ウィンドウが出ること", &reason);
                    return Ok(());
                }
                Ok(count) if count > 0 => return Ok(()),
                Ok(_) => {}
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        anyhow::bail!(
            "起動してから {ALIVE_FOR:?} たってもウィンドウが出ない\n{}",
            self.diagnose().await
        );
    }

    /// ウィンドウが見つからないときに、アプリのせいか環境（画面のロック・GUI のセッションがない・画面収録の許可）の
    /// せいかを見分けるための様子。
    async fn diagnose(&mut self) -> String {
        let alive = match self.child.exited() {
            Ok(None) => "動いている".to_owned(),
            Ok(Some(status)) => format!("終わった（{status}）"),
            Err(e) => format!("分からない（{e}）"),
        };
        let windows = window_counts(self.child.id());
        let session = session_state();
        let mcp = match self.list_documents().await {
            Ok(list) => format!("成功 {list}"),
            Err(e) => format!("失敗 {e:#}"),
        };
        format!(
            "診断:\n- プロセス（pid {}）: {alive}\n- CGWindowList: {windows}\n- セッション: {session}\n- MCP の list_documents: {mcp}\n- 出力:\n{}",
            self.child.id(),
            self.output()
        )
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
        self.child.kill();
    }
}

/// `open` で起動した、パスが `binary` のプロセスの PID。起動したばかりなので、見つかるまで 10 秒まで待つ。
fn find_process(binary: &Path, started: Instant) -> anyhow::Result<u32> {
    loop {
        // 同じバンドルのプロセスがほかにあっても、いちばん新しいもの（-n）を取る。
        let output = Command::new("pgrep")
            .args(["-n", "-f", "--"])
            .arg(binary)
            .output()?;
        if let Ok(pid) = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<u32>()
        {
            return Ok(pid);
        }
        anyhow::ensure!(
            started.elapsed() < ALIVE_FOR,
            "open で起動したあと {ALIVE_FOR:?} たっても {} のプロセスが見つからない",
            binary.display()
        );
        std::thread::sleep(Duration::from_millis(200));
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

    assert_window_stays(&app, "開始ウィンドウが出たまま");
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

    assert_window_stays(&app, "文書のウィンドウが出たまま");
    let list = app.list_documents().await?;
    assert!(
        document_paths(&list).contains(&fs::canonicalize(&file)?),
        "文書のウィンドウの文書が一覧にある: {list}"
    );
    app.assert_running()
}

/// ウィンドウが出たままであることを確かめる。ウィンドウの一覧が取れないときは、理由を出して飛ばす。
fn assert_window_stays(app: &LaunchedApp, what: &str) {
    match on_screen_windows(app.child.id()) {
        Ok(count) => assert!(count > 0, "{what}"),
        Err(reason) => skip_window_check(what, &reason),
    }
}

/// ウィンドウの確かめを飛ばしたことを、理由と GitHub Actions の `::warning::` で出す（`make check-launch` は
/// `--nocapture` で流すので、通ったテストの出力も CI のログに出る）。
fn skip_window_check(what: &str, reason: &str) {
    // libtest の「test 名前 ... 」の行の途中に出ないよう、改行してから出す（`::warning::` は行の頭でだけ効く）。
    println!("\n{}", skip_message(what, reason));
}

fn skip_message(what: &str, reason: &str) -> String {
    format!(
        "::warning title=APP-127::ウィンドウの確かめ（{what}）を飛ばした: {reason}。プロセスの生死と MCP の応答で判定する"
    )
}

/// ウィンドウの一覧を取らない理由。`no_window_list` は環境変数 `WITH_EDITOR_LAUNCH_NO_WINDOW_LIST` の値、
/// `listed` は一覧が取れたか。取ってよく、取れたら `None`。
fn window_list_unavailable(no_window_list: Option<&str>, listed: bool) -> Option<String> {
    if no_window_list == Some("1") {
        Some(format!(
            "{NO_WINDOW_LIST_ENV}=1 でウィンドウの一覧を取らない"
        ))
    } else if !listed {
        Some("ウィンドウの一覧が取れない（CGWindowListCopyWindowInfo が null）".to_owned())
    } else {
        None
    }
}

/// 画面に出ている、プロセス `pid` の通常の層（0）のウィンドウの数。一覧が取れないときは、その理由を返す。
/// ウィンドウの名前は見ない（名前は画面収録の許可がないと取れないことがある。持ち主の PID と層は許可なしで取れる）。
fn on_screen_windows(pid: u32) -> Result<usize, String> {
    let no_window_list = std::env::var(NO_WINDOW_LIST_ENV).ok();
    let windows = if no_window_list.as_deref() == Some("1") {
        None
    } else {
        window_list(
            K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY | K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS,
        )
    };
    if let Some(reason) = window_list_unavailable(no_window_list.as_deref(), windows.is_some()) {
        return Err(reason);
    }
    Ok(windows
        .into_iter()
        .flatten()
        .filter(|&(owner, layer)| owner == Some(i64::from(pid)) && layer == Some(0))
        .count())
}

#[test]
fn window_check_is_skipped_when_window_list_is_unavailable() {
    assert_eq!(window_list_unavailable(None, true), None);
    assert_eq!(window_list_unavailable(Some("0"), true), None);
    assert!(
        window_list_unavailable(None, false)
            .is_some_and(|reason| reason.contains("CGWindowListCopyWindowInfo が null"))
    );
    assert!(
        window_list_unavailable(Some("1"), true)
            .is_some_and(|reason| reason.contains(NO_WINDOW_LIST_ENV))
    );
}

#[test]
fn skip_message_is_a_github_actions_warning_with_reason() {
    let message = skip_message("開始ウィンドウが出たまま", "理由");
    assert!(message.starts_with("::warning"), "{message}");
    assert!(message.contains("開始ウィンドウが出たまま"), "{message}");
    assert!(message.contains("理由"), "{message}");
}

/// 診断のための CGWindowList の数: 画面に出ているウィンドウの全体の数と、そのうちの `pid` のもの（層ごと）、
/// 画面の外のものも含めた `pid` のもの。
fn window_counts(pid: u32) -> String {
    let pid = Some(i64::from(pid));
    let on_screen = window_list(K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY);
    let all = window_list(K_CG_WINDOW_LIST_OPTION_ALL);
    let describe = |windows: &Option<Vec<(Option<i64>, Option<i64>)>>| match windows {
        None => "一覧が取れない（null。GUI のセッションがない疑い）".to_owned(),
        Some(windows) => {
            let mine: Vec<String> = windows
                .iter()
                .filter(|(owner, _)| *owner == pid)
                .map(|(_, layer)| format!("{layer:?}"))
                .collect();
            format!(
                "全体 {} 件、このプロセスのもの {} 件（層 [{}]）",
                windows.len(),
                mine.len(),
                mine.join(", ")
            )
        }
    };
    format!(
        "画面に出ているもの: {}／画面の外も含めたもの: {}",
        describe(&on_screen),
        describe(&all)
    )
}

/// CGWindowList の各ウィンドウの（持ち主の PID、層）。一覧が取れないと `None`。
fn window_list(option: u32) -> Option<Vec<(Option<i64>, Option<i64>)>> {
    // SAFETY: CoreGraphics・CoreFoundation の関数を、文書のとおりの型で呼ぶ。作ったものは CFRelease で放す。
    unsafe {
        let list = CGWindowListCopyWindowInfo(option, K_CG_NULL_WINDOW_ID);
        if list.is_null() {
            return None;
        }
        let owner_key = cf_string(c"kCGWindowOwnerPID".as_ptr());
        let layer_key = cf_string(c"kCGWindowLayer".as_ptr());
        let windows = (0..CFArrayGetCount(list))
            .map(|i| CFArrayGetValueAtIndex(list, i))
            .map(|window| {
                (
                    cf_i64(CFDictionaryGetValue(window, owner_key)),
                    cf_i64(CFDictionaryGetValue(window, layer_key)),
                )
            })
            .collect();
        CFRelease(owner_key);
        CFRelease(layer_key);
        CFRelease(list);
        Some(windows)
    }
}

/// 診断のための GUI のセッションの様子（画面がロックされているか・コンソールのセッションか）。
fn session_state() -> String {
    // SAFETY: CGSessionCopyCurrentDictionary の結果は null か CFDictionary。作ったものは CFRelease で放す。
    unsafe {
        let session = CGSessionCopyCurrentDictionary();
        if session.is_null() {
            return "セッションの情報が取れない（GUI のセッションがない）".to_owned();
        }
        let flag = |name: *const c_char| {
            let key = cf_string(name);
            let value = CFDictionaryGetValue(session, key);
            CFRelease(key);
            if value.is_null() {
                "なし".to_owned()
            } else {
                CFBooleanGetValue(value).to_string()
            }
        };
        let locked = flag(c"CGSSessionScreenIsLocked".as_ptr());
        let on_console = flag(c"kCGSSessionOnConsoleKey".as_ptr());
        CFRelease(session);
        format!("画面のロック {locked}、コンソールのセッション {on_console}")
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

const K_CG_WINDOW_LIST_OPTION_ALL: u32 = 0;
const K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY: u32 = 1 << 0;
const K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS: u32 = 1 << 4;
const K_CG_NULL_WINDOW_ID: u32 = 0;
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CF_NUMBER_SINT64_TYPE: isize = 4;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> *const c_void;
    fn CGSessionCopyCurrentDictionary() -> *const c_void;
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
    fn CFBooleanGetValue(boolean: *const c_void) -> bool;
    fn CFRelease(object: *const c_void);
}
