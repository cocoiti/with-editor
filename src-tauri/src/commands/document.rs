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
    sync::{DocumentWindows, SyncError},
};

use crate::windows;

/// 画面に返す、ウィンドウの文書。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentWindowInfo {
    /// ファイル名。
    pub name: String,
    /// 絶対パス。
    pub path: String,
}

/// `path` の文書を登録簿に開き、文書のウィンドウを出す。すでにウィンドウがあれば前に出す。
#[tauri::command]
pub fn open_document_window<R: Runtime>(app: AppHandle<R>, path: String) -> Result<(), String> {
    open_document_window_at(&app, Path::new(&path))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// [`open_document_window`] の本体。メニューや起動のときからも呼ぶ。開いた（前に出した）ウィンドウを返す。
pub fn open_document_window_at<R: Runtime>(
    app: &AppHandle<R>,
    path: &Path,
) -> Result<WebviewWindow<R>, Box<dyn std::error::Error>> {
    let registry = app.state::<Registry>();
    let document_windows = app.state::<DocumentWindows>();
    let opened = document_windows.open(&registry, path)?;
    if let Some(window) = app.get_webview_window(&opened.label) {
        window.unminimize()?;
        window.show()?;
        window.set_focus()?;
        return Ok(window);
    }
    match windows::build_document_window(app, &opened.label, opened.document.name()) {
        Ok(window) => Ok(window),
        Err(e) => {
            // ウィンドウを出せなかった文書は開いたままにしない。
            document_windows.close(&registry, &opened.label);
            Err(e.into())
        }
    }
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
    Ok(DocumentWindowInfo {
        name: document.name().to_owned(),
        path: document.path().to_string_lossy().into_owned(),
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
