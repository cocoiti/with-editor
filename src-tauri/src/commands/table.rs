//! 表の文書（`docs/spec/table.md` の「行・列の挿入と削除」）のコマンド。行の番号・列の見出しを右クリックしたら、
//! 画面が [`table_context_menu`] を呼び、macOS の標準のコンテキストメニューを出す。選ばれた項目は
//! [`crate::menu::handle_menu_event`] が前にある文書のウィンドウに [`crate::menu::TABLE_CONTEXT_MENU`] で送る
//! （docs/adr/2026-11-29-table-context-menu-native.md）。項目と押せるか・選んだときの操作は画面が決める。

use serde::Deserialize;
use tauri::{
    Runtime, WebviewWindow,
    menu::{Menu, MenuItemBuilder, PredefinedMenuItem},
};

use crate::menu::table_context_item_id;

/// メニューの 1 つの項目（画面の `ContextMenuItem`）。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextMenuItem {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    /// 項目の前に区切りを置くか。
    #[serde(default)]
    pub separator_before: bool,
}

/// 呼んだウィンドウのポインタの位置に、`items` のコンテキストメニューを出す。メニューを閉じるまで戻らない。
#[tauri::command]
pub async fn table_context_menu<R: Runtime>(
    window: WebviewWindow<R>,
    items: Vec<ContextMenuItem>,
) -> Result<(), String> {
    let build = || -> tauri::Result<Menu<R>> {
        let menu = Menu::new(&window)?;
        for item in &items {
            if item.separator_before {
                menu.append(&PredefinedMenuItem::separator(&window)?)?;
            }
            menu.append(
                &MenuItemBuilder::with_id(table_context_item_id(&item.id), &item.label)
                    .enabled(item.enabled)
                    .build(&window)?,
            )?;
        }
        Ok(menu)
    };
    let menu = build().map_err(|e| format!("表のメニューを作れません: {e}"))?;
    window
        .popup_menu(&menu)
        .map_err(|e| format!("表のメニューを出せません: {e}"))
}
