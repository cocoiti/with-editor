//! 開いている文書のファイルの監視（`docs/spec/files.md` の「外部の変更」「ファイルがなくなったとき」）。
//!
//! ファイルそのものではなく、ファイルのあるフォルダを（中のフォルダは含めずに）OS の仕組み（macOS は FSEvents、
//! Linux は inotify。`notify` のクレート）で監視する。一時ファイルからの置き換え（エディタや git の書き方）・削除・
//! 作り直しのあとも、同じパスのファイルとして追い続けるため。そのパスに当たる変化を知ったら [`DEBOUNCE`] 待ち、
//! その間に続けて起きた変化をまとめてから、作るときに渡した関数を 1 回呼ぶ。何が変わったかは呼ばれた側が
//! ファイルを読んで確かめる（`crate::autosave`）。

use std::{
    ffi::OsString,
    fmt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, mpsc},
    time::Duration,
};

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

/// 変化を知ってから読むまで待つ間（仮定）。
pub const DEBOUNCE: Duration = Duration::from_millis(200);

/// 1 つのファイルの監視。捨てると監視をやめる。
pub struct FileWatcher {
    inner: Mutex<Inner>,
    target: Arc<Mutex<Target>>,
}

struct Inner {
    watcher: RecommendedWatcher,
    /// 監視しているフォルダ（監視を始められなかったときは `None`）。
    watching: Option<PathBuf>,
}

/// 監視するファイルのフォルダと名前。
#[derive(Debug, Clone)]
struct Target {
    dir: PathBuf,
    name: OsString,
}

impl Target {
    fn new(path: &Path) -> Self {
        Self {
            dir: path.parent().map(Path::to_owned).unwrap_or_default(),
            name: path.file_name().map(OsString::from).unwrap_or_default(),
        }
    }

    /// `event` がこのファイルに当たるか。パスのない知らせや、フォルダそのものの変化（フォルダが消えたなど）も当たるとする。
    fn concerns(&self, event: &Event) -> bool {
        event.paths.is_empty()
            || event.need_rescan()
            || event.paths.iter().any(|path| {
                path.file_name() == Some(self.name.as_os_str())
                    || path == &self.dir
                    || self.dir.starts_with(path)
            })
    }
}

impl fmt::Debug for FileWatcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileWatcher")
            .field("target", &*lock(&self.target))
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl FileWatcher {
    /// `path` のファイルの監視を始める。変化を知ったら `delay` 待ってから `on_change` を呼ぶ（呼ぶのは監視の専用のスレッド）。
    /// フォルダを監視できないとき（フォルダがない、など）も作り、その理由を記録に残す。
    pub fn start(
        path: &Path,
        delay: Duration,
        on_change: impl Fn() + Send + 'static,
    ) -> notify::Result<Self> {
        let target = Arc::new(Mutex::new(Target::new(path)));
        let (tx, rx) = mpsc::channel::<()>();
        let watcher = notify::recommended_watcher({
            let target = Arc::clone(&target);
            move |event: notify::Result<Event>| {
                let concerns = match &event {
                    Ok(event) => lock(&target).concerns(event),
                    // 取りこぼしたかもしれないので、読んで確かめる。
                    Err(_) => true,
                };
                if concerns {
                    let _ = tx.send(());
                }
            }
        })?;
        std::thread::Builder::new()
            .name(format!("watch {}", path.display()))
            .spawn(move || {
                // 監視（`watcher`）を捨てると送る側がなくなり、ここで終わる。
                while rx.recv().is_ok() {
                    std::thread::sleep(delay);
                    while rx.try_recv().is_ok() {}
                    on_change();
                }
            })
            .map_err(notify::Error::io)?;
        let watcher = Self {
            inner: Mutex::new(Inner {
                watcher,
                watching: None,
            }),
            target,
        };
        watcher.watch(path);
        Ok(watcher)
    }

    /// 監視するファイルを `path` に変える（「別の場所に保存」のあと）。
    pub fn set_path(&self, path: &Path) {
        *lock(&self.target) = Target::new(path);
        self.watch(path);
    }

    /// `path` のフォルダを監視する。前に監視していたフォルダと違えば、そちらはやめる。
    fn watch(&self, path: &Path) {
        let dir = Target::new(path).dir;
        let mut inner = lock(&self.inner);
        if inner.watching.as_deref() == Some(dir.as_path()) {
            return;
        }
        if let Some(old) = inner.watching.take()
            && let Err(e) = inner.watcher.unwatch(&old)
        {
            eprintln!("{} の監視をやめられない: {e}", old.display());
        }
        match inner.watcher.watch(&dir, RecursiveMode::NonRecursive) {
            Ok(()) => inner.watching = Some(dir),
            Err(e) => eprintln!("{} を監視できない: {e}", dir.display()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
        time::Instant,
    };

    use super::*;

    fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if condition() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        condition()
    }

    /// `path` を監視し、呼ばれた回数を数える。
    fn counting(path: &Path) -> (FileWatcher, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&count);
        let watcher = FileWatcher::start(path, DEBOUNCE, move || {
            counted.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        // 監視が始まるまで（FSEvents は少し遅れて始まる）待ち、始まる前の変化の知らせは数えない。
        std::thread::sleep(Duration::from_millis(500));
        count.store(0, Ordering::SeqCst);
        (watcher, count)
    }

    fn canonical_dir() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(dir.path()).unwrap();
        (dir, base)
    }

    #[test]
    fn 書き換え_置き換え_削除_作り直しを知らせる() {
        let (_dir, base) = canonical_dir();
        let path = base.join("a.md");
        fs::write(&path, "a").unwrap();
        let (_watcher, count) = counting(&path);

        let mut seen = 0;
        let mut expect_more = |count: &AtomicUsize| {
            assert!(wait_until(|| count.load(Ordering::SeqCst) > seen));
            std::thread::sleep(DEBOUNCE * 2);
            seen = count.load(Ordering::SeqCst);
        };

        fs::write(&path, "b").unwrap();
        expect_more(&count);
        let temp = base.join(".a.md.tmp");
        fs::write(&temp, "c").unwrap();
        fs::rename(&temp, &path).unwrap();
        expect_more(&count);
        fs::remove_file(&path).unwrap();
        expect_more(&count);
        fs::write(&path, "d").unwrap();
        expect_more(&count);
    }

    #[test]
    fn 続けて起きた変化はまとめて_1_回知らせる() {
        let (_dir, base) = canonical_dir();
        let path = base.join("a.md");
        fs::write(&path, "a").unwrap();
        let (_watcher, count) = counting(&path);

        for i in 0..5 {
            fs::write(&path, format!("{i}")).unwrap();
        }

        assert!(wait_until(|| count.load(Ordering::SeqCst) > 0));
        std::thread::sleep(DEBOUNCE * 3);
        // OS が知らせを遅らせて 2 度に分けることはあるが、変化ごとには呼ばない。
        let called = count.load(Ordering::SeqCst);
        assert!((1..5).contains(&called), "{called} 回呼ばれた");
    }

    #[test]
    fn 別のパスに変えたら新しいパスを追う() {
        let (_dir, base) = canonical_dir();
        fs::create_dir(base.join("x")).unwrap();
        fs::create_dir(base.join("y")).unwrap();
        let a = base.join("x/a.md");
        let b = base.join("y/b.md");
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();
        let (watcher, count) = counting(&a);

        watcher.set_path(&b);
        std::thread::sleep(Duration::from_millis(300));
        let before = count.load(Ordering::SeqCst);
        fs::write(&b, "変更").unwrap();

        assert!(wait_until(|| count.load(Ordering::SeqCst) > before));
    }

    #[test]
    fn 捨てたら知らせない() {
        let (_dir, base) = canonical_dir();
        let path = base.join("a.md");
        fs::write(&path, "a").unwrap();
        let (watcher, count) = counting(&path);

        drop(watcher);
        fs::write(&path, "b").unwrap();
        std::thread::sleep(DEBOUNCE * 3);

        assert_eq!(count.load(Ordering::SeqCst), 0);
    }
}
