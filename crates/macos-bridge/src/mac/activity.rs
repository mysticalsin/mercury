//! Whether a microphone is in use. macOS answers that without any permission, and nothing else is
//! asked: not which program, no window and no sound.

use std::ffi::c_void;
use std::ptr;

use crate::{Error, Result};

/// `AudioObjectPropertyAddress`.
#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

const SYSTEM: u32 = 1;
const GLOBAL: u32 = u32::from_be_bytes(*b"glob");
const DEFAULT_INPUT: u32 = u32::from_be_bytes(*b"dIn ");
const RUNNING_SOMEWHERE: u32 = u32::from_be_bytes(*b"gone");

fn number(object: u32, selector: u32) -> Result<u32> {
    let address = Address { selector, scope: GLOBAL, element: 0 };
    let (mut value, mut size) = (0u32, size_of::<u32>() as u32);
    // SAFETY: the address, the size and the value outlive the call, and the size is the value's own.
    let status = unsafe {
        AudioObjectGetPropertyData(object, &address, 0, ptr::null(), &mut size, (&raw mut value).cast())
    };
    if status == 0 { Ok(value) } else { Err(Error::Failed(format!("macOS did not say whether a microphone is in use ({status})."))) }
}

/// Whether any program, Mercury among them, is taking sound from the default microphone.
pub fn microphone_in_use() -> Result<bool> {
    match number(SYSTEM, DEFAULT_INPUT)? {
        // A Mac with no microphone.
        0 => Ok(false),
        device => Ok(number(device, RUNNING_SOMEWHERE)? != 0),
    }
}
