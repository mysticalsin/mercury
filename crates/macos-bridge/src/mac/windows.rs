use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{ClassType, MainThreadMarker, define_class, ffi, msg_send, sel};
use objc2_app_kit::{
    NSMainMenuWindowLevel, NSFloatingWindowLevel, NSPanel, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior,
    NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSNumber, NSObjectProtocol, NSRect, ns_string};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::{App, Display, Error, Layer, Rect, Result};

define_class!(
    // SAFETY: the class adds no fields, so a window of any NSWindow subclass can take it over.
    #[unsafe(super(NSPanel))]
    #[thread_kind = objc2::MainThreadOnly]
    #[name = "MercuryPanel"]
    struct Panel;

    impl Panel {
        // A borderless window refuses the keyboard by default, and the dock has a message box.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            false
        }

        // AppKit would otherwise push the notch window below the menu bar.
        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain(&self, frame: NSRect, _: Option<&NSScreen>) -> NSRect {
            frame
        }
    }
);

fn window(handle: &impl HasWindowHandle) -> Result<Retained<NSWindow>> {
    MainThreadMarker::new().ok_or(Error::MainThread)?;
    let handle = handle.window_handle().map_err(|error| Error::Failed(error.to_string()))?;
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else { return Err(Error::Unsupported) };
    // SAFETY: the borrowed handle keeps the view alive, and this is the main thread.
    let view: &NSView = unsafe { raw.ns_view.cast().as_ref() };
    view.window().ok_or_else(|| Error::Failed("The window is closed.".into()))
}

/// Keeps a window above other apps on every desktop, and lets it take clicks and typing
/// without bringing the rest of Mercury forward.
pub fn float(handle: &impl HasWindowHandle, layer: Layer) -> Result<()> {
    let window = window(handle)?;
    let panel = Panel::class();
    // Only a panel can take the keyboard while another app stays active. Changing the class is sound
    // while neither NSPanel nor `Panel` keeps fields of its own next to those of the original class.
    if NSPanel::class().instance_size() == NSWindow::class().instance_size()
        && panel.instance_size() == NSPanel::class().instance_size()
    {
        let object = Retained::as_ptr(&window).cast::<AnyObject>().cast_mut();
        // SAFETY: checked above, and AppKit allows changing the class of a window on the main thread.
        unsafe { ffi::object_setClass(object, panel) };
        window.setStyleMask(window.styleMask() | NSWindowStyleMask::NonactivatingPanel);
        // AppKit tells the window server about that style only while it creates a panel. Without the second
        // step a click on this window would bring Mercury forward.
        if window.respondsToSelector(sel!(_setPreventsActivation:)) {
            // SAFETY: it takes one BOOL, returns nothing, and this is the main thread.
            let _: () = unsafe { msg_send![&*window, _setPreventsActivation: true] };
        }
    }
    window.setHidesOnDeactivate(false);
    window.setLevel(match layer {
        Layer::Floating => NSFloatingWindowLevel,
        Layer::MenuBar => NSMainMenuWindowLevel + 1,
    });
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    Ok(())
}

/// Shows a floating window without activating Mercury. `keyboard` also sends it what the person types.
pub fn show(handle: &impl HasWindowHandle, keyboard: bool) -> Result<()> {
    let window = window(handle)?;
    window.orderFrontRegardless();
    if keyboard {
        window.makeKeyWindow();
        // A window made without focus leaves the keys with itself, and the page would never hear Escape.
        // The web view is the first view inside the content view.
        if let Some(page) = window.contentView().and_then(|content| content.subviews().firstObject()) {
            window.makeFirstResponder(Some(&page));
        }
    }
    Ok(())
}

/// The `CGDirectDisplayID`. `-[NSScreen CGDirectDisplayID]` says the same but only from macOS 26 on, and
/// calling it earlier ends the app.
fn number(screen: &NSScreen) -> u32 {
    let value = screen.deviceDescription().objectForKey(ns_string!("NSScreenNumber"));
    value.and_then(|value| value.downcast::<NSNumber>().ok()).map_or(0, |number| number.unsignedIntValue())
}

pub fn displays() -> Result<Vec<Display>> {
    let screens = NSScreen::screens(MainThreadMarker::new().ok_or(Error::MainThread)?);
    // AppKit measures from the bottom left of the first screen.
    let top = screens.firstObject().map_or(0.0, |first| first.frame().max().y);
    let flip = |rect: NSRect| Rect {
        x: rect.origin.x,
        y: top - rect.max().y,
        width: rect.size.width,
        height: rect.size.height,
    };
    Ok(screens
        .iter()
        .map(|screen| {
            let (frame, inset) = (screen.frame(), screen.safeAreaInsets().top);
            let (left, right) = (screen.auxiliaryTopLeftArea(), screen.auxiliaryTopRightArea());
            Display {
                id: number(&screen),
                name: screen.localizedName().to_string(),
                frame: flip(frame),
                menu_bar: frame.max().y - screen.visibleFrame().max().y,
                notch: (inset > 0.0 && right.min().x > left.max().x).then(|| Rect {
                    x: left.max().x,
                    y: top - frame.max().y,
                    width: right.min().x - left.max().x,
                    height: inset,
                }),
            }
        })
        .collect())
}

pub fn frontmost() -> Result<App> {
    let app = NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .ok_or_else(|| Error::Failed("No app is in front.".into()))?;
    let text = |value: Option<Retained<objc2_foundation::NSString>>| value.map(|s| s.to_string()).unwrap_or_default();
    Ok(App { name: text(app.localizedName()), bundle: text(app.bundleIdentifier()), pid: app.processIdentifier() })
}
