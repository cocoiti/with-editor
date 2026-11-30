//! ウィンドウへのファイルのドラッグとドロップを、文字のドラッグと分けて受ける（`docs/spec/files.md` の「ほかの開く手段」
//! 「ドロップの印」、`docs/adr/2026-11-30-file-drop-replace-webview-methods.md`）。
//!
//! Tauri のドラッグとドロップの受け口（`WindowEvent::DragDrop`）は、ファイルを含まないドラッグも含めてすべてを
//! 受けたことにし、WebView（WebKit）に渡さない（tauri-runtime-wry の受け口が常に `true` を返し、wry はそのとき
//! WKWebView の元のメソッドを呼ばない）。そのままではエディタの中の文字のドラッグ・ほかのアプリからの文字の
//! ドロップが効かない。そこでどのウィンドウでも Tauri の受け口を切り（[`disable`]）、WebView のクラス（wry の
//! `WryWebView`）のドラッグの 4 つのメソッドの実装をその場で差し替える（[`watch`]）。ドラッグの中身にファイルがあれば
//! ここで受けて [`crate::opening::drag_drop`] に渡し、なければ元の実装（wry から WebKit）に渡す。
//!
//! WebView の実体のクラスは替えない（`object_setClass` で子のクラスに替えると、AppKit がウィンドウを前にするときに
//! `NSDynamicProperties` の `Assertion failed: (imp != NULL)` で落ちる。Issue #150）。
//!
//! wry（0.57）の WebView のクラス `WryWebView` が `draggingEntered:` などを持つ形に頼るので、Tauri の版を上げるときに
//! `docs/manual-tests/files.md` の FILE-214・FILE-215 の手順と、起動のテスト（`make check-launch`）で確かめ直す。

use std::path::PathBuf;

use tauri::{Manager, Runtime, WebviewWindow, WebviewWindowBuilder};

/// ウィンドウへのファイルのドラッグ（ファイルを含むドラッグだけ。文字のドラッグは WebView が受ける）。
// macOS の部品（AppKit のドラッグ・開く頼み・Dock）からだけ使う。Linux の開発用のビルド（E2E）では使わない。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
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
        ClassType, ffi,
        runtime::{AnyClass, AnyObject, Bool, Imp, ProtocolObject, Sel},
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

    /// `draggingEntered:`・`draggingUpdated:` の実装の型。
    type DragOperationFn = unsafe extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize;
    /// `draggingExited:` の実装の型。
    type DragExitedFn = unsafe extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject);
    /// `performDragOperation:` の実装の型。
    type PerformDragFn = unsafe extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> Bool;

    /// 差し替えた WebView（ポインタ）ごとの受け方。WebView は main thread でだけ触る。
    struct Watched {
        /// ファイルのドロップを受けるウィンドウか。
        accepts: bool,
        handler: Handler,
    }

    /// ドラッグの 4 つのメソッドの、差し替える前の実装。
    #[derive(Clone, Copy)]
    pub(super) struct Originals {
        entered: Imp,
        updated: Imp,
        exited: Imp,
        perform: Imp,
    }

    static WATCHED: OnceLock<Mutex<HashMap<usize, Watched>>> = OnceLock::new();
    /// メソッドを差し替えた WebView のクラス（wry の `WryWebView`）と、差し替える前の実装。
    static REPLACED: OnceLock<(&'static AnyClass, Originals)> = OnceLock::new();

    fn watched() -> &'static Mutex<HashMap<usize, Watched>> {
        WATCHED.get_or_init(Default::default)
    }

    /// WKWebView `webview` へのファイルのドラッグを受ける。最初に呼ばれたときに、その WebView のクラスのドラッグの
    /// メソッドを差し替える。main thread で呼ぶ。
    pub fn watch(webview: *mut c_void, accepts: bool, handler: Handler) {
        let webview = webview.cast::<AnyObject>();
        if webview.is_null() {
            return;
        }
        // SAFETY: Tauri の `PlatformWebview::inner` は生きている WKWebView を指す。
        let object: &AnyObject = unsafe { &*webview };
        let class = object.class();
        // SAFETY: WKWebView のクラスは NSDraggingDestination の 4 つのメソッドを持ち（wry の `WryWebView` は自分で
        // 持つ）、ここで 1 回だけ差し替える。
        let (replaced, _) = *REPLACED.get_or_init(|| (class, unsafe { replace_methods(class) }));
        if class != replaced {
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
    }

    /// `class` のドラッグの 4 つのメソッドの実装を差し替え、差し替える前の実装を返す。`class` が継いでいるだけの
    /// メソッドは `class` に足し、親のクラスの実装は替えない。
    ///
    /// # Safety
    ///
    /// `class` は 4 つのメソッドを（継いだものも含めて）NSDraggingDestination の型で持つ。1 つのクラスには 1 回だけ
    /// 呼び、差し替えたメソッドが呼ばれる前に、返した実装を [`REPLACED`] に入れる（テストを除く）。
    pub(super) unsafe fn replace_methods(class: &'static AnyClass) -> Originals {
        // SAFETY: 各関数の型は NSDraggingDestination の該当するメソッドの型に合う（呼び出しの規約は Imp と同じ）。
        unsafe {
            Originals {
                entered: replace(
                    class,
                    sel!(draggingEntered:),
                    std::mem::transmute::<DragOperationFn, Imp>(dragging_entered),
                ),
                updated: replace(
                    class,
                    sel!(draggingUpdated:),
                    std::mem::transmute::<DragOperationFn, Imp>(dragging_updated),
                ),
                exited: replace(
                    class,
                    sel!(draggingExited:),
                    std::mem::transmute::<DragExitedFn, Imp>(dragging_exited),
                ),
                perform: replace(
                    class,
                    sel!(performDragOperation:),
                    std::mem::transmute::<PerformDragFn, Imp>(perform_drag_operation),
                ),
            }
        }
    }

    /// `class` の `sel` の実装を `imp` にし、前の実装（継いでいたなら親のクラスの実装）を返す。
    ///
    /// # Safety
    ///
    /// `imp` は `class` の `sel` のメソッドと同じ型の関数。
    unsafe fn replace(class: &'static AnyClass, sel: Sel, imp: Imp) -> Imp {
        let method = class
            .instance_method(sel)
            .expect("WebView のクラスがドラッグのメソッドを持つ");
        let original = method.implementation();
        // SAFETY: `method` は登録済みのクラスのメソッド。
        let types = unsafe { ffi::method_getTypeEncoding(method) };
        // SAFETY: `class` は登録済みのクラスで、`types` は元のメソッドの型。`class` 自身のメソッドなら実装だけを替え、
        // 継いだメソッドなら `class` に同じ型で足す。
        unsafe {
            ffi::class_replaceMethod(std::ptr::from_ref(class).cast_mut(), sel, imp, types);
        }
        original
    }

    fn originals() -> Originals {
        REPLACED.get().expect("メソッドを差し替えてから呼ばれる").1
    }

    /// テストで、差し替えた実装が元の実装を呼べるかを確かめるために、[`REPLACED`] を入れる。
    #[cfg(test)]
    pub(super) fn set_replaced_for_test(class: &'static AnyClass, originals: Originals) {
        assert!(REPLACED.set((class, originals)).is_ok());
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

    extern "C-unwind" fn dragging_entered(
        this: &AnyObject,
        cmd: Sel,
        info: *mut AnyObject,
    ) -> usize {
        match find(this) {
            Some((accepts, handler)) if !file_paths(info).is_empty() => {
                if !accepts {
                    return DRAG_NONE;
                }
                handler(FileDrag::Enter);
                DRAG_COPY
            }
            // SAFETY: 元の実装は同じ型の `draggingEntered:`。
            _ => unsafe {
                std::mem::transmute::<Imp, DragOperationFn>(originals().entered)(this, cmd, info)
            },
        }
    }

    extern "C-unwind" fn dragging_updated(
        this: &AnyObject,
        cmd: Sel,
        info: *mut AnyObject,
    ) -> usize {
        match find(this) {
            Some((accepts, _)) if !file_paths(info).is_empty() => {
                if accepts {
                    DRAG_COPY
                } else {
                    DRAG_NONE
                }
            }
            // SAFETY: 元の実装は同じ型の `draggingUpdated:`。
            _ => unsafe {
                std::mem::transmute::<Imp, DragOperationFn>(originals().updated)(this, cmd, info)
            },
        }
    }

    extern "C-unwind" fn dragging_exited(this: &AnyObject, cmd: Sel, info: *mut AnyObject) {
        match find(this) {
            Some((accepts, handler)) if !file_paths(info).is_empty() => {
                if accepts {
                    handler(FileDrag::Leave);
                }
            }
            // SAFETY: 元の実装は同じ型の `draggingExited:`。
            _ => unsafe {
                std::mem::transmute::<Imp, DragExitedFn>(originals().exited)(this, cmd, info)
            },
        }
    }

    extern "C-unwind" fn perform_drag_operation(
        this: &AnyObject,
        cmd: Sel,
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
            // SAFETY: 元の実装は同じ型の `performDragOperation:`。
            _ => unsafe {
                std::mem::transmute::<Imp, PerformDragFn>(originals().perform)(this, cmd, info)
            },
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use objc2::{
        ClassType, msg_send,
        runtime::{AnyClass, AnyObject, Bool, ClassBuilder, NSObject, Sel},
        sel,
    };

    fn selectors() -> [Sel; 4] {
        [
            sel!(draggingEntered:),
            sel!(draggingUpdated:),
            sel!(draggingExited:),
            sel!(performDragOperation:),
        ]
    }

    /// 元の実装の印。差し替えた実装から元の実装に渡ったかを見分ける。
    const ORIGINAL_OPERATION: usize = 7;

    extern "C-unwind" fn original_operation(_: &AnyObject, _: Sel, _: *mut AnyObject) -> usize {
        ORIGINAL_OPERATION
    }

    extern "C-unwind" fn original_exited(_: &AnyObject, _: Sel, _: *mut AnyObject) {}

    extern "C-unwind" fn original_perform(_: &AnyObject, _: Sel, _: *mut AnyObject) -> Bool {
        Bool::YES
    }

    /// wry の `WryWebView` のように、ドラッグの 4 つのメソッドを自分で持つクラス。
    fn drag_destination_class(name: &std::ffi::CStr) -> &'static AnyClass {
        let mut builder = ClassBuilder::new(name, NSObject::class()).expect("名前が重ならない");
        // SAFETY: 各関数の型は NSDraggingDestination の該当するメソッドの型に合う。
        unsafe {
            builder.add_method(
                sel!(draggingEntered:),
                original_operation as extern "C-unwind" fn(_, _, _) -> _,
            );
            builder.add_method(
                sel!(draggingUpdated:),
                original_operation as extern "C-unwind" fn(_, _, _) -> _,
            );
            builder.add_method(
                sel!(draggingExited:),
                original_exited as extern "C-unwind" fn(_, _, _),
            );
            builder.add_method(
                sel!(performDragOperation:),
                original_perform as extern "C-unwind" fn(_, _, _) -> _,
            );
        }
        builder.register()
    }

    fn own_implementation(class: &AnyClass, selector: Sel) -> Option<usize> {
        class
            .instance_methods()
            .iter()
            .find(|m| m.name() == selector)
            .map(|m| m.implementation() as usize)
    }

    /// 差し替えはクラスを替えずにメソッドの実装だけを替え、差し替えていない実体へのドラッグは元の実装に渡す。
    #[test]
    fn webview_のクラスのドラッグのメソッドをその場で差し替え_受けない実体は元の実装に渡す() {
        let class = drag_destination_class(c"WithEditorTestDragDestination");
        let before = selectors().map(|s| own_implementation(class, s));
        // SAFETY: テストのクラスは 4 つのメソッドを NSDraggingDestination の型で持ち、1 回だけ差し替える。
        let originals = unsafe { super::macos::replace_methods(class) };
        super::macos::set_replaced_for_test(class, originals);
        for (selector, before) in selectors().iter().zip(before) {
            assert!(before.is_some());
            assert_ne!(own_implementation(class, *selector), before);
        }
        // SAFETY: テストのクラスは NSObject を継ぎ、インスタンス変数を持たない。
        let object: objc2::rc::Retained<AnyObject> = unsafe { msg_send![class, new] };
        assert_eq!(object.class(), class);
        let info: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: 差し替えた実装は空の `sender` でファイルなしとして扱う。
        let entered: usize = unsafe { msg_send![&*object, draggingEntered: info] };
        let updated: usize = unsafe { msg_send![&*object, draggingUpdated: info] };
        let performed: Bool = unsafe { msg_send![&*object, performDragOperation: info] };
        let (): () = unsafe { msg_send![&*object, draggingExited: info] };
        assert_eq!(entered, ORIGINAL_OPERATION);
        assert_eq!(updated, ORIGINAL_OPERATION);
        assert!(performed.as_bool());
    }

    /// 差し替えるクラスが継いでいるだけのメソッドは、そのクラスに足し、親のクラス（WKWebView）の実装は替えない。
    #[test]
    fn 継いだドラッグのメソッドは子のクラスに足し_親のクラスの実装は替えない() {
        let parent = drag_destination_class(c"WithEditorTestDragParent");
        let builder =
            ClassBuilder::new(c"WithEditorTestDragChild", parent).expect("名前が重ならない");
        let child = builder.register();
        let before = selectors().map(|s| own_implementation(parent, s));
        // SAFETY: 子のクラスは親のクラスから 4 つのメソッドを継ぐ。差し替えた実装は呼ばない。
        let _ = unsafe { super::macos::replace_methods(child) };
        for (selector, before) in selectors().iter().zip(before) {
            assert_eq!(own_implementation(parent, *selector), before);
            assert!(own_implementation(child, *selector).is_some());
            assert_ne!(own_implementation(child, *selector), before);
        }
    }

    /// WKWebView に 4 つのメソッドがある（ないと差し替えられず、[`super::macos::watch`] が止まる）。
    #[test]
    fn webview_のクラスがドラッグのメソッドを持つ() {
        let Some(webview) = AnyClass::get(c"WKWebView") else {
            panic!("WebKit が読み込まれていない");
        };
        for selector in selectors() {
            assert!(webview.instance_method(selector).is_some());
        }
    }
}
