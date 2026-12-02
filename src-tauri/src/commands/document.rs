//! 文書のウィンドウのタブの文書（`docs/spec/app.md` の「ウィンドウ」「タブ」・`docs/spec/sync.md`）のコマンド。
//!
//! 同期のロジックは `with_editor_core::sync` に置き、ここは IPC への橋渡しだけをする
//! （`docs/adr/2026-11-28-window-sync-over-ipc.md`）。画面→本体は [`document_sync`] の本文にバイト列を
//! そのまま入れ、本体→画面は [`document_sync_connect`] で受け取った Channel でバイト列のまま送る。
//! どの文書かは文書の ID（引数 `documentId`、[`document_sync`] はヘッダ [`DOCUMENT_ID_HEADER`]）で決め、
//! 呼んだウィンドウのタブの文書でなければ断る（`docs/adr/2026-12-01-agent-color-by-name.md`）。

use std::{
    path::Path,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};
use with_editor_core::i18n::{t, tf};

use serde::Serialize;
use tauri::{
    AppHandle, Manager, Runtime, State, WebviewWindow,
    ipc::{Channel, InvokeBody, InvokeResponseBody, Request},
};
use with_editor_core::{
    document::{Document, LineEnding, Registry},
    files::{Notice, cannot_open_notice},
    mcp::{UntitledOpener, UntitledPrepare},
    sync::{DocumentWindows, OpenedWindow, Relocation, SyncError, UntitledUnavailable},
    text::{Charset, MixedLineEndings},
};

use crate::{
    closing::{Closing, Flushes},
    tabs::{self, TabState},
    windows,
};

/// [`document_sync`] で、どの文書のメッセージかを渡すヘッダ（本文は生のバイト列なので引数を付けられない）。
pub const DOCUMENT_ID_HEADER: &str = "document-id";

/// 画面に返す、ウィンドウの文書。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentWindowInfo {
    /// ファイル名。名称未設定の文書は `名称未設定` などの名前。
    pub name: String,
    /// 絶対パス。名称未設定の文書（`docs/spec/files.md` の「新しく作る」）は `None`。
    pub path: Option<String>,
    /// 最後に書けなかったときの帯の文言（`保存できません: {理由}`）。書けていれば `None`。
    pub save_error: Option<String>,
    /// ファイルがなくなっている（「ファイルが見つかりません」の帯）。
    pub missing: bool,
    /// アプリの外で文書の文字コードとして正しくない内容に変わったときの、その文字コードの名前（その帯）。
    pub invalid_encoding: Option<String>,
    /// アプリの外でテキストでない内容に変わった（その帯）。
    pub not_text: bool,
    /// 未保存の間にアプリの外でファイルが変わった（外部の変更の帯）。
    pub external_change: bool,
    /// 文書の文字コードの名前（下端の欄の文字コードの要素）。
    pub encoding: String,
    /// 文書の文字コードが BOM 付きか。
    pub bom: bool,
    /// 保存するときに書く改行コード（下端の欄の改行コードの要素。`"LF"`・`"CRLF"`）。
    pub line_ending: LineEnding,
    /// 読んだファイルの LF と CRLF が混ざっていたときの、その数（改行コードが混ざっていることの帯）。
    pub mixed_line_endings: Option<MixedLineEndings>,
    /// 控えから復元した文書で、画面が初めてつないだ（知らせ `保存されていなかった変更を復元しました` を出す。
    /// `docs/spec/files.md` の「復元」）。
    pub restored: bool,
}

/// `path` の文書を登録簿に開き、最後に前面にあった文書のウィンドウのタブで出す（文書のウィンドウがなければ作る）。
/// すでに開いていれば、そのタブを選んでウィンドウを前に出す。
/// 開けなかったときは、警告のダイアログの本文を返す。
#[tauri::command]
pub fn open_document_window<R: Runtime>(app: AppHandle<R>, path: String) -> Result<(), String> {
    open_document_window_at(&app, Path::new(&path))
        .map(|_| ())
        .map_err(|notice| notice.body)
}

/// [`open_document_window`] の本体。メニューや起動のときからも呼ぶ。開いた（前に出した）ウィンドウを返す。
/// 開いたパスを最近使った項目の先頭に足す（`crate::recent::record`）。
/// 開けなかったときは、知らせるダイアログ（題名 `書類“{ファイル名}”を開けませんでした。`）を返す。
pub fn open_document_window_at<R: Runtime>(
    app: &AppHandle<R>,
    path: &Path,
) -> Result<WebviewWindow<R>, Notice> {
    let opened = app
        .state::<DocumentWindows>()
        .open(&app.state::<Registry>(), path)
        .map_err(|e| e.notice())?;
    let window = present(app, &opened).map_err(|e| cannot_open_notice(path, e.to_string()))?;
    crate::recent::record_document(app, &opened.document);
    Ok(window)
}

/// 空の名称未設定の文書を開き（`DocumentWindows::open_untitled`）、最後に前面にあった文書のウィンドウのタブで出す
/// （文書のウィンドウがなければ作り、開始ウィンドウを閉じる。`docs/spec/files.md` の「新しく作る」）。ファイルは作らず、
/// 最近使った項目にも足さない。ウィンドウを出せなかったときは、知らせるダイアログ（題名 `作れません`）を返す。
pub fn open_untitled_window<R: Runtime>(app: &AppHandle<R>) -> Result<WebviewWindow<R>, Notice> {
    let opened = app
        .state::<DocumentWindows>()
        .open_untitled(&app.state::<Registry>());
    present(app, &opened).map_err(|e| {
        Notice::new(
            t("files.cannotCreate"),
            tf("files.cannotCreateReason", &[("reason", &e)]),
        )
    })
}

/// main thread が [`untitled_opener`] の頼みに応えるのを待つ長さ。アプリのモーダルのダイアログなどで応えないときも、
/// MCP のツールの呼び出しを止め続けない。
const UNTITLED_MAIN_THREAD_TIMEOUT: Duration = Duration::from_secs(10);

/// MCP の `create_untitled_document` の文書を開く関数（`with_editor_core::mcp::McpServer::set_untitled_opener`）。
/// main thread で [`open_untitled_in_background`] を呼び、その結果を返す。終了の手順の途中なら main thread を待たずに
/// 断る。main thread が [`UNTITLED_MAIN_THREAD_TIMEOUT`] たっても始めなければ、頼みを取り下げて
/// [`UntitledUnavailable::NoWindow`] を返す（あとで main thread が空いても文書を作らない）。
pub fn untitled_opener<R: Runtime>(app: AppHandle<R>) -> UntitledOpener {
    Arc::new(move |prepare: UntitledPrepare| {
        // 起動の途中（終了の状態を置く前）に呼ばれることもある。
        if app.try_state::<Closing>().is_some_and(|c| c.quitting()) {
            return Err(UntitledUnavailable::Quitting);
        }
        // `None` は main thread がまだ始めていないこと、`Some(true)` は始めたこと、`Some(false)` は取り下げたこと。
        let started = Arc::new(Mutex::new(None::<bool>));
        let (tx, rx) = mpsc::channel();
        let handle = app.clone();
        let on_main = started.clone();
        app.run_on_main_thread(move || {
            {
                let mut started = on_main.lock().unwrap_or_else(|e| e.into_inner());
                if *started == Some(false) {
                    return;
                }
                *started = Some(true);
            }
            let _ = tx.send(open_untitled_in_background(&handle, prepare));
        })
        .map_err(|_| UntitledUnavailable::NoWindow)?;
        match rx.recv_timeout(UNTITLED_MAIN_THREAD_TIMEOUT) {
            Ok(result) => result,
            Err(_) => {
                let mut state = started.lock().unwrap_or_else(|e| e.into_inner());
                if state.is_none() {
                    *state = Some(false);
                    return Err(UntitledUnavailable::NoWindow);
                }
                drop(state);
                // 始めていたら、作り終えるのを待つ。
                rx.recv().unwrap_or(Err(UntitledUnavailable::NoWindow))
            }
        }
    })
}

/// エージェントが作る名称未設定の文書を開き（`DocumentWindows::open_untitled_for_agent`。`prepare` で最初の本文を
/// 入れる）、最後に前面にあった文書のウィンドウの新しいタブに置いて選ぶ。人間の操作ではないので、ウィンドウを前に
/// 出さず、最小化から戻さず、アプリも前面に出さない。文書のウィンドウがなければ前面に出さずに作り、開始ウィンドウを
/// 閉じる（`docs/spec/app.md` の「開く先」）。main thread で呼ぶ。
fn open_untitled_in_background<R: Runtime>(
    app: &AppHandle<R>,
    prepare: UntitledPrepare,
) -> Result<Arc<Document>, UntitledUnavailable> {
    let quitting = app.state::<Closing>().quitting();
    let opened = app.state::<DocumentWindows>().open_untitled_for_agent(
        &app.state::<Registry>(),
        quitting,
        prepare,
    )?;
    let placement = app.state::<TabState>().lock().place_in(None, &opened.label);
    let label = placement.window().to_owned();
    if app.get_webview_window(&label).is_some() {
        tabs::refresh(app, &label);
    } else if let Err(e) = windows::build_document_window_in_background(
        app,
        &label,
        &opened.document.name(),
        windows::DOCUMENT_WINDOW_SIZE,
    ) {
        eprintln!("名称未設定の文書のウィンドウを開けない: {e}");
        forget_unshown(app, &opened);
        return Err(UntitledUnavailable::NoWindow);
    }
    windows::close_start_window(app);
    Ok(opened.document)
}

/// ウィンドウを出せなかった文書 `opened` を、タブからも登録簿からも除く（開いたままにしない）。
fn forget_unshown<R: Runtime>(app: &AppHandle<R>, opened: &OpenedWindow) {
    app.state::<TabState>().lock().close(&opened.label);
    app.state::<DocumentWindows>()
        .close(&app.state::<Registry>(), &opened.label);
}

/// 開いた文書をタブに置いて選び（`docs/spec/app.md` の「開く先」）、そのウィンドウを最小化から戻して前に出す。
/// 文書のウィンドウがなければ作る。出したら開始ウィンドウを閉じる。
pub(crate) fn present<R: Runtime>(
    app: &AppHandle<R>,
    opened: &OpenedWindow,
) -> tauri::Result<WebviewWindow<R>> {
    present_in(app, None, opened)
}

/// [`present`] と同じだが、新しいタブを入れる先を文書のウィンドウ `target` にする（`None` なら最後に前面にあった
/// 文書のウィンドウ）。
pub(crate) fn present_in<R: Runtime>(
    app: &AppHandle<R>,
    target: Option<&str>,
    opened: &OpenedWindow,
) -> tauri::Result<WebviewWindow<R>> {
    let placement = app
        .state::<TabState>()
        .lock()
        .place_in(target, &opened.label);
    show_placed(app, placement.window(), opened)
}

/// [`present`] と同じだが、文書のウィンドウがあっても新しい文書のウィンドウを開いてタブにする（すでにタブがあれば
/// そのタブを選ぶ）。2 つ以上を一度に開くとき、文書のウィンドウがなかったときの最初のファイル
/// （`crate::opening`）。
pub(crate) fn present_in_new_window<R: Runtime>(
    app: &AppHandle<R>,
    opened: &OpenedWindow,
) -> tauri::Result<WebviewWindow<R>> {
    let placement = app
        .state::<TabState>()
        .lock()
        .place_in_new_window(&opened.label);
    show_placed(app, placement.window(), opened)
}

/// 文書 `opened` のタブを置いた文書のウィンドウ `label` を出す。なければ作る。出したら開始ウィンドウを閉じる。
fn show_placed<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    opened: &OpenedWindow,
) -> tauri::Result<WebviewWindow<R>> {
    let label = label.to_owned();
    let window = match app.get_webview_window(&label) {
        Some(window) => {
            tabs::refresh(app, &label);
            window.unminimize()?;
            window.show()?;
            window.set_focus()?;
            window
        }
        None => match windows::build_document_window(
            app,
            &label,
            &opened.document.name(),
            windows::DOCUMENT_WINDOW_SIZE,
        ) {
            Ok(window) => window,
            Err(e) => {
                // ウィンドウを出せなかった文書は開いたままにしない。
                forget_unshown(app, opened);
                return Err(e);
            }
        },
    };
    windows::close_start_window(app);
    Ok(window)
}

/// 文書 `document` が、呼んだウィンドウ `window` のタブの文書か。そうでなければ断る理由を返す。
pub(crate) fn check_tab<R: Runtime>(
    window: &WebviewWindow<R>,
    document: &str,
) -> Result<(), String> {
    let owner = window.state::<TabState>().window_of(document);
    if owner.as_deref() == Some(window.label()) {
        Ok(())
    } else {
        Err(format!(
            "{} に文書 {document} のタブはありません",
            window.label()
        ))
    }
}

/// 呼んだ文書のウィンドウのタブの文書 `document_id` を正本の同期の窓口につなぐ（つなぎ直すときも呼ぶ）。正本の
/// 更新と同期の返事は `channel` にバイト列で届く。その文書を返す。
#[tauri::command]
pub fn document_sync_connect<R: Runtime>(
    window: WebviewWindow<R>,
    document_windows: State<'_, DocumentWindows>,
    document_id: String,
    channel: Channel<InvokeResponseBody>,
) -> Result<DocumentWindowInfo, String> {
    check_tab(&window, &document_id)?;
    let target = document_id.clone();
    let send = Arc::new(move |bytes: Vec<u8>| {
        // 送れないのはウィンドウが閉じたときだけで、閉じたら窓口も外す。
        if let Err(e) = channel.send(InvokeResponseBody::Raw(bytes)) {
            eprintln!("{target} に同期のデータを送れない: {e}");
        }
    });
    let document = document_windows
        .connect(&document_id, send)
        .map_err(|e| e.to_string())?;
    let status = document_windows
        .save_status(&document_id)
        .unwrap_or_default();
    Ok(DocumentWindowInfo {
        name: document.name(),
        path: document
            .path()
            .map(|path| path.to_string_lossy().into_owned()),
        save_error: status.error,
        missing: status.missing,
        invalid_encoding: status.invalid_encoding,
        not_text: status.not_text,
        external_change: status.external_change,
        encoding: status.encoding,
        bom: status.bom,
        line_ending: status.line_ending,
        mixed_line_endings: status.mixed_line_endings,
        restored: document_windows.take_restored(&document_id),
    })
}

/// 呼んだ文書のウィンドウから、タブの文書（ヘッダ [`DOCUMENT_ID_HEADER`]）への y-sync のメッセージ 1 つ（本文の
/// バイト列）を受け取る。読めないメッセージや正本に入れられない更新は記録に残し、画面に SyncStep1 を送って
/// やり直させる（失敗にはしない）。
#[tauri::command]
pub fn document_sync<R: Runtime>(
    window: WebviewWindow<R>,
    document_windows: State<'_, DocumentWindows>,
    request: Request<'_>,
) -> Result<(), String> {
    let InvokeBody::Raw(message) = request.body() else {
        return Err("同期のデータはバイト列で送ってください".into());
    };
    let document_id = request
        .headers()
        .get(DOCUMENT_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| format!("ヘッダ {DOCUMENT_ID_HEADER} で文書を指してください"))?;
    check_tab(&window, document_id)?;
    match document_windows.receive(document_id, message) {
        Ok(()) => Ok(()),
        Err(e @ SyncError::Malformed(_)) => {
            eprintln!("{document_id}: {e}");
            Ok(())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// 呼んだ文書のウィンドウのタブの文書 `document_id` を、元の場所に保存する（帯の「元の場所に保存」。メニューの
/// 「保存」と同じ）。
#[tauri::command]
pub fn document_save_in_place<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    document_id: String,
) -> Result<(), String> {
    check_tab(&window, &document_id)?;
    crate::closing::save(&app, document_id);
    Ok(())
}

/// 呼んだ文書のウィンドウのタブの文書 `document_id` を、ディスクの内容にする（外部の変更の帯の「ディスクの内容にする」。
/// `docs/spec/files.md` の「外部の変更」）。ファイルには書かない。
#[tauri::command]
pub fn document_use_disk<R: Runtime>(
    window: WebviewWindow<R>,
    document_windows: State<'_, DocumentWindows>,
    document_id: String,
) -> Result<(), String> {
    check_tab(&window, &document_id)?;
    document_windows.use_disk(&document_id);
    Ok(())
}

/// 呼んだ文書のウィンドウのタブの文書 `document_id` の外部の変更の帯を、文書を変えずに消す（「自分の内容を残す」）。
#[tauri::command]
pub fn document_keep_mine<R: Runtime>(
    window: WebviewWindow<R>,
    document_windows: State<'_, DocumentWindows>,
    document_id: String,
) -> Result<(), String> {
    check_tab(&window, &document_id)?;
    document_windows.keep_mine(&document_id);
    Ok(())
}

/// 呼んだ文書のウィンドウのタブの文書 `document_id` の、改行コードが混ざっていることの帯を消す（帯の「閉じる」。
/// `docs/spec/files.md` の「混ざっているとき」）。文書・ファイル・未保存の印は変えない。
#[tauri::command]
pub fn document_dismiss_line_endings<R: Runtime>(
    window: WebviewWindow<R>,
    document_windows: State<'_, DocumentWindows>,
    document_id: String,
) -> Result<(), String> {
    check_tab(&window, &document_id)?;
    document_windows.dismiss_mixed_line_endings(&document_id);
    Ok(())
}

/// 呼んだ文書のウィンドウのタブの文書 `document_id` を、文字コードの名前が `encoding` の文字コードで開き直す（下端の欄の
/// 文字コードの要素のポップアップ。`docs/spec/files.md` の「開き直す」）。送り切らせ、未保存なら確かめのシートを出す。
/// 開き直す一覧にない名前なら断る。
#[tauri::command]
pub fn document_reopen<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    document_id: String,
    encoding: String,
) -> Result<(), String> {
    check_tab(&window, &document_id)?;
    let charset = Charset::from_name(&encoding)
        .filter(|charset| Charset::REOPEN_CHOICES.contains(charset))
        .ok_or_else(|| format!("{encoding} は開き直す一覧にない文字コードです"))?;
    crate::reopen::request(&app, document_id, charset);
    Ok(())
}

/// 呼んだ文書のウィンドウのタブの文書 `document_id` を、送り切らせてから、保存先を決める画面で決めた場所に保存する
/// （帯の「別の場所に保存」）。画面を出したらすぐに戻る。
#[tauri::command]
pub fn document_save_as<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    document_id: String,
) -> Result<(), String> {
    check_tab(&window, &document_id)?;
    crate::closing::flush_then(&app, vec![document_id.clone()], move |app, _| {
        crate::files::save_as(app, document_id);
    });
    Ok(())
}

/// 呼んだ文書のウィンドウのタブの文書 `document_id` のファイルの名前を、名称変更の枠に入れた `name` に変える
/// （メニューの「名称変更…」の枠の「名称変更」。`docs/spec/files.md` の「名称変更と移動」）。変えた・同じ名前だった
/// ときは `None`（枠を閉じる）、変えなかったときは入力欄の下に出す理由の文を返す（枠は閉じない）。
#[tauri::command]
pub fn document_rename<R: Runtime>(
    window: WebviewWindow<R>,
    document_windows: State<'_, DocumentWindows>,
    registry: State<'_, Registry>,
    document_id: String,
    name: String,
) -> Result<Option<String>, String> {
    check_tab(&window, &document_id)?;
    match document_windows.rename(&registry, &document_id, &name) {
        Ok(Relocation::Relocated(_)) => {
            // 新しいパスを最近使った項目の先頭に足す（前のパスは残す）。
            if let Some(document) = document_windows.document(&document_id) {
                crate::recent::record_document(window.app_handle(), &document);
            }
            Ok(None)
        }
        Ok(Relocation::Unchanged) => Ok(None),
        Err(e) => Ok(Some(e.message())),
    }
}

/// 呼んだ文書のウィンドウが、閉じる・保存・終了の前に、タブの文書 `document_id` のまだ本体に送っていない変更を
/// 送り切った（`crate::closing::DOCUMENT_FLUSH` への返事）。`complete` が偽なら、送れなかった変更が残っている
/// （`docs/spec/sync.md` の「ウィンドウと正本の同期が途切れたとき」）。省いたら送り切れたとする。
#[tauri::command]
pub fn document_flushed<R: Runtime>(
    window: WebviewWindow<R>,
    flushes: State<'_, Flushes>,
    document_id: String,
    complete: Option<bool>,
) -> Result<(), String> {
    check_tab(&window, &document_id)?;
    flushes.done(&document_id, complete.unwrap_or(true));
    Ok(())
}

/// 呼んだ文書のウィンドウの、タブの文書 `document_id` に、同期が途切れてまだ正本へ送れていない変更があるか
/// （`unsent`）。ある間は、正本が最後に書いた内容と同じでも未保存の印を出す（`docs/spec/sync.md`）。
#[tauri::command]
pub fn document_unsent<R: Runtime>(
    window: WebviewWindow<R>,
    document_windows: State<'_, DocumentWindows>,
    document_id: String,
    unsent: bool,
) -> Result<(), String> {
    check_tab(&window, &document_id)?;
    document_windows.set_unsent(&document_id, unsent);
    Ok(())
}

/// 呼んだ文書のウィンドウを、macOS のプリントのダイアログで印刷する（`docs/spec/editor.md` の「プリント」）。画面は
/// メニューの「プリント…」で印刷の中身を整えてから呼ぶ。
#[tauri::command]
pub fn window_print<R: Runtime>(window: WebviewWindow<R>) -> Result<(), String> {
    if !windows::is_document_label(window.label()) {
        return Err(format!(
            "{} は文書のウィンドウではありません",
            window.label()
        ));
    }
    crate::print::run(&window).map_err(|e| e.to_string())
}
