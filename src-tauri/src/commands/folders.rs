//! フォルダを開く・サイドバーの一覧（`docs/spec/folders.md`）のコマンド。開始ウィンドウの「フォルダを開く」と、
//! フォルダのウィンドウのサイドバーから呼ぶ。
//!
//! サイドバーのコマンドは、呼んだウィンドウがフォルダのウィンドウで、渡したパスがその開いたフォルダの中を `..` を
//! 通らずにたどったものでなければ断る（画面から開いたフォルダの外を読ませない）。

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};
use with_editor_core::{
    document::Registry,
    files::cannot_open_notice,
    folders::{self, Entry},
    sync::DocumentWindows,
};

use crate::{
    commands::document::present_in, files::show_notice, folders::FolderWatches, tabs::TabState,
};

/// フォルダを選ぶ画面を出す（メニューの「フォルダを開く…」と同じ）。開けなかったことは呼んだウィンドウ（開始
/// ウィンドウ）のシートで知らせる。
#[tauri::command]
pub fn open_folder_dialog<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) {
    crate::folders::open_folder(&app, Some(window.label().to_owned()));
}

/// [`folder_list`] で読めなかった理由。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderListError {
    /// フォルダがない（開いたフォルダそのものなら `フォルダが見つかりません` を出す）。
    pub not_found: bool,
    /// OS のエラーの文。
    pub message: String,
}

impl FolderListError {
    fn refused(message: String) -> Self {
        Self {
            not_found: false,
            message,
        }
    }
}

/// 呼んだフォルダのウィンドウの開いたフォルダ。パス `path` がその中をたどったものでなければ断る。
fn root_for<R: Runtime>(window: &WebviewWindow<R>, path: &Path) -> Result<PathBuf, String> {
    let root = window
        .state::<TabState>()
        .folder(window.label())
        .ok_or_else(|| format!("{} はフォルダのウィンドウではありません", window.label()))?;
    if !folders::is_within(&root, path) {
        return Err(format!(
            "{} は開いたフォルダの中ではありません",
            path.display()
        ));
    }
    Ok(root)
}

/// 呼んだフォルダのウィンドウの開いたフォルダの中のフォルダ `path`（たどったパス）の中身を、出すものだけ並べて返す
/// （行を開いたとき・中が変わったと知らされたとき）。
#[tauri::command]
pub fn folder_list<R: Runtime>(
    window: WebviewWindow<R>,
    path: String,
) -> Result<Vec<Entry>, FolderListError> {
    let path = PathBuf::from(path);
    root_for(&window, &path).map_err(FolderListError::refused)?;
    folders::list(&path).map_err(|e| FolderListError {
        not_found: e.kind() == std::io::ErrorKind::NotFound,
        message: e.to_string(),
    })
}

/// 呼んだフォルダのウィンドウの見えている開いたフォルダ（たどったパス）を `paths` にする。開いたフォルダそのものと
/// これらだけを、それぞれ中のフォルダを含めずに監視する（外れたフォルダの監視はやめる）。
#[tauri::command]
pub fn folder_watch<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    paths: Vec<String>,
) -> Result<(), String> {
    let root = app
        .state::<TabState>()
        .folder(window.label())
        .ok_or_else(|| format!("{} はフォルダのウィンドウではありません", window.label()))?;
    let dirs: Vec<PathBuf> = paths
        .into_iter()
        .map(PathBuf::from)
        .filter(|dir| folders::is_within(&root, dir))
        .collect();
    // 見えている開いたフォルダは、ウィンドウの記録の開いた行にもする（docs/spec/app.md の「ウィンドウの記録」）。
    let expanded = dirs
        .iter()
        .filter(|dir| *dir != &root)
        .filter_map(|dir| dir.to_str().map(str::to_owned))
        .collect();
    app.state::<crate::relaunch::SessionState>()
        .set_expanded(window.label(), expanded);
    app.state::<FolderWatches>()
        .set(&app, window.label(), &root, dirs);
    Ok(())
}

/// 呼んだフォルダのウィンドウのサイドバーで押したファイル `path`（たどったパス）を、そのウィンドウの新しいタブで
/// 開く（すでにほかのタブで開いていれば、そのタブを選んでそのウィンドウを前に出す）。開けなければ、そのフォルダの
/// ウィンドウのシートでダイアログを出す。
#[tauri::command]
pub fn folder_open_file<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    path: String,
) -> Result<(), String> {
    let path = PathBuf::from(path);
    root_for(&window, &path)?;
    let opened = match app
        .state::<DocumentWindows>()
        .open(&app.state::<Registry>(), &path)
    {
        Ok(opened) => opened,
        Err(e) => {
            show_notice(&app, Some(window.label()), &e.notice());
            return Ok(());
        }
    };
    match present_in(&app, Some(window.label()), &opened) {
        Ok(_) => crate::recent::record_document(&app, &opened.document),
        Err(e) => show_notice(
            &app,
            Some(window.label()),
            &cannot_open_notice(&path, e.to_string()),
        ),
    }
    Ok(())
}
