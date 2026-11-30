//! フォルダのウィンドウのサイドバー（`docs/spec/folders.md`）のうち、OS の画面に依らない部分: 開くフォルダを
//! 決めること、フォルダの中身を読んで並べること、題名、見えている開いたフォルダの監視。
//!
//! 監視は見えている開いたフォルダだけを、それぞれ中のフォルダを含めずに行う。macOS は kqueue（[`kqueue`]）、
//! ほかは `notify`（Linux は inotify）（`docs/adr/2026-11-29-folder-sidebar-watch-kqueue-on-macos.md`）。
//! 開いたフォルダそのものがなくなった・戻ってきたことは、その親のフォルダを（中のフォルダを含めずに）監視して知る。
//!
//! エージェントには見せない（MCP のツールにフォルダの一覧を読むものはない。`docs/adr/2026-11-30-distribute-to-others-unsigned.md`）。
//! Tauri には依存しない。フォルダを選ぶ画面・ダイアログ・イベントは `src-tauri/src/folders.rs`。

use crate::i18n::{t, tf};
use std::{
    cmp::Ordering,
    collections::{BTreeSet, HashMap},
    fmt, fs, io,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, mpsc},
    time::Duration,
};

use notify::{Event, RecursiveMode, Watcher};
use serde::Serialize;

use crate::{
    files::{Notice, unreadable_reason},
    save::window_title,
    tabs::FOLDER_SEPARATOR,
};

#[cfg(target_os = "macos")]
mod kqueue;

/// フォルダの監視。macOS の FSEvents は混んでいると知らせが数秒遅れるので kqueue にする。
#[cfg(target_os = "macos")]
type DirWatcher = kqueue::KqueueDirWatcher;
#[cfg(not(target_os = "macos"))]
type DirWatcher = notify::RecommendedWatcher;

/// 開いたフォルダの中の変化を知ってから読み直しを頼むまで待つ間（その間の変化はまとめる）。
pub const DEBOUNCE: Duration = Duration::from_millis(200);

/// フォルダのウィンドウの大きさ（幅, 高さ）。
pub const FOLDER_WINDOW_SIZE: (f64, f64) = (1200.0, 800.0);

/// 行の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EntryKind {
    Folder,
    File,
}

/// フォルダの中の 1 つの行（フォルダかファイル）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// 名前（シンボリックリンクはリンクの名前）。
    pub name: String,
    /// 種類（シンボリックリンクは指す先の種類）。
    pub kind: EntryKind,
}

/// 名前の順（Finder と同じく大文字・小文字を区別せず、数字の並びは数の大きさで比べる）。
pub fn compare_names(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => break,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        it.next();
                    }
                    digits
                };
                let (m, n) = (take(&mut x), take(&mut y));
                let (m, n) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let order = m.len().cmp(&n.len()).then_with(|| m.cmp(n));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(c), Some(d)) => {
                let order = c.to_lowercase().cmp(d.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                x.next();
                y.next();
            }
        }
    }
    // 大文字・小文字や数字の頭の 0 だけが違う名前も、並びが決まるようにする。
    a.cmp(b)
}

/// フォルダを先に、ファイルを後にし、それぞれ名前の順に並べる。
pub fn sort_entries(entries: &mut [Entry]) {
    entries.sort_by(|a, b| {
        let rank = |kind: EntryKind| match kind {
            EntryKind::Folder => 0,
            EntryKind::File => 1,
        };
        rank(a.kind)
            .cmp(&rank(b.kind))
            .then_with(|| compare_names(&a.name, &b.name))
    });
}

/// フォルダ `dir` の中身を読み、出すものだけを並べて返す（`docs/spec/folders.md` の「中身」）。名前が `.` で
/// 始まるもの・普通のファイルでもフォルダでもないもの・指す先がないシンボリックリンク・名前が UTF-8 でないものは
/// 出さない。シンボリックリンクは指す先の種類にする。中のフォルダの中身は読まない。
pub fn list(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in fs::read_dir(dir)? {
        let Ok(item) = item else {
            continue;
        };
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        // `metadata` はシンボリックリンクをたどる。指す先がなければ失敗する。
        let Ok(metadata) = fs::metadata(item.path()) else {
            continue;
        };
        let kind = if metadata.is_dir() {
            EntryKind::Folder
        } else if metadata.is_file() {
            EntryKind::File
        } else {
            continue;
        };
        entries.push(Entry { name, kind });
    }
    sort_entries(&mut entries);
    Ok(entries)
}

/// 選んだフォルダ `chosen` を開くフォルダにする: シンボリックリンクを解いた先の絶対パスで、フォルダで、中身を読める
/// こと。読めなければ OS のエラーを返す。
pub fn resolve(chosen: &Path) -> io::Result<PathBuf> {
    let resolved = fs::canonicalize(chosen)?;
    if !resolved.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            t("folders.notFolder"),
        ));
    }
    fs::read_dir(&resolved)?;
    Ok(resolved)
}

/// フォルダの名前 `name` を開けなかったときのダイアログの題名 `フォルダ“{フォルダ名}”を開けませんでした。`。
pub fn cannot_open_folder_title(name: &str) -> String {
    tf("folders.cannotOpenTitle", &[("name", &name)])
}

/// フォルダ `folder`（選んだパス）を開けなかったことを知らせるダイアログ（題名 [`cannot_open_folder_title`]・本文は
/// 開けない理由 [`unreadable_reason`]。`docs/spec/folders.md` の「フォルダを開く」）。
pub fn open_error_notice(folder: &Path, error: &io::Error) -> Notice {
    Notice::new(
        cannot_open_folder_title(&folder_name(folder)),
        unreadable_reason(error),
    )
}

/// フォルダの名前（ルートなら `/`）。
pub fn folder_name(folder: &Path) -> String {
    folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| folder.to_string_lossy().into_owned())
}

/// フォルダのウィンドウの題名（`docs/spec/folders.md` の「フォルダのウィンドウ」）。タブが 0 個（`selected` が
/// `None`）なら `{フォルダ名}`、あれば `{ファイル名} — {フォルダ名}`（未保存なら `{ファイル名} ● — {フォルダ名}`）。
pub fn folder_window_title(selected: Option<(&str, bool)>, folder: &str) -> String {
    match selected {
        Some((name, dirty)) => format!("{}{FOLDER_SEPARATOR}{folder}", window_title(name, dirty)),
        None => folder.to_owned(),
    }
}

/// `path` が開いたフォルダ `root` の中（`root` そのものを含む）を、`..` を通らずにたどったパスか。シンボリックリンクは
/// 解かずに、パスの字面で決める（サイドバーはリンクの名前でたどったパスを使うため）。
pub fn is_within(root: &Path, path: &Path) -> bool {
    path.is_absolute()
        && path.starts_with(root)
        && !path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
}

/// 開いたフォルダ `root` の中の文書のパス `document`（シンボリックリンクを解いた先）を、サイドバーの行の名前の並びにする
/// （開いたフォルダのすぐ下の階層から）。フォルダの外なら `None`。
pub fn relative_names(root: &Path, document: &Path) -> Option<Vec<String>> {
    let rest = document.strip_prefix(root).ok()?;
    let names: Vec<String> = rest
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    (!names.is_empty()).then_some(names)
}

/// 監視している先。
#[derive(Debug, Default)]
struct Watched {
    /// 開いたフォルダ。
    root: PathBuf,
    /// 見えている開いたフォルダの、知らせに出うるパス（たどったパスと、シンボリックリンクを解いた先）から、
    /// たどったパスへ。
    dirs: HashMap<PathBuf, BTreeSet<PathBuf>>,
}

impl Watched {
    /// 知らせのパス `paths` に当たる見えている開いたフォルダ（たどったパス）。開いたフォルダそのものの変化
    /// （なくなった・戻ってきた）は開いたフォルダを返す。パスのない知らせ・取りこぼしは、すべてのフォルダを返す。
    fn changed_dirs(&self, event: &Event) -> BTreeSet<PathBuf> {
        if event.paths.is_empty() || event.need_rescan() {
            return self.all();
        }
        let mut changed = BTreeSet::new();
        for path in &event.paths {
            if path == &self.root || self.root.starts_with(path) {
                changed.insert(self.root.clone());
            }
            for key in [Some(path.as_path()), path.parent()].into_iter().flatten() {
                if let Some(dirs) = self.dirs.get(key) {
                    changed.extend(dirs.iter().cloned());
                }
            }
        }
        changed
    }

    fn all(&self) -> BTreeSet<PathBuf> {
        let mut all: BTreeSet<PathBuf> = self.dirs.values().flatten().cloned().collect();
        all.insert(self.root.clone());
        all
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// 1 つのフォルダのウィンドウのサイドバーの監視。捨てると監視をやめる。
pub struct FolderWatcher {
    inner: Arc<Mutex<WatchInner>>,
    watched: Arc<Mutex<Watched>>,
}

struct WatchInner {
    watcher: DirWatcher,
    /// 監視しているフォルダ（監視を始められたもの）。開いたフォルダの親を含む。
    watching: BTreeSet<PathBuf>,
}

impl WatchInner {
    fn watch(&mut self, dir: &Path) {
        if self.watching.contains(dir) {
            return;
        }
        match self.watcher.watch(dir, RecursiveMode::NonRecursive) {
            Ok(()) => {
                self.watching.insert(dir.to_owned());
            }
            Err(e) => eprintln!("{} を監視できない: {e}", dir.display()),
        }
    }

    fn unwatch(&mut self, dir: &Path) {
        if self.watching.remove(dir)
            && let Err(e) = self.watcher.unwatch(dir)
        {
            eprintln!("{} の監視をやめられない: {e}", dir.display());
        }
    }

    /// 消えて戻ってきたフォルダは、前の監視が効かないことがあるので付け直す。
    fn rewatch(&mut self, dir: &Path) {
        self.unwatch(dir);
        self.watch(dir);
    }

    /// 変わったフォルダ `changed`（たどったパス）の監視を付け直す。まだ見えている（`watched` にある）もののうち、
    /// 今あるものは付け直し、ないものは監視をやめる（戻ってきたら、開いたフォルダは親の知らせで、中のフォルダは画面が
    /// 見えている開いたフォルダを知らせ直したときに、また監視する）。
    ///
    /// 消されてすぐに同じパスに作り直されたフォルダは、知らせが 1 回にまとまり、なくなったところを見られないことが
    /// ある。前の監視は消えたフォルダに付いたまま（kqueue）か、カーネルが外したまま（inotify）なので、あるときも毎回
    /// 付け直す（inode の番号は作り直しで同じ番号が使われることがあり、比べても分からない）。
    fn refresh(&mut self, root: &Path, watched: &Mutex<Watched>, changed: &BTreeSet<PathBuf>) {
        let wanted: BTreeSet<PathBuf> = lock(watched).dirs.values().flatten().cloned().collect();
        for dir in changed {
            if dir != root && !wanted.contains(dir) {
                continue;
            }
            if dir.is_dir() {
                self.rewatch(dir);
            } else {
                self.unwatch(dir);
            }
        }
    }
}

impl fmt::Debug for FolderWatcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FolderWatcher")
            .field("root", &lock(&self.watched).root)
            .finish_non_exhaustive()
    }
}

impl FolderWatcher {
    /// 開いたフォルダ `root`（とその親）の監視を始める。見えている開いたフォルダの中が変わったら、`delay` の間の変化を
    /// まとめてから、変わったフォルダ（たどったパス）を `on_change` に渡す（呼ぶのは監視の専用のスレッド）。
    pub fn start(
        root: &Path,
        delay: Duration,
        on_change: impl Fn(Vec<PathBuf>) + Send + 'static,
    ) -> notify::Result<Self> {
        let watched = Arc::new(Mutex::new(Watched {
            root: root.to_owned(),
            dirs: HashMap::from([(root.to_owned(), BTreeSet::from([root.to_owned()]))]),
        }));
        let (tx, rx) = mpsc::channel::<BTreeSet<PathBuf>>();
        let watcher = DirWatcher::new(
            {
                let watched = Arc::clone(&watched);
                move |event: notify::Result<Event>| {
                    let watched = lock(&watched);
                    let changed = match &event {
                        Ok(event) => watched.changed_dirs(event),
                        // 取りこぼしたかもしれないので、すべて読み直してもらう。
                        Err(_) => watched.all(),
                    };
                    if !changed.is_empty() {
                        let _ = tx.send(changed);
                    }
                }
            },
            notify::Config::default(),
        )?;
        let inner = Arc::new(Mutex::new(WatchInner {
            watcher,
            watching: BTreeSet::new(),
        }));
        let thread_inner = Arc::downgrade(&inner);
        let thread_root = root.to_owned();
        let thread_watched = Arc::clone(&watched);
        std::thread::Builder::new()
            .name(format!("watch folder {}", root.display()))
            .spawn(move || {
                // 監視（`watcher`）を捨てると送る側がなくなり、ここで終わる。
                while let Ok(mut changed) = rx.recv() {
                    std::thread::sleep(delay);
                    while let Ok(more) = rx.try_recv() {
                        changed.extend(more);
                    }
                    if let Some(inner) = thread_inner.upgrade() {
                        lock(&inner).refresh(&thread_root, &thread_watched, &changed);
                    }
                    on_change(changed.into_iter().collect());
                }
            })
            .map_err(notify::Error::io)?;
        {
            let mut inner = lock(&inner);
            if let Some(parent) = root.parent() {
                inner.watch(parent);
            }
            inner.watch(root);
        }
        Ok(Self { inner, watched })
    }

    /// 見えている開いたフォルダ（たどったパス。開いたフォルダの中のものだけ）を `dirs` にする。外れたフォルダの監視は
    /// やめ、増えたフォルダの監視を始める。開いたフォルダそのものとその親はいつも監視する。
    pub fn set_dirs(&self, dirs: impl IntoIterator<Item = PathBuf>) {
        let root = lock(&self.watched).root.clone();
        let wanted: BTreeSet<PathBuf> = dirs
            .into_iter()
            .filter(|dir| dir != &root && is_within(&root, dir))
            .collect();
        let mut keys: HashMap<PathBuf, BTreeSet<PathBuf>> = HashMap::new();
        keys.entry(root.clone()).or_default().insert(root.clone());
        for dir in &wanted {
            keys.entry(dir.clone()).or_default().insert(dir.clone());
            if let Ok(resolved) = fs::canonicalize(dir) {
                keys.entry(resolved).or_default().insert(dir.clone());
            }
        }
        lock(&self.watched).dirs = keys;
        let mut inner = lock(&self.inner);
        let parent = root.parent().map(Path::to_owned);
        let stale: Vec<PathBuf> = inner
            .watching
            .iter()
            .filter(|dir| **dir != root && Some(*dir) != parent.as_ref() && !wanted.contains(*dir))
            .cloned()
            .collect();
        for dir in stale {
            inner.unwatch(&dir);
        }
        for dir in &wanted {
            inner.watch(dir);
        }
    }

    /// 監視しているフォルダ（開いたフォルダの親を含む）。
    pub fn watching(&self) -> Vec<PathBuf> {
        lock(&self.inner).watching.iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn names(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn 名前は大文字小文字を区別せず数字は数の大きさで比べる() {
        let mut list = vec!["B.md", "10.md", "a.md", "2.md", "a10", "a9", "A1"];
        list.sort_by(|a, b| compare_names(a, b));
        assert_eq!(list, ["2.md", "10.md", "a.md", "A1", "a9", "a10", "B.md"]);
        assert_eq!(compare_names("a", "a"), Ordering::Equal);
        assert_eq!(compare_names("a", "ab"), Ordering::Less);
        assert_ne!(compare_names("A", "a"), Ordering::Equal);
        assert_eq!(
            compare_names("007", "7").reverse(),
            compare_names("7", "007")
        );
        assert_eq!(compare_names("2", "0010"), Ordering::Less);
    }

    #[test]
    fn フォルダを先にしてそれぞれ名前の順に並べ_点で始まるものは出さない() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b.txt", "a.md", "c.json", ".hidden.md", "10.md", "2.md"] {
            fs::write(dir.path().join(name), "x").unwrap();
        }
        for name in ["sub", ".git", "z"] {
            fs::create_dir(dir.path().join(name)).unwrap();
        }
        let entries = list(dir.path()).unwrap();
        assert_eq!(
            names(&entries),
            ["sub", "z", "2.md", "10.md", "a.md", "b.txt", "c.json"]
        );
        assert_eq!(entries[0].kind, EntryKind::Folder);
        assert_eq!(entries[2].kind, EntryKind::File);
    }

    #[cfg(unix)]
    #[test]
    fn シンボリックリンクは指す先の種類で出し_指す先がないものは出さない() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("target")).unwrap();
        fs::write(root.join("a.md"), "x").unwrap();
        symlink(root.join("target"), root.join("link-dir")).unwrap();
        symlink(root.join("a.md"), root.join("link.md")).unwrap();
        symlink(root.join("none.md"), root.join("broken.md")).unwrap();
        symlink(root, root.join("loop")).unwrap();
        let entries = list(root).unwrap();
        let kinds: Vec<(&str, EntryKind)> =
            entries.iter().map(|e| (e.name.as_str(), e.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("link-dir", EntryKind::Folder),
                ("loop", EntryKind::Folder),
                ("target", EntryKind::Folder),
                ("a.md", EntryKind::File),
                ("link.md", EntryKind::File),
            ]
        );
        // 輪になるリンクも、開いた 1 段だけを読む。
        let inner = list(&root.join("loop")).unwrap();
        assert!(names(&inner).contains(&"loop"));
    }

    #[cfg(unix)]
    #[test]
    fn 名前付きパイプは出さない() {
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&fifo).status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        fs::write(dir.path().join("a.md"), "x").unwrap();
        assert_eq!(names(&list(dir.path()).unwrap()), ["a.md"]);
    }

    #[test]
    fn 開くフォルダはリンクを解いた先で_フォルダでなければ開けない() {
        let dir = tempfile::tempdir().unwrap();
        let resolved = resolve(dir.path()).unwrap();
        assert_eq!(resolved, fs::canonicalize(dir.path()).unwrap());
        let file = dir.path().join("a.md");
        fs::write(&file, "x").unwrap();
        assert!(resolve(&file).is_err());
        let missing = resolve(&dir.path().join("none")).unwrap_err();
        let notice = open_error_notice(&dir.path().join("none"), &missing);
        assert_eq!(notice.title, "フォルダ“none”を開けませんでした。");
        assert_eq!(notice.body, "ファイルが見つかりません。");
        let denied = open_error_notice(
            Path::new("/d/locked"),
            &io::Error::from(io::ErrorKind::PermissionDenied),
        );
        assert_eq!(
            denied,
            Notice::new(
                "フォルダ“locked”を開けませんでした。",
                "読み込む権限がありません。"
            )
        );
    }

    #[test]
    fn 題名はタブが_0_個ならフォルダ名で_あればファイル名とフォルダ名() {
        assert_eq!(folder_window_title(None, "notes"), "notes");
        assert_eq!(
            folder_window_title(Some(("a.md", false)), "notes"),
            "a.md — notes"
        );
        assert_eq!(
            folder_window_title(Some(("a.md", true)), "notes"),
            "a.md ● — notes"
        );
        assert_eq!(folder_name(Path::new("/x/notes")), "notes");
        assert_eq!(folder_name(Path::new("/")), "/");
    }

    #[test]
    fn 開いたフォルダの中をたどったパスだけを受け付ける() {
        let root = Path::new("/x/notes");
        assert!(is_within(root, Path::new("/x/notes")));
        assert!(is_within(root, Path::new("/x/notes/sub/a.md")));
        assert!(!is_within(root, Path::new("/x/notes/../secret")));
        assert!(!is_within(root, Path::new("/x/notes2/a.md")));
        assert!(!is_within(root, Path::new("notes/a.md")));
        assert_eq!(
            relative_names(root, Path::new("/x/notes/sub/deep.md")),
            Some(vec!["sub".to_owned(), "deep.md".to_owned()])
        );
        assert_eq!(relative_names(root, Path::new("/tmp/out.md")), None);
        assert_eq!(relative_names(root, root), None);
    }

    #[test]
    fn 知らせのパスから見えている開いたフォルダを決める() {
        let root = PathBuf::from("/x/notes");
        let mut dirs: HashMap<PathBuf, BTreeSet<PathBuf>> = HashMap::new();
        dirs.insert(root.clone(), BTreeSet::from([root.clone()]));
        dirs.insert(root.join("sub"), BTreeSet::from([root.join("sub")]));
        // リンクを解いた先で知らせが来ても、たどったパスにする。
        dirs.insert(
            PathBuf::from("/y/real"),
            BTreeSet::from([root.join("link-dir")]),
        );
        let watched = Watched {
            root: root.clone(),
            dirs,
        };
        let event = |paths: &[&str]| {
            let mut e = Event::new(notify::EventKind::Any);
            for p in paths {
                e = e.add_path(PathBuf::from(p));
            }
            e
        };
        assert_eq!(
            watched.changed_dirs(&event(&["/x/notes/new.md"])),
            BTreeSet::from([root.clone()])
        );
        assert_eq!(
            watched.changed_dirs(&event(&["/x/notes/sub/new.md"])),
            BTreeSet::from([root.join("sub")])
        );
        assert_eq!(
            watched.changed_dirs(&event(&["/y/real/a.md"])),
            BTreeSet::from([root.join("link-dir")])
        );
        // 開いたフォルダそのものが消えた（親のフォルダの知らせ）。
        assert_eq!(
            watched.changed_dirs(&event(&["/x/notes"])),
            BTreeSet::from([root.clone()])
        );
        // 閉じた中のフォルダの中の変化は当たらない。
        assert!(
            watched
                .changed_dirs(&event(&["/x/notes/closed/a.md"]))
                .is_empty()
        );
        assert!(watched.changed_dirs(&event(&["/x/other.md"])).is_empty());
        assert_eq!(watched.changed_dirs(&event(&[])).len(), 3);
    }

    /// `rx` に `want` を含む知らせが `timeout` の間に来るか。
    fn wait_for(rx: &mpsc::Receiver<Vec<PathBuf>>, want: &Path, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(changed) if changed.iter().any(|p| p == want) => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        false
    }

    #[test]
    fn 見えている開いたフォルダの中の変化だけを知らせ_閉じたら監視をやめる() {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap().join("notes");
        fs::create_dir_all(root.join("sub")).unwrap();
        let (tx, rx) = mpsc::channel();
        let watcher = FolderWatcher::start(&root, DEBOUNCE, move |changed| {
            let _ = tx.send(changed);
        })
        .unwrap();
        let sub = root.join("sub");
        watcher.set_dirs([sub.clone()]);
        assert!(watcher.watching().contains(&sub));
        fs::write(root.join("new.md"), "x").unwrap();
        assert!(wait_for(&rx, &root, Duration::from_secs(5)));
        fs::write(sub.join("late.md"), "x").unwrap();
        assert!(wait_for(&rx, &sub, Duration::from_secs(5)));
        watcher.set_dirs([]);
        assert!(!watcher.watching().contains(&sub));
        assert!(watcher.watching().contains(&root));
    }

    /// 知らせが止むまで（`quiet` の間なにも来なくなるまで）読み捨てる。
    fn drain(rx: &mpsc::Receiver<Vec<PathBuf>>, quiet: Duration) {
        while rx.recv_timeout(quiet).is_ok() {}
    }

    #[test]
    fn 開いたフォルダを消してすぐ作り直しても_中の変化を知らせ続ける() {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap().join("notes");
        fs::create_dir_all(&root).unwrap();
        let (tx, rx) = mpsc::channel();
        let _watcher = FolderWatcher::start(&root, DEBOUNCE, move |changed| {
            let _ = tx.send(changed);
        })
        .unwrap();
        // 間を空けずに消して作り直す（知らせは 1 回にまとまる）。
        fs::remove_dir_all(&root).unwrap();
        fs::create_dir(&root).unwrap();
        assert!(wait_for(&rx, &root, Duration::from_secs(5)));
        drain(&rx, DEBOUNCE * 3);
        fs::write(root.join("later.md"), "x").unwrap();
        assert!(wait_for(&rx, &root, Duration::from_secs(5)));
    }

    #[test]
    fn 見えている中のフォルダを消してすぐ作り直しても_中の変化を知らせ続ける() {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap().join("notes");
        let sub = root.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let (tx, rx) = mpsc::channel();
        let watcher = FolderWatcher::start(&root, DEBOUNCE, move |changed| {
            let _ = tx.send(changed);
        })
        .unwrap();
        watcher.set_dirs([sub.clone()]);
        fs::remove_dir_all(&sub).unwrap();
        fs::create_dir(&sub).unwrap();
        assert!(wait_for(&rx, &sub, Duration::from_secs(5)));
        drain(&rx, DEBOUNCE * 3);
        // 画面が同じ見えている開いたフォルダを知らせ直しても、監視は効いたまま。
        watcher.set_dirs([sub.clone()]);
        fs::write(sub.join("later.md"), "x").unwrap();
        assert!(wait_for(&rx, &sub, Duration::from_secs(5)));
    }

    #[test]
    fn 見えている中のフォルダが消えたら監視をやめ_知らせ直されたらまた監視する() {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap().join("notes");
        let sub = root.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let (tx, rx) = mpsc::channel();
        let watcher = FolderWatcher::start(&root, DEBOUNCE, move |changed| {
            let _ = tx.send(changed);
        })
        .unwrap();
        watcher.set_dirs([sub.clone()]);
        fs::remove_dir_all(&sub).unwrap();
        assert!(wait_for(&rx, &sub, Duration::from_secs(5)));
        drain(&rx, DEBOUNCE * 3);
        assert!(!watcher.watching().contains(&sub));
        fs::create_dir(&sub).unwrap();
        assert!(wait_for(&rx, &root, Duration::from_secs(5)));
        watcher.set_dirs([sub.clone()]);
        assert!(watcher.watching().contains(&sub));
        fs::write(sub.join("later.md"), "x").unwrap();
        assert!(wait_for(&rx, &sub, Duration::from_secs(5)));
    }
}
