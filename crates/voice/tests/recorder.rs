//! Recording without a window: start, pause and stop, a lost microphone, and both sides, with a
//! pretend microphone and a stand-in for the model. Nothing of this computer is opened.

mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{Echo, eventually, tone};
use voice::meeting::{Ending, Status};
use voice::recorder::{Capture, Device, Patience, Sink, Sound};
use voice::{CancellationToken, Engine, Models, Options, Recognizer, Speaker, Voice};

#[derive(Default)]
struct Pretend {
    microphone: Mutex<Option<Sink>>,
    computer: Mutex<Option<Sink>>,
    /// Sources that are open now.
    open: Arc<AtomicUsize>,
    no_microphone: AtomicBool,
    no_computer: AtomicBool,
}

struct Open(Arc<AtomicUsize>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Pretend {
    fn source(&self, keep: &Mutex<Option<Sink>>, refused: &AtomicBool, sink: Sink) -> Result<Capture, String> {
        if refused.load(Ordering::SeqCst) {
            return Err("Allow it in System Settings.".into());
        }
        *keep.lock().unwrap() = Some(sink);
        self.open.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Open(self.open.clone())))
    }

    fn open(&self) -> usize {
        self.open.load(Ordering::SeqCst)
    }

    /// Both sides at once, as in a call.
    fn talk(&self, seconds: f64, you: f64, others: f64) {
        for _ in 0..seconds as usize * 10 {
            self.hear(Speaker::You, 0.1, you);
            self.hear(Speaker::Others, 0.1, others);
        }
    }

    /// A tenth of a second at a time, as a microphone gives it.
    fn hear(&self, speaker: Speaker, seconds: f64, volume: f64) {
        let sink = if speaker == Speaker::You { &self.microphone } else { &self.computer };
        let sink = sink.lock().unwrap().clone().unwrap();
        for _ in 0..(seconds * 10.0).round() as usize {
            let samples = tone(16_000, 0.1, volume).chunks(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0).collect();
            sink(Sound::Samples { rate: 16_000, samples });
        }
    }
}

impl Device for Pretend {
    fn microphone(&self, sink: Sink) -> Result<Capture, String> {
        self.source(&self.microphone, &self.no_microphone, sink)
    }

    fn computer(&self, sink: Sink) -> Result<Capture, String> {
        self.source(&self.computer, &self.no_computer, sink)
    }
}

fn voice(dir: &std::path::Path) -> (Arc<Voice>, Arc<Pretend>) {
    let voice = Voice::with(dir.into(), Models::new(dir.join("models")), Arc::new(Echo));
    let device = Arc::new(Pretend::default());
    voice.recorder.device_is(device.clone());
    voice.recorder.patience_is(Patience { retry: Duration::from_millis(100), give_up: Duration::from_secs(2) });
    (voice, device)
}

fn yes() -> Options {
    Options { consent: true, ..Options::default() }
}

#[test]
fn nothing_is_opened_without_consent_a_permission_or_a_device() {
    let dir = tempfile::tempdir().unwrap();
    let bare = Voice::with(dir.path().into(), Models::new(dir.path().join("models")), Arc::new(Echo));
    assert!(!bare.recorder.status().available);
    assert!(bare.recorder.start(yes()).unwrap_err().to_string().contains("cannot record"));

    let (voice, device) = voice(dir.path());
    assert!(voice.recorder.start(Options::default()).unwrap_err().to_string().contains("Say that everyone"));
    voice.recorder.allowed_is(Arc::new(|| Err("Your organisation has switched recording off.".into())));
    assert!(voice.recorder.start(yes()).unwrap_err().to_string().contains("organisation"));
    assert_eq!((device.open(), voice.meetings.list().len()), (0, 0));
}

#[test]
fn start_pause_resume_and_stop_hold_both_sides_and_let_go_of_them() {
    let dir = tempfile::tempdir().unwrap();
    let (voice, device) = voice(dir.path());
    let id = voice.recorder.start(yes()).unwrap().id;
    assert_eq!(voice.recorder.start(yes()).unwrap().id, id, "a second press changes nothing");
    let now = voice.recorder.status();
    assert!(now.computer && now.warnings.is_empty() && device.open() == 2, "{now:?}");
    let recorded = || voice.meetings.get(&id).unwrap().0.recorded;
    device.talk(1.0, 0.4, 0.4);
    device.hear(Speaker::You, 1.0, 0.4);
    eventually("the sound", || recorded() == 2_000);
    assert!(voice.meetings.get(&id).unwrap().0.levels.iter().all(|level| *level > 0.5));

    assert_eq!(voice.recorder.pause().unwrap().status, Status::Paused);
    device.hear(Speaker::You, 5.0, 0.4);
    assert_eq!(voice.recorder.status().meeting.unwrap().status, Status::Paused);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(voice.recorder.resume().unwrap().status, Status::Recording);
    device.hear(Speaker::You, 1.0, 0.4);
    eventually("the sound after the pause", || recorded() == 3_000);

    let stopped = voice.recorder.stop().unwrap();
    assert_eq!((stopped.status, stopped.ended_by), (Status::Transcribing, Some(Ending::Person)));
    assert_eq!(device.open(), 0);
    assert!(voice.recorder.status().meeting.is_none());
    assert!(voice.recorder.stop().unwrap_err().to_string().contains("Nothing is being recorded"));
}

#[test]
fn stopped_from_elsewhere_it_lets_go_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let (voice, device) = voice(dir.path());
    let id = voice.recorder.start(yes()).unwrap().id;
    voice.meetings.stop(&id).unwrap();
    eventually("the microphone to be let go", || device.open() == 0);
    assert!(voice.recorder.status().meeting.is_none());
    assert_ne!(voice.recorder.start(yes()).unwrap().id, id);
    voice.close();
    assert_eq!(device.open(), 0, "quitting lets go too");
}

#[test]
fn without_the_computers_sound_it_says_so_and_without_a_microphone_nothing_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let (voice, device) = voice(dir.path());
    device.no_microphone.store(true, Ordering::SeqCst);
    assert_eq!(voice.recorder.start(yes()).unwrap_err().to_string(), "Allow it in System Settings.");
    assert_eq!(voice.meetings.list().len(), 0);
    device.no_microphone.store(false, Ordering::SeqCst);
    device.no_computer.store(true, Ordering::SeqCst);
    voice.recorder.start(yes()).unwrap();
    let now = voice.recorder.status();
    assert!(!now.computer && now.warnings[0].starts_with("Only your microphone is being recorded: Allow"), "{now:?}");
}

#[test]
fn a_lost_microphone_is_taken_up_again_and_in_the_end_given_up() {
    let dir = tempfile::tempdir().unwrap();
    let (voice, device) = voice(dir.path());
    let id = voice.recorder.start(yes()).unwrap().id;
    let lose = || (device.microphone.lock().unwrap().clone().unwrap())(Sound::Lost);
    device.hear(Speaker::You, 1.0, 0.4);
    device.no_microphone.store(true, Ordering::SeqCst);
    lose();
    eventually("a warning", || voice.recorder.status().warnings.iter().any(|w| w.contains("microphone stopped")));
    device.no_microphone.store(false, Ordering::SeqCst);
    eventually("the microphone again", || voice.recorder.status().warnings.is_empty());
    assert_eq!(voice.meetings.get(&id).unwrap().0.gaps.len(), 1);

    device.no_microphone.store(true, Ordering::SeqCst);
    lose();
    eventually("the end", || voice.recorder.status().meeting.is_none());
    eventually("the sources to be let go", || device.open() == 0);
}

#[test]
fn half_a_minute_of_silence_on_one_side_is_pointed_out() {
    let dir = tempfile::tempdir().unwrap();
    let (voice, device) = voice(dir.path());
    let id = voice.recorder.start(Options { stop_after_silence: None, ..yes() }).unwrap().id;
    let state = || voice.meetings.get(&id).unwrap().0;
    device.talk(20.0, 0.4, 0.0);
    eventually("the sound", || state().recorded == 20_000);
    assert_eq!(state().quiet, [false, false], "not yet");
    device.talk(15.0, 0.4, 0.0);
    eventually("the far side being quiet", || state().quiet == [false, true]);
    voice.recorder.pause().unwrap();
    assert_eq!(state().quiet, [false, false]);
}

/// Knows every model but the one that was deleted.
struct Installed(Arc<AtomicBool>);

impl Engine for Installed {
    fn choose(&self, id: Option<&str>, _: &str) -> voice::Result<String> {
        match id {
            Some("small") if self.0.load(Ordering::SeqCst) => Err(voice::Error::Missing("That model is not installed.".into())),
            id => Ok(id.unwrap_or("best").into()),
        }
    }
    fn open(&self, model: &str, language: &str, stop: CancellationToken) -> voice::Result<Box<dyn Recognizer>> {
        Echo.open(model, language, stop)
    }
}

#[test]
fn only_a_start_without_a_window_takes_the_choices_of_the_last_one() {
    let dir = tempfile::tempdir().unwrap();
    let deleted = Arc::new(AtomicBool::new(false));
    let voice = Voice::with(dir.path().into(), Models::new(dir.path().join("models")), Arc::new(Installed(deleted.clone())));
    voice.recorder.device_is(Arc::new(Pretend::default()));
    let record = |options: Options| {
        let state = voice.recorder.start(options).unwrap();
        voice.recorder.stop().unwrap();
        (state.model, state.language)
    };
    let of = |model: &str, language: &str| (model.to_string(), language.to_string());
    let english = || Options { model: Some("small".into()), language: "en".into(), ..yes() };
    let menu = || Options { as_before: true, ..yes() };

    record(english());
    assert_eq!(record(menu()), of("small", "en"));
    assert_eq!(record(yes()), of("best", "auto"), "the window chose automatic for both");
    assert_eq!(record(menu()), of("best", "auto"), "and that is now the last choice");

    record(english());
    deleted.store(true, Ordering::SeqCst);
    assert_eq!(record(menu()), of("best", "en"), "a model that is gone is not asked for");
}
