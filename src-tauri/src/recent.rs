//! メニューの「ファイル」の「最近使った項目を開く」（`docs/spec/files.md` の「最近使った項目」）。
//!
//! 一覧と記録（`recent.json`）は `with_editor_core::recent::RecentItems` が持ち、ここはサブメニューの中身を出し直すことと、
//! 項目を選んだときに開くこと、開いた・作った・パスが変わったときに一覧に足すこと（[`record`]）だけをする。
//! macOS のシステムの最近使った項目（`NSDocumentController`）には登録しない
//! （`docs/adr/2026-11-29-recent-items-own-list.md`）。

use std::path::{Path, PathBuf};

use tauri::{
    AppHandle, Manager, Runtime,
    menu::{MenuItemBuilder, PredefinedMenuItem, Submenu},
};
use with_editor_core::{
    document::{Document, Registry},
    files::cannot_open_notice,
    recent::{self, RecentFile, RecentItems},
    sync::DocumentWindows,
};

use crate::commands::document::present;

/// サブメニュー「最近使った項目を開く」の名前と ID。
pub const MENU_LABEL: &str = "最近使った項目を開く";
pub const MENU_ID: &str = "open-recent";

/// 「メニューを消去」の名前と ID。
pub const CLEAR_LABEL: &str = "メニューを消去";
pub const CLEAR_ID: &str = "open-recent-clear";

/// 項目の ID の頭。後ろに開くパスを付ける（`open-recent:/abs/a.md`）。
pub const ITEM_PREFIX: &str = "open-recent:";

/// パス `path` を開く項目の ID。
pub fn item_id(path: &Path) -> String {
    format!("{ITEM_PREFIX}{}", path.to_string_lossy())
}

/// メニューの項目の ID が最近使った項目のものなら、開くパス。
pub fn item_choice(item_id: &str) -> Option<PathBuf> {
    item_id.strip_prefix(ITEM_PREFIX).map(PathBuf::from)
}

/// アプリのデータのフォルダ `data_dir` の記録を読んで一覧を作り、アプリの状態にする。一覧が変わるたびにメニューを
/// 出し直す。起動のときに一度だけ呼ぶ（メニューを作ったあと）。
pub fn manage<R: Runtime>(app: &AppHandle<R>, data_dir: &Path) {
    let handle = app.clone();
    let recent = RecentItems::load(RecentFile::in_data_dir(data_dir)).with_listener(
        std::sync::Arc::new(move |_| {
            let app = handle.clone();
            if let Err(e) = handle.run_on_main_thread(move || update_menu(&app)) {
                eprintln!("{MENU_LABEL} を出し直せない: {e}");
            }
        }),
    );
    app.manage(recent);
    update_menu(app);
}

/// 人間が開いた・作った・パスを変えたファイル `path` を一覧の先頭に足す（`docs/spec/files.md` の「足す時点」）。
pub fn record<R: Runtime>(app: &AppHandle<R>, path: &Path) {
    if let Some(recent) = app.try_state::<RecentItems>() {
        recent.add(path);
    }
}

/// 人間が開いた・最初の保存で書いた・パスを変えた文書 `document` のパスを一覧の先頭に足す（[`record`]）。名称未設定の
/// 文書（パスがない）は足さない（`docs/spec/files.md` の「足す時点」）。
pub fn record_document<R: Runtime>(app: &AppHandle<R>, document: &Document) {
    if let Some(path) = document.path() {
        record(app, &path);
    }
}

/// 「メニューを消去」: 一覧を空にして記録を書く。開いている文書・タブは変えない。
pub fn clear<R: Runtime>(app: &AppHandle<R>) {
    if let Some(recent) = app.try_state::<RecentItems>() {
        recent.clear();
    }
}

/// 項目を選んだとき: `path` を「開く…」で選んだときと同じに開いて一覧の先頭に動かす。すでに開いていれば、そのタブを
/// 選んでウィンドウを前に出す。開けなければ「開く」と同じダイアログを、選んだときに前にあったウィンドウ `origin` の
/// シート（なければアプリのダイアログ）で出し、その項目を一覧から消す。
pub fn open<R: Runtime>(app: &AppHandle<R>, path: &Path, origin: Option<String>) {
    let opened = match app
        .state::<DocumentWindows>()
        .open(&app.state::<Registry>(), path)
    {
        Ok(opened) => opened,
        Err(e) => {
            if let Some(recent) = app.try_state::<RecentItems>() {
                recent.remove(path);
            }
            crate::files::show_notice(app, origin.as_deref(), &e.notice());
            return;
        }
    };
    match present(app, &opened) {
        Ok(_) => record_document(app, &opened.document),
        Err(e) => crate::files::show_notice(
            app,
            origin.as_deref(),
            &cannot_open_notice(path, e.to_string()),
        ),
    }
}

/// サブメニュー「最近使った項目を開く」を空で作る（中身は [`manage`] のあと [`update_menu`] で入れる）。押せない
/// 「メニューを消去」だけを置く。
pub fn build_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Submenu<R>> {
    let submenu = Submenu::with_id(app, MENU_ID, MENU_LABEL, true)?;
    fill(app, &submenu, &[])?;
    Ok(submenu)
}

/// サブメニューの中身を今の一覧で出し直す。main thread で呼ぶ。
pub fn update_menu<R: Runtime>(app: &AppHandle<R>) {
    let paths = app
        .try_state::<RecentItems>()
        .map(|recent| recent.paths())
        .unwrap_or_default();
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(items) = menu.items() else {
        return;
    };
    for submenu in items.iter().filter_map(|item| item.as_submenu()) {
        let Some(recent_menu) = submenu.get(MENU_ID) else {
            continue;
        };
        let Some(recent_menu) = recent_menu.as_submenu() else {
            continue;
        };
        if let Err(e) = fill(app, recent_menu, &paths) {
            eprintln!("{MENU_LABEL} を出し直せない: {e}");
        }
    }
}

/// サブメニュー `submenu` の中身を消し、一覧 `paths` の項目・区切り・「メニューを消去」を置く。一覧が空なら、押せない
/// 「メニューを消去」だけを置く。
fn fill<R: Runtime>(
    app: &AppHandle<R>,
    submenu: &Submenu<R>,
    paths: &[PathBuf],
) -> tauri::Result<()> {
    while submenu.remove_at(0)?.is_some() {}
    for entry in recent::entries(paths) {
        submenu.append(&MenuItemBuilder::with_id(item_id(&entry.path), entry.label).build(app)?)?;
    }
    if !paths.is_empty() {
        submenu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    submenu.append(
        &MenuItemBuilder::with_id(CLEAR_ID, CLEAR_LABEL)
            .enabled(!paths.is_empty())
            .build(app)?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 項目の_id_は開くパスを付けて戻せる() {
        let path = Path::new("/abs/notes/a b.md");
        let item = item_id(path);
        assert_eq!(item, "open-recent:/abs/notes/a b.md");
        assert_eq!(item_choice(&item), Some(path.to_path_buf()));
        assert_eq!(item_choice(CLEAR_ID), None);
        assert_eq!(item_choice(MENU_ID), None);
    }

    #[test]
    fn サブメニューの名前と消去の名前() {
        assert_eq!(MENU_LABEL, "最近使った項目を開く");
        assert_eq!(CLEAR_LABEL, "メニューを消去");
    }
}
