//! アプリのデータのフォルダと、以前のデータのフォルダからの引き継ぎ（`docs/spec/app.md` の「アプリのデータのフォルダ」）。
//!
//! 起動のとき、設定ファイル・ウィンドウの記録・最近使った項目の記録・控えを読む前に [`resolve`] で使うフォルダを決める。
//! 引き継ぐときは親のフォルダの一時のフォルダにすべて写してから名前を変え、以前のデータのフォルダは消さず書き換えない。

use crate::{build::BuildKind, i18n::tf};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// アプリの ID（`src-tauri/tauri.conf.json` の `identifier`）。アプリのデータのフォルダの名前にもなる。
pub const APP_IDENTIFIER: &str = "local.with-editor.desktop";

/// 前の版のアプリの ID。以前のデータのフォルダの名前。
pub const LEGACY_IDENTIFIER: &str = "local.with-editor.app";

/// 写している途中のフォルダの名前（アプリのデータのフォルダと同じ親に作る）。
const MIGRATING_DIR_NAME: &str = ".local.with-editor.desktop.migrating";

/// 使うと決めたアプリのデータのフォルダ。
#[derive(Debug)]
pub struct DataDir {
    /// この起動の間に読み書きするフォルダ。
    pub path: PathBuf,
    /// 以前のデータのフォルダから写せなかったときの理由。そのときの `path` は以前のデータのフォルダ。
    pub migration_error: Option<io::Error>,
}

/// アプリのデータのフォルダ `app_data` と同じ親にある、以前のデータのフォルダ。
pub fn legacy_dir(app_data: &Path) -> PathBuf {
    app_data.with_file_name(LEGACY_IDENTIFIER)
}

/// 接続情報の下に出す「以前のデータを引き継げません: {理由}」。
pub fn migration_error_message(error: &io::Error) -> String {
    tf("app.migrationError", &[("reason", error)])
}

/// 使うアプリのデータのフォルダを決める。
///
/// - `app_data` があればそれを使う（`legacy` は読まない）
/// - `app_data` がなく `legacy` もなければ `app_data` を使う（作るのはそれぞれのファイルを書くとき）
/// - `app_data` がなく `legacy` があれば、`legacy` の中身を権限ごと `app_data` に写して `app_data` を使う。
///   写せなければ一時のフォルダを消し、`legacy` を使って理由を返す
pub fn resolve(app_data: &Path, legacy: &Path) -> DataDir {
    let use_app_data = DataDir {
        path: app_data.to_owned(),
        migration_error: None,
    };
    if exists(app_data) || !is_dir(legacy) {
        return use_app_data;
    }
    match migrate(legacy, app_data) {
        Ok(()) => use_app_data,
        // 写している間にほかで作られたときは、それを使う。
        Err(_) if exists(app_data) => use_app_data,
        Err(e) => DataDir {
            path: legacy.to_owned(),
            migration_error: Some(e),
        },
    }
}

/// `build` のビルドが使うアプリのデータのフォルダを決める。
///
/// 配るビルドは [`resolve`] で以前のデータのフォルダ（`app_data` の隣の `local.with-editor.app`）から引き継ぐ。
/// 開発用のビルドは引き継がず、`app_data`（`local.with-editor.desktop.dev`）だけを使う。配るビルドのフォルダと
/// 以前のデータのフォルダは読まず、写さず、書き換えない（`docs/spec/app.md` の「開発用のビルドと配るビルドの分け方」）。
pub fn resolve_for(build: BuildKind, app_data: &Path) -> DataDir {
    if build.migrates_legacy_data() {
        resolve(app_data, &legacy_dir(app_data))
    } else {
        DataDir {
            path: app_data.to_owned(),
            migration_error: None,
        }
    }
}

/// 読めない（権限など）ときも「ある」とみなし、写して上書きしない。
fn exists(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(_) => true,
        Err(e) => e.kind() != io::ErrorKind::NotFound,
    }
}

fn is_dir(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_dir())
}

/// `legacy` を `app_data` の親の一時のフォルダに写し終えてから、`app_data` に名前を変える。
fn migrate(legacy: &Path, app_data: &Path) -> io::Result<()> {
    let temp = app_data.with_file_name(MIGRATING_DIR_NAME);
    // 前の起動が途中で終わって残した一時のフォルダは消してから始める。
    remove_if_exists(&temp)?;
    let result = copy_dir(legacy, &temp).and_then(|()| fs::rename(&temp, app_data));
    if result.is_err() {
        let _ = remove_if_exists(&temp);
    }
    result
}

fn remove_if_exists(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => {
            // 権限を戻せないフォルダ（0500 など）が中にあっても消せるようにする。
            make_writable(path);
            fs::remove_dir_all(path)
        }
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn make_writable(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    make_writable(&entry.path());
                }
            }
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// `from` のフォルダを中身ごと `to` に写す。ファイルとフォルダの権限は元と同じにし、シンボリックリンクはリンクのまま写す。
fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    let permissions = fs::metadata(from)?.permissions();
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let source = entry.path();
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_dir(&source, &target)?;
        } else if kind.is_symlink() {
            copy_symlink(&source, &target)?;
        } else {
            // fs::copy は権限も写す。
            fs::copy(&source, &target)?;
        }
    }
    // 中身を写し終えてから権限を当てる（0500 のフォルダにも写せるように）。
    fs::set_permissions(to, permissions)
}

#[cfg(unix)]
fn copy_symlink(from: &Path, to: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(from)?, to)
}

#[cfg(not(unix))]
fn copy_symlink(from: &Path, to: &Path) -> io::Result<()> {
    fs::copy(from, to).map(|_| ())
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn mode(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn write(path: &Path, text: &str, mode: u32) {
        fs::write(path, text).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    /// 以前のデータのフォルダに、設定・記録・控えを置く。
    fn legacy_with_data(root: &Path) -> PathBuf {
        let legacy = root.join(LEGACY_IDENTIFIER);
        fs::create_dir(&legacy).unwrap();
        write(&legacy.join("settings.json"), r#"{"token":"t"}"#, 0o600);
        write(&legacy.join("session.json"), r#"{"version":1}"#, 0o600);
        write(&legacy.join("recent.json"), r#"{"paths":["/a.md"]}"#, 0o600);
        let recovery = legacy.join("recovery");
        fs::create_dir(&recovery).unwrap();
        write(&recovery.join("abc.json"), "控え", 0o600);
        fs::set_permissions(&recovery, fs::Permissions::from_mode(0o700)).unwrap();
        legacy
    }

    fn snapshot(dir: &Path) -> Vec<(PathBuf, u32, Option<Vec<u8>>)> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_owned()];
        while let Some(current) = stack.pop() {
            out.push((
                current.strip_prefix(dir).unwrap().to_owned(),
                mode(&current),
                None,
            ));
            for entry in fs::read_dir(&current).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    out.push((
                        path.strip_prefix(dir).unwrap().to_owned(),
                        mode(&path),
                        Some(fs::read(&path).unwrap()),
                    ));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn app_identifier_matches_the_tauri_config() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/tauri.conf.json");
        let config: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(config["identifier"], APP_IDENTIFIER);
        assert!(!APP_IDENTIFIER.ends_with(".app"));
    }

    #[test]
    fn dev_build_neither_reads_nor_copies_the_release_and_legacy_dirs() {
        let root = tempfile::tempdir().unwrap();
        let legacy = legacy_with_data(root.path());
        let release = root.path().join(APP_IDENTIFIER);
        copy_dir(&legacy, &release).unwrap();
        let before = (snapshot(&legacy), snapshot(&release));
        let dev = root.path().join(BuildKind::Dev.identifier());

        let resolved = resolve_for(BuildKind::Dev, &dev);

        assert_eq!(resolved.path, dev);
        assert!(resolved.migration_error.is_none());
        // 開発用のビルドのフォルダは、ファイルを書くときに作る（ここでは作らない）。
        assert!(!dev.exists());
        assert_eq!((snapshot(&legacy), snapshot(&release)), before);
    }

    #[test]
    fn release_build_copies_the_legacy_dir() {
        let root = tempfile::tempdir().unwrap();
        let legacy = legacy_with_data(root.path());
        let app_data = root.path().join(APP_IDENTIFIER);

        let resolved = resolve_for(BuildKind::Release, &app_data);

        assert_eq!(resolved.path, app_data);
        assert_eq!(snapshot(&app_data), snapshot(&legacy));
    }

    #[test]
    fn legacy_dir_is_next_to_the_app_data_dir() {
        assert_eq!(
            legacy_dir(Path::new(
                "/x/Application Support/local.with-editor.desktop"
            )),
            Path::new("/x/Application Support/local.with-editor.app")
        );
    }

    #[test]
    fn copies_the_legacy_dir_with_the_same_contents_and_permissions() {
        let root = tempfile::tempdir().unwrap();
        let legacy = legacy_with_data(root.path());
        let before = snapshot(&legacy);
        let app_data = root.path().join(APP_IDENTIFIER);

        let resolved = resolve(&app_data, &legacy);

        assert!(resolved.migration_error.is_none());
        assert_eq!(resolved.path, app_data);
        assert_eq!(snapshot(&app_data), before);
        assert_eq!(mode(&app_data.join("settings.json")), 0o600);
        assert_eq!(mode(&app_data.join("recovery")), 0o700);
        assert_eq!(
            snapshot(&legacy),
            before,
            "以前のデータのフォルダは変わらない"
        );
        assert!(!root.path().join(MIGRATING_DIR_NAME).exists());
    }

    #[test]
    fn copies_symlinks_as_links() {
        let root = tempfile::tempdir().unwrap();
        let legacy = legacy_with_data(root.path());
        std::os::unix::fs::symlink("settings.json", legacy.join("link")).unwrap();
        let app_data = root.path().join(APP_IDENTIFIER);

        resolve(&app_data, &legacy);

        assert_eq!(
            fs::read_link(app_data.join("link")).unwrap(),
            Path::new("settings.json")
        );
    }

    #[test]
    fn uses_the_app_data_dir_without_reading_the_legacy_dir_when_it_exists() {
        let root = tempfile::tempdir().unwrap();
        let legacy = legacy_with_data(root.path());
        let before = snapshot(&legacy);
        let app_data = root.path().join(APP_IDENTIFIER);
        fs::create_dir(&app_data).unwrap();
        write(&app_data.join("settings.json"), r#"{"token":"n"}"#, 0o600);

        let resolved = resolve(&app_data, &legacy);

        assert!(resolved.migration_error.is_none());
        assert_eq!(resolved.path, app_data);
        assert_eq!(
            fs::read_to_string(app_data.join("settings.json")).unwrap(),
            r#"{"token":"n"}"#
        );
        assert!(!app_data.join("recovery").exists());
        assert_eq!(snapshot(&legacy), before);
    }

    #[test]
    fn uses_the_app_data_dir_without_creating_anything_when_neither_exists() {
        let root = tempfile::tempdir().unwrap();
        let app_data = root.path().join(APP_IDENTIFIER);
        let legacy = root.path().join(LEGACY_IDENTIFIER);

        let resolved = resolve(&app_data, &legacy);

        assert!(resolved.migration_error.is_none());
        assert_eq!(resolved.path, app_data);
        assert!(!app_data.exists());
        assert!(!legacy.exists());
    }

    #[test]
    fn a_legacy_file_that_is_not_a_dir_is_not_copied() {
        let root = tempfile::tempdir().unwrap();
        let app_data = root.path().join(APP_IDENTIFIER);
        let legacy = root.path().join(LEGACY_IDENTIFIER);
        fs::write(&legacy, "x").unwrap();

        let resolved = resolve(&app_data, &legacy);

        assert!(resolved.migration_error.is_none());
        assert_eq!(resolved.path, app_data);
        assert!(!app_data.exists());
    }

    #[test]
    fn uses_the_legacy_dir_and_leaves_nothing_when_the_parent_is_not_writable() {
        let root = tempfile::tempdir().unwrap();
        let parent = root.path().join("Application Support");
        fs::create_dir(&parent).unwrap();
        let legacy = legacy_with_data(&parent);
        let before = snapshot(&legacy);
        let app_data = parent.join(APP_IDENTIFIER);
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o500)).unwrap();

        let resolved = resolve(&app_data, &legacy);

        fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
        let error = resolved.migration_error.expect("写せない");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(resolved.path, legacy);
        assert!(!app_data.exists());
        assert!(!parent.join(MIGRATING_DIR_NAME).exists());
        assert_eq!(snapshot(&legacy), before);
        assert!(
            migration_error_message(&error).starts_with("以前のデータを引き継げません: "),
            "{}",
            migration_error_message(&error)
        );

        // 書き込めるようになった次の起動では引き継ぐ。
        let resolved = resolve(&app_data, &legacy);
        assert!(resolved.migration_error.is_none());
        assert_eq!(resolved.path, app_data);
        assert_eq!(snapshot(&app_data), before);
    }

    #[test]
    fn removes_the_partial_copy_when_a_legacy_file_cannot_be_read() {
        let root = tempfile::tempdir().unwrap();
        let legacy = legacy_with_data(root.path());
        fs::set_permissions(
            legacy.join("recent.json"),
            fs::Permissions::from_mode(0o000),
        )
        .unwrap();
        let app_data = root.path().join(APP_IDENTIFIER);

        let resolved = resolve(&app_data, &legacy);

        fs::set_permissions(
            legacy.join("recent.json"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        assert!(resolved.migration_error.is_some());
        assert_eq!(resolved.path, legacy);
        assert!(!app_data.exists());
        assert!(!root.path().join(MIGRATING_DIR_NAME).exists());
    }

    #[test]
    fn removes_a_temp_dir_left_by_an_earlier_launch() {
        let root = tempfile::tempdir().unwrap();
        let legacy = legacy_with_data(root.path());
        let temp = root.path().join(MIGRATING_DIR_NAME);
        fs::create_dir(&temp).unwrap();
        fs::write(temp.join("settings.json"), "途中").unwrap();
        let locked = temp.join("recovery");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).unwrap();
        let app_data = root.path().join(APP_IDENTIFIER);

        let resolved = resolve(&app_data, &legacy);

        assert!(resolved.migration_error.is_none());
        assert_eq!(snapshot(&app_data), snapshot(&legacy));
        assert!(!temp.exists());
    }
}
