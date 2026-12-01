//! 設定ファイル（ポート・トークンと、エディタの表示の設定）（`docs/spec/app.md` の「設定」「設定ファイル」）。
//!
//! 場所は呼び出し元が決める（アプリは Tauri のアプリ用のデータの場所、テストは一時フォルダ）。
//! 知らない項目は消さずに残し、書くときは同じフォルダの一時ファイルから置き換えて権限を 0600 にする。

use crate::i18n::t;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::reopen::ReopenConfirmation;

/// ポートの既定値（`docs/adr/2026-11-28-mcp-builtin-streamable-http.md`）。
pub const DEFAULT_PORT: u16 = 39217;

/// 設定できるポートの最小値。
pub const MIN_PORT: u16 = 1024;

/// 設定ファイルの名前。
pub const FILE_NAME: &str = "settings.json";

/// JSON として読めない設定ファイルを移す先の名前。
pub const BROKEN_FILE_NAME: &str = "settings.json.broken";

/// トークンを作る乱数のバイト数。
const TOKEN_BYTES: usize = 32;

/// トークンの文字数（16 進数）。
const TOKEN_LEN: usize = TOKEN_BYTES * 2;

const PORT_KEY: &str = "port";
const TOKEN_KEY: &str = "token";
const FONT_FAMILY_KEY: &str = "editorFontFamily";
const FONT_SIZE_KEY: &str = "editorFontSize";
const LINE_WRAPPING_KEY: &str = "lineWrapping";
const CHAT_PANEL_OPEN_KEY: &str = "chatPanelOpen";
const CHAT_PANEL_WIDTH_KEY: &str = "chatPanelWidth";

/// `editorFontFamily` の取りうる値（`docs/spec/app.md` の「設定」の表）。設定のウィンドウのポップアップもこの順に並べる。
pub const EDITOR_FONT_FAMILIES: [&str; 7] = [
    "ui-monospace",
    "Menlo",
    "Monaco",
    "Courier New",
    "Osaka-Mono",
    "Hiragino Sans",
    "system-ui",
];

/// `editorFontFamily` の既定値（SF Mono）。
pub const DEFAULT_EDITOR_FONT_FAMILY: &str = "ui-monospace";

/// `editorFontSize` の既定値（メニューの「実際のサイズ」で戻す値）。
pub const DEFAULT_EDITOR_FONT_SIZE: u8 = 14;

/// `editorFontSize` の最小値。
pub const MIN_EDITOR_FONT_SIZE: u8 = 9;

/// `editorFontSize` の最大値。
pub const MAX_EDITOR_FONT_SIZE: u8 = 36;

/// `lineWrapping` の既定値。
pub const DEFAULT_LINE_WRAPPING: bool = true;

/// チャットの欄の幅の下限・上限・既定値（px。`docs/spec/chat.md` の「幅」）。
pub const CHAT_PANEL_MIN_WIDTH: u16 = 280;
pub const CHAT_PANEL_MAX_WIDTH: u16 = 640;
pub const CHAT_PANEL_DEFAULT_WIDTH: u16 = 360;

/// 新しい文書のウィンドウのチャットの欄の出す・隠すと幅（`docs/spec/chat.md` の「覚えておく状態」）。設定ファイルの
/// `chatPanelOpen`・`chatPanelWidth`。ウィンドウの記録の `chatPanel` も同じ形（`{"open", "width"}`）で書く。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatPanelSettings {
    pub open: bool,
    /// [`CHAT_PANEL_MIN_WIDTH`]〜[`CHAT_PANEL_MAX_WIDTH`]。
    pub width: u16,
}

impl Default for ChatPanelSettings {
    fn default() -> Self {
        Self {
            open: false,
            width: CHAT_PANEL_DEFAULT_WIDTH,
        }
    }
}

impl ChatPanelSettings {
    /// 幅を下限・上限に収めたもの。
    pub fn clamped(self) -> Self {
        Self {
            width: self.width.clamp(CHAT_PANEL_MIN_WIDTH, CHAT_PANEL_MAX_WIDTH),
            ..self
        }
    }

    /// JSON の `{"open": 真偽値, "width": 整数}` を読む。形が違えば `None`。幅は下限・上限に収める。
    pub fn from_value(value: &Value) -> Option<Self> {
        let open = value.get("open")?.as_bool()?;
        let width = value.get("width")?;
        let width = match (width.as_u64(), width.as_i64()) {
            (Some(w), _) => u16::try_from(w).unwrap_or(u16::MAX),
            (None, Some(_)) => 0,
            _ => return None,
        };
        Some(Self { open, width }.clamped())
    }
}

/// 280〜640 の幅なら、その値。
fn chat_panel_width(width: u64) -> Option<u16> {
    u16::try_from(width)
        .ok()
        .filter(|width| (CHAT_PANEL_MIN_WIDTH..=CHAT_PANEL_MAX_WIDTH).contains(width))
}

/// エディタの表示の設定（`docs/spec/editor.md` の「文字の種類と大きさ」「折り返し」）。アプリで 1 つだけ持ち、
/// すべての文書のウィンドウとタブに同じ値が効く。画面にはこの形（項目の名前は設定ファイルと同じ）で送る。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorSettings {
    /// [`EDITOR_FONT_FAMILIES`] のどれか。
    pub editor_font_family: &'static str,
    /// [`MIN_EDITOR_FONT_SIZE`]〜[`MAX_EDITOR_FONT_SIZE`]。
    pub editor_font_size: u8,
    pub line_wrapping: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            editor_font_family: DEFAULT_EDITOR_FONT_FAMILY,
            editor_font_size: DEFAULT_EDITOR_FONT_SIZE,
            line_wrapping: DEFAULT_LINE_WRAPPING,
        }
    }
}

impl EditorSettings {
    /// 大きさを `delta` だけ変えたもの。[`MIN_EDITOR_FONT_SIZE`]〜[`MAX_EDITOR_FONT_SIZE`] の端で止める。
    pub fn stepped(self, delta: i32) -> Self {
        let size = (i32::from(self.editor_font_size) + delta).clamp(
            i32::from(MIN_EDITOR_FONT_SIZE),
            i32::from(MAX_EDITOR_FONT_SIZE),
        );
        Self {
            editor_font_size: u8::try_from(size).expect("範囲の中の大きさ"),
            ..self
        }
    }
}

/// [`EDITOR_FONT_FAMILIES`] にある名前（大文字と小文字を区別する）なら、その名前。
pub fn editor_font_family(name: &str) -> Option<&'static str> {
    EDITOR_FONT_FAMILIES
        .into_iter()
        .find(|family| *family == name)
}

/// 9〜36 の大きさなら、その値。
fn editor_font_size(size: u64) -> Option<u8> {
    u8::try_from(size)
        .ok()
        .filter(|size| (MIN_EDITOR_FONT_SIZE..=MAX_EDITOR_FONT_SIZE).contains(size))
}

/// 設定のウィンドウの「大きさ」の欄の入力を読む。前後の空白を除いた 9〜36 の 10 進の整数でなければ `None`。
pub fn parse_editor_font_size(input: &str) -> Option<u8> {
    let digits = input.trim();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok().and_then(editor_font_size)
}

/// 設定の値。知らない項目も持ち、書くときに残す。
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    port: u16,
    token: String,
    editor: EditorSettings,
    chat_panel: ChatPanelSettings,
    extra: Map<String, Value>,
}

/// 設定ファイルを読んだ結果。
#[derive(Debug)]
pub struct Loaded {
    pub settings: Settings,
    /// 作った・書き直した・移したのに失敗したときの理由。アプリはメモリの値で動き続ける。
    pub save_error: Option<io::Error>,
}

impl Settings {
    /// 既定のポートと新しいトークン。
    pub fn new() -> io::Result<Self> {
        Self::with_default_port(DEFAULT_PORT)
    }

    /// ポート `default_port`（ビルドのポートの既定値。[`crate::build::BuildKind::default_port`]）と新しいトークン。
    pub fn with_default_port(default_port: u16) -> io::Result<Self> {
        Ok(Self {
            port: default_port,
            token: new_token()?,
            editor: EditorSettings::default(),
            chat_panel: ChatPanelSettings::default(),
            extra: Map::new(),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn set_port(&mut self, port: u16) {
        self.port = port;
    }

    pub fn set_token(&mut self, token: impl Into<String>) {
        self.token = token.into();
    }

    /// エディタの表示の設定。
    pub fn editor(&self) -> EditorSettings {
        self.editor
    }

    pub fn set_editor(&mut self, editor: EditorSettings) {
        self.editor = editor;
    }

    /// 新しい文書のウィンドウのチャットの欄の出す・隠すと幅。
    pub fn chat_panel(&self) -> ChatPanelSettings {
        self.chat_panel
    }

    /// 幅は下限・上限に収めて覚える。
    pub fn set_chat_panel(&mut self, chat_panel: ChatPanelSettings) {
        self.chat_panel = chat_panel.clamped();
    }

    /// `path` の設定ファイルを読む。ない・正しくない項目がある・JSON として読めないときは直して書く。
    ///
    /// 書けなくても失敗にせず、[`Loaded::save_error`] に理由を入れて直した値を返す。
    /// 失敗にするのは、トークンを作る OS の乱数が使えないときだけ。
    pub fn load(path: &Path) -> io::Result<Loaded> {
        Self::load_with_default_port(path, DEFAULT_PORT)
    }

    /// [`Settings::load`] と同じに読み、`port` がない・正しくないときは `default_port`（ビルドのポートの既定値）にする。
    pub fn load_with_default_port(path: &Path, default_port: u16) -> io::Result<Loaded> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let settings = Self::with_default_port(default_port)?;
                let save_error = settings.save(path).err();
                return Ok(Loaded {
                    settings,
                    save_error,
                });
            }
            // 読めない（権限など）ときは、ファイルを残したままメモリの値で動く。
            Err(e) => {
                return Ok(Loaded {
                    settings: Self::with_default_port(default_port)?,
                    save_error: Some(e),
                });
            }
        };
        let Some(object) = parse_object(&bytes) else {
            let settings = Self::with_default_port(default_port)?;
            let save_error = fs::rename(path, broken_path(path))
                .and_then(|()| settings.save(path))
                .err();
            return Ok(Loaded {
                settings,
                save_error,
            });
        };
        let (settings, changed) = Self::from_object(object, default_port)?;
        let save_error = if changed {
            settings.save(path).err()
        } else {
            None
        };
        Ok(Loaded {
            settings,
            save_error,
        })
    }

    /// JSON のオブジェクトから作る。正しくない項目は既定値・新しいトークンにし、変えたかを返す。
    fn from_object(mut extra: Map<String, Value>, default_port: u16) -> io::Result<(Self, bool)> {
        let port = extra.remove(PORT_KEY);
        let token = extra.remove(TOKEN_KEY);
        let valid_port = port
            .as_ref()
            .and_then(Value::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .filter(|p| *p >= MIN_PORT);
        let valid_token = token.as_ref().and_then(Value::as_str).and_then(valid_token);
        let family = extra
            .remove(FONT_FAMILY_KEY)
            .as_ref()
            .and_then(Value::as_str)
            .and_then(editor_font_family);
        let size = extra
            .remove(FONT_SIZE_KEY)
            .as_ref()
            .and_then(Value::as_u64)
            .and_then(editor_font_size);
        let wrapping = extra
            .remove(LINE_WRAPPING_KEY)
            .as_ref()
            .and_then(Value::as_bool);
        let chat_open = extra
            .remove(CHAT_PANEL_OPEN_KEY)
            .as_ref()
            .and_then(Value::as_bool);
        let chat_width = extra
            .remove(CHAT_PANEL_WIDTH_KEY)
            .as_ref()
            .and_then(Value::as_u64)
            .and_then(chat_panel_width);
        let changed = valid_port.is_none()
            || valid_token.is_none()
            || token.as_ref().and_then(Value::as_str) != valid_token.as_deref()
            || family.is_none()
            || size.is_none()
            || wrapping.is_none()
            || chat_open.is_none()
            || chat_width.is_none();
        let settings = Self {
            port: valid_port.unwrap_or(default_port),
            token: match valid_token {
                Some(token) => token,
                None => new_token()?,
            },
            editor: EditorSettings {
                editor_font_family: family.unwrap_or(DEFAULT_EDITOR_FONT_FAMILY),
                editor_font_size: size.unwrap_or(DEFAULT_EDITOR_FONT_SIZE),
                line_wrapping: wrapping.unwrap_or(DEFAULT_LINE_WRAPPING),
            },
            chat_panel: ChatPanelSettings {
                open: chat_open.unwrap_or(false),
                width: chat_width.unwrap_or(CHAT_PANEL_DEFAULT_WIDTH),
            },
            extra,
        };
        Ok((settings, changed))
    }

    /// 設定ファイルの JSON の文字列。
    fn to_json(&self) -> String {
        let mut object = Map::new();
        object.insert(PORT_KEY.to_owned(), Value::from(self.port));
        object.insert(TOKEN_KEY.to_owned(), Value::from(self.token.clone()));
        object.insert(
            FONT_FAMILY_KEY.to_owned(),
            Value::from(self.editor.editor_font_family),
        );
        object.insert(
            FONT_SIZE_KEY.to_owned(),
            Value::from(self.editor.editor_font_size),
        );
        object.insert(
            LINE_WRAPPING_KEY.to_owned(),
            Value::from(self.editor.line_wrapping),
        );
        object.insert(
            CHAT_PANEL_OPEN_KEY.to_owned(),
            Value::from(self.chat_panel.open),
        );
        object.insert(
            CHAT_PANEL_WIDTH_KEY.to_owned(),
            Value::from(self.chat_panel.width),
        );
        object.extend(self.extra.clone());
        let mut json = serde_json::to_string_pretty(&Value::Object(object))
            .expect("JSON の値は文字列にできる");
        json.push('\n');
        json
    }

    /// `path` に書く。フォルダがなければ作り、同じフォルダの一時ファイルに書いてから置き換える。
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let temp = temp_path(path);
        let result = write_private(&temp, self.to_json().as_bytes()).and_then(|()| {
            fs::rename(&temp, path)?;
            Ok(())
        });
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }
}

/// JSON のオブジェクトとして読む。読めない・オブジェクトでなければ `None`。
fn parse_object(bytes: &[u8]) -> Option<Map<String, Value>> {
    match serde_json::from_slice(bytes).ok()? {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

/// 64 文字の 16 進数なら小文字にしたもの。
fn valid_token(token: &str) -> Option<String> {
    (token.len() == TOKEN_LEN && token.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| token.to_ascii_lowercase())
}

/// OS の乱数の 32 バイトから作った、64 文字の小文字の 16 進数のトークン。
pub fn new_token() -> io::Result<String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// 設定のウィンドウの「トークンを作り直す」を押したときの確かめ（`docs/spec/app.md` の「トークンの作り直し」）。
/// ボタンは右に「キャンセル」（既定。Return・Esc）、その左に「作り直す」。シートの形は開き直すときの確かめと同じなので、
/// 同じ型にする（`reopen` が「作り直す」のボタン）。
pub fn regenerate_confirmation() -> ReopenConfirmation {
    ReopenConfirmation {
        title: t("app.token.regenerateTitle").to_owned(),
        body: t("app.token.regenerateBody"),
        cancel: t("common.cancel"),
        reopen: t("app.token.regenerate"),
    }
}

/// `path` と同じフォルダの `settings.json.broken`。
fn broken_path(path: &Path) -> PathBuf {
    path.with_file_name(BROKEN_FILE_NAME)
}

/// `path` と同じフォルダの一時ファイル。同じプロセスの中でもぶつからない名前にする。
fn temp_path(path: &Path) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| FILE_NAME.to_owned());
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()))
}

/// 持ち主だけが読み書きできる（0600）ファイルを新しく作って書く。
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    // umask では 0600 より広がらないが、作ったときの権限をはっきり 0600 にする。
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn トークンを作り直す前の確かめの文言() {
        assert_eq!(
            regenerate_confirmation(),
            ReopenConfirmation {
                title: "トークンを作り直しますか？".into(),
                body: "接続中のエージェントはすべて切断され、イベントの流れ（SSE）の接続も切れます。エージェントには新しいトークンで登録し直す必要があります。この操作は取り消せません。",
                cancel: "キャンセル",
                reopen: "作り直す",
            }
        );
    }

    fn is_token(token: &str) -> bool {
        token.len() == 64
            && token
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }

    fn read_json(path: &Path) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    /// `port` と `token` に、エディタの表示の設定の既定値を足した設定ファイルの中身。
    fn with_editor_defaults(port: u16, token: &str) -> Value {
        json!({
            "port": port,
            "token": token,
            "editorFontFamily": "ui-monospace",
            "editorFontSize": 14,
            "lineWrapping": true,
            "chatPanelOpen": false,
            "chatPanelWidth": 360,
        })
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn new_token_is_64_lowercase_hex_and_differs() {
        let a = new_token().unwrap();
        let b = new_token().unwrap();
        assert!(is_token(&a), "{a}");
        assert_ne!(a, b);
    }

    #[test]
    fn missing_file_is_created_in_a_new_folder_with_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app").join(FILE_NAME);

        let loaded = Settings::load(&path).unwrap();

        assert!(loaded.save_error.is_none());
        assert_eq!(loaded.settings.port(), DEFAULT_PORT);
        assert!(is_token(loaded.settings.token()));
        assert_eq!(
            read_json(&path),
            with_editor_defaults(DEFAULT_PORT, loaded.settings.token())
        );
        assert_eq!(loaded.settings.editor(), EditorSettings::default());
    }

    #[test]
    fn valid_file_is_used_as_is_and_not_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let token = "0123456789abcdef".repeat(4);
        let original = format!(
            "{{\"token\":\"{token}\",\"port\":40001,\"editorFontFamily\":\"Menlo\",\"editorFontSize\":20,\"lineWrapping\":false,\"chatPanelOpen\":true,\"chatPanelWidth\":420}}"
        );
        fs::write(&path, &original).unwrap();

        let loaded = Settings::load(&path).unwrap();

        assert_eq!(loaded.settings.port(), 40001);
        assert_eq!(loaded.settings.token(), token);
        assert_eq!(
            loaded.settings.editor(),
            EditorSettings {
                editor_font_family: "Menlo",
                editor_font_size: 20,
                line_wrapping: false,
            }
        );
        assert_eq!(
            loaded.settings.chat_panel(),
            ChatPanelSettings {
                open: true,
                width: 420
            }
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }

    #[test]
    fn missing_editor_items_are_added_with_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let token = "ab".repeat(32);
        fs::write(&path, json!({"port": 40001, "token": token}).to_string()).unwrap();

        let loaded = Settings::load(&path).unwrap();

        assert_eq!(loaded.settings.editor(), EditorSettings::default());
        assert_eq!(read_json(&path), with_editor_defaults(40001, &token));
    }

    #[test]
    fn invalid_editor_items_are_replaced_one_by_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let token = "ab".repeat(32);
        let valid = json!({
            "editorFontFamily": "Hiragino Sans",
            "editorFontSize": 9,
            "lineWrapping": false,
            "chatPanelOpen": true,
            "chatPanelWidth": 640,
        });
        for (key, bad, default) in [
            ("editorFontFamily", json!("menlo"), json!("ui-monospace")),
            ("editorFontFamily", json!("Comic"), json!("ui-monospace")),
            ("editorFontFamily", json!(1), json!("ui-monospace")),
            ("editorFontSize", json!(8), json!(14)),
            ("editorFontSize", json!(37), json!(14)),
            ("editorFontSize", json!(14.5), json!(14)),
            ("editorFontSize", json!("14"), json!(14)),
            ("editorFontSize", json!(-1), json!(14)),
            ("lineWrapping", json!("no"), json!(true)),
            ("lineWrapping", json!(0), json!(true)),
            ("chatPanelOpen", json!("true"), json!(false)),
            ("chatPanelOpen", json!(1), json!(false)),
            ("chatPanelWidth", json!(279), json!(360)),
            ("chatPanelWidth", json!(641), json!(360)),
            ("chatPanelWidth", json!(400.5), json!(360)),
            ("chatPanelWidth", json!("400"), json!(360)),
        ] {
            let mut content = valid.clone();
            content["port"] = json!(40001);
            content["token"] = json!(token);
            content[key] = bad.clone();
            fs::write(&path, content.to_string()).unwrap();

            Settings::load(&path).unwrap();

            let mut expected = content.clone();
            expected[key] = default;
            assert_eq!(read_json(&path), expected, "{key}: {bad}");
        }
    }

    #[test]
    fn every_listed_font_family_and_the_size_bounds_are_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let token = "ab".repeat(32);
        for (family, size) in EDITOR_FONT_FAMILIES
            .into_iter()
            .zip([9, 36, 14, 9, 36, 20, 10])
        {
            let content = json!({
                "port": 40001,
                "token": token,
                "editorFontFamily": family,
                "editorFontSize": size,
                "lineWrapping": true,
                "chatPanelOpen": false,
                "chatPanelWidth": 280,
            });
            fs::write(&path, content.to_string()).unwrap();

            let loaded = Settings::load(&path).unwrap();

            assert_eq!(loaded.settings.editor().editor_font_family, family);
            assert_eq!(loaded.settings.editor().editor_font_size, size);
            assert_eq!(read_json(&path), content);
        }
    }

    #[test]
    fn parse_editor_font_size_accepts_trimmed_decimal_in_range() {
        assert_eq!(parse_editor_font_size("18"), Some(18));
        assert_eq!(parse_editor_font_size(" 9 "), Some(9));
        assert_eq!(parse_editor_font_size("36"), Some(36));
        for input in [
            "", " ", "8", "37", "40", "14.5", "1a", "+14", "-9", "0x10", "1 4",
        ] {
            assert_eq!(parse_editor_font_size(input), None, "{input:?}");
        }
    }

    #[test]
    fn chat_panel_record_is_read_with_width_clamped() {
        let read = |value: Value| ChatPanelSettings::from_value(&value);
        assert_eq!(
            read(json!({"open": true, "width": 420})),
            Some(ChatPanelSettings {
                open: true,
                width: 420
            })
        );
        assert_eq!(
            read(json!({"open": false, "width": 100})).unwrap().width,
            280
        );
        assert_eq!(
            read(json!({"open": false, "width": -5})).unwrap().width,
            280
        );
        assert_eq!(
            read(json!({"open": false, "width": 9000})).unwrap().width,
            640
        );
        assert_eq!(
            read(json!({"open": false, "width": 99999999}))
                .unwrap()
                .width,
            640
        );
        for bad in [
            json!(null),
            json!({}),
            json!({"open": "true", "width": 360}),
            json!({"open": true, "width": 360.5}),
            json!({"open": true, "width": "360"}),
            json!({"open": true}),
            json!({"width": 360}),
        ] {
            assert_eq!(read(bad.clone()), None, "{bad}");
        }
    }

    #[test]
    fn set_chat_panel_clamps_the_width() {
        let mut settings = Settings::new().unwrap();
        settings.set_chat_panel(ChatPanelSettings {
            open: true,
            width: 1000,
        });
        assert_eq!(
            settings.chat_panel(),
            ChatPanelSettings {
                open: true,
                width: 640
            }
        );
    }

    #[test]
    fn stepped_stops_at_the_bounds() {
        let at = |size| EditorSettings {
            editor_font_size: size,
            ..EditorSettings::default()
        };
        assert_eq!(at(14).stepped(1).editor_font_size, 15);
        assert_eq!(at(14).stepped(-1).editor_font_size, 13);
        assert_eq!(at(36).stepped(1).editor_font_size, 36);
        assert_eq!(at(9).stepped(-1).editor_font_size, 9);
        assert_eq!(at(10).stepped(-100).editor_font_size, 9);
    }

    #[test]
    fn invalid_items_are_replaced_and_unknown_items_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let token = "ab".repeat(32);
        for (content, port_ok, token_ok) in [
            (json!({"port": 80, "token": token}), false, true),
            (json!({"port": 70000, "token": token}), false, true),
            (json!({"port": "40001", "token": token}), false, true),
            (json!({"port": 40001.5, "token": token}), false, true),
            (json!({"token": token}), false, true),
            (json!({"port": 40001, "token": "x"}), true, false),
            (json!({"port": 40001, "token": "g".repeat(64)}), true, false),
            (
                json!({"port": 40001, "token": "ab".repeat(33)}),
                true,
                false,
            ),
            (json!({"port": 40001, "token": 1}), true, false),
            (json!({"port": 40001}), true, false),
        ] {
            let mut content = content;
            content["extra"] = json!({"a": [1]});
            fs::write(&path, content.to_string()).unwrap();

            let loaded = Settings::load(&path).unwrap();

            let settings = &loaded.settings;
            let port = if port_ok { 40001 } else { DEFAULT_PORT };
            assert_eq!(settings.port(), port, "{content}");
            assert!(is_token(settings.token()), "{content}");
            assert_eq!(settings.token() == token, token_ok, "{content}");
            let mut expected = with_editor_defaults(port, settings.token());
            expected["extra"] = json!({"a": [1]});
            assert_eq!(read_json(&path), expected, "{content}");
        }
    }

    #[test]
    fn missing_or_invalid_port_uses_the_given_default_port() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);

        let created = Settings::load_with_default_port(&path, 39218).unwrap();
        assert_eq!(created.settings.port(), 39218);
        assert_eq!(read_json(&path)["port"], 39218);

        let token = created.settings.token().to_owned();
        fs::write(&path, json!({"port": 80, "token": token}).to_string()).unwrap();
        let fixed = Settings::load_with_default_port(&path, 39218).unwrap();
        assert_eq!(fixed.settings.port(), 39218);
        assert_eq!(fixed.settings.token(), token);

        // 正しいポートはそのまま使う。
        fs::write(&path, json!({"port": 40001, "token": token}).to_string()).unwrap();
        let kept = Settings::load_with_default_port(&path, 39218).unwrap();
        assert_eq!(kept.settings.port(), 40001);
    }

    #[test]
    fn uppercase_token_is_lowercased() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let upper = "0123456789ABCDEF".repeat(4);
        fs::write(&path, json!({"port": 40001, "token": upper}).to_string()).unwrap();

        let loaded = Settings::load(&path).unwrap();

        assert_eq!(loaded.settings.token(), upper.to_ascii_lowercase());
        assert_eq!(read_json(&path)["token"], upper.to_ascii_lowercase());
    }

    #[test]
    fn unreadable_json_is_moved_to_broken_and_recreated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        for broken in ["{port:", "[1]", ""] {
            fs::write(&path, broken).unwrap();

            let loaded = Settings::load(&path).unwrap();

            assert!(loaded.save_error.is_none());
            assert_eq!(
                fs::read_to_string(dir.path().join(BROKEN_FILE_NAME)).unwrap(),
                broken
            );
            assert_eq!(loaded.settings.port(), DEFAULT_PORT);
            assert_eq!(
                read_json(&path),
                with_editor_defaults(DEFAULT_PORT, loaded.settings.token())
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn created_and_rewritten_files_are_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);

        Settings::load(&path).unwrap();
        assert_eq!(mode(&path), 0o600);

        fs::write(&path, r#"{"port": 80}"#).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        Settings::load(&path).unwrap();
        assert_eq!(mode(&path), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn unwritable_folder_keeps_values_in_memory_and_reports_the_error() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).unwrap();
        let path = locked.join(FILE_NAME);

        let loaded = Settings::load(&path);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();

        let loaded = loaded.unwrap();
        assert!(loaded.save_error.is_some());
        assert_eq!(loaded.settings.port(), DEFAULT_PORT);
        assert!(is_token(loaded.settings.token()));
        assert!(!path.exists());
        assert_eq!(fs::read_dir(&locked).unwrap().count(), 0);
    }

    #[test]
    fn save_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut settings = Settings::new().unwrap();
        settings.save(&path).unwrap();
        settings.set_port(40001);
        settings.save(&path).unwrap();

        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, [FILE_NAME]);
        assert_eq!(read_json(&path)["port"], 40001);
    }
}
