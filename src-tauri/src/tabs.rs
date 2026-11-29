//! 文書のウィンドウのタブ（`docs/spec/app.md` の「タブ」）の、ウィンドウと画面への橋渡し。
//!
//! タブの並びと選んでいるタブは `with_editor_core::tabs::Tabs` が持つ（[`TabState`]）。変えたら [`refresh`] で、
//! そのウィンドウの画面に [`DOCUMENT_TABS`] を送り、ウィンドウの題名を選んでいるタブの文書のものにし、
//! 「ウィンドウ」のメニューの「次のタブを表示」「前のタブを表示」を押せるかを決め直す。
//!
//! [`TabState`] のロックは短く持ち、持ったまま文書（`DocumentWindows`）や自動保存の関数を呼ばない
//! （自動保存の知らせは文書のロックの中から来て、ここのロックを取るため）。

use std::sync::{Mutex, MutexGuard};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use with_editor_core::{autosave::window_title, sync::DocumentWindows, tabs::Tabs};

use crate::{closing::front_document_label, menu};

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

    /// ウィンドウ `label` の選んでいるタブの文書の ID。
    pub fn selected(&self, label: &str) -> Option<String> {
        self.lock().window(label).map(|w| w.selected().to_owned())
    }
}

/// 画面に送る 1 つのタブ。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabInfo {
    pub document_id: String,
    /// ファイル名。
    pub name: String,
    /// 絶対パス（タブのツールチップと、同じ名前のタブの区別に使う）。
    pub path: String,
    /// 未保存の印。
    pub dirty: bool,
}

/// [`DOCUMENT_TABS`] の中身と、`document_window_tabs` の戻り値。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabsPayload {
    /// 変えるたびに増える番号。画面はこれより古い知らせを捨てる。
    pub revision: u64,
    /// タブ。左から順。
    pub tabs: Vec<TabInfo>,
    /// 選んでいるタブの文書の ID。
    pub selected: String,
}

/// ウィンドウ `label` のタブ。ウィンドウがなければ `None`。
pub fn payload<R: Runtime>(app: &AppHandle<R>, label: &str) -> Option<TabsPayload> {
    let (revision, documents, selected) = {
        let tabs = app.state::<TabState>();
        let tabs = tabs.lock();
        let window = tabs.window(label)?;
        (
            tabs.revision(),
            window.tabs().to_vec(),
            window.selected().to_owned(),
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
                path: document.path().to_string_lossy().into_owned(),
                dirty,
            })
        })
        .collect();
    Some(TabsPayload {
        revision,
        tabs,
        selected,
    })
}

/// ウィンドウ `label` のタブが変わった（並び・選んでいるタブ・名前・未保存の印）。画面に送り、題名とメニューを
/// 合わせる。
pub fn refresh<R: Runtime>(app: &AppHandle<R>, label: &str) {
    if let Some(payload) = payload(app, label) {
        if let Some(window) = app.get_webview_window(label)
            && let Some(selected) = payload
                .tabs
                .iter()
                .find(|tab| tab.document_id == payload.selected)
            && let Err(e) = window.set_title(&window_title(&selected.name, selected.dirty))
        {
            eprintln!("{label} の題名を変えられない: {e}");
        }
        // 送れないのはウィンドウがまだ読み込み中かないときだけで、画面は読み込んだらコマンドで取り直す。
        let _ = app.emit_to(label, DOCUMENT_TABS, payload);
    }
    update_menu(app, front_document_label(app).as_deref());
}

/// 「次のタブを表示」「前のタブを表示」は、前にある文書のウィンドウ `front` にタブが 2 つ以上あるときだけ押せる。
pub fn update_menu<R: Runtime>(app: &AppHandle<R>, front: Option<&str>) {
    let enabled = front.is_some_and(|label| app.state::<TabState>().lock().can_step(label));
    menu::set_tab_items_enabled(app, enabled);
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
