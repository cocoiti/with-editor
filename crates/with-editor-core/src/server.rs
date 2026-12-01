//! MCP サーバの起動・ポートの変更・トークンの作り直しと、接続情報（`docs/spec/app.md` の「接続情報」「設定」）。
//!
//! [`McpServerController`] が設定ファイル（[`crate::settings`]）と [`McpServer`] の待ち受けを受け持つ。
//! 待ち受けられなくても失敗にせず、状態（[`ServerStatus`]）に理由を入れて動き続ける。
//! 接続情報が変わったら [`McpServerController::subscribe`] で受け取れる（画面がすべてのウィンドウに出し直す）。
//! 同じ設定ファイルに持つエディタの表示の設定（[`EditorSettings`]）も受け持ち、変わったら
//! [`McpServerController::subscribe_editor_settings`] で受け取れる。

use crate::i18n::{t, tf};
use std::{
    fmt, io,
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use serde::Serialize;
use tokio::{
    net::{TcpListener, TcpSocket},
    sync::{Mutex, watch},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

use crate::{
    build::BuildKind,
    data_dir,
    document::Registry,
    mcp::{McpOptions, McpServer},
    settings::{
        self, ChatPanelSettings, DEFAULT_EDITOR_FONT_SIZE, EditorSettings, MIN_PORT, Settings,
        editor_font_family, parse_editor_font_size,
    },
};

/// 待ち受けを止めるときに、開いている接続が閉じるのを待つ時間。過ぎたら打ち切る。
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

/// 待ち受けのキューの長さ。
const LISTEN_BACKLOG: u32 = 1024;

/// MCP サーバの URL。
pub fn mcp_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

/// 配るビルドの、Claude Code に登録するコマンド。
pub fn registration_command(port: u16, token: &str) -> String {
    registration_command_for(BuildKind::Release, port, token)
}

/// `build` のビルドの、Claude Code に登録するコマンド。登録する名前はビルドで違う（[`BuildKind::server_name`]）。
pub fn registration_command_for(build: BuildKind, port: u16, token: &str) -> String {
    format!(
        "claude mcp add --transport http {} {} --header \"Authorization: Bearer {token}\"",
        build.server_name(),
        mcp_url(port)
    )
}

/// イベントの流れ（`docs/spec/chat.md`）を 1 イベント 1 行で受けるコマンド（`docs/spec/app.md` の「接続情報」）。
pub fn events_command(port: u16, token: &str) -> String {
    format!(
        "curl -N -H \"Authorization: Bearer {token}\" http://127.0.0.1:{port}/events | grep --line-buffered \"^data: \""
    )
}

/// MCP サーバの状態。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ServerStatus {
    /// `127.0.0.1:{port}` で待ち受けている。
    Listening { port: u16 },
    /// `port` で待ち受けられなかった。
    Failed { port: u16, reason: String },
}

impl ServerStatus {
    /// 接続情報に出す文。
    pub fn message(&self) -> String {
        match self {
            Self::Listening { port } => tf("app.server.listening", &[("port", port)]),
            Self::Failed { reason, .. } => tf("app.server.failed", &[("reason", reason)]),
        }
    }
}

/// 接続情報。ポートは設定の値（待ち受けられていないときも設定の値）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInfo {
    pub port: u16,
    pub token: String,
    pub url: String,
    pub command: String,
    /// イベントの流れを受けるコマンド（[`events_command`]）。
    pub events_command: String,
    pub status: ServerStatus,
    /// `status` を文にしたもの。
    pub status_message: String,
    /// 設定ファイルを保存できなかったときの「設定を保存できません: {理由}」。
    pub save_error: Option<String>,
    /// 起動のときに以前のデータのフォルダから引き継げなかったときの「以前のデータを引き継げません: {理由}」
    /// （[`crate::data_dir::migration_error_message`]）。その起動の間は変わらない。
    pub migration_error: Option<String>,
}

impl ConnectionInfo {
    pub fn new(port: u16, token: &str, status: ServerStatus, save_error: Option<String>) -> Self {
        Self {
            port,
            token: token.to_owned(),
            url: mcp_url(port),
            command: registration_command(port, token),
            events_command: events_command(port, token),
            status_message: status.message(),
            status,
            save_error,
            migration_error: None,
        }
    }

    /// 登録するコマンドを `build` のビルドのもの（[`registration_command_for`]）にしたもの。
    pub fn with_build(mut self, build: BuildKind) -> Self {
        self.command = registration_command_for(build, self.port, &self.token);
        self
    }

    /// 「以前のデータを引き継げません: {理由}」を付けたもの。
    pub fn with_migration_error(mut self, migration_error: Option<String>) -> Self {
        self.migration_error = migration_error;
        self
    }
}

/// ポートを変えられなかった理由。どれのときもポートと待ち受けは元のまま。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortChangeError {
    /// 1024〜65535 の 10 進の整数でない。
    Invalid,
    /// ほかのプログラムが使っている。
    InUse { port: u16 },
    /// それ以外の OS のエラー（文）。
    Os(String),
}

impl fmt::Display for PortChangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid => f.write_str(t("app.settings.invalidPort")),
            Self::InUse { port } => write!(f, "{}", in_use_reason(*port)),
            Self::Os(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for PortChangeError {}

/// エディタの表示の設定の変え方（`docs/spec/editor.md` の「拡大と縮小」「折り返し」、`docs/spec/app.md` の
/// 「設定のウィンドウ」）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorSettingsChange {
    /// メニューの「拡大」「縮小」・設定のウィンドウの増減のボタン。大きさを足す（9〜36 の端で止める）。
    StepFontSize(i32),
    /// メニューの「実際のサイズ」。大きさを 14 にする。
    ActualSize,
    /// メニューの「行を折り返す」。
    ToggleLineWrapping,
    /// 設定のウィンドウの「フォント」のポップアップで選んだ値。
    FontFamily(String),
    /// 設定のウィンドウの「大きさ」の欄の入力。
    FontSize(String),
}

/// エディタの表示の設定を変えられなかった理由。どれのときも設定は元のまま。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorSettingsError {
    /// 「大きさ」の欄の入力が 9〜36 の 10 進の整数でない。
    InvalidFontSize,
    /// 「フォント」が設定の表の一覧にない（画面のポップアップからは来ない）。
    InvalidFontFamily(String),
}

impl fmt::Display for EditorSettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFontSize => f.write_str(t("app.settings.invalidFontSize")),
            Self::InvalidFontFamily(name) => {
                f.write_str(&tf("app.settings.invalidFont", &[("name", name)]))
            }
        }
    }
}

impl std::error::Error for EditorSettingsError {}

impl EditorSettingsChange {
    /// `current` に当てた値。
    pub fn apply(&self, current: EditorSettings) -> Result<EditorSettings, EditorSettingsError> {
        Ok(match self {
            Self::StepFontSize(delta) => current.stepped(*delta),
            Self::ActualSize => EditorSettings {
                editor_font_size: DEFAULT_EDITOR_FONT_SIZE,
                ..current
            },
            Self::ToggleLineWrapping => EditorSettings {
                line_wrapping: !current.line_wrapping,
                ..current
            },
            Self::FontFamily(name) => EditorSettings {
                editor_font_family: editor_font_family(name)
                    .ok_or_else(|| EditorSettingsError::InvalidFontFamily(name.clone()))?,
                ..current
            },
            Self::FontSize(input) => EditorSettings {
                editor_font_size: parse_editor_font_size(input)
                    .ok_or(EditorSettingsError::InvalidFontSize)?,
                ..current
            },
        })
    }
}

/// 入力の前後の空白を除いた 1024〜65535 の 10 進の整数。
pub fn parse_port(input: &str) -> Option<u16> {
    let digits = input.trim();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u16>().ok().filter(|port| *port >= MIN_PORT)
}

fn in_use_reason(port: u16) -> String {
    tf("app.server.portInUse", &[("port", &port)])
}

fn bind_reason(port: u16, error: &io::Error) -> String {
    if error.kind() == io::ErrorKind::AddrInUse {
        in_use_reason(port)
    } else {
        error.to_string()
    }
}

fn save_error_message(error: &io::Error) -> String {
    tf("app.settings.saveFailed", &[("reason", error)])
}

/// `127.0.0.1:{port}` で待ち受ける。
///
/// `SO_REUSEADDR` を付けない。付けると macOS（BSD）では、ほかのプログラムが `0.0.0.0` の同じポートで
/// 待ち受けていても 127.0.0.1 に bind でき、使われていることに気づけない。
fn bind(port: u16) -> io::Result<TcpListener> {
    let socket = TcpSocket::new_v4()?;
    socket.set_reuseaddr(false)?;
    socket.bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
    socket.listen(LISTEN_BACKLOG)
}

/// 動いている待ち受け。
#[derive(Debug)]
struct Running {
    port: u16,
    cancellation_token: CancellationToken,
    handle: JoinHandle<io::Result<()>>,
}

#[derive(Debug)]
struct State {
    settings: Settings,
    running: Option<Running>,
    status: ServerStatus,
    save_error: Option<String>,
    migration_error: Option<String>,
    build: BuildKind,
}

impl State {
    fn info(&self) -> ConnectionInfo {
        ConnectionInfo::new(
            self.settings.port(),
            self.settings.token(),
            self.status.clone(),
            self.save_error.clone(),
        )
        .with_build(self.build)
        .with_migration_error(self.migration_error.clone())
    }
}

#[derive(Debug)]
struct Inner {
    mcp: McpServer,
    settings_path: PathBuf,
    state: Mutex<State>,
    info: watch::Sender<ConnectionInfo>,
    editor: watch::Sender<EditorSettings>,
}

/// 設定ファイルと MCP サーバの待ち受けを受け持つ。複製しても同じものを指す。tokio の実行時の中で使う。
#[derive(Debug, Clone)]
pub struct McpServerController {
    inner: Arc<Inner>,
}

impl McpServerController {
    /// `settings_path` の設定を読み（なければ作り）、そのポートで待ち受けを始める。
    ///
    /// 待ち受けられない・設定を保存できないときも失敗にせず、接続情報に理由を入れる。
    /// 失敗にするのは、トークンを作る OS の乱数が使えないときだけ。
    pub async fn start(registry: Registry, settings_path: impl Into<PathBuf>) -> io::Result<Self> {
        Self::start_with_options(registry, settings_path, McpOptions::default()).await
    }

    /// リクエストのないまま `idle_timeout` たったセッションを終える MCP サーバで始める。
    pub async fn start_with_idle_timeout(
        registry: Registry,
        settings_path: impl Into<PathBuf>,
        idle_timeout: Duration,
    ) -> io::Result<Self> {
        let options = McpOptions {
            idle_timeout,
            ..McpOptions::default()
        };
        Self::start_with_options(registry, settings_path, options).await
    }

    /// `options` で作った MCP サーバで始める。
    pub async fn start_with_options(
        registry: Registry,
        settings_path: impl Into<PathBuf>,
        options: McpOptions,
    ) -> io::Result<Self> {
        Self::start_for_build(registry, settings_path, options, BuildKind::Release).await
    }

    /// `build` のビルドとして始める。設定ファイルの `port` がない・正しくないときはそのビルドのポートの既定値にし、
    /// 接続情報の登録するコマンドはそのビルドの名前で出す（`docs/spec/app.md` の「開発用のビルドと配るビルドの分け方」）。
    pub async fn start_for_build(
        registry: Registry,
        settings_path: impl Into<PathBuf>,
        options: McpOptions,
        build: BuildKind,
    ) -> io::Result<Self> {
        let settings_path = settings_path.into();
        let loaded = Settings::load_with_default_port(&settings_path, build.default_port())?;
        let settings = loaded.settings;
        let mcp = McpServer::with_options(registry, settings.token(), options);
        let port = settings.port();
        let (running, status) = match bind(port) {
            Ok(listener) => (
                Some(spawn(&mcp, port, listener)),
                ServerStatus::Listening { port },
            ),
            Err(e) => (
                None,
                ServerStatus::Failed {
                    port,
                    reason: bind_reason(port, &e),
                },
            ),
        };
        let state = State {
            settings,
            running,
            status,
            save_error: loaded.save_error.as_ref().map(save_error_message),
            migration_error: None,
            build,
        };
        let info = watch::Sender::new(state.info());
        let editor = watch::Sender::new(state.settings.editor());
        Ok(Self {
            inner: Arc::new(Inner {
                mcp,
                settings_path,
                state: Mutex::new(state),
                info,
                editor,
            }),
        })
    }

    /// MCP サーバ（開いている文書・トークン・接続中のセッション）。
    pub fn mcp(&self) -> &McpServer {
        &self.inner.mcp
    }

    /// 今の接続情報。
    pub fn info(&self) -> ConnectionInfo {
        self.inner.info.borrow().clone()
    }

    /// 接続情報が変わったことを受け取る。
    pub fn subscribe(&self) -> watch::Receiver<ConnectionInfo> {
        self.inner.info.subscribe()
    }

    /// 今のエディタの表示の設定。
    pub fn editor_settings(&self) -> EditorSettings {
        *self.inner.editor.borrow()
    }

    /// エディタの表示の設定が変わったことを受け取る。
    pub fn subscribe_editor_settings(&self) -> watch::Receiver<EditorSettings> {
        self.inner.editor.subscribe()
    }

    /// エディタの表示の設定を `change` のとおりに変えて保存し、変えたあとの値を返す。
    ///
    /// 変えたあとの値が今と同じ（端の大きさでの「拡大」など）なら、保存も知らせもしない。保存できなくてもメモリの
    /// 値は変え（文書のウィンドウに当てる）、接続情報の「設定を保存できません: {理由}」を出す。
    pub async fn change_editor_settings(
        &self,
        change: EditorSettingsChange,
    ) -> Result<EditorSettings, EditorSettingsError> {
        let mut state = self.inner.state.lock().await;
        let current = state.settings.editor();
        let next = change.apply(current)?;
        if next == current {
            return Ok(current);
        }
        state.settings.set_editor(next);
        self.save(&mut state);
        self.inner.editor.send_replace(next);
        self.publish(&state);
        Ok(next)
    }

    /// 新しい文書のウィンドウのチャットの欄の出す・隠すと幅（設定ファイルの `chatPanelOpen`・`chatPanelWidth`）。
    pub async fn chat_panel_settings(&self) -> ChatPanelSettings {
        self.inner.state.lock().await.settings.chat_panel()
    }

    /// チャットの欄を出した・隠した・幅を変え終えたウィンドウの今の状態 `chat_panel` で、設定ファイルの
    /// `chatPanelOpen`・`chatPanelWidth` を書き換える（`docs/spec/chat.md` の「覚えておく状態」）。幅は下限・上限に
    /// 収める。今と同じなら書かない。保存できなくてもメモリの値は変え、接続情報の「設定を保存できません」を出す。
    pub async fn set_chat_panel_settings(
        &self,
        chat_panel: ChatPanelSettings,
    ) -> ChatPanelSettings {
        let mut state = self.inner.state.lock().await;
        let next = chat_panel.clamped();
        if next == state.settings.chat_panel() {
            return next;
        }
        state.settings.set_chat_panel(next);
        self.save(&mut state);
        self.publish(&state);
        next
    }

    fn publish(&self, state: &State) {
        self.inner.info.send_replace(state.info());
    }

    /// 設定ファイルに書き、保存できないときの文を更新する。
    fn save(&self, state: &mut State) {
        state.save_error = state
            .settings
            .save(&self.inner.settings_path)
            .err()
            .as_ref()
            .map(save_error_message);
    }

    /// ポートを `input`（設定のウィンドウの入力）に変える。
    ///
    /// 新しいポートで待ち受けを始められたら設定ファイルに保存し、古いポートの待ち受けを止める
    /// （古いポートのセッションとイベントの流れの接続は終わる）。今と同じポートで待ち受けているときは何もしない。
    pub async fn change_port(&self, input: &str) -> Result<(), PortChangeError> {
        let port = parse_port(input).ok_or(PortChangeError::Invalid)?;
        let mut state = self.inner.state.lock().await;
        if state.running.as_ref().is_some_and(|r| r.port == port) {
            return Ok(());
        }
        let listener = bind(port).map_err(|e| match e.kind() {
            io::ErrorKind::AddrInUse => PortChangeError::InUse { port },
            _ => PortChangeError::Os(e.to_string()),
        })?;
        state.settings.set_port(port);
        self.save(&mut state);
        if let Some(old) = state.running.take() {
            self.stop(old).await;
        }
        state.running = Some(spawn(&self.inner.mcp, port, listener));
        state.status = ServerStatus::Listening { port };
        self.publish(&state);
        Ok(())
    }

    /// 新しいトークンを作って保存し、以後の接続の検査に使う。保存できなくても差し替える。
    /// 接続中のセッションとイベントの流れの接続は終わる。
    /// 新しいトークンを返す。
    pub async fn regenerate_token(&self) -> io::Result<String> {
        let token = settings::new_token()?;
        let mut state = self.inner.state.lock().await;
        state.settings.set_token(token.clone());
        self.save(&mut state);
        self.inner.mcp.replace_token(token.clone()).await;
        self.publish(&state);
        Ok(token)
    }

    /// 確かめ（`docs/spec/app.md` の「トークンの作り直し」）の答え `confirmed` を待ち、「作り直す」（`Some(true)`）の
    /// ときだけトークンを作り直して、作り直したあとの接続情報を返す。「キャンセル」（`Some(false)`。Return・Esc も）と、
    /// シートを出せずに答えが来ない（`None`）ときは何もせず `None` を返す。答えが来るまでは何も変えない。
    pub async fn regenerate_token_if_confirmed(
        &self,
        confirmed: impl Future<Output = Option<bool>>,
    ) -> io::Result<Option<ConnectionInfo>> {
        if !confirmed.await.unwrap_or(false) {
            return Ok(None);
        }
        self.regenerate_token().await?;
        Ok(Some(self.info()))
    }

    /// 起動のときに以前のデータのフォルダから引き継げなかったことを、接続情報の下の
    /// 「以前のデータを引き継げません: {理由}」にする（`docs/spec/app.md` の「アプリのデータのフォルダ」）。
    pub async fn report_migration_error(&self, error: &io::Error) {
        let mut state = self.inner.state.lock().await;
        state.migration_error = Some(data_dir::migration_error_message(error));
        self.publish(&state);
    }

    /// 待ち受けを止める（アプリの終了）。接続中のセッションは終わる。
    pub async fn shutdown(&self) {
        let mut state = self.inner.state.lock().await;
        if let Some(running) = state.running.take() {
            self.stop(running).await;
        }
    }

    /// 待ち受けを止め、セッションを終える。接続が閉じるのを待ちきれなければ打ち切る。
    async fn stop(&self, running: Running) {
        let Running {
            cancellation_token,
            mut handle,
            ..
        } = running;
        cancellation_token.cancel();
        if tokio::time::timeout(STOP_TIMEOUT, &mut handle)
            .await
            .is_err()
        {
            handle.abort();
            self.inner.mcp.end_all_sessions().await;
        }
    }
}

fn spawn(mcp: &McpServer, port: u16, listener: TcpListener) -> Running {
    let cancellation_token = CancellationToken::new();
    let handle = tokio::spawn({
        let mcp = mcp.clone();
        let cancellation_token = cancellation_token.clone();
        async move { mcp.serve(listener, cancellation_token).await }
    });
    Running {
        port,
        cancellation_token,
        handle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_port_accepts_trimmed_decimal_in_range() {
        assert_eq!(parse_port("40001"), Some(40001));
        assert_eq!(parse_port(" 40001 "), Some(40001));
        assert_eq!(parse_port("\t1024\n"), Some(1024));
        assert_eq!(parse_port("65535"), Some(65535));
        for input in [
            "",
            " ",
            "80",
            "1023",
            "65536",
            "70000",
            "40a",
            "4e4",
            "+40001",
            "-1",
            "40 001",
            "0x9c41",
            "40001.0",
            "99999999999999999999",
        ] {
            assert_eq!(parse_port(input), None, "{input:?}");
        }
    }

    #[test]
    fn status_messages() {
        assert_eq!(
            ServerStatus::Listening { port: 39217 }.message(),
            "待ち受け中（127.0.0.1:39217）"
        );
        assert_eq!(
            ServerStatus::Failed {
                port: 39217,
                reason: in_use_reason(39217)
            }
            .message(),
            "MCP サーバを起動できません: ポート 39217 はほかのプログラムが使っています"
        );
        assert_eq!(
            PortChangeError::Invalid.to_string(),
            "1024〜65535 の整数を入力してください"
        );
        assert_eq!(
            PortChangeError::InUse { port: 40001 }.to_string(),
            "ポート 40001 はほかのプログラムが使っています"
        );
    }

    #[test]
    fn connection_info_uses_the_port_and_token() {
        let info = ConnectionInfo::new(
            39217,
            "abc",
            ServerStatus::Failed {
                port: 39217,
                reason: "x".to_owned(),
            },
            None,
        );
        assert_eq!(info.url, "http://127.0.0.1:39217/mcp");
        assert_eq!(
            info.command,
            "claude mcp add --transport http with-editor http://127.0.0.1:39217/mcp --header \"Authorization: Bearer abc\""
        );
        assert_eq!(
            info.events_command,
            "curl -N -H \"Authorization: Bearer abc\" http://127.0.0.1:39217/events | grep --line-buffered \"^data: \""
        );
        assert_eq!(info.status_message, "MCP サーバを起動できません: x");
    }

    #[test]
    fn dev_build_registers_with_the_dev_name() {
        let info = ConnectionInfo::new(39218, "abc", ServerStatus::Listening { port: 39218 }, None);
        assert_eq!(
            info.clone().with_build(BuildKind::Dev).command,
            "claude mcp add --transport http with-editor-dev http://127.0.0.1:39218/mcp --header \"Authorization: Bearer abc\""
        );
        assert_eq!(
            info.clone().with_build(BuildKind::Release).command,
            info.command
        );
        assert_eq!(
            registration_command_for(BuildKind::Release, 39217, "abc"),
            registration_command(39217, "abc")
        );
    }

    #[test]
    fn editor_settings_changes() {
        let current = EditorSettings::default();
        let apply = |change: EditorSettingsChange| change.apply(current);
        assert_eq!(
            apply(EditorSettingsChange::StepFontSize(1))
                .unwrap()
                .editor_font_size,
            15
        );
        assert_eq!(
            apply(EditorSettingsChange::FontSize(" 18 ".to_owned()))
                .unwrap()
                .editor_font_size,
            18
        );
        assert_eq!(
            apply(EditorSettingsChange::FontSize("40".to_owned())),
            Err(EditorSettingsError::InvalidFontSize)
        );
        assert_eq!(
            EditorSettingsError::InvalidFontSize.to_string(),
            "9〜36 の整数を入力してください"
        );
        assert_eq!(
            apply(EditorSettingsChange::FontFamily("Menlo".to_owned()))
                .unwrap()
                .editor_font_family,
            "Menlo"
        );
        assert!(apply(EditorSettingsChange::FontFamily("menlo".to_owned())).is_err());
        assert!(
            !apply(EditorSettingsChange::ToggleLineWrapping)
                .unwrap()
                .line_wrapping
        );
        let large = EditorSettings {
            editor_font_size: 30,
            ..current
        };
        assert_eq!(
            EditorSettingsChange::ActualSize
                .apply(large)
                .unwrap()
                .editor_font_size,
            14
        );
    }

    #[tokio::test]
    async fn bind_reports_a_port_in_use() {
        let blocker = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = blocker.local_addr().unwrap().port();
        let error = bind(port).unwrap_err();
        assert_eq!(bind_reason(port, &error), in_use_reason(port));
    }

    #[tokio::test]
    async fn migration_error_is_published_with_the_connection_info() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::settings::FILE_NAME);
        std::fs::write(&path, r#"{"port": 1024, "token": "x"}"#).unwrap();
        let controller = McpServerController::start(Registry::new(), &path)
            .await
            .unwrap();
        assert_eq!(controller.info().migration_error, None);
        let mut receiver = controller.subscribe();
        receiver.borrow_and_update();

        controller
            .report_migration_error(&io::Error::from(io::ErrorKind::PermissionDenied))
            .await;

        assert!(receiver.has_changed().unwrap());
        let info = controller.info();
        assert_eq!(
            info.migration_error.as_deref(),
            Some("以前のデータを引き継げません: permission denied")
        );
        assert_eq!(
            serde_json::to_value(&info).unwrap()["migrationError"],
            "以前のデータを引き継げません: permission denied"
        );
        controller.regenerate_token().await.unwrap();
        assert!(
            controller.info().migration_error.is_some(),
            "その起動の間は出したまま"
        );
        controller.shutdown().await;
    }

    #[tokio::test]
    async fn chat_panel_settings_are_saved_to_the_settings_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::settings::FILE_NAME);
        std::fs::write(&path, r#"{"port": 1024, "token": "x"}"#).unwrap();
        let controller = McpServerController::start(Registry::new(), &path)
            .await
            .unwrap();
        assert_eq!(
            controller.chat_panel_settings().await,
            ChatPanelSettings::default()
        );

        let saved = controller
            .set_chat_panel_settings(ChatPanelSettings {
                open: true,
                width: 900,
            })
            .await;

        assert_eq!(
            saved,
            ChatPanelSettings {
                open: true,
                width: 640
            }
        );
        let file: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(file["chatPanelOpen"], true);
        assert_eq!(file["chatPanelWidth"], 640);
        controller.shutdown().await;
    }
}
