//! The one line a server sends to the address in `MERCURY_ALERT_URL`, which only whoever runs the
//! server can set: when a backup or its check fails, and when room runs short. At most once a day for
//! each reason, and with no name, path or number of anything that is kept.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// The reason, and what is said.
pub(super) const BACKUP: (&str, &str) =
    ("backup", "Mercury: a backup or its check failed. Open Settings, This server, and see why.");
pub(super) const ROOM: (&str, &str) = ("room", "Mercury: the disk of the server is running out of room.");
const START: (&str, &str) =
    ("start", "Mercury: the server did not start, for lack of room on its disk. Make the disk larger.");

const DAY: i64 = 24 * 60 * 60 * 1000;

pub(super) struct Alerts {
    url: Option<String>,
    /// When each reason was last said, kept so that a restart does not say it again.
    file: PathBuf,
    sent: Mutex<BTreeMap<String, i64>>,
}

impl Alerts {
    pub fn new(url: Option<String>, data: &Path) -> Self {
        let file = data.join("alerts.json");
        let sent = fs::read(&file).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
        Self { url, file, sent: Mutex::new(sent) }
    }

    /// Waits for the answer, so only from a thread of the runtime that may block.
    pub fn send(&self, (reason, line): (&'static str, &'static str), now: i64) {
        if let Some(url) = self.due(reason, now) {
            tokio::runtime::Handle::current().block_on(post(url, line));
        }
    }

    /// Where to say `reason` now, if anywhere. It counts as said from here on.
    fn due(&self, reason: &str, now: i64) -> Option<&str> {
        let url = self.url.as_deref()?;
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        if sent.get(reason).is_some_and(|at| (0..DAY).contains(&(now - at))) {
            return None;
        }
        sent.insert(reason.into(), now);
        // Not written on a disk that is full. Then only this run of the server remembers it.
        let _ = fs::write(&self.file, serde_json::to_vec(&*sent).unwrap_or_default());
        Some(url)
    }
}

/// A start refused for lack of room, told before the server is up. A host starts a stopped server
/// again and again, so this too is said at most once a day.
pub(super) async fn refused_start(url: &str, data: &Path) {
    let (reason, line) = START;
    let alerts = Alerts::new(Some(url.into()), data);
    if let Some(url) = alerts.due(reason, crew_core::now()) {
        post(url, line).await;
    }
}

/// The log never holds the address: it can carry a secret.
async fn post(url: &str, line: &'static str) {
    let sent = async {
        let url = guard::net::validate_outbound_url_ssrf(url, true).await?;
        let client = guard::net::client_builder().timeout(Duration::from_secs(10)).build();
        let client = client.map_err(|error| error.to_string())?;
        let answer = client.post(url).body(line).send().await.map_err(|error| error.without_url().to_string())?;
        answer.error_for_status().map(drop).map_err(|error| error.without_url().to_string())
    };
    let sent: std::result::Result<(), String> = sent.await;
    if sent.is_err() {
        tracing::warn!("The alert could not be sent. Check MERCURY_ALERT_URL.");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn a_start_refused_again_and_again_is_told_once_a_day() {
        let hook = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let url = format!("http://127.0.0.1:{}/alert", hook.local_addr().unwrap().port());
        guard::policy::stand_in_for_test(&url);
        let heard = Arc::new(AtomicUsize::new(0));
        let count = heard.clone();
        tokio::spawn(async move {
            while let Ok((mut from, _)) = hook.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                let _ = from.read(&mut [0; 1024]).await;
                let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
                let _ = from.write_all(answer).await;
            }
        });
        let data = tempfile::tempdir().unwrap();
        // A host starts a server that stopped again and again, each time a new run of it.
        for _ in 0..3 {
            super::refused_start(&url, data.path()).await;
        }
        assert_eq!(heard.load(Ordering::SeqCst), 1);
    }
}
