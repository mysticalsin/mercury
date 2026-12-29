//! A real model reads real speech.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{SPEECH, kennedy, models, part};
use voice::meeting::Status;
use voice::{Dictation, Engine, Error, Format, Meetings, Options, Shape, Speaker, Voice, Whisper, audio, engine, transcript};

const WORDS: &str = "ask not what your country can do for you";

/// One test at a time. Several models at once would only measure this computer.
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn plain(text: &str) -> String {
    text.to_lowercase().chars().filter(|c| c.is_alphabetic() || *c == ' ').collect()
}

/// The sample at another rate, as a microphone would deliver it.
fn at_rate(rate: u32) -> Vec<f32> {
    let input = SPEECH.decode(kennedy()).unwrap();
    let step = 16_000.0 / f64::from(rate);
    (0..(input.len() as f64 / step) as usize - 2)
        .map(|i| {
            let (at, part) = ((i as f64 * step) as usize, (i as f64 * step).fract() as f32);
            input[at] * (1.0 - part) + input.get(at + 1).unwrap_or(&0.0) * part
        })
        .collect()
}

#[tokio::test]
async fn a_clip_is_read_from_sixteen_bit_and_from_stereo_float() {
    let _one = ONE.lock().await;
    let engine = Whisper::new(models().await);
    let speech = SPEECH.decode(kennedy()).unwrap();
    let spans = engine::transcribe(engine.clone(), "tiny.en".into(), "en".into(), speech).await.unwrap();
    assert!(plain(&engine::join(&spans)).contains(WORDS), "{spans:?}");
    assert!(spans.iter().all(|s| s.start < s.end && s.end <= 11_000), "{spans:?}");

    let shape = Shape { rate: 44_100, channels: 2, format: Format::F32 };
    let bytes: Vec<u8> = at_rate(44_100).iter().flat_map(|x| [*x, *x]).flat_map(f32::to_le_bytes).collect();
    let speech = audio::speech(shape, &bytes).unwrap();
    let spans = engine::transcribe(engine.clone(), "tiny.en".into(), "auto".into(), speech).await.unwrap();
    assert!(plain(&engine::join(&spans)).contains(WORDS), "{spans:?}");

    let quiet = engine::transcribe(engine.clone(), "tiny.en".into(), "en".into(), vec![0.0; 80_000]).await.unwrap();
    assert!(quiet.is_empty(), "words were invented for silence: {quiet:?}");

    assert!(!engine.release(Duration::from_secs(60)));
    assert!(engine.release(Duration::ZERO), "the unused model stays in memory");
}

#[tokio::test(flavor = "multi_thread")]
async fn dictation_shows_a_draft_and_then_the_final_words() {
    let _one = ONE.lock().await;
    let dictation = Dictation::start(Whisper::new(models().await), None, "en").unwrap();
    let shape = Shape { rate: 48_000, channels: 1, format: Format::F32 };
    let bytes: Vec<u8> = at_rate(48_000).iter().flat_map(|x| x.to_le_bytes()).collect();
    let (first, rest) = bytes.split_at(48_000 * 4 * 6);
    let mut watch = dictation.watch();
    first.chunks(48_000).for_each(|block| drop(dictation.push(shape, block, None).unwrap()));
    // More words follow, so what is on screen by now is only a draft.
    let draft = tokio::time::timeout(Duration::from_secs(60), watch.wait_for(|h| !h.draft.is_empty()));
    let draft = draft.await.expect("a draft while speaking").unwrap().draft.clone();
    assert!(plain(&draft).contains("ask not"), "{draft}");
    rest.chunks(48_000).for_each(|block| drop(dictation.push(shape, block, None).unwrap()));
    let last = dictation.finish().await.unwrap();
    assert!(plain(&last.text).contains(WORDS) && last.draft.is_empty(), "{last:?}");
    assert!(dictation.push(shape, &bytes[..400], None).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_returns_at_once_while_the_model_is_busy() {
    let _one = ONE.lock().await;
    let engine = Whisper::new(models().await);
    let speech = SPEECH.decode(kennedy()).unwrap();
    // Load the model first, so the cancelled call is inside the recognizer.
    engine::transcribe(engine.clone(), "tiny.en".into(), "en".into(), speech.clone()).await.unwrap();
    let long: Vec<f32> = std::iter::repeat_n(speech, 20).flatten().collect();
    let started = Instant::now();
    let work = engine::transcribe(engine.clone(), "tiny.en".into(), "en".into(), long);
    assert!(tokio::time::timeout(Duration::from_millis(700), work).await.is_err());
    assert!(started.elapsed() < Duration::from_millis(1_000), "{:?}", started.elapsed());
    // The thread gives the model back soon after.
    let freed = Instant::now();
    while !engine.release(Duration::ZERO) {
        assert!(freed.elapsed() < Duration::from_secs(20), "the cancelled work is still running");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let dictation = Dictation::start(engine, None, "en").unwrap();
    dictation.push(SPEECH, kennedy(), None).unwrap();
    let started = Instant::now();
    dictation.cancel();
    assert_eq!(dictation.finish().await.unwrap_err(), Error::Cancelled);
    assert!(started.elapsed() < Duration::from_millis(200), "{:?}", started.elapsed());
}

#[tokio::test(flavor = "multi_thread")]
async fn quitting_frees_the_model_and_keeps_the_recording() {
    let _one = ONE.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let models = models().await;
    let engine = Whisper::new(models.clone());
    let voice = Voice::with(dir.path().into(), models.clone(), engine.clone());
    let id = voice.meetings.start(Options { language: "en".into(), ..Options::default() }).unwrap().id;
    let long = kennedy().repeat(4);
    long.chunks(320_000).for_each(|b| drop(voice.meetings.append(&id, Speaker::You, SPEECH, b, None).unwrap()));
    let dictation = voice.dictate(None, "en").unwrap();
    dictation.push(SPEECH, kennedy(), None).unwrap();
    let clip = tokio::spawn({
        let voice = voice.clone();
        // Eleven minutes, so that a small model on a fast Mac is still at it when Mercury closes.
        async move { voice.transcribe(None, "en", SPEECH.decode(&kennedy().repeat(60)).unwrap()).await }
    });
    common::eventually("the model to be loaded", || !engine.release(Duration::from_secs(60)));
    tokio::time::sleep(Duration::from_millis(500)).await;

    let closing = voice.clone();
    tokio::task::spawn_blocking(move || closing.close()).await.unwrap();
    assert!(engine.release(Duration::from_secs(60)), "the model is still in memory");
    assert_eq!(clip.await.unwrap().unwrap_err(), Error::Cancelled);
    assert!(voice.transcribe(None, "en", vec![0.5; 32_000]).await.is_err(), "nothing starts after closing");

    let next = Voice::with(dir.path().into(), models.clone(), Whisper::new(models));
    common::eventually("the old worker to leave", || next.meetings.get(&id).unwrap().0.status == Status::Interrupted);
    assert_eq!(next.meetings.get(&id).unwrap().0.recorded, 44_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_meeting_becomes_a_transcript_with_both_sides_in_order() {
    let _one = ONE.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let engine: Arc<dyn Engine> = Whisper::new(models().await);
    let meetings = Meetings::new(dir.path(), engine, Arc::new(|_| {}));
    let options = Options { title: "Address".into(), keep_audio: false, language: "en".into(), ..Options::default() };
    let id = meetings.start(options).unwrap().id;
    // One person says the first sentence, the other one answers, then the first continues.
    let silence = |seconds: f64| vec![0u8; (seconds * 16_000.0) as usize * 2];
    let you = [part(0.0, 3.2), &silence(4.6), part(7.8, 11.0)].concat();
    let others = [&silence(3.2)[..], part(3.2, 7.8), &silence(3.2)].concat();
    for (you, others) in you.chunks(8_000).zip(others.chunks(8_000)) {
        meetings.append(&id, Speaker::You, SPEECH, you, None).unwrap();
        meetings.append(&id, Speaker::Others, SPEECH, others, None).unwrap();
    }
    meetings.stop(&id).unwrap();
    common::eventually("the transcript", || meetings.get(&id).unwrap().0.status == Status::Done);
    let (state, lines) = meetings.get(&id).unwrap();
    let text = transcript(&lines);
    let paragraphs: Vec<&str> = text.lines().collect();
    assert_eq!(paragraphs.len(), 3, "{text}");
    assert!(paragraphs[0].starts_with("You: ") && plain(paragraphs[0]).contains("fellow americans"), "{text}");
    assert!(paragraphs[1].starts_with("Others: ") && plain(paragraphs[1]).contains(WORDS), "{text}");
    assert!(paragraphs[2].starts_with("You: ") && plain(paragraphs[2]).contains("for your country"), "{text}");
    assert_eq!((state.recorded / 1000, state.audio_bytes), (11, 0));
    assert!(!dir.path().join(&id).join("you.pcm").exists());
}
