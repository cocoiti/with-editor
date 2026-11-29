//! Markdown のプレビューの中のリンクと画像（`docs/spec/preview.md` の「リンクと画像」）のコマンド。
//!
//! 画面はリンク・画像の行き先を書いたままの文字で渡す。パスの解き方と確かめは `with_editor_core::preview` に置く。
//! 手元の画像は本体が画像の拡張子と大きさを確かめてから読み、中身をバイト列のまま返す（画面は Blob の URL で出す。
//! 画面にファイルを読む権限は与えない。`docs/adr/2026-11-29-preview-local-images-via-backend.md`）。
//! 既定のアプリで開くリンク（`http:`・`https:`・`mailto:`）は、画面が opener のプラグインで開く。

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, WebviewWindow, ipc::Response};
use with_editor_core::{
    document::{OpenError, Registry},
    files::{CANNOT_OPEN_TITLE, Notice},
    preview::{self, LinkError},
    sync::DocumentWindows,
};

use crate::{
    commands::document::{check_tab, present_in},
    files::show_notice,
};

/// 呼んだウィンドウのタブの文書 `document_id` の、シンボリックリンクを解いた先のパス。名称未設定の文書は `None`
/// （文書のフォルダがないので、相対パスを解かない）。
fn document_path<R: Runtime>(
    window: &WebviewWindow<R>,
    document_id: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    check_tab(window, document_id)?;
    window
        .state::<DocumentWindows>()
        .document(document_id)
        .map(|document| document.path())
        .ok_or_else(|| format!("文書 {document_id} はありません"))
}

/// 呼んだウィンドウのタブの文書 `document_id` のプレビューの手元の画像 `target`（書いたままの行き先）の中身を
/// バイト列で返す。出せないときは理由の名前（[`preview::ImageError::code`]）で失敗する。
#[tauri::command]
pub async fn preview_image<R: Runtime>(
    window: WebviewWindow<R>,
    document_id: String,
    target: String,
) -> Result<Response, String> {
    let path = document_path(&window, &document_id)?;
    // 20 MB までのファイルを読むので、画面のスレッドを止めないよう別のスレッドで読む。
    tauri::async_runtime::spawn_blocking(move || preview::read_image(path.as_deref(), &target))
        .await
        .map_err(|e| e.to_string())?
        .map(Response::new)
        .map_err(|e| e.code().to_owned())
}

/// ファイルへのパスのリンクを押した結果。知らせの文は画面が作る。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LinkOutcome {
    /// 呼んだウィンドウにタブで開いた（すでに開いていたタブを選んだ）。
    Opened,
    /// 解いた先にファイルもフォルダもない。
    NotFound,
    /// バイナリのファイル・フォルダ・普通のファイルでないもの（デバイスなど）。`name` はファイル名。
    NotOpenable { name: String },
    /// 読めない・文字コードを判別できないので、Cmd+O と同じダイアログを出した。
    Dialog,
}

/// 呼んだウィンドウのタブの文書 `document_id` のプレビューで、ファイルへのパスのリンク `target`（書いたままの
/// 行き先）を押した。解いた先がバイナリでないファイルなら、呼んだウィンドウに Cmd+O と同じくタブで開く。
#[tauri::command]
pub fn preview_open_link<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    document_id: String,
    target: String,
) -> Result<LinkOutcome, String> {
    let path = document_path(&window, &document_id)?;
    let file = match preview::link_target(path.as_deref(), &target) {
        Ok(file) => file,
        Err(LinkError::NotFound) => return Ok(LinkOutcome::NotFound),
        Err(LinkError::NotAFile { name }) => return Ok(LinkOutcome::NotOpenable { name }),
    };
    let opened = match app
        .state::<DocumentWindows>()
        .open(&app.state::<Registry>(), &file)
    {
        Ok(opened) => opened,
        Err(OpenError::Binary { .. }) => {
            return Ok(LinkOutcome::NotOpenable {
                name: preview::file_name(&file),
            });
        }
        Err(e) => {
            show_notice(&app, &e.notice());
            return Ok(LinkOutcome::Dialog);
        }
    };
    if let Err(e) = present_in(&app, Some(window.label()), &opened) {
        show_notice(
            &app,
            &Notice {
                title: CANNOT_OPEN_TITLE,
                body: format!("開けません: {e}"),
            },
        );
        return Ok(LinkOutcome::Dialog);
    }
    crate::recent::record_document(&app, &opened.document);
    Ok(LinkOutcome::Opened)
}
