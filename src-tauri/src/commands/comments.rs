//! コメント（`docs/spec/comments.md` の「画面」）のコマンドとイベント。
//!
//! スレッドの操作と画面に送る形は `with_editor_core::comments` に置き、ここは IPC への橋渡しだけをする。エラーは
//! 本体の文（`CommentError` の表示。MCP のツールと同じ文）をそのまま返す。
//!
//! - 文書のウィンドウがタブの文書の ID で [`comments_connect`] を呼んだら、その文書のスレッド（解決済みを含む）を
//!   返す。この後にスレッドが変わったら（人とエージェントのどちらの操作も）、その文書のタブがあるウィンドウに
//!   [`COMMENT_CHANGED`] で送る（[`forward_comments`]）
//! - 画面で選んだ範囲は、画面の `Y.Doc` の `RelativePosition` の符号化で受け取る（[`comment_add`]。
//!   `docs/adr/2026-11-29-comment-ranges-as-relative-positions.md`）
//! - 文書のウィンドウは、選んでいるタブで「コメントを追加」を押せるか（文字を選んでいて、表で表示していない）を
//!   [`comment_target`] で知らせる。メニューの「編集」の「コメントを追加」は前にある文書のウィンドウのものに合わせる
//! - エディタを右クリックしたら、画面が [`editor_context_menu`] を呼び、macOS の標準のコンテキストメニュー
//!   （「カット」「コピー」「ペースト」・区切り・「コメントを追加」）を出す

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};
use with_editor_core::i18n::t;

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, Runtime, State, WebviewWindow,
    menu::{Menu, MenuItemBuilder, PredefinedMenuItem},
};
use tokio::sync::broadcast::error::RecvError;
use with_editor_core::{
    comments::{CommentNotice, ThreadPayload},
    server::McpServerController,
    sync::DocumentWindows,
};

use crate::{
    closing::front_document_label,
    menu::{EDITOR_ADD_COMMENT, add_comment_label},
    tabs::{self, TabState},
};

/// スレッドが変わったときに、その文書のタブがあるウィンドウに送るイベント。中身は [`DocumentThread`]。
pub const COMMENT_CHANGED: &str = "comment-changed";

/// [`COMMENT_CHANGED`] の中身。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentThread {
    pub document_id: String,
    pub thread: ThreadPayload,
}

/// 文書のウィンドウごとの、選んでいるタブで「コメントを追加」を押せるか（画面が [`comment_target`] で知らせる）。
#[derive(Debug, Default)]
pub struct CommentTargets(Mutex<HashMap<String, bool>>);

impl CommentTargets {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, bool>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// ウィンドウ `label` で押せるかを `enabled` にする。
    pub fn set(&self, label: &str, enabled: bool) {
        self.lock().insert(label.to_owned(), enabled);
    }

    /// ウィンドウ `label` で押せるか。知らされていなければ押せない。
    pub fn get(&self, label: &str) -> bool {
        self.lock().get(label).copied().unwrap_or(false)
    }

    /// 閉じたウィンドウ `label` を忘れる。
    pub fn remove(&self, label: &str) {
        self.lock().remove(label);
    }
}

/// 呼んだウィンドウに文書 `document_id` のタブがなければエラーの文。
fn check_tab<R: Runtime>(window: &WebviewWindow<R>, document_id: &str) -> Result<(), String> {
    if window
        .app_handle()
        .state::<TabState>()
        .window_of(document_id)
        .as_deref()
        != Some(window.label())
    {
        return Err(format!(
            "{} に文書 {document_id} のタブはありません",
            window.label()
        ));
    }
    Ok(())
}

/// 呼んだ文書のウィンドウに、タブの文書 `document_id` のスレッド（解決済みを含む）を返す。この後の変化は
/// [`COMMENT_CHANGED`] で届く。
#[tauri::command]
pub fn comments_connect<R: Runtime>(
    window: WebviewWindow<R>,
    document_windows: State<'_, DocumentWindows>,
    controller: State<'_, McpServerController>,
    document_id: String,
) -> Result<Vec<ThreadPayload>, String> {
    check_tab(&window, &document_id)?;
    let document = document_windows
        .document(&document_id)
        .ok_or_else(|| format!("文書 {document_id} はありません"))?;
    Ok(controller.mcp().comments().payloads(&document))
}

/// 人が文書 `document_id` の `start`〜`end`（画面の `Y.Doc` の `RelativePosition` の符号化）に、`text` を最初の
/// コメントとしてスレッドを作る。作ったスレッドを返す。
#[tauri::command]
pub fn comment_add<R: Runtime>(
    window: WebviewWindow<R>,
    document_windows: State<'_, DocumentWindows>,
    controller: State<'_, McpServerController>,
    document_id: String,
    start: Vec<u8>,
    end: Vec<u8>,
    text: String,
) -> Result<ThreadPayload, String> {
    check_tab(&window, &document_id)?;
    let document = document_windows
        .document(&document_id)
        .ok_or_else(|| format!("文書 {document_id} はありません"))?;
    let comments = controller.mcp().comments();
    let added = comments
        .add_human_at(&document, &start, &end, &text)
        .map_err(|e| e.to_string())?;
    comments
        .payload(&added.thread.thread_id)
        .map_err(|e| e.to_string())
}

/// 人が `thread_id` のスレッドに `text` を返信する（解決済みなら開き直す）。返信したあとのスレッドを返す。
#[tauri::command]
pub fn comment_reply(
    controller: State<'_, McpServerController>,
    thread_id: String,
    text: String,
) -> Result<ThreadPayload, String> {
    let comments = controller.mcp().comments();
    comments
        .reply_human(&thread_id, &text)
        .and_then(|_| comments.payload(&thread_id))
        .map_err(|e| e.to_string())
}

/// 人が `thread_id` のスレッドを解決する。解決したあとのスレッドを返す。
#[tauri::command]
pub fn comment_resolve(
    controller: State<'_, McpServerController>,
    thread_id: String,
) -> Result<ThreadPayload, String> {
    let comments = controller.mcp().comments();
    comments
        .resolve_human(&thread_id)
        .and_then(|_| comments.payload(&thread_id))
        .map_err(|e| e.to_string())
}

/// 人が「再び開く」で `thread_id` のスレッドを開き直す。開き直したあとのスレッドを返す。
#[tauri::command]
pub fn comment_reopen(
    controller: State<'_, McpServerController>,
    thread_id: String,
) -> Result<ThreadPayload, String> {
    let comments = controller.mcp().comments();
    comments
        .reopen_human(&thread_id)
        .and_then(|_| comments.payload(&thread_id))
        .map_err(|e| e.to_string())
}

/// 呼んだウィンドウの選んでいるタブで「コメントを追加」を押せるか（`enabled`）を受け取る。前にある文書の
/// ウィンドウなら、メニューの「編集」の「コメントを追加」をそれに合わせる。
#[tauri::command]
pub fn comment_target<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, enabled: bool) {
    app.state::<CommentTargets>().set(window.label(), enabled);
    let front = front_document_label(&app);
    if front.as_deref() == Some(window.label()) {
        tabs::update_menu(&app, front.as_deref());
    }
}

/// 呼んだウィンドウのポインタの位置に、エディタのコンテキストメニュー（「カット」「コピー」「ペースト」・区切り・
/// 「コメントを追加」）を出す。「コメントを追加」は `can_comment` のときだけ押せる。選ばれたら
/// [`crate::menu::handle_menu_event`] が前にある文書のウィンドウに `menu-add-comment` を送る。メニューを閉じるまで
/// 戻らない。
#[tauri::command]
pub async fn editor_context_menu<R: Runtime>(
    window: WebviewWindow<R>,
    can_comment: bool,
) -> Result<(), String> {
    let build = || -> tauri::Result<Menu<R>> {
        Menu::with_items(
            &window,
            &[
                &PredefinedMenuItem::cut(&window, Some(t("menu.edit.cut")))?,
                &PredefinedMenuItem::copy(&window, Some(t("menu.edit.copy")))?,
                &PredefinedMenuItem::paste(&window, Some(t("menu.edit.paste")))?,
                &PredefinedMenuItem::separator(&window)?,
                &MenuItemBuilder::with_id(EDITOR_ADD_COMMENT, add_comment_label())
                    .enabled(can_comment)
                    .build(&window)?,
            ],
        )
    };
    let menu = build().map_err(|e| format!("エディタのメニューを作れません: {e}"))?;
    window
        .popup_menu(&menu)
        .map_err(|e| format!("エディタのメニューを出せません: {e}"))
}

/// スレッドが変わるたびに、その文書のタブがあるウィンドウに [`COMMENT_CHANGED`] を送り続ける。
pub fn forward_comments<R: Runtime>(app: AppHandle<R>, controller: &McpServerController) {
    let mut receiver = controller.mcp().comments().subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            let payload = match receiver.recv().await {
                Ok(CommentNotice::Changed(payload)) => payload,
                Err(RecvError::Lagged(missed)) => {
                    eprintln!("スレッドの変化を {missed} 件送れなかった");
                    continue;
                }
                Err(RecvError::Closed) => break,
            };
            let document_id = payload.thread.document_id.clone();
            // 送れないのはウィンドウがないときだけで、次に開いたウィンドウはコマンドで取り直す。
            let Some(window) = app.state::<TabState>().window_of(&document_id) else {
                continue;
            };
            let event = DocumentThread {
                document_id,
                thread: payload,
            };
            let _ = app.emit_to(window.as_str(), COMMENT_CHANGED, event);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 押せるかはウィンドウごとで_知らされていなければ押せない() {
        let targets = CommentTargets::default();
        assert!(!targets.get("window-1"));
        targets.set("window-1", true);
        targets.set("window-2", false);
        assert!(targets.get("window-1"));
        assert!(!targets.get("window-2"));
        targets.remove("window-1");
        assert!(!targets.get("window-1"));
    }
}
