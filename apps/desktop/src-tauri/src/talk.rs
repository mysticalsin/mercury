//! This Mac's microphone and voices, for the spoken conversation of the server inside the app.

use std::sync::atomic::{AtomicBool, Ordering};

use local_brain_server::crew::talk::{Device, Ears, Heard, Mouth, VoiceName};
use macos_bridge::{Error, Recognizing, Spoken, Synthesizer};
use tauri::AppHandle;

use crate::windows;

/// While a conversation goes on, the notch shows it, whether or not the notch is switched on.
static TALKING: AtomicBool = AtomicBool::new(false);

pub fn talking() -> bool {
    TALKING.load(Ordering::Relaxed)
}

pub struct Mac(pub AppHandle);

fn text(error: Error) -> String {
    error.to_string()
}

struct Listening(Recognizing);

impl Ears for Listening {
    fn finish(&mut self) {
        self.0.finish();
    }
}

struct Voice(Synthesizer);

impl Mouth for Voice {
    fn say(&mut self, text: &str, voice: &str, speed: u32) {
        self.0.say(text, voice, speed);
    }

    fn speaking(&mut self) -> bool {
        self.0.speaking()
    }

    fn pause(&mut self) {
        self.0.pause();
    }

    fn resume(&mut self) {
        self.0.resume();
    }

    fn stop(&mut self) {
        self.0.stop();
    }
}

impl Device for Mac {
    fn languages(&self) -> Vec<String> {
        macos_bridge::speech_languages().unwrap_or_default()
    }

    fn voices(&self) -> Vec<VoiceName> {
        let voices = macos_bridge::voices().unwrap_or_default();
        voices.into_iter().map(|v| VoiceName { id: v.id, name: v.name, language: v.language }).collect()
    }

    fn ready(&self, language: &str) -> Result<(), String> {
        macos_bridge::speech_ready(language).map_err(text)
    }

    fn listen(&self, language: &str, heard: Box<dyn Fn(Heard) + Send + Sync>) -> Result<Box<dyn Ears>, String> {
        macos_bridge::speech_allow().map_err(text)?;
        let ears = Recognizing::start(language, move |spoken| {
            heard(match spoken {
                Spoken::Words { utterance, text, last, sure } => Heard::Words { utterance, text, last, sure },
                Spoken::Level(level) => Heard::Level(level),
                Spoken::Failed { utterance, why } => Heard::Failed { utterance, why },
                Spoken::Lost => Heard::Lost,
            });
        });
        Ok(Box::new(Listening(ears.map_err(text)?)))
    }

    fn mouth(&self) -> Result<Box<dyn Mouth>, String> {
        Ok(Box::new(Voice(Synthesizer::new().map_err(text)?)))
    }

    fn live(&self, on: bool) {
        TALKING.store(on, Ordering::Relaxed);
        let app = self.0.clone();
        let _ = self.0.run_on_main_thread(move || crate::report("notch", windows::arrange(&app)));
    }
}
