//! 文書のウィンドウ（`docs/spec/app.md` の「ウィンドウ」・`docs/spec/sync.md`）のコマンド。
//!
//! 同期のロジックは `with_editor_core::sync` に置き、ここは IPC への橋渡しだけをする
//! （`docs/adr/2026-11-28-window-sync-over-ipc.md`）。画面→本体は [`document_sync`] の本文にバイト列を
//! そのまま入れ、本体→画面は [`document_sync_connect`] で受け取った Channel でバイト列のまま送る。
//! どの文書かは、コマンドを呼んだウィンドウのラベルで決める。

use std::{path::Path, sync::Arc};

use serde::Serialize;
use tauri::{
    AppHandle, Manager, Runtime, State, WebviewWindow,
    ipc::{Channel, InvokeBody, InvokeResponseBody, Request},
};
use with_editor_core::{
    document::Registry,
    files::{CANNOT_CREATE_TITLE, CANNOT_OPEN_TITLE, Notice},
    sync::{DocumentWindows, OpenedWindow, SyncError},
};

use crate::{closing::Flushes, windows};

/// 画面に返す、ウィンドウの文書。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentWindowInfo {
    /// ファイル名。
    pub name: String,
    /// 絶対パス。
    pub path: String,
    /// 最後に書けなかったときの帯の文言（`保存できません: {理由}`）。書けていれば `None`。
    pub save_error: Option<String>,
    /// ファイルがなくなっている（「ファイルが見つかりません」の帯）。
    pub missing: bool,
    /// アプリの外で UTF-8 でない内容に変わった（その帯）。
    pub not_utf8: bool,
}

/// `path` の文書を登録簿に開き、文書のウィンドウを出す。すでにウィンドウがあれば前に出す。
/// 開けなかったときは、知らせのダイアログの本文を返す。
#[tauri::command]
pub fn open_document_window<R: Runtime>(app: AppHandle<R>, path: String) -> Result<(), String> {
    open_document_window_at(&app, Path::new(&path))
        .map(|_| ())
        .map_err(|notice| notice.body)
}

/// [`open_document_window`] の本体。メニューや起動のときからも呼ぶ。開いた（前に出した）ウィンドウを返す。
/// 開けなかったときは、知らせるダイアログ（題名 `開けません`）を返す。
pub fn open_document_window_at<R: Runtime>(
    app: &AppHandle<R>,
    path: &Path,
) -> Result<WebviewWindow<R>, Notice> {
    let opened = app
        .state::<DocumentWindows>()
        .open(&app.state::<Registry>(), path)
        .map_err(|e| e.notice())?;
    present(app, &opened).map_err(|e| Notice {
        title: CANNOT_OPEN_TITLE,
        body: format!("開けません: {e}"),
    })
}

/// 保存先を決める画面で決めた `chosen` に空のファイルを作り、文書のウィンドウを出す（`DocumentWindows::create`）。
/// そのパスの文書をすでに開いていれば、ファイルを空にせずそのウィンドウを前に出す。
/// 作れなかったときは、知らせるダイアログ（題名 `作れません`）を返す。
pub fn create_document_window_at<R: Runtime>(
    app: &AppHandle<R>,
    chosen: &Path,
) -> Result<WebviewWindow<R>, Notice> {
    let created = app
        .state::<DocumentWindows>()
        .create(&app.state::<Registry>(), chosen)
        .map_err(|e| e.notice())?;
    present(app, &created).map_err(|e| Notice {
        title: CANNOT_CREATE_TITLE,
        body: format!("作れません: {e}"),
    })
}

/// 開いた文書のウィンドウを出す。すでにあれば最小化から戻して前に出す。出したら開始ウィンドウを閉じる。
fn present<R: Runtime>(
    app: &AppHandle<R>,
    opened: &OpenedWindow,
) -> tauri::Result<WebviewWindow<R>> {
    let window = match app.get_webview_window(&opened.label) {
        Some(window) => {
            window.unminimize()?;
            window.show()?;
            window.set_focus()?;
            window
        }
        None => match windows::build_document_window(app, &opened.label, &opened.document.name()) {
            Ok(window) => window,
            Err(e) => {
                // ウィンドウを出せなかった文書は開いたままにしない。
                app.state::<DocumentWindows>()
                    .close(&app.state::<Registry>(), &opened.label);
                return Err(e);
            }
        },
    };
    windows::close_start_window(app);
    Ok(window)
}

/// 呼んだ文書のウィンドウを正本の同期の窓口につなぐ（つなぎ直すときも呼ぶ）。正本の更新と同期の返事は
/// `channel` にバイト列で届く。ウィンドウの文書を返す。
#[tauri::command]
pub fn document_sync_connect<R: Runtime>(
    window: WebviewWindow<R>,
    document_windows: State<'_, DocumentWindows>,
    channel: Channel<InvokeResponseBody>,
) -> Result<DocumentWindowInfo, String> {
    let label = window.label().to_owned();
    let send = Arc::new(move |bytes: Vec<u8>| {
        // 送れないのはウィンドウが閉じたときだけで、閉じたら窓口も外す。
        if let Err(e) = channel.send(InvokeResponseBody::Raw(bytes)) {
            eprintln!("{label} に同期のデータを送れない: {e}");
        }
    });
    let document = document_windows
        .connect(window.label(), send)
        .map_err(|e| e.to_string())?;
    let status = document_windows
        .save_status(window.label())
        .unwrap_or_default();
    Ok(DocumentWindowInfo {
        name: document.name(),
        path: document.path().to_string_lossy().into_owned(),
        save_error: status.error,
        missing: status.missing,
        not_utf8: status.not_utf8,
    })
}

/// 呼んだ文書のウィンドウから、y-sync のメッセージ 1 つ（本文のバイト列）を受け取る。
/// 読めないメッセージや正本に入れられない更新は記録に残し、ウィンドウに SyncStep1 を送ってやり直させる（失敗にはしない）。
#[tauri::command]
pub fn document_sync<R: Runtime>(
    window: WebviewWindow<R>,
    document_windows: State<'_, DocumentWindows>,
    request: Request<'_>,
) -> Result<(), String> {
    let InvokeBody::Raw(message) = request.body() else {
        return Err("同期のデータはバイト列で送ってください".into());
    };
    match document_windows.receive(window.label(), message) {
        Ok(()) => Ok(()),
        Err(e @ SyncError::Malformed(_)) => {
            eprintln!("{}: {e}", window.label());
            Ok(())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// 呼んだ文書のウィンドウの文書を、元の場所に保存する（帯の「元の場所に保存」。メニューの「保存」と同じ）。
#[tauri::command]
pub fn document_save_in_place<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) {
    crate::closing::save(&app, window.label().to_owned());
}

/// 呼んだ文書のウィンドウの文書を、送り切らせてから、保存先を決める画面で決めた場所に保存する（帯の「別の場所に保存」）。
/// 画面を出したらすぐに戻る。
#[tauri::command]
pub fn document_save_as<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) {
    let label = window.label().to_owned();
    crate::closing::flush_then(&app, vec![label.clone()], move |app| {
        crate::files::save_as(app, label);
    });
}

/// 呼んだ文書のウィンドウが、閉じる・保存・終了の前に、まだ本体に送っていない変更を送り切った
/// （`crate::closing::DOCUMENT_FLUSH` への返事）。
#[tauri::command]
pub fn document_flushed<R: Runtime>(window: WebviewWindow<R>, flushes: State<'_, Flushes>) {
    flushes.done(window.label());
}
