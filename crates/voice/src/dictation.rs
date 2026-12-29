//! Live dictation: a draft while someone speaks and the final words after each pause.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::audio::{RATE, Resampler, Shape, unheard};
use crate::engine::{Engine, check_language, join, spawn};
use crate::error::{Error, Result};
use crate::split::{DICTATION, Splitter, level};

/// Audio that may wait for a slow model.
const BACKLOG: usize = 180 * RATE as usize;
/// New audio that is worth another draft.
const DRAFT: usize = RATE as usize / 2;
/// A window that stopped sending has gone away.
const ABANDONED: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Listening,
    Finishing,
    Done,
    Cancelled,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
pub struct Heard {
    pub id: String,
    pub status: Phase,
    /// Words that will not change any more.
    pub text: String,
    /// A guess at the sentence being spoken.
    pub draft: String,
    /// Loudness from 0 to 1.
    pub level: f32,
    pub error: Option<String>,
}

struct Input {
    resampler: Option<(u32, Resampler)>,
    waiting: Vec<f32>,
    /// Where the next audio is expected, in milliseconds.
    next: f64,
    ended: bool,
    last: Instant,
}

struct Shared {
    input: Mutex<Input>,
    wake: Condvar,
    stop: CancellationToken,
    heard: watch::Sender<Heard>,
}

/// Dropping it cancels the work.
pub struct Dictation {
    shared: Arc<Shared>,
}

impl Drop for Dictation {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Dictation {
    pub fn start(engine: Arc<dyn Engine>, model: Option<&str>, language: &str) -> Result<Self> {
        check_language(language)?;
        let model = engine.choose(model, language)?;
        let heard = Heard {
            id: uuid::Uuid::new_v4().simple().to_string(),
            status: Phase::Listening,
            text: String::new(),
            draft: String::new(),
            level: 0.0,
            error: None,
        };
        let input = Input { resampler: None, waiting: vec![], next: 0.0, ended: false, last: Instant::now() };
        let shared = Arc::new(Shared {
            input: Mutex::new(input),
            wake: Condvar::new(),
            stop: CancellationToken::new(),
            heard: watch::Sender::new(heard),
        });
        let (worker, language) = (shared.clone(), language.to_string());
        spawn("voice-dictation", move || {
            let result = worker.listen(&*engine, &model, &language);
            worker.heard.send_modify(|heard| {
                heard.draft.clear();
                heard.level = 0.0;
                heard.status = match &result {
                    Ok(()) => Phase::Done,
                    Err(Error::Cancelled) => Phase::Cancelled,
                    Err(_) => Phase::Failed,
                };
                heard.error = result.err().filter(|e| *e != Error::Cancelled).map(|e| e.to_string());
            });
        })?;
        Ok(Self { shared })
    }

    pub fn heard(&self) -> Heard {
        self.shared.heard.borrow().clone()
    }

    /// Fires on every new draft, final sentence and change of status.
    pub fn watch(&self) -> watch::Receiver<Heard> {
        self.shared.heard.subscribe()
    }

    /// `at` is where this audio starts in milliseconds. It makes a repeated request harmless.
    pub fn push(&self, shape: Shape, bytes: &[u8], at: Option<u64>) -> Result<Heard> {
        let samples = shape.decode(bytes)?;
        let mut input = self.shared.input.lock().expect("dictation");
        let heard = self.heard();
        if input.ended || heard.status != Phase::Listening {
            return Err(Error::Conflict(heard.error.unwrap_or_else(|| "This dictation has ended.".into())));
        }
        let samples = at.map_or(&samples[..], |at| unheard(&samples, shape.rate, at as f64, input.next));
        if samples.is_empty() {
            return Ok(heard);
        }
        if input.waiting.len() > BACKLOG {
            return Err(Error::Conflict("This speech model is too slow for live dictation. Choose a smaller one.".into()));
        }
        if input.resampler.as_ref().is_none_or(|(rate, _)| *rate != shape.rate) {
            input.resampler = Some((shape.rate, Resampler::new(shape.rate)));
        }
        let audio = input.resampler.as_mut().expect("resampler").1.push(samples);
        input.waiting.extend(audio);
        // Sound that was lost on the way still counts, or a repeat after it would be heard twice.
        input.next = at.map_or(input.next, |at| input.next.max(at as f64));
        input.next += samples.len() as f64 * 1000.0 / f64::from(shape.rate);
        input.last = Instant::now();
        self.shared.wake.notify_all();
        drop(input);
        self.shared.heard.send_modify(|h| h.level = (1.0 + level(samples) / 60.0).clamp(0.0, 1.0));
        Ok(self.heard())
    }

    /// No more audio. Resolves with the complete text.
    pub async fn finish(&self) -> Result<Heard> {
        {
            let mut input = self.shared.input.lock().expect("dictation");
            if let Some((_, mut resampler)) = input.resampler.take() {
                input.waiting.extend(resampler.finish());
            }
            input.ended = true;
            self.shared.heard.send_if_modified(|heard| {
                let listening = heard.status == Phase::Listening;
                if listening {
                    heard.status = Phase::Finishing;
                }
                listening
            });
            self.shared.wake.notify_all();
        }
        let mut watch = self.watch();
        let last = watch.wait_for(|h| !matches!(h.status, Phase::Listening | Phase::Finishing)).await;
        let heard = last.map_err(|_| Error::Failed("The speech engine stopped unexpectedly.".into()))?.clone();
        match heard.status {
            Phase::Failed => Err(Error::Failed(heard.error.unwrap_or_default())),
            Phase::Cancelled => Err(Error::Cancelled),
            _ => Ok(heard),
        }
    }

    /// Returns at once. The words so far are kept in [`Dictation::heard`].
    pub fn cancel(&self) {
        self.shared.stop.cancel();
        self.shared.wake.notify_all();
        self.shared.heard.send_if_modified(|heard| {
            let running = matches!(heard.status, Phase::Listening | Phase::Finishing);
            if running {
                heard.status = Phase::Cancelled;
            }
            running
        });
    }
}

impl Shared {
    fn listen(&self, engine: &dyn Engine, model: &str, language: &str) -> Result<()> {
        let mut listener = engine.open(model, language, self.stop.clone())?;
        let mut splitter = Splitter::new(DICTATION, 0);
        let mut drafted = 0;
        loop {
            let (audio, ended) = self.next()?;
            let mut pieces = splitter.push(&audio);
            if ended {
                pieces.extend(splitter.finish());
            }
            for piece in pieces {
                let words = join(&listener.hear(&piece.audio, false)?);
                drafted = 0;
                self.say(|heard| {
                    if !heard.text.is_empty() && !words.is_empty() {
                        heard.text.push(' ');
                    }
                    heard.text.push_str(&words);
                    heard.draft.clear();
                })?;
            }
            if ended {
                return Ok(());
            }
            let Some(open) = splitter.open() else { continue };
            // Skip the draft when more audio is already waiting. It would be out of date.
            let behind = self.input.lock().expect("dictation").waiting.len() > 4 * DRAFT;
            if open.len() >= drafted + DRAFT && !behind {
                drafted = open.len();
                let words = join(&listener.hear(open, true)?);
                self.say(|heard| heard.draft = words)?;
            }
        }
    }

    fn say(&self, change: impl FnOnce(&mut Heard)) -> Result<()> {
        if self.stop.is_cancelled() {
            return Err(Error::Cancelled);
        }
        self.heard.send_modify(change);
        Ok(())
    }

    fn next(&self) -> Result<(Vec<f32>, bool)> {
        let mut input = self.input.lock().expect("dictation");
        loop {
            if self.stop.is_cancelled() || (!input.ended && input.last.elapsed() > ABANDONED) {
                return Err(Error::Cancelled);
            }
            if input.ended || input.waiting.len() >= RATE as usize / 10 {
                return Ok((std::mem::take(&mut input.waiting), input.ended));
            }
            input = self.wake.wait_timeout(input, Duration::from_secs(1)).expect("dictation").0;
        }
    }
}
