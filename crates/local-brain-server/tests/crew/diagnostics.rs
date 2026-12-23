//! Saved diagnostics: what is listed is what is saved, and it holds nothing a person wrote.

use std::fs;
use std::io::{Cursor, Read};

use local_brain_server::diagnostics::Logs;
use reqwest::Method;
use tracing_subscriber::prelude::*;

use crate::case::Case;

const KEY: &str = "sk-ant-api03-Zm9vYmFyMTIzNDU2Nzg5";
const SENTENCE: &str = "Kim will leave the firm in March";
const ADDRESS: &str = "kim.larsen@example.invalid";

#[tokio::test]
async fn the_saved_zip_holds_the_listed_files_and_none_of_what_was_planted() {
    let case = Case::new();
    let (me, _) = case.studio().await;
    let logged = tracing_subscriber::registry().with(Logs::new(&case.folder()));
    tracing::subscriber::with_default(logged, || {
        tracing::error!(key = KEY, "Reply to {ADDRESS} failed: {SENTENCE}");
    });
    // A file as an earlier version could have left it, and one that is no log.
    let logs = case.folder().join("logs");
    fs::write(logs.join("mercury-2000-01-01.log"), format!("{KEY} {ADDRESS}\n")).unwrap();
    fs::write(logs.join("notes.txt"), SENTENCE).unwrap();

    let listed = me.get("/api/diagnostics").await;
    assert_eq!(listed["version"], env!("CARGO_PKG_VERSION"));
    assert!(listed["system"].as_str().unwrap().starts_with(std::env::consts::OS));
    let errors = listed["errors"].to_string();
    assert!(errors.contains("ERROR") && errors.contains("diagnostics.rs:"), "{errors}");
    assert!(![KEY, SENTENCE, ADDRESS].iter().any(|planted| errors.contains(planted)), "{errors}");
    let listed: Vec<_> = listed["files"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap()).collect();
    let reply = me.try_get("/api/diagnostics.zip").await;
    assert_eq!(reply.status(), 200);
    assert_eq!(reply.headers()["content-type"], "application/zip");
    let bytes = reply.bytes().await.unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes.to_vec())).unwrap();
    let (mut names, mut all) = (Vec::new(), String::new());
    for at in 0..zip.len() {
        let mut file = zip.by_index(at).unwrap();
        names.push(file.name().to_string());
        file.read_to_string(&mut all).unwrap();
    }
    assert_eq!(names, listed);
    assert_eq!(names[..2], ["about.txt", "logs/mercury-2000-01-01.log"]);
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(all.contains("ERROR") && all.contains("diagnostics.rs:"), "{all}");
    for planted in [KEY, SENTENCE, ADDRESS] {
        assert!(!all.contains(planted), "{planted} in {all}");
    }

    let stranger = me.http.request(Method::GET, format!("{}/api/diagnostics.zip", me.base)).send().await.unwrap();
    assert_eq!(stranger.status(), 401);
}

#[tokio::test]
async fn the_logs_can_be_cleared_and_nothing_beside_them_goes() {
    let case = Case::new();
    let (me, _) = case.studio().await;
    let logs = case.folder().join("logs");
    fs::create_dir_all(&logs).unwrap();
    fs::write(logs.join("mercury-2000-01-01.log"), "old line\n").unwrap();
    fs::write(logs.join("notes.txt"), SENTENCE).unwrap();
    assert!(me.get("/api/diagnostics").await["logs"].as_u64().unwrap() >= 9);

    let stranger = me.http.request(Method::POST, format!("{}/api/diagnostics/clear", me.base)).send().await.unwrap();
    assert!(!stranger.status().is_success());
    assert!(logs.join("mercury-2000-01-01.log").exists());

    assert_eq!(me.post("/api/diagnostics/clear", serde_json::json!({})).await["logs"], 0);
    assert!(!logs.join("mercury-2000-01-01.log").exists());
    assert!(logs.join("notes.txt").exists());
}
