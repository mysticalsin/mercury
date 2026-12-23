//! The desktop around the app: the Dock icon, the trackpad, and what the screen is doing.

use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSApplicationPresentationOptions, NSHapticFeedbackManager, NSHapticFeedbackPattern,
    NSHapticFeedbackPerformanceTime, NSHapticFeedbackPerformer, NSImage, NSWorkspace,
};
use objc2_core_graphics::{CGDisplayIsInMirrorSet, CGMainDisplayID};
use objc2_foundation::NSData;

use crate::{Error, Presenting, Result};

/// Shows this picture in the Dock while the app runs.
pub fn set_dock_icon(png: &[u8]) -> Result<()> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new().ok_or(Error::MainThread)?);
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png))
        .ok_or_else(|| Error::Failed("The icon could not be read.".into()))?;
    // SAFETY: a live image, on the main thread.
    unsafe { app.setApplicationIconImage(Some(&image)) };
    Ok(())
}

/// One light tap on a trackpad that can tap. Elsewhere macOS does nothing.
pub fn haptic() -> Result<()> {
    MainThreadMarker::new().ok_or(Error::MainThread)?;
    NSHapticFeedbackManager::defaultPerformer().performFeedbackPattern_performanceTime(
        NSHapticFeedbackPattern::Generic,
        NSHapticFeedbackPerformanceTime::Now,
    );
    Ok(())
}

/// What macOS says about the screen. It has no public way to say that another app records it.
pub fn presenting() -> Result<Presenting> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new().ok_or(Error::MainThread)?);
    Ok(Presenting {
        mirrored: CGDisplayIsInMirrorSet(CGMainDisplayID()),
        full_screen: app.currentSystemPresentationOptions().contains(NSApplicationPresentationOptions::FullScreen),
    })
}

/// The Accessibility setting "Reduce transparency".
pub fn reduce_transparency() -> Result<bool> {
    Ok(NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency())
}
