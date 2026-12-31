//! Which speech model hears what, when TinyASR packs are installed beside Whisper.
//!
//! With `MERCURY_TEST_MODELS`, the pinned files are read from that folder: `ggml-tiny.en.bin` at its root and, in
//! `tinyasr/`, `en-es-it-pt.tzf.gz`, `fr-de.tzf.gz`, `silero_vad.onnx.gz` and `tinylid.bin.gz`. A missing file fails.
//! Without it, as in hosted CI, the same files are fetched with Mercury's own downloader into `CARGO_TARGET_TMPDIR`,
//! and a failed download fails the test.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use voice::models::{Status, CATALOGUE};
use voice::tinyasr::{Speech, ROUTE};
use voice::{Engine, Models, Voice};

/// The models these tests install.
const NEEDED: [&str; 3] = ["tiny.en", "tinyasr-en-es-it-pt", "tinyasr-fr-de"];
const SHARED: [&str; 2] = ["silero_vad.onnx.gz", "tinylid.bin.gz"];

fn file_of(id: &str) -> &'static str {
    CATALOGUE.iter().find(|m| m.id == id).unwrap().file
}

async fn fixtures() -> PathBuf {
    if let Some(dir) = std::env::var_os("MERCURY_TEST_MODELS") {
        let dir = PathBuf::from(dir);
        let mut missing: Vec<PathBuf> = NEEDED.iter().map(|id| dir.join(file_of(id))).collect();
        missing.extend(SHARED.iter().map(|f| dir.join("tinyasr").join(f)));
        missing.retain(|p| !p.is_file());
        assert!(missing.is_empty(), "MERCURY_TEST_MODELS is set but these files are missing: {missing:?}");
        return dir;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("tinyasr-models");
    std::fs::create_dir_all(&dir).unwrap();
    // One test downloads at a time, and the others wait until it is done.
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(".download.lock"))
        .unwrap();
    let waiting = Instant::now();
    while lock.try_lock().is_err() {
        assert!(waiting.elapsed() < Duration::from_secs(900), "another test kept the test model download");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let models = Arc::new(Models::new(&dir));
    for id in NEEDED {
        let started = Instant::now();
        let mut downloading = false;
        loop {
            if models.path(id).is_ok() {
                use std::io::Write;
                let _ = writeln!(
                    std::io::stdout(),
                    "tinyasr_choice: {id} installed after {:.2} s ({})",
                    started.elapsed().as_secs_f32(),
                    if downloading { "downloaded" } else { "already present" }
                );
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(900), "{id} did not arrive");
            if !downloading {
                use std::io::Write;
                let _ = writeln!(
                    std::io::stdout(),
                    "tinyasr_choice: downloading {id} with Mercury's downloader into {}",
                    dir.display()
                );
                downloading = true;
            }
            // Another test process may be downloading. It holds the file until it is done.
            let listing = models.download(id).unwrap();
            assert!(listing.status != Status::Failed, "{id}: {:?}", listing.error);
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
    dir
}

/// A models folder holding copies of the given installed models, as the app keeps them.
fn installed(from: &Path, ids: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("tinyasr")).unwrap();
    for id in ids {
        let file = file_of(id);
        std::fs::copy(from.join(file), dir.path().join(file)).unwrap();
    }
    if ids.iter().any(|id| id.starts_with("tinyasr-")) {
        for shared in SHARED {
            std::fs::copy(from.join("tinyasr").join(shared), dir.path().join("tinyasr").join(shared)).unwrap();
        }
    }
    // Every requested model must be usable in the new folder before a test starts.
    let models = Models::new(dir.path());
    for id in ids {
        assert!(models.path(id).is_ok(), "{id} was copied from {} but is not installed in the test folder", from.display());
    }
    dir
}

/// President Kennedy, 1961, a US government recording in the public domain. The first `seconds` of it.
fn english(seconds: f64) -> Vec<u8> {
    common::part(0.0, seconds).to_vec()
}

/// FLEURS `fr_fr` dev, clip 9932118623900859329 (CC-BY-4.0), as 16 kHz 16-bit WAV. The first `seconds` of it.
fn french(seconds: f64) -> Vec<f32> {
    let bytes = include_bytes!("data/fleurs-fr.wav");
    let audio = voice::audio::wav(bytes).and_then(|(shape, data)| voice::audio::speech(shape, data)).unwrap();
    let n = ((seconds * 16_000.0) as usize).min(audio.len());
    audio[..n].to_vec()
}

fn french_pcm(seconds: f64) -> Vec<u8> {
    french(seconds).iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect()
}

fn words(engine: &Arc<Speech>, model: &str, language: &str, audio: &[f32]) -> String {
    let mut listener = engine.open(model, language, voice::CancellationToken::new()).unwrap();
    let spans = listener.hear(audio, false).unwrap();
    voice::engine::join(&spans)
}

fn plain(text: &str) -> String {
    text.to_lowercase()
}

#[tokio::test]
async fn routing_sends_each_language_to_its_installed_pack_and_the_rest_to_whisper() {
    let from = fixtures().await;
    let english = common::SPEECH.decode(&english(11.0)).unwrap();
    let french = french(10.0);

    let dir = installed(&from, &["tiny.en", "tinyasr-en-es-it-pt", "tinyasr-fr-de"]);
    let engine = Speech::new(Models::new(dir.path()));
    assert_eq!(engine.choose(None, "auto").unwrap(), ROUTE);
    let heard_en = words(&engine, ROUTE, "auto", &english);
    assert!(plain(&heard_en).contains("ask not what your country can do for you"), "{heard_en}");
    let heard_fr = words(&engine, ROUTE, "auto", &french);
    assert!(plain(&heard_fr).contains("sous-culture"), "{heard_fr}");

    // Only the English pack: French is not covered, so Whisper writes it, as Whisper would.
    let dir = installed(&from, &["tiny.en", "tinyasr-en-es-it-pt"]);
    let engine = Speech::new(Models::new(dir.path()));
    let routed = words(&engine, ROUTE, "auto", &french);
    let whisper = words(&engine, "tiny.en", "auto", &french);
    assert_eq!(routed, whisper);
    assert!(!plain(&routed).contains("sous-culture"), "{routed}");
    let routed_en = words(&engine, ROUTE, "auto", &english);
    assert!(plain(&routed_en).contains("ask not what your country can do for you"), "{routed_en}");
}

#[test]
fn a_router_whose_next_model_cannot_open_keeps_working_or_returns_an_error() {
    let from = fixtures_blocking();
    let english = common::SPEECH.decode(&english(5.0)).unwrap();
    let french = french(5.0);
    let damage = |dir: &Path, file: &str| {
        let path = dir.join("tinyasr").join(file);
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[1000] ^= 0xff;
        std::fs::write(&path, bytes).unwrap();
    };

    // The English pack is damaged. The first piece is French, which Whisper writes; the next is English,
    // routed to the damaged pack. The router keeps Whisper instead of losing its listener.
    let dir = installed(&from, &["tiny.en", "tinyasr-en-es-it-pt"]);
    damage(dir.path(), "en-es-it-pt.tzf.gz");
    let engine = Speech::new(Models::new(dir.path()));
    let mut router = engine.open(ROUTE, "auto", voice::CancellationToken::new()).unwrap();
    let first = voice::engine::join(&router.hear(&french, true).unwrap());
    assert!(!first.is_empty(), "Whisper writes the French piece");
    let second = router.hear(&english, true);
    assert!(second.is_ok(), "a draft after a failed switch must not panic or fail: {second:?}");
    let third = voice::engine::join(&router.hear(&english, false).unwrap());
    let whisper = words(&engine, "tiny.en", "auto", &english);
    assert_eq!(third, whisper, "the previous working model, Whisper, keeps writing");

    // Nothing opened yet and the routed pack is damaged: Whisper is opened instead.
    let mut router = engine.open(ROUTE, "auto", voice::CancellationToken::new()).unwrap();
    let heard = voice::engine::join(&router.hear(&english, false).unwrap());
    assert_eq!(heard, whisper);

    // No Whisper model and the only pack is damaged: a clean error, never a panic.
    let dir = installed(&from, &["tinyasr-en-es-it-pt"]);
    damage(dir.path(), "en-es-it-pt.tzf.gz");
    let engine = Speech::new(Models::new(dir.path()));
    let mut router = engine.open(ROUTE, "auto", voice::CancellationToken::new()).unwrap();
    assert!(router.hear(&english, true).is_err());
    assert!(router.hear(&english, false).is_err());
}

#[test]
fn a_failed_switch_to_another_language_uses_whisper_or_returns_an_error() {
    let from = fixtures_blocking();
    let english = common::SPEECH.decode(&english(5.0)).unwrap();
    let french = french(5.0);
    let damage = |dir: &Path| {
        let path = dir.join("tinyasr").join("en-es-it-pt.tzf.gz");
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[1000] ^= 0xff;
        std::fs::write(&path, bytes).unwrap();
    };

    // The French pack wrote the first piece. The English piece cannot be given to it.
    let dir = installed(&from, &["tiny.en", "tinyasr-en-es-it-pt", "tinyasr-fr-de"]);
    damage(dir.path());
    let engine = Speech::new(Models::new(dir.path()));
    let mut router = engine.open(ROUTE, "auto", voice::CancellationToken::new()).unwrap();
    assert!(!router.hear(&french, true).unwrap().is_empty());
    let heard = voice::engine::join(&router.hear(&english, false).unwrap());
    let whisper = words(&engine, "tiny.en", "auto", &english);
    assert_eq!(heard, whisper);
    assert!(plain(&heard).contains("my fellow americans"), "{heard}");
    drop(router);

    // Without Whisper there is no compatible model, so the error is returned.
    let dir = installed(&from, &["tinyasr-en-es-it-pt", "tinyasr-fr-de"]);
    damage(dir.path());
    let engine = Speech::new(Models::new(dir.path()));
    let mut router = engine.open(ROUTE, "auto", voice::CancellationToken::new()).unwrap();
    assert!(!router.hear(&french, true).unwrap().is_empty());
    let failed = router.hear(&english, false);
    assert!(failed.is_err(), "{failed:?}");
    // The next French piece still opens the French pack again.
    assert!(!router.hear(&french, true).unwrap().is_empty());
}

/// `fixtures` for a test that is not async.
fn fixtures_blocking() -> PathBuf {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(fixtures())
}

/// Streams `pcm` through dictation in 100 ms chunks, as the desktop app does. Pushes the first `seconds`, waits
/// until the live draft contains `expected` (when given), then pushes the rest and finishes. Returns the draft
/// seen and the final text.
async fn dictate(voice: &Voice, pcm: &[u8], seconds: usize, expected: Option<&str>) -> (String, String) {
    let dictation = voice.dictate(None, "auto").unwrap();
    let mut watch = dictation.watch();
    let (first, rest) = pcm.split_at((seconds * 32_000).min(pcm.len()));
    for (i, chunk) in first.chunks(3_200).enumerate() {
        dictation.push(common::SPEECH, chunk, Some(i as u64 * 100)).unwrap();
    }
    let mut draft = String::new();
    if let Some(expected) = expected {
        let seen = tokio::time::timeout(
            Duration::from_secs(120),
            watch.wait_for(|h| plain(&h.draft).contains(expected)),
        )
        .await;
        draft = match seen {
            Ok(Ok(heard)) => heard.draft.clone(),
            _ => dictation.heard().draft,
        };
        assert!(plain(&draft).contains(expected), "no live draft containing {expected:?}; last draft: {draft:?}");
    }
    for (i, chunk) in rest.chunks(3_200).enumerate() {
        dictation.push(common::SPEECH, chunk, Some((seconds * 10 + i) as u64 * 100)).unwrap();
    }
    let heard = dictation.finish().await.unwrap();
    (draft, heard.text)
}

#[tokio::test(flavor = "multi_thread")]
async fn streamed_dictation_with_no_model_named_uses_the_packs_and_shows_live_drafts() {
    let from = fixtures().await;
    // The first six seconds make the draft, and the rest follows before dictation ends.
    let english_pcm = english(11.0);
    let french_pcm = french_pcm(10.0);

    let dir = installed(&from, &["tiny.en", "tinyasr-en-es-it-pt", "tinyasr-fr-de"]);
    let models = Models::new(dir.path());
    let voice = Voice::with(dir.path().into(), models, Speech::new(Models::new(dir.path())));
    // What listen() in the desktop app does: no model, and the default language, auto.
    // TinyASR writes "Americans." where Whisper writes "Americans ask" or "Americans,", and "sous-culture"
    // where Whisper writes "souculature".
    let (_, text) = dictate(&voice, &english_pcm, 6, Some("americans.")).await;
    assert!(plain(&text).contains("fellow americans."), "English dictation not from TinyASR: {text}");
    let (_, text) = dictate(&voice, &french_pcm, 6, Some("sous-culture")).await;
    assert!(plain(&text).contains("sous-culture"), "French dictation not from TinyASR: {text}");

    // The earlier finding: tiny.en plus the French pack, English on auto, still reaches tiny.en.
    let dir = installed(&from, &["tiny.en", "tinyasr-fr-de"]);
    let models = Models::new(dir.path());
    let engine = Speech::new(models.clone());
    assert_eq!(engine.choose(None, "auto").unwrap(), ROUTE);
    let voice = Voice::with(dir.path().into(), models, engine);
    let (_, text) = dictate(&voice, &english_pcm, 6, None).await;
    assert!(plain(&text).contains("americans ask"), "English with tiny.en and fr-de should reach tiny.en: {text}");
    assert!(!plain(&text).contains("americans."), "{text}");
}

#[tokio::test]
async fn a_pack_listener_keeps_its_language_detection_when_another_pack_fails_to_load() {
    let from = fixtures().await;
    let french = french(5.0);
    let dir = installed(&from, &["tiny.en", "tinyasr-fr-de", "tinyasr-en-es-it-pt"]);
    let engine = Speech::new(Models::new(dir.path()));
    // A meeting listens with the French pack on auto, which needs language detection for each piece.
    let mut listener = engine.open("tinyasr-fr-de", "auto", voice::CancellationToken::new()).unwrap();
    let before = voice::engine::join(&listener.hear(&french, false).unwrap());
    assert!(plain(&before).contains("sous-culture"), "{before}");

    // Elsewhere, the other pack is damaged and fails to load.
    let path = dir.path().join("tinyasr/en-es-it-pt.tzf.gz");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[1000] ^= 0xff;
    std::fs::write(&path, bytes).unwrap();
    assert!(engine.open("tinyasr-en-es-it-pt", "auto", voice::CancellationToken::new()).is_err());

    let after = listener.hear(&french, false);
    assert!(after.is_ok(), "the listener lost its language detection: {after:?}");
    assert_eq!(voice::engine::join(&after.unwrap()), before);

    // And when another pack loads successfully and replaces the cached one.
    std::fs::copy(from.join("tinyasr/en-es-it-pt.tzf.gz"), &path).unwrap();
    drop(engine.open("tinyasr-en-es-it-pt", "en", voice::CancellationToken::new()).unwrap());
    let again = listener.hear(&french, false);
    assert!(again.is_ok(), "the listener lost its language detection: {again:?}");
    assert_eq!(voice::engine::join(&again.unwrap()), before);
}
