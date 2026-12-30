//! Which speech model hears what, when TinyASR packs are installed beside Whisper.
//!
//! Needs `MERCURY_TEST_MODELS` with `ggml-tiny.bin` at its root and, in `tinyasr/`, the pinned
//! `en-es-it-pt.tzf.gz`, `fr-de.tzf.gz`, `silero_vad.onnx.gz` and `tinylid.bin.gz`. Without them it says so and stops.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::kennedy;
use voice::models::CATALOGUE;
use voice::tinyasr::{Speech, ROUTE};
use voice::{Engine, Models, Voice};

fn fixtures() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("MERCURY_TEST_MODELS")?);
    let packs = ["en-es-it-pt.tzf.gz", "fr-de.tzf.gz", "silero_vad.onnx.gz", "tinylid.bin.gz"];
    let ok = dir.join("ggml-tiny.bin").is_file() && packs.iter().all(|f| dir.join("tinyasr").join(f).is_file());
    ok.then_some(dir)
}

/// A models folder holding copies of the given installed models, as the app keeps them.
fn installed(from: &Path, ids: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("tinyasr")).unwrap();
    for id in ids {
        let model = CATALOGUE.iter().find(|m| m.id == *id).unwrap();
        let source = if *id == "tiny" { from.join("ggml-tiny.bin") } else { from.join(model.file) };
        std::fs::copy(source, dir.path().join(model.file)).unwrap();
    }
    if ids.iter().any(|id| id.starts_with("tinyasr-")) {
        for shared in ["silero_vad.onnx.gz", "tinylid.bin.gz"] {
            std::fs::copy(from.join("tinyasr").join(shared), dir.path().join("tinyasr").join(shared)).unwrap();
        }
    }
    dir
}

fn french() -> Vec<f32> {
    let from = PathBuf::from(std::env::var_os("MERCURY_TEST_MODELS").unwrap());
    let bytes = std::fs::read(from.join("fleurs3.wav")).expect("fleurs3.wav in MERCURY_TEST_MODELS");
    voice::audio::wav(&bytes).and_then(|(shape, data)| voice::audio::speech(shape, data)).unwrap()
}

fn words(engine: &Arc<Speech>, model: &str, language: &str, audio: &[f32]) -> String {
    let mut listener = engine.open(model, language, voice::CancellationToken::new()).unwrap();
    let spans = listener.hear(audio, false).unwrap();
    voice::engine::join(&spans)
}

fn plain(text: &str) -> String {
    text.to_lowercase()
}

#[test]
fn routing_sends_each_language_to_its_installed_pack_and_the_rest_to_whisper() {
    let Some(from) = fixtures() else {
        eprintln!("skipped: set MERCURY_TEST_MODELS");
        return;
    };
    let english = common::SPEECH.decode(kennedy()).unwrap();
    let french = french();

    let dir = installed(&from, &["tiny", "tinyasr-en-es-it-pt", "tinyasr-fr-de"]);
    let engine = Speech::new(Models::new(dir.path()));
    assert_eq!(engine.choose(None, "auto").unwrap(), ROUTE);
    let heard_en = words(&engine, ROUTE, "auto", &english);
    assert!(plain(&heard_en).contains("ask not what your country can do for you"), "{heard_en}");
    let heard_fr = words(&engine, ROUTE, "auto", &french);
    assert!(plain(&heard_fr).contains("sous-culture"), "{heard_fr}");

    // Only the English pack: French is not covered, so Whisper tiny writes it, as Whisper would.
    let dir = installed(&from, &["tiny", "tinyasr-en-es-it-pt"]);
    let engine = Speech::new(Models::new(dir.path()));
    let routed = words(&engine, ROUTE, "auto", &french);
    let whisper = words(&engine, "tiny", "auto", &french);
    assert_eq!(routed, whisper);
    assert!(!plain(&routed).contains("sous-culture"), "{routed}");
    let routed_en = words(&engine, ROUTE, "auto", &english);
    assert!(plain(&routed_en).contains("ask not what your country can do for you"), "{routed_en}");
}

#[tokio::test]
async fn dictation_with_no_model_named_uses_a_downloaded_pack() {
    let Some(from) = fixtures() else {
        eprintln!("skipped: set MERCURY_TEST_MODELS");
        return;
    };
    let dir = installed(&from, &["tiny", "tinyasr-en-es-it-pt"]);
    let models = Models::new(dir.path());
    let engine = Speech::new(models.clone());
    let voice = Voice::with(dir.path().into(), models, engine);
    // What listen() in the desktop app does: no model, and the default language, auto.
    let dictation = voice.dictate(None, "auto").unwrap();
    let pcm = kennedy();
    for (i, chunk) in pcm.chunks(3_200).enumerate() {
        dictation.push(common::SPEECH, chunk, Some(i as u64 * 100)).unwrap();
    }
    let heard = dictation.finish().await.unwrap();
    let text = plain(&heard.text);
    // TinyASR writes "Americans." where Whisper tiny writes "Americans,".
    assert!(text.contains("fellow americans."), "{:?} {:?}", heard.status, heard.text);
    assert!(text.contains("ask not what your country can do for you"), "{}", heard.text);
}

#[test]
fn a_detected_kurdish_dialect_reaches_the_pack_as_that_dialect() {
    let Some(from) = fixtures() else {
        eprintln!("skipped: set MERCURY_TEST_MODELS");
        return;
    };
    let ku = from.join("tinyasr/ku.tzf.gz");
    if !ku.is_file() {
        eprintln!("skipped: ku.tzf.gz not in MERCURY_TEST_MODELS/tinyasr");
        return;
    }
    let dir = installed(&from, &["tiny", "tinyasr-ku"]);
    std::fs::copy(&ku, dir.path().join("tinyasr/ku.tzf.gz")).unwrap();
    let engine = Speech::new(Models::new(dir.path()));
    assert!(voice::engine::check_language("ku").is_ok());
    assert_eq!(engine.choose(None, "ku").unwrap(), "tinyasr-ku");
    let french = french();
    // Routing passes the dialect tinylid names; the pack must accept it and write with that dialect.
    let sorani = words(&engine, "tinyasr-ku", "ku-sorani", &french);
    let kurmanji = words(&engine, "tinyasr-ku", "ku-kurmanji", &french);
    let generic = words(&engine, "tinyasr-ku", "ku", &french);
    eprintln!("sorani={sorani:?} kurmanji={kurmanji:?} ku={generic:?}");
    assert_ne!(sorani, kurmanji, "the two dialects should not write the same text");
    assert!(engine.open("tinyasr-ku", "fr", voice::CancellationToken::new()).is_err());
}
