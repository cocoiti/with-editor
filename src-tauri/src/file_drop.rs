//! ウィンドウへのファイルのドラッグとドロップを、文字のドラッグと分けて受ける（`docs/spec/files.md` の「ほかの開く手段」
//! 「ドロップの印」、`docs/adr/2026-11-29-file-drop-split-from-text-drag.md`）。
//!
//! Tauri のドラッグとドロップの受け口（`WindowEvent::DragDrop`）は、ファイルを含まないドラッグも含めてすべてを
//! 受けたことにし、WebView（WebKit）に渡さない（tauri-runtime-wry の受け口が常に `true` を返し、wry はそのとき
//! WKWebView の元のメソッドを呼ばない）。そのままではエディタの中の文字のドラッグ・ほかのアプリからの文字の
//! ドロップが効かない。そこでどのウィンドウでも Tauri の受け口を切り（[`disable`]）、WebView の実体のクラスを、
//! ドラッグのメソッドだけを差し替えた子のクラスに替える（[`watch`]）。ドラッグの中身にファイルがあればここで受けて
//! [`crate::opening::drag_drop`] に渡し、なければ元のメソッド（WebKit）に渡す。
//!
//! wry（0.57）の WebView のクラス `WryWebView` が `draggingEntered:` などを持つ形に頼るので、Tauri の版を上げるときに
//! `docs/manual-tests/files.md` の FILE-214・FILE-215 の手順で確かめ直す。

use std::path::PathBuf;

use tauri::{Manager, Runtime, WebviewWindow, WebviewWindowBuilder};

/// ウィンドウへのファイルのドラッグ（ファイルを含むドラッグだけ。文字のドラッグは WebView が受ける）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileDrag {
    /// ファイルをドラッグしてウィンドウの上に入れた。
    Enter,
    /// ウィンドウの外に出した・やめた。
    Leave,
    /// ドロップした。中身はドロップしたファイル・フォルダのパス（並びのとおり）。
    Drop(Vec<PathBuf>),
}

/// Tauri のドラッグとドロップの受け口を切る。アプリのウィンドウを作るときに必ず掛け、作ったら [`watch`] を呼ぶ。
pub fn disable<'a, R: Runtime, M: Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    builder.disable_drag_drop_handler()
}

/// ウィンドウ `window` へのファイルのドラッグを受け、[`crate::opening::drag_drop`] に渡す。受けないウィンドウ
/// （`opening::accepts_drop` でないもの）では、ファイルのドラッグを受けずに捨てる（WebView に渡すと、WebView が
/// そのファイルを読み込んで画面が替わることがある）。
pub fn watch<R: Runtime>(window: &WebviewWindow<R>) {
    #[cfg(target_os = "macos")]
    {
        let app = window.app_handle().clone();
        let label = window.label().to_owned();
        let accepts = crate::opening::accepts_drop(&label);
        let handler: macos::Handler = std::sync::Arc::new(move |drag: FileDrag| {
            let app_ = app.clone();
            let label = label.clone();
            // AppKit のドラッグの手順の中でダイアログを出さないよう、手順を終えてから開く。
            let _ = app.run_on_main_thread(move || {
                crate::opening::drag_drop(&app_, &label, drag);
            });
        });
        let result = window.with_webview(move |webview| {
            macos::watch(webview.inner(), accepts, handler);
        });
        if let Err(e) = result {
            eprintln!("ウィンドウへのファイルのドロップを受けられない: {e}");
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

#[cfg(target_os = "macos")]
mod macos {
    use std::{
        collections::HashMap,
        ffi::{CStr, c_void},
        path::PathBuf,
        sync::{Arc, Mutex, OnceLock},
    };

    use objc2::{
        ClassType, msg_send,
        runtime::{AnyClass, AnyObject, Bool, ClassBuilder, ProtocolObject, Sel},
        sel,
    };
    use objc2_app_kit::NSDraggingInfo;
    use objc2_foundation::{NSArray, NSURL};

    use super::FileDrag;

    pub type Handler = Arc<dyn Fn(FileDrag) + Send + Sync>;

    /// `NSDragOperationNone`。
    const DRAG_NONE: usize = 0;
    /// `NSDragOperationCopy`。
    const DRAG_COPY: usize = 1;

    /// 差し替えた WebView（ポインタ）ごとの受け方。WebView は main thread でだけ触る。
    struct Watched {
        /// ファイルのドロップを受けるウィンドウか。
        accepts: bool,
        handler: Handler,
    }

    static WATCHED: OnceLock<Mutex<HashMap<usize, Watched>>> = OnceLock::new();
    /// 差し替える前の WebView のクラス（wry の `WryWebView`）と、差し替えた子のクラス。
    static CLASSES: OnceLock<(&'static AnyClass, &'static AnyClass)> = OnceLock::new();

    fn watched() -> &'static Mutex<HashMap<usize, Watched>> {
        WATCHED.get_or_init(Default::default)
    }

    /// WKWebView `webview` のクラスを子のクラスに替える。main thread で呼ぶ。
    pub fn watch(webview: *mut c_void, accepts: bool, handler: Handler) {
        let webview = webview.cast::<AnyObject>();
        if webview.is_null() {
            return;
        }
        // SAFETY: Tauri の `PlatformWebview::inner` は生きている WKWebView を指す。
        let object: &AnyObject = unsafe { &*webview };
        let class = object.class();
        let (parent, child) = *CLASSES.get_or_init(|| (class, subclass(class)));
        if class != parent && class != child {
            eprintln!(
                "WebView のクラス {} が想定と違うので、ファイルのドロップを受けられない",
                class.name().to_string_lossy()
            );
            return;
        }
        watched()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(webview as usize, Watched { accepts, handler });
        if class == parent {
            // SAFETY: 子のクラスは `parent` を継ぎ、インスタンス変数を足さないので、同じ実体をそのまま使える。
            unsafe {
                AnyObject::set_class(object, child);
            }
        }
    }

    /// `parent` を継ぎ、ドラッグの 4 つのメソッドだけを差し替えた子のクラスを作る。
    pub(super) fn subclass(parent: &'static AnyClass) -> &'static AnyClass {
        let name = c"WithEditorFileDropWebView";
        if let Some(class) = AnyClass::get(name) {
            return class;
        }
        let mut builder = ClassBuilder::new(name, parent).expect("クラスの名前がほかと重ならない");
        // SAFETY: 各関数の型は NSDraggingDestination の該当するメソッドの型に合う。
        unsafe {
            builder.add_method(
                sel!(draggingEntered:),
                dragging_entered as extern "C-unwind" fn(_, _, _) -> _,
            );
            builder.add_method(
                sel!(draggingUpdated:),
                dragging_updated as extern "C-unwind" fn(_, _, _) -> _,
            );
            builder.add_method(
                sel!(draggingExited:),
                dragging_exited as extern "C-unwind" fn(_, _, _),
            );
            builder.add_method(
                sel!(performDragOperation:),
                perform_drag_operation as extern "C-unwind" fn(_, _, _) -> _,
            );
        }
        builder.register()
    }

    fn parent() -> &'static AnyClass {
        CLASSES.get().expect("子のクラスを作ってから呼ばれる").0
    }

    /// `this` の受け方。差し替えていない WebView なら `None`。
    fn find(this: &AnyObject) -> Option<(bool, Handler)> {
        let map = watched().lock().unwrap_or_else(|e| e.into_inner());
        map.get(&(std::ptr::from_ref(this) as usize))
            .map(|w| (w.accepts, w.handler.clone()))
    }

    /// ドラッグの中身のうち、ファイル・フォルダのパス（並びのとおり）。ファイルを含まなければ空。
    fn file_paths(info: *mut AnyObject) -> Vec<PathBuf> {
        if info.is_null() {
            return Vec::new();
        }
        // SAFETY: AppKit が渡す `sender` は NSDraggingInfo に従う生きているオブジェクト。
        let info: &ProtocolObject<dyn NSDraggingInfo> = unsafe { &*info.cast() };
        let pasteboard = info.draggingPasteboard();
        let classes = NSArray::from_slice(&[NSURL::class()]);
        // SAFETY: 読むクラスは NSURL（NSPasteboardReading に従う）だけで、options は渡さない。
        let Some(items) = (unsafe { pasteboard.readObjectsForClasses_options(&classes, None) })
        else {
            return Vec::new();
        };
        items
            .iter()
            .filter_map(|item| {
                let url = item.downcast_ref::<NSURL>()?;
                if !url.isFileURL() {
                    return None;
                }
                // `filePathURL` はファイルの参照の URL（`file:///.file/id=…`）をパスの URL にする。
                let path = url.filePathURL()?.path()?;
                // SAFETY: `UTF8String` は NSString が生きている間の NUL で終わる文字列を返す。
                let path = unsafe { CStr::from_ptr(path.UTF8String()) };
                Some(PathBuf::from(path.to_string_lossy().into_owned()))
            })
            .collect()
    }

    extern "C-unwind" fn dragging_entered(this: &AnyObject, _: Sel, info: *mut AnyObject) -> usize {
        match find(this) {
            Some((accepts, handler)) if !file_paths(info).is_empty() => {
                if !accepts {
                    return DRAG_NONE;
                }
                handler(FileDrag::Enter);
                DRAG_COPY
            }
            // SAFETY: 親のクラスは同じ型の `draggingEntered:` を持つ。
            _ => unsafe { msg_send![super(this, parent()), draggingEntered: info] },
        }
    }

    extern "C-unwind" fn dragging_updated(this: &AnyObject, _: Sel, info: *mut AnyObject) -> usize {
        match find(this) {
            Some((accepts, _)) if !file_paths(info).is_empty() => {
                if accepts {
                    DRAG_COPY
                } else {
                    DRAG_NONE
                }
            }
            // SAFETY: 親のクラスは同じ型の `draggingUpdated:` を持つ。
            _ => unsafe { msg_send![super(this, parent()), draggingUpdated: info] },
        }
    }

    extern "C-unwind" fn dragging_exited(this: &AnyObject, _: Sel, info: *mut AnyObject) {
        match find(this) {
            Some((accepts, handler)) if !file_paths(info).is_empty() => {
                if accepts {
                    handler(FileDrag::Leave);
                }
            }
            // SAFETY: 親のクラスは同じ型の `draggingExited:` を持つ。
            _ => unsafe { msg_send![super(this, parent()), draggingExited: info] },
        }
    }

    extern "C-unwind" fn perform_drag_operation(
        this: &AnyObject,
        _: Sel,
        info: *mut AnyObject,
    ) -> Bool {
        let paths = file_paths(info);
        match find(this) {
            Some((accepts, handler)) if !paths.is_empty() => {
                if !accepts {
                    return Bool::NO;
                }
                handler(FileDrag::Drop(paths));
                Bool::YES
            }
            // SAFETY: 親のクラスは同じ型の `performDragOperation:` を持つ。
            _ => unsafe { msg_send![super(this, parent()), performDragOperation: info] },
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use objc2::{
        runtime::{AnyClass, Sel},
        sel,
    };

    /// 差し替えるメソッドの型が WKWebView のメソッドの型に合う（合わなければ objc2 がクラスを作るときに止まる）。
    #[test]
    fn webview_のドラッグのメソッドを差し替えた子のクラスを作れる() {
        let Some(webview) = AnyClass::get(c"WKWebView") else {
            panic!("WebKit が読み込まれていない");
        };
        let child = super::macos::subclass(webview);
        assert_eq!(child.superclass(), Some(webview));
        let selectors: [Sel; 4] = [
            sel!(draggingEntered:),
            sel!(draggingUpdated:),
            sel!(draggingExited:),
            sel!(performDragOperation:),
        ];
        for selector in selectors {
            let own = child
                .instance_method(selector)
                .map(|m| m.implementation() as usize);
            let parent = webview
                .instance_method(selector)
                .map(|m| m.implementation() as usize);
            assert!(own.is_some());
            assert_ne!(own, parent);
        }
    }
}
