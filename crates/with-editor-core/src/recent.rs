//! 最近使った項目（`docs/spec/files.md` の「最近使った項目」）。
//!
//! 開いた・作った・パスが変わったファイルのパス（シンボリックリンクを解いた先）を新しい順に最大 [`LIMIT`] 件持つ、
//! アプリ全体で 1 つの一覧（[`RecentItems`]）。一覧はアプリが自分で持ち、アプリのデータのフォルダの [`FILE_NAME`]
//! （[`RecentRecord`]）に書く。macOS のシステムの最近使った項目（`NSDocumentController`）には登録しない
//! （`docs/adr/2026-11-29-recent-items-own-list.md`）。
//!
//! 一覧が変わったら（[`RecentItems::add`]・[`RecentItems::remove`]・[`RecentItems::clear`]）すぐに記録を書き、
//! [`RecentItems::with_listener`] で渡した関数で知らせる（メニューを出し直す）。書けないときは記録（ログ）に残すだけに
//! し、メモリの一覧はそのまま使う。メニューの項目の文言（[`RecentItems::entries`]）はタブの名前と同じ規則で決める
//! （[`crate::tabs::tab_names`]）。Tauri には依存しない。メニューを組み立てる・項目を選んで開くのは
//! `src-tauri/src/recent.rs`。

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

use serde::{Deserialize, Serialize};

/// アプリのデータのフォルダの中の、最近使った項目の記録のファイルの名前。
pub const FILE_NAME: &str = "recent.json";

/// 最近使った項目の記録の形式の版。
pub const VERSION: u64 = 1;

/// 一覧に持つ件数の上限。
pub const LIMIT: usize = 10;

/// 最近使った項目の記録（`recent.json`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentRecord {
    pub version: u64,
    /// 絶対パス（シンボリックリンクを解いた先）。新しい順。
    pub paths: Vec<String>,
}

/// 起動のときに読んだ記録。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    /// 記録がない。
    Missing,
    /// 読めた一覧（同じパスは最初のものだけ、先頭の [`LIMIT`] 件まで）。
    Paths(Vec<PathBuf>),
    /// JSON として読めない・`version` が [`VERSION`] でない・形が違う。理由を持つ。
    Broken(String),
}

/// 最近使った項目の記録のファイル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentFile {
    path: PathBuf,
}

impl RecentFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// アプリのデータのフォルダ `data_dir` の [`FILE_NAME`]。
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self::new(data_dir.join(FILE_NAME))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 記録を読む。
    pub fn read(&self) -> Read {
        match fs::read(&self.path) {
            Ok(bytes) => parse(&bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Read::Missing,
            Err(e) => Read::Broken(format!("読めない: {e}")),
        }
    }

    /// 一覧 `paths` を記録に書く。フォルダがなければ作り、同じフォルダの一時ファイル（権限 0600）に書いてから置き換える。
    pub fn write(&self, paths: &[PathBuf]) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let record = RecentRecord {
            version: VERSION,
            paths: paths
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
        };
        let mut bytes = serde_json::to_vec_pretty(&record).map_err(io::Error::other)?;
        bytes.push(b'\n');
        let mut temp_name = std::ffi::OsString::from(".");
        temp_name.push(self.path.file_name().unwrap_or_default());
        temp_name.push(".tmp");
        let temp = self.path.with_file_name(temp_name);
        let written = (|| {
            let mut options = fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temp)?;
            // 前の一時ファイルが残っていたときも 0600 にする。
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
            }
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, &self.path)
        })();
        if written.is_err() {
            let _ = fs::remove_file(&temp);
        }
        written
    }
}

/// 記録の中身を読む。同じパスは最初のものだけを残し、先頭の [`LIMIT`] 件だけを使う。
pub fn parse(bytes: &[u8]) -> Read {
    let value: serde_json::Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(e) => return Read::Broken(format!("JSON として読めない: {e}")),
    };
    // 形より先に版を見る（版が違えば、形が違っても「版が違う」と記録に残す）。
    match value.get("version").and_then(serde_json::Value::as_u64) {
        Some(VERSION) => {}
        other => return Read::Broken(format!("version が {VERSION} でない: {other:?}")),
    }
    let record: RecentRecord = match serde_json::from_value(value) {
        Ok(record) => record,
        Err(e) => return Read::Broken(format!("最近使った項目の記録の形でない: {e}")),
    };
    let mut paths: Vec<PathBuf> = Vec::new();
    for path in record.paths.into_iter().map(PathBuf::from) {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths.truncate(LIMIT);
    Read::Paths(paths)
}

/// 一覧が変わったことを知らせる関数。変わったあとの一覧（新しい順）を渡す。
pub type ChangeListener = Arc<dyn Fn(&[PathBuf]) + Send + Sync>;

/// メニューの 1 つの項目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// 開くパス。
    pub path: PathBuf,
    /// メニューに出す文言（ファイル名。同じファイル名がほかにあれば ` — {親フォルダ}` を足したもの）。
    pub label: String,
}

/// 最近使った項目の一覧。複製しても同じ一覧を指す。
#[derive(Clone, Default)]
pub struct RecentItems {
    paths: Arc<Mutex<Vec<PathBuf>>>,
    file: Option<RecentFile>,
    listener: Option<ChangeListener>,
}

impl std::fmt::Debug for RecentItems {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecentItems")
            .field("paths", &*self.lock())
            .field("file", &self.file)
            .finish_non_exhaustive()
    }
}

impl RecentItems {
    /// 記録を書かない、空の一覧。
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// 起動のとき: 記録 `file` を読んで一覧を作る。記録がなければ空の一覧、読めない記録も空の一覧にして記録（ログ）に
    /// 残す（次に一覧が変わったときに正しい形で書き直す）。
    pub fn load(file: RecentFile) -> Self {
        let paths = match file.read() {
            Read::Missing => Vec::new(),
            Read::Paths(paths) => paths,
            Read::Broken(reason) => {
                eprintln!(
                    "読めない最近使った項目の記録 {} を空の一覧にする（{reason}）",
                    file.path().display()
                );
                Vec::new()
            }
        };
        Self {
            paths: Arc::new(Mutex::new(paths)),
            file: Some(file),
            listener: None,
        }
    }

    /// 一覧が変わるたびに `listener` で知らせる。
    pub fn with_listener(mut self, listener: ChangeListener) -> Self {
        self.listener = Some(listener);
        self
    }

    fn lock(&self) -> MutexGuard<'_, Vec<PathBuf>> {
        self.paths.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 今の一覧（新しい順）。
    pub fn paths(&self) -> Vec<PathBuf> {
        self.lock().clone()
    }

    /// 一覧が空か。
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// メニューの項目（新しい順）。文言は [`crate::tabs::tab_names`] と同じ規則で決める。
    pub fn entries(&self) -> Vec<Entry> {
        entries(&self.paths())
    }

    /// `path`（シンボリックリンクは解いた先）を一覧の先頭に足す。すでにあれば先頭へ動かし、[`LIMIT`] 件より後ろは捨てる。
    pub fn add(&self, path: impl AsRef<Path>) {
        let path = crate::document::resolve(path.as_ref());
        self.change(|paths| {
            paths.retain(|p| *p != path);
            paths.insert(0, path);
            paths.truncate(LIMIT);
            true
        });
    }

    /// `path` を一覧から消す（選んだ項目を開けなかったとき）。一覧になければ何もしない。
    pub fn remove(&self, path: impl AsRef<Path>) {
        let path = path.as_ref();
        let resolved = crate::document::resolve(path);
        self.change(|paths| {
            let before = paths.len();
            paths.retain(|p| p != path && *p != resolved);
            paths.len() != before
        });
    }

    /// 一覧の `old` の項目を、同じ位置のまま `new` に置き換える（アプリの外での名前の変更・移動を追いかけたとき。
    /// `docs/spec/files.md` の「足す時点」）。`old` が一覧になければ何もしない。`new` がすでに一覧にあれば `old` の項目を
    /// 消す（`new` は動かさない）。どちらもシンボリックリンクを解いたパスで比べる。
    pub fn replace(&self, old: impl AsRef<Path>, new: impl AsRef<Path>) {
        let old = old.as_ref().to_owned();
        let new = crate::document::resolve(new.as_ref());
        self.change(|paths| {
            let Some(at) = paths.iter().position(|p| *p == old) else {
                return false;
            };
            if paths.contains(&new) {
                paths.remove(at);
            } else {
                paths[at] = new;
            }
            true
        });
    }

    /// 一覧を空にする（「メニューを消去」）。
    pub fn clear(&self) {
        self.change(|paths| {
            paths.clear();
            true
        });
    }

    /// 一覧を `update` で変え、変わったら（`update` が `true` を返したら）記録を書いて知らせる。書くのはロックの中で
    /// 行い（書く順を一覧の変わった順にする）、知らせるのはロックを外してから行う。
    fn change(&self, update: impl FnOnce(&mut Vec<PathBuf>) -> bool) {
        let snapshot = {
            let mut paths = self.lock();
            if !update(&mut paths) {
                return;
            }
            if let Some(file) = &self.file
                && let Err(e) = file.write(&paths)
            {
                eprintln!(
                    "最近使った項目の記録 {} を書けない: {e}",
                    file.path().display()
                );
            }
            paths.clone()
        };
        if let Some(listener) = &self.listener {
            listener(&snapshot);
        }
    }
}

/// 一覧 `paths` のメニューの項目。
pub fn entries(paths: &[PathBuf]) -> Vec<Entry> {
    let borrowed: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    paths
        .iter()
        .zip(crate::tabs::tab_names(&borrowed))
        .map(|(path, label)| Entry {
            path: path.clone(),
            label,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn record(dir: &Path) -> RecentFile {
        RecentFile::in_data_dir(dir)
    }

    fn written(file: &RecentFile) -> serde_json::Value {
        serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap()
    }

    #[test]
    fn 開いた順の逆に並び_同じパスは先頭に動く() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.md");
        let b = dir.path().join("b.md");
        fs::write(&a, "").unwrap();
        fs::write(&b, "").unwrap();
        let recent = RecentItems::load(record(&dir.path().join("data")));
        recent.add(&a);
        recent.add(&b);
        let a = crate::document::resolve(&a);
        let b = crate::document::resolve(&b);
        assert_eq!(recent.paths(), [b.clone(), a.clone()]);
        recent.add(&a);
        assert_eq!(recent.paths(), [a.clone(), b.clone()]);
        let file = record(&dir.path().join("data"));
        assert_eq!(
            written(&file),
            serde_json::json!({
                "version": 1,
                "paths": [a.to_string_lossy(), b.to_string_lossy()]
            })
        );
    }

    #[test]
    fn 置き換えは同じ位置のまま_新しいパスがあれば元を消し_元がなければ何もしない() {
        let dir = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(dir.path()).unwrap();
        let [a, c, d, e] = ["a.md", "c.md", "d.md", "e.md"].map(|name| base.join(name));
        for path in [&a, &c, &d, &e] {
            fs::write(path, "").unwrap();
        }
        let file = record(&base.join("data"));
        let recent = RecentItems::load(file.clone());
        recent.add(&c);
        recent.add(&a);

        recent.replace(&c, &d);
        assert_eq!(recent.paths(), [a.clone(), d.clone()]);
        assert_eq!(
            written(&file)["paths"],
            serde_json::json!([a.to_string_lossy(), d.to_string_lossy()])
        );

        recent.replace(&d, &a);
        assert_eq!(recent.paths(), std::slice::from_ref(&a));

        recent.replace(&e, &c);
        assert_eq!(recent.paths(), [a]);
    }

    #[test]
    fn 十件より後ろは捨てる() {
        let dir = tempfile::tempdir().unwrap();
        let recent = RecentItems::load(record(dir.path()));
        let paths: Vec<PathBuf> = (1..=12)
            .map(|n| {
                let path = dir.path().join(format!("f{n:02}.md"));
                fs::write(&path, "").unwrap();
                crate::document::resolve(&path)
            })
            .collect();
        for path in &paths {
            recent.add(path);
        }
        let expected: Vec<PathBuf> = paths.iter().rev().take(10).cloned().collect();
        assert_eq!(recent.paths(), expected);
        assert_eq!(
            RecentFile::in_data_dir(dir.path()).read(),
            Read::Paths(expected)
        );
    }

    #[test]
    fn シンボリックリンクは解いた先で記録し重ねない() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("real")).unwrap();
        let target = dir.path().join("real/t.md");
        fs::write(&target, "").unwrap();
        let link = dir.path().join("l.md");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let recent = RecentItems::in_memory();
        recent.add(&link);
        recent.add(&target);
        assert_eq!(recent.paths(), [crate::document::resolve(&target)]);
        assert_eq!(recent.entries()[0].label, "t.md");
    }

    #[test]
    fn 同じ名前には親フォルダを足し_それも同じなら上のフォルダも足す() {
        let paths = [
            PathBuf::from("/w/y/a.md"),
            PathBuf::from("/w/x/a.md"),
            PathBuf::from("/w/b.md"),
        ];
        let labels: Vec<String> = entries(&paths).into_iter().map(|e| e.label).collect();
        assert_eq!(labels, ["a.md — y", "a.md — x", "b.md"]);
        let paths = [
            PathBuf::from("/w/q/notes/a.md"),
            PathBuf::from("/w/p/notes/a.md"),
        ];
        let labels: Vec<String> = entries(&paths).into_iter().map(|e| e.label).collect();
        assert_eq!(labels, ["a.md — q/notes", "a.md — p/notes"]);
    }

    #[test]
    fn 消すと一覧と記録から消え_消去で空になる() {
        let dir = tempfile::tempdir().unwrap();
        let recent = RecentItems::load(record(dir.path()));
        let a = dir.path().join("gone/a.md");
        let b = dir.path().join("gone/b.md");
        recent.add(&a);
        recent.add(&b);
        recent.remove(&a);
        assert_eq!(recent.paths(), [crate::document::resolve(&b)]);
        assert_eq!(
            RecentFile::in_data_dir(dir.path()).read(),
            Read::Paths(vec![crate::document::resolve(&b)])
        );
        recent.clear();
        assert!(recent.is_empty());
        assert_eq!(
            written(&RecentFile::in_data_dir(dir.path())),
            serde_json::json!({"version": 1, "paths": []})
        );
    }

    #[test]
    fn 変わったときだけ知らせる() {
        let count = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&count);
        let recent = RecentItems::in_memory().with_listener(Arc::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
        }));
        recent.add("/nowhere/a.md");
        recent.remove("/nowhere/b.md");
        assert_eq!(count.load(Ordering::SeqCst), 1);
        recent.remove("/nowhere/a.md");
        recent.clear();
        assert_eq!(count.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn 読めない記録は空の一覧にして次に書くとき正しい形と_0600_で書き直す() {
        use std::os::unix::fs::PermissionsExt;
        for broken in [
            "{x",
            r#"{"version": 2, "paths": []}"#,
            r#"{"version": 1, "paths": [1]}"#,
            r#"{"version": 1}"#,
            r#"{"version": 1, "paths": "a"}"#,
        ] {
            let dir = tempfile::tempdir().unwrap();
            let file = record(dir.path());
            fs::write(file.path(), broken).unwrap();
            fs::set_permissions(file.path(), fs::Permissions::from_mode(0o644)).unwrap();
            assert!(matches!(file.read(), Read::Broken(_)), "{broken}");
            let recent = RecentItems::load(file.clone());
            assert!(recent.is_empty(), "{broken}");
            let a = dir.path().join("a.md");
            fs::write(&a, "").unwrap();
            recent.add(&a);
            assert_eq!(
                written(&file),
                serde_json::json!({
                    "version": 1,
                    "paths": [crate::document::resolve(&a).to_string_lossy()]
                })
            );
            let mode = fs::metadata(file.path()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn 読んだ記録の重なりは最初だけ残し十件までにする() {
        let paths: Vec<String> = (0..12).map(|n| format!("/x/{n}.md")).collect();
        let mut with_duplicate = vec!["/x/0.md".to_owned()];
        with_duplicate.extend(paths);
        let bytes = serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "paths": with_duplicate
        }))
        .unwrap();
        let expected: Vec<PathBuf> = (0..10)
            .map(|n| PathBuf::from(format!("/x/{n}.md")))
            .collect();
        assert_eq!(parse(&bytes), Read::Paths(expected));
        assert_eq!(
            RecentFile::new("/nowhere/recent.json").read(),
            Read::Missing
        );
    }

    #[test]
    fn 書けないときもメモリの一覧は変わる() {
        let dir = tempfile::tempdir().unwrap();
        // データのフォルダの場所にファイルがあり、フォルダを作れない。
        let blocked = dir.path().join("data");
        fs::write(&blocked, "").unwrap();
        let recent = RecentItems::load(RecentFile::in_data_dir(&blocked));
        recent.add("/nowhere/a.md");
        recent.add("/nowhere/b.md");
        assert_eq!(
            recent.paths(),
            [
                PathBuf::from("/nowhere/b.md"),
                PathBuf::from("/nowhere/a.md")
            ]
        );
    }
}
