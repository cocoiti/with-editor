//! 未保存の変更の控えからの復元（`docs/spec/files.md` の「復元」）と、正しい終了で控えを消すこと（「消す時点」・
//! `docs/spec/app.md` の「起動と終了」）の、ウィンドウとダイアログの扱い。
//!
//! 控えの読み書きと、控えから文書を開くことは `with_editor_core::recovery` と `DocumentWindows::restore` に置き、
//! ここは起動のときにダイアログを出し、開いた文書をタブに置く。

use std::{collections::HashMap, path::PathBuf};

use tauri::{AppHandle, Manager, Runtime};
use with_editor_core::{
    document::Registry,
    recovery::{self, Backup},
    sync::{DocumentWindows, OpenedWindow},
};

use crate::{commands::document::present, files::show_notice, tabs};

/// 起動のとき（開始ウィンドウを出したあと）に、読める控えがあれば復元のダイアログを出す。読めない控えは消す。
/// 答えるまで文書は開かない。main thread で呼ぶ。
pub fn offer<R: Runtime>(app: &AppHandle<R>) {
    let Some(backups) = app.state::<DocumentWindows>().backups().cloned() else {
        return;
    };
    let found = backups.dir().scan();
    if found.is_empty() {
        return;
    }
    let dialog = recovery::prompt(&found);
    let handle = app.clone();
    crate::alert::ask_recovery(app, &dialog, move |restore| {
        let app = handle.clone();
        let run = move || {
            if restore {
                restore_all(&app, &found);
            } else if let Err(e) = backups.dir().discard_all() {
                eprintln!("控えを消せない: {e}");
            }
        };
        if let Err(e) = handle.run_on_main_thread(run) {
            eprintln!("復元の続きを始められない: {e}");
        }
    });
}

/// 控え `found`（新しい順）を 1 つずつ開いてタブに置き、いちばん新しい控えの文書のタブを選ぶ。開けない控えは
/// `開けません` のダイアログで知らせて残す。
fn restore_all<R: Runtime>(app: &AppHandle<R>, found: &[Backup]) {
    restore_rest(app, found, &HashMap::new());
}

/// [`restore_all`] と同じだが、`in_place`（控えのパスから文書の ID）の控えは、起動のときに開き直したタブの文書に
/// すでに入れたものとして開かない（`crate::relaunch::reopen_on_launch`）。ほかの控えは最後に前面にあった文書の
/// ウィンドウに新しいタブで開き、いちばん新しい控えの文書のタブを選んでそのウィンドウを前に出す。
pub fn restore_rest<R: Runtime>(
    app: &AppHandle<R>,
    found: &[Backup],
    in_place: &HashMap<PathBuf, String>,
) {
    let document_windows = app.state::<DocumentWindows>();
    let registry = app.state::<Registry>();
    let mut labels = Vec::new();
    let mut opened: Vec<OpenedWindow> = Vec::new();
    for backup in found {
        if let Some(label) = in_place.get(&backup.document_path()) {
            labels.push(label.clone());
            continue;
        }
        match document_windows.restore(&registry, backup) {
            Ok(window) => {
                labels.push(window.label.clone());
                opened.push(window);
            }
            Err(e) => show_notice(app, &e.notice()),
        }
    }
    let Some(newest) = labels.first().cloned() else {
        return;
    };
    // 知らせは、選ぶタブの画面が初めてつないだときに出す。
    document_windows.mark_restored(&newest);
    for window in &opened {
        if let Err(e) = present(app, window) {
            eprintln!("{} を出せない: {e}", window.document.path().display());
        }
    }
    tabs::select_and_show(app, &newest);
}

/// 正しい終了: この起動で開いた文書の控えを消す。何度呼んでもよい。
pub fn finish<R: Runtime>(app: &AppHandle<R>) {
    if let Some(document_windows) = app.try_state::<DocumentWindows>()
        && let Some(backups) = document_windows.backups()
    {
        backups.finish();
    }
}
