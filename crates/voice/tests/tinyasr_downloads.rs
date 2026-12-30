//! TinyASR pack downloads against a local server that serves the published files.
//!
//! The files are the pinned ones, fetched with curl and checked by SHA-256 beforehand. Point
//! `MERCURY_TEST_MODELS` at the folder that holds `en-es-it-pt.tzf.gz`, `fr-de.tzf.gz`,
//! `silero_vad.onnx.gz` and `tinylid.bin.gz`. Without them the tests say so and stop.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::routing::get;
use voice::models::{CATALOGUE, Status};
use voice::{Models, tinyasr};

type Seen = Arc<Mutex<Vec<String>>>;

fn fixtures() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("MERCURY_TEST_MODELS")?);
    let needed = ["en-es-it-pt.tzf.gz", "fr-de.tzf.gz", "silero_vad.onnx.gz", "tinylid.bin.gz"];
    needed.iter().all(|f| dir.join(f).is_file()).then_some(dir)
}

macro_rules! fixtures_or_skip {
    () => {
        match fixtures() {
            Some(dir) => dir,
            None => {
                eprintln!("skipped: set MERCURY_TEST_MODELS to a folder with the pinned TinyASR files");
                return;
            }
        }
    };
}

async fn serve_file(State((dir, seen)): State<(PathBuf, Seen)>, UrlPath(name): UrlPath<String>) -> (StatusCode, Vec<u8>) {
    seen.lock().unwrap().push(name.clone());
    // Slow enough that two downloads overlap.
    tokio::time::sleep(Duration::from_millis(200)).await;
    match std::fs::read(dir.join(&name)) {
        Ok(bytes) => (StatusCode::OK, bytes),
        Err(_) => (StatusCode::NOT_FOUND, vec![]),
    }
}

async fn server(dir: &Path) -> (String, Seen) {
    let seen = Seen::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let app = Router::new().route("/{name}", get(serve_file)).with_state((dir.to_path_buf(), seen.clone()));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, seen)
}

fn status(models: &Models, id: &str) -> (Status, Option<String>) {
    let listing = models.list().into_iter().find(|m| m.model.id == id).unwrap();
    (listing.status, listing.error)
}

async fn settle(models: &Models, ids: &[&str]) {
    let started = Instant::now();
    loop {
        let busy = ids.iter().any(|id| matches!(status(models, id).0, Status::Downloading | Status::Verifying));
        if !busy {
            return;
        }
        assert!(started.elapsed() < Duration::from_secs(120), "still downloading");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn sum(path: &Path) -> String {
    let data = std::fs::read(path).unwrap();
    ring::digest::digest(&ring::digest::SHA256, &data).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn shared_ok(dir: &Path) -> bool {
    tinyasr::SHARED.iter().all(|s| {
        let path = dir.join("tinyasr").join(s.file);
        path.is_file() && sum(&path) == s.sha256
    })
}

#[test]
fn a_pack_is_listed_with_the_address_it_is_downloaded_from() {
    let dir = tempfile::tempdir().unwrap();
    let models = Models::new(dir.path());
    let listed: HashMap<_, _> = models.list().into_iter().map(|l| (l.model.id, l.url)).collect();
    assert_eq!(listed["tinyasr-fr-de"], format!("{}fr-de.tzf.gz", tinyasr::SOURCE));
    assert_eq!(listed["tinyasr-en-es-it-pt"], format!("{}en-es-it-pt.tzf.gz", tinyasr::SOURCE));
    assert!(listed["tiny"].starts_with(voice::models::SOURCE) && listed["tiny"].ends_with("ggml-tiny.bin"));
    assert_eq!(CATALOGUE.iter().filter(|m| tinyasr::is_pack(m.id)).count(), 38);
}

#[tokio::test]
async fn packs_downloaded_together_share_whole_files_and_keep_them_until_the_last_pack_goes() {
    let from = fixtures_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let (base, seen) = server(&from).await;
    let models = Models::from_source(dir.path(), &CATALOGUE, &base);
    let packs = ["tinyasr-en-es-it-pt", "tinyasr-fr-de"];
    for id in packs {
        models.download(id).unwrap();
    }
    settle(&models, &packs).await;
    for id in packs {
        assert_eq!(status(&models, id), (Status::Installed, None), "{id}");
        assert!(models.path(id).is_ok(), "{id}");
    }
    assert!(shared_ok(dir.path()), "shared files missing or damaged");
    let names = seen.lock().unwrap().clone();
    assert!(names.iter().all(|n| !n.contains('/')), "asked for a folder path: {names:?}");

    // Deleting one pack keeps the files the other pack needs.
    models.delete("tinyasr-fr-de").await.unwrap();
    assert!(shared_ok(dir.path()));
    assert!(models.path("tinyasr-en-es-it-pt").is_ok());
    // Deleting the last pack removes them.
    models.delete("tinyasr-en-es-it-pt").await.unwrap();
    assert!(tinyasr::SHARED.iter().all(|s| !dir.path().join("tinyasr").join(s.file).exists()));
}

#[tokio::test]
async fn deleting_one_pack_keeps_the_shared_files_of_a_pack_still_downloading() {
    let from = fixtures_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let (base, _) = server(&from).await;
    let models = Models::from_source(dir.path(), &CATALOGUE, &base);
    models.download("tinyasr-en-es-it-pt").unwrap();
    settle(&models, &["tinyasr-en-es-it-pt"]).await;
    assert_eq!(status(&models, "tinyasr-en-es-it-pt").0, Status::Installed);

    models.download("tinyasr-fr-de").unwrap();
    models.delete("tinyasr-en-es-it-pt").await.unwrap();
    settle(&models, &["tinyasr-fr-de"]).await;
    assert_eq!(status(&models, "tinyasr-fr-de"), (Status::Installed, None));
    assert!(shared_ok(dir.path()));
    assert!(models.path("tinyasr-fr-de").is_ok());
}

#[tokio::test]
async fn a_stopped_pack_download_is_not_installed_and_can_be_downloaded_again() {
    let from = fixtures_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let (base, _) = server(&from).await;
    let models = Models::from_source(dir.path(), &CATALOGUE, &base);
    models.download("tinyasr-fr-de").unwrap();
    models.cancel("tinyasr-fr-de").await.unwrap();
    assert_ne!(status(&models, "tinyasr-fr-de").0, Status::Installed);
    assert!(models.path("tinyasr-fr-de").is_err());
    models.download("tinyasr-fr-de").unwrap();
    settle(&models, &["tinyasr-fr-de"]).await;
    assert_eq!(status(&models, "tinyasr-fr-de"), (Status::Installed, None));
    assert!(shared_ok(dir.path()));
}

#[tokio::test]
async fn a_damaged_shared_file_is_downloaded_again_with_the_next_pack() {
    let from = fixtures_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let (base, _) = server(&from).await;
    let models = Models::from_source(dir.path(), &CATALOGUE, &base);
    models.download("tinyasr-en-es-it-pt").unwrap();
    settle(&models, &["tinyasr-en-es-it-pt"]).await;
    let vad = dir.path().join("tinyasr").join(tinyasr::VAD.file);
    let mut bytes = std::fs::read(&vad).unwrap();
    bytes[100] ^= 0xff;
    std::fs::write(&vad, &bytes).unwrap();
    models.download("tinyasr-fr-de").unwrap();
    settle(&models, &["tinyasr-fr-de"]).await;
    assert_eq!(status(&models, "tinyasr-fr-de"), (Status::Installed, None));
    assert!(shared_ok(dir.path()));
}

// A second downloader opens the partial file while the first one holds it. The first one finishes and moves that
// file into place. The second one must not then download into the installed model. Needs no model files.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_downloader_that_waited_for_another_keeps_the_model_it_installed() {
    use std::io::Write;
    static CATALOG: [voice::models::Model; 1] = [voice::models::Model {
        id: "small",
        name: "Small",
        file: "small.bin",
        bytes: 16,
        sha256: "0828e0d8b4d91bd523bbb3f540840443dff35c89733c3e8cd4e7f7975ebbd389",
        english_only: false,
        quality: 1,
        speed: 1,
    }];
    let dir = tempfile::tempdir().unwrap();
    let served = tempfile::tempdir().unwrap();
    std::fs::write(served.path().join("small.bin"), b"bad model bytes!").unwrap();
    let (base, seen) = server(served.path()).await;
    let models = Models::from_source(dir.path(), &CATALOG, &base);

    let part = dir.path().join("small.bin.part");
    let mut first = std::fs::OpenOptions::new().create(true).append(true).open(&part).unwrap();
    first.try_lock().unwrap();
    models.download("small").unwrap();

    // Wait until the second downloader has opened the partial file and is waiting for the lock.
    let started = Instant::now();
    loop {
        let open = std::fs::read_dir("/proc/self/fd")
            .unwrap()
            .flatten()
            .filter_map(|e| std::fs::read_link(e.path()).ok())
            .filter(|p| p == &part)
            .count();
        if open >= 2 {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "the second downloader did not open the partial file");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    first.write_all(b"good model bytes").unwrap();
    let final_path = dir.path().join("small.bin");
    std::fs::rename(&part, &final_path).unwrap();
    drop(first);

    // The listing already says installed, so wait until the second downloader lets go of the file.
    let started = Instant::now();
    loop {
        let open = std::fs::read_dir("/proc/self/fd")
            .unwrap()
            .flatten()
            .filter_map(|e| std::fs::read_link(e.path()).ok())
            .filter(|p| p == &final_path)
            .count();
        assert_eq!(
            std::fs::read(&final_path).unwrap().len(),
            16,
            "the second downloader truncated the installed model"
        );
        assert!(seen.lock().unwrap().is_empty(), "the second downloader asked the server again");
        if open == 0 {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "the second downloader did not finish");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(std::fs::read(&final_path).unwrap(), b"good model bytes");
    assert!(models.path("small").is_ok());
    assert!(seen.lock().unwrap().is_empty(), "the second downloader asked the server again");
}
