//! Recording from the menu bar, the notch and a shortcut. Mercury takes the sound itself, so no window
//! has to be open. Every start asks first whether everyone knows.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use local_brain_server::recorder::{Capture, Device, Options, Recorder, Sink, Sound, Status};
use macos_bridge::{Microphone, SystemAudio};
use tauri::image::Image;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::server::Running;
use crate::shell::{MAIN, NOTCH, Signal, on_main, shell, signal};
use crate::{look, tray, windows};

/// The microphone and the sound of this Mac.
pub struct Mac;

impl Device for Mac {
    fn microphone(&self, sink: Sink) -> Result<Capture, String> {
        let capture = Microphone::start(move |rate, sound| sink(heard(rate, sound))).map_err(|e| e.to_string())?;
        Ok(Box::new(capture))
    }

    fn computer(&self, sink: Sink) -> Result<Capture, String> {
        const RATE: u32 = 16_000;
        let capture = SystemAudio::start(RATE, move |sound| sink(heard(RATE, sound))).map_err(|e| e.to_string())?;
        Ok(Box::new(capture))
    }
}

fn heard(rate: u32, sound: macos_bridge::Sound) -> Sound {
    match sound {
        macos_bridge::Sound::Samples(samples) => Sound::Samples { rate, samples: samples.to_vec() },
        macos_bridge::Sound::Stopped(why) => {
            tracing::warn!("a sound source stopped: {why}");
            Sound::Lost
        }
    }
}

/// The same words the window asks before it records.
pub const QUESTION: &str = "Mercury records your microphone and the sound this computer plays. The sound stays on this \
    computer and is deleted once the transcript is written.\n\nDoes everyone in this meeting know it is being recorded?";

/// What the menu bar and the windows show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tape {
    /// This copy of Mercury can record by itself.
    pub available: bool,
    pub on: bool,
    pub paused: bool,
    /// Recorded time.
    pub seconds: u64,
    pub notes: Vec<String>,
}

impl Tape {
    /// The running time, as the menu bar writes it.
    pub fn time(&self) -> String {
        let (hours, minutes, seconds) = (self.seconds / 3600, self.seconds / 60 % 60, self.seconds % 60);
        if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes:02}:{seconds:02}") }
    }
}

fn recorder(app: &AppHandle) -> Option<Arc<Recorder>> {
    app.try_state::<Running>()?.recorder()
}

pub fn tape(app: &AppHandle) -> Tape {
    let Some(recorder) = recorder(app) else { return Tape::default() };
    let now = recorder.status();
    let mut notes = now.warnings;
    let meeting = now.meeting.as_ref();
    if let Some(meeting) = meeting {
        for (quiet, who) in meeting.quiet.iter().zip(["your microphone", "the computer"]) {
            if *quiet {
                notes.push(format!("Nothing heard from {who} for 30 seconds"));
            }
        }
    }
    Tape {
        available: now.available,
        on: meeting.is_some(),
        paused: meeting.is_some_and(|m| m.status == Status::Paused),
        seconds: meeting.map_or(0, |m| m.recorded / 1000),
        notes,
    }
}

/// Asks whether to record, and never stops a recording.
pub fn offer(app: &AppHandle) {
    if let Some(recorder) = recorder(app)
        && recorder.status().meeting.is_none()
    {
        ask(app, recorder);
    }
}

/// One press: `toggle`, `stop`, `pause` or `resume`. A start asks about consent first.
pub fn act(app: &AppHandle, what: &str) {
    let Some(recorder) = recorder(app) else { return };
    let on = recorder.status().meeting.is_some();
    let what = match what {
        "toggle" if !on => return ask(app, recorder),
        "toggle" => "stop",
        "pause" => "pause",
        "resume" => "resume",
        "stop" => "stop",
        _ => return,
    };
    let app = app.clone();
    // Letting go of a microphone can take a moment.
    std::thread::spawn(move || {
        let done = match what {
            "pause" => recorder.pause(),
            "resume" => recorder.resume(),
            _ => recorder.stop(),
        };
        if let Err(error) = done {
            tracing::warn!("{what} did nothing: {error}");
        }
        tick(&app);
    });
}

fn ask(app: &AppHandle, recorder: Arc<Recorder>) {
    static ASKING: AtomicBool = AtomicBool::new(false);
    if ASKING.swap(true, Ordering::SeqCst) {
        return;
    }
    let handle = app.clone();
    app.dialog()
        .message(QUESTION)
        .title("Before recording")
        .kind(MessageDialogKind::Info)
        .buttons(MessageDialogButtons::OkCancelCustom("Everyone knows, record".into(), "Cancel".into()))
        .show(move |yes| {
            ASKING.store(false, Ordering::SeqCst);
            if !yes {
                return;
            }
            std::thread::spawn(move || {
                let options = Options { consent: true, keep_audio: false, as_before: true, ..Default::default() };
                if let Err(error) = recorder.start(options) {
                    handle.dialog().message(error.to_string()).title("Mercury could not record").show(|_| {});
                }
                tick(&handle);
            });
        });
}

/// A red dot for the menu bar, which does not follow the colour of the bar.
fn dot() -> Image<'static> {
    const SIZE: u32 = 36;
    let middle = f64::from(SIZE - 1) / 2.0;
    let pixels = (0..SIZE * SIZE).flat_map(|at| {
        let (x, y) = (f64::from(at % SIZE) - middle, f64::from(at / SIZE) - middle);
        let cover = (middle * 0.6 - x.hypot(y) + 0.5).clamp(0.0, 1.0);
        [0xE5, 0x39, 0x35, (cover * 255.0) as u8]
    });
    Image::new_owned(pixels.collect(), SIZE, SIZE)
}

/// Puts the menu bar and the windows right when the recording changed. Cheap when nothing did.
pub fn tick(app: &AppHandle) {
    static SHOWN: Mutex<Option<Tape>> = Mutex::new(None);
    let now = tape(app);
    let before = {
        let mut shown = SHOWN.lock().unwrap_or_else(PoisonError::into_inner);
        // While it runs the windows are told each second, so that one opened meanwhile knows too.
        if !now.on && (shown.is_none() || shown.as_ref() == Some(&now)) {
            return;
        }
        shown.replace(now.clone()).unwrap_or_default()
    };
    let _ = on_main(app, move |app| crate::report("recording", show(app, &before, &now)));
    let tape = tape(app);
    let message = Signal::Recording { on: tape.on, paused: tape.paused, seconds: tape.seconds };
    let floating = on_main(app, windows::overlays).unwrap_or_default();
    for label in floating.iter().map(String::as_str).chain([MAIN, NOTCH]).collect::<std::collections::BTreeSet<_>>() {
        signal(app, label, message.clone());
    }
}

/// Main thread only. The menu is built anew only when more than the time changed.
fn show(app: &AppHandle, before: &Tape, now: &Tape) -> tauri::Result<()> {
    let desk = shell(app).desk().clone();
    let same = Tape { seconds: now.seconds, ..before.clone() } == *now;
    if !same {
        tray::update(app, &desk)?;
        if let Some(tray) = app.tray_by_id(tray::TRAY).filter(|_| before.on != now.on) {
            if now.on {
                tray.set_icon(Some(dot()))?;
            } else {
                look::restore(app, &desk.icon)?;
            }
        }
    }
    if let Some(tray) = app.tray_by_id(tray::TRAY) {
        tray.set_title(Some(tray::title(tray::badge(app, &desk), now)))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_is_written_as_a_clock() {
        let at = |seconds| Tape { seconds, ..Tape::default() }.time();
        assert_eq!((at(7), at(754), at(3723)), ("00:07".into(), "12:34".into(), "1:02:03".into()));
    }

    #[test]
    fn the_mark_is_a_red_dot_with_clear_corners() {
        let dot = dot();
        let pixel = |x: usize, y: usize| dot.rgba()[(y * 36 + x) * 4..][..4].to_vec();
        assert_eq!(pixel(18, 18), [0xE5, 0x39, 0x35, 255]);
        assert_eq!(pixel(0, 0)[3], 0);
    }
}
