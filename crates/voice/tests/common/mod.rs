#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;
use voice::models::Status;
use voice::{Engine, Format, Models, Recognizer, Result, Shape, Span};

pub const SPEECH: Shape = Shape { rate: 16_000, channels: 1, format: Format::S16 };

/// President Kennedy, 1961. A recording by the US government, in the public domain.
pub fn kennedy() -> &'static [u8] {
    voice::audio::wav(include_bytes!("../data/jfk.wav")).unwrap().1
}

/// Bytes of 16 kHz speech between two times in seconds.
pub fn part(from: f64, to: f64) -> &'static [u8] {
    let at = |seconds: f64| (seconds * 16_000.0) as usize * 2;
    &kennedy()[at(from)..at(to)]
}

/// The smallest English model. The first run downloads it once with Mercury's own downloader.
/// Set `MERCURY_TEST_MODELS` to a folder that already has it to work offline.
pub async fn models() -> Arc<Models> {
    let dir = std::env::var_os("MERCURY_TEST_MODELS")
        .map_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("speech-models"), PathBuf::from);
    let models = Models::new(dir);
    // Another test process may be downloading. It holds the file until it is done.
    let started = Instant::now();
    while models.path("tiny.en").is_err() {
        assert!(started.elapsed() < Duration::from_secs(600), "the test model did not arrive");
        let listing = models.download("tiny.en").unwrap();
        let busy = listing.error.as_deref().is_some_and(|e| e.contains("Another"));
        assert!(listing.status != Status::Failed || busy, "{:?}", listing.error);
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    models
}

/// Writes down how loud each second was, so a test can tell which audio became which words.
pub struct Echo;

impl Engine for Echo {
    fn choose(&self, _: Option<&str>) -> Result<String> {
        Ok("echo".into())
    }
    fn open(&self, _: &str, _: &str, stop: CancellationToken) -> Result<Box<dyn Recognizer>> {
        Ok(Box::new(Echoes(stop)))
    }
}

struct Echoes(CancellationToken);

impl Recognizer for Echoes {
    fn hear(&mut self, audio: &[f32], _: bool) -> Result<Vec<Span>> {
        if self.0.is_cancelled() {
            return Err(voice::Error::Cancelled);
        }
        let peak = audio.iter().fold(0f32, |a, b| a.max(b.abs()));
        Ok(vec![Span { start: 0, end: audio.len() as u64 / 16, text: format!("{:.0}", peak * 100.0) }])
    }
}

/// A 300 Hz tone as 16-bit samples. Volume 0 is silence.
pub fn tone(rate: u32, seconds: f64, volume: f64) -> Vec<u8> {
    (0..(f64::from(rate) * seconds) as usize)
        .map(|i| (std::f64::consts::TAU * 300.0 * i as f64 / f64::from(rate)).sin() * volume)
        .flat_map(|x| ((x * 32_767.0) as i16).to_le_bytes())
        .collect()
}

pub fn eventually(what: &str, mut check: impl FnMut() -> bool) {
    let started = Instant::now();
    while !check() {
        assert!(started.elapsed() < Duration::from_secs(60), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub async fn eventually_async(mut check: impl FnMut() -> bool) {
    let started = Instant::now();
    while !check() {
        assert!(started.elapsed() < Duration::from_secs(60), "timed out");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
