//! Shortcuts that work in every app.

use std::sync::Mutex;

use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::shell::Desk;
use crate::windows;

static REFUSED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The shortcuts of the last change that another app already uses.
pub fn refused() -> Vec<String> {
    REFUSED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
}

type Act = fn(&AppHandle) -> tauri::Result<()>;

/// The interface writes `Meta` for the Command key.
fn parse(keys: &str) -> Option<Shortcut> {
    keys.split('+').map(|key| if key == "Meta" { "Super" } else { key }).collect::<Vec<_>>().join("+").parse().ok()
}

pub fn apply(app: &AppHandle, desk: &Desk) -> Vec<String> {
    let global = app.global_shortcut();
    crate::report("shortcuts", global.unregister_all());
    let notch = desk.notch_key.as_ref().filter(|_| desk.notch);
    let mut refused = vec![];
    let wanted: [(_, Act); 2] = [(notch, windows::toggle_notch), (desk.ask_key.as_ref(), windows::toggle_ask)];
    for (keys, act) in wanted {
        let Some(keys) = keys else { continue };
        let taken = parse(keys).is_none_or(|shortcut| {
            global
                .on_shortcut(shortcut, move |app, _, event| {
                    if event.state == ShortcutState::Pressed {
                        let handle = app.clone();
                        let _ = app.run_on_main_thread(move || crate::report("shortcut", act(&handle)));
                    }
                })
                .is_err()
        });
        if taken {
            refused.push(keys.clone());
        }
    }
    *REFUSED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = refused.clone();
    refused
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri_plugin_global_shortcut::{Code, Modifiers};

    #[test]
    fn shortcuts_are_read_the_way_the_interface_writes_them() {
        assert_eq!(parse("Alt+Space"), Some(Shortcut::new(Some(Modifiers::ALT), Code::Space)));
        assert_eq!(
            parse("Meta+Shift+Space"),
            Some(Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Space))
        );
        assert_eq!(parse("Control+Alt+K"), Some(Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyK)));
        assert_eq!(parse("Alt+7"), Some(Shortcut::new(Some(Modifiers::ALT), Code::Digit7)));
        assert_eq!(parse(""), None);
        assert_eq!(parse("Alt+"), None);
    }
}
