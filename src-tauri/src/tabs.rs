//! 文書のウィンドウのタブ（`docs/spec/app.md` の「タブ」）の、ウィンドウと画面への橋渡し。
//!
//! タブの並びと選んでいるタブは `with_editor_core::tabs::Tabs` が持つ（[`TabState`]）。変えたら [`refresh`] で、
//! そのウィンドウの画面に [`DOCUMENT_TABS`] を送り、ウィンドウの題名を選んでいるタブの文書のものにし、
//! ウィンドウの閉じるボタンの点（どれかのタブの文書が未保存か）を出し入れし、「ウィンドウ」のメニューの
//! 「次のタブを表示」「前のタブを表示」を押せるかを決め直す。
//!
//! [`TabState`] のロックは短く持ち、持ったまま文書（`DocumentWindows`）や保存の関数を呼ばない
//! （保存の状態の知らせは文書のロックの中から来て、ここのロックを取るため）。

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use with_editor_core::{
    folders::{folder_name, folder_window_title},
    mcp::{HumanSelection, SelectionSource},
    save::window_title,
    sync::DocumentWindows,
    tabs::Tabs,
    text::Charset,
};

use crate::{
    closing::front_document_label,
    commands::{agent_edits::AgentEditTargets, comments::CommentTargets},
    menu::{self, PreviewMode, ViewMode},
};

/// 文書のウィンドウの画面に、タブの並びと選んでいるタブを送るイベント。中身は [`TabsPayload`]。
pub const DOCUMENT_TABS: &str = "document-tabs";

/// 文書のウィンドウとそのタブ。
#[derive(Debug, Default)]
pub struct TabState(Mutex<Tabs>);

impl TabState {
    pub fn lock(&self) -> MutexGuard<'_, Tabs> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 文書 `document` のタブがあるウィンドウのラベル。
    pub fn window_of(&self, document: &str) -> Option<String> {
        self.lock().window_of(document).map(str::to_owned)
    }

    /// ウィンドウ `label` の選んでいるタブの文書の ID（タブが 0 個のフォルダのウィンドウなら `None`）。
    pub fn selected(&self, label: &str) -> Option<String> {
        self.lock()
            .window(label)
            .and_then(|w| w.selected().map(str::to_owned))
    }

    /// ウィンドウ `label` がフォルダのウィンドウなら、開いたフォルダ。
    pub fn folder(&self, label: &str) -> Option<std::path::PathBuf> {
        self.lock()
            .window(label)
            .and_then(|w| w.folder().map(std::path::Path::to_owned))
    }
}

/// MCP の `list_documents` の `active`・`focused` を、呼ばれた時点のタブの状態から決める関数
/// （`docs/spec/mcp.md` の「`active` と `focused`」）。タブを選んだ・文書のウィンドウが前に出たときに [`TabState`] を
/// その場で変えるので、そのすぐあとに呼ばれても新しい状態を返す。
pub fn selection_source<R: Runtime>(app: AppHandle<R>) -> SelectionSource {
    Arc::new(move || {
        let (Some(tabs), Some(document_windows)) = (
            app.try_state::<TabState>(),
            app.try_state::<DocumentWindows>(),
        ) else {
            return HumanSelection::default();
        };
        // タブのロックは短く持ち、文書の登録を見る前に外す。
        let selected = tabs.lock().selected_documents();
        HumanSelection::resolve(&selected, &document_windows)
    })
}

/// 文書のウィンドウごとの、選んでいるタブの出し方（画面がコマンドで知らせる。当たらない文書なら `None`）。
#[derive(Debug)]
pub struct WindowModes<T>(Mutex<HashMap<String, Option<T>>>);

impl<T> Default for WindowModes<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T: Copy> WindowModes<T> {
    /// ウィンドウ `label` の出し方を `mode` にする。
    pub fn set(&self, label: &str, mode: Option<T>) {
        self.lock().insert(label.to_owned(), mode);
    }

    /// ウィンドウ `label` の出し方。知らされていなければ `None`。
    pub fn get(&self, label: &str) -> Option<T> {
        self.lock().get(label).copied().flatten()
    }

    /// 閉じたウィンドウ `label` を忘れる。
    pub fn remove(&self, label: &str) {
        self.lock().remove(label);
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Option<T>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// 表の文書の出し方（`document_view_mode`。表の文書でなければ `None`）。メニューの「表で表示」「テキストで表示」は、
/// 前にある文書のウィンドウのものに合わせる。
pub type ViewModes = WindowModes<ViewMode>;

/// Markdown の文書のプレビューの出し方（`document_preview_mode`。Markdown の文書でなければ `None`）。メニューの
/// 「プレビューを横に表示」「プレビューだけを表示」は、前にある文書のウィンドウのものに合わせる。
pub type PreviewModes = WindowModes<PreviewMode>;

/// 画面に送る 1 つのタブ。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabInfo {
    pub document_id: String,
    /// ファイル名。名称未設定の文書は `名称未設定` などの名前。
    pub name: String,
    /// 絶対パス（タブのツールチップと、同じ名前のタブの区別に使う）。名称未設定の文書は `None`。
    pub path: Option<String>,
    /// 未保存の印。
    pub dirty: bool,
}

/// フォルダのウィンドウの開いたフォルダ（`docs/spec/folders.md`）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInfo {
    /// シンボリックリンクを解いた先の絶対パス。
    pub path: String,
    /// フォルダの名前（サイドバーの見出しと題名）。
    pub name: String,
}

/// [`DOCUMENT_TABS`] の中身と、`document_window_tabs` の戻り値。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabsPayload {
    /// 変えるたびに増える番号。画面はこれより古い知らせを捨てる。
    pub revision: u64,
    /// タブ。左から順。
    pub tabs: Vec<TabInfo>,
    /// 選んでいるタブの文書の ID。タブが 0 個のフォルダのウィンドウなら `None`。
    pub selected: Option<String>,
    /// フォルダのウィンドウなら、開いたフォルダ。
    pub folder: Option<FolderInfo>,
}

/// ウィンドウ `label` のタブ。ウィンドウがなければ `None`。
pub fn payload<R: Runtime>(app: &AppHandle<R>, label: &str) -> Option<TabsPayload> {
    let (revision, documents, selected, folder) = {
        let tabs = app.state::<TabState>();
        let tabs = tabs.lock();
        let window = tabs.window(label)?;
        (
            tabs.revision(),
            window.tabs().to_vec(),
            window.selected().map(str::to_owned),
            window.folder().map(|folder| FolderInfo {
                path: folder.to_string_lossy().into_owned(),
                name: folder_name(folder),
            }),
        )
    };
    let document_windows = app.state::<DocumentWindows>();
    let tabs = documents
        .into_iter()
        .filter_map(|id| {
            let document = document_windows.document(&id)?;
            let dirty = document_windows
                .save_status(&id)
                .is_some_and(|status| status.dirty);
            Some(TabInfo {
                document_id: id,
                name: document.name(),
                path: document
                    .path()
                    .map(|path| path.to_string_lossy().into_owned()),
                dirty,
            })
        })
        .collect();
    Some(TabsPayload {
        revision,
        tabs,
        selected,
        folder,
    })
}

/// ウィンドウの題名。フォルダのウィンドウは後ろにフォルダの名前を足し、タブが 0 個ならフォルダの名前だけにする。
/// 選んでいるタブの文書がまだ登録にない（作りかけ）なら `None`（題名を変えない）。
fn title_of(payload: &TabsPayload) -> Option<String> {
    let selected = payload
        .selected
        .as_ref()
        .and_then(|id| payload.tabs.iter().find(|tab| &tab.document_id == id))
        .map(|tab| (tab.name.as_str(), tab.dirty));
    match (&payload.folder, selected) {
        (Some(folder), selected) if selected.is_some() || payload.selected.is_none() => {
            Some(folder_window_title(selected, &folder.name))
        }
        (None, Some((name, dirty))) => Some(window_title(name, dirty)),
        _ => None,
    }
}

/// ウィンドウ `label` のタブが変わった（並び・選んでいるタブ・名前・未保存の印）。画面に送り、題名とメニューを
/// 合わせる。
pub fn refresh<R: Runtime>(app: &AppHandle<R>, label: &str) {
    if let Some(payload) = payload(app, label) {
        if let Some(window) = app.get_webview_window(label)
            && let Some(title) = title_of(&payload)
            && let Err(e) = window.set_title(&title)
        {
            eprintln!("{label} の題名を変えられない: {e}");
        }
        set_document_edited(app, label, payload.tabs.iter().any(|tab| tab.dirty));
        // 送れないのはウィンドウがまだ読み込み中かないときだけで、画面は読み込んだらコマンドで取り直す。
        let _ = app.emit_to(label, DOCUMENT_TABS, payload);
    }
    update_menu(app, front_document_label(app).as_deref());
    // タブの並び・選んでいるタブ・パスが変わったら、ウィンドウの記録を書き直す（docs/spec/app.md の「書く時点」）。
    if let Some(state) = app.try_state::<crate::relaunch::SessionState>() {
        state.touch();
    }
}

/// 「次のタブを表示」「前のタブを表示」は、前にある文書のウィンドウ `front` にタブが 2 つ以上あるときだけ押せる。
/// 「文字コードを指定して開き直す」は `front` の選んでいるタブの文書の文字コードに ✓ を付ける。
/// 「表で表示」「テキストで表示」「プレビューを横に表示」「プレビューだけを表示」は `front` の選んでいるタブの
/// 出し方に合わせる。「コメントを追加」は `front` の
/// 選んでいるタブで文字を選んでいるときだけ押せる。「別名で保存…」「複製…」は文書のウィンドウが 1 つでもあり、`front` がタブ 0 個の
/// フォルダのウィンドウでないときに押せる（「複製…」は、そのうえ選んでいるタブの文書が名称未設定の文書でないとき）。
/// 「名称変更…」「移動…」は、そのうえ `front` の選んでいるタブの文書に `ファイルが見つかりません` の帯が出ておらず、
/// 名称未設定の文書でないときに押せる。「最後に保存した版に戻す」は、そのうえその文書が未保存のときに押せる。
/// 名称未設定の文書は文字コードを指定して開き直せない（`docs/spec/files.md` の「新しく作る」）。
pub fn update_menu<R: Runtime>(app: &AppHandle<R>, front: Option<&str>) {
    let enabled = front.is_some_and(|label| app.state::<TabState>().lock().can_step(label));
    menu::set_tab_items_enabled(app, enabled);
    let mode = front.and_then(|label| app.state::<ViewModes>().get(label));
    menu::set_view_mode_items(app, mode);
    let preview = front.and_then(|label| app.state::<PreviewModes>().get(label));
    menu::set_preview_mode_items(app, preview);
    let can_comment = front.is_some_and(|label| app.state::<CommentTargets>().get(label));
    menu::set_add_comment_enabled(app, can_comment);
    // 「エージェントの編集」の項目は、前にある文書のウィンドウが知らせたとおりに押せる（docs/spec/agent-edits.md）。
    let agent_edit = front.map(|label| app.state::<AgentEditTargets>().get(label));
    menu::set_agent_edit_items(app, menu::agent_edit_item_states(agent_edit));
    menu::set_reopen_items(app, front.and_then(|label| reopenable(app, label)));
    // タブが 0 個のフォルダのウィンドウが前にあるときは、文書の表示の項目を押せない（docs/spec/folders.md）。
    let empty = front.is_some_and(|label| {
        app.state::<TabState>()
            .lock()
            .window(label)
            .is_some_and(|w| w.selected().is_none())
    });
    menu::set_document_view_items_enabled(app, !empty);
    let sidebar = front
        .filter(|label| app.state::<TabState>().folder(label).is_some())
        .map(|label| app.state::<crate::folders::SidebarHidden>().visible(label));
    menu::set_sidebar_item(app, sidebar);
    // 文書のウィンドウが 1 つもないとき・タブが 0 個のフォルダのウィンドウが前にあるときは、「別名で保存…」「複製…」を
    // 押せない（docs/spec/files.md）。
    let can_save_as = !app.state::<DocumentWindows>().is_empty() && !empty;
    // 選んでいるタブの文書が名称未設定の文書なら、「複製…」「名称変更…」「移動…」「最後に保存した版に戻す」は押せない。
    let untitled = front.is_some_and(|label| selected_is_untitled(app, label));
    menu::set_save_as_items_enabled(app, can_save_as, !untitled);
    // 「名称変更…」「移動…」は、そのうえ選んでいるタブの文書に `ファイルが見つかりません` の帯が出ているときも押せない。
    let missing = front.is_some_and(|label| {
        app.state::<TabState>()
            .selected(label)
            .and_then(|document| app.state::<DocumentWindows>().save_status(&document))
            .is_some_and(|status| status.missing)
    });
    menu::set_relocate_items_enabled(app, can_save_as && !missing && !untitled);
    // 「最後に保存した版に戻す」は、そのうえ選んでいるタブの文書が未保存のときだけ押せる。
    let dirty = front.is_some_and(|label| {
        app.state::<TabState>()
            .selected(label)
            .and_then(|document| app.state::<DocumentWindows>().save_status(&document))
            .is_some_and(|status| status.dirty)
    });
    menu::set_revert_item_enabled(app, can_save_as && !missing && !untitled && dirty);
    // 「検索」の項目は、前に文書のウィンドウがあるときだけ押せる（docs/spec/editor.md の「メニューとキー」）。
    menu::set_find_items_enabled(app, front.is_some());
    // 「プリント…」は、前にあるウィンドウが選んでいるタブのある文書のウィンドウのときだけ押せる（docs/spec/app.md）。
    menu::set_print_item_enabled(app, menu::print_item_enabled(front, empty));
    // 「チャット」は、前にあるウィンドウが文書のウィンドウ（タブが 0 個のフォルダのウィンドウを含む）のときだけ押せる
    // （docs/spec/chat.md の「出す・隠す」）。
    menu::set_chat_item_enabled(app, front.is_some());
    // 「エージェントに知らせる」は、前にあるウィンドウが選んでいるタブのある文書のウィンドウのときだけ押せる
    // （docs/spec/chat.md の「エージェントに知らせる」）。
    menu::set_notify_agent_enabled(app, menu::notify_agent_enabled(front, empty));
}

/// ウィンドウ `label` の選んでいるタブの文書が名称未設定の文書か。
fn selected_is_untitled<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    app.state::<TabState>()
        .selected(label)
        .and_then(|document| app.state::<DocumentWindows>().document(&document))
        .is_some_and(|document| document.is_untitled())
}

/// ウィンドウ `label` の選んでいるタブの文書を開き直せるなら、その文書の文字コード（`ファイルが見つかりません` の帯が
/// 出ている文書と名称未設定の文書は開き直せない。docs/spec/files.md の「開き直す」の「入口と一覧」）。
fn reopenable<R: Runtime>(app: &AppHandle<R>, label: &str) -> Option<Charset> {
    if selected_is_untitled(app, label) {
        return None;
    }
    let document = app.state::<TabState>().selected(label)?;
    let status = app.state::<DocumentWindows>().save_status(&document)?;
    if status.missing {
        return None;
    }
    Charset::from_name(&status.encoding)
}

/// 文書 `document` のタブを選び、そのウィンドウを最小化から戻して前に出す（閉じられないときのダイアログの前など）。
/// そのウィンドウのラベルを返す。
pub fn select_and_show<R: Runtime>(app: &AppHandle<R>, document: &str) -> Option<String> {
    let label = app.state::<TabState>().lock().select(document)?;
    refresh(app, &label);
    if let Some(window) = app.get_webview_window(&label) {
        let shown = window
            .unminimize()
            .and_then(|()| window.show())
            .and_then(|()| window.set_focus());
        if let Err(e) = shown {
            eprintln!("{label} を前に出せない: {e}");
        }
    }
    Some(label)
}

/// 文書のウィンドウ `label` の閉じるボタンの中に、未保存の印の黒い点を出す（`edited`）・消す（`docs/spec/files.md` の
/// 「未保存」）。Tauri には API がないので、macOS では `NSWindow` の `setDocumentEdited:` を呼ぶ。main thread でなければ
/// main thread で呼び直す（ウィンドウはそのときに探し直す）。
fn set_document_edited<R: Runtime>(app: &AppHandle<R>, label: &str, edited: bool) {
    #[cfg(target_os = "macos")]
    {
        use objc2::MainThreadMarker;
        use objc2_app_kit::NSWindow;
        if MainThreadMarker::new().is_none() {
            let handle = app.clone();
            let target = label.to_owned();
            if let Err(e) =
                app.run_on_main_thread(move || set_document_edited(&handle, &target, edited))
            {
                eprintln!("{label} の閉じるボタンの点を変えられない: {e}");
            }
            return;
        }
        let Some(window) = app.get_webview_window(label) else {
            return;
        };
        match window.ns_window() {
            // SAFETY: main thread で、Tauri の `ns_window` が返した生きているウィンドウの `NSWindow` を指す。
            Ok(ns_window) => unsafe { &*ns_window.cast::<NSWindow>() }.setDocumentEdited(edited),
            Err(e) => eprintln!("{label} の閉じるボタンの点を変えられない: {e}"),
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, label, edited);
}
