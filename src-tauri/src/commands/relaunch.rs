//! 終了のときのウィンドウを次の起動で開き直すこと（`docs/spec/app.md` の「ウィンドウの復元」）のコマンド。文書のウィンドウの
//! 画面が、記録に書く表示の状態を知らせ（[`window_session_state`]）、開き直したウィンドウで戻す表示の状態を取る
//! （[`window_restore_state`]）。

use std::collections::HashMap;

use serde::Deserialize;
use tauri::{Manager, Runtime, WebviewWindow};
use with_editor_core::{relaunch::RightPane, settings::ChatPanelSettings};

use crate::{
    relaunch::{SessionState, TabScreen, WindowRestore},
    tabs::TabState,
};

/// [`window_session_state`] で画面が知らせる 1 つのタブ。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabScreenState {
    pub document_id: String,
    #[serde(flatten)]
    pub screen: TabScreen,
}

/// 呼んだ文書のウィンドウの表示の状態（タブごとのカーソル・スクロール・出し方、右の欄、サイドバーの幅、チャットの欄）を
/// 受け取る。
/// 1 秒後にウィンドウの記録を書く。ほかのウィンドウのタブの文書は捨てる。
#[tauri::command]
pub fn window_session_state<R: Runtime>(
    window: WebviewWindow<R>,
    tabs: Vec<TabScreenState>,
    right_pane: Option<RightPane>,
    sidebar_width: Option<f64>,
    chat_panel: Option<ChatPanelSettings>,
) -> Result<(), String> {
    let label = window.label();
    let owned: Vec<String> = window
        .state::<TabState>()
        .lock()
        .window(label)
        .map(|w| w.tabs().to_vec())
        .ok_or_else(|| format!("文書のウィンドウ {label} はありません"))?;
    let tabs: HashMap<String, TabScreen> = tabs
        .into_iter()
        .filter(|tab| owned.contains(&tab.document_id))
        .map(|tab| (tab.document_id, tab.screen))
        .collect();
    window.state::<SessionState>().set_screen(
        label,
        tabs,
        right_pane,
        sidebar_width,
        chat_panel.map(ChatPanelSettings::clamped),
    );
    Ok(())
}

/// 呼んだ文書のウィンドウを起動のときに開き直したなら、画面に戻す表示の状態（1 回だけ返す）。開き直したのでなければ
/// `None`。
#[tauri::command]
pub fn window_restore_state<R: Runtime>(window: WebviewWindow<R>) -> Option<WindowRestore> {
    window.state::<SessionState>().take_pending(window.label())
}
