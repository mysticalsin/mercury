use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::mpsc;

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_app_kit::NSWorkspace;
use objc2_application_services::{AXIsProcessTrusted, AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaType, AVMediaTypeAudio};
use objc2_core_foundation::{CFBoolean, CFDictionary};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_foundation::{NSError, NSString, NSURL};
use objc2_local_authentication::{LAContext, LAPolicy};

use super::{PATIENCE, message, notices, wait};
use crate::{Access, Error, Permission, Result};

pub fn access(permission: Permission) -> Result<Access> {
    let known = |granted| if granted { Access::Granted } else { Access::Missing };
    match permission {
        Permission::Microphone => {
            // SAFETY: a class method that takes a constant string and has no other requirement.
            let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio()?) };
            Ok(match status {
                AVAuthorizationStatus::Authorized => Access::Granted,
                AVAuthorizationStatus::NotDetermined => Access::Missing,
                _ => Access::Denied,
            })
        }
        Permission::ScreenRecording => Ok(known(CGPreflightScreenCaptureAccess())),
        // SAFETY: reads the state of this process and takes no arguments.
        Permission::Accessibility => Ok(known(unsafe { AXIsProcessTrusted() })),
        Permission::FullDiskAccess => full_disk().map(known),
        Permission::Notifications => notices::access(),
    }
}

/// Asks where macOS allows an app to ask, and opens System Settings where it does not.
pub fn request(permission: Permission) -> Result<Access> {
    match (permission, access(permission)?) {
        (_, Access::Granted) => return Ok(Access::Granted),
        (_, Access::Denied) | (Permission::FullDiskAccess, _) => open_settings(permission)?,
        (Permission::Microphone, _) => {
            let (send, answer) = mpsc::channel();
            let reply = RcBlock::new(move |granted: Bool| {
                let _ = send.send(granted.as_bool());
            });
            // SAFETY: the block owns what it captures and may be called from any thread.
            unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio()?, &reply) };
            wait(answer, PATIENCE)?;
        }
        (Permission::ScreenRecording, _) => {
            CGRequestScreenCaptureAccess();
        }
        (Permission::Accessibility, _) => {
            // SAFETY: the option key is a constant string and its value a boolean, as documented.
            unsafe {
                let options = CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[CFBoolean::new(true)]);
                AXIsProcessTrustedWithOptions(Some(options.as_opaque()));
            }
        }
        (Permission::Notifications, _) => notices::request()?,
    }
    access(permission)
}

pub fn open_settings(permission: Permission) -> Result<()> {
    let pane = match permission {
        Permission::Microphone => "com.apple.preference.security?Privacy_Microphone",
        Permission::ScreenRecording => "com.apple.preference.security?Privacy_ScreenCapture",
        Permission::Accessibility => "com.apple.preference.security?Privacy_Accessibility",
        Permission::FullDiskAccess => "com.apple.preference.security?Privacy_AllFiles",
        Permission::Notifications => "com.apple.Notifications-Settings.extension",
    };
    let url = NSURL::URLWithString(&NSString::from_str(&format!("x-apple.systempreferences:{pane}")));
    match url {
        Some(url) if NSWorkspace::sharedWorkspace().openURL(&url) => Ok(()),
        _ => Err(Error::Failed("System Settings did not open.".into())),
    }
}

/// Whether [`confirm`] has something to ask with: Touch ID, a watch or a login password.
pub fn can_confirm() -> bool {
    // SAFETY: asks a new context whether the policy could run; nothing is shown.
    unsafe { LAContext::new().canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthentication) }.is_ok()
}

/// Touch ID, a paired watch or the login password. `false` when the person cancels.
pub fn confirm(reason: &str) -> Result<bool> {
    let (send, answer) = mpsc::channel();
    let reply = RcBlock::new(move |confirmed: Bool, _: *mut NSError| {
        let _ = send.send(confirmed.as_bool());
    });
    let policy = LAPolicy::DeviceOwnerAuthentication;
    // SAFETY: the context outlives the wait below and the block owns what it captures.
    unsafe {
        let context = LAContext::new();
        context.canEvaluatePolicy_error(policy).map_err(|error| Error::Failed(error.localizedDescription().to_string()))?;
        context.evaluatePolicy_localizedReason_reply(policy, &NSString::from_str(reason), &reply);
        let confirmed = wait(answer, PATIENCE);
        context.invalidate();
        confirmed
    }
}

fn audio() -> Result<&'static AVMediaType> {
    // SAFETY: a constant exported by AVFoundation.
    unsafe { AVMediaTypeAudio }.ok_or(Error::Unsupported)
}

/// macOS has no question for this one. Its own permission database is readable only with full access.
fn full_disk() -> Result<bool> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    match std::fs::File::open(home.join("Library/Application Support/com.apple.TCC/TCC.db")) {
        Ok(_) => Ok(true),
        Err(error) if matches!(error.kind(), ErrorKind::PermissionDenied | ErrorKind::NotFound) => Ok(false),
        Err(error) => Err(Error::Failed(error.to_string())),
    }
}

/// Turns the arguments of a `(granted, error)` completion handler into one result.
///
/// # Safety
/// `error` is null or points to a live `NSError`.
pub(super) unsafe fn outcome(granted: Bool, error: *mut NSError) -> Result<bool> {
    // SAFETY: promised by the caller.
    match unsafe { message(error) } {
        Some(message) if !granted.as_bool() => Err(Error::Failed(message)),
        _ => Ok(granted.as_bool()),
    }
}
