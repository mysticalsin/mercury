//! Models carried in the app: found without a download, checked against their checksum, and used only after the person asks.

use std::sync::Arc;

use voice::Models;
use voice::models::{CATALOGUE, Listing, Model, Status};

const SIZE: usize = 200_000;

fn payload(seed: u8) -> Vec<u8> {
    (0..SIZE as u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8 ^ seed)
        .collect()
}

fn sum(content: &[u8]) -> &'static str {
    let sum = ring::digest::digest(&ring::digest::SHA256, content);
    let sum: String = sum.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    sum.leak()
}

fn catalogue() -> &'static [Model] {
    Vec::leak(vec![Model {
        id: "tiny",
        name: "Tiny",
        file: "ggml-tiny.bin",
        bytes: SIZE as u64,
        sha256: sum(&payload(0)),
        english_only: false,
        quality: 1,
        speed: 5,
    }])
}

struct Place {
    _home: tempfile::TempDir,
    carried: tempfile::TempDir,
    models: Arc<Models>,
}

/// A fresh models folder, and a folder of carried models holding `content` when given.
fn place(content: Option<Vec<u8>>) -> Place {
    let home = tempfile::tempdir().unwrap();
    let carried = tempfile::tempdir().unwrap();
    if let Some(content) = content {
        std::fs::write(carried.path().join("ggml-tiny.bin"), content).unwrap();
    }
    // The source cannot be reached, so any download would fail.
    let models = Models::from_source(
        home.path().join("models"),
        catalogue(),
        "http://127.0.0.1:9/",
    );
    models.look_for_bundled_in(Some(carried.path().to_path_buf()));
    Place {
        _home: home,
        carried,
        models,
    }
}

fn listing(models: &Models) -> Listing {
    models.list().into_iter().next().unwrap()
}

#[test]
fn a_carried_model_is_found_but_not_used_until_the_person_asks() {
    let place = place(Some(payload(0)));
    let listed = listing(&place.models);
    assert!(listed.bundled, "the carried model is offered");
    assert_eq!(
        listed.status,
        Status::Available,
        "carrying it is not the person's choice"
    );
    assert!(place.models.path("tiny").is_err());
    assert!(
        place.models.choose(None, "auto").is_err(),
        "dictation and meetings do not use it yet"
    );

    // The person asks, as the Download button does. Nothing is downloaded.
    let listed = place.models.download("tiny").unwrap();
    assert_eq!(listed.status, Status::Installed);
    assert_eq!(
        place.models.path("tiny").unwrap(),
        place.carried.path().join("ggml-tiny.bin")
    );
    assert_eq!(place.models.choose(None, "auto").unwrap(), "tiny");
    assert_eq!(
        place.models.choose(None, "fr").unwrap(),
        "tiny",
        "the carried model hears every language"
    );
}

#[tokio::test]
async fn deleting_a_carried_model_withdraws_the_choice() {
    let place = place(Some(payload(0)));
    place.models.download("tiny").unwrap();
    assert_eq!(listing(&place.models).status, Status::Installed);
    let listed = place.models.delete("tiny").await.unwrap();
    assert_eq!(listed.status, Status::Available);
    assert!(listed.bundled);
    assert!(place.models.path("tiny").is_err());
    assert!(
        place.carried.path().join("ggml-tiny.bin").is_file(),
        "the file in the app stays"
    );
}

#[tokio::test]
async fn a_carried_model_that_does_not_match_its_checksum_is_not_offered() {
    let mut changed = payload(0);
    changed[SIZE / 2] ^= 1;
    let place = place(Some(changed));
    let listed = listing(&place.models);
    assert!(!listed.bundled);
    place.models.download("tiny").unwrap();
    assert!(
        place.models.path("tiny").is_err(),
        "asking does not make a changed file usable"
    );

    let short = place_short();
    assert!(!listing(&short.models).bundled);
}

fn place_short() -> Place {
    place(Some(payload(0)[..SIZE - 1].to_vec()))
}

#[test]
fn without_carried_models_nothing_changes() {
    let place = place(None);
    let listed = listing(&place.models);
    assert!(!listed.bundled);
    assert_eq!(listed.status, Status::Available);
    place.models.look_for_bundled_in(None);
    assert!(!listing(&place.models).bundled);
}

#[test]
fn the_release_build_fetches_the_pinned_models_the_app_knows() {
    let script = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/bundle_models.py"
    ))
    .unwrap();
    let tiny = CATALOGUE
        .iter()
        .find(|m| m.id == voice::models::BUNDLED)
        .unwrap();
    assert!(
        !tiny.english_only,
        "the default language is auto, which refuses an English model"
    );
    assert!(
        script.contains(tiny.sha256),
        "the script pins the checksum of {}",
        tiny.file
    );
    assert!(script.contains(tiny.file));
    assert!(
        script.contains("5359861c739e955e79d9a303bcbc70fb988958b1"),
        "the script pins the revision"
    );
    let workflow = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../.github/workflows/release.yml"
    ))
    .unwrap();
    assert!(workflow.contains("python3 scripts/bundle_models.py"));
}
