use std::sync::OnceLock;

use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, ffi, sel};
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};

use crate::{Error, Result};

type MayQuit = Box<dyn Fn() -> bool + Send + Sync>;

static MAY_QUIT: OnceLock<MayQuit> = OnceLock::new();

extern "C-unwind" fn should_terminate(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> NSApplicationTerminateReply {
    if MAY_QUIT.get().is_none_or(|may_quit| may_quit()) {
        NSApplicationTerminateReply::TerminateNow
    } else {
        NSApplicationTerminateReply::TerminateCancel
    }
}

/// Asks `may_quit` before macOS ends the app from its Dock icon, at logout or at shutdown.
/// Call once on the main thread, after the app has started.
pub fn on_quit(may_quit: impl Fn() -> bool + Send + Sync + 'static) -> Result<()> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new().ok_or(Error::MainThread)?);
    let delegate = app.delegate().ok_or_else(|| Error::Failed("The app has not started.".into()))?;
    let object: &AnyObject = (*delegate).as_ref();
    let class: *const AnyClass = object.class();
    MAY_QUIT.set(Box::new(may_quit)).map_err(|_| Error::Failed("Already asked before quitting.".into()))?;
    // SAFETY: `Q@:@` describes `should_terminate`: an NSUInteger from self, the selector and one object.
    // The call changes nothing when the class already answers this message.
    let added = unsafe {
        let method: Imp = std::mem::transmute::<
            extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> NSApplicationTerminateReply,
            Imp,
        >(should_terminate);
        ffi::class_addMethod(class.cast_mut(), sel!(applicationShouldTerminate:), method, c"Q@:@".as_ptr())
    };

    if !added.as_bool() {
        return Err(Error::Failed("macOS did not accept the question before quitting.".into()));
    }
    // AppKit notes which messages a delegate answers when it is set.
    app.setDelegate(Some(&delegate));
    Ok(())
}
