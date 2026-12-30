//! Speech recognition in this process. Every call happens on a worker thread.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

use crate::audio::RATE;
use crate::error::{Error, Result};
use crate::models::Models;
use crate::split::{DICTATION, Splitter};

/// Words and when they were said, in milliseconds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start: u64,
    pub end: u64,
    pub text: String,
}

pub fn join(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ")
}

/// `auto`, or a language code such as `fr`.
pub fn check_language(code: &str) -> Result<()> {
    let known = code == "auto"
        || (code.bytes().all(|b| b.is_ascii_lowercase())
            && code.len() < 4
            && (whisper_rs::get_lang_id(code).is_some() || crate::tinyasr::is_language(code)));
    if known { Ok(()) } else { Err(Error::Invalid("Choose a language the speech model knows, or auto.".into())) }
}

/// One listener. Created, used and dropped on the same thread.
pub trait Recognizer {
    /// Up to 30 seconds of 16 kHz audio. `draft` trades accuracy for speed.
    fn hear(&mut self, audio: &[f32], draft: bool) -> Result<Vec<Span>>;
    /// Names and words that are likely to be said, so that they are spelled that way.
    fn expect(&mut self, _words: &str) {}
}

pub trait Engine: Send + Sync {
    /// The model to use: the one asked for, or the best one installed that reads `language`.
    fn choose(&self, model: Option<&str>, language: &str) -> Result<String>;
    /// Loads the model if needed. Stops early when `stop` is cancelled.
    fn open(&self, model: &str, language: &str, stop: CancellationToken) -> Result<Box<dyn Recognizer>>;
    /// Stops everything and frees the model. Nothing can be opened afterwards.
    fn close(&self) {}
    /// Whether the model writes English whatever is spoken.
    fn english_only(&self, _model: &str) -> bool {
        false
    }
}

/// An unused model leaves memory after this long.
const IDLE: Duration = Duration::from_secs(300);

struct Loaded {
    path: PathBuf,
    context: Arc<WhisperContext>,
    used: Instant,
}

pub struct Whisper {
    models: Arc<Models>,
    loaded: Mutex<Option<Loaded>>,
    /// Dictation and a meeting take turns. Together they would only slow each other down.
    turn: Arc<Mutex<()>>,
    quit: CancellationToken,
    me: Weak<Self>,
}

impl Whisper {
    pub fn new(models: Arc<Models>) -> Arc<Self> {
        // Without this whisper.cpp writes to the terminal.
        whisper_rs::install_logging_hooks();
        Arc::new_cyclic(|me| Self {
            models,
            loaded: Mutex::default(),
            turn: Arc::default(),
            quit: CancellationToken::new(),
            me: me.clone(),
        })
    }

    fn context(&self, path: PathBuf) -> Result<Arc<WhisperContext>> {
        let mut loaded = self.loaded.lock().expect("model");
        if self.quit.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if let Some(current) = loaded.as_mut().filter(|l| l.path == path) {
            current.used = Instant::now();
            return Ok(current.context.clone());
        }
        // Free the old model first. Two large ones may not fit.
        let watched = loaded.take().is_some();
        let mut parameters = WhisperContextParameters::new();
        parameters.flash_attn(true);
        let context = WhisperContext::new_with_params(&path, parameters)
            .map_err(|_| Error::Failed("The speech model could not be loaded. Delete it and download it again.".into()))?;
        let context = Arc::new(context);
        *loaded = Some(Loaded { path, context: context.clone(), used: Instant::now() });
        if !watched {
            let me = self.me.clone();
            std::thread::Builder::new()
                .name("voice-idle".into())
                .spawn(move || {
                    loop {
                        std::thread::sleep(Duration::from_secs(30));
                        if me.upgrade().is_none_or(|engine| engine.release(IDLE)) {
                            return;
                        }
                    }
                })
                .map_err(|e| Error::io("The speech engine could not start", e))?;
        }
        Ok(context)
    }

    /// Frees a model nobody used for `idle`. True when none is left in memory.
    pub fn release(&self, idle: Duration) -> bool {
        let mut loaded = self.loaded.lock().expect("model");
        if let Some(current) = loaded.as_mut() {
            if Arc::strong_count(&current.context) > 1 {
                current.used = Instant::now();
            } else if current.used.elapsed() >= idle {
                *loaded = None;
            }
        }
        loaded.is_none()
    }
}

impl Engine for Whisper {
    fn choose(&self, model: Option<&str>, language: &str) -> Result<String> {
        self.models.choose(model, language)
    }

    fn english_only(&self, model: &str) -> bool {
        self.models.english_only(model)
    }

    fn open(&self, model: &str, language: &str, stop: CancellationToken) -> Result<Box<dyn Recognizer>> {
        let context = self.context(self.models.path(model)?)?;
        if stop.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let language = match whisper_rs::get_lang_id(language).filter(|_| context.is_multilingual()) {
            Some(id) => whisper_rs::get_lang_str(id),
            None if context.is_multilingual() => Some("auto"),
            None => Some("en"),
        };
        let state = context.create_state().map_err(|_| Error::Failed("Not enough memory for this speech model.".into()))?;
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        // Waiting threads spin, so more of them than free cores makes everything slower.
        let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4));
        params.set_n_threads(threads as i32);
        params.set_language(language);
        params.set_suppress_nst(true);
        params.set_print_progress(false);
        params.set_print_timestamps(false);
        let (token, quit) = (stop.clone(), self.quit.clone());
        // The boxed type is required. whisper-rs reads any other closure type through the wrong pointer.
        let abort: Box<dyn FnMut() -> bool> = Box::new(move || token.is_cancelled() || quit.is_cancelled());
        params.set_abort_callback_safe::<_, Box<dyn FnMut() -> bool>>(abort);
        let (turn, quit) = (self.turn.clone(), self.quit.clone());
        Ok(Box::new(Listener { state, params, stop, quit, turn, _context: context }))
    }

    fn close(&self) {
        self.quit.cancel();
        let started = Instant::now();
        // whisper.cpp does not stop in the middle of an encoder pass, which takes a second or two on a Mac.
        while !self.release(Duration::ZERO) && started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

struct Listener {
    state: WhisperState,
    /// Built once and copied per call, because whisper-rs never frees the language and callback it holds.
    params: FullParams<'static, 'static>,
    stop: CancellationToken,
    quit: CancellationToken,
    turn: Arc<Mutex<()>>,
    _context: Arc<WhisperContext>,
}

impl Listener {
    fn cancelled(&self) -> bool {
        self.stop.is_cancelled() || self.quit.is_cancelled()
    }
}

impl Recognizer for Listener {
    fn expect(&mut self, words: &str) {
        self.params.set_initial_prompt(&words.replace('\0', " "));
    }

    fn hear(&mut self, audio: &[f32], draft: bool) -> Result<Vec<Span>> {
        let mut params = self.params.clone();
        if draft {
            params.set_temperature_inc(0.0);
            params.set_single_segment(true);
        }
        // Very short clips are ignored by the recognizer, so they are followed by silence.
        let mut padded = audio.to_vec();
        padded.resize(audio.len().max(RATE as usize * 5 / 4), 0.0);
        let turn = self.turn.lock().expect("turn");
        let result = if self.cancelled() { Ok(()) } else { self.state.full(params, &padded) };
        drop(turn);
        if self.cancelled() {
            return Err(Error::Cancelled);
        }
        result.map_err(|_| Error::Failed("The speech model could not read this audio.".into()))?;
        let most = audio.len() as u64 * 1000 / u64::from(RATE);
        let mut spans = vec![];
        for segment in self.state.as_iter() {
            let text = segment.to_str_lossy().unwrap_or_default().trim().to_string();
            if text.is_empty() || annotation(&text) {
                continue;
            }
            let start = (segment.start_timestamp().max(0) as u64 * 10).min(most);
            spans.push(Span { start, end: (segment.end_timestamp().max(0) as u64 * 10).clamp(start, most), text });
        }
        Ok(spans)
    }
}

/// `[MUSIC]` or `(applause)`: the model describing a sound instead of writing words.
fn annotation(text: &str) -> bool {
    (text.starts_with('[') && text.ends_with(']')) || (text.starts_with('(') && text.ends_with(')'))
}

/// Everything said in a clip of any length, on a thread of its own. Dropping the future stops the work.
pub async fn transcribe(engine: Arc<dyn Engine>, model: String, language: String, audio: Vec<f32>) -> Result<Vec<Span>> {
    let stop = CancellationToken::new();
    let _guard = stop.clone().drop_guard();
    let (send, receive) = tokio::sync::oneshot::channel();
    spawn("voice-clip", move || {
        let work = || -> Result<Vec<Span>> {
            let mut splitter = Splitter::new(DICTATION, 0);
            let mut pieces = splitter.push(&audio);
            pieces.extend(splitter.finish());
            if pieces.is_empty() {
                return Ok(vec![]);
            }
            let mut listener = engine.open(&model, &language, stop)?;
            let mut spans = vec![];
            for piece in pieces {
                let offset = piece.start * 1000 / u64::from(RATE);
                let heard = listener.hear(&piece.audio, false)?;
                spans.extend(heard.into_iter().map(|s| Span { start: s.start + offset, end: s.end + offset, ..s }));
            }
            Ok(spans)
        };
        let _ = send.send(work());
    })?;
    receive.await.unwrap_or_else(|_| Err(Error::Failed("The speech engine stopped unexpectedly.".into())))
}

pub(crate) fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> Result<()> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(work)
        .map(drop)
        .map_err(|e| Error::io("The speech engine could not start", e))
}
