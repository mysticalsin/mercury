use objc2_core_foundation::CFString;
use objc2_io_kit::{
    IOPMAssertionCreateWithName, IOPMAssertionID, IOPMAssertionRelease, IOPSCopyPowerSourcesInfo,
    IOPSGetProvidingPowerSourceType, kIOPMAssertionLevelOn, kIOPMBatteryPowerKey, kIOReturnSuccess,
};

use crate::{Error, Result};

/// Keeps the computer from sleeping on its own until dropped. The display may still turn off,
/// and closing the lid still sleeps it.
#[derive(Debug)]
pub struct Awake(IOPMAssertionID);

impl Awake {
    /// `reason` is what `pmset -g assertions` shows.
    pub fn hold(reason: &str) -> Result<Self> {
        let kind = CFString::from_static_str("PreventUserIdleSystemSleep");
        let reason = CFString::from_str(reason);
        let mut id = 0;
        // SAFETY: both strings and `id` outlive the call.
        let code = unsafe { IOPMAssertionCreateWithName(Some(&kind), kIOPMAssertionLevelOn, Some(&reason), &mut id) };
        if code == kIOReturnSuccess { Ok(Self(id)) } else { Err(Error::Failed(format!("macOS refused to stay awake ({code})."))) }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        IOPMAssertionRelease(self.0);
    }
}

pub fn on_battery() -> Result<bool> {
    let snapshot = IOPSCopyPowerSourcesInfo().ok_or(Error::Unsupported)?;
    // SAFETY: the snapshot comes from the call above and is alive.
    let source = unsafe { IOPSGetProvidingPowerSourceType(Some(&snapshot)) }.ok_or(Error::Unsupported)?;
    Ok(Some(source.to_string().as_str()) == kIOPMBatteryPowerKey.to_str().ok())
}
