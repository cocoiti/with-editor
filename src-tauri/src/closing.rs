//! 文書を保存する・タブを閉じる・ウィンドウを閉じる・アプリを終了するとき（`docs/spec/files.md` の「保存」「閉じる」
//! 「確かめのダイアログ」、`docs/spec/app.md` の「起動と終了」「タブ」）の、タブ・ウィンドウとダイアログの扱い。
//!
//! 保存・閉じる・終了の前に、その文書のタブがあるウィンドウに [`DOCUMENT_FLUSH`]（中身は文書の ID）を送り、画面で
//! 打ったばかりでまだ本体に届いていない変更を送り切らせる。画面は送り切ったら `document_flushed` を文書の ID と
//! 送り切れたかで呼ぶ。[`FLUSH_TIMEOUT`] たっても返事がない・送り切れなかった文書は「同期できていない」として進む。
//! 送り切らせることと未保存の印は文書ごとに行う（`docs/adr/2026-11-29-tabs-address-documents-by-id.md`）。
//!
//! ファイルに書くのは人間が保存したときだけ（`docs/adr/2026-11-29-explicit-save-only.md`）。閉じる・終了では、
//! 未保存の文書を確かめのダイアログで尋ね、「保存」「すべて保存」のときだけ書く。どのダイアログを出し、押したあとに
//! どうするかは `with_editor_core::closing::CloseFlow` が決め、ここはタブを選んでダイアログを出し、閉じる・終わる。
//! Dock のメニューの「終了」・ログアウトによる終了の要求も、Cmd+Q と同じ手順にする（`crate::terminate`）。
//!
//! メニューの「保存」と確かめの「保存」「すべて保存」は、書く前に上書きの確かめをし、ファイルがアプリの外で
//! 変わっていれば、その文書のタブを選んでシートで尋ねる（`docs/adr/2026-11-29-external-change-merge-unless-overlapping.md`）。
//! メニューの「すべて保存」は尋ねずに、その文書を飛ばして外部の変更の帯を出す（`docs/spec/files.md` の
//! 「すべて保存」）。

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
use with_editor_core::{
    closing::{CannotClose, CloseFlow, SaveAllFlow, SaveAllStep, Step, Target},
    document::Registry,
    save::{OverwriteAnswer, Saved, overwrite_confirmation},
    sync::DocumentWindows,
    tabs::document_tab_names,
};

use crate::tabs::{self, TabState};

/// 文書のウィンドウに、ある文書のまだ本体に送っていない変更を送り切らせるイベント。中身は [`DocumentRef`]。
pub const DOCUMENT_FLUSH: &str = "document-flush";

/// 文書のウィンドウに、ある文書の保存の状態（`with_editor_core::save::SaveStatus` に文書の ID を足したもの）を
/// 送るイベント。
pub const DOCUMENT_SAVE_STATUS: &str = "document-save-status";

/// 文書のウィンドウに、ある文書に外部の変更を取り込んだことを知らせるイベント。中身は [`DocumentRef`]。
pub const DOCUMENT_IMPORTED: &str = "document-imported";

/// 文書のウィンドウに、ある文書のファイルの名前・場所がアプリの外で変わり、追いかけたことを知らせるイベント。中身は
/// `{documentId, name}`（`name` は新しいファイル名）。選んでいるタブの文書なら、画面が右下に知らせ
/// `ファイルの名前または場所が変わりました: {name}` を出す（`docs/spec/files.md` の「名前の変更・移動を追いかける」）。
pub const DOCUMENT_FOLLOWED: &str = "document-followed";

/// 送り切った返事を待つ長さ。画面が応えないときも、保存・閉じる・終了を止めない。
pub const FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

/// どの文書についてのイベントか。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentRef {
    pub document_id: String,
}

/// 送り切った返事を待っている文書（文書の ID）。返事は送り切れたか。
#[derive(Default)]
pub struct Flushes(Mutex<HashMap<String, Vec<mpsc::Sender<bool>>>>);

impl Flushes {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Vec<mpsc::Sender<bool>>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 文書 `document` の送り切りの返事が来た。`complete` は、まだ送れていない変更が残っていないか。
    pub fn done(&self, document: &str, complete: bool) {
        for waiter in self.lock().remove(document).unwrap_or_default() {
            let _ = waiter.send(complete);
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

    /// 終了している途中か（終了を始めてから、終わるかキャンセルされるまで）。
    pub fn quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }

    /// 文書のタブ・ウィンドウ `target` を閉じ終えた（閉じなかったときも）。
    pub fn closed(&self, target: &str) {
        self.targets().remove(target);
    }
}

/// `documents` の文書のタブがあるウィンドウに送り切らせ、すべて返事が来たら（または [`FLUSH_TIMEOUT`] たったら）
/// main thread で `then` を呼ぶ。`then` には、返事が来なかった・送り切れなかった文書を渡す。正本につながっていない
/// 文書は待たない。
pub fn flush_then<R: Runtime>(
    app: &AppHandle<R>,
    documents: Vec<String>,
    then: impl FnOnce(&AppHandle<R>, HashSet<String>) + Send + 'static,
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
            waiting.push((document, rx));
        } else {
            flushes.lock().remove(&document);
        }
    }
    let handle = app.clone();
    std::thread::spawn(move || {
        let deadline = Instant::now() + FLUSH_TIMEOUT;
        let mut unsynced = HashSet::new();
        for (document, rx) in waiting {
            let left = deadline.saturating_duration_since(Instant::now());
            if rx.recv_timeout(left) != Ok(true) {
                unsynced.insert(document);
            }
        }
        let app = handle.clone();
        if let Err(e) = handle.run_on_main_thread(move || then(&app, unsynced)) {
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

/// 文書 `document` を、送り切らせてから書く（メニューの「保存」・帯の「元の場所に保存」）。ファイルがなくなって
/// いれば作る。送り切れなかったときも、正本にある分を書く。書けなかったことは帯で知らせる。ファイルがアプリの外で
/// 変わっていれば、書かずに上書きの確かめのシートで尋ねる。名称未設定の文書は、空でも未保存でなくても最初の保存の
/// 画面を出す（`crate::files::first_save`）。
pub fn save<R: Runtime>(app: &AppHandle<R>, document: String) {
    flush_then(app, vec![document.clone()], move |app, _| {
        let windows = app.state::<DocumentWindows>();
        if windows.document(&document).is_some_and(|d| d.is_untitled()) {
            crate::files::first_save(app, document);
            return;
        }
        match windows.save(&document) {
            Ok(Saved::Written) => {}
            Ok(Saved::NeedsConfirmation) => ask_overwrite(app, document),
            Err(e) => eprintln!("{document} を保存できない: {e}"),
        }
    });
}

/// メニューの「すべて保存」: すべての文書のウィンドウのすべてのタブの文書を送り切らせてから、未保存の文書を
/// ウィンドウの前から順に、ウィンドウの中はタブの左から順に書く（`docs/spec/files.md` の「すべて保存」）。
/// 上書きの確かめが要る文書・ファイルがない文書は書かずに飛ばし、書けなかった文書とあわせて帯で知らせる（シートや
/// ダイアログは出さない）。未保存の名称未設定の文書は、順番が来たら最初の保存の画面を出す（1 つ取り消したら、後の
/// 名称未設定の文書の画面は出さない。`with_editor_core::closing::SaveAllFlow`）。その画面を出すとき以外は、タブを
/// 選び直さず、ウィンドウを前に出さない。文書のウィンドウがなければ何もしない。
pub fn save_all<R: Runtime>(app: &AppHandle<R>) {
    let documents = app.state::<TabState>().lock().documents_front_to_back();
    if documents.is_empty() {
        return;
    }
    flush_then(app, documents.clone(), move |app, _| {
        continue_save_all(app, SaveAllFlow::new(documents));
    });
}

/// 「すべて保存」を次の名称未設定の文書の最初の保存の画面まで進め、画面の答えのあとにまた進める。
fn continue_save_all<R: Runtime>(app: &AppHandle<R>, mut flow: SaveAllFlow) {
    let SaveAllStep::SaveUntitled { document } = flow.next(&app.state::<DocumentWindows>()) else {
        return;
    };
    let target = document.clone();
    crate::files::ask_first_save(app, document, move |app, saved| {
        match flow.untitled_answered(saved) {
            // 書けなかったときのダイアログを、その文書のウィンドウのシートで出して閉じてから、次の文書に進む。
            Some(notice) => {
                let parent = crate::files::owner_window(app, &target);
                crate::files::show_notice_then(app, parent.as_deref(), &notice, move |app| {
                    continue_save_all(app, flow);
                });
            }
            None => continue_save_all(app, flow),
        }
    });
}

/// 文書 `document` のタブを選んでウィンドウを前に出し、上書きの確かめのシートを出す。「上書き保存」なら確かめずに書き、
/// 「ディスクの内容にする」なら文書をファイルの内容にする。
pub(crate) fn ask_overwrite<R: Runtime>(app: &AppHandle<R>, document: String) {
    let Some(name) = app
        .state::<DocumentWindows>()
        .document(&document)
        .map(|d| d.name())
    else {
        return;
    };
    let parent = tabs::select_and_show(app, &document);
    let handle = app.clone();
    crate::alert::confirm_overwrite(
        app,
        parent.as_deref(),
        &overwrite_confirmation(&name),
        move |answer| {
            on_main(&handle, move |app| {
                let windows = app.state::<DocumentWindows>();
                match answer {
                    OverwriteAnswer::Overwrite => {
                        if let Err(e) = windows.overwrite(&document) {
                            eprintln!("{document} を保存できない: {e}");
                        }
                    }
                    OverwriteAnswer::UseDisk => windows.use_disk(&document),
                    OverwriteAnswer::Cancel => windows.cancel_overwrite(&document),
                }
            });
        },
    );
}

/// 何を閉じるか。
#[derive(Debug, Clone)]
enum Scope {
    /// 文書のタブ 1 つ（「タブを閉じる」・タブの閉じるボタン・中ボタン）。
    Tab(String),
    /// 文書のウィンドウのすべてのタブ（ウィンドウの閉じるボタン・「ウィンドウを閉じる」）。
    Window(String),
    /// アプリの終了（すべての文書のウィンドウのすべてのタブ）。
    Quit,
}

impl Scope {
    /// 閉じる対象の今の文書。確かめのダイアログ・閉じられないときのダイアログを出す順に並べる（ウィンドウの中は
    /// タブの左から。終了ではいちばん前のウィンドウから）。名前はタブの名前と同じにし、ファイル名も持たせる。
    fn targets<R: Runtime>(&self, app: &AppHandle<R>) -> Vec<Target> {
        let tab_state = app.state::<TabState>();
        let windows: Vec<Vec<String>> = {
            let tabs = tab_state.lock();
            match self {
                Self::Tab(document) => tabs
                    .window_of(document)
                    .and_then(|label| tabs.window(label))
                    .map(|w| w.tabs().to_vec())
                    .into_iter()
                    .collect(),
                Self::Window(label) => tabs
                    .window(label)
                    .map(|w| w.tabs().to_vec())
                    .into_iter()
                    .collect(),
                Self::Quit => tabs
                    .windows_front_to_back()
                    .into_iter()
                    .map(|w| w.tabs().to_vec())
                    .collect(),
            }
        };
        let document_windows = app.state::<DocumentWindows>();
        let mut targets = Vec::new();
        for documents in windows {
            let opened: Vec<(String, Option<std::path::PathBuf>, String)> = documents
                .into_iter()
                .filter_map(|id| {
                    let document = document_windows.document(&id)?;
                    Some((id, document.path(), document.name()))
                })
                .collect();
            let tabs: Vec<(Option<&std::path::Path>, &str)> = opened
                .iter()
                .map(|(_, path, name)| (path.as_deref(), name.as_str()))
                .collect();
            let names = document_tab_names(&tabs);
            targets.extend(
                opened
                    .iter()
                    .zip(names)
                    .map(|((document, _, file_name), name)| Target {
                        document: document.clone(),
                        file_name: file_name.clone(),
                        name,
                    }),
            );
        }
        if let Self::Tab(document) = self {
            targets.retain(|t| &t.document == document);
        }
        targets
    }

    /// 送り切らせる文書。
    fn documents<R: Runtime>(&self, app: &AppHandle<R>) -> Vec<String> {
        self.targets(app).into_iter().map(|t| t.document).collect()
    }
}

/// 文書 `document` のタブを閉じる（「タブを閉じる」・タブの閉じるボタン・中ボタン）。送り切らせ、未保存なら確かめて
/// から閉じる。
pub fn request_close_tab<R: Runtime>(app: &AppHandle<R>, document: String) {
    if !app.state::<Closing>().begin(&document) {
        return;
    }
    start(app, Scope::Tab(document));
}

/// 文書のウィンドウ `label` を閉じる（ウィンドウの閉じるボタン・「ウィンドウを閉じる」）。すべてのタブの文書を
/// 送り切らせ、未保存の文書があれば確かめてから閉じる。
pub fn request_close_window<R: Runtime>(app: &AppHandle<R>, label: String) {
    if app.state::<TabState>().lock().window(&label).is_none() {
        // タブのないウィンドウ（作りかけ）は、そのまま閉じる。
        destroy(app, &label);
        return;
    }
    if !app.state::<Closing>().begin(&label) {
        return;
    }
    start(app, Scope::Window(label));
}

/// アプリを終了する（Cmd+Q・Dock のメニューの「終了」・ログアウトや再起動）。すべてのタブの文書を送り切らせ、
/// 未保存の文書があれば確かめてから終わる。すでに終了している途中なら何もしない。
pub fn request_quit<R: Runtime>(app: &AppHandle<R>) {
    if app.state::<Closing>().quitting.swap(true, Ordering::SeqCst) {
        return;
    }
    start(app, Scope::Quit);
}

fn start<R: Runtime>(app: &AppHandle<R>, scope: Scope) {
    let documents = scope.documents(app);
    flush_then(app, documents, move |app, unsynced| {
        drive(app, CloseFlow::new(unsynced), scope);
    });
}

/// 確かめを 1 歩進める。ダイアログを出したら、押されたあとに main thread でまた呼ぶ。
fn drive<R: Runtime>(app: &AppHandle<R>, mut flow: CloseFlow, scope: Scope) {
    let targets = scope.targets(app);
    let step = flow.next(&app.state::<DocumentWindows>(), &targets);
    match step {
        Step::Confirm { documents, dialog } => {
            let parent = if let [document] = documents.as_slice() {
                tabs::select_and_show(app, document)
            } else {
                documents
                    .first()
                    .and_then(|document| app.state::<TabState>().window_of(document))
                    .inspect(|label| show_window(app, label))
            };
            let handle = app.clone();
            crate::alert::confirm(app, parent.as_deref(), &dialog, move |answer| {
                on_main(&handle, move |app| {
                    flow.confirmed(&app.state::<DocumentWindows>(), answer);
                    drive(app, flow, scope);
                });
            });
        }
        Step::Overwrite { document, dialog } => {
            let parent = tabs::select_and_show(app, &document);
            let handle = app.clone();
            crate::alert::confirm_overwrite(app, parent.as_deref(), &dialog, move |answer| {
                on_main(&handle, move |app| {
                    flow.overwrite_answered(&app.state::<DocumentWindows>(), answer);
                    drive(app, flow, scope);
                });
            });
        }
        Step::SaveUntitled { document } => {
            let target = document.clone();
            crate::files::ask_first_save(app, document, move |app, saved| {
                match flow.untitled_answered(saved) {
                    // 名前が使えなかったときのダイアログを、その文書のウィンドウのシートで出して閉じてから、
                    // 閉じる・終了をやめる。
                    Some(notice) => {
                        let parent = crate::files::owner_window(app, &target);
                        crate::files::show_notice_then(
                            app,
                            parent.as_deref(),
                            &notice,
                            move |app| {
                                drive(app, flow, scope);
                            },
                        );
                    }
                    None => drive(app, flow, scope),
                }
            });
        }
        Step::CannotClose { document, dialog } => {
            let handle = app.clone();
            let target = document.clone();
            ask_close_without_saving(app, &target, &dialog, move |discard| {
                on_main(&handle, move |app| {
                    flow.cannot_close_answered(discard);
                    // 終了では、書かずに閉じると決めた文書のタブをすぐ閉じ、次の文書に進む。
                    if discard && matches!(scope, Scope::Quit) {
                        close_tab(app, &document);
                    }
                    drive(app, flow, scope);
                });
            });
        }
        Step::Close => finish(app, &scope, true),
        Step::Cancelled => finish(app, &scope, false),
    }
}

/// 確かめを終える。`close` なら対象を書かずに閉じる（終了なら終わる）。
fn finish<R: Runtime>(app: &AppHandle<R>, scope: &Scope, close: bool) {
    match scope {
        Scope::Tab(document) => {
            app.state::<Closing>().closed(document);
            if close {
                close_tab(app, document);
            }
        }
        Scope::Window(label) => {
            app.state::<Closing>().closed(label);
            if close {
                close_window(app, label);
            }
        }
        Scope::Quit => {
            if !close {
                app.state::<Closing>()
                    .quitting
                    .store(false, Ordering::SeqCst);
            }
            crate::terminate::finish(app, close);
        }
    }
}

/// `then` を main thread で呼ぶ（ダイアログの答えは main thread 以外から届くことがある）。
pub(crate) fn on_main<R: Runtime>(
    app: &AppHandle<R>,
    then: impl FnOnce(&AppHandle<R>) + Send + 'static,
) {
    let handle = app.clone();
    if let Err(e) = app.run_on_main_thread(move || then(&handle)) {
        eprintln!("閉じる・終了の続きを始められない: {e}");
    }
}

/// ウィンドウ `label` を最小化から戻して前に出す。
fn show_window<R: Runtime>(app: &AppHandle<R>, label: &str) {
    if let Some(window) = app.get_webview_window(label) {
        let shown = window
            .unminimize()
            .and_then(|()| window.show())
            .and_then(|()| window.set_focus());
        if let Err(e) = shown {
            eprintln!("{label} を前に出せない: {e}");
        }
    }
}

/// 文書 `document` のタブを選んでそのウィンドウを前に出し、閉じられないときのダイアログ（題名 `閉じられません`・
/// ボタン「保存せずに閉じる」「キャンセル」）を、そのウィンドウのシートで出す（ほかのウィンドウは止めない）。
/// 「保存せずに閉じる」なら `answer(true)`。
fn ask_close_without_saving<R: Runtime>(
    app: &AppHandle<R>,
    document: &str,
    dialog: &CannotClose,
    answer: impl FnOnce(bool) + Send + 'static,
) {
    let label = tabs::select_and_show(app, document);
    crate::alert::ask_close_without_saving(app, label.as_deref(), dialog, answer);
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

/// ウィンドウ `label` のすべてのタブの文書を書かずに閉じ、ウィンドウを壊す。
fn close_window<R: Runtime>(app: &AppHandle<R>, label: &str) {
    let documents = app.state::<TabState>().lock().remove_window(label);
    let document_windows = app.state::<DocumentWindows>();
    let registry = app.state::<Registry>();
    for document in documents {
        document_windows.close(&registry, &document);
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
