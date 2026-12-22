//! Recording, merging, pausing, silence, recovery and repeated requests, with a stand-in for the model.

mod common;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{Echo, SPEECH, eventually, tone};
use voice::meeting::{Ending, Line, Status};
use voice::{CancellationToken, Dictation, Engine, Error, Event, Format, Meetings, Options, Recognizer, Result, Shape, Speaker, Span, State};

fn open(dir: &Path) -> Arc<Meetings> {
    Meetings::new(dir, Arc::new(Echo), Arc::new(|_| {}))
}

fn settle(meetings: &Meetings, id: &str) -> (State, Vec<Line>) {
    let busy = [Status::Recording, Status::Paused, Status::Transcribing];
    eventually("the end of the transcript", || !busy.contains(&meetings.get(id).unwrap().0.status));
    meetings.get(id).unwrap()
}

/// Tone, then a pause long enough to end a sentence.
fn said(volume: f64) -> Vec<u8> {
    [tone(16_000, 2.0, volume), tone(16_000, 3.0, 0.0)].concat()
}

#[test]
fn lines_of_both_sides_are_merged_by_time() {
    let dir = tempfile::tempdir().unwrap();
    let seen = Arc::new(Mutex::new(vec![]));
    let log = seen.clone();
    let meetings = Meetings::new(dir.path(), Arc::new(Echo), Arc::new(move |event| log.lock().unwrap().push(event)));
    let id = meetings.start(Options::default()).unwrap().id;
    // The far side arrives first and in one block, which must not put it ahead of what you said earlier.
    let quiet = tone(16_000, 2.5, 0.0);
    let others = [&quiet[..], &said(0.2), &said(0.4), &said(0.6)].concat();
    meetings.append(&id, Speaker::Others, SPEECH, &others, None).unwrap();
    let you = [said(0.1), said(0.3), said(0.5)].concat();
    you.chunks(5_000).for_each(|block| drop(meetings.append(&id, Speaker::You, SPEECH, block, None).unwrap()));
    assert_eq!(meetings.stop(&id).unwrap().status, Status::Transcribing);
    let (state, lines) = settle(&meetings, &id);
    assert_eq!(state.error, None);
    assert_eq!(
        voice::transcript(&lines),
        "You: 10\nOthers: 20\nYou: 30\nOthers: 40\nYou: 50\nOthers: 60"
    );
    let starts: Vec<u64> = voice::merge(&lines).iter().map(|l| l.span.start).collect();
    for (start, expected) in starts.iter().zip([0, 2_200, 4_700, 7_200, 9_700, 12_200]) {
        assert!(start.abs_diff(expected) <= 100, "{starts:?}");
    }
    let seen = seen.lock().unwrap();
    assert_eq!(seen.iter().filter(|e| matches!(e, Event::Line { .. })).count(), 6);
    assert!(matches!(seen.last(), Some(Event::Meeting(s)) if s.status == Status::Done && s.lines == 6));
}

#[test]
fn a_side_that_starts_late_or_misses_audio_keeps_its_place_in_time() {
    let dir = tempfile::tempdir().unwrap();
    let meetings = open(dir.path());
    let id = meetings.start(Options::default()).unwrap().id;
    let put = |speaker, volume, at| meetings.append(&id, speaker, SPEECH, &said(volume), Some(at)).unwrap();
    put(Speaker::You, 0.1, 0);
    put(Speaker::Others, 0.2, 6_000);
    put(Speaker::You, 0.3, 12_000);
    // A repeated request must not say it twice.
    assert_eq!(put(Speaker::You, 0.3, 12_000).recorded, 17_000);
    // Nor may one that repeats sound and adds more, as after a lost answer.
    let more = [said(0.3), said(0.4)].concat();
    assert_eq!(meetings.append(&id, Speaker::You, SPEECH, &more, Some(12_000)).unwrap().recorded, 22_000);
    meetings.stop(&id).unwrap();
    let (state, lines) = settle(&meetings, &id);
    assert_eq!(voice::transcript(&lines), "You: 10\nOthers: 20\nYou: 30 40");
    assert!(voice::merge(&lines)[1].span.start.abs_diff(5_700) <= 100);
    assert_eq!(state.recorded, 22_000);
}

#[tokio::test]
async fn repeated_dictation_is_heard_once() {
    let dictation = Dictation::start(Arc::new(Echo), None, "en").unwrap();
    let put = |sound: &[u8], at| dictation.push(SPEECH, sound, Some(at)).unwrap();
    put(&said(0.1), 0);
    put(&said(0.1), 0);
    put(&[said(0.1), said(0.2)].concat(), 0);
    put(&said(0.3), 10_000);
    assert_eq!(dictation.finish().await.unwrap().text, "10 20 30");
}

#[test]
fn audio_during_a_pause_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let meetings = open(dir.path());
    let id = meetings.start(Options::default()).unwrap().id;
    let put = |volume| meetings.append(&id, Speaker::You, SPEECH, &said(volume), None).unwrap();
    put(0.1);
    assert_eq!(meetings.pause(&id).unwrap().status, Status::Paused);
    assert_eq!(put(0.9).recorded, 5_000);
    assert_eq!(meetings.resume(&id).unwrap().status, Status::Recording);
    put(0.2);
    meetings.stop(&id).unwrap();
    let (state, lines) = settle(&meetings, &id);
    assert_eq!(voice::transcript(&lines), "You: 10 20");
    assert_eq!(state.recorded, 10_000);
    assert!(matches!(meetings.append(&id, Speaker::You, SPEECH, &said(0.1), None), Err(Error::Conflict(_))));
    assert!(matches!(meetings.pause(&id), Err(Error::Conflict(_))));
}

#[test]
fn a_long_silence_on_both_sides_ends_the_recording() {
    let dir = tempfile::tempdir().unwrap();
    let meetings = open(dir.path());
    let options = Options { stop_after_silence: Some(60_000), ..Options::default() };
    let id = meetings.start(options).unwrap().id;
    let put = |speaker, sound: &[u8]| meetings.append(&id, speaker, SPEECH, sound, None).unwrap();
    let minute = tone(16_000, 50.0, 0.0);
    put(Speaker::You, &said(0.3));
    // The other side is still talking, so this silence is only a pause in the conversation.
    put(Speaker::Others, &[&minute[..], &said(0.3)].concat());
    assert_eq!(put(Speaker::You, &minute).status, Status::Recording);
    let state = put(Speaker::You, &minute);
    assert!((49_000..=53_100).contains(&state.silent), "{state:?}");
    let state = put(Speaker::You, &tone(16_000, 10.0, 0.0));
    assert_eq!((state.status, state.ended_by), (Status::Transcribing, Some(Ending::Silence)));
    assert_eq!(settle(&meetings, &id).0.status, Status::Done);
}

#[test]
fn a_source_that_stops_sending_counts_as_silence() {
    let dir = tempfile::tempdir().unwrap();
    let meetings = open(dir.path());
    let options = Options { stop_after_silence: Some(1_500), ..Options::default() };
    let id = meetings.start(options).unwrap().id;
    let (state, _) = settle(&meetings, &id);
    assert_eq!((state.status, state.ended_by), (Status::Done, Some(Ending::Silence)));
}

/// Started as a second process by the next test, which kills it.
#[test]
fn victim() {
    let Some(dir) = std::env::var_os("VOICE_VICTIM") else { return };
    let meetings = open(Path::new(&dir));
    let id = meetings.start(Options { title: "Cut off".into(), ..Options::default() }).unwrap().id;
    meetings.append(&id, Speaker::You, SPEECH, &[said(0.1), said(0.2)].concat(), None).unwrap();
    eventually("the first lines", || meetings.get(&id).unwrap().1.len() == 2);
    // No pause follows, so these words are on disk but not in the transcript yet.
    meetings.append(&id, Speaker::You, SPEECH, &tone(16_000, 3.0, 0.3), None).unwrap();
    std::fs::write(Path::new(&dir).join("ready"), &id).unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
fn a_killed_process_loses_nothing_that_was_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let mut victim = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "victim"])
        .env("VOICE_VICTIM", dir.path())
        .spawn()
        .unwrap();
    let ready = dir.path().join("ready");
    eventually("the other process", || std::fs::read(&ready).is_ok_and(|id| id.len() == 32));
    let id = std::fs::read_to_string(ready).unwrap();
    let meetings = open(dir.path());
    assert_eq!(meetings.get(&id).unwrap().0.status, Status::Recording);
    assert!(meetings.recover(&id).is_err(), "it is still being recorded by the other process");
    victim.kill().unwrap();
    victim.wait().unwrap();

    // The worst moment for power to fail: half a sample and half a line.
    let append = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(&id).join(name);
        let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
        std::io::Write::write_all(&mut file, bytes).unwrap();
    };
    append("you.pcm", &[7]);
    append("transcript.jsonl", b"{\"speaker\":\"you\",\"thro");

    let state = meetings.list().remove(0);
    assert_eq!((state.status, state.recorded, state.title.as_str()), (Status::Interrupted, 13_000, "Cut off"));
    meetings.recover(&id).unwrap();
    let (state, lines) = settle(&meetings, &id);
    assert_eq!((state.status, state.error), (Status::Done, None));
    assert_eq!(voice::transcript(&lines), "You: 10 20 30");
    // The transcript on disk is whole again, too.
    assert_eq!(voice::transcript(&open(dir.path()).get(&id).unwrap().1), "You: 10 20 30");
}

/// Fails while `broken` is set.
struct Fragile(Arc<AtomicBool>);

impl Engine for Fragile {
    fn choose(&self, model: Option<&str>) -> Result<String> {
        Echo.choose(model)
    }
    fn open(&self, model: &str, language: &str, stop: CancellationToken) -> Result<Box<dyn Recognizer>> {
        if self.0.load(Ordering::Relaxed) { Err(Error::Failed("no model".into())) } else { Echo.open(model, language, stop) }
    }
}

#[test]
fn a_failing_model_never_costs_the_recording() {
    let dir = tempfile::tempdir().unwrap();
    let broken = Arc::new(AtomicBool::new(true));
    let meetings = Meetings::new(dir.path(), Arc::new(Fragile(broken.clone())), Arc::new(|_| {}));
    let id = meetings.start(Options { keep_audio: false, ..Options::default() }).unwrap().id;
    meetings.append(&id, Speaker::You, SPEECH, &said(0.1), None).unwrap();
    eventually("the failure", || meetings.get(&id).unwrap().0.error.is_some());
    assert_eq!(meetings.append(&id, Speaker::You, SPEECH, &said(0.2), None).unwrap().status, Status::Recording);
    meetings.stop(&id).unwrap();
    let (state, _) = settle(&meetings, &id);
    assert_eq!((state.status, state.error.as_deref()), (Status::Failed, Some("no model")));
    assert_eq!(state.audio_bytes, 320_000);
    broken.store(false, Ordering::Relaxed);
    eventually("the worker to leave", || meetings.recover(&id).is_ok());
    let (state, lines) = settle(&meetings, &id);
    assert_eq!((state.status, state.audio_bytes), (Status::Done, 0));
    assert_eq!(voice::transcript(&lines), "You: 10 20");
}

/// Takes ten seconds per piece unless it is cancelled, as a large model can.
struct Slow;

impl Engine for Slow {
    fn choose(&self, _: Option<&str>) -> Result<String> {
        Ok("slow".into())
    }
    fn open(&self, _: &str, _: &str, _: CancellationToken) -> Result<Box<dyn Recognizer>> {
        Ok(Box::new(Slow))
    }
}

impl Recognizer for Slow {
    fn hear(&mut self, _: &[f32], _: bool) -> Result<Vec<Span>> {
        std::thread::sleep(Duration::from_secs(10));
        Ok(vec![Span { start: 0, end: 1, text: "late".into() }])
    }
}

#[test]
fn stopping_and_deleting_do_not_wait_for_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let meetings = Meetings::new(dir.path(), Arc::new(Slow), Arc::new(|_| {}));
    let id = meetings.start(Options::default()).unwrap().id;
    meetings.append(&id, Speaker::You, SPEECH, &said(0.1), None).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let started = Instant::now();
    meetings.stop(&id).unwrap();
    meetings.delete(&id).unwrap();
    assert!(started.elapsed() < Duration::from_millis(500), "{:?}", started.elapsed());
    assert!(matches!(meetings.get(&id), Err(Error::Missing(_))));
    std::thread::sleep(Duration::from_secs(11));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "the late words brought the recording back");
}

#[test]
fn audio_can_be_deleted_and_the_transcript_stays() {
    let dir = tempfile::tempdir().unwrap();
    let meetings = open(dir.path());
    let id = meetings.start(Options::default()).unwrap().id;
    assert!(matches!(meetings.start(Options::default()), Err(Error::Conflict(_))), "one microphone, one recording");
    assert!(matches!(meetings.delete_audio(&id), Err(Error::Conflict(_))));
    let shape = Shape { rate: 48_000, channels: 1, format: Format::S16 };
    let sound = [tone(48_000, 2.0, 0.5), tone(48_000, 1.0, 0.0)].concat();
    meetings.append(&id, Speaker::You, shape, &sound, None).unwrap();
    meetings.stop(&id).unwrap();
    settle(&meetings, &id);
    eventually("the worker to leave", || meetings.delete_audio(&id).is_ok());
    let (state, lines) = meetings.get(&id).unwrap();
    assert_eq!((state.recorded, state.audio_bytes, lines.len()), (3_000, 0, 1));
    assert!(!dir.path().join(&id).join("you.pcm").exists());
    assert!(matches!(meetings.recover(&id), Err(Error::Conflict(_))));
    meetings.delete(&id).unwrap();
    assert!(meetings.list().is_empty());
    for id in ["..", "", "../../etc", "0123456789abcdef0123456789abcdef"] {
        assert!(matches!(meetings.delete(id), Err(Error::Missing(_))), "{id}");
    }
}
