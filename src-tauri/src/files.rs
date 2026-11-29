//! ファイルを開く・新しく作る・別名で保存する・複製する・移動する（`docs/spec/files.md` の「開く」「新しく作る」
//! 「知らせのダイアログ」「別名で保存と複製」「名称変更と移動」）の OS の画面。
//!
//! メニューの「開く…」「新規作成」「別名で保存…」「複製…」と、開始ウィンドウのボタン（`commands::files`）、帯の
//! 「別の場所に保存」（`commands::document`）から呼ぶ。OS のファイルを選ぶ画面・
//! 保存先を決める画面・警告のダイアログは、本体（Rust）から dialog のプラグインで出す。画面（WebView）には
//! dialog のプラグインの権限を与えない（`docs/adr/2026-11-28-file-dialogs-from-rust.md`）。
//! どの画面にも絞り込みを置かない（どの拡張子も選べる。`docs/adr/2026-11-29-open-any-text-file.md`）。
//! 名前の決め方・空のファイルを作ること・ダイアログの文は `with_editor_core::files` に置く。
//! 書けた・作れた・動かせたパスは最近使った項目の先頭に足す（`crate::recent::record`）。

use std::path::PathBuf;

use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_dialog::{
    DialogExt, FileDialogBuilder, FilePath, MessageDialogButtons, MessageDialogKind,
};
use with_editor_core::{
    document::Registry,
    files::{CANNOT_CREATE_TITLE, DEFAULT_NEW_FILE_NAME, Notice, copy_name},
    relocate::MOVE_PROMPT,
    save::Saved,
    sync::{DocumentWindows, Relocation},
};

use crate::{
    commands::document::{create_document_window_at, present_in},
    tabs::TabState,
};

/// ファイルを選ぶ画面を出し、選んだファイル（Cmd・Shift で複数を選べる）を新しいタブで開く。2 つ以上なら画面が返す
/// 順に開く（`crate::opening`。`docs/spec/files.md` の「複数を開くとき」）。取り消したら何もしない。
pub fn open_file<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    app.dialog().file().pick_files(move |chosen| {
        let paths: Vec<PathBuf> = chosen
            .unwrap_or_default()
            .into_iter()
            .filter_map(local_path)
            .collect();
        if paths.is_empty() {
            return;
        }
        crate::closing::on_main(&handle, move |app| {
            crate::opening::open_paths(app, &paths, None, |_| {});
        });
    });
}

/// 保存先を決める画面を出し、決めたパスに空のファイルを作って新しいタブで開く。取り消したら何も作らない。
/// すでにあるファイルを選んだときの置き換えの確かめは OS の画面が出す。
pub fn new_file<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    app.dialog()
        .file()
        .set_file_name(DEFAULT_NEW_FILE_NAME)
        .set_can_create_directories(true)
        .save_file(move |chosen| {
            let Some(path) = chosen.and_then(local_path) else {
                return;
            };
            if let Err(notice) = create_document_window_at(&handle, &path) {
                show_notice(&handle, &notice);
            }
        });
}

/// 文書 `label`（文書の ID）の保存先を決める画面を、その文書のウィンドウのシートで出す。名前の欄の既定は `name`。
/// 今のファイルのフォルダがあればそこから選ぶ（なければ OS の既定の場所）。新しいフォルダを作れ、絞り込みは置かない。
fn save_dialog<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    name: String,
) -> Option<FileDialogBuilder<R>> {
    let document = app.state::<DocumentWindows>().document(label)?;
    let path = document.path();
    let mut dialog = app
        .dialog()
        .file()
        .set_file_name(name)
        .set_can_create_directories(true);
    if let Some(dir) = path.parent().filter(|dir| dir.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    let owner = app.state::<TabState>().window_of(label);
    if let Some(window) = owner.and_then(|owner| app.get_webview_window(&owner)) {
        dialog = dialog.set_parent(&window);
    }
    Some(dialog)
}

/// 文書 `label`（文書の ID）を、保存先を決める画面で決めたパスに書き、文書をそのパスの文書にする（メニューの
/// 「別名で保存…」と帯の「別の場所に保存」。`docs/spec/files.md` の「別名で保存と複製」）。名前の欄の既定は今の
/// ファイル名。取り消したら何もしない。使えない名前・ほかのタブで開いている文書を決めたときはダイアログで知らせる。
/// 書けなかったことは帯で知らせる。今のパスを決めたときはメニューの「保存」と同じに上書きを確かめる。
/// 呼ぶ前に、画面の変更を送り切らせておく（`crate::closing::flush_then`）。
pub fn save_as<R: Runtime>(app: &AppHandle<R>, label: String) {
    let Some(name) = app
        .state::<DocumentWindows>()
        .document(&label)
        .map(|d| d.name())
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
        let saved =
            handle
                .state::<DocumentWindows>()
                .save_as(&handle.state::<Registry>(), &label, &path);
        match saved {
            // 書けたパスを最近使った項目の先頭に足す（前のパスは残す）。
            Ok(Saved::Written) => {
                if let Some(document) = handle.state::<DocumentWindows>().document(&label) {
                    crate::recent::record(&handle, &document.path());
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
                Some(notice) => show_notice(&handle, &notice),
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
                show_notice(&handle, &e.notice());
                return;
            }
        };
        let app = handle.clone();
        let presented = handle.run_on_main_thread(move || {
            // 元の文書のタブを選び、そのすぐ右に置く（docs/spec/app.md の「開く先」）。
            let window = app.state::<TabState>().lock().select(&label);
            match present_in(&app, window.as_deref(), &opened) {
                Ok(_) => crate::recent::record(&app, &opened.document.path()),
                Err(e) => show_notice(
                    &app,
                    &Notice {
                        title: CANNOT_CREATE_TITLE,
                        body: format!("作れません: {e}"),
                    },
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
    let path = document.path();
    let directory = path.parent().filter(|dir| dir.is_dir());
    let owner = app.state::<TabState>().window_of(&label);
    let handle = app.clone();
    crate::folder_panel::pick_folder(
        app,
        owner.as_deref(),
        MOVE_PROMPT,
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
                                crate::recent::record(&handle, &document.path());
                            }
                            relocated.notice()
                        }
                        Ok(Relocation::Unchanged) => None,
                        Err(e) => Some(e.notice()),
                    };
                    if let Some(notice) = notice {
                        show_notice(&handle, &notice);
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

/// 開けない・作れないことを OS の警告のダイアログで知らせる。ボタンは「OK」の 1 つ。
pub fn show_notice<R: Runtime>(app: &AppHandle<R>, notice: &Notice) {
    show_notice_then(app, notice, |_| {});
}

/// [`show_notice`] と同じだが、「OK」を押してダイアログを閉じたあとに main thread で `then` を呼ぶ。
pub fn show_notice_then<R: Runtime>(
    app: &AppHandle<R>,
    notice: &Notice,
    then: impl FnOnce(&AppHandle<R>) + Send + 'static,
) {
    let handle = app.clone();
    app.dialog()
        .message(notice.body.clone())
        .title(notice.title)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCustom("OK".into()))
        .show(move |_| crate::closing::on_main(&handle, then));
}
