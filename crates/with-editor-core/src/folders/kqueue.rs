//! macOS でサイドバーのフォルダを監視する kqueue の監視（`docs/adr/2026-11-29-folder-sidebar-watch-kqueue-on-macos.md`）。
//!
//! FSEvents は知らせを `fseventsd` を通して届けるため、ほかの処理でディスクが混むと知らせが数秒遅れる（2 秒以内に
//! 一覧に出す決まりを守れない）。kqueue はカーネルから直に知らせるので遅れない。
//!
//! フォルダ（中のフォルダを含めない）だけを監視する。フォルダごとに `O_EVTONLY` で開いて `EVFILT_VNODE` を付け、
//! 中の名前が変わった（`NOTE_WRITE`）ら中身を読み直し、前に読んだ名前と種類と比べて、増えた・消えた・種類が変わった
//! もののパスを知らせる（inotify・FSEvents と同じく、中のもののパスで知らせる）。フォルダそのものが消えた・名前が
//! 変わった（`NOTE_DELETE`・`NOTE_RENAME`・`NOTE_REVOKE`）らフォルダのパスを知らせる。

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ffi::{CString, OsString},
    fs, io,
    os::{fd::RawFd, unix::ffi::OsStrExt},
    path::{Path, PathBuf},
    ptr,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

use notify::{Config, Error, Event, EventHandler, EventKind, RecursiveMode, Watcher, WatcherKind};

use super::lock;

/// 監視を終えるときに待っているスレッドを起こす `EVFILT_USER` の識別子。
const STOP: usize = 0;

/// 監視しているフォルダの中の名前と種類。
type Names = BTreeMap<OsString, fs::FileType>;

struct Dir {
    path: PathBuf,
    names: Names,
}

#[derive(Default)]
struct Dirs {
    by_fd: HashMap<RawFd, Dir>,
    by_path: HashMap<PathBuf, RawFd>,
}

struct Shared {
    kq: RawFd,
    dirs: Mutex<Dirs>,
}

/// フォルダだけを中のフォルダを含めずに監視する kqueue の監視。捨てると監視をやめる。
pub struct KqueueDirWatcher {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

fn kevent(kq: RawFd, changes: &[libc::kevent], events: &mut [libc::kevent]) -> io::Result<usize> {
    // SAFETY: 渡すのは長さどおりの配列で、待つ時間はなし（null）。
    let n = unsafe {
        libc::kevent(
            kq,
            changes.as_ptr(),
            changes.len() as libc::c_int,
            events.as_mut_ptr(),
            events.len() as libc::c_int,
            ptr::null(),
        )
    };
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(n as usize)
    }
}

fn change(ident: usize, filter: i16, flags: u16, fflags: u32) -> libc::kevent {
    libc::kevent {
        ident,
        filter,
        flags,
        fflags,
        data: 0,
        udata: ptr::null_mut(),
    }
}

fn read_names(dir: &Path) -> Names {
    let Ok(entries) = fs::read_dir(dir) else {
        return Names::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|e| Some((e.file_name(), e.file_type().ok()?)))
        .collect()
}

/// `before` から `after` で増えた・消えた・種類が変わった名前の、`dir` の中のパス。
fn changed_paths(dir: &Path, before: &Names, after: &Names) -> Vec<PathBuf> {
    let names: BTreeSet<&OsString> = before.keys().chain(after.keys()).collect();
    names
        .into_iter()
        .filter(|name| before.get(*name) != after.get(*name))
        .map(|name| dir.join(name))
        .collect()
}

fn close(fd: RawFd) {
    // SAFETY: 自分で開いて、ほかに持ち主のない記述子。
    unsafe { libc::close(fd) };
}

impl Shared {
    /// 届いた知らせ `events` から、知らせるパス。
    fn changes(&self, events: &[libc::kevent]) -> Vec<PathBuf> {
        let mut dirs = lock(&self.dirs);
        let mut paths = Vec::new();
        for event in events {
            let Some(dir) = dirs.by_fd.get_mut(&(event.ident as RawFd)) else {
                // 知らせが届く前に監視をやめたフォルダ。
                continue;
            };
            if event.fflags & libc::NOTE_WRITE != 0 {
                let names = read_names(&dir.path);
                paths.extend(changed_paths(&dir.path, &dir.names, &names));
                dir.names = names;
            }
            if event.fflags & (libc::NOTE_DELETE | libc::NOTE_RENAME | libc::NOTE_REVOKE) != 0 {
                paths.push(dir.path.clone());
            }
        }
        paths
    }

    fn run(&self, mut handler: impl EventHandler) {
        let mut events = [change(0, 0, 0, 0); 32];
        loop {
            let n = match kevent(self.kq, &[], &mut events) {
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    handler.handle_event(Err(Error::io(e)));
                    return;
                }
            };
            let events = &events[..n];
            if events.iter().any(|e| e.filter == libc::EVFILT_USER) {
                return;
            }
            let paths = self.changes(events);
            if !paths.is_empty() {
                let mut event = Event::new(EventKind::Any);
                event.paths = paths;
                handler.handle_event(Ok(event));
            }
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        let dirs = std::mem::take(&mut *lock(&self.dirs));
        for fd in dirs.by_fd.into_keys() {
            close(fd);
        }
        close(self.kq);
    }
}

impl Watcher for KqueueDirWatcher {
    fn new<F: EventHandler>(handler: F, _config: Config) -> notify::Result<Self> {
        // SAFETY: 引数のない呼び出し。
        let kq = unsafe { libc::kqueue() };
        if kq < 0 {
            return Err(Error::io(io::Error::last_os_error()));
        }
        let shared = Arc::new(Shared {
            kq,
            dirs: Mutex::default(),
        });
        kevent(
            kq,
            &[change(
                STOP,
                libc::EVFILT_USER,
                libc::EV_ADD | libc::EV_CLEAR,
                0,
            )],
            &mut [],
        )
        .map_err(Error::io)?;
        let thread = thread::Builder::new()
            .name("watch folders (kqueue)".to_owned())
            .spawn({
                let shared = Arc::clone(&shared);
                move || shared.run(handler)
            })
            .map_err(Error::io)?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// `path` を中のフォルダを含めずに監視する（`recursive_mode` は見ない）。
    fn watch(&mut self, path: &Path, _recursive_mode: RecursiveMode) -> notify::Result<()> {
        let mut dirs = lock(&self.shared.dirs);
        if dirs.by_path.contains_key(path) {
            return Ok(());
        }
        let c_path = CString::new(path.as_os_str().as_bytes())
            .map_err(|e| Error::io(io::Error::new(io::ErrorKind::InvalidInput, e)))?;
        // SAFETY: NUL で終わるパス。
        let fd = unsafe { libc::open(c_path.as_ptr(), libc::O_EVTONLY | libc::O_CLOEXEC) };
        if fd < 0 {
            return Err(Error::io(io::Error::last_os_error()).add_path(path.to_owned()));
        }
        let registered = kevent(
            self.shared.kq,
            &[change(
                fd as usize,
                libc::EVFILT_VNODE,
                libc::EV_ADD | libc::EV_CLEAR,
                libc::NOTE_WRITE | libc::NOTE_DELETE | libc::NOTE_RENAME | libc::NOTE_REVOKE,
            )],
            &mut [],
        );
        if let Err(e) = registered {
            close(fd);
            return Err(Error::io(e).add_path(path.to_owned()));
        }
        // 付けてから読むので、読んだあとの変化はすべて知らせとして届く。
        let names = read_names(path);
        dirs.by_fd.insert(
            fd,
            Dir {
                path: path.to_owned(),
                names,
            },
        );
        dirs.by_path.insert(path.to_owned(), fd);
        Ok(())
    }

    fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
        let mut dirs = lock(&self.shared.dirs);
        let fd = dirs
            .by_path
            .remove(path)
            .ok_or_else(|| Error::watch_not_found().add_path(path.to_owned()))?;
        dirs.by_fd.remove(&fd);
        // 閉じると kqueue からも外れる。
        close(fd);
        Ok(())
    }

    fn kind() -> WatcherKind {
        WatcherKind::Kqueue
    }
}

impl Drop for KqueueDirWatcher {
    fn drop(&mut self) {
        let stop = change(STOP, libc::EVFILT_USER, 0, libc::NOTE_TRIGGER);
        if kevent(self.shared.kq, &[stop], &mut []).is_ok()
            && let Some(thread) = self.thread.take()
            && thread.thread().id() != thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    fn watcher() -> (KqueueDirWatcher, mpsc::Receiver<notify::Result<Event>>) {
        let (tx, rx) = mpsc::channel();
        let watcher = KqueueDirWatcher::new(tx, Config::default()).expect("監視を始められる");
        (watcher, rx)
    }

    /// `want` のパスの知らせが届くまで待つ。
    fn reported(rx: &mpsc::Receiver<notify::Result<Event>>, want: &Path) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(Ok(event)) if event.paths.iter().any(|p| p == want) => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        false
    }

    #[test]
    fn 中のものが増えた_消えた_名前が変わったらそのパスを知らせる() {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        let (mut watcher, rx) = watcher();
        watcher.watch(&root, RecursiveMode::NonRecursive).unwrap();

        fs::write(root.join("a.md"), "x").unwrap();
        assert!(reported(&rx, &root.join("a.md")));
        fs::rename(root.join("a.md"), root.join("b.md")).unwrap();
        assert!(reported(&rx, &root.join("b.md")));
        fs::create_dir(root.join("sub")).unwrap();
        assert!(reported(&rx, &root.join("sub")));
        fs::remove_file(root.join("b.md")).unwrap();
        assert!(reported(&rx, &root.join("b.md")));
    }

    #[test]
    fn 中のフォルダの中の変化は知らせない() {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        fs::create_dir(root.join("sub")).unwrap();
        let (mut watcher, rx) = watcher();
        watcher.watch(&root, RecursiveMode::NonRecursive).unwrap();

        fs::write(root.join("sub").join("deep.md"), "x").unwrap();
        fs::write(root.join("top.md"), "x").unwrap();
        let event = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(event.paths, [root.join("top.md")]);
    }

    #[test]
    fn 監視しているフォルダが消えたらそのフォルダのパスを知らせ_やめたら知らせない() {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        let notes = root.join("notes");
        let other = root.join("other");
        fs::create_dir(&notes).unwrap();
        fs::create_dir(&other).unwrap();
        let (mut watcher, rx) = watcher();
        watcher.watch(&notes, RecursiveMode::NonRecursive).unwrap();
        watcher.watch(&other, RecursiveMode::NonRecursive).unwrap();

        fs::remove_dir(&notes).unwrap();
        assert!(reported(&rx, &notes));
        watcher.unwatch(&other).unwrap();
        assert!(watcher.unwatch(&other).is_err());
        fs::write(other.join("x.md"), "x").unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    }
}
