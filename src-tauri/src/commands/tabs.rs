//! 文書のウィンドウのタブ（`docs/spec/app.md` の「タブ」）のコマンド。タブを押す・閉じるボタン・中ボタン、
//! Cmd+1〜Cmd+9・Cmd+Shift+]・Cmd+Shift+[ は画面が受け取り、ここを呼ぶ。並びと選んでいるタブは本体が持ち
//! （`crate::tabs`）、変えたら画面に `document-tabs` で送る。どれも呼んだウィンドウのタブだけに効く。

use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use crate::{
    closing::front_document_label,
    menu::{PreviewMode, ViewMode},
    tabs::{self, PreviewModes, TabState, TabsPayload, ViewModes},
};

/// 呼んだウィンドウのタブ。画面は読み込んだときに呼び、そのあとはイベントで受け取る。
#[tauri::command]
pub fn document_window_tabs<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
) -> Result<TabsPayload, String> {
    tabs::payload(&app, window.label())
        .ok_or_else(|| format!("文書のウィンドウ {} はありません", window.label()))
}

/// 呼んだウィンドウの、文書 `document_id` のタブを選ぶ（タブを押す）。
#[tauri::command]
pub fn tab_select<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    document_id: String,
) -> Result<(), String> {
    let state = app.state::<TabState>();
    if state.window_of(&document_id).as_deref() != Some(window.label()) {
        return Err(format!(
            "{} に文書 {document_id} のタブはありません",
            window.label()
        ));
    }
    state.lock().select(&document_id);
    tabs::refresh(&app, window.label());
    Ok(())
}

/// 呼んだウィンドウの、左から `number` 番目（1〜8。9 はいちばん右）のタブを選ぶ（Cmd+1〜Cmd+9）。なければ何もしない。
#[tauri::command]
pub fn tab_select_number<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, number: usize) {
    let selected = app
        .state::<TabState>()
        .lock()
        .select_number(window.label(), number);
    if selected {
        tabs::refresh(&app, window.label());
    }
}

/// 呼んだウィンドウで、`forward` なら右の、そうでなければ左のタブを選ぶ（Cmd+Shift+]・Cmd+Shift+[）。
#[tauri::command]
pub fn tab_step<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, forward: bool) {
    let stepped = app.state::<TabState>().lock().step(window.label(), forward);
    if stepped {
        tabs::refresh(&app, window.label());
    }
}

/// 呼んだウィンドウの、文書 `document_id` のタブを閉じる（閉じるボタン・中ボタン）。手順は「タブを閉じる」と同じ。
#[tauri::command]
pub fn tab_close<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    document_id: String,
) -> Result<(), String> {
    if app.state::<TabState>().window_of(&document_id).as_deref() != Some(window.label()) {
        return Err(format!(
            "{} に文書 {document_id} のタブはありません",
            window.label()
        ));
    }
    crate::closing::request_close_tab(&app, document_id);
    Ok(())
}

/// 呼んだウィンドウの選んでいるタブの出し方（表の文書でなければ `None`）を受け取る。前にある文書のウィンドウなら、
/// メニューの「表で表示」「テキストで表示」をそれに合わせる（docs/spec/table.md）。
#[tauri::command]
pub fn document_view_mode<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    mode: Option<ViewMode>,
) {
    app.state::<ViewModes>().set(window.label(), mode);
    let front = front_document_label(&app);
    if front.as_deref() == Some(window.label()) {
        tabs::update_menu(&app, front.as_deref());
    }
}

/// 呼んだウィンドウの選んでいるタブのプレビューの出し方（Markdown の文書でなければ `None`）を受け取る。前にある
/// 文書のウィンドウなら、メニューの「プレビューを横に表示」「プレビューだけを表示」をそれに合わせる
/// （docs/spec/preview.md）。
#[tauri::command]
pub fn document_preview_mode<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    mode: Option<PreviewMode>,
) {
    app.state::<PreviewModes>().set(window.label(), mode);
    let front = front_document_label(&app);
    if front.as_deref() == Some(window.label()) {
        tabs::update_menu(&app, front.as_deref());
    }
}
