//! What the shell knows: the settings the interface sent, and the few that belong to this computer.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};

use macos_bridge::{Awake, Permission, Rect};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, EventTarget, Manager};

use crate::server::Home;

pub const MAIN: &str = "main";
pub const DOCK: &str = "dock";
pub const NOTCH: &str = "notch";
pub const ASK: &str = "ask";
pub const OVERLAYS: [&str; 3] = [DOCK, NOTCH, ASK];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edge {
    Left,
    Right,
}

/// Something the menu bar can list. Choosing it sends the id back to the interface.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub title: String,
}

/// Settings and facts the interface owns. It sends all of them whenever one changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Desk {
    /// The screen edge of the dock window, or nothing to hide it.
    pub dock: Option<Edge>,
    pub notch: bool,
    /// Shortcuts that work in every app, written like `Alt+Space`.
    pub notch_key: Option<String>,
    pub ask_key: Option<String>,
    pub record_key: Option<String>,
    pub capture_key: Option<String>,
    pub ask_before_quitting: bool,
    /// The number on the app icon and in the menu bar. Zero shows none.
    pub badge: u32,
    pub waiting: Vec<Item>,
    pub working: Vec<Item>,
    /// Notifications are paused.
    pub paused: bool,
    /// The notch is turned on, wherever it is drawn. `notch` says that it floats above other apps.
    pub notch_shown: bool,
    /// The system material behind the workspace.
    pub glass: bool,
    /// Which of the six icons the Dock and the menu bar show.
    pub icon: String,
    /// The display of the dock: empty for the one with the workspace, or a display's name.
    pub dock_display: String,
    /// The display of the notch: empty for the one with the camera, `window`, or a display's name.
    pub notch_display: String,
    /// A capsule on every other display too.
    pub notch_every: bool,
    /// Ask "Record this?" when a microphone comes into use.
    pub notice_calls: bool,
}

impl Default for Desk {
    fn default() -> Self {
        Self {
            dock: None,
            notch: false,
            notch_key: None,
            ask_key: None,
            record_key: None,
            capture_key: None,
            ask_before_quitting: true,
            badge: 0,
            waiting: vec![],
            working: vec![],
            paused: false,
            notch_shown: false,
            glass: false,
            icon: String::new(),
            dock_display: String::new(),
            notch_display: String::new(),
            notch_every: false,
            notice_calls: false,
        }
    }
}

/// When to keep the computer awake while agents work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeepAwake {
    #[default]
    Off,
    PluggedIn,
    Battery,
    Always,
}

impl KeepAwake {
    /// A meeting being recorded keeps the computer awake whatever the setting says.
    pub fn holds(self, recording: bool, working: bool, battery: bool) -> bool {
        recording || self.applies(working, battery)
    }

    pub fn applies(self, working: bool, battery: bool) -> bool {
        working
            && match self {
                Self::Off => false,
                Self::PluggedIn => !battery,
                Self::Battery => battery,
                Self::Always => true,
            }
    }
}

/// Settings of this computer, kept beside the app's other files and never synced.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Device {
    pub keep_awake: KeepAwake,
    pub window: Option<Rect>,
    pub maximized: bool,
    /// The person has been told that closing the window keeps Mercury running.
    pub closed_before: bool,
    pub asked_for_screen: bool,
    /// Every window of Mercury asks to be left out of screen sharing and recordings. Off by default.
    pub hide_from_sharing: bool,
}

impl Device {
    /// macOS asks about the screen only once. From then on nothing but System Settings changes the answer.
    pub fn can_ask(&mut self, kind: Permission) -> bool {
        kind != Permission::ScreenRecording || !std::mem::replace(&mut self.asked_for_screen, true)
    }
}

/// Messages from the shell to one window.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Signal {
    /// Open an item that was chosen in the menu bar or on a banner.
    Show { id: String },
    Go { route: String },
    /// Pause notifications: `hour`, `tomorrow`, `always` or `off`.
    Pause { until: &'static str },
    /// The window was closed for the first time and Mercury keeps running.
    Closed,
    /// Room the window buttons need at the left of the top bar.
    Inset { left: u32 },
    Downloaded { path: String, done: bool },
    /// Talking was chosen in a menu.
    Talk,
    /// A recording started, paused, went on by a second or ended.
    Recording { on: bool, paused: bool, seconds: u64 },
    /// The notch shortcut was pressed.
    Toggle,
    /// Show the sample card.
    Test,
    /// The pointer entered or left the part of a floating window that shows something.
    Pointer { inside: bool, x: f64, y: f64 },
    /// The quick-ask window opened and has the keyboard. `key` when the talk key opened it.
    Asked { key: bool },
    /// Quick capture was asked for, with words to put in it. Nothing is saved until the person says so.
    Capture { text: String },
    /// The person looks at Mercury, or no longer does.
    Front { front: bool },
    /// Displays were added, removed or changed.
    Displays,
    /// A `mercury://` address: `chat`, `page` or `card`.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Link { kind: &'static str, id: String },
    /// The person answered the quit question with "do not ask again".
    StopAsking,
    /// Show Notch was chosen in the menu.
    Notch { on: bool },
    /// The Help menu: `new` or `guide`.
    Help { page: &'static str },
    /// The system material is behind the window, or is not.
    Glass { on: bool },
    /// The screen is mirrored, or the app in front fills it.
    #[serde(rename_all = "camelCase")]
    Presenting { mirrored: bool, full_screen: bool },
}

pub struct Shell {
    pub home: Home,
    path: PathBuf,
    device: Mutex<Device>,
    saved: Mutex<Device>,
    desk: Mutex<Desk>,
    awake: Mutex<Option<Awake>>,
    /// A meeting is being recorded, as of the last look.
    pub recording: AtomicBool,
    surfaces: Mutex<HashMap<String, Surface>>,
    /// The workspace, a dock chat or quick ask has the keyboard.
    pub front: AtomicBool,
    /// How often quick ask was opened.
    pub asked: AtomicU32,
    /// Quick ask shows a file picker, so losing the keyboard must not close it.
    pub keep_ask: AtomicBool,
    presenting: Mutex<macos_bridge::Presenting>,
}

/// The parts of a floating window that take clicks. Everything else lets them through.
#[derive(Debug, Default)]
pub struct Surface {
    /// Where Mercury put the window.
    pub frame: Rect,
    pub parts: Vec<Rect>,
    /// Where the pointer was last, while it was over one of the parts.
    pub pointer: Option<(f64, f64)>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Shell {
    pub fn new(home: Home, path: PathBuf) -> Self {
        let read = std::fs::read(&path).ok().map(|text| serde_json::from_slice::<Device>(&text));
        let device = match read {
            Some(Ok(device)) => device,
            // Kept for whoever wants to see it, as the next change writes a new file.
            Some(Err(error)) => {
                tracing::warn!("device settings are damaged, so the usual ones apply: {error}");
                let _ = std::fs::rename(&path, path.with_extension("damaged"));
                Device::default()
            }
            None => Device::default(),
        };
        Self {
            home,
            path,
            saved: Mutex::new(device.clone()),
            device: Mutex::new(device),
            desk: Mutex::default(),
            awake: Mutex::default(),
            recording: AtomicBool::new(false),
            surfaces: Mutex::default(),
            front: AtomicBool::new(false),
            asked: AtomicU32::new(0),
            keep_ask: AtomicBool::new(false),
            presenting: Mutex::default(),
        }
    }

    pub fn device(&self) -> MutexGuard<'_, Device> {
        lock(&self.device)
    }

    pub fn desk(&self) -> MutexGuard<'_, Desk> {
        lock(&self.desk)
    }

    pub fn presenting(&self) -> MutexGuard<'_, macos_bridge::Presenting> {
        lock(&self.presenting)
    }

    pub fn surfaces(&self) -> MutexGuard<'_, HashMap<String, Surface>> {
        lock(&self.surfaces)
    }

    /// Writes the device settings when they changed.
    pub fn save(&self) {
        let device = self.device().clone();
        let mut saved = lock(&self.saved);
        if *saved == device {
            return;
        }
        let written = self.path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| {
            let draft = self.path.with_extension("tmp");
            std::fs::write(&draft, serde_json::to_vec_pretty(&device).unwrap_or_default())?;
            std::fs::rename(&draft, &self.path)
        });
        match written {
            Ok(()) => *saved = device,
            Err(error) => tracing::warn!("device settings were not saved: {error}"),
        }
    }

    /// Holds the computer awake while a meeting is recorded, and while the setting asks for it.
    /// Returns whether it is held.
    pub fn settle_power(&self) -> bool {
        let working = !self.desk().working.is_empty();
        let battery = macos_bridge::on_battery().unwrap_or(false);
        let recording = self.recording.load(Ordering::Relaxed);
        let wanted = self.device().keep_awake.holds(recording, working, battery);
        let mut awake = lock(&self.awake);
        if !wanted {
            *awake = None;
        } else if awake.is_none() {
            *awake = Awake::hold(if recording { "Mercury is recording a meeting" } else { "Mercury agents are working" })
                .inspect_err(|error| tracing::warn!("the computer may sleep: {error}"))
                .ok();
        }
        awake.is_some()
    }
}

pub fn shell(app: &AppHandle) -> tauri::State<'_, Shell> {
    app.state::<Shell>()
}

pub fn signal(app: &AppHandle, window: &str, signal: Signal) {
    if let Err(error) = app.emit_to(EventTarget::webview_window(window), "mercury", signal) {
        tracing::warn!("{window} was not told: {error}");
    }
}

/// Runs `f` on the main thread and waits for its result.
pub fn on_main<T: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce(&AppHandle) -> T + Send + 'static,
) -> Result<T, String> {
    let (send, answer) = std::sync::mpsc::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let _ = send.send(f(&handle));
    })
    .map_err(|error| error.to_string())?;
    answer.recv().map_err(|_| "Mercury is quitting.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_keeps_the_computer_awake_whatever_the_setting_says() {
        assert!(KeepAwake::Off.holds(true, false, true));
        assert!(!KeepAwake::Off.holds(false, true, false));
        assert!(KeepAwake::Always.holds(false, true, false));
    }

    #[test]
    fn hiding_from_screen_sharing_is_off_until_chosen_and_survives_a_restart() {
        let folder = std::env::temp_dir().join(format!("mercury-hide-{}", std::process::id()));
        let path = folder.join("device.json");
        let home = || Home::new("http://127.0.0.1:47200/".parse().unwrap(), "secret".into());
        let first = Shell::new(home(), path.clone());
        assert!(!first.device().hide_from_sharing);
        first.device().hide_from_sharing = true;
        first.save();
        assert!(Shell::new(home(), path).device().hide_from_sharing);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn every_window_of_mercury_is_built_with_the_setting() {
        for source in [include_str!("windows.rs"), include_str!("browser.rs")] {
            let built = source.matches("WebviewWindowBuilder::new(").count();
            assert!(built > 0);
            assert_eq!(source.matches(".content_protected(").count(), built);
        }
    }

    #[test]
    fn the_computer_stays_awake_only_while_agents_work() {
        use KeepAwake::*;
        for (setting, plugged, battery) in
            [(Off, false, false), (PluggedIn, true, false), (Battery, false, true), (Always, true, true)]
        {
            assert_eq!(setting.applies(true, false), plugged, "{setting:?} on power");
            assert_eq!(setting.applies(true, true), battery, "{setting:?} on battery");
            assert!(!setting.applies(false, false), "{setting:?} at rest");
        }
    }

    #[test]
    fn damaged_device_settings_are_kept_beside_the_new_ones() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("device.json");
        std::fs::write(&path, "{ half").unwrap();
        Shell::new(Home::new("http://127.0.0.1:1/".parse().unwrap(), String::new()), path.clone());
        assert_eq!(std::fs::read_to_string(path.with_extension("damaged")).unwrap(), "{ half");
    }

    #[test]
    fn device_settings_survive_a_restart_and_a_damaged_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("deeper/device.json");
        let home = || Home::new("http://127.0.0.1:1/".parse().unwrap(), String::new());
        let shell = Shell::new(home(), path.clone());
        shell.device().keep_awake = KeepAwake::Always;
        shell.device().window = Some(Rect { x: 10.0, y: 20.0, width: 900.0, height: 700.0 });
        shell.save();
        assert_eq!(*Shell::new(home(), path.clone()).device(), *shell.device());
        std::fs::write(&path, "{").unwrap();
        assert_eq!(*Shell::new(home(), path).device(), Device::default());
    }

    #[test]
    fn asking_for_the_screen_again_leads_to_system_settings() {
        let mut device = Device::default();
        assert!(device.can_ask(Permission::ScreenRecording));
        let mut later: Device = serde_json::from_slice(&serde_json::to_vec(&device).unwrap()).unwrap();
        assert!(!later.can_ask(Permission::ScreenRecording));
        assert!(later.can_ask(Permission::Microphone) && later.can_ask(Permission::Microphone));
    }

    #[test]
    fn quitting_asks_until_the_interface_says_otherwise() {
        assert!(Desk::default().ask_before_quitting);
    }

    /// The interface sends every field of the desk. A field added to `Desk` has to be sent there too,
    /// or `sync` refuses the desk for a missing field, as the desktop tests found.
    #[test]
    fn the_interface_sends_every_field_of_the_desk() {
        let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../src/shell/native-windows.js")).unwrap();
        let start = source.find("if(!p)return {").expect("the desk sent before the workspace loads") + "if(!p)return ".len();
        let end = start + source[start..].find('}').unwrap();
        let mut sent: Vec<String> = source[start..end]
            .split(',')
            .filter_map(|pair| pair.split(':').next())
            .map(|key| key.trim().trim_start_matches('{').trim().to_string())
            .filter(|key| !key.is_empty())
            .collect();
        let desk = serde_json::to_value(Desk::default()).unwrap();
        let mut known: Vec<String> = desk.as_object().unwrap().keys().cloned().collect();
        sent.sort();
        known.sort();
        assert_eq!(sent, known, "the desk in native-windows.js and the Desk the sync command reads differ");
        // And the desk reads back as the one the interface meant.
        assert_eq!(serde_json::from_value::<Desk>(desk).unwrap(), Desk::default());
    }
}
