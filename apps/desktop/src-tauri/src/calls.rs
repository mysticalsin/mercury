//! Noticing a call, off until the person turns it on. All that is looked at is whether a
//! microphone is in use, and all that happens is the question "Record this?".

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager};

use crate::{notices, recording, server, shell, talk};

pub const NOTICE: &str = "record-this";

/// Asks once each time a microphone comes into use. `ours` says that Mercury has it, or that the
/// person is in Mercury and can press Record there.
fn asks(was: &mut bool, in_use: bool, ours: bool) -> bool {
    let new = in_use && !*was;
    *was = in_use;
    new && !ours
}

pub fn watch(app: &AppHandle) {
    static IN_USE: AtomicBool = AtomicBool::new(false);
    let shell = shell(app);
    let (wanted, quiet) = {
        let desk = shell.desk();
        (desk.notice_calls, desk.paused)
    };
    let in_use = wanted && macos_bridge::microphone_in_use().unwrap_or(false);
    // Nothing more is asked while no microphone is in use.
    let ours = in_use
        && (app.try_state::<server::Running>().is_some_and(|server| server.recording())
            || talk::talking()
            || app.webview_windows().values().any(|window| window.is_focused().unwrap_or(false)));
    let mut was = IN_USE.load(Ordering::Relaxed);
    let ended = was && !in_use;
    if asks(&mut was, in_use, ours) && !quiet {
        crate::report("call", notices::show(NOTICE, "Record this?", "A microphone is in use. Nothing is recorded until you say yes."));
    } else if ended {
        let _ = notices::withdraw(NOTICE);
    }
    IN_USE.store(was, Ordering::Relaxed);
}

/// The person chose the notice. The consent question comes first, as with every recording.
pub fn chosen(app: &AppHandle) {
    recording::offer(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_asks_once_when_a_microphone_comes_into_use_and_never_for_its_own() {
        let mut was = false;
        let seen: Vec<bool> = [false, true, true, false, true].into_iter().map(|on| asks(&mut was, on, false)).collect();
        assert_eq!(seen, [false, true, false, false, true]);
        let mut was = false;
        assert!(!asks(&mut was, true, true));
        // Its own use ending in another program's is not a new call.
        assert!(!asks(&mut was, true, false));
    }
}
