//! アプリのメニュー（`docs/spec/app.md` の「メニュー」）。
//!
//! 最上位は「with-editor」「ファイル」「編集」「表示」「ウィンドウ」の順。後の Issue は、それぞれの
//! 組み立ての関数（`file_menu` など）に項目を足し、[`handle_menu_event`] に選ばれたときの処理を足す。
//!
//! 「取り消す」「やり直す」は OS の既定の項目にせず、前にある文書のウィンドウに [`MENU_UNDO`]・
//! [`MENU_REDO`] を送る。OS の取り消しは画面の `Y.UndoManager`（人間の編集だけを戻す）を通らないため。画面は
//! 受け取ったイベントを選んでいるタブの文書に効かせる。「ファイル」の「タブを閉じる」「保存」も選んでいるタブの
//! 文書に、「ウィンドウを閉じる」はウィンドウのすべてのタブに効く。
//! 「カット」「コピー」「ペースト」「すべてを選択」は OS の既定の項目（ないと WebView で Cmd+C などが効かない）。

use tauri::{
    AppHandle, Emitter, Manager, Runtime,
    menu::{Menu, MenuEvent, MenuItemBuilder, PredefinedMenuItem, Submenu, SubmenuBuilder},
};

use crate::{
    closing::{front_document, front_document_label},
    tabs::{self, TabState},
    windows::AppWindow,
};

/// 項目の ID。
pub mod id {
    pub const NEW_FILE: &str = "new-file";
    pub const OPEN_FILE: &str = "open-file";
    pub const CLOSE_TAB: &str = "close-tab";
    pub const CLOSE_WINDOW: &str = "close-window";
    pub const SAVE: &str = "save";
    pub const SETTINGS: &str = "settings";
    pub const CONNECTION: &str = "connection";
    pub const QUIT: &str = "quit";
    pub const UNDO: &str = "undo";
    pub const REDO: &str = "redo";
    pub const AGENT_EDITS: &str = "agent-edits";
    pub const NEXT_TAB: &str = "next-tab";
    pub const PREVIOUS_TAB: &str = "previous-tab";
}

/// 前にある文書のウィンドウに送る、「取り消す」が選ばれたことのイベント。
pub const MENU_UNDO: &str = "menu-undo";
/// 前にある文書のウィンドウに送る、「やり直す」が選ばれたことのイベント。
pub const MENU_REDO: &str = "menu-redo";

/// 前にある文書のウィンドウに送る、「エージェントの編集」が選ばれたことのイベント（右の欄の一覧を出す・隠す）。
pub const MENU_AGENT_EDITS: &str = "menu-agent-edits";

/// 「表示」の項目（名前, ID, ショートカット）。前にある文書のウィンドウに効く（docs/spec/agent-edits.md の「編集の一覧」）。
pub const VIEW_ITEMS: [(&str, &str, &str); 1] =
    [("エージェントの編集", id::AGENT_EDITS, "CmdOrCtrl+Shift+E")];

/// 最上位のメニューの名前（並びの順）。
pub const TOP_LEVEL: [&str; 5] = ["with-editor", "ファイル", "編集", "表示", "ウィンドウ"];

/// アプリのメニューを組み立てる。
pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let [app_name, file, edit, view, window] = TOP_LEVEL;
    Menu::with_items(
        app,
        &[
            &app_menu(app, app_name)?,
            &file_menu(app, file)?,
            &edit_menu(app, edit)?,
            &view_menu(app, view)?,
            &window_menu(app, window)?,
        ],
    )
}

fn app_menu<R: Runtime>(app: &AppHandle<R>, name: &str) -> tauri::Result<Submenu<R>> {
    SubmenuBuilder::new(app, name)
        .item(
            &MenuItemBuilder::with_id(id::SETTINGS, "設定…")
                .accelerator("CmdOrCtrl+,")
                .build(app)?,
        )
        .item(&MenuItemBuilder::with_id(id::CONNECTION, "MCP の接続情報").build(app)?)
        .separator()
        // 終了の前に未保存を確かめる処理（docs/spec/app.md の「起動と終了」）を挟めるよう、OS の既定の項目にしない。
        .item(
            &MenuItemBuilder::with_id(id::QUIT, "with-editor を終了")
                .accelerator("CmdOrCtrl+Q")
                .build(app)?,
        )
        .build()
}

/// 「ファイル」の先頭の項目（名前, ID, ショートカット）。この順に並べる（docs/spec/files.md）。
pub const FILE_ITEMS: [(&str, &str, &str); 2] = [
    ("新規作成", id::NEW_FILE, "CmdOrCtrl+N"),
    ("開く…", id::OPEN_FILE, "CmdOrCtrl+O"),
];

/// 「ファイル」の、区切りのあとの文書の項目（名前, ID, ショートカット）。この順に並べる（docs/spec/files.md）。
/// 前にある文書のウィンドウ（「タブを閉じる」「保存」はその選んでいるタブの文書）に効く。
pub const DOCUMENT_ITEMS: [(&str, &str, &str); 3] = [
    ("タブを閉じる", id::CLOSE_TAB, "CmdOrCtrl+W"),
    ("ウィンドウを閉じる", id::CLOSE_WINDOW, "CmdOrCtrl+Shift+W"),
    ("保存", id::SAVE, "CmdOrCtrl+S"),
];

/// 「ウィンドウ」の先頭のタブの項目（名前, ID, ショートカット）。この順に並べる（docs/spec/app.md の「メニュー」）。
/// Cmd+Shift+]・Cmd+Shift+[ でも同じ動きにする（画面がキーを受け取る）。
pub const TAB_ITEMS: [(&str, &str, &str); 2] = [
    ("次のタブを表示", id::NEXT_TAB, "Ctrl+Tab"),
    ("前のタブを表示", id::PREVIOUS_TAB, "Ctrl+Shift+Tab"),
];

/// 「新規作成」「開く…」・区切り・「タブを閉じる」「ウィンドウを閉じる」「保存」の順に置く（docs/spec/files.md）。
fn file_menu<R: Runtime>(app: &AppHandle<R>, name: &str) -> tauri::Result<Submenu<R>> {
    let item = |(text, item_id, accelerator): (&str, &str, &str)| {
        MenuItemBuilder::with_id(item_id, text)
            .accelerator(accelerator)
            .build(app)
    };
    let mut menu = SubmenuBuilder::new(app, name);
    for entry in FILE_ITEMS {
        menu = menu.item(&item(entry)?);
    }
    menu = menu.separator();
    for entry in DOCUMENT_ITEMS {
        menu = menu.item(&item(entry)?);
    }
    menu.build()
}

fn edit_menu<R: Runtime>(app: &AppHandle<R>, name: &str) -> tauri::Result<Submenu<R>> {
    SubmenuBuilder::new(app, name)
        .item(
            &MenuItemBuilder::with_id(id::UNDO, "取り消す")
                .accelerator("CmdOrCtrl+Z")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id(id::REDO, "やり直す")
                .accelerator("CmdOrCtrl+Shift+Z")
                .build(app)?,
        )
        .separator()
        .item(&PredefinedMenuItem::cut(app, Some("カット"))?)
        .item(&PredefinedMenuItem::copy(app, Some("コピー"))?)
        .item(&PredefinedMenuItem::paste(app, Some("ペースト"))?)
        .item(&PredefinedMenuItem::select_all(app, Some("すべてを選択"))?)
        .build()
}

/// 文書の表示の項目を置く（docs/spec/agent-edits.md の「エージェントの編集」など）。
fn view_menu<R: Runtime>(app: &AppHandle<R>, name: &str) -> tauri::Result<Submenu<R>> {
    let mut menu = SubmenuBuilder::new(app, name);
    for (text, item_id, accelerator) in VIEW_ITEMS {
        menu = menu.item(
            &MenuItemBuilder::with_id(item_id, text)
                .accelerator(accelerator)
                .build(app)?,
        );
    }
    menu.build()
}

/// 先頭に「次のタブを表示」「前のタブを表示」、区切りのあとに macOS の既定の項目を置く。タブの項目は、前にある
/// 文書のウィンドウにタブが 2 つ以上あるときだけ押せる（[`set_tab_items_enabled`]）。開いたときは押せない。
fn window_menu<R: Runtime>(app: &AppHandle<R>, name: &str) -> tauri::Result<Submenu<R>> {
    let mut menu = SubmenuBuilder::new(app, name);
    for (text, item_id, accelerator) in TAB_ITEMS {
        menu = menu.item(
            &MenuItemBuilder::with_id(item_id, text)
                .accelerator(accelerator)
                .enabled(false)
                .build(app)?,
        );
    }
    menu.separator()
        .item(&PredefinedMenuItem::minimize(app, Some("しまう"))?)
        .item(&PredefinedMenuItem::maximize(app, Some("拡大／縮小"))?)
        .separator()
        .item(&PredefinedMenuItem::bring_all_to_front(
            app,
            Some("すべてを手前に移動"),
        )?)
        .build()
}

/// 選ばれた項目の処理。
pub fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    match event.id().as_ref() {
        id::SETTINGS => show(app, AppWindow::Settings),
        id::CONNECTION => show(app, AppWindow::Connection),
        // 終了の前に未保存を確かめる（docs/spec/app.md の「起動と終了」）。
        id::QUIT => crate::closing::request_quit(app),
        id::NEW_FILE => crate::files::new_file(app),
        id::OPEN_FILE => crate::files::open_file(app),
        id::UNDO => send_to_front_document(app, MENU_UNDO),
        id::REDO => send_to_front_document(app, MENU_REDO),
        id::AGENT_EDITS => send_to_front_document(app, MENU_AGENT_EDITS),
        id::CLOSE_TAB => {
            if let Some(document) = front_document(app) {
                crate::closing::request_close_tab(app, document);
            }
        }
        id::CLOSE_WINDOW => {
            if let Some(label) = front_document_label(app) {
                crate::closing::request_close_window(app, label);
            }
        }
        id::SAVE => {
            if let Some(document) = front_document(app) {
                crate::closing::save(app, document);
            }
        }
        id::NEXT_TAB => step_tab(app, true),
        id::PREVIOUS_TAB => step_tab(app, false),
        _ => {}
    }
}

fn show<R: Runtime>(app: &AppHandle<R>, window: AppWindow) {
    if let Err(e) = window.show(app) {
        eprintln!("{} のウィンドウを開けない: {e}", window.label());
    }
}

/// 前にある文書のウィンドウで、右（`forward`）・左のタブを選ぶ。
fn step_tab<R: Runtime>(app: &AppHandle<R>, forward: bool) {
    let Some(label) = front_document_label(app) else {
        return;
    };
    // ロックは選び直すまでにして、出し直す（ロックを取り直す）前に外す。
    let stepped = app.state::<TabState>().lock().step(&label, forward);
    if stepped {
        tabs::refresh(app, &label);
    }
}

/// 「次のタブを表示」「前のタブを表示」を押せるようにする・押せなくする。
pub fn set_tab_items_enabled<R: Runtime>(app: &AppHandle<R>, enabled: bool) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        for (_, item_id, _) in TAB_ITEMS {
            if let Some(item) = submenu.get(item_id)
                && let Some(item) = item.as_menuitem()
                && let Err(e) = item.set_enabled(enabled)
            {
                eprintln!("{item_id} を切り替えられない: {e}");
            }
        }
    }
}

/// 前にある（フォーカスのある）文書のウィンドウにだけ `event` を送る。なければ何もしない。
fn send_to_front_document<R: Runtime>(app: &AppHandle<R>, event: &str) {
    if let Some(label) = front_document_label(app) {
        let _ = app.emit_to(label.as_str(), event, ());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 最上位のメニューは_spec_の順に並ぶ() {
        assert_eq!(
            TOP_LEVEL,
            ["with-editor", "ファイル", "編集", "表示", "ウィンドウ"]
        );
    }

    #[test]
    fn ファイルの先頭は新規作成と開く() {
        let items: Vec<_> = FILE_ITEMS.iter().map(|(t, _, a)| (*t, *a)).collect();
        assert_eq!(
            items,
            [("新規作成", "CmdOrCtrl+N"), ("開く…", "CmdOrCtrl+O")]
        );
    }

    #[test]
    fn 開くのあとに区切りとタブを閉じる_ウィンドウを閉じる_保存が並ぶ() {
        let items: Vec<_> = DOCUMENT_ITEMS.iter().map(|(t, _, a)| (*t, *a)).collect();
        assert_eq!(
            items,
            [
                ("タブを閉じる", "CmdOrCtrl+W"),
                ("ウィンドウを閉じる", "CmdOrCtrl+Shift+W"),
                ("保存", "CmdOrCtrl+S")
            ]
        );
    }

    #[test]
    fn ウィンドウの先頭は次のタブと前のタブ() {
        let items: Vec<_> = TAB_ITEMS.iter().map(|(t, _, a)| (*t, *a)).collect();
        assert_eq!(
            items,
            [
                ("次のタブを表示", "Ctrl+Tab"),
                ("前のタブを表示", "Ctrl+Shift+Tab")
            ]
        );
    }

    #[test]
    fn 表示にはエージェントの編集がある() {
        let items: Vec<_> = VIEW_ITEMS.iter().map(|(t, _, a)| (*t, *a)).collect();
        assert_eq!(items, [("エージェントの編集", "CmdOrCtrl+Shift+E")]);
    }

    #[test]
    fn 項目の_id_は互いに違う() {
        let ids = [
            id::NEW_FILE,
            id::OPEN_FILE,
            id::CLOSE_TAB,
            id::CLOSE_WINDOW,
            id::SAVE,
            id::SETTINGS,
            id::CONNECTION,
            id::QUIT,
            id::UNDO,
            id::REDO,
            id::AGENT_EDITS,
            id::NEXT_TAB,
            id::PREVIOUS_TAB,
        ];
        let unique: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len());
    }
}
