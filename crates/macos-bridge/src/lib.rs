//! The only crate allowed to call macOS frameworks. Every function reports `Unsupported` elsewhere.
//!
//! Functions that show a system prompt block until the person answers. Call them off the main thread.
//! Functions that touch windows or screens need the main thread and say so with `Error::MainThread`.

use serde::{Deserialize, Serialize};

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::*;

#[cfg(not(target_os = "macos"))]
mod elsewhere;
#[cfg(not(target_os = "macos"))]
pub use elsewhere::*;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("This needs Mercury for Mac.")]
    Unsupported,
    #[error("This has to run on the main thread.")]
    MainThread,
    #[error("{0}")]
    Failed(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Permission {
    Microphone,
    ScreenRecording,
    Accessibility,
    FullDiskAccess,
    Notifications,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    Granted,
    /// Not granted. macOS may still ask, or does not say whether it already did.
    Missing,
    /// The person said no. Only System Settings can change it.
    Denied,
}

/// Points, with the origin at the top left of the main display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    pub id: u32,
    pub name: String,
    pub frame: Rect,
    /// Height of the menu bar on this display, or zero while it hides itself.
    pub menu_bar: f64,
    /// The camera housing, on displays that have one.
    pub notch: Option<Rect>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct App {
    pub name: String,
    pub bundle: String,
    pub pid: i32,
}

/// Signs that the person is showing their screen, or has one app filling it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Presenting {
    /// The main display is mirrored, as on a projector or a shared television.
    pub mirrored: bool,
    /// The app in front fills the screen.
    pub full_screen: bool,
}

/// Where a floating window sits among other apps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// Above ordinary windows.
    Floating,
    /// Above the menu bar too.
    MenuBar,
}

/// A voice installed on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemVoice {
    pub id: String,
    pub name: String,
    pub language: String,
}

/// What a running [`Recognizing`] delivers, on a background thread. Messages are numbered from zero.
#[derive(Clone, Debug, PartialEq)]
pub enum Spoken {
    /// `sure` is how confident the recogniser is, from 0 to 1. Zero means it did not say.
    Words { utterance: u32, text: String, last: bool, sure: f32 },
    Level(f32),
    Failed { utterance: u32, why: String },
    /// The microphone changed and nothing more will be heard. Starting again opens the new one.
    Lost,
}

/// What a running [`SystemAudio`] capture delivers, on a background thread.
#[derive(Debug)]
pub enum Sound<'a> {
    /// Mono samples between -1 and 1 at the requested rate.
    Samples(&'a [f32]),
    /// macOS ended the capture, for example because the person withdrew permission.
    Stopped(String),
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;
    use raw_window_handle::{HandleError, HasWindowHandle, WindowHandle};

    struct NoWindow;
    impl HasWindowHandle for NoWindow {
        fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
            Err(HandleError::NotSupported)
        }
    }

    #[test]
    fn every_function_says_unsupported_away_from_a_mac() {
        use Permission::*;
        for permission in [Microphone, ScreenRecording, Accessibility, FullDiskAccess, Notifications] {
            assert_eq!(access(permission), Err(Error::Unsupported));
            assert_eq!(request(permission), Err(Error::Unsupported));
            assert_eq!(open_settings(permission), Err(Error::Unsupported));
        }
        assert_eq!(displays(), Err(Error::Unsupported));
        assert_eq!(frontmost(), Err(Error::Unsupported));
        assert_eq!(confirm("test"), Err(Error::Unsupported));
        assert_eq!(on_battery(), Err(Error::Unsupported));
        assert_eq!(microphone_in_use(), Err(Error::Unsupported));
        assert_eq!(stay_at_work("test"), Err(Error::Unsupported));
        assert_eq!(set_dock_icon(&[]), Err(Error::Unsupported));
        assert_eq!(haptic(), Err(Error::Unsupported));
        assert_eq!(presenting(), Err(Error::Unsupported));
        assert_eq!(reduce_transparency(), Err(Error::Unsupported));
        assert_eq!(float(&NoWindow, Layer::MenuBar), Err(Error::Unsupported));
        assert_eq!(show(&NoWindow, true), Err(Error::Unsupported));
        assert_eq!(notify("id", "title", "body"), Err(Error::Unsupported));
        assert_eq!(withdraw("id"), Err(Error::Unsupported));
        assert_eq!(on_notice(|_| {}), Err(Error::Unsupported));
        assert_eq!(on_quit(|| true), Err(Error::Unsupported));
        assert_eq!(Awake::hold("test").err(), Some(Error::Unsupported));
        assert_eq!(SystemAudio::start(16_000, |_| {}).err(), Some(Error::Unsupported));
        assert_eq!(speech_allow(), Err(Error::Unsupported));
        assert_eq!(speech_ready("en-US"), Err(Error::Unsupported));
        assert_eq!(Recognizing::start("en-US", |_| {}).err(), Some(Error::Unsupported));
        assert_eq!(Synthesizer::new().err(), Some(Error::Unsupported));
        assert_eq!(voices(), Err(Error::Unsupported));
    }
}

/// These run on a Mac, including the hosted one in CI. They ask for nothing and show nothing.
#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn permission_states_are_read_without_asking() {
        use Permission::*;
        for permission in [Microphone, ScreenRecording, Accessibility, FullDiskAccess] {
            access(permission).unwrap_or_else(|error| panic!("{permission:?}: {error}"));
        }
        // The notification centre belongs to an app bundle. A test binary has none and must not abort.
        assert!(matches!(access(Notifications), Err(Error::Failed(_))));
        assert!(matches!(notify("id", "title", "body"), Err(Error::Failed(_))));
    }

    #[test]
    fn an_assertion_is_visible_to_the_system_until_it_is_dropped() {
        let reason = format!("mercury-test-{}", std::process::id());
        let listed = || {
            let out = std::process::Command::new("pmset").args(["-g", "assertions"]).output().unwrap();
            String::from_utf8_lossy(&out.stdout).contains(&reason)
        };
        let awake = Awake::hold(&reason).unwrap();
        assert!(listed());
        drop(awake);
        assert!(!listed());
    }

    #[test]
    fn a_process_can_say_that_it_stays_at_work() {
        stay_at_work("mercury-test").unwrap();
    }

    #[test]
    fn whether_a_microphone_is_in_use_is_read_without_asking() {
        microphone_in_use().unwrap();
    }

    #[test]
    fn power_source_is_known() {
        on_battery().unwrap();
    }

    /// Anything newer than the oldest macOS Mercury runs on ends the app at its first screen.
    #[test]
    fn screens_are_named_the_way_macos_14_can() {
        let source = include_str!("mac/windows.rs");
        assert!(!source.contains(concat!(".CGDirectDisplayID", "()")));
    }

    /// Speech recognition ends a program that does not say why it wants it, so a test is refused first.
    #[test]
    fn speech_recognition_needs_the_app_and_its_reason() {
        for refused in [speech_allow(), speech_ready("en-US"), Recognizing::start("en-US", |_| {}).map(drop)] {
            assert!(matches!(refused, Err(Error::Failed(_))), "{refused:?}");
        }
    }

    /// Runs the calls behind reading aloud on a real Mac, without making a sound.
    #[test]
    fn the_voices_of_this_mac_are_listed_and_a_new_voice_is_silent() {
        assert!(voices().unwrap().iter().all(|voice| !voice.id.is_empty() && !voice.name.is_empty()));
        let mouth = Synthesizer::new().unwrap();
        assert!(!mouth.speaking());
        mouth.stop();
    }

    #[test]
    fn the_desktop_is_only_touched_from_the_main_thread() {
        assert_eq!(haptic(), Err(Error::MainThread));
        assert_eq!(presenting(), Err(Error::MainThread));
        assert_eq!(set_dock_icon(&[]), Err(Error::MainThread));
        reduce_transparency().unwrap();
    }

    #[test]
    fn screens_need_the_main_thread() {
        assert_eq!(displays(), Err(Error::MainThread));
    }
}
