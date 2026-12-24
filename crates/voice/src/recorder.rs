//! A recording made by Mercury itself, so that it does not depend on a window: a reload or a closed
//! window changes nothing. The app supplies the microphone and the sound of the computer.

use std::any::Any;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::audio::{Format, Shape};
use crate::error::{Error, Result};
use crate::meeting::{Meetings, Silenced, Speaker, State};
pub use crate::meeting::{Options, Status};

/// What a source gives: sound with one channel, or word that it stopped.
pub enum Sound {
    Samples { rate: u32, samples: Vec<f32> },
    Lost,
}

pub type Sink = Arc<dyn Fn(Sound) + Send + Sync>;
/// A source that is open. Dropping it lets go of it. It stays on the thread that opened it.
pub type Capture = Box<dyn Any>;

pub trait Device: Send + Sync {
    fn microphone(&self, sink: Sink) -> std::result::Result<Capture, String>;
    /// The sound the computer plays.
    fn computer(&self, sink: Sink) -> std::result::Result<Capture, String>;
}

/// Why this person may not record now.
pub type Allowed = Arc<dyn Fn() -> std::result::Result<(), String> + Send + Sync>;

/// How long a lost microphone is waited for.
#[derive(Clone, Copy)]
pub struct Patience {
    pub retry: Duration,
    pub give_up: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self { retry: Duration::from_secs(2), give_up: Duration::from_secs(120) }
    }
}

/// What a window, the menu bar or the notch needs to know.
#[derive(Debug, Serialize)]
pub struct Recording {
    /// This copy of Mercury can record by itself.
    pub available: bool,
    /// The recording it makes now.
    pub meeting: Option<State>,
    /// The sound of the computer is recorded too.
    pub computer: bool,
    pub warnings: Vec<String>,
}

/// The choices of the last recording, for one that starts without a window.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Last {
    model: Option<String>,
    language: Option<String>,
}

enum Message {
    Sound(Speaker, Sound),
    Stop,
}

#[derive(Default)]
struct Heard {
    computer: bool,
    /// About the microphone and about the computer.
    warnings: [Option<String>; 2],
}

struct Current {
    id: String,
    send: Sender<Message>,
    thread: JoinHandle<()>,
    heard: Arc<Mutex<Heard>>,
}

pub struct Recorder {
    meetings: Arc<Meetings>,
    last: PathBuf,
    device: OnceLock<Arc<dyn Device>>,
    allowed: OnceLock<Allowed>,
    patience: OnceLock<Patience>,
    current: Mutex<Option<Current>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

const ONLY_MICROPHONE: &str = "Only your microphone is being recorded";

impl Recorder {
    pub(crate) fn new(meetings: Arc<Meetings>, last: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            meetings,
            last,
            device: OnceLock::new(),
            allowed: OnceLock::new(),
            patience: OnceLock::new(),
            current: Mutex::default(),
        })
    }

    pub fn device_is(&self, device: Arc<dyn Device>) {
        let _ = self.device.set(device);
    }

    pub fn allowed_is(&self, allowed: Allowed) {
        let _ = self.allowed.set(allowed);
    }

    pub fn patience_is(&self, patience: Patience) {
        let _ = self.patience.set(patience);
    }

    /// The recording under way, if this made it.
    fn running(current: &Option<Current>, meetings: &Meetings) -> Option<State> {
        let state = meetings.state(&current.as_ref()?.id).ok()?;
        matches!(state.status, Status::Recording | Status::Paused).then_some(state)
    }

    /// Never waits: the menu bar asks on the thread that draws. While a recording is being started,
    /// there is none yet.
    pub fn status(&self) -> Recording {
        let current = match self.current.try_lock() {
            Ok(current) => current,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => {
                return Recording { available: self.device.get().is_some(), meeting: None, computer: false, warnings: vec![] };
            }
        };
        let meeting = Self::running(&current, &self.meetings);
        let heard = current.as_ref().filter(|_| meeting.is_some()).map(|c| locked(&c.heard));
        Recording {
            available: self.device.get().is_some(),
            computer: heard.as_ref().is_some_and(|h| h.computer),
            warnings: heard.map_or_else(Vec::new, |h| h.warnings.iter().flatten().cloned().collect()),
            meeting,
        }
    }

    /// Starts listening. A second press while it records changes nothing.
    pub fn start(&self, mut options: Options) -> Result<State> {
        let mut current = locked(&self.current);
        if let Some(state) = Self::running(&current, &self.meetings) {
            return Ok(state);
        }
        let device = self.device.get().cloned().ok_or_else(|| Error::Conflict("This computer cannot record from here.".into()))?;
        if !options.consent {
            return Err(Error::Invalid("Say that everyone in the meeting knows it is being recorded.".into()));
        }
        if let Some(allowed) = self.allowed.get() {
            allowed().map_err(Error::Conflict)?;
        }
        if options.as_before {
            let last: Last = std::fs::read(&self.last).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            options.language = last.language.unwrap_or(options.language);
            // A model that was deleted since is left out, and the best one there is takes its place.
            options.model = last.model.filter(|model| self.meetings.can_use(model, &options.language));
        }
        // What was asked for, so that "automatic" stays automatic the next time.
        let chosen = Last { model: options.model.clone(), language: Some(options.language.clone()) };
        let state = self.meetings.start(options)?;
        let (send, receive) = mpsc::channel();
        let (opened, open) = mpsc::channel();
        let heard = Arc::new(Mutex::new(Heard::default()));
        let worker = Worker {
            meetings: self.meetings.clone(),
            id: state.id.clone(),
            device,
            send: send.clone(),
            heard: heard.clone(),
            patience: self.patience.get().copied().unwrap_or_default(),
        };
        let thread = std::thread::Builder::new()
            .name("voice-recorder".into())
            .spawn(move || worker.run(&receive, &opened))
            .map_err(|e| Error::io("The recording could not be started", e));
        let started = thread.and_then(|thread| match open.recv() {
            Ok(Ok(())) => Ok(thread),
            Ok(Err(why)) => Err(Error::Failed(why)),
            Err(_) => Err(Error::Failed("The microphone could not be opened.".into())),
        });
        let thread = match started {
            Ok(thread) => thread,
            Err(error) => {
                // Nothing was heard, so nothing is left behind.
                let _ = self.meetings.delete(&state.id);
                return Err(error);
            }
        };
        if let Ok(bytes) = serde_json::to_vec(&chosen) {
            let _ = std::fs::write(&self.last, bytes);
        }
        *current = Some(Current { id: state.id.clone(), send, thread, heard });
        Ok(state)
    }

    fn id(&self) -> Result<String> {
        let current = locked(&self.current);
        Self::running(&current, &self.meetings).map(|s| s.id).ok_or_else(|| Error::Conflict("Nothing is being recorded.".into()))
    }

    pub fn pause(&self) -> Result<State> {
        self.meetings.pause(&self.id()?)
    }

    pub fn resume(&self) -> Result<State> {
        self.meetings.resume(&self.id()?)
    }

    /// Lets go of the microphone and ends the recording.
    pub fn stop(&self) -> Result<State> {
        let id = self.id()?;
        self.close();
        self.meetings.stop(&id)
    }

    /// Lets go of the microphone and leaves the recording as it is.
    pub fn close(&self) {
        if let Some(current) = locked(&self.current).take() {
            let _ = current.send.send(Message::Stop);
            let _ = current.thread.join();
        }
    }
}

struct Worker {
    meetings: Arc<Meetings>,
    id: String,
    device: Arc<dyn Device>,
    send: Sender<Message>,
    heard: Arc<Mutex<Heard>>,
    patience: Patience,
}

impl Worker {
    fn sink(&self, speaker: Speaker) -> Sink {
        let send = Mutex::new(self.send.clone());
        Arc::new(move |sound| {
            let _ = locked(&send).send(Message::Sound(speaker, sound));
        })
    }

    fn warn(&self, side: usize, warning: Option<String>) {
        locked(&self.heard).warnings[side] = warning;
    }

    fn run(self, receive: &Receiver<Message>, opened: &Sender<std::result::Result<(), String>>) {
        let mut microphone = match self.device.microphone(self.sink(Speaker::You)) {
            Ok(capture) => Some(capture),
            Err(why) => return drop(opened.send(Err(why))),
        };
        let mut computer = match self.device.computer(self.sink(Speaker::Others)) {
            Ok(capture) => {
                locked(&self.heard).computer = true;
                Some(capture)
            }
            Err(why) => {
                self.warn(1, Some(format!("{ONLY_MICROPHONE}: {why}")));
                None
            }
        };
        let _ = opened.send(Ok(()));
        // Milliseconds of recording that each side has given.
        let mut clock = [0f64; 2];
        let mut lost: Option<(Instant, Instant)> = None;
        loop {
            match receive.recv_timeout(Duration::from_millis(200)) {
                Ok(Message::Sound(speaker, Sound::Samples { rate, samples })) => {
                    let side = speaker as usize;
                    if rate == 0 || (speaker == Speaker::You && lost.is_some()) {
                        continue;
                    }
                    // What the computer plays is put where the microphone is, when it fell behind.
                    if speaker == Speaker::Others && clock[0] - clock[1] > 500.0 {
                        clock[1] = clock[0];
                    }
                    let bytes: Vec<u8> =
                        samples.iter().flat_map(|x| ((x * 32_767.0).clamp(-32_768.0, 32_767.0) as i16).to_le_bytes()).collect();
                    let shape = Shape { rate, channels: 1, format: Format::S16 };
                    match self.meetings.append(&self.id, speaker, shape, &bytes, Some(clock[side] as u64)) {
                        Ok(state) if state.status == Status::Recording => {
                            clock[side] += samples.len() as f64 * 1000.0 / f64::from(rate);
                        }
                        Ok(state) if state.status == Status::Paused => {}
                        // It ended: by silence, by a full disk, or because it was stopped or deleted elsewhere.
                        _ => break,
                    }
                }
                Ok(Message::Sound(Speaker::You, Sound::Lost)) => {
                    microphone = None;
                    lost = Some((Instant::now(), Instant::now()));
                    self.warn(0, Some("The microphone stopped. Mercury is trying to get it back.".into()));
                }
                Ok(Message::Sound(Speaker::Others, Sound::Lost)) => {
                    computer = None;
                    locked(&self.heard).computer = false;
                    self.warn(1, Some(format!("{ONLY_MICROPHONE} now: the computer sound stopped.")));
                }
                Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            let Ok(state) = self.meetings.state(&self.id) else { break };
            if !matches!(state.status, Status::Recording | Status::Paused) {
                break;
            }
            let Some((since, tried)) = lost else { continue };
            if since.elapsed() >= self.patience.give_up {
                let _ = self.meetings.stop(&self.id);
                break;
            }
            if tried.elapsed() >= self.patience.retry {
                lost = Some((since, Instant::now()));
                if let Ok(capture) = self.device.microphone(self.sink(Speaker::You)) {
                    microphone = Some(capture);
                    lost = None;
                    self.warn(0, None);
                    let _ = self.meetings.gap(&self.id, since.elapsed().as_secs(), Silenced::Microphone);
                    if state.status == Status::Recording {
                        clock[0] += since.elapsed().as_secs_f64() * 1000.0;
                    }
                }
            }
        }
        drop((microphone, computer));
    }
}
