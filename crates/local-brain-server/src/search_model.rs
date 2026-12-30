//! Downloads the search model once a person has agreed, and says how far it is.

use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use reqwest::header::LOCATION;
use reqwest::{Client, Url};
use serde_json::{Value, json};
use workspace_core::embed::{self, MODEL};
use workspace_core::{FormatError, WorkspaceVault};

use crate::security::validate_outbound_url_ssrf;

#[derive(Default)]
struct Progress {
    running: bool,
    received: u64,
    problem: Option<String>,
}

fn progress() -> MutexGuard<'static, Progress> {
    static PROGRESS: Mutex<Progress> = Mutex::new(Progress { running: false, received: 0, problem: None });
    PROGRESS.lock().expect("download progress")
}

pub fn status(vault: &WorkspaceVault) -> Value {
    let now = progress();
    json!({
        "engine": vault.search_engine(),
        "installed": embed::installed().is_some(),
        "bundled": embed::bundled_dir().is_some(),
        "downloading": now.running,
        "receivedBytes": now.received,
        "totalBytes": MODEL.size(),
        "problem": now.problem,
        "name": MODEL.name,
        "source": MODEL.source,
        "license": MODEL.license
    })
}

/// Begins the download unless it is running or done. `status` tells how it goes.
pub fn start(vault: WorkspaceVault) {
    {
        let mut now = progress();
        if now.running || embed::installed().is_some() {
            return;
        }
        // The app carries the model: agreeing uses it, and nothing is downloaded.
        if embed::bundled_dir().is_some() {
            *now = Progress { running: true, ..Default::default() };
            drop(now);
            // Loading the model and embedding what is already saved can take a while on a large vault,
            // so it runs off the async worker, as the download path does. `status` says when it is done.
            tokio::spawn(async move {
                let outcome = tokio::task::spawn_blocking(move || {
                    embed::agree_to_bundled()?;
                    vault.sync_index().map(drop).map_err(|e| e.to_string())
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
                let mut now = progress();
                now.running = false;
                now.problem = outcome.err();
            });
            return;
        }
        *now = Progress { running: true, ..Default::default() };
    }
    tokio::spawn(async move {
        let mut files = Vec::new();
        let mut outcome = Ok(());
        for file in MODEL.files {
            match fetch(file.url, file.size, false, |n| progress().received += n).await {
                Ok(content) => files.push((file.name, content)),
                Err(why) => {
                    outcome = Err(why);
                    break;
                }
            }
        }
        if outcome.is_ok() {
            let install = move || {
                embed::install(&files)?;
                vault.sync_index().map(drop).map_err(|e| e.to_string())
            };
            outcome = tokio::task::spawn_blocking(install).await.unwrap_or_else(|e| Err(e.to_string()));
        }
        let mut now = progress();
        now.running = false;
        now.problem = outcome.err();
    });
}

pub fn remove(vault: &WorkspaceVault) -> Result<(), FormatError> {
    progress().problem = None;
    vault.remove_search_model()
}

pub(crate) fn client() -> Result<Client, String> {
    let client = guard::net::client_builder().connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(30)).user_agent("Mercury");
    client.build().map_err(|e| e.to_string())
}

/// Gets one file of a known size. Each redirect is checked like a new address.
async fn fetch(url: &str, size: u64, loopback: bool, on: impl Fn(u64)) -> Result<Vec<u8>, String> {
    let client = client()?;
    let lost = |e: reqwest::Error| format!("The search model could not be downloaded: {}", e.without_url());
    let mut url = Url::parse(url).map_err(|e| e.to_string())?;
    for _ in 0..5 {
        validate_outbound_url_ssrf(url.as_str(), loopback).await?;
        let mut response = client.get(url.clone()).send().await.map_err(lost)?;
        if response.status().is_redirection() {
            let next = response.headers().get(LOCATION).and_then(|l| l.to_str().ok()).and_then(|l| url.join(l).ok());
            url = next.ok_or("The search model could not be downloaded: the server sent a redirect without an address.")?;
            continue;
        }
        if !response.status().is_success() {
            return Err(format!("The search model could not be downloaded: the server answered {}.", response.status()));
        }
        let mut content = Vec::with_capacity(size as usize);
        while let Some(part) = response.chunk().await.map_err(lost)? {
            content.extend_from_slice(&part);
            on(part.len() as u64);
            if content.len() as u64 > size {
                break;
            }
        }
        if content.len() as u64 != size {
            return Err("The search model could not be downloaded: the file does not have its published size.".into());
        }
        return Ok(content);
    }
    Err("The search model could not be downloaded: the server redirected too often.".into())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use axum::Router;
    use axum::response::Redirect;
    use axum::routing::get;

    use super::*;

    #[tokio::test]
    async fn a_file_is_taken_only_whole_and_only_from_checked_addresses() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new()
            .route("/file", get(|| async { "hello" }))
            .route("/moved", get(|| async { Redirect::temporary("/file") }))
            .route("/loop", get(|| async { Redirect::temporary("/loop") }))
            .route("/inside", get(|| async { Redirect::temporary("http://169.254.169.254/latest") }));
        tokio::spawn(async move { axum::serve(listener, app).await });
        let seen = AtomicU64::new(0);
        let count = |n| {
            seen.fetch_add(n, Ordering::Relaxed);
        };
        let get = async |path: &str, size| fetch(&format!("{base}{path}"), size, true, count).await;
        assert_eq!(get("/moved", 5).await.unwrap(), b"hello");
        assert_eq!(seen.load(Ordering::Relaxed), 5);
        assert!(get("/file", 4).await.unwrap_err().contains("published size"));
        assert!(get("/file", 6).await.unwrap_err().contains("published size"));
        assert!(get("/none", 6).await.unwrap_err().contains("404"));
        assert!(get("/loop", 6).await.unwrap_err().contains("too often"));
        assert!(get("/inside", 6).await.is_err());
        assert!(fetch(&format!("{base}/file"), 5, false, |_| ()).await.is_err(), "the real download never goes to this computer");
    }
}
