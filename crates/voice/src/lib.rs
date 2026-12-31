//! On-device speech recognition and meeting recordings. Audio never leaves this computer.
#![forbid(unsafe_code)]

pub mod audio;
pub mod dictation;
pub mod engine;
pub mod error;
pub mod kept;
pub mod meeting;
pub mod measure;
pub mod models;
pub mod recorder;
pub mod split;
pub mod tinyasr;
pub mod words;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;

pub use audio::{Format, Shape};
pub use dictation::{Dictation, Heard};
pub use engine::{Engine, Recognizer, Span, Whisper};
pub use error::{Error, Result};
pub use meeting::{Details, Event, Line, Meetings, Options, Silenced, Speaker, State, merge, transcript};
pub use models::Models;
pub use recorder::Recorder;
pub use tokio_util::sync::CancellationToken;

/// Everything the application needs, in one folder. Opening it reads and writes nothing.
pub struct Voice {
    pub models: Arc<Models>,
    pub meetings: Arc<Meetings>,
    pub events: broadcast::Sender<Event>,
    /// The person's own words, used by meetings and dictation.
    pub words: Arc<words::Own>,
    /// Recording with the computer's own microphone and sound, without a window.
    pub recorder: Arc<Recorder>,
    engine: Arc<dyn Engine>,
    dictation: Mutex<Option<Arc<Dictation>>>,
}

impl Voice {
    pub fn open(dir: impl Into<PathBuf>) -> Arc<Self> {
        let dir = dir.into();
        let models = Models::new(dir.join("models"));
        let engine = tinyasr::Speech::new(models.clone());
        Self::with(dir, models, engine)
    }

    pub fn with(dir: PathBuf, models: Arc<Models>, engine: Arc<dyn Engine>) -> Arc<Self> {
        let events = broadcast::channel(256).0;
        let sender = events.clone();
        let notify = Arc::new(move |event| {
            let _ = sender.send(event);
        });
        let words = Arc::new(words::Own::new(dir.join("words.json")));
        let engine: Arc<dyn Engine> = Arc::new(words::Worded::new(engine, words.clone()));
        let meetings = Meetings::new(dir.join("recordings"), engine.clone(), notify);
        let recorder = Recorder::new(meetings.clone(), dir.join("recorder.json"));
        Arc::new(Self { models, meetings, events, words, recorder, engine, dictation: Mutex::default() })
    }

    /// Words in a finished clip. Dropping the future stops the work.
    pub async fn transcribe(&self, model: Option<&str>, language: &str, audio: Vec<f32>) -> Result<Vec<Span>> {
        engine::check_language(language)?;
        let model = self.engine.choose(model, language)?;
        meeting::check_spoken(&*self.engine, &model, language)?;
        engine::transcribe(self.engine.clone(), model, language.into(), audio).await
    }

    /// Starts listening. A dictation that was still running is cancelled.
    pub fn dictate(&self, model: Option<&str>, language: &str) -> Result<Arc<Dictation>> {
        let next = Arc::new(Dictation::start(self.engine.clone(), model, language)?);
        if let Some(last) = self.dictation.lock().expect("dictation").replace(next.clone()) {
            last.cancel();
        }
        Ok(next)
    }

    /// Call this before Mercury quits. whisper.cpp ends a Mac app with a crash if a model is still in memory then.
    /// A recording under way stays on disk and can be recovered after the next start.
    pub fn close(&self) {
        if let Some(dictation) = self.dictation.lock().expect("dictation").take() {
            dictation.cancel();
        }
        self.recorder.close();
        self.meetings.close();
        self.engine.close();
    }

    pub fn dictation(&self, id: &str) -> Result<Arc<Dictation>> {
        let current = self.dictation.lock().expect("dictation").clone();
        current.filter(|d| d.heard().id == id).ok_or_else(|| Error::Missing("This dictation has ended.".into()))
    }
}
