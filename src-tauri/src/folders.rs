//! フォルダを開くことと、フォルダのウィンドウのサイドバー（`docs/spec/folders.md`）の、OS の画面・ウィンドウ・
//! 画面への橋渡し。
//!
//! メニューの「フォルダを開く…」と開始ウィンドウの「フォルダを開く」（`commands::folders`）から OS のフォルダを選ぶ
//! 画面を本体で出し（`docs/adr/2026-11-28-file-dialogs-from-rust.md`）、選んだフォルダをタブが 0 個のフォルダの
//! ウィンドウで開く。サイドバーの一覧を読む・監視する・ファイルを開くのは `commands::folders`。中身の読み方・並べ方・
//! 監視は `with_editor_core::folders`。

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_dialog::DialogExt;
use with_editor_core::{
    folders::{self, FOLDER_WINDOW_SIZE, FolderWatcher, folder_name},
    tabs::FolderPlacement,
};

use crate::{
    closing::front_document_label,
    files::show_notice,
    tabs::{self, TabState},
    windows,
};

/// フォルダのウィンドウの画面に、サイドバーを出す・隠すことを送るイベント。中身は [`SidebarPayload`]。
pub const FOLDER_SIDEBAR: &str = "folder-sidebar";

/// フォルダのウィンドウの画面に、見えている開いたフォルダの中が変わったことを送るイベント。中身は [`FolderChanged`]。
pub const FOLDER_CHANGED: &str = "folder-changed";

/// [`FOLDER_SIDEBAR`] の中身。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SidebarPayload {
    pub visible: bool,
}

/// [`FOLDER_CHANGED`] の中身。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderChanged {
    /// 中が変わった見えている開いたフォルダ（たどったパス）。開いたフォルダそのものがなくなった・戻ってきたときは
    /// 開いたフォルダ。
    pub paths: Vec<String>,
}

/// サイドバーを隠しているフォルダのウィンドウ。ウィンドウを閉じたら忘れる。
#[derive(Debug, Default)]
pub struct SidebarHidden(Mutex<HashMap<String, bool>>);

impl SidebarHidden {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, bool>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// ウィンドウ `label` のサイドバーを出しているか（開いたときは出している）。
    pub fn visible(&self, label: &str) -> bool {
        !self.lock().get(label).copied().unwrap_or(false)
    }

    /// ウィンドウ `label` のサイドバーを出す・隠すを切り替え、切り替えたあとに出しているかを返す。
    fn toggle(&self, label: &str) -> bool {
        let mut hidden = self.lock();
        let entry = hidden.entry(label.to_owned()).or_default();
        *entry = !*entry;
        !*entry
    }

    /// 閉じたウィンドウ `label` を忘れる。
    pub fn remove(&self, label: &str) {
        self.lock().remove(label);
    }
}

/// フォルダのウィンドウごとのサイドバーの監視。ウィンドウを閉じたら捨てる（監視をやめる）。
#[derive(Debug, Default)]
pub struct FolderWatches(Mutex<HashMap<String, FolderWatcher>>);

impl FolderWatches {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, FolderWatcher>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// フォルダのウィンドウ `label`（開いたフォルダ `root`）の見えている開いたフォルダを `dirs` にする。まだ監視して
    /// いなければ始める。変わったら、そのウィンドウの画面に [`FOLDER_CHANGED`] を送る。
    pub fn set<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        label: &str,
        root: &Path,
        dirs: Vec<PathBuf>,
    ) {
        let mut watches = self.lock();
        if !watches.contains_key(label) {
            let handle = app.clone();
            let target = label.to_owned();
            let started = FolderWatcher::start(root, folders::DEBOUNCE, move |changed| {
                let paths = changed
                    .iter()
                    .map(|path| path.to_string_lossy().into_owned())
                    .collect();
                // 送れないのはウィンドウがないときだけ。
                let _ = handle.emit_to(target.as_str(), FOLDER_CHANGED, FolderChanged { paths });
            });
            match started {
                Ok(watcher) => {
                    watches.insert(label.to_owned(), watcher);
                }
                Err(e) => {
                    eprintln!("{} を監視できない: {e}", root.display());
                    return;
                }
            }
        }
        if let Some(watcher) = watches.get(label) {
            watcher.set_dirs(dirs);
        }
    }

    /// 閉じたウィンドウ `label` の監視をやめる。
    pub fn remove(&self, label: &str) {
        self.lock().remove(label);
    }
}

/// OS のフォルダを選ぶ画面を出し（選べるのはフォルダ 1 つだけ）、選んだフォルダをフォルダのウィンドウで開く。
/// 取り消したら何もしない。開けなかったことは操作を始めたウィンドウ `origin`（「フォルダを開く…」を選んだときに前に
/// あったウィンドウ・開始ウィンドウ）のシートで知らせる。
pub fn open_folder<R: Runtime>(app: &AppHandle<R>, origin: Option<String>) {
    let handle = app.clone();
    app.dialog()
        .file()
        .set_can_create_directories(true)
        .pick_folder(move |chosen| {
            let Some(path) = chosen.and_then(|chosen| match chosen.into_path() {
                Ok(path) => Some(path),
                Err(e) => {
                    eprintln!("選んだフォルダのパスを読めない: {e}");
                    None
                }
            }) else {
                return;
            };
            let target = handle.clone();
            crate::closing::on_main(&handle, move |_| {
                open_folder_at(&target, &path, origin.as_deref());
            });
        });
}

/// `chosen` のフォルダを、新しいフォルダのウィンドウで開く。同じフォルダ（シンボリックリンクを解いた先）をすでに
/// 開いていれば、そのウィンドウを最小化から戻して前に出す。読めなければ `フォルダ“{フォルダ名}”を開けませんでした。` の
/// ダイアログを、ウィンドウ `origin` のシート（なければアプリのダイアログ）で出す。
pub fn open_folder_at<R: Runtime>(app: &AppHandle<R>, chosen: &Path, origin: Option<&str>) {
    if let Err(e) = folders::resolve(chosen).and_then(|folder| show_folder(app, &folder)) {
        show_notice(app, origin, &folders::open_error_notice(chosen, &e));
    }
}

/// フォルダ `folder`（シンボリックリンクを解いた先。`folders::resolve`）を、新しいフォルダのウィンドウで開く。同じ
/// フォルダをすでに開いていれば、そのウィンドウを最小化から戻して前に出す。ウィンドウを作れなければ理由を返す。
pub fn show_folder<R: Runtime>(app: &AppHandle<R>, folder: &Path) -> std::io::Result<()> {
    let placement = app.state::<TabState>().lock().open_folder(folder);
    let label = placement.window().to_owned();
    if let FolderPlacement::Existing { .. } = placement
        && let Some(window) = app.get_webview_window(&label)
    {
        let shown = window
            .unminimize()
            .and_then(|()| window.show())
            .and_then(|()| window.set_focus());
        if let Err(e) = shown {
            eprintln!("{label} を前に出せない: {e}");
        }
        return Ok(());
    }
    match windows::build_document_window(app, &label, &folder_name(folder), FOLDER_WINDOW_SIZE) {
        Ok(_) => {
            tabs::refresh(app, &label);
            windows::close_start_window(app);
            Ok(())
        }
        Err(e) => {
            app.state::<TabState>().lock().remove_window(&label);
            Err(std::io::Error::other(e.to_string()))
        }
    }
}

/// メニューの「サイドバーを隠す」「サイドバーを表示」: 前にあるフォルダのウィンドウのサイドバーを隠す・出す。
/// 前にあるのがフォルダのウィンドウでなければ何もしない。
pub fn toggle_sidebar<R: Runtime>(app: &AppHandle<R>) {
    let Some(label) = front_document_label(app) else {
        return;
    };
    if app.state::<TabState>().folder(&label).is_none() {
        return;
    }
    let visible = app.state::<SidebarHidden>().toggle(&label);
    let _ = app.emit_to(label.as_str(), FOLDER_SIDEBAR, SidebarPayload { visible });
    tabs::update_menu(app, Some(&label));
}
