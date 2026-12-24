//! A note read aloud by a voice of this computer, with pause and stop. The words go to that voice
//! and nowhere else.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::State;
use rusqlite::OptionalExtension;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{CrewState, Mouth, lock, speakable};
use crate::crew::{Body, Reply};

/// About an hour of listening.
const LONGEST: usize = 60_000;
/// A voice of the Mac does not say that it is speaking at once. It gets this long to begin.
const BEGINS: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Reader(Mutex<Option<Reading>>);

struct Reading {
    mouth: Box<dyn Mouth>,
    paused: bool,
    since: Instant,
    /// It has been seen speaking.
    began: bool,
}

impl Reader {
    /// Silent at once.
    pub(super) fn stop(&self) {
        if let Some(mut reading) = lock(&self.0).take() {
            reading.mouth.stop();
        }
    }

    /// Where the voice stands. One that has said everything is let go.
    fn stands(&self) -> Value {
        let mut held = lock(&self.0);
        let ended = held.as_mut().is_some_and(|reading| {
            if reading.paused {
                return false;
            }
            let speaking = reading.mouth.speaking();
            reading.began |= speaking;
            !speaking && (reading.began || reading.since.elapsed() >= BEGINS)
        });
        if ended {
            *held = None;
        }
        json!({"available": true, "reading": held.is_some(), "paused": held.as_ref().is_some_and(|r| r.paused)})
    }

    fn pause(&self, paused: bool) {
        if let Some(reading) = lock(&self.0).as_mut() {
            if paused { reading.mouth.pause() } else { reading.mouth.resume() }
            reading.paused = paused;
        }
    }
}

/// The voice and speed the person chose for talking.
fn chosen(state: &crate::crew::Inner) -> crew_core::Result<(String, u32)> {
    let prefs: Option<String> = state.store.read(|db| {
        Ok(db.query_row("SELECT prefs FROM accounts WHERE address=?", [&state.actor], |r| r.get(0)).optional()?)
    })?;
    let prefs: Value = prefs.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    let voice = prefs["talkVoice"].as_str().unwrap_or_default().to_string();
    Ok((voice, prefs["talkSpeed"].as_u64().map_or(100, |speed| speed as u32)))
}

pub(super) async fn show(State(state): State<CrewState>) -> Reply {
    state
        .run(|s| Ok(Json(if s.talk.device().is_ok() { s.talk.reading.stands() } else { json!({"available": false}) })))
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Step {
    Start,
    Pause,
    Resume,
    Stop,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    step: Step,
    #[serde(default)]
    text: String,
}

pub(super) async fn change(State(state): State<CrewState>, Body(wanted): Body<Change>) -> Reply {
    state
        .run(move |s| {
            let reader = &s.talk.reading;
            match wanted.step {
                Step::Stop => reader.stop(),
                Step::Pause => reader.pause(true),
                Step::Resume => reader.pause(false),
                Step::Start => {
                    let device = s.talk.device()?;
                    if lock(&s.talk.live).is_some() {
                        return Err(crew_core::Error::new(409, "Mercury is listening. End the conversation first."));
                    }
                    let text: String = wanted.text.chars().take(LONGEST).collect();
                    let words = speakable::sentences(&text, true).join(" ");
                    if words.is_empty() {
                        return Err(crew_core::Error::new(422, "There is nothing here to read aloud."));
                    }
                    let (voice, speed) = chosen(s)?;
                    reader.stop();
                    let mut mouth = device.mouth().map_err(|why| crew_core::Error::new(422, why))?;
                    mouth.say(&words, &voice, speed);
                    *lock(&reader.0) = Some(Reading { mouth, paused: false, since: Instant::now(), began: false });
                }
            }
            Ok(Json(reader.stands()))
        })
        .await
}
