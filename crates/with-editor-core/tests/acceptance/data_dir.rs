//! 受け入れテスト: `docs/spec/app.md` の「アプリのデータのフォルダ」（アプリの ID と、以前のデータのフォルダからの
//! 引き継ぎ。APP-123〜APP-126）。
//!
//! `~/Library/Application Support/` はテストごとの一時フォルダ（[`Home::parent`]）に読み替える。「起動する」は、
//! 設定ファイル・ウィンドウの記録・最近使った項目の記録・控えを読む前に `data_dir::resolve` で使うフォルダを決め、
//! そのフォルダの `settings.json` で MCP サーバ（`McpServerController`）を始め、引き継げなかったときは
//! `report_migration_error` で接続情報に理由を載せること（`src-tauri` の起動の手順と同じ）に読み替える。
//! 接続情報の下に出す文は接続情報の `migration_error` で確かめ、画面に出ることは `e2e/app.spec.ts` で確かめる。
//! 復元のダイアログは本体が作る値（`recovery::prompt`）で確かめる（`recovery.rs` と同じ読み替え）。
//!
//! 待ち受けは空いているポート（`free_port`）にする（既定のポート 39217 では待ち受けない）。

use std::{
    collections::BTreeMap,
    fs,
    net::SocketAddr,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};
use with_editor_core::{
    data_dir::{self, APP_IDENTIFIER, LEGACY_IDENTIFIER},
    document::Registry,
    recent::{RecentFile, RecentItems},
    recovery::{self, Backup, BackupLineEnding, RecoveryDir},
    server::{ConnectionInfo, McpServerController, ServerStatus},
    settings::{FILE_NAME, Settings},
};

use crate::support::{borrow, free_port, initialize};

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

const TOKEN_T: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const TOKEN_N: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const TOKEN_O: &str = "2222222222222222222222222222222222222222222222222222222222222222";

const MIGRATION_ERROR_PREFIX: &str = "以前のデータを引き継げません: ";

/// テストごとのホームの `~/Library/Application Support/` に当たるフォルダ。
struct Home {
    _tmp: tempfile::TempDir,
    parent: PathBuf,
}

impl Home {
    fn new() -> anyhow::Result<Self> {
        let tmp = tempfile::tempdir()?;
        let parent = fs::canonicalize(tmp.path())?.join("Application Support");
        fs::create_dir_all(&parent)?;
        Ok(Self { _tmp: tmp, parent })
    }

    /// アプリのデータのフォルダ（`local.with-editor.desktop`）。
    fn app_data(&self) -> PathBuf {
        self.parent.join(APP_IDENTIFIER)
    }

    /// 以前のデータのフォルダ（`local.with-editor.app`）。
    fn legacy(&self) -> PathBuf {
        data_dir::legacy_dir(&self.app_data())
    }

    /// 文書を置くフォルダ（アプリのデータのフォルダの外）。
    fn files(&self) -> PathBuf {
        let files = self.parent.parent().expect("親がある").join("files");
        fs::create_dir_all(&files).expect("フォルダを作れる");
        files
    }

    /// 親のフォルダにあるものの名前。
    fn parent_entries(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.parent)
            .expect("親のフォルダを読める")
            .map(|e| {
                e.expect("読める")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    fn set_parent_writable(&self, writable: bool) {
        let mode = if writable { 0o755 } else { 0o555 };
        fs::set_permissions(&self.parent, fs::Permissions::from_mode(mode))
            .expect("権限を変えられる");
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        // 一時フォルダを消せるように戻す。
        let _ = fs::set_permissions(&self.parent, fs::Permissions::from_mode(0o755));
    }
}

/// 起動した 1 回のアプリ。
struct App {
    /// この起動で使うと決まったフォルダ。
    data: PathBuf,
    controller: McpServerController,
}

impl App {
    async fn launch(home: &Home) -> anyhow::Result<Self> {
        let resolved = data_dir::resolve(&home.app_data(), &home.legacy());
        let controller =
            McpServerController::start(Registry::new(), resolved.path.join(FILE_NAME)).await?;
        if let Some(error) = &resolved.migration_error {
            controller.report_migration_error(error).await;
        }
        Ok(Self {
            data: resolved.path,
            controller,
        })
    }

    fn info(&self) -> ConnectionInfo {
        self.controller.info()
    }

    /// 起動のときの復元のダイアログ（読める控えがなければ `None`）。
    fn recovery_prompt(&self) -> Option<recovery::RecoveryPrompt> {
        let backups = RecoveryDir::in_data_dir(&self.data).scan();
        (!backups.is_empty()).then(|| recovery::prompt(&backups))
    }

    /// 起動のときの最近使った項目の名前。
    fn recent_labels(&self) -> Vec<String> {
        RecentItems::load(RecentFile::in_data_dir(&self.data))
            .entries()
            .into_iter()
            .map(|entry| entry.label)
            .collect()
    }

    async fn quit(self) {
        self.controller.shutdown().await;
    }
}

/// フォルダの中身: 相対パスごとの（権限, 中身。フォルダは `None`）。
type Snapshot = BTreeMap<PathBuf, (u32, Option<Vec<u8>>)>;

fn snapshot(root: &Path) -> Snapshot {
    fn walk(root: &Path, dir: &Path, out: &mut Snapshot) {
        for entry in fs::read_dir(dir).expect("フォルダを読める") {
            let path = entry.expect("読める").path();
            let meta = fs::symlink_metadata(&path).expect("読める");
            let mode = meta.permissions().mode() & 0o7777;
            let rel = path.strip_prefix(root).expect("中にある").to_owned();
            if meta.is_dir() {
                out.insert(rel, (mode, None));
                walk(root, &path, out);
            } else {
                out.insert(rel, (mode, Some(fs::read(&path).expect("読める"))));
            }
        }
    }
    let mut out = Snapshot::new();
    let mode = fs::metadata(root).expect("ある").permissions().mode() & 0o7777;
    out.insert(PathBuf::new(), (mode, None));
    walk(root, root, &mut out);
    out
}

fn write_mode(path: &Path, content: &[u8], mode: u32) -> anyhow::Result<()> {
    fs::write(path, content)?;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

fn settings_json(port: u16, token: &str) -> String {
    json!({
        "port": port,
        "token": token,
        "editorFontFamily": "ui-monospace",
        "editorFontSize": 14,
        "lineWrapping": true,
        "chatPanelOpen": false,
        "chatPanelWidth": 360,
    })
    .to_string()
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).expect("ファイルがある")).expect("JSON")
}

fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).expect("ある").permissions().mode() & 0o777
}

/// `port` に `token` で MCP の初期化を送り、HTTP の状態を返す。つながらなければ `None`。
async fn initialize_status(port: u16, token: &str) -> Option<u16> {
    let headers = vec![
        ("Host".to_owned(), format!("127.0.0.1:{port}")),
        ("Authorization".to_owned(), format!("Bearer {token}")),
    ];
    initialize(addr(port), &borrow(&headers), "a")
        .await
        .ok()
        .map(|response| response.status)
}

/// APP-123 の前の版のデータ: トークン `token` の `settings.json`（0600）・`session.json`・`recent.json`（`a.md` を
/// 含む）・`recovery/`（0700）とその中の `a.md` の控え（0600）。
fn write_legacy_data(home: &Home, port: u16, token: &str) -> anyhow::Result<PathBuf> {
    let a = home.files().join("a.md");
    fs::write(&a, "a\n")?;
    let a_str = a.to_str().expect("UTF-8").to_owned();

    let legacy = home.legacy();
    fs::create_dir_all(&legacy)?;
    fs::set_permissions(&legacy, fs::Permissions::from_mode(0o700))?;
    write_mode(
        &legacy.join(FILE_NAME),
        settings_json(port, token).as_bytes(),
        0o600,
    )?;
    write_mode(
        &legacy.join("session.json"),
        json!({"version": 1, "windows": [{"path": a_str}]})
            .to_string()
            .as_bytes(),
        0o600,
    )?;
    write_mode(
        &legacy.join("recent.json"),
        json!({"version": 1, "paths": [a_str]})
            .to_string()
            .as_bytes(),
        0o600,
    )?;

    let recovery_dir = RecoveryDir::new(legacy.join(recovery::DIR_NAME));
    recovery_dir.write(&Backup {
        version: recovery::VERSION,
        path: a_str.clone(),
        content: "a\nunsaved\n".to_owned(),
        last_written: "a\n".to_owned(),
        line_ending: BackupLineEnding::Lf,
        bom: false,
        encoding: Some("UTF-8".to_owned()),
        updated_at: "2026-11-29T10:00:00+09:00".to_owned(),
    })?;
    fs::set_permissions(recovery_dir.path(), fs::Permissions::from_mode(0o700))?;
    let backup_file = recovery_dir.file_for(&a).expect("UTF-8 のパス");
    fs::set_permissions(&backup_file, fs::Permissions::from_mode(0o600))?;
    Ok(a)
}

/// APP-123 の起動のあとの確かめ（APP-126 の起動し直しでも使う）。`legacy_before` は起動の前の以前のデータのフォルダ。
async fn assert_migrated(home: &Home, app: &App, token: &str, legacy_before: &Snapshot) {
    assert_eq!(app.data, home.app_data(), "アプリのデータのフォルダを使う");
    // 同じ名前・同じ中身・同じ権限のファイルとフォルダができる。
    let migrated = snapshot(&home.app_data());
    assert_eq!(
        migrated.keys().collect::<Vec<_>>(),
        legacy_before.keys().collect::<Vec<_>>(),
        "同じ名前のファイルとフォルダ"
    );
    for (rel, (mode, content)) in legacy_before {
        if rel.as_os_str().is_empty() {
            continue; // フォルダそのものの権限は条件にない。
        }
        let (got_mode, got_content) = &migrated[rel];
        assert_eq!(got_mode, mode, "{}: 同じ権限", rel.display());
        assert_eq!(got_content, content, "{}: 同じ中身", rel.display());
    }
    assert_eq!(mode_of(&home.app_data().join(FILE_NAME)), 0o600);
    assert_eq!(mode_of(&home.app_data().join(recovery::DIR_NAME)), 0o700);

    // 接続情報のトークンが T で出て、T で MCP の初期化が成功する。
    let info = app.info();
    assert_eq!(info.token, token);
    assert_eq!(
        initialize_status(info.port, token).await,
        Some(200),
        "{:?}",
        info.status
    );
    // 接続情報の下に「以前のデータを引き継げません」は出ない。
    assert_eq!(info.migration_error, None);

    // 復元のダイアログに a.md が出る。
    let prompt = app.recovery_prompt().expect("復元のダイアログが出る");
    assert!(prompt.body.contains("a.md"), "{}", prompt.body);

    // 以前のデータのフォルダとその中身は起動の前と同じ。
    assert_eq!(
        &snapshot(&home.legacy()),
        legacy_before,
        "以前のデータのフォルダは変わらない"
    );
}

#[tokio::test]
async fn app_123_legacy_data_is_copied_with_the_same_contents_and_permissions() -> anyhow::Result<()>
{
    let home = Home::new()?;
    let port = free_port();
    write_legacy_data(&home, port, TOKEN_T)?;
    let legacy_before = snapshot(&home.legacy());
    assert!(!home.app_data().exists());

    let app = App::launch(&home).await?;

    assert_migrated(&home, &app, TOKEN_T, &legacy_before).await;
    assert_eq!(
        app.recent_labels(),
        vec!["a.md".to_owned()],
        "最近使った項目も引き継ぐ"
    );
    assert_eq!(
        home.parent_entries(),
        vec![LEGACY_IDENTIFIER.to_owned(), APP_IDENTIFIER.to_owned()],
        "一時のフォルダは残らない"
    );
    app.quit().await;
    Ok(())
}

#[tokio::test]
async fn app_124_first_launch_creates_0600_settings_only_in_the_app_data_folder()
-> anyhow::Result<()> {
    let home = Home::new()?;

    let resolved = data_dir::resolve(&home.app_data(), &home.legacy());
    assert_eq!(resolved.path, home.app_data());
    assert!(resolved.migration_error.is_none());
    // 既定のポート 39217 では待ち受けないため、MCP サーバの代わりに設定ファイルの読み込みと接続情報で確かめる
    // （app.rs の APP-001 と同じ読み替え）。
    let path = resolved.path.join(FILE_NAME);
    let loaded = Settings::load(&path)?;
    assert!(loaded.save_error.is_none());
    let info = ConnectionInfo::new(
        loaded.settings.port(),
        loaded.settings.token(),
        ServerStatus::Listening {
            port: loaded.settings.port(),
        },
        None,
    );

    assert_eq!(path, home.app_data().join("settings.json"));
    assert_eq!(mode_of(&path), 0o600);
    assert_eq!(read_json(&path)["token"], info.token);
    assert_eq!(info.migration_error, None);
    assert!(
        !home.legacy().exists(),
        "以前のデータのフォルダは作られない"
    );
    Ok(())
}

#[tokio::test]
async fn app_125_existing_app_data_is_used_and_legacy_token_is_rejected() -> anyhow::Result<()> {
    let home = Home::new()?;
    let port = free_port();
    fs::create_dir_all(home.app_data())?;
    write_mode(
        &home.app_data().join(FILE_NAME),
        settings_json(port, TOKEN_N).as_bytes(),
        0o600,
    )?;
    fs::create_dir_all(home.legacy())?;
    write_mode(
        &home.legacy().join(FILE_NAME),
        settings_json(free_port(), TOKEN_O).as_bytes(),
        0o600,
    )?;
    let legacy_before = snapshot(&home.legacy());

    let app = App::launch(&home).await?;

    let info = app.info();
    assert_eq!(info.token, TOKEN_N);
    assert_eq!(info.port, port);
    assert_eq!(initialize_status(port, TOKEN_O).await, Some(401));
    assert_eq!(initialize_status(port, TOKEN_N).await, Some(200));
    assert_eq!(info.migration_error, None);
    assert_eq!(
        snapshot(&home.legacy()),
        legacy_before,
        "以前のデータのフォルダは変わらない"
    );
    app.quit().await;
    Ok(())
}

#[tokio::test]
async fn app_126_unwritable_parent_uses_legacy_data_reports_and_migrates_later()
-> anyhow::Result<()> {
    let home = Home::new()?;
    let port = free_port();
    write_legacy_data(&home, port, TOKEN_T)?;
    let legacy_settings = home.legacy().join(FILE_NAME);
    let settings_before = fs::read(&legacy_settings)?;
    home.set_parent_writable(false);

    let app = App::launch(&home).await?;

    // アプリは起動して、接続情報のトークンが T で出る。
    let info = app.info();
    assert_eq!(info.token, TOKEN_T);
    assert!(
        matches!(info.status, ServerStatus::Listening { .. }),
        "{:?}",
        info.status
    );
    // 接続情報の下に「以前のデータを引き継げません: {理由}」が出る。
    let message = info
        .migration_error
        .clone()
        .expect("引き継げない理由が出る");
    let reason = message
        .strip_prefix(MIGRATION_ERROR_PREFIX)
        .unwrap_or_else(|| panic!("「以前のデータを引き継げません: {{理由}}」の形: {message}"));
    assert!(!reason.trim().is_empty(), "理由がある: {message}");
    // アプリのデータのフォルダと一時のフォルダは残らず、以前のデータのフォルダの settings.json は起動の前と同じ。
    assert!(!home.app_data().exists());
    assert_eq!(home.parent_entries(), vec![LEGACY_IDENTIFIER.to_owned()]);
    assert_eq!(fs::read(&legacy_settings)?, settings_before);

    // 「トークンを作り直す」で作り直すと、以前のデータのフォルダの settings.json のトークンが新しいトークンになる。
    let new_token = app.controller.regenerate_token().await?;
    assert_ne!(new_token, TOKEN_T);
    assert_eq!(app.info().token, new_token);
    assert_eq!(read_json(&legacy_settings)["token"], new_token.as_str());
    assert!(!home.app_data().exists());
    app.quit().await;

    // 親のフォルダに書き込めるようにして起動し直すと、アプリのデータのフォルダに引き継がれる（APP-123 と同じ）。
    home.set_parent_writable(true);
    let legacy_before = snapshot(&home.legacy());

    let relaunched = App::launch(&home).await?;

    assert_migrated(&home, &relaunched, &new_token, &legacy_before).await;
    relaunched.quit().await;
    Ok(())
}
