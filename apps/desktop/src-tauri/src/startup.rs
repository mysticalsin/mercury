//! From process start to an open vault: every way it can fail ends in words with a next step.
//!
//! This runs beside the main thread, which stays free to draw the dialogs: a cloud folder, a drive or a lock
//! can hold up the opening for any length of time.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use local_brain_server::crew::launch::{default_vault, standard_vault};
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult};
use workspace_core::state;

use crate::browser;
use crate::instance::Apart;
use crate::server::{self, Home, Running};

/// How long an opening may take before the person is told and asked.
const PATIENCE: Duration = Duration::from_secs(30);

const RETRY: &str = "Try again";
const CHOOSE: &str = "Choose another folder";
const STANDARD: &str = "Use the standard folder";
const START_EMPTY: &str = "Start a new empty folder";
const QUIT: &str = "Quit Mercury";

/// The server with the right notes folder behind it. Blocks, so never on the main thread.
pub fn open(app: &AppHandle) -> Result<(Home, Running), String> {
    // The models the app carries, beside the interface. A build without them has only the note there.
    if let Ok(models) = app.path().resolve("models", BaseDirectory::Resource) {
        local_brain_server::use_bundled_models(models);
    }
    state::writable().map_err(|error| {
        format!(
            "Mercury can’t write to its settings folder {}: {error}\n\nCheck its permissions and that the disk is not \
             full, then open Mercury again.",
            state::base_dir().display()
        )
    })?;
    if let Some(server) = server::development()? {
        return Ok(server);
    }
    let ui = app.path().resolve("ui", BaseDirectory::Resource).map_err(|error| error.to_string())?;
    let ports = server::ports(app.try_state::<Apart>().is_some());
    let (vault, chosen) = settle(app)?;
    let (folder, shown) = (vault.clone(), vault.display().to_string());
    let pages = browser::pages(app);
    let opened = patiently(PATIENCE, move || server::serve(ui, folder, ports, Some(pages)), || {
        let text = format!(
            "Still opening {shown}.\n\nmacOS may be asking whether Mercury may use the keys it saved, as it does after an \
             update: choose Always Allow there.\n\nA cloud folder or a drive that is slow to answer can also hold this \
             up, and so can another copy of Mercury that is busy with it."
        );
        app.dialog()
            .message(text)
            .title("Mercury is still starting")
            .buttons(MessageDialogButtons::OkCancelCustom("Keep waiting".into(), QUIT.into()))
            .blocking_show()
    });
    let Some(opened) = opened else { std::process::exit(0) };
    let opened = opened?;
    if chosen && let Err(error) = state::remember_vault(&vault) {
        tracing::warn!("the choice of folder was not saved: {error}");
    }
    Ok(opened)
}

/// The notes folder to open, and whether the person picked it just now.
fn settle(app: &AppHandle) -> Result<(PathBuf, bool), String> {
    let named = ["MERCURY_VAULT", "RAIN_LOCAL_BRAIN_VAULT"].iter().any(|name| std::env::var_os(name).is_some());
    let mut vault = default_vault();
    let mut remembered = !named && state::chosen_vault().is_some();
    let mut chosen = false;
    loop {
        state::keep_apart(&vault)?;
        if !missing(&vault, remembered) {
            if let Some(other) = state::twin_of(&vault) {
                which_is_the_copy(app, &vault, &other)?;
            }
            return Ok((vault, chosen));
        }
        let standard = standard_vault();
        // A test copy has no business with the standard folder.
        let third = if vault == standard {
            Some(START_EMPTY)
        } else {
            state::keep_apart(&standard).is_ok().then_some(STANDARD)
        };
        match ask(app, &vault, third).as_str() {
            CHOOSE => match app.dialog().file().set_title(CHOOSE).set_can_create_directories(true).blocking_pick_folder() {
                Some(folder) => {
                    let folder = folder.into_path().map_err(|error| error.to_string())?;
                    match state::keep_apart(&folder) {
                        Ok(()) => (vault, remembered, chosen) = (folder, true, true),
                        Err(why) => {
                            app.dialog().message(why).title("Choose another folder").blocking_show();
                        }
                    }
                }
                None => {
                    let back = app
                        .dialog()
                        .message("Nothing was changed.")
                        .title("No folder was chosen")
                        .buttons(MessageDialogButtons::OkCancelCustom("Back".into(), QUIT.into()))
                        .blocking_show();
                    if !back {
                        std::process::exit(0);
                    }
                }
            },
            STANDARD => (vault, remembered, chosen) = (standard, false, true),
            // Asked for by name, so this one is made. If the drive is away, this fails and says so.
            START_EMPTY => {
                std::fs::create_dir_all(&vault)
                    .map_err(|error| format!("Mercury can’t make the folder {}: {error}", vault.display()))?;
                chosen = true;
            }
            _ => {}
        }
    }
}

/// Two folders carry one identity. Only the person knows which of them is the copy.
fn which_is_the_copy(app: &AppHandle, vault: &Path, other: &Path) -> Result<(), String> {
    const FIRST: &str = "The first is the copy";
    const SECOND: &str = "The second is the copy";
    let text = format!(
        "One of these folders is a copy of the other:\n\nFirst: {}\nSecond: {}\n\nThe copy gets an identity of its \
         own. The other keeps your Brain, sign-ins and locks.",
        vault.display(),
        other.display()
    );
    let pressed = app
        .dialog()
        .message(text)
        .title("Which folder is the copy?")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::YesNoCancelCustom(FIRST.into(), SECOND.into(), QUIT.into()))
        .blocking_show_with_result();
    let first = match pressed {
        MessageDialogResult::Custom(label) if label == FIRST => true,
        MessageDialogResult::Custom(label) if label == SECOND => false,
        _ => std::process::exit(0),
    };
    state::settle_twin(vault, first).map_err(|error| format!("The identity of the copy could not be changed: {error}"))
}

/// Which button was pressed.
fn ask(app: &AppHandle, vault: &Path, third: Option<&str>) -> String {
    let buttons = match third {
        Some(third) => MessageDialogButtons::YesNoCancelCustom(RETRY.into(), CHOOSE.into(), third.into()),
        None => MessageDialogButtons::OkCancelCustom(RETRY.into(), CHOOSE.into()),
    };
    let text = format!(
        "Your notes folder is not there:\n{}\n\nIf it is on a drive or in a cloud service, connect or sign in, then \
         choose {RETRY}. Nothing is created until you choose.",
        vault.display()
    );
    let pressed = app
        .dialog()
        .message(text)
        .title("Mercury can’t find your folder")
        .kind(MessageDialogKind::Warning)
        .buttons(buttons)
        .blocking_show_with_result();
    match pressed {
        MessageDialogResult::Custom(label) => label,
        _ => RETRY.into(),
    }
}

/// A folder that was there before and is not now. It is never made again without asking.
fn missing(vault: &Path, remembered: bool) -> bool {
    !vault.is_dir() && (remembered || state::dir_for(vault).join("vault.txt").exists())
}

/// Runs `work` and asks `keep_waiting` each time it has taken another `wait`. `None` once given up.
fn patiently<T: Send + 'static>(
    wait: Duration,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
    mut keep_waiting: impl FnMut() -> bool,
) -> Option<Result<T, String>> {
    let (done, outcome) = channel();
    std::thread::spawn(move || {
        let _ = done.send(work());
    });
    loop {
        match outcome.recv_timeout(wait) {
            Ok(outcome) => return Some(outcome),
            Err(RecvTimeoutError::Timeout) if keep_waiting() => {}
            Err(RecvTimeoutError::Timeout) => return None,
            Err(RecvTimeoutError::Disconnected) => {
                return Some(Err("Mercury stopped unexpectedly while opening your folder. Open it again. If it happens \
                                 again, start it from Terminal to see why: \
                                 /Applications/Mercury.app/Contents/MacOS/mercury-desktop"
                    .into()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remembered_folder_that_is_gone_is_missing_and_a_new_named_one_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("unplugged/notes");
        assert!(missing(&gone, true));
        assert!(!missing(&gone, false), "a folder named for the first time is made");
        assert!(!missing(dir.path(), true));
        // A folder Mercury has opened before is never made again in silence, however it was named.
        let used = dir.path().join("used");
        workspace_core::WorkspaceVault::open_or_init(&used, "Test").unwrap();
        std::fs::remove_dir_all(&used).unwrap();
        assert!(missing(&used, false));
    }

    #[test]
    fn a_start_that_hangs_asks_and_can_be_given_up() {
        let (release, held) = std::sync::mpsc::channel::<()>();
        let mut asked = 0;
        let outcome = patiently(
            Duration::from_millis(20),
            move || held.recv_timeout(Duration::from_secs(5)).map_err(|error| error.to_string()),
            || {
                asked += 1;
                asked < 2
            },
        );
        assert!(outcome.is_none(), "given up");
        assert_eq!(asked, 2);
        drop(release);
        assert_eq!(patiently(Duration::from_secs(5), || Ok(7), || false), Some(Ok(7)));
        let crashed = patiently::<()>(Duration::from_secs(5), || panic!("boom"), || true);
        assert!(crashed.unwrap().is_err(), "a crash while opening is told, not waited for");
    }
}
