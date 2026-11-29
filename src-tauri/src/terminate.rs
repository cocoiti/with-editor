//! Dock のメニューの「終了」・macOS のログアウトや再起動による終了の要求（`docs/spec/app.md` の「起動と終了」）。
//!
//! tao（0.37）のアプリの delegate は `applicationShouldTerminate:` を持たないので、macOS はこの要求で確かめずに
//! 終わる（`RunEvent::ExitRequested` は来ず、`RunEvent::Exit` は止められない）。そこで起動のときに、tao の delegate の
//! クラスに `applicationShouldTerminate:` を足し、`NSTerminateLater` を返して Cmd+Q と同じ手順
//! （`crate::closing::request_quit`）を始め、手順が終わったら `replyToApplicationShouldTerminate:` で返す
//! （`docs/adr/2026-11-29-explicit-save-only.md`）。Cmd+Q（メニューの「with-editor を終了」）と、終われると決めたあとの
//! `AppHandle::exit` は、この要求を通らない。tao が `applicationShouldTerminate:` を持つようになったら足せないので、
//! Tauri の版を上げるときに確かめ直す。

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager, Runtime};

/// `applicationShouldTerminate:` に `NSTerminateLater` を返し、返事を待たせている。
static PENDING: AtomicBool = AtomicBool::new(false);

/// 終了の要求を止められるようにする。起動のとき（`setup`）に main thread で 1 回呼ぶ。
pub fn install<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "macos")]
    macos::install(app.clone());
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// 終了の手順が終わった。`quit` なら終わり、そうでなければ終了をやめる（Dock の「終了」・ログアウトの要求を
/// 待たせていれば、それに返す）。main thread で呼ぶ。
pub fn finish<R: Runtime>(app: &AppHandle<R>, quit: bool) {
    // 正しい終了なので、この起動で開いた文書の控えを消す（docs/spec/app.md の「起動と終了」）。
    if quit {
        // ウィンドウを閉じる前に、次の起動で開き直すかを決めて記録を書くか消す（docs/spec/app.md の「書く時点」）。
        crate::relaunch::finish(app);
        crate::recovery::finish(app);
    } else if let Some(state) = app.try_state::<crate::relaunch::SessionState>() {
        state.cancel_quit();
    }
    if PENDING.swap(false, Ordering::SeqCst) {
        #[cfg(target_os = "macos")]
        macos::reply(quit);
        return;
    }
    if quit {
        app.exit(0);
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::sync::{OnceLock, atomic::Ordering};

    use objc2::{
        MainThreadMarker, ffi,
        runtime::{AnyClass, AnyObject, Imp, Sel},
        sel,
    };
    use objc2_app_kit::NSApplication;
    use tauri::{AppHandle, Runtime};

    use super::PENDING;

    /// `NSApplicationTerminateReply` の `NSTerminateLater`。
    const TERMINATE_LATER: usize = 2;
    /// `NSApplicationTerminateReply` の `NSTerminateNow`。
    const TERMINATE_NOW: usize = 1;

    /// 終了の手順を始める関数（`install` で入れる）。
    static START: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

    pub fn install<R: Runtime>(app: AppHandle<R>) {
        if START
            .set(Box::new(move || crate::closing::request_quit(&app)))
            .is_err()
        {
            return;
        }
        let Some(mtm) = MainThreadMarker::new() else {
            eprintln!("終了の要求の受け取りは main thread で入れる");
            return;
        };
        let application = NSApplication::sharedApplication(mtm);
        let Some(delegate) = application.delegate() else {
            eprintln!("アプリの delegate がないので、終了の要求を止められない");
            return;
        };
        let object: &AnyObject = delegate.as_ref();
        let class: &AnyClass = object.class();
        // SAFETY: `should_terminate` は `applicationShouldTerminate:` の型（`- (NSUInteger)…:(NSApplication *)`、
        // 型の符号 `Q@:@`）に合う。`Imp` は引数を消した関数のポインタの型で、呼ぶ側（objc_msgSend）が元の型で呼ぶ。
        let added = unsafe {
            let imp: Imp = std::mem::transmute::<
                extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize,
                Imp,
            >(should_terminate);
            ffi::class_addMethod(
                std::ptr::from_ref(class).cast_mut(),
                sel!(applicationShouldTerminate:),
                imp,
                c"Q@:@".as_ptr(),
            )
        };
        if !added.as_bool() {
            eprintln!(
                "アプリの delegate がすでに applicationShouldTerminate: を持つので、足さない"
            );
            return;
        }
        // NSApplication は delegate を受け取ったときに、delegate がどのメソッドに応えるかを覚えることがある。足した
        // メソッドを見させるため、同じ delegate を渡し直す（delegate は tao が持ち続ける）。
        application.setDelegate(None);
        application.setDelegate(Some(&delegate));
    }

    extern "C-unwind" fn should_terminate(
        _delegate: &AnyObject,
        _command: Sel,
        _sender: *mut AnyObject,
    ) -> usize {
        let Some(start) = START.get() else {
            return TERMINATE_NOW;
        };
        PENDING.store(true, Ordering::SeqCst);
        start();
        TERMINATE_LATER
    }

    pub fn reply(quit: bool) {
        match MainThreadMarker::new() {
            Some(mtm) => {
                NSApplication::sharedApplication(mtm).replyToApplicationShouldTerminate(quit)
            }
            None => eprintln!("終了の要求への返事は main thread で行う"),
        }
    }
}
