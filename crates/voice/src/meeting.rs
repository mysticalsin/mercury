//! Meeting recordings. Audio goes to disk as it arrives and the words follow at their own pace,
//! so memory use does not depend on the length of a meeting or the speed of the model.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::audio::{RATE, Resampler, Shape, unheard};
use crate::engine::{Engine, Recognizer, Span, check_language, spawn};
use crate::error::{Error, Result};
use crate::split::{Detector, FRAME, MEETING, ONSET, Piece, Splitter, level};

const PER_MS: u64 = RATE as u64 / 1000;
const DAY: u64 = 24 * 3600 * RATE as u64;
/// The most sound a power failure may cost.
const FLUSH: Duration = Duration::from_secs(5);
/// A wall clock that runs this far ahead between two looks means the computer slept.
const SLEPT: Duration = Duration::from_secs(30);
/// Below this much free room a recording may soon have nowhere to go.
const LOW_DISK: u64 = 2_000_000_000;
/// A side that was heard from and then stays silent this long is pointed out.
const QUIET: u64 = 30 * 1000;
/// How much new speech makes a new first version of the running sentence.
const DRAFT: u64 = 2 * RATE as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Speaker {
    /// The microphone.
    You,
    /// Whatever the computer plays.
    Others,
}

impl Speaker {
    const ALL: [Self; 2] = [Self::You, Self::Others];

    pub fn label(self) -> &'static str {
        match self {
            Self::You => "You",
            Self::Others => "Others",
        }
    }

    fn file(self) -> &'static str {
        match self {
            Self::You => "you.pcm",
            Self::Others => "others.pcm",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Options {
    pub title: String,
    /// The best installed model when missing.
    pub model: Option<String>,
    pub language: String,
    /// Milliseconds without a voice before the recording ends by itself. Null never ends it.
    pub stop_after_silence: Option<u64>,
    /// Keep the audio once the transcript is complete.
    pub keep_audio: bool,
    /// Who the person says is there, and for which department. Both go on the note.
    pub attendees: Vec<String>,
    pub department: Option<String>,
    /// The person said that everyone knows about the recording.
    pub consent: bool,
    /// Points the person wants to cover. Those still open at the end are the note's open questions.
    pub agenda: Vec<String>,
    /// Started with no window (menu bar, notch, shortcut), so with the choices of the last recording.
    /// A window says its own choices, and "automatic" there means automatic.
    #[serde(skip)]
    pub as_before: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            title: String::new(),
            model: None,
            language: "auto".into(),
            stop_after_silence: Some(10 * 60 * 1000),
            keep_audio: true,
            attendees: vec![],
            department: None,
            consent: false,
            agenda: vec![],
            as_before: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Recording,
    Paused,
    /// No longer listening. Words are still being written.
    Transcribing,
    Done,
    /// The transcript is incomplete. The audio is kept and [`Meetings::recover`] tries again.
    Failed,
    /// Mercury ended before the recording did. [`Meetings::recover`] finishes it.
    Interrupted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ending {
    Person,
    Silence,
    /// The audio could not be written.
    Disk,
}

/// What a person can still change about a recording before its note is made.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Details {
    pub title: Option<String>,
    pub attendees: Option<Vec<String>>,
    pub department: Option<String>,
    /// The points still open.
    pub agenda: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Silenced {
    Sleep,
    Microphone,
}

/// A stretch in which nothing could be heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gap {
    /// Milliseconds of recording before it.
    pub at: u64,
    pub seconds: u64,
    pub why: Silenced,
}

/// Everything a window needs to show a recording. Times are milliseconds of recorded audio, without pauses.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub id: String,
    pub title: String,
    pub model: String,
    pub language: String,
    pub status: Status,
    /// Unix milliseconds.
    pub started: u64,
    pub recorded: u64,
    pub transcribed: u64,
    /// Time since the last voice on either side.
    pub silent: u64,
    pub stop_after_silence: Option<u64>,
    pub keep_audio: bool,
    /// The person chose to keep the sound for some days, so it stays until the note is made and
    /// whoever makes it has sealed it.
    #[serde(default)]
    pub hold_audio: bool,
    /// Loudness from 0 to 1 of the microphone and of the computer.
    pub levels: [f32; 2],
    /// A side that sends sound in which nobody has been heard for half a minute.
    #[serde(default, skip_deserializing)]
    pub quiet: [bool; 2],
    pub lines: usize,
    /// Size of the recorded audio on disk. Zero after it was deleted.
    pub audio_bytes: u64,
    pub ended_by: Option<Ending>,
    pub error: Option<String>,
    #[serde(default)]
    pub attendees: Vec<String>,
    #[serde(default)]
    pub department: Option<String>,
    /// The vault folder that was open when it began. Recordings of earlier versions have none.
    #[serde(default)]
    pub folder: Option<String>,
    /// Unix milliseconds of the person's word that everyone knows.
    #[serde(default)]
    pub consent_at: Option<u64>,
    /// The meeting note that was made of it.
    #[serde(default)]
    pub note: Option<String>,
    /// Agenda points still open.
    #[serde(default)]
    pub agenda: Vec<String>,
    /// Mercury ended in the middle of it once.
    #[serde(default)]
    pub crashed: bool,
    #[serde(default)]
    pub gaps: Vec<Gap>,
    /// A first version of the sentence being said by each side. The final words replace it.
    #[serde(default, skip_deserializing)]
    pub drafts: [String; 2],
    #[serde(default, skip_deserializing)]
    pub low_disk: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Line {
    /// Order of arrival, which can differ from the order in time.
    pub seq: usize,
    pub speaker: Speaker,
    #[serde(flatten)]
    pub span: Span,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Event {
    Meeting(Box<State>),
    Line { meeting: String, line: Line },
}

/// Runs while the recording is locked, so it must return at once and never call [`Meetings`].
pub type Notify = Arc<dyn Fn(Event) + Send + Sync>;

/// A model that only knows English would write any other language as English nobody said.
pub(crate) fn check_spoken(engine: &dyn Engine, model: &str, language: &str) -> Result<()> {
    if language == "auto" && engine.english_only(model) {
        return Err(Error::Conflict(
            "Only an English speech model can be used, and it would write other languages as English nobody said. \
             Say that this is in English, or download a model that knows more languages."
                .into(),
        ));
    }
    Ok(())
}

/// Words that turn a sentence into its opposite. The window keeps the same list.
const NOT: [&str; 14] =
    ["not", "no", "never", "nor", "neither", "cannot", "t", "pas", "jamais", "non", "não", "nunca", "nicht", "kein"];

/// What the computer plays can reach the microphone too. That copy of a sentence is left out. A copy
/// is heard at the same time and in the same order, so an answer that borrows the words stays.
fn echo(line: &Line, lines: &[Line]) -> bool {
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
    };
    if line.speaker != Speaker::You {
        return false;
    }
    let nots = |words: &[String]| words.iter().filter(|w| NOT.contains(&w.as_str())).count();
    let mine = words(&line.span.text);
    // Two people can well say "yes" at once.
    mine.len() >= 3
        && lines.iter().any(|other| {
            let together = line.span.end.min(other.span.end).saturating_sub(line.span.start.max(other.span.start));
            let theirs = words(&other.span.text);
            // A recogniser may miss one word in ten of a copy. A short line has to match in every word.
            other.speaker == Speaker::Others
                && together * 2 >= line.span.end.saturating_sub(line.span.start)
                && mine.len() - in_order(&mine, &theirs) <= mine.len() / 10
                && nots(&mine) == nots(&theirs)
        })
}

/// How many words both have, in the same order.
fn in_order(a: &[String], b: &[String]) -> usize {
    let mut row = vec![0; b.len() + 1];
    for word in a {
        let mut before = 0;
        for (at, other) in b.iter().enumerate() {
            let above = row[at + 1];
            row[at + 1] = if word == other { before + 1 } else { above.max(row[at]) };
            before = above;
        }
    }
    row[b.len()]
}

/// Both sides in the order things were said.
pub fn merge(all: &[Line]) -> Vec<Line> {
    let mut lines: Vec<Line> = all.iter().filter(|line| !echo(line, all)).cloned().collect();
    lines.sort_by_key(|l| (l.span.start, l.speaker, l.seq));
    lines
}

/// `You: ...` and `Others: ...` paragraphs.
pub fn transcript(lines: &[Line]) -> String {
    let mut out = String::new();
    let mut last = None;
    for line in merge(lines) {
        if last == Some(line.speaker) {
            out.push(' ');
        } else {
            if last.is_some() {
                out.push('\n');
            }
            out.push_str(line.speaker.label());
            out.push_str(": ");
        }
        out.push_str(&line.span.text);
        last = Some(line.speaker);
    }
    out
}

/// One recognized piece. A single line of `transcript.jsonl`, so a crash loses all of it or none.
#[derive(Serialize, Deserialize)]
struct Record {
    speaker: Speaker,
    /// Samples of this side that are finished.
    through: u64,
    spans: Vec<Span>,
}

struct Track {
    file: File,
    samples: u64,
    input: Option<(u32, Resampler)>,
    /// Where the source's next audio is expected, in milliseconds.
    next: f64,
    detector: Detector,
    /// Voiced frames in a row.
    run: usize,
    rest: Vec<f32>,
    /// Samples the transcript already covers.
    through: u64,
    /// Position of the last voice on this side, in samples.
    heard: u64,
}

impl Track {
    fn open(dir: &Path, speaker: Speaker) -> std::io::Result<Self> {
        let file = OpenOptions::new().create(true).append(true).open(dir.join(speaker.file()))?;
        // A crash can leave half a sample behind.
        let samples = file.metadata()?.len() / 2;
        file.set_len(samples * 2)?;
        Ok(Self {
            file,
            samples,
            input: None,
            next: (samples / PER_MS) as f64,
            detector: Detector::default(),
            run: 0,
            rest: vec![],
            through: 0,
            heard: samples,
        })
    }

    fn write(&mut self, samples: &[f32]) -> std::io::Result<()> {
        let bytes: Vec<u8> =
            samples.iter().flat_map(|x| ((x * 32_767.0).clamp(-32_768.0, 32_767.0) as i16).to_le_bytes()).collect();
        if let Err(error) = self.file.write_all(&bytes) {
            let _ = self.file.set_len(self.samples * 2);
            return Err(error);
        }
        self.samples += samples.len() as u64;
        Ok(())
    }
}

struct Inner {
    state: State,
    lines: Vec<Line>,
    tracks: [Track; 2],
    clock: Duration,
    /// Set while recording.
    since: Option<Instant>,
    /// Position of the last voice, in samples.
    voice: u64,
    told: Option<Instant>,
    /// Tells a second process that this recording is alive. The system lets go of it after a crash.
    lock: Option<File>,
}

impl Inner {
    fn elapsed(&self) -> f64 {
        (self.clock + self.since.map_or(Duration::ZERO, |s| s.elapsed())).as_secs_f64() * 1000.0
    }

    /// Stops the clock.
    fn hold(&mut self) {
        if let Some(since) = self.since.take() {
            self.clock += since.elapsed();
        }
    }

    fn refresh(&mut self) {
        if matches!(self.state.status, Status::Done | Status::Failed) {
            return;
        }
        let samples = self.tracks.iter().map(|t| t.samples).max().unwrap_or(0);
        self.state.recorded = samples / PER_MS;
        self.state.lines = self.lines.len();
        self.state.audio_bytes = self.tracks.iter().map(|t| t.samples * 2).sum();
        if matches!(self.state.status, Status::Recording | Status::Paused) {
            // The clock covers a source that stopped sending anything at all.
            let now = self.state.recorded.max(self.elapsed() as u64);
            self.state.silent = now - self.voice / PER_MS;
            let recording = self.state.status == Status::Recording;
            self.state.quiet = [0, 1].map(|side| {
                let track = &self.tracks[side];
                recording && track.samples > 0 && now.saturating_sub(track.heard / PER_MS) >= QUIET
            });
        } else {
            self.state.levels = [0.0; 2];
            self.state.quiet = [false; 2];
        }
    }
}

struct Meeting {
    dir: PathBuf,
    inner: Mutex<Inner>,
    wake: Condvar,
    /// Cancelled when the recording is deleted or Mercury quits. Only sound that already arrived is written afterwards.
    gone: CancellationToken,
    notify: Notify,
    free: Option<Free>,
}

/// Bytes free on the disk of the recordings.
pub type Free = Arc<dyn Fn() -> Option<u64> + Send + Sync>;
/// The vault folder that is open now.
pub type Folder = Arc<dyn Fn() -> String + Send + Sync>;
pub type Keeps = Arc<dyn Fn() -> bool + Send + Sync>;

/// Seconds the computer slept between two looks at the wall clock.
pub fn slept(before: SystemTime, now: SystemTime) -> Option<u64> {
    now.duration_since(before).ok().filter(|gap| *gap > SLEPT).map(|gap| gap.as_secs())
}

fn unix_millis() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl Meeting {
    fn gap(&self, inner: &mut Inner, seconds: u64, why: Silenced) -> State {
        inner.refresh();
        let at = inner.state.recorded;
        inner.state.gaps.push(Gap { at, seconds, why });
        self.publish(inner)
    }

    fn check_disk(&self, inner: &mut Inner) {
        let low = self.free.as_ref().and_then(|free| free()).is_some_and(|free| free < LOW_DISK);
        if low != inner.state.low_disk {
            inner.state.low_disk = low;
            self.publish(inner);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().expect("meeting")
    }

    fn state(&self) -> State {
        let mut inner = self.lock();
        inner.refresh();
        inner.state.clone()
    }

    /// Saves and announces a change of status. An older state on disk does no harm: until the end every status there
    /// means that the recording can be recovered.
    fn publish(&self, inner: &mut Inner) -> State {
        inner.refresh();
        if !self.gone.is_cancelled() {
            if let Err(error) = save(&self.dir, &inner.state) {
                tracing::error!("meeting {}: {error}", inner.state.id);
            }
            (self.notify)(Event::Meeting(Box::new(inner.state.clone())));
        }
        inner.state.clone()
    }

    fn end(&self, inner: &mut Inner, by: Ending) -> State {
        for track in &mut inner.tracks {
            if let Some((_, mut resampler)) = track.input.take() {
                let _ = track.write(&resampler.finish());
            }
        }
        inner.refresh();
        inner.hold();
        inner.state.status = Status::Transcribing;
        inner.state.ended_by = Some(by);
        inner.state.drafts = Default::default();
        self.wake.notify_all();
        self.publish(inner)
    }

    fn end_if_silent(&self, inner: &mut Inner) {
        inner.refresh();
        let limit = inner.state.stop_after_silence.unwrap_or(u64::MAX);
        if inner.state.status == Status::Recording && inner.state.silent >= limit {
            self.end(inner, Ending::Silence);
        }
    }

    /// Lets go of the recording without finishing it.
    fn abandon(&self) {
        // Taking the lock first means no write is under way.
        let _inner = self.lock();
        self.gone.cancel();
        self.wake.notify_all();
    }

    /// `at` is where this audio starts in recorded milliseconds. Without it the arrival time decides.
    fn append(&self, speaker: Speaker, shape: Shape, bytes: &[u8], at: Option<u64>) -> Result<State> {
        let samples = shape.decode(bytes)?;
        let mut guard = self.lock();
        let inner = &mut *guard;
        match inner.state.status {
            Status::Recording => {}
            Status::Paused => {
                inner.refresh();
                return Ok(inner.state.clone());
            }
            _ => return Err(Error::Conflict("This recording has ended.".into())),
        }
        let mut samples = &samples[..];
        if let Some(at) = at {
            samples = unheard(samples, shape.rate, at as f64, inner.tracks[speaker as usize].next);
            if samples.is_empty() {
                inner.refresh();
                return Ok(inner.state.clone());
            }
        }
        let length = samples.len() as f64 * 1000.0 / f64::from(shape.rate);
        let start = at.map_or(inner.elapsed() - length, |at| at as f64);
        let track = &mut inner.tracks[speaker as usize];
        let gap = start - track.next;
        // Arrival times vary, except that nothing can delay the first sound of a source but the source itself.
        let slack = if at.is_some() || track.samples == 0 { 100.0 } else { 1_000.0 };
        let gap = if gap > slack { (gap * PER_MS as f64) as u64 } else { 0 };
        if track.samples.saturating_add(gap).saturating_add(samples.len() as u64) > DAY {
            return Err(Error::Invalid("A recording can be at most 24 hours long.".into()));
        }
        if track.input.as_ref().is_none_or(|(rate, _)| *rate != shape.rate) {
            track.input = Some((shape.rate, Resampler::new(shape.rate)));
        }
        let audio = track.input.as_mut().expect("resampler").1.push(samples);
        // Silence is a hole in the file, which takes no room on disk.
        let written = track.file.set_len((track.samples + gap) * 2).and_then(|()| {
            track.samples += gap;
            track.write(&audio)
        });
        if let Err(error) = written {
            inner.state.error = Some(format!("The recording stopped because the audio could not be saved: {error}."));
            return Ok(self.end(inner, Ending::Disk));
        }
        track.next += length + if gap > 0 { start - track.next } else { 0.0 };
        track.rest.extend_from_slice(&audio);
        let rest = std::mem::take(&mut track.rest);
        let mut at = track.samples - rest.len() as u64;
        let (frames, remainder) = rest.as_chunks::<FRAME>();
        track.rest = remainder.to_vec();
        for frame in frames {
            at += FRAME as u64;
            track.run = if track.detector.voiced(level(frame)) { track.run + 1 } else { 0 };
            if track.run >= ONSET {
                inner.voice = inner.voice.max(at);
                track.heard = track.heard.max(at);
            }
        }
        inner.state.levels[speaker as usize] = (1.0 + level(samples) / 60.0).clamp(0.0, 1.0);
        self.end_if_silent(inner);
        self.wake.notify_all();
        if inner.told.is_none_or(|t| t.elapsed() > Duration::from_millis(500)) {
            inner.told = Some(Instant::now());
            (self.notify)(Event::Meeting(Box::new(inner.state.clone())));
        }
        Ok(inner.state.clone())
    }

    fn pause(&self, pause: bool) -> Result<State> {
        let mut inner = self.lock();
        let (from, to) =
            if pause { (Status::Recording, Status::Paused) } else { (Status::Paused, Status::Recording) };
        if inner.state.status == to {
            inner.refresh();
            return Ok(inner.state.clone());
        }
        if inner.state.status != from {
            return Err(Error::Conflict("This recording has ended.".into()));
        }
        if pause {
            inner.hold();
        } else {
            inner.since = Some(Instant::now());
        }
        inner.state.status = to;
        Ok(self.publish(&mut inner))
    }

    /// Saves the outcome and lets go of the files. None when nobody wants it any more.
    fn close(&self, result: Result<()>) -> Option<State> {
        let mut inner = self.lock();
        if self.gone.is_cancelled() {
            return None;
        }
        inner.refresh();
        inner.state.status = Status::Done;
        inner.state.drafts = Default::default();
        let result = result.and_then(|()| {
            inner.state.transcribed = inner.state.recorded;
            save(&self.dir, &inner.state)?;
            // Only now can nothing need the audio again.
            if !inner.state.keep_audio && !inner.state.hold_audio {
                erase(&self.dir)?;
                inner.state.audio_bytes = 0;
            }
            Ok(())
        });
        if let Err(error) = result {
            inner.state.status = Status::Failed;
            inner.state.error = Some(error.to_string());
            if let Err(error) = save(&self.dir, &inner.state) {
                tracing::error!("meeting {}: {error}", inner.state.id);
            }
        }
        inner.lock = None;
        Some(inner.state.clone())
    }

    /// Flushes the audio every few seconds, in case the power fails. A slow model can keep the worker busy for minutes,
    /// so this has a thread of its own.
    fn flush(&self) {
        let recording = |inner: &mut Inner| {
            matches!(inner.state.status, Status::Recording | Status::Paused) && !self.gone.is_cancelled()
        };
        let mut inner = self.lock();
        let files: Vec<File> = inner.tracks.iter().filter_map(|t| t.file.try_clone().ok()).collect();
        let mut more = true;
        let mut seen = SystemTime::now();
        while more {
            inner = self.wake.wait_timeout_while(inner, FLUSH, recording).expect("meeting").0;
            more = recording(&mut inner);
            let now = SystemTime::now();
            if let Some(seconds) = slept(seen, now).filter(|_| inner.state.status == Status::Recording) {
                self.gap(&mut inner, seconds, Silenced::Sleep);
            }
            seen = now;
            if more {
                self.check_disk(&mut inner);
            }
            drop(inner);
            for file in &files {
                if let Err(error) = file.sync_data() {
                    tracing::error!("meeting audio: {error}");
                }
            }
            inner = self.lock();
        }
    }

    /// Reads both sides from disk until the recording has ended and nothing is left.
    fn listen(&self, engine: &dyn Engine) -> Result<()> {
        let mut readers = vec![];
        let (model, language) = {
            let inner = self.lock();
            for speaker in Speaker::ALL {
                let path = self.dir.join(speaker.file());
                let file = File::open(path).map_err(unreadable)?;
                let from = inner.tracks[speaker as usize].through;
                readers.push(Reader { speaker, file, at: from, splitter: Splitter::new(MEETING, from) });
            }
            (inner.state.model.clone(), inner.state.language.clone())
        };
        let mut listener: Option<Box<dyn Recognizer>> = None;
        let mut say = |reader: &Reader, pieces: Vec<Piece>| -> Result<()> {
            for piece in pieces {
                if listener.is_none() {
                    listener = Some(engine.open(&model, &language, self.gone.clone())?);
                }
                let spans = listener.as_mut().expect("listener").hear(&piece.audio, false)?;
                self.write(reader.speaker, piece.start, piece.start + piece.audio.len() as u64, spans)?;
            }
            Ok(())
        };
        let mut result = Ok(());
        let mut drafter: Option<Box<dyn Recognizer>> = None;
        let mut drafted = [0; 2];
        loop {
            let (side, count) = match self.next(&readers)? {
                Step::Wait => continue,
                Step::Read(side, count) => (side, count),
                Step::Finish => break,
            };
            let reader = &mut readers[side];
            if let Err(error) = reader.read(count).and_then(|pieces| say(reader, pieces)) {
                // Keep recording. The words can be recovered from the audio later.
                self.lock().state.error = Some(error.to_string());
                result = Err(error);
                readers.iter_mut().for_each(|r| r.at = u64::MAX);
                continue;
            }
            let slowest = readers.iter().map(|r| r.at).filter(|at| *at > 0).min().unwrap_or(0);
            self.lock().state.transcribed = slowest / PER_MS;
            let reader = &readers[side];
            self.draft(engine, &model, &language, reader, &mut drafter, &mut drafted[side]);
        }
        result?;
        for reader in &mut readers {
            let last = reader.splitter.finish();
            say(reader, last)?;
        }
        Ok(())
    }

    /// A first version of the sentence that is still being said. A later one and then the final words replace it.
    fn draft(
        &self,
        engine: &dyn Engine,
        model: &str,
        language: &str,
        reader: &Reader,
        listener: &mut Option<Box<dyn Recognizer>>,
        drafted: &mut u64,
    ) {
        let side = reader.speaker as usize;
        let Some(open) = reader.splitter.open() else {
            self.lock().state.drafts[side].clear();
            return;
        };
        let behind = {
            let inner = self.lock();
            // Only while the model keeps up, so that first versions never delay the final words.
            inner.state.status != Status::Recording || inner.tracks[side].samples.saturating_sub(reader.at) > DRAFT
        };
        if behind || (open.len() as u64) < DRAFT || reader.at.saturating_sub(*drafted) < DRAFT {
            return;
        }
        if listener.is_none() {
            *listener = engine.open(model, language, self.gone.clone()).ok();
        }
        let Some(Ok(spans)) = listener.as_mut().map(|listener| listener.hear(open, true)) else { return };
        *drafted = reader.at;
        let mut inner = self.lock();
        if inner.state.status == Status::Recording && !self.gone.is_cancelled() {
            inner.state.drafts[side] = crate::engine::join(&spans);
            (self.notify)(Event::Meeting(Box::new(inner.state.clone())));
        }
    }

    /// Chooses the side that is furthest behind.
    fn next(&self, readers: &[Reader]) -> Result<Step> {
        let mut inner = self.lock();
        loop {
            if self.gone.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let ended = inner.state.status == Status::Transcribing;
            let least = if ended { 1 } else { u64::from(RATE) };
            let unread = |r: &Reader| inner.tracks[r.speaker as usize].samples.saturating_sub(r.at);
            let behind = (0..readers.len()).filter(|i| unread(&readers[*i]) >= least).min_by_key(|i| readers[*i].at);
            if let Some(side) = behind {
                return Ok(Step::Read(side, unread(&readers[side]).min(10 * u64::from(RATE)) as usize));
            }
            if ended {
                return Ok(Step::Finish);
            }
            let (guard, timeout) = self.wake.wait_timeout(inner, Duration::from_secs(1)).expect("meeting");
            inner = guard;
            if timeout.timed_out() {
                self.end_if_silent(&mut inner);
                return Ok(Step::Wait);
            }
        }
    }

    fn write(&self, speaker: Speaker, start: u64, through: u64, spans: Vec<Span>) -> Result<()> {
        let offset = start / PER_MS;
        let spans: Vec<Span> =
            spans.into_iter().map(|s| Span { start: s.start + offset, end: s.end + offset, ..s }).collect();
        let record = Record { speaker, through, spans };
        let mut line = serde_json::to_vec(&record).map_err(|e| Error::io("The transcript could not be saved", e))?;
        line.push(b'\n');
        let mut inner = self.lock();
        if self.gone.is_cancelled() {
            return Err(Error::Cancelled);
        }
        OpenOptions::new()
            .append(true)
            .open(self.dir.join("transcript.jsonl"))
            .and_then(|mut file| file.write_all(&line).and_then(|()| file.sync_data()))
            .map_err(|e| Error::io("The transcript could not be saved", e))?;
        inner.tracks[speaker as usize].through = through;
        inner.state.drafts[speaker as usize].clear();
        for line in add(&mut inner.lines, record) {
            (self.notify)(Event::Line { meeting: inner.state.id.clone(), line });
        }
        Ok(())
    }
}

fn add(lines: &mut Vec<Line>, record: Record) -> Vec<Line> {
    let from = lines.len();
    for (i, span) in record.spans.into_iter().enumerate() {
        lines.push(Line { seq: from + i, speaker: record.speaker, span });
    }
    lines[from..].to_vec()
}

enum Step {
    Wait,
    /// Index of the reader and the number of samples waiting for it.
    Read(usize, usize),
    Finish,
}

struct Reader {
    speaker: Speaker,
    file: File,
    at: u64,
    splitter: Splitter,
}

impl Reader {
    fn read(&mut self, count: usize) -> Result<Vec<Piece>> {
        let mut bytes = vec![0; count * 2];
        self.file.seek(SeekFrom::Start(self.at * 2)).and_then(|_| self.file.read_exact(&mut bytes)).map_err(unreadable)?;
        self.at += count as u64;
        let samples: Vec<f32> =
            bytes.as_chunks().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.0).collect();
        Ok(self.splitter.push(&samples))
    }
}

fn unreadable(error: std::io::Error) -> Error {
    Error::io("The recorded audio could not be read", error)
}

/// Replaces `state.json` in one step.
fn save(dir: &Path, state: &State) -> Result<()> {
    let write = || -> std::io::Result<()> {
        let (path, next) = (dir.join("state.json"), dir.join("state.json.next"));
        let mut file = File::create(&next)?;
        file.write_all(&serde_json::to_vec_pretty(state)?)?;
        file.sync_all()?;
        fs::rename(next, path)
    };
    write().map_err(|e| Error::io("The recording could not be saved", e))
}

fn erase(dir: &Path) -> Result<()> {
    for speaker in Speaker::ALL {
        match fs::remove_file(dir.join(speaker.file())) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(Error::io("The audio could not be deleted", e));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Lines, how far each side is transcribed and the length of the file up to the last complete record.
fn read_transcript(dir: &Path) -> (Vec<Line>, [u64; 2], u64) {
    let (mut lines, mut through, mut length) = (vec![], [0; 2], 0);
    let text = fs::read(dir.join("transcript.jsonl")).unwrap_or_default();
    for line in text.split_inclusive(|b| *b == b'\n').filter(|line| line.ends_with(b"\n")) {
        let Ok(record) = serde_json::from_slice::<Record>(line) else { break };
        length += line.len() as u64;
        through[record.speaker as usize] = record.through;
        add(&mut lines, record);
    }
    (lines, through, length)
}

fn lock_file(dir: &Path) -> Option<File> {
    OpenOptions::new().create(true).append(true).open(dir.join("lock")).ok()
}

/// A recorder keeps its lock. Whoever only looks holds it for an instant, which is worth waiting for.
fn take_lock(dir: &Path) -> Option<File> {
    let file = lock_file(dir)?;
    let started = Instant::now();
    while file.try_lock().is_err() {
        if started.elapsed() > Duration::from_millis(300) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Some(file)
}

/// True when no process works on this recording. The lock is shared, so two that look never take each other for one.
fn idle(dir: &Path) -> bool {
    lock_file(dir).is_some_and(|file| file.try_lock_shared().is_ok())
}

/// Every recording in one folder.
pub struct Meetings {
    root: PathBuf,
    engine: Arc<dyn Engine>,
    notify: Notify,
    live: Mutex<HashMap<String, Arc<Meeting>>>,
    me: Weak<Self>,
    folder: OnceLock<Folder>,
    free: OnceLock<Free>,
    keeps: OnceLock<Keeps>,
}

impl Meetings {
    pub fn new(root: impl Into<PathBuf>, engine: Arc<dyn Engine>, notify: Notify) -> Arc<Self> {
        let root = root.into();
        Arc::new_cyclic(|me| Self {
            root,
            engine,
            notify,
            live: Mutex::default(),
            me: me.clone(),
            folder: OnceLock::new(),
            free: OnceLock::new(),
            keeps: OnceLock::new(),
        })
    }

    /// How to tell which vault folder is open when a recording starts.
    pub fn folder_is(&self, folder: Folder) {
        let _ = self.folder.set(folder);
    }

    /// How to ask whether the sound of a new recording is to be kept.
    pub fn keeps_is(&self, keeps: Keeps) {
        let _ = self.keeps.set(keeps);
    }

    /// How to ask for the room left on the disk.
    pub fn disk_is(&self, free: Free) {
        let _ = self.free.set(free);
    }

    /// Where the recordings are.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// True while a microphone is being recorded, paused included.
    pub fn recording(&self) -> bool {
        self.live
            .lock()
            .expect("meetings")
            .values()
            .any(|m| matches!(m.lock().state.status, Status::Recording | Status::Paused))
    }

    /// The recording under way, whoever started it.
    pub fn under_way(&self) -> Option<String> {
        let live = self.live.lock().expect("meetings");
        let listening = |m: &Arc<Meeting>| matches!(m.lock().state.status, Status::Recording | Status::Paused);
        live.iter().find(|(_, m)| listening(m)).map(|(id, _)| id.clone())
    }

    /// The state of a recording under way, without its words.
    pub fn state(&self, id: &str) -> Result<State> {
        Ok(self.running(id)?.state())
    }

    /// The window lost the microphone, or the computer slept, for this long.
    pub fn gap(&self, id: &str, seconds: u64, why: Silenced) -> Result<State> {
        let meeting = self.running(id)?;
        let mut inner = meeting.lock();
        match inner.state.status {
            Status::Recording | Status::Paused => Ok(meeting.gap(&mut inner, seconds, why)),
            _ => Err(Error::Conflict("This recording has ended.".into())),
        }
    }

    pub fn describe(&self, id: &str, details: Details) -> Result<State> {
        check_details(details.title.as_deref(), details.attendees.as_deref(), details.department.as_deref())?;
        check_agenda(details.agenda.as_deref().unwrap_or_default())?;
        self.change(id, |state| {
            if let Some(title) = details.title {
                state.title = title;
            }
            if let Some(attendees) = details.attendees {
                state.attendees = attendees;
            }
            if let Some(department) = details.department {
                state.department = Some(department).filter(|d| !d.trim().is_empty());
            }
            if let Some(agenda) = details.agenda {
                state.agenda = agenda;
            }
        })
    }

    /// Remembers the note that was made, so that no second one ever is.
    pub fn noted(&self, id: &str, note: &str) -> Result<State> {
        self.change(id, |state| state.note = Some(note.into()))
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut State)) -> Result<State> {
        let live = self.live.lock().expect("meetings");
        if let Some(meeting) = live.get(id) {
            let mut inner = meeting.lock();
            change(&mut inner.state);
            return Ok(meeting.publish(&mut inner));
        }
        let dir = self.dir(id)?;
        let _lock = take_lock(&dir)
            .ok_or_else(|| Error::Conflict("Another Mercury window is working on this recording.".into()))?;
        let text = fs::read(dir.join("state.json")).map_err(|e| Error::io("The recording could not be read", e))?;
        let mut state: State = serde_json::from_slice(&text)
            .map_err(|e| Error::Failed(format!("This recording could not be read: {e}")))?;
        change(&mut state);
        save(&dir, &state)?;
        Ok(state)
    }

    fn dir(&self, id: &str) -> Result<PathBuf> {
        let dir = self.root.join(id);
        let known = id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) && dir.join("state.json").is_file();
        if known { Ok(dir) } else { Err(Error::Missing("This recording does not exist.".into())) }
    }

    fn live(&self, id: &str) -> Option<Arc<Meeting>> {
        self.live.lock().expect("meetings").get(id).cloned()
    }

    fn running(&self, id: &str) -> Result<Arc<Meeting>> {
        self.live(id).map_or_else(|| self.dir(id).and(Err(Error::Conflict("This recording has ended.".into()))), Ok)
    }

    /// Whether this model is here and fits the language.
    pub(crate) fn can_use(&self, model: &str, language: &str) -> bool {
        self.engine.choose(Some(model), language).is_ok()
    }

    pub fn start(&self, options: Options) -> Result<State> {
        check_language(&options.language)?;
        check_details(Some(&options.title), Some(&options.attendees), options.department.as_deref())?;
        check_agenda(&options.agenda)?;
        let model = self.engine.choose(options.model.as_deref(), &options.language)?;
        check_spoken(&*self.engine, &model, &options.language)?;
        let mut live = self.live.lock().expect("meetings");
        if live.values().any(|m| matches!(m.lock().state.status, Status::Recording | Status::Paused)) {
            return Err(Error::Conflict("Another meeting is being recorded. Stop it first.".into()));
        }
        let id = uuid::Uuid::new_v4().simple().to_string();
        let dir = self.root.join(&id);
        fs::create_dir_all(&dir).map_err(|e| Error::io("The recording could not be created", e))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.root, fs::Permissions::from_mode(0o700))
                .map_err(|e| Error::io("The recording could not be protected", e))?;
        }
        let state = State {
            id: id.clone(),
            title: options.title,
            model,
            language: options.language,
            status: Status::Recording,
            started: unix_millis(),
            recorded: 0,
            transcribed: 0,
            silent: 0,
            stop_after_silence: options.stop_after_silence,
            keep_audio: options.keep_audio,
            hold_audio: self.keeps.get().is_some_and(|keeps| keeps()),
            levels: [0.0; 2],
            quiet: [false; 2],
            lines: 0,
            audio_bytes: 0,
            ended_by: None,
            error: None,
            attendees: options.attendees,
            department: options.department.filter(|d| !d.trim().is_empty()),
            folder: self.folder.get().map(|folder| folder()),
            consent_at: options.consent.then(unix_millis),
            note: None,
            agenda: options.agenda,
            crashed: false,
            gaps: vec![],
            drafts: Default::default(),
            low_disk: false,
        };
        self.run(&mut live, dir, state)
    }

    /// Finishes the transcript of a recording that was cut off or failed.
    pub fn recover(&self, id: &str) -> Result<State> {
        let mut live = self.live.lock().expect("meetings");
        let dir = self.dir(id)?;
        let (mut state, _) = load(&dir)?;
        if live.contains_key(id) || !matches!(state.status, Status::Interrupted | Status::Failed) {
            return Err(Error::Conflict("This recording does not need to be recovered.".into()));
        }
        if state.audio_bytes == 0 {
            return Err(Error::Conflict("The audio of this recording was deleted.".into()));
        }
        // The model used before may be gone.
        let again = self.engine.choose(Some(&state.model), &state.language);
        state.model = again.or_else(|_| self.engine.choose(None, &state.language))?;
        state.crashed |= state.status == Status::Interrupted;
        state.status = Status::Transcribing;
        state.error = None;
        self.run(&mut live, dir, state)
    }

    fn run(&self, live: &mut HashMap<String, Arc<Meeting>>, dir: PathBuf, state: State) -> Result<State> {
        let opened = |e| Error::io("The recording could not be opened", e);
        let lock = take_lock(&dir)
            .ok_or_else(|| Error::Conflict("Another Mercury window is working on this recording.".into()))?;
        let mut tracks = [
            Track::open(&dir, Speaker::You).map_err(opened)?,
            Track::open(&dir, Speaker::Others).map_err(opened)?,
        ];
        let (lines, through, length) = read_transcript(&dir);
        // Cut off a half-written record, or the next one would be glued to it.
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("transcript.jsonl"))
            .and_then(|file| file.set_len(length))
            .map_err(opened)?;
        for (track, through) in tracks.iter_mut().zip(through) {
            track.through = through;
        }
        let id = state.id.clone();
        let since = (state.status == Status::Recording).then(Instant::now);
        let inner = Inner { state, lines, tracks, clock: Duration::ZERO, since, voice: 0, told: None, lock: Some(lock) };
        let meeting = Arc::new(Meeting {
            dir,
            inner: Mutex::new(inner),
            wake: Condvar::new(),
            gone: CancellationToken::new(),
            notify: self.notify.clone(),
            free: self.free.get().cloned(),
        });
        let state = {
            let mut inner = meeting.lock();
            inner.refresh();
            save(&meeting.dir, &inner.state)?;
            (self.notify)(Event::Meeting(Box::new(inner.state.clone())));
            meeting.check_disk(&mut inner);
            inner.state.clone()
        };
        live.insert(id.clone(), meeting.clone());
        let (me, engine, audio) = (self.me.clone(), self.engine.clone(), meeting.clone());
        spawn("voice-disk", move || audio.flush())?;
        spawn("voice-meeting", move || {
            // A recogniser that breaks must not leave a recording "being written" for ever.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| meeting.listen(&*engine)))
                .unwrap_or_else(|_| {
                    Err(Error::Failed("Speech recognition stopped with an error. The recording is kept.".into()))
                });
            // Whoever hears that it is done may delete or recover it at once, so it leaves the list first.
            let me = me.upgrade();
            let mut live = me.as_ref().map(|me| me.live.lock().expect("meetings"));
            let state = meeting.close(result);
            if let Some(live) = &mut live {
                live.remove(&id);
            }
            drop(live);
            if let Some(state) = state {
                (meeting.notify)(Event::Meeting(Box::new(state)));
            }
        })?;
        Ok(state)
    }

    /// Lets go of every recording without finishing it. The audio is on disk and [`Meetings::recover`] does the rest.
    pub fn close(&self) {
        self.live.lock().expect("meetings").drain().for_each(|(_, meeting)| meeting.abandon());
    }

    pub fn append(&self, id: &str, speaker: Speaker, shape: Shape, bytes: &[u8], at: Option<u64>) -> Result<State> {
        self.running(id)?.append(speaker, shape, bytes, at)
    }

    /// Audio that arrives during a pause is dropped.
    pub fn pause(&self, id: &str) -> Result<State> {
        self.running(id)?.pause(true)
    }

    pub fn resume(&self, id: &str) -> Result<State> {
        self.running(id)?.pause(false)
    }

    /// Returns at once. The rest of the transcript follows in the background.
    pub fn stop(&self, id: &str) -> Result<State> {
        let meeting = self.running(id)?;
        let mut inner = meeting.lock();
        match inner.state.status {
            Status::Recording | Status::Paused => Ok(meeting.end(&mut inner, Ending::Person)),
            _ => Ok(inner.state.clone()),
        }
    }

    /// Newest first.
    pub fn list(&self) -> Vec<State> {
        let entries = fs::read_dir(&self.root).into_iter().flatten().flatten();
        let mut states: Vec<State> =
            entries.filter_map(|e| self.get(e.file_name().to_str()?).ok()).map(|(state, _)| state).collect();
        states.sort_by_key(|s| std::cmp::Reverse(s.started));
        states
    }

    /// The state and every line in the order of arrival.
    pub fn get(&self, id: &str) -> Result<(State, Vec<Line>)> {
        if let Some(meeting) = self.live(id) {
            let state = meeting.state();
            let lines = meeting.lock().lines.clone();
            return Ok((state, lines));
        }
        load(&self.dir(id)?)
    }

    pub fn delete_audio(&self, id: &str) -> Result<State> {
        let live = self.live.lock().expect("meetings");
        if live.contains_key(id) {
            return Err(Error::Conflict("The audio is still being transcribed.".into()));
        }
        let dir = self.dir(id)?;
        let (mut state, _) = load(&dir)?;
        let _lock = take_lock(&dir)
            .ok_or_else(|| Error::Conflict("Another Mercury window is working on this recording.".into()))?;
        erase(&dir)?;
        state.audio_bytes = 0;
        if state.status == Status::Interrupted {
            state.status = Status::Failed;
        }
        save(&dir, &state)?;
        Ok(state)
    }

    /// Ends the work if there is any and removes the audio and the transcript.
    pub fn delete(&self, id: &str) -> Result<()> {
        let mut live = self.live.lock().expect("meetings");
        let dir = self.dir(id)?;
        if let Some(meeting) = live.remove(id) {
            meeting.abandon();
        } else if take_lock(&dir).is_none() {
            return Err(Error::Conflict("Another Mercury window is working on this recording.".into()));
        }
        fs::remove_dir_all(dir).map_err(|e| Error::io("The recording could not be deleted", e))
    }
}

fn check_details(title: Option<&str>, attendees: Option<&[String]>, department: Option<&str>) -> Result<()> {
    let long = |text: &str| text.chars().count() > 200;
    if title.is_some_and(long) {
        return Err(Error::Invalid("Use a title of at most 200 characters.".into()));
    }
    if attendees.is_some_and(|names| names.len() > 200 || names.iter().any(|n| long(n))) || department.is_some_and(long) {
        return Err(Error::Invalid("Use at most 200 names of at most 200 characters.".into()));
    }
    Ok(())
}

/// A point of an agenda is a sentence or two, longer than a name may be.
fn check_agenda(points: &[String]) -> Result<()> {
    if points.len() > 200 || points.iter().any(|point| point.chars().count() > 500) {
        return Err(Error::Invalid("Use at most 200 agenda points of at most 500 characters.".into()));
    }
    Ok(())
}

fn load(dir: &Path) -> Result<(State, Vec<Line>)> {
    let broken = |e: &dyn std::fmt::Display| Error::Failed(format!("This recording could not be read: {e}"));
    let text = fs::read(dir.join("state.json")).map_err(|e| broken(&e))?;
    let mut state: State = serde_json::from_slice(&text).map_err(|e| broken(&e))?;
    let (lines, through, _) = read_transcript(dir);
    let bytes = Speaker::ALL.map(|s| fs::metadata(dir.join(s.file())).map_or(0, |m| m.len()));
    state.audio_bytes = bytes.iter().sum();
    state.lines = lines.len();
    if matches!(state.status, Status::Recording | Status::Paused | Status::Transcribing) && idle(dir) {
        state.status = Status::Interrupted;
        state.recorded = bytes.iter().max().unwrap_or(&0) / 2 / PER_MS;
        state.transcribed = through.iter().max().unwrap_or(&0) / PER_MS;
        state.levels = [0.0; 2];
    }
    Ok((state, lines))
}
