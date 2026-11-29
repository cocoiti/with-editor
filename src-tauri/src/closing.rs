//! 文書を保存する・タブを閉じる・ウィンドウを閉じる・アプリを終了するとき（`docs/spec/files.md` の「自動保存」
//! 「閉じる」、`docs/spec/app.md` の「起動と終了」「タブ」）の、タブ・ウィンドウとダイアログの扱い。
//!
//! 閉じる・保存・終了の前に、その文書のタブがあるウィンドウに [`DOCUMENT_FLUSH`]（中身は文書の ID）を送り、画面で
//! 打ったばかりでまだ本体に届いていない変更を送り切らせる。画面は送り切ったら `document_flushed` を文書の ID で
//! 呼ぶ。[`FLUSH_TIMEOUT`] たっても返事がなければ待たずに進む。そのあと自動保存を待たずに書き
//! （`with_editor_core::sync::DocumentWindows`）、書けなかったら閉じずに、その文書のタブを選んでからダイアログを出す。
//! 送り切らせることと未保存の印は文書ごとに行う（`docs/adr/2026-11-29-tabs-address-documents-by-id.md`）。
//!
//! Dock のメニューの「終了」は macOS が終了を決めてから知らせるため止められない。そのときは `RunEvent::Exit` で
//! まだ書いていない自動保存を書くだけにする。

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use with_editor_core::{
    autosave::{CANCEL, CANNOT_CLOSE_TITLE, CLOSE_WITHOUT_SAVING, SaveError},
    document::Registry,
    sync::DocumentWindows,
};

use crate::tabs::{self, TabState};

/// 文書のウィンドウに、ある文書のまだ本体に送っていない変更を送り切らせるイベント。中身は [`DocumentRef`]。
pub const DOCUMENT_FLUSH: &str = "document-flush";

/// 文書のウィンドウに、ある文書の保存の状態（`with_editor_core::autosave::SaveStatus` に文書の ID を足したもの）を
/// 送るイベント。
pub const DOCUMENT_SAVE_STATUS: &str = "document-save-status";

/// 文書のウィンドウに、ある文書に外部の変更を取り込んだことを知らせるイベント。中身は [`DocumentRef`]。
pub const DOCUMENT_IMPORTED: &str = "document-imported";

/// 送り切った返事を待つ長さ。画面が応えないときも、閉じる・終了を止めない。
pub const FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

/// どの文書についてのイベントか。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentRef {
    pub document_id: String,
}

/// 送り切った返事を待っている文書（文書の ID）。
#[derive(Default)]
pub struct Flushes(Mutex<HashMap<String, Vec<mpsc::Sender<()>>>>);

impl Flushes {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Vec<mpsc::Sender<()>>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 文書 `document` を送り切った。
    pub fn done(&self, document: &str) {
        for waiter in self.lock().remove(document).unwrap_or_default() {
            let _ = waiter.send(());
        }
    }
}

/// 閉じている途中の文書（タブ）・ウィンドウと、終了している途中か。同じ操作を重ねて始めないために見る。
/// 文書の ID（`doc-`）とウィンドウのラベル（`window-`）は頭が違うので、同じ集合に入れる。
#[derive(Default)]
pub struct Closing {
    targets: Mutex<HashSet<String>>,
    quitting: AtomicBool,
}

impl Closing {
    fn targets(&self) -> MutexGuard<'_, HashSet<String>> {
        self.targets.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn begin(&self, target: &str) -> bool {
        self.targets().insert(target.to_owned())
    }

    /// 終了している途中か（Cmd+Q を押してから、終わるかキャンセルされるまで）。
    pub fn quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }

    /// 文書のタブ・ウィンドウ `target` を閉じ終えた（閉じなかったときも）。
    pub fn closed(&self, target: &str) {
        self.targets().remove(target);
    }
}

/// `documents` の文書のタブがあるウィンドウに送り切らせ、すべて返事が来たら（または [`FLUSH_TIMEOUT`] たったら）
/// main thread で `then` を呼ぶ。正本につながっていない文書は待たない。
pub fn flush_then<R: Runtime>(
    app: &AppHandle<R>,
    documents: Vec<String>,
    then: impl FnOnce(&AppHandle<R>) + Send + 'static,
) {
    let document_windows = app.state::<DocumentWindows>();
    let flushes = app.state::<Flushes>();
    let tab_state = app.state::<TabState>();
    let mut waiting = Vec::new();
    for document in documents {
        if !document_windows.is_connected(&document) {
            continue;
        }
        let Some(window) = tab_state.window_of(&document) else {
            continue;
        };
        let (tx, rx) = mpsc::channel();
        flushes.lock().entry(document.clone()).or_default().push(tx);
        let event = DocumentRef {
            document_id: document.clone(),
        };
        if app.emit_to(window.as_str(), DOCUMENT_FLUSH, event).is_ok() {
            waiting.push(rx);
        } else {
            flushes.lock().remove(&document);
        }
    }
    let handle = app.clone();
    std::thread::spawn(move || {
        let deadline = Instant::now() + FLUSH_TIMEOUT;
        for rx in waiting {
            let left = deadline.saturating_duration_since(Instant::now());
            let _ = rx.recv_timeout(left);
        }
        let app = handle.clone();
        if let Err(e) = handle.run_on_main_thread(move || then(&app)) {
            eprintln!("閉じる・保存の続きを始められない: {e}");
        }
    });
}

/// 前にある（フォーカスのある）文書のウィンドウのラベル。
pub fn front_document_label<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    app.webview_windows()
        .into_iter()
        .find(|(label, window)| {
            crate::windows::is_document_label(label) && window.is_focused().unwrap_or(false)
        })
        .map(|(label, _)| label)
}

/// 前にある文書のウィンドウの、選んでいるタブの文書の ID。
pub fn front_document<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let label = front_document_label(app)?;
    app.state::<TabState>().selected(&label)
}

/// 文書 `document` を、送り切らせてからすぐ書く（メニューの「保存」・帯の「元の場所に保存」）。ファイルが
/// なくなっていれば作る。書けなかったことは帯で知らせる。
pub fn save<R: Runtime>(app: &AppHandle<R>, document: String) {
    flush_then(app, vec![document.clone()], move |app| {
        if let Err(e) = app.state::<DocumentWindows>().save(&document) {
            eprintln!("{document} を保存できない: {e}");
        }
    });
}

/// 文書 `document` のタブを閉じる（「タブを閉じる」・タブの閉じるボタン・中ボタン）。送り切らせ、まだ書いていない
/// 自動保存をすぐ書いてから閉じる。書けなかったら閉じずに、そのタブを選んでダイアログを出す。
pub fn request_close_tab<R: Runtime>(app: &AppHandle<R>, document: String) {
    if !app.state::<Closing>().begin(&document) {
        return;
    }
    flush_then(app, vec![document.clone()], move |app| {
        match app.state::<DocumentWindows>().write_pending(&document) {
            Ok(()) => {
                app.state::<Closing>().closed(&document);
                close_tab(app, &document);
            }
            Err(error) => {
                let handle = app.clone();
                let target = document.clone();
                ask_close_without_saving(app, &target, &error, move |discard| {
                    handle.state::<Closing>().closed(&document);
                    if discard {
                        close_tab(&handle, &document);
                    }
                });
            }
        }
    });
}

/// 文書のウィンドウ `label` を閉じる（ウィンドウの閉じるボタン・「ウィンドウを閉じる」）。すべてのタブの文書を
/// 送り切らせて書き、すべて書けたら閉じる。書けない文書があったら、左のタブから順にそのタブを選んでダイアログを出し、
/// すべて「保存せずに閉じる」なら閉じる。どれかで「キャンセル」なら、ウィンドウとすべてのタブを開いたままにする。
/// 書かずに閉じるのは「保存せずに閉じる」と答えた文書だけで、ダイアログを出している間にほかのタブに届いた変更
/// （エージェントの編集・Cmd+O で足したタブ）は閉じる前に書く。
pub fn request_close_window<R: Runtime>(app: &AppHandle<R>, label: String) {
    if app.state::<TabState>().lock().window(&label).is_none() {
        // タブのないウィンドウ（作りかけ）は、そのまま閉じる。
        destroy(app, &label);
        return;
    }
    if !app.state::<Closing>().begin(&label) {
        return;
    }
    close_window_saving(app, label, HashSet::new());
}

/// ウィンドウ `label` の、`discarded`（「保存せずに閉じる」と答えた文書）を除くタブの文書を送り切らせて書く。
/// 書けない文書があれば尋ね、すべて「保存せずに閉じる」なら、そのとき開いているタブでもう一度確かめる。書けない
/// 文書がなくなったら閉じる。
fn close_window_saving<R: Runtime>(app: &AppHandle<R>, label: String, discarded: HashSet<String>) {
    let documents: Vec<String> = app
        .state::<TabState>()
        .lock()
        .window(&label)
        .map(|w| w.tabs().to_vec())
        .unwrap_or_default()
        .into_iter()
        .filter(|document| !discarded.contains(document))
        .collect();
    flush_then(app, documents.clone(), move |app| {
        let failed = write_each(app, &documents);
        if failed.is_empty() {
            app.state::<Closing>().closed(&label);
            close_window(app, &label, &discarded);
            return;
        }
        ask_each(
            app,
            failed,
            |_, _| {},
            move |app, answered| match answered {
                Some(more) => {
                    let mut discarded = discarded;
                    discarded.extend(more);
                    close_window_saving(app, label, discarded);
                }
                None => app.state::<Closing>().closed(&label),
            },
        );
    });
}

/// アプリを終了する（Cmd+Q）。すべてのタブの文書を送り切らせ、まだ書いていない自動保存を書いてから終わる。
/// 書けなかった文書ごとに、そのタブを選んでからダイアログを出し、「キャンセル」なら終了をやめる。
pub fn request_quit<R: Runtime>(app: &AppHandle<R>) {
    let closing = app.state::<Closing>();
    if closing.quitting.swap(true, Ordering::SeqCst) {
        return;
    }
    let documents = app.state::<TabState>().lock().documents();
    flush_then(app, documents.clone(), move |app| {
        let failed = write_each(app, &documents);
        ask_each(app, failed, close_tab, |app, answered| {
            if answered.is_some() {
                app.exit(0);
            } else {
                app.state::<Closing>()
                    .quitting
                    .store(false, Ordering::SeqCst);
            }
        });
    });
}

/// `documents` のまだ書いていない自動保存をすぐ書き、書けなかった文書と理由を `documents` の順に返す。
fn write_each<R: Runtime>(app: &AppHandle<R>, documents: &[String]) -> Vec<(String, SaveError)> {
    let document_windows = app.state::<DocumentWindows>();
    documents
        .iter()
        .filter_map(|id| {
            document_windows
                .write_pending(id)
                .err()
                .map(|e| (id.clone(), e))
        })
        .collect()
}

/// 書けなかった文書を 1 つずつ尋ねる。「保存せずに閉じる」なら `discarded` を呼んで次に進み、すべて済んだら
/// `done(Some(「保存せずに閉じる」と答えた文書))`。「キャンセル」なら、そこで `done(None)`。
fn ask_each<R: Runtime>(
    app: &AppHandle<R>,
    failed: Vec<(String, SaveError)>,
    discarded: fn(&AppHandle<R>, &str),
    done: impl FnOnce(&AppHandle<R>, Option<Vec<String>>) + Send + 'static,
) {
    ask_rest(app, failed.into_iter(), Vec::new(), discarded, done);
}

fn ask_rest<R: Runtime>(
    app: &AppHandle<R>,
    mut failed: std::vec::IntoIter<(String, SaveError)>,
    mut answered: Vec<String>,
    discarded: fn(&AppHandle<R>, &str),
    done: impl FnOnce(&AppHandle<R>, Option<Vec<String>>) + Send + 'static,
) {
    let Some((document, error)) = failed.next() else {
        done(app, Some(answered));
        return;
    };
    let handle = app.clone();
    let target = document.clone();
    ask_close_without_saving(app, &target, &error, move |discard| {
        if discard {
            discarded(&handle, &document);
            answered.push(document);
            ask_rest(&handle, failed, answered, discarded, done);
        } else {
            done(&handle, None);
        }
    });
}

/// 文書 `document` のタブを選んでそのウィンドウを前に出し、題名 `閉じられません`・本文 `保存できません: {理由}`・
/// ボタン「保存せずに閉じる」「キャンセル」のダイアログを出す。「保存せずに閉じる」なら `answer(true)`。
fn ask_close_without_saving<R: Runtime>(
    app: &AppHandle<R>,
    document: &str,
    error: &SaveError,
    answer: impl FnOnce(bool) + Send + 'static,
) {
    let label = tabs::select_and_show(app, document);
    let mut dialog = app
        .dialog()
        .message(error.message())
        .title(CANNOT_CLOSE_TITLE)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            CLOSE_WITHOUT_SAVING.into(),
            CANCEL.into(),
        ));
    if let Some(window) = label.and_then(|label| app.get_webview_window(&label)) {
        dialog = dialog.parent(&window);
    }
    dialog.show(answer);
}

/// 書かずに文書 `document` のタブを閉じる。最後のタブならウィンドウも閉じ、そうでなければ残りのタブを画面に送る。
fn close_tab<R: Runtime>(app: &AppHandle<R>, document: &str) {
    let closed = app.state::<TabState>().lock().close(document);
    app.state::<DocumentWindows>()
        .close(&app.state::<Registry>(), document);
    match closed {
        Some(closed) if closed.window_closed => destroy(app, &closed.window),
        Some(closed) => tabs::refresh(app, &closed.window),
        None => {}
    }
}

/// ウィンドウ `label` のすべてのタブの文書を閉じ、ウィンドウを壊す。`discarded`（「保存せずに閉じる」と答えた文書）は
/// 書かずに閉じ、ほかの文書はまだ書いていない自動保存を書いてから閉じる。直前に書けた文書がここで書けなかったときは、
/// 記録に残して閉じる。
fn close_window<R: Runtime>(app: &AppHandle<R>, label: &str, discarded: &HashSet<String>) {
    let documents = app.state::<TabState>().lock().remove_window(label);
    let document_windows = app.state::<DocumentWindows>();
    let registry = app.state::<Registry>();
    for document in documents {
        if discarded.contains(&document) {
            document_windows.close(&registry, &document);
        } else if let Err(e) = document_windows.close_saving(&registry, &document) {
            eprintln!("{document} を閉じる前に保存できない: {e}");
            document_windows.close(&registry, &document);
        }
    }
    destroy(app, label);
}

/// 閉じる要求を経ずにウィンドウを壊す（`Destroyed` で残りのタブの文書を閉じる）。
fn destroy<R: Runtime>(app: &AppHandle<R>, label: &str) {
    match app.get_webview_window(label) {
        Some(window) => destroy_window(&window),
        None => app.state::<Closing>().closed(label),
    }
}

fn destroy_window<R: Runtime>(window: &WebviewWindow<R>) {
    if let Err(e) = window.destroy() {
        eprintln!("{} を閉じられない: {e}", window.label());
    }
}

/// 終わるとき（`RunEvent::Exit`）に、まだ書いていない自動保存をすべて書く。Dock のメニューの「終了」は止められないので、
/// 書けなかった文書はダイアログを出さずに記録に残す。
pub fn write_all_on_exit<R: Runtime>(app: &AppHandle<R>) {
    if let Some(document_windows) = app.try_state::<DocumentWindows>() {
        for (document, e) in document_windows.write_all_pending() {
            eprintln!("終了のときに {document} を保存できない: {e}");
        }
    }
}
