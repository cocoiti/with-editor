//! アプリのメニュー（`docs/spec/app.md` の「メニュー」）。
//!
//! 最上位は「with-editor」「ファイル」「編集」「表示」「ウィンドウ」「ヘルプ」の順。後の Issue は、それぞれの
//! 組み立ての関数（`file_menu` など）に項目を足し、[`handle_menu_event`] に選ばれたときの処理を足す。
//!
//! 「with-editor」は macOS の HIG のアプリのメニューの並び（[`APP_ITEMS`]）。「with-editor について」「サービス」
//! 「with-editor を隠す」「ほかを隠す」「すべてを表示」は OS の既定の項目で、動きは OS のまま。「ヘルプ」は項目を置かず、
//! OS に渡したあと（[`set_help_menu`]）に macOS のヘルプのメニューにして、OS が出すメニューの項目を探す欄だけを出す。
//!
//! 「取り消す」「やり直す」は OS の既定の項目にせず、前にある文書のウィンドウに [`MENU_UNDO`]・[`MENU_REDO`] を送る
//! （`docs/adr/2026-12-01-menu-undo-to-document-window-focus.md`）。OS の取り消しは画面の `Y.UndoManager`（人間の
//! 編集だけを戻す）を通らないため。文書のウィンドウは受け取ったイベントを、フォーカスがチャットの欄の送る欄にあれば
//! 送る欄に、なければ選んでいるタブの文書に効かせる。「ファイル」の「タブを閉じる」「保存」も選んでいるタブの
//! 文書に（フォーカスがチャットの欄にあっても）、「ウィンドウを閉じる」はウィンドウのすべてのタブに、「すべて保存」は
//! すべての文書のウィンドウのすべてのタブに効く。
//! 「カット」「コピー」「ペースト」「すべてを選択」は OS の既定の項目（ないと WebView で Cmd+C などが効かない）。
//! 「ファイル」の「フォルダを開く…」の次のサブメニュー「最近使った項目を開く」の中身と選ばれたときの処理は
//! `crate::recent` に置く（`docs/spec/files.md` の「最近使った項目」）。
//! 「ファイル」の「別名で保存…」「複製…」は、送り切らせてから `crate::files::save_as`・`crate::files::duplicate` に
//! 渡し、文書のウィンドウが 1 つもないときは押せない（[`set_save_as_items_enabled`]。「複製…」は名称未設定の文書でも
//! 押せない）。その後の「名称変更…」は前にある
//! 文書のウィンドウに [`MENU_RENAME`] を送って画面に枠を出させ、「移動…」は `crate::files::move_document` に渡す。
//! どちらも、そのうえ `ファイルが見つかりません` の帯が出ているとき・名称未設定の文書のときは押せない
//! （[`set_relocate_items_enabled`]）。
//! その後の「最後に保存した版に戻す」は `crate::revert::request` に渡し、そのうえ選んでいるタブの文書が未保存のとき
//! だけ押せる（[`set_revert_item_enabled`]）。
//! 「ファイル」の最後の「文字コードを指定して開き直す」は、前にある文書のウィンドウの選んでいるタブの文書の文字コードに
//! ✓ を付け、その文書がないとき・`ファイルが見つかりません` の帯が出ているときは押せない（[`set_reopen_items`]）。
//! 選ばれたら `crate::reopen::request` に渡す（`docs/spec/files.md` の「開き直す」）。
//! そのあとの区切りの後の最後の「プリント…」は `crate::print::request` に渡し、前にあるウィンドウが選んでいるタブのある
//! 文書のウィンドウのときだけ押せる（[`set_print_item_enabled`]。`docs/spec/editor.md` の「プリント」）。
//! 「編集」の「すべてを選択」の後ろの区切りのあとのサブメニュー「検索」の項目（[`find_items()`]）は、前にある文書の
//! ウィンドウに項目ごとのイベントを送り、画面が選んでいるタブのエディタの検索と置換に効かせる。前に文書のウィンドウが
//! ないときは押せない（[`set_find_items_enabled`]。`docs/spec/editor.md` の「検索」）。
//! 「編集」の最後の「コメントを追加」は、前にある文書のウィンドウの選んでいるタブで文字を選んでいる（表で表示して
//! いない）ときだけ押せる（`commands::comments::comment_target`）。エディタのコンテキストメニューの
//! 「コメントを追加」（[`EDITOR_ADD_COMMENT`]）と同じく、前にある文書のウィンドウに [`MENU_ADD_COMMENT`] を送る。
//! その次の「エージェントに知らせる」（[`notify_agent_item`]）は、前にある文書のウィンドウに [`MENU_NOTIFY_AGENT`] を
//! 送り、画面が選んでいるタブの文書と選んでいる範囲を本体に送る（`commands::chat::chat_notify`。`docs/spec/chat.md` の
//! 「エージェントに知らせる」）。前にあるウィンドウが選んでいるタブのある文書のウィンドウのときだけ押せる
//! （[`set_notify_agent_enabled`]）。
//! その後の区切りのあとのサブメニュー「エージェントの編集」の項目（[`agent_edit_items()`]）は、前にある文書のウィンドウに
//! 項目ごとのイベントを送り、画面が選んでいるタブのエディタのカーソルに効かせる。押せるかは前にある文書のウィンドウが
//! 知らせたもの（`commands::agent_edits::agent_edit_target`）に合わせる（[`set_agent_edit_items`]。
//! `docs/spec/agent-edits.md` の「メニューとキー」）。
//! 「表示」の「拡大」「縮小」「実際のサイズ」「行を折り返す」は、前にどのウィンドウがあっても（なくても）アプリで
//! 1 つのエディタの表示の設定を変える（`commands::app::change_editor_settings`。`docs/spec/editor.md` の「拡大と
//! 縮小」「折り返し」）。押せるかとチェックは、設定が変わるたびに [`set_editor_display_items`] で合わせる。
//! メニューのキーは 1 つしか付けられないので「拡大」は Cmd+= にし、Cmd++（Cmd+Shift+=）は画面が受けて同じく大きく
//! する（`src/editor/display.ts`）。

use tauri::{
    AppHandle, Emitter, Manager, Runtime,
    menu::{
        AboutMetadata, CheckMenuItemBuilder, Menu, MenuEvent, MenuItemBuilder, PredefinedMenuItem,
        Submenu, SubmenuBuilder,
    },
};
use with_editor_core::{build::BuildKind, i18n::t};

use with_editor_core::{
    relaunch, reopen,
    server::EditorSettingsChange,
    settings::{EditorSettings, MAX_EDITOR_FONT_SIZE, MIN_EDITOR_FONT_SIZE},
    text::Charset,
};

use crate::{
    closing::{front_document, front_document_label},
    commands::agent_edits::AgentEditTarget,
    tabs::{self, TabState},
    windows::AppWindow,
};

/// 項目の ID。
pub mod id {
    pub const NEW_FILE: &str = "new-file";
    pub const OPEN_FILE: &str = "open-file";
    pub const OPEN_FOLDER: &str = "open-folder";
    pub const SIDEBAR: &str = "sidebar";
    pub const CLOSE_TAB: &str = "close-tab";
    pub const CLOSE_WINDOW: &str = "close-window";
    pub const SAVE: &str = "save";
    pub const SAVE_ALL: &str = "save-all";
    pub const SAVE_AS: &str = "save-as";
    pub const DUPLICATE: &str = "duplicate";
    pub const RENAME: &str = "rename";
    pub const MOVE: &str = "move";
    pub const REVERT: &str = "revert-to-saved";
    pub const PRINT: &str = "print";
    pub const SETTINGS: &str = "settings";
    pub const CONNECTION: &str = "connection";
    pub const QUIT: &str = "quit";
    pub const QUIT_ALTERNATE: &str = "quit-alternate";
    pub const UNDO: &str = "undo";
    pub const REDO: &str = "redo";
    pub const AGENT_EDITS: &str = "agent-edits";
    pub const COMMENTS: &str = "comments";
    pub const ADD_COMMENT: &str = "add-comment";
    pub const NOTIFY_AGENT: &str = "notify-agent";
    pub const VIEW_TABLE: &str = "view-table";
    pub const VIEW_TEXT: &str = "view-text";
    pub const PREVIEW_SPLIT: &str = "preview-split";
    pub const PREVIEW_ONLY: &str = "preview-only";
    pub const NEXT_TAB: &str = "next-tab";
    pub const PREVIOUS_TAB: &str = "previous-tab";
    pub const CHAT: &str = "chat";
    pub const ZOOM_IN: &str = "zoom-in";
    pub const ZOOM_OUT: &str = "zoom-out";
    pub const ACTUAL_SIZE: &str = "actual-size";
    pub const LINE_WRAPPING: &str = "line-wrapping";
    pub const FIND_MENU: &str = "find-menu";
    pub const FIND: &str = "find";
    pub const FIND_REPLACE: &str = "find-replace";
    pub const FIND_NEXT: &str = "find-next";
    pub const FIND_PREVIOUS: &str = "find-previous";
    pub const USE_SELECTION_FOR_FIND: &str = "use-selection-for-find";
    pub const AGENT_EDIT_MENU: &str = "agent-edit-menu";
    pub const AGENT_EDIT_NEXT: &str = "agent-edit-next";
    pub const AGENT_EDIT_PREVIOUS: &str = "agent-edit-previous";
    pub const AGENT_EDIT_CONFIRM: &str = "agent-edit-confirm";
    pub const AGENT_EDIT_REVERT: &str = "agent-edit-revert";
}

/// 前にある文書のウィンドウに送る、「取り消す」が選ばれたことのイベント。
pub const MENU_UNDO: &str = "menu-undo";
/// 前にある文書のウィンドウに送る、「やり直す」が選ばれたことのイベント。
pub const MENU_REDO: &str = "menu-redo";

/// 前にある文書のウィンドウに送る、「チャット」が選ばれたことのイベント（チャットの欄を出す・隠す）。
pub const MENU_CHAT: &str = "menu-chat";

/// 前にある文書のウィンドウに送る、「エージェントの編集」が選ばれたことのイベント（右の欄の一覧を出す・隠す）。
pub const MENU_AGENT_EDITS: &str = "menu-agent-edits";

/// 前にある文書のウィンドウに送る、「コメント」が選ばれたことのイベント（右の欄の「コメント」を出す・隠す）。
pub const MENU_COMMENTS: &str = "menu-comments";

/// 前にある文書のウィンドウに送る、「コメントを追加」（「編集」とエディタのコンテキストメニュー）が選ばれたことの
/// イベント（選んでいるタブの選んでいる範囲に、新しいスレッドの入力欄を出す）。
pub const MENU_ADD_COMMENT: &str = "menu-add-comment";

/// 前にある文書のウィンドウに送る、「エージェントに知らせる」が選ばれたことのイベント（選んでいるタブの文書と選んでいる
/// 範囲を、本文なしのメッセージとして本体に送る）。
pub const MENU_NOTIFY_AGENT: &str = "menu-notify-agent";

/// 「編集」の「検索」のサブメニューの名前。
pub fn find_menu_label() -> &'static str {
    t("menu.edit.findMenu")
}

/// 「検索」のサブメニューの項目（名前, ID, ショートカット, 前にある文書のウィンドウに送るイベント）。この順に並べる
/// （docs/spec/app.md の「メニュー」・docs/spec/editor.md の「メニューとキー」）。画面は選んでいるタブに効かせる。
pub fn find_items() -> [(&'static str, &'static str, &'static str, &'static str); 5] {
    [
        (t("menu.edit.find"), id::FIND, "CmdOrCtrl+F", "menu-find"),
        (
            t("menu.edit.findReplace"),
            id::FIND_REPLACE,
            "CmdOrCtrl+Alt+F",
            "menu-find-replace",
        ),
        (
            t("menu.edit.findNext"),
            id::FIND_NEXT,
            "CmdOrCtrl+G",
            "menu-find-next",
        ),
        (
            t("menu.edit.findPrevious"),
            id::FIND_PREVIOUS,
            "CmdOrCtrl+Shift+G",
            "menu-find-previous",
        ),
        (
            t("menu.edit.useSelectionForFind"),
            id::USE_SELECTION_FOR_FIND,
            "CmdOrCtrl+E",
            "menu-use-selection-for-find",
        ),
    ]
}

/// メニューの項目の ID が「検索」の項目のものなら、前にある文書のウィンドウに送るイベント。
pub fn find_event(item_id: &str) -> Option<&'static str> {
    find_items()
        .iter()
        .find(|(_, id, _, _)| *id == item_id)
        .map(|(_, _, _, event)| *event)
}

/// 「編集」の「エージェントの編集」のサブメニューの名前。
pub fn agent_edit_menu_label() -> &'static str {
    t("menu.agentEdits")
}

/// 「エージェントの編集」のサブメニューの項目（名前, ID, ショートカット, 前にある文書のウィンドウに送るイベント）。この順に
/// 並べ、2 つ目の後ろに区切りを置く（docs/spec/app.md の「メニュー」・docs/spec/agent-edits.md の「メニューとキー」）。
/// キーは macOS の標準の編集のキー（Option+Delete・Cmd+Delete など）と重ならない。
pub fn agent_edit_items() -> [(&'static str, &'static str, &'static str, &'static str); 4] {
    [
        (
            t("menu.edit.agentEditNext"),
            id::AGENT_EDIT_NEXT,
            "CmdOrCtrl+Alt+]",
            "menu-agent-edit-next",
        ),
        (
            t("menu.edit.agentEditPrevious"),
            id::AGENT_EDIT_PREVIOUS,
            "CmdOrCtrl+Alt+[",
            "menu-agent-edit-previous",
        ),
        (
            t("menu.edit.agentEditConfirm"),
            id::AGENT_EDIT_CONFIRM,
            "CmdOrCtrl+Alt+Enter",
            "menu-agent-edit-confirm",
        ),
        (
            t("menu.edit.agentEditRevert"),
            id::AGENT_EDIT_REVERT,
            "CmdOrCtrl+Alt+Backspace",
            "menu-agent-edit-revert",
        ),
    ]
}

/// [`agent_edit_items()`] のうち、区切りの前に置く項目の数。
const AGENT_EDIT_ITEMS_BEFORE_SEPARATOR: usize = 2;

/// メニューの項目の ID が「エージェントの編集」の項目のものなら、前にある文書のウィンドウに送るイベント。
pub fn agent_edit_event(item_id: &str) -> Option<&'static str> {
    agent_edit_items()
        .iter()
        .find(|(_, id, _, _)| *id == item_id)
        .map(|(_, _, _, event)| *event)
}

/// 前にある文書のウィンドウが知らせた `target`（前に文書のウィンドウがなければ `None`）での、[`agent_edit_items()`] の順の
/// 押せるか。
pub fn agent_edit_item_states(target: Option<AgentEditTarget>) -> [bool; 4] {
    let target = target.unwrap_or_default();
    [target.next, target.next, target.confirm, target.revert]
}

/// 「コメントを追加」の名前とショートカット（docs/spec/comments.md の「付ける」）。
pub fn add_comment_label() -> &'static str {
    t("comments.add")
}
pub const ADD_COMMENT_ACCELERATOR: &str = "CmdOrCtrl+Shift+K";

/// 「編集」の「コメントを追加」の次の「エージェントに知らせる」（名前, ID, ショートカット。docs/spec/chat.md の
/// 「エージェントに知らせる」）。Cmd+Shift+Enter は、このアプリのほかの項目のショートカットとも、macOS の標準の
/// ショートカット・CodeMirror の既定のキー（`Mod-Enter` は空の行を入れる。Shift 付きは割り当てがない）とも重ならない
/// （`docs/adr/2026-12-01-notify-agent-cmd-shift-enter.md`）。
pub fn notify_agent_item() -> (&'static str, &'static str, &'static str) {
    (
        t("menu.edit.notifyAgent"),
        id::NOTIFY_AGENT,
        "CmdOrCtrl+Shift+Enter",
    )
}

/// 前にある文書のウィンドウ（`front`。なければ `None`）と、そのウィンドウがタブが 0 個のフォルダのウィンドウか
/// （`empty`）での、「エージェントに知らせる」を押せるか。
pub fn notify_agent_enabled(front: Option<&str>, empty: bool) -> bool {
    front.is_some() && !empty
}

/// エディタのコンテキストメニュー（`commands::comments::editor_context_menu`）の「コメントを追加」の ID。
pub const EDITOR_ADD_COMMENT: &str = "editor-context:add-comment";

/// 前にある文書のウィンドウに送る、「表で表示」「テキストで表示」が選ばれたことのイベント（選んでいるタブに効く）。
pub const MENU_VIEW_TABLE: &str = "menu-view-table";
pub const MENU_VIEW_TEXT: &str = "menu-view-text";

/// 「表示」の先頭の、表の文書の出し方の項目（名前, ID）。この順に並べ、ショートカットは付けない（docs/spec/table.md）。
pub fn view_mode_items() -> [(&'static str, &'static str); 2] {
    [
        (t("menu.view.table"), id::VIEW_TABLE),
        (t("table.showText"), id::VIEW_TEXT),
    ]
}

/// 表の文書のタブの中身の出し方（画面が `document_view_mode` で知らせる）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ViewMode {
    Table,
    Text,
}

/// 前にある文書のウィンドウの選んでいるタブの出し方 `mode`（表の文書でない・前に文書のウィンドウがないときは
/// `None`）での、「表で表示」「テキストで表示」の（押せるか, チェック）。[`view_mode_items()`] の順。
pub fn view_mode_states(mode: Option<ViewMode>) -> [(bool, bool); 2] {
    let enabled = mode.is_some();
    [
        (enabled, mode == Some(ViewMode::Table)),
        (enabled, mode == Some(ViewMode::Text)),
    ]
}

/// 前にある文書のウィンドウに送る、「プレビューを横に表示」「プレビューだけを表示」が選ばれたことのイベント
/// （選んでいるタブに効く。docs/spec/preview.md の「配置と切り替え」）。
pub const MENU_PREVIEW_SPLIT: &str = "menu-preview-split";
pub const MENU_PREVIEW_ONLY: &str = "menu-preview-only";

/// 「表示」の、表の出し方の項目のあとの、Markdown の文書のプレビューの項目（名前, ID, ショートカット）。この順に並べる。
pub fn preview_items() -> [(&'static str, &'static str, Option<&'static str>); 2] {
    [
        (
            t("menu.view.previewSplit"),
            id::PREVIEW_SPLIT,
            Some("CmdOrCtrl+Shift+V"),
        ),
        (t("menu.view.previewOnly"), id::PREVIEW_ONLY, None),
    ]
}

/// Markdown の文書のタブの中身の出し方（画面が `document_preview_mode` で知らせる）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewMode {
    /// エディタだけ。
    Editor,
    /// エディタとプレビュー。
    Split,
    /// プレビューだけ。
    Only,
}

/// 前にある文書のウィンドウの選んでいるタブのプレビューの出し方 `mode`（Markdown の文書でない・前に文書の
/// ウィンドウがないときは `None`）での、「プレビューを横に表示」「プレビューだけを表示」の（押せるか, チェック）。
/// [`preview_items()`] の順。
pub fn preview_mode_states(mode: Option<PreviewMode>) -> [(bool, bool); 2] {
    let enabled = mode.is_some();
    [
        (enabled, mode == Some(PreviewMode::Split)),
        (enabled, mode == Some(PreviewMode::Only)),
    ]
}

/// 表の行の番号・列の見出しのメニュー（`commands::table::table_context_menu`）の項目の ID の頭。アプリのメニューの
/// 項目と区別する。
pub const TABLE_CONTEXT_PREFIX: &str = "table-context:";

/// 表のメニューで項目が選ばれたことを、前にある文書のウィンドウに送るイベント。中身は `{ id }`（画面が付けた項目の
/// ID）。画面は選んでいるタブの表に効かせる。
pub const TABLE_CONTEXT_MENU: &str = "table-context-menu";

/// 画面が付けた表のメニューの項目の ID `id` を、メニューの項目の ID にする。
pub fn table_context_item_id(id: &str) -> String {
    format!("{TABLE_CONTEXT_PREFIX}{id}")
}

/// メニューの項目の ID が表のメニューのものなら、画面が付けた項目の ID。
pub fn table_context_choice(item_id: &str) -> Option<&str> {
    item_id.strip_prefix(TABLE_CONTEXT_PREFIX)
}

/// [`TABLE_CONTEXT_MENU`] の中身。
#[derive(Debug, Clone, serde::Serialize)]
struct TableContextChoice<'a> {
    id: &'a str,
}

/// 「表示」のほかの項目（名前, ID, ショートカット）。前にある文書のウィンドウに効く（docs/spec/agent-edits.md の「編集の一覧」）。
/// 右の欄の「エージェントの編集」「コメント」（docs/spec/comments.md の「右の欄のコメント」）の順。
pub fn view_items() -> [(&'static str, &'static str, &'static str); 2] {
    [
        (t("menu.agentEdits"), id::AGENT_EDITS, "CmdOrCtrl+Shift+E"),
        (
            t("menu.view.comments"),
            id::COMMENTS,
            "CmdOrCtrl+Alt+Shift+A",
        ),
    ]
}

/// 「表示」の、プレビューの項目のあとの、エディタの文字の大きさの項目（名前, ID, ショートカット）。この順に並べる
/// （docs/spec/editor.md の「拡大と縮小」）。
pub fn zoom_items() -> [(&'static str, &'static str, &'static str); 3] {
    [
        (t("menu.view.zoomIn"), id::ZOOM_IN, "CmdOrCtrl+="),
        (t("menu.view.zoomOut"), id::ZOOM_OUT, "CmdOrCtrl+-"),
        (t("menu.view.actualSize"), id::ACTUAL_SIZE, "CmdOrCtrl+0"),
    ]
}

/// 「表示」の、大きさの項目のあとの、行の折り返しを切り替えるチェックの項目（名前, ID, ショートカット）
/// （docs/spec/editor.md の「折り返し」）。
pub fn line_wrapping_item() -> (&'static str, &'static str, &'static str) {
    (t("menu.view.lineWrapping"), id::LINE_WRAPPING, "Alt+Z")
}

/// 大きさが `size` のときの「拡大」「縮小」「実際のサイズ」を押せるか（[`zoom_items()`] の順）。36 では「拡大」を、
/// 9 では「縮小」を押せない。「実際のサイズ」はいつも押せる。
pub fn zoom_item_states(size: u8) -> [bool; 3] {
    [
        size < MAX_EDITOR_FONT_SIZE,
        size > MIN_EDITOR_FONT_SIZE,
        true,
    ]
}

/// 大きさと折り返しの項目が選ばれたときの、エディタの表示の設定の変え方。
pub fn editor_display_change(item_id: &str) -> Option<EditorSettingsChange> {
    match item_id {
        id::ZOOM_IN => Some(EditorSettingsChange::StepFontSize(1)),
        id::ZOOM_OUT => Some(EditorSettingsChange::StepFontSize(-1)),
        id::ACTUAL_SIZE => Some(EditorSettingsChange::ActualSize),
        id::LINE_WRAPPING => Some(EditorSettingsChange::ToggleLineWrapping),
        _ => None,
    }
}

/// 「表示」の最後の、前にある文書のウィンドウのチャットの欄を出す・隠す項目（名前, ID, ショートカット）。前にある
/// ウィンドウが文書のウィンドウのときだけ押せる（[`set_chat_item_enabled`]。docs/spec/chat.md の「出す・隠す」）。
/// Ctrl+Cmd+I は、このアプリのほかの項目にも macOS の標準のショートカットにもない
/// （`docs/adr/2026-12-01-chat-side-panel-in-document-window.md`）。
pub fn chat_item() -> (&'static str, &'static str, &'static str) {
    (t("menu.view.chat"), id::CHAT, "Ctrl+Cmd+I")
}

/// 最上位のメニューの名前（並びの順）。
pub fn top_level() -> [&'static str; 6] {
    [
        crate::BUILD.app_name(),
        t("menu.file"),
        t("menu.edit"),
        t("menu.view"),
        t("menu.window"),
        t("menu.help"),
    ]
}

/// アプリのメニューを組み立てる。
pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let [app_name, file, edit, view, window, help] = top_level();
    Menu::with_items(
        app,
        &[
            &app_menu(app, app_name)?,
            &file_menu(app, file)?,
            &edit_menu(app, edit)?,
            &view_menu(app, view)?,
            &window_menu(app, window)?,
            // 項目は置かない。macOS のヘルプのメニューにするのは OS に渡したあと（[`set_help_menu`]）。
            &SubmenuBuilder::new(app, help).build()?,
        ],
    )
}

/// 「with-editor」の項目。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppItem {
    About,
    Settings,
    Connection,
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Quit,
    Separator,
}

/// 「with-editor」の項目の並び（docs/spec/app.md の「メニュー」。macOS の HIG のアプリのメニューの並び）。「with-editor
/// を終了」のすぐ後には、Option を押している間だけ代わりに出る項目を置く（並びには数えない）。
pub const APP_ITEMS: [AppItem; 12] = [
    AppItem::About,
    AppItem::Separator,
    AppItem::Settings,
    AppItem::Connection,
    AppItem::Separator,
    AppItem::Services,
    AppItem::Separator,
    AppItem::Hide,
    AppItem::HideOthers,
    AppItem::ShowAll,
    AppItem::Separator,
    AppItem::Quit,
];

impl AppItem {
    /// 名前とショートカット（区切りは `None`）。OS の既定の項目のショートカットは OS が付ける（muda の既定と同じ）。
    pub fn label(self) -> Option<(&'static str, Option<&'static str>)> {
        self.label_for(crate::BUILD)
    }

    /// `build` のビルドの名前とショートカット。開発用のビルドは名前の中のアプリの名前を `with-editor Dev` にする
    /// （docs/spec/app.md の「メニュー」）。
    pub fn label_for(self, build: BuildKind) -> Option<(&'static str, Option<&'static str>)> {
        Some(match self {
            Self::About => (build.named(t("menu.app.about")), None),
            Self::Settings => (t("menu.app.settings"), Some("CmdOrCtrl+,")),
            Self::Connection => (t("menu.app.connection"), None),
            Self::Services => (t("menu.app.services"), None),
            Self::Hide => (build.named(t("menu.app.hide")), Some("CmdOrCtrl+H")),
            Self::HideOthers => (t("menu.app.hideOthers"), Some("Alt+CmdOrCtrl+H")),
            Self::ShowAll => (t("menu.app.showAll"), None),
            Self::Quit => (build.named(t("menu.app.quit")), Some("CmdOrCtrl+Q")),
            Self::Separator => return None,
        })
    }
}

/// 「with-editor について」で出す枠の中身: 名前・版（アプリの版）・アイコン。著作権の行は出さない（`copyright` を
/// 渡さず、tauri.conf.json にも書かない）。
fn about_metadata<R: Runtime>(app: &AppHandle<R>) -> AboutMetadata<'static> {
    let info = app.package_info();
    AboutMetadata {
        name: Some(info.name.clone()),
        version: Some(info.version.to_string()),
        icon: app
            .default_window_icon()
            .map(|icon| icon.clone().to_owned()),
        ..AboutMetadata::default()
    }
}

fn app_menu<R: Runtime>(app: &AppHandle<R>, name: &str) -> tauri::Result<Submenu<R>> {
    let mut menu = SubmenuBuilder::new(app, name);
    for item in APP_ITEMS {
        let (label, accelerator) = item.label().unzip();
        let accelerator = accelerator.flatten().unwrap_or_default();
        menu = match item {
            AppItem::Separator => menu.separator(),
            AppItem::About => menu.item(&PredefinedMenuItem::about(
                app,
                label,
                Some(about_metadata(app)),
            )?),
            AppItem::Settings => menu.item(
                &MenuItemBuilder::with_id(id::SETTINGS, label.unwrap_or_default())
                    .accelerator(accelerator)
                    .build(app)?,
            ),
            AppItem::Connection => menu.item(
                &MenuItemBuilder::with_id(id::CONNECTION, label.unwrap_or_default()).build(app)?,
            ),
            AppItem::Services => menu.item(&PredefinedMenuItem::services(app, label)?),
            AppItem::Hide => menu.item(&PredefinedMenuItem::hide(app, label)?),
            AppItem::HideOthers => menu.item(&PredefinedMenuItem::hide_others(app, label)?),
            AppItem::ShowAll => menu.item(&PredefinedMenuItem::show_all(app, label)?),
            // 終了の前に未保存を確かめる処理（docs/spec/app.md の「起動と終了」）を挟めるよう、OS の既定の項目にしない。
            AppItem::Quit => menu
                .item(
                    &MenuItemBuilder::with_id(id::QUIT, quit_label())
                        .accelerator(accelerator)
                        .build(app)?,
                )
                // Option を押している間だけ「with-editor を終了」の代わりに出る項目（docs/spec/app.md の「メニュー」）。
                // OS の代わりの項目にするのは、メニューを OS に渡したあと（`update_alternate_quit`）。
                .item(
                    &MenuItemBuilder::with_id(
                        id::QUIT_ALTERNATE,
                        relaunch::alternate_quit_label(crate::relaunch::keep_windows_setting()),
                    )
                    .accelerator(QUIT_ALTERNATE_ACCELERATOR)
                    .build(app)?,
                ),
        };
    }
    menu.build()
}

/// 最上位の「ヘルプ」を macOS のヘルプのメニュー（`NSApp.helpMenu`）にし、OS にメニューの項目を探す欄を出させる。
/// 名前が「Help」でないので OS は自分では見つけない。メニューを OS に渡したあと、main thread で呼ぶ。
/// macOS のほか（Linux の開発用のビルド）には、OS のヘルプのメニューがないので何もしない。
#[cfg(target_os = "macos")]
pub fn set_help_menu<R: Runtime>(app: &AppHandle<R>) {
    let help = top_level()[top_level().len() - 1];
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        if submenu.text().is_ok_and(|text| text == help)
            && let Err(e) = submenu.set_as_help_menu_for_nsapp()
        {
            eprintln!("{help} をヘルプのメニューにできない: {e}");
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn set_help_menu<R: Runtime>(_app: &AppHandle<R>) {}

/// 「with-editor を終了」の名前。
pub fn quit_label() -> &'static str {
    crate::BUILD.named(t("menu.app.quit"))
}

/// Option を押している間だけ出る終了の項目のショートカット。
pub const QUIT_ALTERNATE_ACCELERATOR: &str = "Alt+CmdOrCtrl+Q";

/// Option+Cmd+Q の項目の名前を、今のウィンドウを残す設定に合わせ（「終了してウィンドウを保持」か「終了してすべての
/// ウィンドウを閉じる」）、「with-editor を終了」の代わりの項目（`NSMenuItem` の `alternate`）にする。muda には代わりの
/// 項目の API がないので、macOS ではアプリのメニューの `NSMenuItem` を名前で探して `setAlternate:` を呼ぶ。main thread で
/// 呼ぶ（起動したときと、ウィンドウが前に出たとき）。
pub fn update_alternate_quit<R: Runtime>(app: &AppHandle<R>) {
    let label = relaunch::alternate_quit_label(crate::relaunch::keep_windows_setting());
    if let Some(menu) = app.menu()
        && let Ok(items) = menu.items()
    {
        for submenu in items.iter().filter_map(|item| item.as_submenu()) {
            if let Some(item) = submenu.get(id::QUIT_ALTERNATE)
                && let Some(item) = item.as_menuitem()
                && let Err(e) = item.set_text(label)
            {
                eprintln!("{} を切り替えられない: {e}", id::QUIT_ALTERNATE);
            }
        }
    }
    #[cfg(target_os = "macos")]
    mark_alternate(&[
        relaunch::alternate_quit_label(false),
        relaunch::alternate_quit_label(true),
    ]);
}

/// アプリのメニュー（最上位の 1 つ目）の中の、名前が `labels` のどれかの項目を代わりの項目にする。
#[cfg(target_os = "macos")]
fn mark_alternate(labels: &[&str]) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(main) = NSApplication::sharedApplication(mtm).mainMenu() else {
        return;
    };
    let Some(app_menu) = main.itemAtIndex(0).and_then(|item| item.submenu()) else {
        return;
    };
    for index in 0..app_menu.numberOfItems() {
        let Some(item) = app_menu.itemAtIndex(index) else {
            continue;
        };
        if !item.isAlternate() && labels.contains(&item.title().to_string().as_str()) {
            item.setAlternate(true);
        }
    }
}

/// 「ファイル」の先頭の項目（名前, ID, ショートカット）。この順に並べる（docs/spec/files.md・docs/spec/folders.md）。
pub fn file_items() -> [(&'static str, &'static str, &'static str); 3] {
    [
        (t("menu.file.new"), id::NEW_FILE, "CmdOrCtrl+N"),
        (t("menu.file.open"), id::OPEN_FILE, "CmdOrCtrl+O"),
        (
            t("menu.file.openFolder"),
            id::OPEN_FOLDER,
            "CmdOrCtrl+Shift+O",
        ),
    ]
}

/// 「表示」の先頭の、サイドバーを隠す・出す項目の名前（出しているとき, 隠しているとき）とショートカット
/// （docs/spec/folders.md の「出す・隠す・幅」。macOS の HIG の標準）。
pub fn sidebar_labels() -> (&'static str, &'static str) {
    (t("menu.view.hideSidebar"), t("menu.view.showSidebar"))
}
pub const SIDEBAR_ACCELERATOR: &str = "Ctrl+Cmd+S";

/// 前にあるウィンドウのサイドバーの状態 `visible`（フォルダのウィンドウでなければ `None`）での、サイドバーの項目の
/// （名前, 押せるか）。
pub fn sidebar_item_state(visible: Option<bool>) -> (&'static str, bool) {
    match visible {
        Some(true) => (sidebar_labels().0, true),
        Some(false) => (sidebar_labels().1, true),
        None => (sidebar_labels().1, false),
    }
}

/// 「ファイル」の、区切りのあとの文書の項目（名前, ID, ショートカット）。この順に並べる（docs/spec/files.md）。
/// 前にある文書のウィンドウ（「タブを閉じる」「保存」はその選んでいるタブの文書）に効く。「すべて保存」は、
/// すべての文書のウィンドウのすべてのタブの文書に効く。
pub fn document_items() -> [(&'static str, &'static str, &'static str); 4] {
    [
        (t("menu.file.closeTab"), id::CLOSE_TAB, "CmdOrCtrl+W"),
        (
            t("menu.file.closeWindow"),
            id::CLOSE_WINDOW,
            "CmdOrCtrl+Shift+W",
        ),
        (t("menu.file.save"), id::SAVE, "CmdOrCtrl+S"),
        (t("menu.file.saveAll"), id::SAVE_ALL, "CmdOrCtrl+Alt+S"),
    ]
}

/// 「ファイル」の、「すべて保存」のすぐ後の項目（名前, ID, ショートカット）。この順に並べる（docs/spec/files.md の
/// 「別名で保存と複製」）。前にある文書のウィンドウの選んでいるタブの文書に効き、文書のウィンドウが 1 つもないときは
/// 押せない（[`set_save_as_items_enabled`]）。「複製…」にはキーを当てない。
pub fn save_as_items() -> [(&'static str, &'static str, Option<&'static str>); 2] {
    [
        (
            t("menu.file.saveAs"),
            id::SAVE_AS,
            Some("CmdOrCtrl+Shift+S"),
        ),
        (t("menu.file.duplicate"), id::DUPLICATE, None),
    ]
}

/// 「ファイル」の、「複製…」のすぐ後の項目（名前, ID, ショートカット）。この順に並べ、どちらにもキーを当てない
/// （docs/spec/files.md の「名称変更と移動」）。前にある文書のウィンドウの選んでいるタブの文書に効き、「別名で保存…」を
/// 押せないときと、その文書に `ファイルが見つかりません` の帯が出ているときは押せない（[`set_relocate_items_enabled`]）。
pub fn relocate_items() -> [(&'static str, &'static str, Option<&'static str>); 2] {
    [
        (t("menu.file.rename"), id::RENAME, None),
        (t("menu.file.move"), id::MOVE, None),
    ]
}

/// 「ファイル」の、「移動…」のすぐ後の項目（名前, ID）。キーを当てない（docs/spec/files.md の「最後に保存した版に
/// 戻す」）。前にある文書のウィンドウの選んでいるタブの文書に効き、「名称変更…」を押せるときのうえ、その文書が未保存の
/// ときだけ押せる（[`set_revert_item_enabled`]）。
pub fn revert_item() -> (&'static str, &'static str) {
    (t("menu.file.revert"), id::REVERT)
}

/// 「名称変更…」を選んだら、前にある文書のウィンドウに送るイベント。画面がそのウィンドウの中に名称変更の枠を出す。
pub const MENU_RENAME: &str = "menu-rename";

/// 「ファイル」の最後の、文字コードを指定して開き直すサブメニューの名前。
pub fn reopen_menu_label() -> &'static str {
    t("encoding.reopenWith")
}

/// 開き直すサブメニューの項目の ID の頭。後ろに文字コードの名前を付ける（`reopen-encoding:Shift_JIS`）。
pub const REOPEN_PREFIX: &str = "reopen-encoding:";

/// 文字コード `charset` で開き直す項目の ID。
pub fn reopen_item_id(charset: Charset) -> String {
    format!("{REOPEN_PREFIX}{}", charset.name())
}

/// メニューの項目の ID が開き直す項目のものなら、その文字コード。
pub fn reopen_choice(item_id: &str) -> Option<Charset> {
    Charset::from_name(item_id.strip_prefix(REOPEN_PREFIX)?)
}

/// 「ファイル」の最後の、区切りのあとの項目（名前, ID, ショートカット）（docs/spec/app.md の「メニュー」・
/// docs/spec/editor.md の「プリント」）。前にあるウィンドウが文書のウィンドウで、選んでいるタブがあるときだけ押せる
/// （[`set_print_item_enabled`]）。
pub fn print_item() -> (&'static str, &'static str, &'static str) {
    (t("menu.file.print"), id::PRINT, "CmdOrCtrl+P")
}

/// 前にある文書のウィンドウ（`front`。なければ `None`）と、そのウィンドウがタブが 0 個のフォルダのウィンドウか
/// （`empty`）での、「プリント…」を押せるか。
pub fn print_item_enabled(front: Option<&str>, empty: bool) -> bool {
    front.is_some() && !empty
}

/// 「ウィンドウ」の先頭のタブの項目（名前, ID, ショートカット）。この順に並べる（docs/spec/app.md の「メニュー」）。
/// Cmd+Shift+]・Cmd+Shift+[ でも同じ動きにする（画面がキーを受け取る）。
pub fn tab_items() -> [(&'static str, &'static str, &'static str); 2] {
    [
        (t("menu.window.nextTab"), id::NEXT_TAB, "Ctrl+Tab"),
        (
            t("menu.window.previousTab"),
            id::PREVIOUS_TAB,
            "Ctrl+Shift+Tab",
        ),
    ]
}

/// 「新規作成」「開く…」「フォルダを開く…」「最近使った項目を開く」・区切り・「タブを閉じる」「ウィンドウを閉じる」「保存」
/// 「すべて保存」「別名で保存…」「複製…」「名称変更…」「移動…」「最後に保存した版に戻す」・区切り・「文字コードを指定して
/// 開き直す」・区切り・「プリント…」の順に置く（docs/spec/files.md・docs/spec/app.md）。「別名で保存…」から「最後に保存した
/// 版に戻す」までと開き直すサブメニューと「プリント…」は、開いたときは押せない。
fn file_menu<R: Runtime>(app: &AppHandle<R>, name: &str) -> tauri::Result<Submenu<R>> {
    let item = |(text, item_id, accelerator): (&str, &str, &str)| {
        MenuItemBuilder::with_id(item_id, text)
            .accelerator(accelerator)
            .build(app)
    };
    let mut menu = SubmenuBuilder::new(app, name);
    for entry in file_items() {
        menu = menu.item(&item(entry)?);
    }
    // 開始ウィンドウだけのときも押せる。中身は `crate::recent::update_menu` が入れる。
    menu = menu.item(&crate::recent::build_menu(app)?).separator();
    for entry in document_items() {
        menu = menu.item(&item(entry)?);
    }
    for (text, item_id, accelerator) in save_as_items().into_iter().chain(relocate_items()) {
        let mut entry = MenuItemBuilder::with_id(item_id, text).enabled(false);
        if let Some(accelerator) = accelerator {
            entry = entry.accelerator(accelerator);
        }
        menu = menu.item(&entry.build(app)?);
    }
    let (text, item_id) = revert_item();
    menu = menu.item(
        &MenuItemBuilder::with_id(item_id, text)
            .enabled(false)
            .build(app)?,
    );
    let mut reopen_menu =
        SubmenuBuilder::with_id(app, REOPEN_PREFIX, reopen_menu_label()).enabled(false);
    for choice in reopen::choices(None) {
        if choice.separator_before {
            reopen_menu = reopen_menu.separator();
        }
        reopen_menu = reopen_menu.item(
            &CheckMenuItemBuilder::with_id(reopen_item_id(choice.charset), choice.charset.name())
                .checked(false)
                .build(app)?,
        );
    }
    let (text, item_id, accelerator) = print_item();
    menu.separator()
        .item(&reopen_menu.build()?)
        .separator()
        .item(
            &MenuItemBuilder::with_id(item_id, text)
                .accelerator(accelerator)
                .enabled(false)
                .build(app)?,
        )
        .build()
}

fn edit_menu<R: Runtime>(app: &AppHandle<R>, name: &str) -> tauri::Result<Submenu<R>> {
    SubmenuBuilder::new(app, name)
        .item(
            &MenuItemBuilder::with_id(id::UNDO, t("menu.edit.undo"))
                .accelerator("CmdOrCtrl+Z")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id(id::REDO, t("menu.edit.redo"))
                .accelerator("CmdOrCtrl+Shift+Z")
                .build(app)?,
        )
        .separator()
        .item(&PredefinedMenuItem::cut(app, Some(t("menu.edit.cut")))?)
        .item(&PredefinedMenuItem::copy(app, Some(t("menu.edit.copy")))?)
        .item(&PredefinedMenuItem::paste(app, Some(t("menu.edit.paste")))?)
        .item(&PredefinedMenuItem::select_all(
            app,
            Some(t("menu.edit.selectAll")),
        )?)
        .separator()
        .item(&find_menu(app)?)
        .separator()
        .item(
            &MenuItemBuilder::with_id(id::ADD_COMMENT, add_comment_label())
                .accelerator(ADD_COMMENT_ACCELERATOR)
                .enabled(false)
                .build(app)?,
        )
        .item(&{
            let (text, item_id, accelerator) = notify_agent_item();
            MenuItemBuilder::with_id(item_id, text)
                .accelerator(accelerator)
                .enabled(false)
                .build(app)?
        })
        .separator()
        .item(&agent_edit_menu(app)?)
        .build()
}

/// 「編集」の「エージェントの編集」のサブメニュー。開いたときは項目を押せない（[`set_agent_edit_items`]）。
fn agent_edit_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Submenu<R>> {
    let mut menu = SubmenuBuilder::with_id(app, id::AGENT_EDIT_MENU, agent_edit_menu_label());
    for (index, (text, item_id, accelerator, _)) in agent_edit_items().into_iter().enumerate() {
        if index == AGENT_EDIT_ITEMS_BEFORE_SEPARATOR {
            menu = menu.separator();
        }
        menu = menu.item(
            &MenuItemBuilder::with_id(item_id, text)
                .accelerator(accelerator)
                .enabled(false)
                .build(app)?,
        );
    }
    menu.build()
}

/// 「編集」の「検索」のサブメニュー。開いたときは項目を押せない（[`set_find_items_enabled`]）。
fn find_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Submenu<R>> {
    let mut menu = SubmenuBuilder::with_id(app, id::FIND_MENU, find_menu_label());
    for (text, item_id, accelerator, _) in find_items() {
        menu = menu.item(
            &MenuItemBuilder::with_id(item_id, text)
                .accelerator(accelerator)
                .enabled(false)
                .build(app)?,
        );
    }
    menu.build()
}

/// 先頭に「サイドバーを隠す」（[`set_sidebar_item`]。開いたときは「サイドバーを表示」で押せない）、区切りのあとに
/// 「表で表示」「テキストで表示」、区切りのあとに「プレビューを横に表示」「プレビューだけを表示」、区切りのあとに
/// 「拡大」「縮小」「実際のサイズ」、区切りのあとに「行を折り返す」、区切りのあとに文書の表示の項目（docs/spec/agent-edits.md の「エージェントの編集」など）、区切りのあとに「チャット」を
/// 置く。表の出し方の項目は、前にある文書のウィンドウの選んでいるタブが表の文書のときだけ押せる
/// （[`set_view_mode_items`]）。プレビューの項目は、Markdown の文書のときだけ押せる（[`set_preview_mode_items`]）。
/// 開いたときはどちらも押せない。
fn view_menu<R: Runtime>(app: &AppHandle<R>, name: &str) -> tauri::Result<Submenu<R>> {
    let (text, enabled) = sidebar_item_state(None);
    let mut menu = SubmenuBuilder::new(app, name)
        .item(
            &MenuItemBuilder::with_id(id::SIDEBAR, text)
                .accelerator(SIDEBAR_ACCELERATOR)
                .enabled(enabled)
                .build(app)?,
        )
        .separator();
    for (text, item_id) in view_mode_items() {
        menu = menu.item(
            &CheckMenuItemBuilder::with_id(item_id, text)
                .enabled(false)
                .checked(false)
                .build(app)?,
        );
    }
    menu = menu.separator();
    for (text, item_id, accelerator) in preview_items() {
        let mut item = CheckMenuItemBuilder::with_id(item_id, text)
            .enabled(false)
            .checked(false);
        if let Some(accelerator) = accelerator {
            item = item.accelerator(accelerator);
        }
        menu = menu.item(&item.build(app)?);
    }
    menu = menu.separator();
    // 押せるかとチェックは、設定を読んだあとに合わせる（set_editor_display_items）。
    for (text, item_id, accelerator) in zoom_items() {
        menu = menu.item(
            &MenuItemBuilder::with_id(item_id, text)
                .accelerator(accelerator)
                .build(app)?,
        );
    }
    let (text, item_id, accelerator) = line_wrapping_item();
    menu = menu.separator().item(
        &CheckMenuItemBuilder::with_id(item_id, text)
            .accelerator(accelerator)
            .checked(true)
            .build(app)?,
    );
    menu = menu.separator();
    for (text, item_id, accelerator) in view_items() {
        menu = menu.item(
            &MenuItemBuilder::with_id(item_id, text)
                .accelerator(accelerator)
                .build(app)?,
        );
    }
    let (text, item_id, accelerator) = chat_item();
    menu.separator()
        .item(
            &MenuItemBuilder::with_id(item_id, text)
                .accelerator(accelerator)
                .enabled(false)
                .build(app)?,
        )
        .build()
}

/// 先頭に「次のタブを表示」「前のタブを表示」、区切りのあとに macOS の既定の項目を置く。タブの項目は、前にある
/// 文書のウィンドウにタブが 2 つ以上あるときだけ押せる（[`set_tab_items_enabled`]）。開いたときは押せない。
fn window_menu<R: Runtime>(app: &AppHandle<R>, name: &str) -> tauri::Result<Submenu<R>> {
    let mut menu = SubmenuBuilder::new(app, name);
    for (text, item_id, accelerator) in tab_items() {
        menu = menu.item(
            &MenuItemBuilder::with_id(item_id, text)
                .accelerator(accelerator)
                .enabled(false)
                .build(app)?,
        );
    }
    menu.separator()
        .item(&PredefinedMenuItem::minimize(
            app,
            Some(t("menu.window.minimize")),
        )?)
        .item(&PredefinedMenuItem::maximize(
            app,
            Some(t("menu.window.zoom")),
        )?)
        .separator()
        .item(&PredefinedMenuItem::bring_all_to_front(
            app,
            Some(t("menu.window.bringAllToFront")),
        )?)
        .build()
}

/// 選ばれた項目の処理。
pub fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    match event.id().as_ref() {
        id::SETTINGS => show(app, AppWindow::Settings),
        id::CONNECTION => show(app, AppWindow::Connection),
        id::CHAT => send_to_front_document(app, MENU_CHAT),
        // macOS はチェックの項目を押すとチェックを変えるが、設定が変わったら set_editor_display_items で合わせ直す。
        other if editor_display_change(other).is_some() => {
            if let Some(change) = editor_display_change(other) {
                crate::commands::app::change_editor_settings(app, change);
            }
        }
        // 終了の前に未保存を確かめる（docs/spec/app.md の「起動と終了」）。
        id::QUIT => crate::closing::request_quit(app),
        // 「終了してウィンドウを保持」「終了してすべてのウィンドウを閉じる」（docs/spec/app.md の「開き直すかどうか」）。
        id::QUIT_ALTERNATE => crate::relaunch::quit_alternate(app),
        // 開けない・作れないことは、選んだときに前にあったウィンドウのシートで知らせる（docs/spec/files.md の
        // 「警告のダイアログ」の「出す先」）。
        id::NEW_FILE => crate::files::new_file(app, crate::windows::front_sheet_window(app)),
        id::OPEN_FILE => crate::files::open_file(app, crate::windows::front_sheet_window(app)),
        id::OPEN_FOLDER => {
            crate::folders::open_folder(app, crate::windows::front_sheet_window(app));
        }
        crate::recent::CLEAR_ID => crate::recent::clear(app),
        id::SIDEBAR => crate::folders::toggle_sidebar(app),
        // フォーカスがチャットの欄の送る欄にあれば、画面が送る欄の入力に効かせる。
        id::UNDO => send_to_front_document(app, MENU_UNDO),
        id::REDO => send_to_front_document(app, MENU_REDO),
        id::AGENT_EDITS => send_to_front_document(app, MENU_AGENT_EDITS),
        id::COMMENTS => send_to_front_document(app, MENU_COMMENTS),
        // エディタのコンテキストメニューは右クリックしたウィンドウ（前にある文書のウィンドウ）に出している。
        id::ADD_COMMENT | EDITOR_ADD_COMMENT => send_to_front_document(app, MENU_ADD_COMMENT),
        // 画面が、フォーカスがどこにあっても選んでいるタブの文書と選んでいる範囲を送る（docs/spec/chat.md）。
        id::NOTIFY_AGENT => send_to_front_document(app, MENU_NOTIFY_AGENT),
        id::RENAME => {
            if let (Some(document), Some(label)) = (front_document(app), front_document_label(app))
            {
                let event = crate::closing::DocumentRef {
                    document_id: document,
                };
                if let Err(e) = app.emit_to(label.as_str(), MENU_RENAME, event) {
                    eprintln!("名称変更の枠を出せない: {e}");
                }
            }
        }
        id::MOVE => {
            if let Some(document) = front_document(app) {
                crate::files::move_document(app, document);
            }
        }
        // macOS はチェックの項目を押すとチェックを変えるので、画面の今の出し方に戻してから送る（画面は切り替えたら
        // 知らせ直す）。
        id::VIEW_TABLE | id::VIEW_TEXT => {
            tabs::update_menu(app, front_document_label(app).as_deref());
            let event = if event.id().as_ref() == id::VIEW_TABLE {
                MENU_VIEW_TABLE
            } else {
                MENU_VIEW_TEXT
            };
            send_to_front_document(app, event);
        }
        id::PREVIEW_SPLIT | id::PREVIEW_ONLY => {
            tabs::update_menu(app, front_document_label(app).as_deref());
            let event = if event.id().as_ref() == id::PREVIEW_SPLIT {
                MENU_PREVIEW_SPLIT
            } else {
                MENU_PREVIEW_ONLY
            };
            send_to_front_document(app, event);
        }
        id::CLOSE_TAB => {
            if let Some(document) = front_document(app) {
                crate::closing::request_close_tab(app, document);
            } else if let Some(label) = front_document_label(app) {
                // タブが 0 個のフォルダのウィンドウは、ウィンドウを閉じる（docs/spec/folders.md）。
                crate::closing::request_close_window(app, label);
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
        id::SAVE_ALL => crate::closing::save_all(app),
        id::SAVE_AS => {
            if let Some(document) = front_document(app) {
                crate::closing::flush_then(app, vec![document.clone()], move |app, _| {
                    crate::files::save_as(app, document);
                });
            }
        }
        id::DUPLICATE => {
            if let Some(document) = front_document(app) {
                crate::closing::flush_then(app, vec![document.clone()], move |app, _| {
                    crate::files::duplicate(app, document);
                });
            }
        }
        id::REVERT => {
            if let Some(document) = front_document(app) {
                crate::revert::request(app, document);
            }
        }
        id::PRINT => {
            if let Some(document) = front_document(app) {
                crate::print::request(app, document);
            }
        }
        // macOS はチェックの項目を押すとチェックを変えるので、今の文字コードに戻してから開き直す。
        other if other.starts_with(REOPEN_PREFIX) => {
            tabs::update_menu(app, front_document_label(app).as_deref());
            if let Some(charset) = reopen_choice(other)
                && let Some(document) = front_document(app)
            {
                crate::reopen::request(app, document, charset);
            }
        }
        other if crate::recent::item_choice(other).is_some() => {
            if let Some(path) = crate::recent::item_choice(other) {
                crate::recent::open(app, &path, crate::windows::front_sheet_window(app));
            }
        }
        id::NEXT_TAB => step_tab(app, true),
        id::PREVIOUS_TAB => step_tab(app, false),
        other if find_event(other).is_some() => {
            if let Some(event) = find_event(other) {
                send_to_front_document(app, event);
            }
        }
        other if agent_edit_event(other).is_some() => {
            if let Some(event) = agent_edit_event(other) {
                send_to_front_document(app, event);
            }
        }
        other => {
            // 表のメニューは右クリックしたウィンドウ（前にある文書のウィンドウ）に出している。
            if let Some(choice) = table_context_choice(other)
                && let Some(label) = front_document_label(app)
            {
                let _ = app.emit_to(
                    label.as_str(),
                    TABLE_CONTEXT_MENU,
                    TableContextChoice { id: choice },
                );
            }
        }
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
        for (_, item_id, _) in tab_items() {
            if let Some(item) = submenu.get(item_id)
                && let Some(item) = item.as_menuitem()
                && let Err(e) = item.set_enabled(enabled)
            {
                eprintln!("{item_id} を切り替えられない: {e}");
            }
        }
    }
}

/// 「表示」の「サイドバーを隠す」「サイドバーを表示」を、前にあるウィンドウのサイドバーの状態 `visible`（フォルダの
/// ウィンドウでなければ `None`）に合わせる。
pub fn set_sidebar_item<R: Runtime>(app: &AppHandle<R>, visible: Option<bool>) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    let (text, enabled) = sidebar_item_state(visible);
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        if let Some(item) = submenu.get(id::SIDEBAR)
            && let Some(item) = item.as_menuitem()
            && let Err(e) = item.set_text(text).and_then(|()| item.set_enabled(enabled))
        {
            eprintln!("{} を切り替えられない: {e}", id::SIDEBAR);
        }
    }
}

/// 「表示」の「エージェントの編集」「コメント」を押せるようにする・押せなくする（タブが 0 個のフォルダのウィンドウが
/// 前にあるときは押せない）。
pub fn set_document_view_items_enabled<R: Runtime>(app: &AppHandle<R>, enabled: bool) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        for (_, item_id, _) in view_items() {
            if let Some(item) = submenu.get(item_id)
                && let Some(item) = item.as_menuitem()
                && let Err(e) = item.set_enabled(enabled)
            {
                eprintln!("{item_id} を切り替えられない: {e}");
            }
        }
    }
}

/// 「別名で保存…」（`enabled`）と「複製…」（`enabled` で、名称未設定の文書でない `duplicable`）を押せるようにする・
/// 押せなくする（文書のウィンドウが 1 つもないときは押せない）。
pub fn set_save_as_items_enabled<R: Runtime>(app: &AppHandle<R>, enabled: bool, duplicable: bool) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        for (_, item_id, _) in save_as_items() {
            let enabled = enabled && (item_id != id::DUPLICATE || duplicable);
            if let Some(item) = submenu.get(item_id)
                && let Some(item) = item.as_menuitem()
                && let Err(e) = item.set_enabled(enabled)
            {
                eprintln!("{item_id} を切り替えられない: {e}");
            }
        }
    }
}

/// 「名称変更…」「移動…」を押せるようにする・押せなくする。
pub fn set_relocate_items_enabled<R: Runtime>(app: &AppHandle<R>, enabled: bool) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        for (_, item_id, _) in relocate_items() {
            if let Some(item) = submenu.get(item_id)
                && let Some(item) = item.as_menuitem()
                && let Err(e) = item.set_enabled(enabled)
            {
                eprintln!("{item_id} を切り替えられない: {e}");
            }
        }
    }
}

/// 「最後に保存した版に戻す」を押せるようにする・押せなくする。
pub fn set_revert_item_enabled<R: Runtime>(app: &AppHandle<R>, enabled: bool) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        if let Some(item) = submenu.get(id::REVERT)
            && let Some(item) = item.as_menuitem()
            && let Err(e) = item.set_enabled(enabled)
        {
            eprintln!("{} を切り替えられない: {e}", id::REVERT);
        }
    }
}

/// 「チャット」を押せるようにする・押せなくする（前にあるウィンドウが文書のウィンドウのときだけ押せる）。
pub fn set_chat_item_enabled<R: Runtime>(app: &AppHandle<R>, enabled: bool) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        if let Some(item) = submenu.get(id::CHAT)
            && let Some(item) = item.as_menuitem()
            && let Err(e) = item.set_enabled(enabled)
        {
            eprintln!("{} を切り替えられない: {e}", id::CHAT);
        }
    }
}

/// 「プリント…」を押せるようにする・押せなくする。
pub fn set_print_item_enabled<R: Runtime>(app: &AppHandle<R>, enabled: bool) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        if let Some(item) = submenu.get(id::PRINT)
            && let Some(item) = item.as_menuitem()
            && let Err(e) = item.set_enabled(enabled)
        {
            eprintln!("{} を切り替えられない: {e}", id::PRINT);
        }
    }
}

/// 「編集」の「検索」の項目を押せるようにする・押せなくする（前に文書のウィンドウがないときは押せない）。
pub fn set_find_items_enabled<R: Runtime>(app: &AppHandle<R>, enabled: bool) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        let Some(find) = submenu.get(id::FIND_MENU) else {
            continue;
        };
        let Some(find) = find.as_submenu() else {
            continue;
        };
        for (_, item_id, _, _) in find_items() {
            if let Some(item) = find.get(item_id)
                && let Some(item) = item.as_menuitem()
                && let Err(e) = item.set_enabled(enabled)
            {
                eprintln!("{item_id} を切り替えられない: {e}");
            }
        }
    }
}

/// 「編集」の「エージェントの編集」の項目を、[`agent_edit_items()`] の順の押せるか `states` に合わせる。
pub fn set_agent_edit_items<R: Runtime>(app: &AppHandle<R>, states: [bool; 4]) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        let Some(agent_edits) = submenu.get(id::AGENT_EDIT_MENU) else {
            continue;
        };
        let Some(agent_edits) = agent_edits.as_submenu() else {
            continue;
        };
        for ((_, item_id, _, _), enabled) in agent_edit_items().into_iter().zip(states) {
            if let Some(item) = agent_edits.get(item_id)
                && let Some(item) = item.as_menuitem()
                && let Err(e) = item.set_enabled(enabled)
            {
                eprintln!("{item_id} を切り替えられない: {e}");
            }
        }
    }
}

/// 「編集」の「コメントを追加」を押せるようにする・押せなくする。
pub fn set_add_comment_enabled<R: Runtime>(app: &AppHandle<R>, enabled: bool) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        if let Some(item) = submenu.get(id::ADD_COMMENT)
            && let Some(item) = item.as_menuitem()
            && let Err(e) = item.set_enabled(enabled)
        {
            eprintln!("{} を切り替えられない: {e}", id::ADD_COMMENT);
        }
    }
}

/// 「編集」の「エージェントに知らせる」を押せるようにする・押せなくする。
pub fn set_notify_agent_enabled<R: Runtime>(app: &AppHandle<R>, enabled: bool) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        if let Some(item) = submenu.get(id::NOTIFY_AGENT)
            && let Some(item) = item.as_menuitem()
            && let Err(e) = item.set_enabled(enabled)
        {
            eprintln!("{} を切り替えられない: {e}", id::NOTIFY_AGENT);
        }
    }
}

/// 「拡大」「縮小」「実際のサイズ」を押せるかと「行を折り返す」のチェックを、エディタの表示の設定 `settings` に合わせる。
pub fn set_editor_display_items<R: Runtime>(app: &AppHandle<R>, settings: EditorSettings) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    let states = zoom_item_states(settings.editor_font_size);
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        for ((_, item_id, _), enabled) in zoom_items().into_iter().zip(states) {
            if let Some(item) = submenu.get(item_id)
                && let Some(item) = item.as_menuitem()
                && let Err(e) = item.set_enabled(enabled)
            {
                eprintln!("{item_id} を切り替えられない: {e}");
            }
        }
        if let Some(item) = submenu.get(id::LINE_WRAPPING)
            && let Some(item) = item.as_check_menuitem()
            && let Err(e) = item.set_checked(settings.line_wrapping)
        {
            eprintln!("{} を切り替えられない: {e}", id::LINE_WRAPPING);
        }
    }
}

/// 「表で表示」「テキストで表示」のチェックと押せるかを、前にある文書のウィンドウの出し方 `mode` に合わせる。
pub fn set_view_mode_items<R: Runtime>(app: &AppHandle<R>, mode: Option<ViewMode>) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    let states = view_mode_states(mode);
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        for ((_, item_id), (enabled, checked)) in view_mode_items().into_iter().zip(states) {
            if let Some(item) = submenu.get(item_id)
                && let Some(item) = item.as_check_menuitem()
                && let Err(e) = item
                    .set_enabled(enabled)
                    .and_then(|()| item.set_checked(checked))
            {
                eprintln!("{item_id} を切り替えられない: {e}");
            }
        }
    }
}

/// 「プレビューを横に表示」「プレビューだけを表示」のチェックと押せるかを、前にある文書のウィンドウの出し方 `mode`
/// に合わせる。
pub fn set_preview_mode_items<R: Runtime>(app: &AppHandle<R>, mode: Option<PreviewMode>) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    let states = preview_mode_states(mode);
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        for ((_, item_id, _), (enabled, checked)) in preview_items().into_iter().zip(states) {
            if let Some(item) = submenu.get(item_id)
                && let Some(item) = item.as_check_menuitem()
                && let Err(e) = item
                    .set_enabled(enabled)
                    .and_then(|()| item.set_checked(checked))
            {
                eprintln!("{item_id} を切り替えられない: {e}");
            }
        }
    }
}

/// 「文字コードを指定して開き直す」のサブメニューを、前にある文書のウィンドウの選んでいるタブの文書の文字コード
/// `current` に合わせる。`current` が `None`（その文書がない・`ファイルが見つかりません` の帯が出ている）なら押せない。
pub fn set_reopen_items<R: Runtime>(app: &AppHandle<R>, current: Option<Charset>) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        let Some(reopen_menu) = submenu.get(REOPEN_PREFIX) else {
            continue;
        };
        let Some(reopen_menu) = reopen_menu.as_submenu() else {
            continue;
        };
        if let Err(e) = reopen_menu.set_enabled(current.is_some()) {
            eprintln!("{REOPEN_PREFIX} を切り替えられない: {e}");
        }
        for choice in reopen::choices(current) {
            let item_id = reopen_item_id(choice.charset);
            if let Some(item) = reopen_menu.get(&item_id)
                && let Some(item) = item.as_check_menuitem()
                && let Err(e) = item
                    .set_enabled(current.is_some())
                    .and_then(|()| item.set_checked(choice.checked))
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
            top_level(),
            [
                crate::BUILD.app_name(),
                "ファイル",
                "編集",
                "表示",
                "ウィンドウ",
                "ヘルプ"
            ]
        );
    }

    #[test]
    fn app_117_アプリのメニューは_hig_の順に並ぶ() {
        let items: Vec<_> = APP_ITEMS
            .iter()
            .map(|item| item.label_for(BuildKind::Release))
            .collect();
        assert_eq!(
            items,
            [
                Some(("with-editor について", None)),
                None,
                Some(("設定…", Some("CmdOrCtrl+,"))),
                Some(("MCP の接続情報", None)),
                None,
                Some(("サービス", None)),
                None,
                Some(("with-editor を隠す", Some("CmdOrCtrl+H"))),
                Some(("ほかを隠す", Some("Alt+CmdOrCtrl+H"))),
                Some(("すべてを表示", None)),
                None,
                Some(("with-editor を終了", Some("CmdOrCtrl+Q"))),
            ]
        );
    }

    #[test]
    fn app_167_開発用のビルドのアプリのメニューはアプリの名前を_with_editor_dev_にする() {
        let names: Vec<_> = APP_ITEMS
            .iter()
            .filter_map(|item| item.label_for(BuildKind::Dev))
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            names,
            [
                "with-editor Dev について",
                "設定…",
                "MCP の接続情報",
                "サービス",
                "with-editor Dev を隠す",
                "ほかを隠す",
                "すべてを表示",
                "with-editor Dev を終了",
            ]
        );
    }

    #[test]
    fn ファイルの先頭は新規作成と開くとフォルダを開く() {
        let items: Vec<_> = file_items().iter().map(|(t, _, a)| (*t, *a)).collect();
        assert_eq!(
            items,
            [
                ("新規作成", "CmdOrCtrl+N"),
                ("開く…", "CmdOrCtrl+O"),
                ("フォルダを開く…", "CmdOrCtrl+Shift+O")
            ]
        );
    }

    #[test]
    fn サイドバーの項目はフォルダのウィンドウのときだけ押せ_隠しているときは表示にする() {
        assert_eq!(SIDEBAR_ACCELERATOR, "Ctrl+Cmd+S");
        assert_eq!(sidebar_item_state(Some(true)), ("サイドバーを隠す", true));
        assert_eq!(sidebar_item_state(Some(false)), ("サイドバーを表示", true));
        assert_eq!(sidebar_item_state(None), ("サイドバーを表示", false));
    }

    #[test]
    fn 開くのあとに区切りとタブを閉じる_ウィンドウを閉じる_保存_すべて保存が並ぶ() {
        let items: Vec<_> = document_items().iter().map(|(t, _, a)| (*t, *a)).collect();
        assert_eq!(
            items,
            [
                ("タブを閉じる", "CmdOrCtrl+W"),
                ("ウィンドウを閉じる", "CmdOrCtrl+Shift+W"),
                ("保存", "CmdOrCtrl+S"),
                ("すべて保存", "CmdOrCtrl+Alt+S")
            ]
        );
    }

    #[test]
    fn すべて保存のすぐ後に別名で保存と複製が並ぶ() {
        let items: Vec<_> = save_as_items().iter().map(|(t, _, a)| (*t, *a)).collect();
        assert_eq!(
            items,
            [("別名で保存…", Some("CmdOrCtrl+Shift+S")), ("複製…", None)]
        );
        assert_eq!(
            document_items().last().map(|(t, _, _)| *t),
            Some("すべて保存")
        );
    }

    #[test]
    fn 複製のすぐ後に名称変更と移動がキーなしで並ぶ() {
        let items: Vec<_> = relocate_items().iter().map(|(t, _, a)| (*t, *a)).collect();
        assert_eq!(items, [("名称変更…", None), ("移動…", None)]);
        assert_eq!(save_as_items().last().map(|(t, _, _)| *t), Some("複製…"));
    }

    #[test]
    fn 移動のすぐ後に最後に保存した版に戻すがキーなしで並ぶ() {
        assert_eq!(revert_item(), ("最後に保存した版に戻す", id::REVERT));
        assert_eq!(relocate_items().last().map(|(t, _, _)| *t), Some("移動…"));
    }

    #[test]
    fn ファイルの最後はプリントで_cmd_p() {
        assert_eq!(print_item(), ("プリント…", id::PRINT, "CmdOrCtrl+P"));
    }

    #[test]
    fn プリントは前に選んでいるタブのある文書のウィンドウがあるときだけ押せる() {
        // APP-084: 文書のウィンドウが前にあるときは押せ、開始ウィンドウが前にあるとき
        // （前にある文書のウィンドウがない）は押せない。タブが 0 個のフォルダのウィンドウでも押せない。
        assert!(print_item_enabled(Some("window-1"), false));
        assert!(!print_item_enabled(None, false));
        assert!(!print_item_enabled(Some("window-1"), true));
    }

    #[test]
    fn 開き直す項目の_id_は文字コードの名前を付けて戻せる() {
        for charset in Charset::REOPEN_CHOICES {
            let item = reopen_item_id(charset);
            assert!(item.starts_with(REOPEN_PREFIX));
            assert_eq!(reopen_choice(&item), Some(charset));
        }
        assert_eq!(
            reopen_item_id(Charset::SHIFT_JIS),
            "reopen-encoding:Shift_JIS"
        );
        assert_eq!(reopen_choice(id::SAVE_ALL), None);
        assert_eq!(reopen_choice("reopen-encoding:sjis"), None);
        assert_eq!(reopen_menu_label(), "文字コードを指定して開き直す");
    }

    #[test]
    fn ウィンドウの先頭は次のタブと前のタブ() {
        let items: Vec<_> = tab_items().iter().map(|(t, _, a)| (*t, *a)).collect();
        assert_eq!(
            items,
            [
                ("次のタブを表示", "Ctrl+Tab"),
                ("前のタブを表示", "Ctrl+Shift+Tab")
            ]
        );
    }

    #[test]
    fn 表示にはエージェントの編集とコメントがこの順で並ぶ() {
        let items: Vec<_> = view_items().iter().map(|(t, _, a)| (*t, *a)).collect();
        assert_eq!(
            items,
            [
                ("エージェントの編集", "CmdOrCtrl+Shift+E"),
                ("コメント", "CmdOrCtrl+Alt+Shift+A")
            ]
        );
    }

    #[test]
    fn 表示の大きさの項目は拡大_縮小_実際のサイズの順で_折り返しは_option_z() {
        let items: Vec<_> = zoom_items().iter().map(|(t, _, a)| (*t, *a)).collect();
        assert_eq!(
            items,
            [
                ("拡大", "CmdOrCtrl+="),
                ("縮小", "CmdOrCtrl+-"),
                ("実際のサイズ", "CmdOrCtrl+0")
            ]
        );
        assert_eq!(
            line_wrapping_item(),
            ("行を折り返す", id::LINE_WRAPPING, "Alt+Z")
        );
    }

    #[test]
    fn 拡大は_36_で_縮小は_9_で押せず_実際のサイズはいつも押せる() {
        // EDIT-041
        assert_eq!(zoom_item_states(36), [false, true, true]);
        assert_eq!(zoom_item_states(9), [true, false, true]);
        assert_eq!(zoom_item_states(14), [true, true, true]);
    }

    #[test]
    fn 大きさと折り返しの項目は設定の変え方に対応する() {
        assert_eq!(
            editor_display_change(id::ZOOM_IN),
            Some(EditorSettingsChange::StepFontSize(1))
        );
        assert_eq!(
            editor_display_change(id::ZOOM_OUT),
            Some(EditorSettingsChange::StepFontSize(-1))
        );
        assert_eq!(
            editor_display_change(id::ACTUAL_SIZE),
            Some(EditorSettingsChange::ActualSize)
        );
        assert_eq!(
            editor_display_change(id::LINE_WRAPPING),
            Some(EditorSettingsChange::ToggleLineWrapping)
        );
        assert_eq!(editor_display_change(id::CHAT), None);
    }

    #[test]
    fn 編集のエージェントの編集には_4_つの項目がこの順で並ぶ() {
        // APP-097: 「次のエージェントの編集」・「前のエージェントの編集」・区切り・「確認済みにする」・「取り消す」。
        assert_eq!(agent_edit_menu_label(), "エージェントの編集");
        let items: Vec<_> = agent_edit_items()
            .iter()
            .map(|(t, _, a, _)| (*t, *a))
            .collect();
        assert_eq!(
            items,
            [
                ("次のエージェントの編集", "CmdOrCtrl+Alt+]"),
                ("前のエージェントの編集", "CmdOrCtrl+Alt+["),
                ("確認済みにする", "CmdOrCtrl+Alt+Enter"),
                ("取り消す", "CmdOrCtrl+Alt+Backspace"),
            ]
        );
        assert_eq!(AGENT_EDIT_ITEMS_BEFORE_SEPARATOR, 2);
    }

    #[test]
    fn エージェントの編集の項目は画面のイベントに対応する() {
        // 画面（src/agent-edits/keyboard.ts）の MENU_AGENT_EDIT_NEXT などと同じ名前。
        assert_eq!(
            agent_edit_event(id::AGENT_EDIT_NEXT),
            Some("menu-agent-edit-next")
        );
        assert_eq!(
            agent_edit_event(id::AGENT_EDIT_PREVIOUS),
            Some("menu-agent-edit-previous")
        );
        assert_eq!(
            agent_edit_event(id::AGENT_EDIT_CONFIRM),
            Some("menu-agent-edit-confirm")
        );
        assert_eq!(
            agent_edit_event(id::AGENT_EDIT_REVERT),
            Some("menu-agent-edit-revert")
        );
        assert_eq!(agent_edit_event(id::AGENT_EDIT_MENU), None);
        assert_eq!(agent_edit_event(id::UNDO), None);
    }

    #[test]
    fn エージェントの編集の項目は前の文書のウィンドウが知らせたとおりに押せる() {
        // 前に文書のウィンドウがない（開始ウィンドウだけ）ときは押せない（APP-097）。
        assert_eq!(agent_edit_item_states(None), [false; 4]);
        let target = AgentEditTarget {
            next: true,
            confirm: false,
            revert: true,
        };
        assert_eq!(
            agent_edit_item_states(Some(target)),
            [true, true, false, true]
        );
    }

    #[test]
    fn 編集の最後はコメントを追加で_cmd_shift_k() {
        assert_eq!(
            (add_comment_label(), ADD_COMMENT_ACCELERATOR),
            ("コメントを追加", "CmdOrCtrl+Shift+K")
        );
        assert_ne!(EDITOR_ADD_COMMENT, id::ADD_COMMENT);
        assert_eq!(table_context_choice(EDITOR_ADD_COMMENT), None);
    }

    #[test]
    fn 編集の検索には_5_つの項目がこの順で並ぶ() {
        // APP-088
        assert_eq!(find_menu_label(), "検索");
        let items: Vec<_> = find_items().iter().map(|(t, _, a, _)| (*t, *a)).collect();
        assert_eq!(
            items,
            [
                ("検索…", "CmdOrCtrl+F"),
                ("検索と置換…", "CmdOrCtrl+Alt+F"),
                ("次を検索", "CmdOrCtrl+G"),
                ("前を検索", "CmdOrCtrl+Shift+G"),
                ("選択部分を検索に使用", "CmdOrCtrl+E"),
            ]
        );
    }

    #[test]
    fn 検索の項目は画面のイベントに対応する() {
        // 画面（src/editor/edit-menu.ts）の MENU_FIND などと同じ名前。
        assert_eq!(find_event(id::FIND), Some("menu-find"));
        assert_eq!(find_event(id::FIND_REPLACE), Some("menu-find-replace"));
        assert_eq!(find_event(id::FIND_NEXT), Some("menu-find-next"));
        assert_eq!(find_event(id::FIND_PREVIOUS), Some("menu-find-previous"));
        assert_eq!(
            find_event(id::USE_SELECTION_FOR_FIND),
            Some("menu-use-selection-for-find")
        );
        assert_eq!(find_event(id::FIND_MENU), None);
        assert_eq!(find_event(id::UNDO), None);
    }

    #[test]
    fn 表示の最後はチャットで_ctrl_cmd_i() {
        let (text, item_id, accelerator) = chat_item();
        assert_eq!((text, accelerator), ("チャット", "Ctrl+Cmd+I"));
        assert_eq!(item_id, id::CHAT);
        assert_eq!(MENU_CHAT, "menu-chat", "画面はこのイベントで欄を出す・隠す");
    }

    #[test]
    fn コメントを追加の次はエージェントに知らせるで_cmd_shift_enter() {
        let (text, item_id, accelerator) = notify_agent_item();
        assert_eq!(
            (text, accelerator),
            ("エージェントに知らせる", "CmdOrCtrl+Shift+Enter")
        );
        assert_eq!(item_id, id::NOTIFY_AGENT);
        assert_eq!(
            MENU_NOTIFY_AGENT, "menu-notify-agent",
            "画面はこのイベントで知らせる"
        );
    }

    #[test]
    fn エージェントに知らせるは選んでいるタブのある文書のウィンドウが前のときだけ押せる() {
        // 開始ウィンドウ・設定のウィンドウなどが前（文書のウィンドウが前にない）。
        assert!(!notify_agent_enabled(None, false));
        // タブが 0 個のフォルダのウィンドウが前。
        assert!(!notify_agent_enabled(Some("window-1"), true));
        assert!(notify_agent_enabled(Some("window-1"), false));
    }

    /// `except` を除く、アプリのメニューの項目のショートカット。
    fn accelerators_except(except: &str) -> Vec<&'static str> {
        let mut accelerators: Vec<&str> = Vec::new();
        accelerators.extend(APP_ITEMS.iter().filter_map(|i| i.label()?.1));
        accelerators.push(QUIT_ALTERNATE_ACCELERATOR);
        accelerators.extend(file_items().iter().map(|i| i.2));
        accelerators.extend(document_items().iter().map(|i| i.2));
        accelerators.extend(save_as_items().iter().filter_map(|i| i.2));
        accelerators.extend(relocate_items().iter().filter_map(|i| i.2));
        accelerators.push(print_item().2);
        accelerators.extend(find_items().iter().map(|i| i.2));
        accelerators.extend(agent_edit_items().iter().map(|i| i.2));
        accelerators.push(ADD_COMMENT_ACCELERATOR);
        accelerators.push(SIDEBAR_ACCELERATOR);
        accelerators.extend(preview_items().iter().filter_map(|i| i.2));
        accelerators.extend(view_items().iter().map(|i| i.2));
        accelerators.extend(zoom_items().iter().map(|i| i.2));
        accelerators.push(line_wrapping_item().2);
        accelerators.extend(tab_items().iter().map(|i| i.2));
        accelerators.push(chat_item().2);
        accelerators.push(notify_agent_item().2);
        let index = accelerators
            .iter()
            .position(|a| *a == except)
            .expect("除く項目のショートカットがある");
        accelerators.remove(index);
        accelerators
    }

    #[test]
    fn チャットの_ctrl_cmd_i_はほかの項目のショートカットと重ならない() {
        let accelerators = accelerators_except(chat_item().2);
        assert!(!accelerators.contains(&chat_item().2), "{accelerators:?}");
    }

    #[test]
    fn エージェントに知らせるの_cmd_shift_enter_はほかの項目のショートカットと重ならない() {
        let accelerators = accelerators_except(notify_agent_item().2);
        assert!(
            !accelerators.contains(&notify_agent_item().2),
            "{accelerators:?}"
        );
        // Cmd+Enter・Cmd+Option+Enter（「確認済みにする」）とも別のキー。
        assert!(accelerators.contains(&"CmdOrCtrl+Alt+Enter"));
    }

    #[test]
    fn 表示の先頭は表で表示とテキストで表示() {
        let items: Vec<_> = view_mode_items().iter().map(|(t, _)| *t).collect();
        assert_eq!(items, ["表で表示", "テキストで表示"]);
    }

    #[test]
    fn 表の出し方の項目は表の文書のときだけ押せ_今の出し方にチェックを付ける() {
        assert_eq!(view_mode_states(None), [(false, false), (false, false)]);
        assert_eq!(
            view_mode_states(Some(ViewMode::Table)),
            [(true, true), (true, false)]
        );
        assert_eq!(
            view_mode_states(Some(ViewMode::Text)),
            [(true, false), (true, true)]
        );
    }

    #[test]
    fn 表で表示のあとにプレビューを横に表示とプレビューだけを表示が並ぶ() {
        let items: Vec<_> = preview_items().iter().map(|(t, _, a)| (*t, *a)).collect();
        assert_eq!(
            items,
            [
                ("プレビューを横に表示", Some("CmdOrCtrl+Shift+V")),
                ("プレビューだけを表示", None)
            ]
        );
    }

    #[test]
    fn プレビューの項目は_markdown_の文書のときだけ押せ_今の出し方にチェックを付ける() {
        assert_eq!(preview_mode_states(None), [(false, false), (false, false)]);
        assert_eq!(
            preview_mode_states(Some(PreviewMode::Editor)),
            [(true, false), (true, false)]
        );
        assert_eq!(
            preview_mode_states(Some(PreviewMode::Split)),
            [(true, true), (true, false)]
        );
        assert_eq!(
            preview_mode_states(Some(PreviewMode::Only)),
            [(true, false), (true, true)]
        );
    }

    #[test]
    fn 画面のプレビューの出し方の名前を読む() {
        let read = |json: &str| serde_json::from_str::<Option<PreviewMode>>(json).unwrap();
        assert_eq!(read("\"editor\""), Some(PreviewMode::Editor));
        assert_eq!(read("\"split\""), Some(PreviewMode::Split));
        assert_eq!(read("\"only\""), Some(PreviewMode::Only));
        assert_eq!(read("null"), None);
    }

    #[test]
    fn 画面の出し方の名前を読む() {
        let read = |json: &str| serde_json::from_str::<Option<ViewMode>>(json).unwrap();
        assert_eq!(read("\"table\""), Some(ViewMode::Table));
        assert_eq!(read("\"text\""), Some(ViewMode::Text));
        assert_eq!(read("null"), None);
    }

    #[test]
    fn 表のメニューの項目の_id_は頭を付けて戻せる() {
        let item = table_context_item_id("3:insert-row-below");
        assert_eq!(item, "table-context:3:insert-row-below");
        assert_eq!(table_context_choice(&item), Some("3:insert-row-below"));
        assert_eq!(table_context_choice(id::UNDO), None);
    }

    #[test]
    fn 項目の_id_は互いに違う() {
        let ids = [
            id::NEW_FILE,
            id::OPEN_FILE,
            id::OPEN_FOLDER,
            id::SIDEBAR,
            id::CLOSE_TAB,
            id::CLOSE_WINDOW,
            id::SAVE,
            id::SAVE_ALL,
            id::SAVE_AS,
            id::DUPLICATE,
            id::RENAME,
            id::MOVE,
            id::REVERT,
            id::PRINT,
            id::SETTINGS,
            id::CONNECTION,
            id::QUIT,
            id::UNDO,
            id::REDO,
            id::AGENT_EDITS,
            id::COMMENTS,
            id::ADD_COMMENT,
            id::NOTIFY_AGENT,
            EDITOR_ADD_COMMENT,
            id::VIEW_TABLE,
            id::VIEW_TEXT,
            id::PREVIEW_SPLIT,
            id::PREVIEW_ONLY,
            id::NEXT_TAB,
            id::PREVIOUS_TAB,
            id::CHAT,
            id::ZOOM_IN,
            id::ZOOM_OUT,
            id::ACTUAL_SIZE,
            id::LINE_WRAPPING,
            id::FIND_MENU,
            id::FIND,
            id::FIND_REPLACE,
            id::FIND_NEXT,
            id::FIND_PREVIOUS,
            id::USE_SELECTION_FOR_FIND,
            id::AGENT_EDIT_MENU,
            id::AGENT_EDIT_NEXT,
            id::AGENT_EDIT_PREVIOUS,
            id::AGENT_EDIT_CONFIRM,
            id::AGENT_EDIT_REVERT,
            crate::recent::MENU_ID,
            crate::recent::CLEAR_ID,
        ];
        let unique: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len());
    }
}
