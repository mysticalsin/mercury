mod access;
mod activity;
mod audio;
mod desktop;
mod notices;
mod power;
mod quit;
mod speech;
mod vision;
mod windows;

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use objc2_foundation::NSError;

use crate::{Error, Result};

pub use access::{access, can_confirm, confirm, open_settings, request};
pub use activity::microphone_in_use;
pub use audio::{Microphone, SystemAudio};
pub use desktop::{haptic, presenting, reduce_transparency, set_dock_icon};
pub use notices::{notify, on_notice, withdraw};
pub use power::{Awake, on_battery, stay_at_work};
pub use quit::on_quit;
pub use speech::{Recognizing, Synthesizer, speech_allow, speech_languages, speech_ready, voices};
pub use vision::{read_pages, read_words};
pub use windows::{displays, float, frontmost, show};

/// Long enough for a person to read a system prompt.
const PATIENCE: Duration = Duration::from_secs(120);
/// For answers that need no person.
const PROMPT: Duration = Duration::from_secs(10);

fn wait<T>(answer: Receiver<T>, patience: Duration) -> Result<T> {
    answer.recv_timeout(patience).map_err(|error| match error {
        RecvTimeoutError::Timeout => Error::Failed("macOS did not answer in time.".into()),
        RecvTimeoutError::Disconnected => Error::Failed("macOS dropped the request.".into()),
    })
}

/// The message of an optional error passed to a completion handler.
///
/// # Safety
/// `error` is null or points to a live `NSError`.
unsafe fn message(error: *mut NSError) -> Option<String> {
    // SAFETY: promised by the caller.
    unsafe { error.as_ref() }.map(|error| error.localizedDescription().to_string())
}
