//! 設定ファイル（ポートとトークン）（`docs/spec/app.md` の「設定」「設定ファイル」）。
//!
//! 場所は呼び出し元が決める（アプリは Tauri のアプリ用のデータの場所、テストは一時フォルダ）。
//! 知らない項目は消さずに残し、書くときは同じフォルダの一時ファイルから置き換えて権限を 0600 にする。

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde_json::{Map, Value};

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

/// 設定の値。知らない項目も持ち、書くときに残す。
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    port: u16,
    token: String,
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
        Ok(Self {
            port: DEFAULT_PORT,
            token: new_token()?,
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

    /// `path` の設定ファイルを読む。ない・正しくない項目がある・JSON として読めないときは直して書く。
    ///
    /// 書けなくても失敗にせず、[`Loaded::save_error`] に理由を入れて直した値を返す。
    /// 失敗にするのは、トークンを作る OS の乱数が使えないときだけ。
    pub fn load(path: &Path) -> io::Result<Loaded> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let settings = Self::new()?;
                let save_error = settings.save(path).err();
                return Ok(Loaded {
                    settings,
                    save_error,
                });
            }
            // 読めない（権限など）ときは、ファイルを残したままメモリの値で動く。
            Err(e) => {
                return Ok(Loaded {
                    settings: Self::new()?,
                    save_error: Some(e),
                });
            }
        };
        let Some(object) = parse_object(&bytes) else {
            let settings = Self::new()?;
            let save_error = fs::rename(path, broken_path(path))
                .and_then(|()| settings.save(path))
                .err();
            return Ok(Loaded {
                settings,
                save_error,
            });
        };
        let (settings, changed) = Self::from_object(object)?;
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
    fn from_object(mut extra: Map<String, Value>) -> io::Result<(Self, bool)> {
        let port = extra.remove(PORT_KEY);
        let token = extra.remove(TOKEN_KEY);
        let valid_port = port
            .as_ref()
            .and_then(Value::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .filter(|p| *p >= MIN_PORT);
        let valid_token = token.as_ref().and_then(Value::as_str).and_then(valid_token);
        let changed = valid_port.is_none()
            || valid_token.is_none()
            || token.as_ref().and_then(Value::as_str) != valid_token.as_deref();
        let settings = Self {
            port: valid_port.unwrap_or(DEFAULT_PORT),
            token: match valid_token {
                Some(token) => token,
                None => new_token()?,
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

    fn is_token(token: &str) -> bool {
        token.len() == 64
            && token
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }

    fn read_json(path: &Path) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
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
            json!({"port": DEFAULT_PORT, "token": loaded.settings.token()})
        );
    }

    #[test]
    fn valid_file_is_used_as_is_and_not_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let token = "0123456789abcdef".repeat(4);
        let original = format!("{{\"token\":\"{token}\",\"port\":40001}}");
        fs::write(&path, &original).unwrap();

        let loaded = Settings::load(&path).unwrap();

        assert_eq!(loaded.settings.port(), 40001);
        assert_eq!(loaded.settings.token(), token);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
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
            assert_eq!(
                read_json(&path),
                json!({"port": port, "token": settings.token(), "extra": {"a": [1]}}),
                "{content}"
            );
        }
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
                json!({"port": DEFAULT_PORT, "token": loaded.settings.token()})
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
