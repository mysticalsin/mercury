//! Model downloads against a server that misbehaves on purpose.

mod common;

use std::convert::Infallible;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use futures::StreamExt;
use voice::models::{CATALOGUE, Listing, Model, Status};
use voice::{Models, Voice};

const SIZE: usize = 3_000_000;

fn payload() -> Vec<u8> {
    (0..SIZE as u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect()
}

fn catalogue(file: &'static str, sha256: Option<&'static str>) -> &'static [Model] {
    let sum = ring::digest::digest(&ring::digest::SHA256, &payload());
    let sum: String = sum.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    Vec::leak(vec![Model {
        id: "test",
        name: "Test",
        file,
        bytes: SIZE as u64,
        sha256: sha256.unwrap_or_else(|| sum.leak()),
        english_only: true,
        quality: 1,
        speed: 1,
    }])
}

/// The `Range` header of every request.
type Seen = Arc<Mutex<Vec<Option<String>>>>;

async fn serve(State(seen): State<Seen>, Path(mode): Path<String>, headers: HeaderMap) -> Response {
    let range = headers.get(header::RANGE).map(|v| v.to_str().unwrap().to_string());
    let attempt = {
        let mut seen = seen.lock().unwrap();
        seen.push(range.clone());
        seen.len()
    };
    let from = range.map_or(0, |r| r.trim_start_matches("bytes=").trim_end_matches('-').parse::<usize>().unwrap());
    let from = if mode == "whole" { 0 } else { from };
    let mut body = payload()[from..].to_vec();
    let blocks = |body: Vec<u8>| -> Vec<Bytes> { body.chunks(50_000).map(Bytes::copy_from_slice).collect() };
    let body = match mode.as_str() {
        "private" => return Redirect::temporary("http://169.254.169.254/latest/meta-data").into_response(),
        "moved" => return Redirect::temporary("steady").into_response(),
        "busy" if attempt == 2 => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        "drops" | "busy" | "whole" if attempt == 1 => {
            // A third of the file, then the connection breaks.
            body.truncate(SIZE / 3);
            let broken = futures::stream::once(async {
                tokio::time::sleep(Duration::from_millis(100)).await;
                Err(std::io::Error::other("connection lost"))
            });
            Body::from_stream(futures::stream::iter(blocks(body).into_iter().map(Ok)).chain(broken))
        }
        "slow" => Body::from_stream(futures::stream::iter(blocks(body)).then(|block| async {
            tokio::time::sleep(Duration::from_millis(30)).await;
            Ok::<_, Infallible>(block)
        })),
        "long" => Body::from([body, vec![0; 100_000]].concat()),
        _ => Body::from(body),
    };
    if from > 0 {
        let range = format!("bytes {from}-{}/{SIZE}", SIZE - 1);
        return (StatusCode::PARTIAL_CONTENT, [(header::CONTENT_RANGE, range)], body).into_response();
    }
    body.into_response()
}

async fn server() -> (String, Seen) {
    let seen = Seen::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let app = Router::new().route("/{mode}", get(serve)).with_state(seen.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, seen)
}

fn now(models: &Models) -> Listing {
    models.list().remove(0)
}

async fn settle(models: &Models) -> Listing {
    let started = Instant::now();
    loop {
        let listing = now(models);
        if !matches!(listing.status, Status::Downloading | Status::Verifying) {
            return listing;
        }
        assert!(started.elapsed() < Duration::from_secs(30), "still {:?}", listing.status);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn files(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).map_or(0, Iterator::count)
}

#[tokio::test]
async fn nothing_is_downloaded_until_the_person_asks() {
    let dir = tempfile::tempdir().unwrap();
    let voice = Voice::open(dir.path().join("voice"));
    assert!(voice.models.list().iter().all(|m| m.status == Status::Available && m.downloaded == 0));
    assert!(voice.transcribe(None, "en", vec![0.0; 16_000]).await.unwrap_err().to_string().contains("Download"));
    assert!(voice.transcribe(Some("tiny.en"), "en", vec![]).await.unwrap_err().to_string().contains("Tiny"));
    assert!(voice.dictate(None, "en").is_err());
    assert_eq!(files(dir.path()), 0);
}

#[test]
fn an_english_model_never_hears_another_language() {
    let dir = tempfile::tempdir().unwrap();
    let models = Models::new(dir.path());
    let install = |id| {
        let model = CATALOGUE.iter().find(|m| m.id == id).unwrap();
        std::fs::File::create(dir.path().join(model.file)).unwrap().set_len(model.bytes).unwrap();
    };
    let why = |model, language| models.choose(model, language).unwrap_err().to_string();
    let best = |language| models.choose(None, language).unwrap();
    install("small.en");
    assert_eq!((best("en"), best("auto")), ("small.en".into(), "small.en".into()));
    assert!(why(None, "fr").contains("knows this language"));
    assert!(why(Some("small.en"), "fr").contains("only knows English"));
    install("tiny");
    install("base");
    assert_eq!((best("en"), best("auto"), best("fr")), ("small.en".into(), "base".into(), "base".into()));
    assert_eq!(models.choose(Some("tiny"), "fr").unwrap(), "tiny");
}

#[tokio::test]
async fn a_dropped_download_continues_where_it_stopped() {
    let (base, seen) = server().await;
    let dir = tempfile::tempdir().unwrap();
    let models = Models::from_source(dir.path(), catalogue("drops", None), &base);
    assert_eq!(models.download("test").unwrap().status, Status::Downloading);
    let last = settle(&models).await;
    assert_eq!((last.status, last.downloaded), (Status::Installed, SIZE as u64), "{:?}", last.error);
    assert_eq!(std::fs::read(models.path("test").unwrap()).unwrap(), payload());
    assert_eq!(*seen.lock().unwrap(), [None, Some(format!("bytes={}-", SIZE / 3))]);
    assert_eq!(files(dir.path()), 1, "the partial file is gone");
}

#[tokio::test]
async fn a_busy_server_does_not_cost_what_has_already_arrived() {
    let (base, seen) = server().await;
    let dir = tempfile::tempdir().unwrap();
    let models = Models::from_source(dir.path(), catalogue("busy", None), &base);
    models.download("test").unwrap();
    assert_eq!(settle(&models).await.status, Status::Installed);
    let range = Some(format!("bytes={}-", SIZE / 3));
    assert_eq!(*seen.lock().unwrap(), [None, range.clone(), range]);
}

#[tokio::test]
async fn a_server_that_cannot_resume_sends_the_file_again() {
    let (base, seen) = server().await;
    let dir = tempfile::tempdir().unwrap();
    let models = Models::from_source(dir.path(), catalogue("whole", None), &base);
    models.download("test").unwrap();
    assert_eq!(settle(&models).await.status, Status::Installed);
    assert_eq!(std::fs::read(models.path("test").unwrap()).unwrap(), payload());
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_stopped_download_reports_progress_and_continues_after_a_restart() {
    let (base, seen) = server().await;
    let dir = tempfile::tempdir().unwrap();
    let models = Models::from_source(dir.path(), catalogue("slow", None), &base);
    models.download("test").unwrap();
    let mut progress = vec![];
    while progress.last().is_none_or(|n| *n < 500_000) {
        progress.push(now(&models).downloaded);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(progress.is_sorted() && progress.iter().any(|n| (1..500_000).contains(n)), "{progress:?}");
    let started = Instant::now();
    let stopped = models.cancel("test").await.unwrap();
    assert!(started.elapsed() < Duration::from_millis(100));
    assert_eq!(stopped.status, Status::Available);
    assert!(stopped.downloaded >= 500_000 && models.path("test").is_err());
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(now(&models).downloaded, stopped.downloaded, "bytes arrived after the person stopped it");

    let again = Models::from_source(dir.path(), catalogue("slow", None), &base);
    assert_eq!(now(&again).downloaded, stopped.downloaded);
    again.download("test").unwrap();
    assert_eq!(settle(&again).await.status, Status::Installed);
    assert_eq!(seen.lock().unwrap()[1], Some(format!("bytes={}-", stopped.downloaded)));
    assert_eq!(std::fs::read(again.path("test").unwrap()).unwrap(), payload());
}

#[tokio::test]
async fn a_download_waits_for_a_check_that_was_just_stopped() {
    let (base, _) = server().await;
    let dir = tempfile::tempdir().unwrap();
    // The check of a large file holds it a moment longer than the person who stopped it waits.
    let held = std::fs::File::create(dir.path().join("steady.part")).unwrap();
    held.lock().unwrap();
    let models = Models::from_source(dir.path(), catalogue("steady", None), &base);
    models.download("test").unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    drop(held);
    let last = settle(&models).await;
    assert_eq!(last.status, Status::Installed, "{:?}", last.error);
}

#[tokio::test]
async fn deleting_removes_a_model_and_a_running_download() {
    let (base, _) = server().await;
    let dir = tempfile::tempdir().unwrap();
    let models = Models::from_source(dir.path(), catalogue("steady", None), &base);
    models.download("test").unwrap();
    assert_eq!(settle(&models).await.status, Status::Installed);
    assert_eq!(models.delete("test").await.unwrap().status, Status::Available);
    assert_eq!(files(dir.path()), 0);

    let models = Models::from_source(dir.path(), catalogue("slow", None), &base);
    models.download("test").unwrap();
    common::eventually_async(|| now(&models).downloaded > 100_000).await;
    assert_eq!(models.delete("test").await.unwrap().downloaded, 0);
    assert_eq!(files(dir.path()), 0);
}

#[tokio::test]
async fn a_file_with_another_checksum_is_refused_and_deleted() {
    let (base, _) = server().await;
    let dir = tempfile::tempdir().unwrap();
    let wrong = "0000000000000000000000000000000000000000000000000000000000000000";
    let models = Models::from_source(dir.path(), catalogue("steady", Some(wrong)), &base);
    models.download("test").unwrap();
    let last = settle(&models).await;
    assert_eq!((last.status, last.downloaded), (Status::Failed, 0));
    assert!(last.error.unwrap().contains("checksum"));
    assert!(models.path("test").is_err());
    assert_eq!(files(dir.path()), 0);
}

#[tokio::test]
async fn a_longer_file_than_published_is_refused() {
    let (base, _) = server().await;
    let dir = tempfile::tempdir().unwrap();
    let models = Models::from_source(dir.path(), catalogue("long", None), &base);
    models.download("test").unwrap();
    let last = settle(&models).await;
    assert_eq!((last.status, last.downloaded), (Status::Failed, 0));
}

#[tokio::test]
async fn redirects_are_followed_but_never_into_the_local_network() {
    let (base, _) = server().await;
    let dir = tempfile::tempdir().unwrap();
    let models = Models::from_source(dir.path(), catalogue("moved", None), &base);
    models.download("test").unwrap();
    assert_eq!(settle(&models).await.status, Status::Installed);
    models.delete("test").await.unwrap();

    let models = Models::from_source(dir.path(), catalogue("private", None), &base);
    models.download("test").unwrap();
    let last = settle(&models).await;
    assert_eq!(last.status, Status::Failed);
    assert!(models.path("test").is_err());
}

#[test]
fn the_catalogue_is_ordered_by_quality_and_then_speed() {
    let (whisper, packs): (Vec<_>, Vec<_>) = CATALOGUE.iter().partition(|m| !m.id.starts_with("tinyasr-"));
    assert!(whisper.is_sorted_by_key(|m| (std::cmp::Reverse(m.quality), std::cmp::Reverse(m.speed))));
    assert!(whisper.iter().all(|m| m.sha256.len() == 64 && m.bytes > 70_000_000));
    // TinyASR packs follow every Whisper model, so the best installed model stays Whisper when there is one.
    assert_eq!(packs.len(), 38);
    assert!(CATALOGUE.iter().position(|m| m.id.starts_with("tinyasr-")).unwrap() == whisper.len());
    assert!(packs.iter().all(|m| m.sha256.len() == 64 && m.bytes > 25_000_000 && !m.english_only));
}

/// Run with `cargo test -p voice --test downloads -- --ignored` before changing the catalogue.
#[tokio::test]
#[ignore = "asks the publisher about every model"]
async fn the_publisher_lists_the_same_sizes_and_checksums() {
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    for listing in Models::new("unused").list() {
        let answer = http.head(&listing.url).send().await.unwrap();
        let header = |name: &str| answer.headers()[name].to_str().unwrap().trim_matches('"').to_string();
        assert_eq!(header("x-linked-size"), listing.model.bytes.to_string(), "{}", listing.model.id);
        assert_eq!(header("x-linked-etag"), listing.model.sha256, "{}", listing.model.id);
    }
}
