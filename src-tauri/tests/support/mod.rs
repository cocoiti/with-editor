//! 開発用のビルドの E2E（`tests/webdriver.rs`・`tests/native_ui.rs`）の補助: 一時の `HOME` でアプリを本当に起動し、
//! WebDriver の口（[`webdriver`]）・アクセシビリティの API のツール（[`ax`]）・MCP のクライアントで操作する。
//!
//! 読み替え（`tests/launch.rs` と同じ）:
//! - アプリのデータのフォルダは、`HOME` を一時のフォルダにして分ける。設定ファイルには空いているポートとテストの
//!   トークンを先に書く
//! - 「`a.md` を開く」は、デバッグのビルドの `WITH_EDITOR_OPEN` でそのファイルを開くことに読み替える（Finder から
//!   渡すには .app の束を LaunchServices に登録することになり、手元のアプリとぶつかる）
//! - ウィンドウを残す設定（`NSQuitAlwaysKeepsWindows`）は、手元の設定を変えないよう、起動の引数
//!   （`NSUserDefaults` の引数の領域）で渡す
//! - テストはメニュー・ボタンの日本語の文言で要素を探すので、表示の言語は起動の引数 `-AppleLanguages (ja-JP)` で
//!   日本語に決める（runner の優先する言語が英語でも同じ文言で探せる。docs/spec/app.md の「表示の言語」）。
//!   Linux（`make e2e-app-linux`）では環境変数 `LANGUAGE=ja` で決める（docs/spec/app.md の「対象 OS」）
//! - Linux のアプリのデータのフォルダは `HOME` の下の `.local/share`（Tauri の `app_data_dir`）。`XDG_DATA_HOME` は外す
#![allow(dead_code)]

#[cfg(target_os = "macos")]
pub mod ax;
pub mod webdriver;
#[cfg(target_os = "linux")]
pub mod xdo;

use std::{
    fs,
    future::Future,
    io::Write,
    net::{Ipv4Addr, TcpListener, TcpStream},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use rmcp::{
    RoleClient, ServiceExt,
    model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation},
    service::RunningService,
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::{Value, json};
use tempfile::TempDir;

pub use webdriver::WebDriver;

/// テストのトークン（設定ファイルのトークンの形: 16 進の 64 文字）。
pub const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
/// 開発用のビルドのアプリの ID（`tauri.dev.conf.json` の `identifier`）。アプリのデータのフォルダの名前になる。
/// E2E が起動するのはデバッグのビルド（開発用のビルド）なので、こちらを使う（`docs/spec/app.md` の
/// 「開発用のビルドと配るビルドの分け方」）。
pub const IDENTIFIER: &str = "local.with-editor.desktop.dev";
/// 配るビルドのアプリの ID（`tauri.conf.json` の `identifier`）。配るビルドを起動するテスト（`release_build.rs`）が使う。
#[allow(dead_code)]
pub const RELEASE_IDENTIFIER: &str = "local.with-editor.desktop";
/// 開発用のビルドの WebDriver の口（`docs/spec/app.md` の「開発用のビルドのテストの口」）。
pub const WEBDRIVER_PORT: u16 = 4445;
/// `1` のときだけ開発用のビルドが WebDriver の口を開く環境変数（`src-tauri/src/webdriver.rs`）。
pub const WEBDRIVER_ENV: &str = "WITH_EDITOR_WEBDRIVER";
/// アプリが起動してウィンドウを出し、WebDriver の口が応えるまで待つ長さ。
pub const LAUNCH_TIMEOUT: Duration = Duration::from_secs(30);

pub type Client = RunningService<RoleClient, ClientConfig>;

/// アプリの一時の `HOME`。起動し直しても同じものを使えば、設定・ウィンドウの記録が引き継がれる。
pub struct Home {
    dir: TempDir,
    /// MCP の待ち受けのポート（設定ファイルに書いたもの）。
    pub port: u16,
    /// 起動するアプリの ID（アプリのデータのフォルダの名前）。
    identifier: &'static str,
}

impl Home {
    /// 開発用のビルドを起動する `HOME`。
    pub fn new() -> anyhow::Result<Self> {
        Self::for_identifier(IDENTIFIER)
    }

    /// 設定ファイルのない（空の）`HOME`。アプリが自分で既定のポートと新しいトークンを決める。`port` は 0 で、
    /// 起動したあとに [`App::port`] を既定のポートに直す（`identifier` は `data_dir` の名前だけに使う）。
    pub fn bare(identifier: &'static str) -> anyhow::Result<Self> {
        Ok(Self {
            dir: tempfile::tempdir()?,
            port: 0,
            identifier,
        })
    }

    /// この `HOME` の、ID が `identifier` のアプリのデータのフォルダ。
    pub fn data_dir_of(&self, identifier: &str) -> PathBuf {
        let base = if cfg!(target_os = "macos") {
            "Library/Application Support"
        } else {
            ".local/share"
        };
        self.path().join(base).join(identifier)
    }

    /// アプリの ID が `identifier` のビルドを起動する `HOME`。
    pub fn for_identifier(identifier: &'static str) -> anyhow::Result<Self> {
        let dir = tempfile::tempdir()?;
        let port = free_port()?;
        let home = Self {
            dir,
            port,
            identifier,
        };
        fs::create_dir_all(home.data_dir())?;
        let mut settings = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(home.data_dir().join("settings.json"))?;
        settings.write_all(json!({"port": port, "token": TOKEN}).to_string().as_bytes())?;
        Ok(home)
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// アプリのデータのフォルダ（Tauri の `app_data_dir`）。
    pub fn data_dir(&self) -> PathBuf {
        let base = if cfg!(target_os = "macos") {
            "Library/Application Support"
        } else {
            ".local/share"
        };
        self.path().join(base).join(self.identifier)
    }

    /// ウィンドウの記録（`session.json`）のパス。
    pub fn session_file(&self) -> PathBuf {
        self.data_dir().join("session.json")
    }

    /// 文書のファイルを置くフォルダ（`HOME` の下の `docs`）。
    pub fn docs(&self) -> anyhow::Result<PathBuf> {
        let docs = self.path().join("docs");
        fs::create_dir_all(&docs)?;
        // 一時のフォルダは /var → /private/var のシンボリックリンクを通るので、実体のパスにする（記録・一覧のパス）。
        Ok(fs::canonicalize(docs)?)
    }

    /// `docs` に `name` のファイルを `content` で書き、そのパスを返す。
    pub fn write_doc(&self, name: &str, content: &str) -> anyhow::Result<PathBuf> {
        let path = self.docs()?.join(name);
        fs::write(&path, content)?;
        Ok(path)
    }
}

/// 起動のしかた。
#[derive(Default)]
pub struct Launch<'a> {
    /// デバッグのビルドの `WITH_EDITOR_OPEN` で開くファイル。
    pub open: Option<&'a Path>,
    /// ウィンドウを残す設定を「残す」にする（`-NSQuitAlwaysKeepsWindows YES`。macOS だけ）。
    pub keep_windows: bool,
    /// WebDriver の口が使えるまで待たない（4445 をほかのプログラムが使っているとき）。
    pub without_webdriver: bool,
    /// 口を開く環境変数（[`WEBDRIVER_ENV`]）を付けずに起動する（`make dev` と同じ。`without_webdriver` も付ける）。
    pub without_webdriver_env: bool,
    /// 表示の言語を英語にして起動する（`-AppleLanguages (en-US)`。macOS だけ）。
    pub english: bool,
}

/// 起動したアプリ。落としたらプロセスを止める。
pub struct App {
    child: Child,
    started: Instant,
    pub port: u16,
    log: PathBuf,
}

impl App {
    /// `home` で開発用のビルド（このクレートの `with-editor`）を起動し、WebDriver の口が応えるまで待つ
    /// （`launch.without_webdriver` なら待たない）。
    pub async fn start(home: &Home, launch: Launch<'_>) -> anyhow::Result<Self> {
        Self::start_binary(home, Path::new(env!("CARGO_BIN_EXE_with-editor")), launch).await
    }

    /// `home` で実行ファイル `binary` のアプリを起動する（配るビルドの `with-editor.app` の中のものなど）。
    pub async fn start_binary(
        home: &Home,
        binary: &Path,
        launch: Launch<'_>,
    ) -> anyhow::Result<Self> {
        if !launch.without_webdriver {
            anyhow::ensure!(
                !accepts(WEBDRIVER_PORT),
                "127.0.0.1:{WEBDRIVER_PORT} をほかのプログラムが使っている（開発用のビルドのアプリが動いていないか確かめる）"
            );
        }
        // 起動し直したときも前の出力を残す（`with-editor.log`・`with-editor.1.log`…）。
        let log = unique(home.path().join("with-editor.log"));
        // stdout と stderr に同じ記述子を複製して渡す（オフセットを共有し、互いの出力を上書きしない）。
        let output = fs::File::create(&log)?;
        let mut command = Command::new(binary);
        command
            .env("HOME", home.path())
            .env_remove("WITH_EDITOR_OPEN")
            .env_remove("TAURI_WEBDRIVER_PORT")
            .stdin(Stdio::null())
            .stdout(output.try_clone()?)
            .stderr(output);
        if cfg!(target_os = "macos") {
            command.args([
                "-AppleLanguages",
                if launch.english { "(en-US)" } else { "(ja-JP)" },
            ]);
        } else {
            command
                .env_remove("XDG_DATA_HOME")
                .env_remove("XDG_CONFIG_HOME")
                .env("LANGUAGE", "ja");
        }
        if launch.without_webdriver_env {
            command.env_remove(WEBDRIVER_ENV);
        } else {
            command.env(WEBDRIVER_ENV, "1");
        }
        if let Some(open) = launch.open {
            command.env("WITH_EDITOR_OPEN", open);
        }
        if launch.keep_windows {
            command.args(["-NSQuitAlwaysKeepsWindows", "YES"]);
        }
        let mut app = Self {
            child: command.spawn()?,
            started: Instant::now(),
            port: home.port,
            log,
        };
        if !launch.without_webdriver {
            app.wait_webdriver().await?;
        }
        Ok(app)
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn output(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }

    pub fn assert_running(&mut self) -> anyhow::Result<()> {
        if let Some(status) = self.child.try_wait()? {
            anyhow::bail!(
                "起動してから {:?} でプロセスが終わった（{status}）。出力:\n{}",
                self.started.elapsed(),
                self.output()
            );
        }
        Ok(())
    }

    /// プロセスが終わるまで待つ（Cmd+Q で終了したとき）。
    pub async fn wait_exit(&mut self, timeout: Duration) -> anyhow::Result<()> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if self.child.try_wait()?.is_some() {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        anyhow::bail!(
            "{timeout:?} たってもプロセスが終わらない。出力:\n{}",
            self.output()
        )
    }

    /// WebDriver の口の `/status` が ready を返すまで待つ。
    async fn wait_webdriver(&mut self) -> anyhow::Result<()> {
        let deadline = Instant::now() + LAUNCH_TIMEOUT;
        while Instant::now() < deadline {
            self.assert_running()?;
            if webdriver::ready(WEBDRIVER_PORT).await {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        anyhow::bail!(
            "{LAUNCH_TIMEOUT:?} たっても WebDriver の口が応えない（webdriver の feature を付けたデバッグのビルドか確かめる）。出力:\n{}",
            self.output()
        )
    }

    /// WebDriver のセッションを作る。
    pub async fn webdriver(&self) -> anyhow::Result<WebDriver> {
        WebDriver::connect(WEBDRIVER_PORT).await
    }

    /// `clientInfo.name` を `name` にして MCP に接続する。
    pub async fn mcp(&self, name: &str) -> anyhow::Result<Client> {
        self.mcp_with_token(name, TOKEN).await
    }

    /// トークンを `token` にして MCP に接続する。
    pub async fn mcp_with_token(&self, name: &str, token: &str) -> anyhow::Result<Client> {
        let url = format!("http://127.0.0.1:{}/mcp", self.port);
        let transport = StreamableHttpClientTransport::from_config(
            StreamableHttpClientTransportConfig::with_uri(url).auth_header(token),
        );
        let info = ClientConfig::new(
            ClientCapabilities::default(),
            Implementation::new(name, "0"),
        );
        Ok(info.serve(transport).await?)
    }

    /// 接続し、`list_documents` の `documents` を返して切る。
    pub async fn list_documents(&self) -> anyhow::Result<Vec<Value>> {
        self.list_documents_with_token(TOKEN).await
    }

    /// トークン `token` で接続し、`list_documents` の `documents` を返して切る。
    pub async fn list_documents_with_token(&self, token: &str) -> anyhow::Result<Vec<Value>> {
        let client = self.mcp_with_token("e2e-test", token).await?;
        let list = call(&client, "list_documents", json!({})).await;
        client.cancel().await?;
        Ok(list?["documents"].as_array().cloned().unwrap_or_default())
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 画面の変化を待つ長さ。
pub const WAIT: Duration = Duration::from_secs(10);

/// 文書のウィンドウが 1 つ出るまで待ち、そのウィンドウを操作の対象にする。
pub async fn document_window(wd: &WebDriver) -> anyhow::Result<String> {
    let label = eventually("文書のウィンドウが出ない", WAIT, || async {
        Ok(wd.document_windows().await?.into_iter().next())
    })
    .await?;
    wd.switch_to(&label).await?;
    // 画面の準備（エディタが本体とつながり、内容が出る）を待つ。
    eventually("エディタが出ない", WAIT, || async {
        Ok(wd.find(".cm-content .cm-line").await.ok())
    })
    .await?;
    Ok(label)
}

/// エディタの行が `want` になるまで待つ。
pub async fn wait_lines(wd: &WebDriver, want: &[&str]) -> anyhow::Result<()> {
    eventually(
        &format!("エディタの行が {want:?} にならない"),
        WAIT,
        || async { Ok((wd.editor_lines().await? == want).then_some(())) },
    )
    .await
}

/// ウィンドウの記録（終了のときに書く形。`keepWindows` が `true`）を置く。タブは `paths` の順、`selected` を選ぶ。
pub fn write_session(
    home: &Home,
    frame: (f64, f64, f64, f64),
    paths: &[&Path],
    selected: usize,
) -> anyhow::Result<()> {
    let (x, y, width, height) = frame;
    let tabs: Vec<Value> = paths
        .iter()
        .map(|path| {
            json!({
                "path": path,
                "encoding": "UTF-8",
                "cursorLine": 1,
                "cursorColumn": 1,
                "topLine": 1,
                "view": "editor",
            })
        })
        .collect();
    let record = json!({
        "version": 1,
        "keepWindows": true,
        "windows": [{
            "frame": {"x": x, "y": y, "width": width, "height": height},
            "tabs": tabs,
            "selected": selected,
            "rightPane": null,
            "folder": null,
        }],
    });
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(home.session_file())?;
    std::io::Write::write_all(&mut file, record.to_string().as_bytes())?;
    Ok(())
}

/// プロセス `pid` が TCP で待ち受けているアドレス（`lsof` の `n` の欄。例 `127.0.0.1:4445`）。
pub fn listening(pid: u32) -> anyhow::Result<Vec<String>> {
    let output = Command::new("lsof")
        .args([
            "-nP",
            "-a",
            "-p",
            &pid.to_string(),
            "-iTCP",
            "-sTCP:LISTEN",
            "-Fn",
        ])
        .output()?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.strip_prefix('n'))
        .map(str::to_owned)
        .collect())
}

/// MCP のツールを呼び、成功の結果の `structuredContent` を返す。
pub async fn call(client: &Client, name: &str, arguments: Value) -> anyhow::Result<Value> {
    let mut params = CallToolRequestParams::new(name.to_owned());
    if let Value::Object(arguments) = arguments {
        params = params.with_arguments(arguments);
    }
    let result = client.call_tool(params).await?;
    anyhow::ensure!(
        result.is_error != Some(true),
        "{name} が失敗した: {result:?}"
    );
    result
        .structured_content
        .ok_or_else(|| anyhow::anyhow!("{name} の結果に structuredContent がない"))
}

/// `list_documents` の一覧の `path` のファイルの名前。
pub fn document_names(documents: &[Value]) -> Vec<String> {
    documents
        .iter()
        .filter_map(|d| d["path"].as_str())
        .filter_map(|p| Path::new(p).file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .collect()
}

/// `check` が `Some` を返すまで、`timeout` まで呼び直す。最後の `Err` か、`what` の失敗を返す。
pub async fn eventually<T, F, Fut>(what: &str, timeout: Duration, mut check: F) -> anyhow::Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = anyhow::Result<Option<T>>>,
{
    let deadline = Instant::now() + timeout;
    let mut last = None;
    loop {
        match check().await {
            Ok(Some(value)) => return Ok(value),
            Ok(None) => {}
            Err(e) => last = Some(e),
        }
        if Instant::now() >= deadline {
            return Err(match last {
                Some(e) => e.context(format!("{timeout:?} たっても {what}")),
                None => anyhow::anyhow!("{timeout:?} たっても {what}"),
            });
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

pub fn free_port() -> std::io::Result<u16> {
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port())
}

/// `127.0.0.1:port` への TCP の接続を受け付けるか。
pub fn accepts(port: u16) -> bool {
    TcpStream::connect_timeout(
        &(Ipv4Addr::LOCALHOST, port).into(),
        Duration::from_millis(500),
    )
    .is_ok()
}

/// `path` がすでにあれば、番号を付けた別の名前にする。
fn unique(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    (1..)
        .map(|n| path.with_extension(format!("{n}.log")))
        .find(|p| !p.exists())
        .expect("番号は尽きない")
}

/// ポート `port` の `/mcp` にトークン `token` で POST を送ったときの HTTP の状態コード。
pub async fn mcp_status(port: u16, token: &str) -> anyhow::Result<u16> {
    let response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/mcp"))
        .bearer_auth(token)
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}))
        .send()
        .await?;
    Ok(response.status().as_u16())
}

/// 設定ファイル（`settings.json`）の `port` と `token`。
pub fn read_settings(data_dir: &Path) -> anyhow::Result<(u16, String)> {
    let value: Value = serde_json::from_slice(&fs::read(data_dir.join("settings.json"))?)?;
    Ok((
        value["port"]
            .as_u64()
            .ok_or_else(|| anyhow::anyhow!("port がない: {value}"))? as u16,
        value["token"].as_str().unwrap_or_default().to_owned(),
    ))
}

/// 開始ウィンドウ（ラベル `main`）の接続情報の行 `heading`（`URL`・`トークン`・`Claude Code に登録するコマンド`）の値が
/// 出るまで待って返す。`wd` の操作の対象は `main` にする。
pub async fn start_window_value(wd: &WebDriver, heading: &str) -> anyhow::Result<String> {
    eventually("開始ウィンドウが出ない", WAIT, || async {
        Ok(wd
            .handles()
            .await?
            .contains(&"main".to_owned())
            .then_some(()))
    })
    .await?;
    wd.switch_to("main").await?;
    let script = "const want = arguments[0];\
        for (const row of document.querySelectorAll('#app dl > div')) {\
          const term = row.querySelector('dt');\
          const code = row.querySelector('dd code');\
          if (term && code && term.textContent.trim() === want) return code.textContent.trim();\
        }\
        return null;";
    eventually(&format!("「{heading}」の値が出ない"), WAIT, || async {
        Ok(wd
            .execute(script, json!([heading]))
            .await?
            .as_str()
            .filter(|v| !v.is_empty())
            .map(str::to_owned))
    })
    .await
}
