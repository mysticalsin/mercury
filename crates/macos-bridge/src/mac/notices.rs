use std::ptr::NonNull;
use std::sync::OnceLock;
use std::sync::mpsc;

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNNotificationSettings, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

use super::access::outcome;
use super::{PATIENCE, PROMPT, message, wait};
use crate::{Access, Error, Result};

type OnNotice = Box<dyn Fn(String) + Send + Sync>;

static ON_NOTICE: OnceLock<OnNotice> = OnceLock::new();

define_class!(
    // SAFETY: NSObject has no subclassing requirements and the class adds no state.
    #[unsafe(super(NSObject))]
    #[name = "MercuryNotices"]
    struct Notices;

    unsafe impl NSObjectProtocol for Notices {}

    unsafe impl UNUserNotificationCenterDelegate for Notices {
        // The interface already decided that this notice should be seen, so show it in front of Mercury too.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _: &UNUserNotificationCenter,
            _: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(&self, _: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
            if let Some(on_notice) = ON_NOTICE.get() {
                on_notice(response.notification().request().identifier().to_string());
            }
            done.call(());
        }
    }
);

/// `currentNotificationCenter` aborts a process that is not an app bundle, such as a test.
fn center() -> Result<Retained<UNUserNotificationCenter>> {
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return Err(Error::Failed("Notifications need the installed app.".into()));
    }
    Ok(UNUserNotificationCenter::currentNotificationCenter())
}

pub(super) fn access() -> Result<Access> {
    let (send, answer) = mpsc::channel();
    let reply = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
        // SAFETY: macOS passes a live object for the length of the call.
        let _ = send.send(unsafe { settings.as_ref() }.authorizationStatus());
    });
    center()?.getNotificationSettingsWithCompletionHandler(&reply);
    Ok(match wait(answer, PROMPT)? {
        UNAuthorizationStatus::Denied => Access::Denied,
        UNAuthorizationStatus::NotDetermined => Access::Missing,
        _ => Access::Granted,
    })
}

pub(super) fn request() -> Result<()> {
    let (send, answer) = mpsc::channel();
    let reply = RcBlock::new(move |granted: Bool, error: *mut NSError| {
        // SAFETY: macOS passes null or a live error for the length of the call.
        let _ = send.send(unsafe { outcome(granted, error) });
    });
    // Without `Badge`, macOS hides the number on the Dock icon once it has asked about notifications.
    let wanted = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Badge;
    center()?.requestAuthorizationWithOptions_completionHandler(wanted, &reply);
    wait(answer, PATIENCE)?.map(drop)
}

/// Calls `on_notice` with the id of every notice the person clicks. Set once, before the first notice.
pub fn on_notice(on_notice: impl Fn(String) + Send + Sync + 'static) -> Result<()> {
    let center = center()?;
    if ON_NOTICE.set(Box::new(on_notice)).is_ok() {
        // SAFETY: plain initializer of an NSObject subclass without state.
        let delegate: Retained<Notices> = unsafe { msg_send![Notices::alloc(), init] };
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        // The centre keeps a weak reference and the app needs the delegate until it quits.
        std::mem::forget(delegate);
    }
    Ok(())
}

/// Shows a silent banner. The same id replaces the earlier one.
pub fn notify(id: &str, title: &str, body: &str) -> Result<()> {
    let center = center()?;
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(id), &content, None);
    let (send, answer) = mpsc::channel();
    let reply = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: macOS passes null or a live error for the length of the call.
        let _ = send.send(unsafe { message(error) });
    });
    center.addNotificationRequest_withCompletionHandler(&request, Some(&reply));
    wait(answer, PROMPT)?.map_or(Ok(()), |message| Err(Error::Failed(message)))
}

pub fn withdraw(id: &str) -> Result<()> {
    center()?.removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&[NSString::from_str(id)]));
    Ok(())
}
