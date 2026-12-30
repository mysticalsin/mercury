//! What a recording lives through, with invented sound and a stand-in for the model.

mod common;

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use common::{Echo, SPEECH, eventually, tone};
use voice::meeting::{Silenced, Status, slept};
use voice::{CancellationToken, Engine, Error, Line, Meetings, Options, Recognizer, Result, Span, Speaker};

fn open(dir: &std::path::Path, engine: impl Engine + 'static) -> Arc<Meetings> {
    Meetings::new(dir, Arc::new(engine), Arc::new(|_| {}))
}

fn ended(meetings: &Meetings, id: &str) -> voice::State {
    let busy = [Status::Recording, Status::Paused, Status::Transcribing];
    eventually("the end of the transcript", || !busy.contains(&meetings.get(id).unwrap().0.status));
    meetings.get(id).unwrap().0
}

/// Writes English whatever is spoken.
struct EnglishOnly;

impl Engine for EnglishOnly {
    fn choose(&self, model: Option<&str>, language: &str) -> Result<String> {
        Echo.choose(model, language)
    }
    fn open(&self, model: &str, language: &str, stop: CancellationToken) -> Result<Box<dyn Recognizer>> {
        Echo.open(model, language, stop)
    }
    fn english_only(&self, _: &str) -> bool {
        true
    }
}

/// A recogniser that breaks.
struct Breaks;

impl Engine for Breaks {
    fn choose(&self, model: Option<&str>, language: &str) -> Result<String> {
        Echo.choose(model, language)
    }
    fn open(&self, _: &str, _: &str, _: CancellationToken) -> Result<Box<dyn Recognizer>> {
        Ok(Box::new(Broken))
    }
}

struct Broken;

impl Recognizer for Broken {
    fn hear(&mut self, _: &[f32], _: bool) -> Result<Vec<Span>> {
        panic!("invented fault in speech recognition")
    }
}

#[test]
fn an_english_model_is_not_trusted_with_a_language_nobody_named() {
    let dir = tempfile::tempdir().unwrap();
    let meetings = open(dir.path(), EnglishOnly);
    let refused = meetings.start(Options::default()).unwrap_err();
    assert!(matches!(&refused, Error::Conflict(why) if why.contains("this is in English")), "{refused}");
    assert!(meetings.list().is_empty(), "nothing was recorded");
    meetings.start(Options { language: "en".into(), ..Options::default() }).unwrap();
}

#[test]
fn a_recogniser_that_breaks_ends_with_a_message_and_keeps_the_sound() {
    let dir = tempfile::tempdir().unwrap();
    let meetings = open(dir.path(), Breaks);
    let id = meetings.start(Options::default()).unwrap().id;
    let said = [tone(16_000, 2.0, 0.2), tone(16_000, 3.0, 0.0)].concat();
    meetings.append(&id, Speaker::You, SPEECH, &said, None).unwrap();
    // The recogniser can fail, and end the recording, before stop is called. Stop then says the recording
    // has ended, which is right: the outcome below is the same either way.
    match meetings.stop(&id) {
        Ok(_) => {}
        Err(Error::Conflict(why)) if why == "This recording has ended." => {}
        Err(other) => panic!("stop: {other}"),
    }
    let state = ended(&meetings, &id);
    assert_eq!(state.status, Status::Failed);
    assert!(state.error.as_deref().is_some_and(|why| why.contains("Speech recognition stopped")), "{:?}", state.error);
    assert!(state.audio_bytes > 0);
}

#[test]
fn a_sentence_being_said_has_a_first_version_that_the_final_words_replace() {
    let dir = tempfile::tempdir().unwrap();
    let meetings = open(dir.path(), Echo);
    let id = meetings.start(Options::default()).unwrap().id;
    for second in 0..8 {
        meetings.append(&id, Speaker::You, SPEECH, &tone(16_000, 1.0, 0.2), Some(second * 1000)).unwrap();
        std::thread::sleep(Duration::from_millis(150));
    }
    eventually("a first version", || !meetings.get(&id).unwrap().0.drafts[0].is_empty());
    assert!(meetings.get(&id).unwrap().1.is_empty(), "no sentence has ended yet");
    meetings.stop(&id).unwrap();
    let state = ended(&meetings, &id);
    assert_eq!(state.drafts, [String::new(), String::new()]);
    assert!(!meetings.get(&id).unwrap().1.is_empty());
}

#[test]
fn a_time_without_sound_is_written_down_where_it_happened() {
    let dir = tempfile::tempdir().unwrap();
    let meetings = open(dir.path(), Echo);
    let id = meetings.start(Options::default()).unwrap().id;
    meetings.append(&id, Speaker::You, SPEECH, &tone(16_000, 2.0, 0.2), None).unwrap();
    let state = meetings.gap(&id, 45, Silenced::Microphone).unwrap();
    assert_eq!(state.status, Status::Recording);
    assert_eq!((state.gaps.len(), state.gaps[0].at, state.gaps[0].seconds), (1, 2_000, 45));

    let now = SystemTime::now();
    assert_eq!(slept(now, now + Duration::from_secs(1)), None);
    assert_eq!(slept(now, now + Duration::from_secs(600)), Some(600));
    assert_eq!(slept(now, now - Duration::from_secs(600)), None, "a clock set back is no sleep");
}

#[test]
fn a_nearly_full_disk_is_said_while_recording() {
    let dir = tempfile::tempdir().unwrap();
    let meetings = open(dir.path(), Echo);
    meetings.disk_is(Arc::new(|| Some(1_500_000_000)));
    assert!(meetings.start(Options::default()).unwrap().low_disk);
    assert!(meetings.recording());
}

#[test]
fn a_sentence_heard_by_the_microphone_from_the_loudspeaker_appears_once() {
    let line = |seq, speaker, start, text: &str| Line { seq, speaker, span: Span { start, end: start + 2_000, text: text.into() } };
    let lines = [
        line(0, Speaker::Others, 1_000, "We ship the new plan on Monday."),
        line(1, Speaker::You, 1_300, "we ship the new plan on monday"),
        line(2, Speaker::Others, 9_000, "Agreed."),
        line(3, Speaker::You, 9_200, "Agreed."),
        line(4, Speaker::You, 60_000, "We ship the new plan on Monday."),
        line(5, Speaker::Others, 90_000, "Ask not what your country can do for you."),
        line(6, Speaker::You, 92_100, "Ask what you can do for your country."),
        line(7, Speaker::Others, 120_000, "Do we ship the new plan on Monday?"),
        line(8, Speaker::You, 120_200, "On Monday we ship the new plan, do we?"),
    ];
    // The copy goes. A short answer both may give stays, so does the same sentence said later, and so
    // does an answer in the same words: said just after, or in another order.
    let said = voice::transcript(&lines);
    assert_eq!(said.matches("We ship the new plan on Monday.").count(), 2, "{said}");
    assert_eq!(said.matches("Agreed.").count(), 2, "{said}");
    assert!(said.contains("Ask what you can do for your country.") && said.contains("On Monday we ship"), "{said}");
}

#[test]
fn a_disagreement_said_at_the_same_time_is_no_echo() {
    let line = |seq, speaker, start, text: &str| Line { seq, speaker, span: Span { start, end: start + 2_000, text: text.into() } };
    for (others, mine) in [
        ("We will ship on Monday.", "We will not ship on Monday."),
        ("We will not ship on Monday.", "We will ship on Monday."),
        ("We will ship on Monday.", "We will ship on Friday."),
    ] {
        let said = voice::transcript(&[line(0, Speaker::Others, 1_000, others), line(1, Speaker::You, 1_100, mine)]);
        assert!(said.contains(mine) && said.contains(others), "{said}");
    }
}
