//! ファイルを開く・新しく作る・別名で保存する・複製する・移動する（`docs/spec/files.md` の「開く」「新しく作る」
//! 「警告のダイアログ」「別名で保存と複製」「名称変更と移動」）の OS の画面。
//!
//! メニューの「開く…」「新規作成」「別名で保存…」「複製…」と、開始ウィンドウのボタン（`commands::files`）、帯の
//! 「別の場所に保存」（`commands::document`）から呼ぶ。OS のファイルを選ぶ画面・
//! 保存先を決める画面は、本体（Rust）から dialog のプラグインで出す。画面（WebView）には
//! dialog のプラグインの権限を与えない（`docs/adr/2026-11-28-file-dialogs-from-rust.md`）。警告のダイアログは
//! 操作を始めたウィンドウのシート（なければアプリのモーダル）で `crate::alert` から出す
//! （`docs/adr/2026-11-30-error-alerts-as-sheets.md`）。
//! どの画面にも絞り込みを置かない（どの拡張子も選べる。`docs/adr/2026-11-29-open-any-text-file.md`）。
//! 名前の決め方・保存先の画面の既定・ダイアログの文は `with_editor_core::files` に置く。
//! 「新規作成」は画面を出さずに名称未設定の文書を開き、ファイルは最初の保存（[`first_save`]）で初めて作る
//! （`docs/adr/2026-11-30-untitled-document-before-first-save.md`）。
//! 書けた・作れた・動かせたパスは最近使った項目の先頭に足す（`crate::recent::record`）。

use std::path::{Path, PathBuf};
use with_editor_core::i18n::{t, tf};

use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};
use with_editor_core::{
    closing::FirstSaved,
    document::Registry,
    files::{Notice, copy_name, first_save_directory, untitled_file_name},
    recent::RecentItems,
    save::Saved,
    sync::{DocumentWindows, Relocation},
};

use crate::{
    commands::document::{open_untitled_window, present_in},
    tabs::TabState,
};

/// ファイルを選ぶ画面を出し、選んだファイル（Cmd・Shift で複数を選べる）を新しいタブで開く。2 つ以上なら画面が返す
/// 順に開く（`crate::opening`。`docs/spec/files.md` の「複数を開くとき」）。取り消したら何もしない。開けなかったことは
/// 操作を始めたウィンドウ `origin`（「開く…」を選んだときに前にあったウィンドウ・開始ウィンドウ）のシートで知らせる。
pub fn open_file<R: Runtime>(app: &AppHandle<R>, origin: Option<String>) {
    let handle = app.clone();
    #[allow(unused_mut)]
    let mut dialog = app.dialog().file();
    // 開発用のビルドの E2E だけが、最初のフォルダを環境変数で決める（配るビルドには入らない。
    // docs/adr/2026-12-01-test-open-panel-directory-env.md）。
    #[cfg(all(feature = "webdriver", debug_assertions))]
    if let Some(directory) = crate::webdriver::open_panel_directory() {
        dialog = dialog.set_directory(directory);
    }
    dialog.pick_files(move |chosen| {
        let paths: Vec<PathBuf> = chosen
            .unwrap_or_default()
            .into_iter()
            .filter_map(local_path)
            .collect();
        if paths.is_empty() {
            return;
        }
        crate::closing::on_main(&handle, move |app| {
            crate::opening::open_paths(app, &paths, None, origin.as_deref(), |_| {});
        });
    });
}

/// 空の名称未設定の文書を新しいタブで開く（メニューの「新規作成」と開始ウィンドウの「新規作成」。
/// `docs/spec/files.md` の「新しく作る」）。保存先の画面は出さず、ファイルも作らない。作れなかったことは操作を始めた
/// ウィンドウ `origin` のシートで知らせる。
pub fn new_file<R: Runtime>(app: &AppHandle<R>, origin: Option<String>) {
    if let Err(notice) = open_untitled_window(app) {
        show_notice(app, origin.as_deref(), &notice);
    }
}

/// 文書 `label`（文書の ID）のタブのある文書のウィンドウのラベル。文書についての知らせを、そのウィンドウのシートで出す。
pub fn owner_window<R: Runtime>(app: &AppHandle<R>, label: &str) -> Option<String> {
    app.state::<TabState>().window_of(label)
}

/// 文書 `label`（文書の ID）の保存先を決める画面を、その文書のウィンドウのシートで出す。名前の欄の既定は `name`。
/// 場所の既定は今のファイルのフォルダ（名称未設定の文書は [`first_save_directory`]）。フォルダがなければ OS の既定の
/// 場所。新しいフォルダを作れ、絞り込みは置かない。
fn save_dialog<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    name: String,
) -> Option<FileDialogBuilder<R>> {
    let document = app.state::<DocumentWindows>().document(label)?;
    let owner = app.state::<TabState>().window_of(label);
    let directory = match document.path() {
        Some(path) => path.parent().map(Path::to_owned),
        None => {
            let folder = owner
                .as_deref()
                .and_then(|owner| app.state::<TabState>().folder(owner));
            let recent = app
                .try_state::<RecentItems>()
                .and_then(|recent| recent.paths().into_iter().next());
            let home = app.path().home_dir().ok();
            first_save_directory(folder.as_deref(), recent.as_deref(), home.as_deref())
        }
    };
    let mut dialog = app
        .dialog()
        .file()
        .set_file_name(name)
        .set_can_create_directories(true);
    if let Some(dir) = directory.filter(|dir| dir.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    if let Some(window) = owner.and_then(|owner| app.get_webview_window(&owner)) {
        dialog = dialog.set_parent(&window);
    }
    Some(dialog)
}

/// 名称未設定の文書 `label` の最初の保存（`docs/spec/files.md` の「新しく作る」の「最初の保存」）。その文書のタブを
/// 選んでウィンドウを最小化から戻して前に出し、名前の欄が `{名前}.md` の保存先の画面をそのウィンドウのシートで出し、
/// 決めたパスに書く。書けたら最近使った項目の先頭に足す。結果（取り消したら `None`）を main thread で `then` に渡す。
/// 呼ぶ前に、画面の変更を送り切らせておく（`crate::closing::flush_then`）。
pub fn ask_first_save<R: Runtime>(
    app: &AppHandle<R>,
    label: String,
    then: impl FnOnce(&AppHandle<R>, FirstSaved) + Send + 'static,
) {
    let Some(name) = app
        .state::<DocumentWindows>()
        .document(&label)
        .filter(|d| d.is_untitled())
        .map(|d| untitled_file_name(&d.name()))
    else {
        then(app, None);
        return;
    };
    crate::tabs::select_and_show(app, &label);
    let Some(dialog) = save_dialog(app, &label, name) else {
        then(app, None);
        return;
    };
    let handle = app.clone();
    dialog.save_file(move |chosen| {
        let chosen = chosen.and_then(local_path);
        crate::closing::on_main(&handle, move |app| {
            let saved = chosen.map(|path| {
                let windows = app.state::<DocumentWindows>();
                let saved = windows.save_untitled(&app.state::<Registry>(), &label, &path);
                if saved.is_ok()
                    && let Some(document) = windows.document(&label)
                {
                    crate::recent::record_document(app, &document);
                }
                saved
            });
            then(app, saved);
        });
    });
}

/// メニューの「保存」「別名で保存…」での名称未設定の文書の最初の保存（[`ask_first_save`]）。書かなかったときは
/// 題名 `保存できません` のダイアログを、その文書のウィンドウのシートで知らせる。
pub fn first_save<R: Runtime>(app: &AppHandle<R>, label: String) {
    let document = label.clone();
    ask_first_save(app, label, move |app, saved| {
        if let Some(Err(e)) = saved {
            show_notice(
                app,
                owner_window(app, &document).as_deref(),
                &e.first_save_notice(),
            );
        }
    });
}

/// 文書 `label`（文書の ID）を、保存先を決める画面で決めたパスに書き、文書をそのパスの文書にする（メニューの
/// 「別名で保存…」と帯の「別の場所に保存」。`docs/spec/files.md` の「別名で保存と複製」）。名前の欄の既定は今の
/// ファイル名。取り消したら何もしない。使えない名前・ほかのタブで開いている文書を決めたときはダイアログで知らせる。
/// 書けなかったことは帯で知らせる。今のパスを決めたときはメニューの「保存」と同じに上書きを確かめる。
/// 呼ぶ前に、画面の変更を送り切らせておく（`crate::closing::flush_then`）。
pub fn save_as<R: Runtime>(app: &AppHandle<R>, label: String) {
    let Some(document) = app.state::<DocumentWindows>().document(&label) else {
        return;
    };
    // 名称未設定の文書の「別名で保存…」は最初の保存にする。
    if document.is_untitled() {
        first_save(app, label);
        return;
    }
    let name = document.name();
    let Some(dialog) = save_dialog(app, &label, name) else {
        return;
    };
    let handle = app.clone();
    dialog.save_file(move |chosen| {
        let Some(path) = chosen.and_then(local_path) else {
            return;
        };
        let saved =
            handle
                .state::<DocumentWindows>()
                .save_as(&handle.state::<Registry>(), &label, &path);
        match saved {
            // 書けたパスを最近使った項目の先頭に足す（前のパスは残す）。
            Ok(Saved::Written) => {
                if let Some(document) = handle.state::<DocumentWindows>().document(&label) {
                    crate::recent::record_document(&handle, &document);
                }
            }
            Ok(Saved::NeedsConfirmation) => {
                let app = handle.clone();
                if let Err(e) =
                    handle.run_on_main_thread(move || crate::closing::ask_overwrite(&app, label))
                {
                    eprintln!("上書きの確かめを出せない: {e}");
                }
            }
            Err(e) => match e.notice() {
                Some(notice) => {
                    show_notice(&handle, owner_window(&handle, &label).as_deref(), &notice)
                }
                None => eprintln!("{label} を {} に保存できない: {e}", path.display()),
            },
        }
    });
}

/// 文書 `label`（文書の ID）の今の内容を、保存先を決める画面で決めたパスに書き、新しい文書として元の文書のタブの
/// すぐ右に開いて選ぶ（メニューの「複製…」。`docs/spec/files.md` の「複製」）。名前の欄の既定は
/// `{拡張子を除いた名前} のコピー.{拡張子}`。取り消したら何もしない。作れなかったときはダイアログで知らせ、元の文書は
/// 変えない。呼ぶ前に、画面の変更を送り切らせておく（`crate::closing::flush_then`）。
pub fn duplicate<R: Runtime>(app: &AppHandle<R>, label: String) {
    let Some(name) = app
        .state::<DocumentWindows>()
        .document(&label)
        .map(|d| copy_name(&d.name()))
    else {
        return;
    };
    let Some(dialog) = save_dialog(app, &label, name) else {
        return;
    };
    let handle = app.clone();
    dialog.save_file(move |chosen| {
        let Some(path) = chosen.and_then(local_path) else {
            return;
        };
        let duplicated =
            handle
                .state::<DocumentWindows>()
                .duplicate(&handle.state::<Registry>(), &label, &path);
        let opened = match duplicated {
            Ok(Some(opened)) => opened,
            Ok(None) => return,
            Err(e) => {
                show_notice(
                    &handle,
                    owner_window(&handle, &label).as_deref(),
                    &e.notice(),
                );
                return;
            }
        };
        let app = handle.clone();
        let presented = handle.run_on_main_thread(move || {
            // 元の文書のタブを選び、そのすぐ右に置く（docs/spec/app.md の「開く先」）。
            let window = app.state::<TabState>().lock().select(&label);
            match present_in(&app, window.as_deref(), &opened) {
                Ok(_) => crate::recent::record_document(&app, &opened.document),
                Err(e) => show_notice(
                    &app,
                    window.as_deref(),
                    &Notice::new(
                        t("files.cannotCreate"),
                        tf("files.cannotCreateReason", &[("reason", &e)]),
                    ),
                ),
            }
        });
        if let Err(e) = presented {
            eprintln!("複製した文書を出せない: {e}");
        }
    });
}

/// 文書 `label`（文書の ID）のファイルを、フォルダを選ぶ画面で選んだフォルダに動かし、文書をそのパスの文書にする
/// （メニューの「移動…」。`docs/spec/files.md` の「名称変更と移動」）。画面はその文書のウィンドウのシートで出し、決める
/// ボタンは `移動`、既定の場所は今のファイルのフォルダ。取り消したとき・今のファイルのフォルダを選んだときは何もしない。
/// 動かせなかったとき・元のファイルを消せなかったときはダイアログで知らせる。ファイルの中身は書かないので、送り切らせない。
pub fn move_document<R: Runtime>(app: &AppHandle<R>, label: String) {
    let Some(document) = app.state::<DocumentWindows>().document(&label) else {
        return;
    };
    // 名称未設定の文書は動かせない（「移動…」は押せない）。
    let Some(path) = document.path() else {
        return;
    };
    let directory = path.parent().filter(|dir| dir.is_dir());
    let owner = app.state::<TabState>().window_of(&label);
    let handle = app.clone();
    crate::folder_panel::pick_folder(
        app,
        owner.as_deref(),
        t("files.move.prompt"),
        directory,
        move |chosen| {
            let Some(folder) = chosen else {
                return;
            };
            // 別のボリュームへは中身を写すので、main thread をふさがないよう別のスレッドで動かす。
            let spawned = std::thread::Builder::new()
                .name("move".into())
                .spawn(move || {
                    let moved = handle.state::<DocumentWindows>().move_to(
                        &handle.state::<Registry>(),
                        &label,
                        &folder,
                    );
                    let notice = match moved {
                        Ok(Relocation::Relocated(relocated)) => {
                            // 新しいパスを最近使った項目の先頭に足す（前のパスは残す）。
                            if let Some(document) =
                                handle.state::<DocumentWindows>().document(&label)
                            {
                                crate::recent::record_document(&handle, &document);
                            }
                            relocated.notice()
                        }
                        Ok(Relocation::Unchanged) => None,
                        Err(e) => Some(e.notice()),
                    };
                    if let Some(notice) = notice {
                        show_notice(&handle, owner_window(&handle, &label).as_deref(), &notice);
                    }
                });
            if let Err(e) = spawned {
                eprintln!("移動を始められない: {e}");
            }
        },
    );
}

/// 選んだファイルのパス。デスクトップの dialog のプラグインは、いつもローカルのパスを返す。
fn local_path(chosen: FilePath) -> Option<PathBuf> {
    match chosen.into_path() {
        Ok(path) => Some(path),
        Err(e) => {
            eprintln!("選んだファイルのパスを読めない: {e}");
            None
        }
    }
}

/// 開けない・作れない・保存できないことを OS の警告のダイアログで知らせる。ボタンは「OK」の 1 つ。操作を始めたウィンドウ
/// `parent`（文書のウィンドウ・開始ウィンドウ）があればそのシートで、なければアプリのダイアログで出す
/// （`docs/spec/files.md` の「警告のダイアログ」の「出す先」）。どのスレッドから呼んでもよい（main thread で出す）。
pub fn show_notice<R: Runtime>(app: &AppHandle<R>, parent: Option<&str>, notice: &Notice) {
    show_notice_then(app, parent, notice, |_| {});
}

/// [`show_notice`] と同じだが、「OK」を押してダイアログを閉じたあとに main thread で `then` を呼ぶ。
pub fn show_notice_then<R: Runtime>(
    app: &AppHandle<R>,
    parent: Option<&str>,
    notice: &Notice,
    then: impl FnOnce(&AppHandle<R>) + Send + 'static,
) {
    let parent = parent.map(str::to_owned);
    let notice = notice.clone();
    crate::closing::on_main(app, move |app| {
        let handle = app.clone();
        crate::alert::notify(
            app,
            parent.as_deref(),
            &notice.title,
            &notice.body,
            move || crate::closing::on_main(&handle, then),
        );
    });
}
