//! What Mercury does on its own while it is open: automations with a schedule, and apps and
//! accounts that a person has connected.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, Local, Utc};
use workspace_core::{WorkspaceVault, list_connectors, sync_connector};

use crate::AppState;
use crate::cloud_sync::{start_again_if_stalled, sync_oauth_provider};
use crate::oauth::{OAuthProvider, PendingOAuthStore, list_oauth_providers};

const TICK: Duration = Duration::from_secs(20);
const APPS_EVERY: i64 = 15;
const FEEDS_EVERY: i64 = 60;
/// The longest wait between two tries of something that keeps failing, in minutes.
const LONGEST_WAIT: i64 = 24 * 60;

/// How often in a row something failed and when it was last tried. Kept while Mercury runs.
type Failures = HashMap<String, (u32, DateTime<Utc>)>;

fn failures() -> MutexGuard<'static, Option<Failures>> {
    static FAILURES: Mutex<Option<Failures>> = Mutex::new(None);
    FAILURES.lock().unwrap_or_else(|held| held.into_inner())
}

/// A success moves `last`. A failure does not, so without this it would be tried at every tick.
fn waits(key: &str, every: i64, now: DateTime<Utc>) -> bool {
    failures().get_or_insert_default().get(key).is_some_and(|(times, at)| {
        let wait = every.saturating_mul(1 << (times - 1).min(10)).min(LONGEST_WAIT.max(every));
        now - *at < chrono::Duration::minutes(wait)
    })
}

fn tried(key: String, worked: bool, now: DateTime<Utc>) {
    let mut failures = failures();
    let failures = failures.get_or_insert_default();
    if worked {
        failures.remove(&key);
    } else {
        let times = failures.get(&key).map_or(0, |(times, _)| *times);
        failures.insert(key, (times.saturating_add(1), now));
    }
}

fn key(vault: &Path, id: &str) -> String {
    format!("{}\n{id}", vault.display())
}

/// Runs until the program ends.
pub(crate) async fn run(app: AppState) {
    // What came to its time while Mercury was closed goes now.
    let runs = app.clone();
    let _ = app.work(move |v| { crate::meeting_keep::expire(&runs, v); Ok(()) }).await;
    let mut before = Local::now();
    loop {
        tokio::time::sleep(TICK).await;
        let now = Local::now();
        tick(&app, before, now).await;
        // Beside the rest: a large copy must not hold up the automations.
        drop(tokio::spawn(crate::company_link::copy_backups(app.clone())));
        before = now;
    }
}

pub(crate) async fn tick(app: &AppState, from: DateTime<Local>, to: DateTime<Local>) {
    let now = to.to_utc();
    let runs = app.clone();
    let _ = app
        .work(move |v| {
            crate::meeting_keep::expire(&runs, v);
            // A lock can arrive from another computer, with nobody here to tell.
            if let Err(why) = runs.note_locks_changed() {
                tracing::warn!("Runs that read locked notes could not be checked: {why}");
            }
            for outcome in orbs_runtime::run_schedules(v, from, to) {
                if let Err(why) = outcome {
                    tracing::warn!("An automation did not run on its schedule: {why}");
                }
            }
            // These copy from folders and apps of the machine, which a server never does.
            let connectors = if guard::policy::on_server() { Vec::new() } else { list_connectors(v) };
            for connector in connectors {
                let id = key(v.root(), &connector.id);
                if connector.id != "feeds" && connector.enabled && !connector.paused && is_due(connector.last_synced_at.as_deref(), APPS_EVERY, now) && !waits(&id, APPS_EVERY, now) {
                    // The reason is kept with the connector and shown there.
                    let worked = sync_connector(v, &connector.id, None).is_ok();
                    tried(id, worked, now);
                }
            }
            Ok(())
        })
        .await;
    let vault = app.current_vault();
    // Feeds are read over the web, and nobody is there to be asked.
    if !guard::policy::on_server()
        && let Some(feeds) = list_connectors(&vault).into_iter().find(|c| c.id == "feeds")
    {
        let id = key(vault.root(), &feeds.id);
        if feeds.enabled && !feeds.paused && is_due(feeds.last_synced_at.as_deref(), FEEDS_EVERY, now) && !waits(&id, FEEDS_EVERY, now) {
            let worked = crew_core::feeds::sync(app.web_config(&vault), vault.clone(), false).await.is_ok();
            tried(id, worked, now);
        }
    }
    accounts(&vault, &app.public_url, &app.pending_oauth, now).await;
    if !guard::policy::on_server() {
        // On its own, so that a large file on a slow line holds nothing else up.
        let app = app.clone();
        tokio::spawn(async move { crate::company_link::step::tick(&app).await });
    }
}

/// Copies what is due from the accounts connected in one person's notes.
pub(crate) async fn accounts(vault: &WorkspaceVault, public_url: &str, pending: &PendingOAuthStore, now: DateTime<Utc>) {
    for mut account in list_oauth_providers(vault.root(), public_url, pending) {
        // A first copy stuck for a day is tried again now, whatever it had to wait.
        if account.connected
            && account.last_sync_at.is_none()
            && let Some(provider) = OAuthProvider::from_str_id(&account.id)
            && start_again_if_stalled(vault, provider, now)
        {
            tried(key(vault.root(), &account.id), true, now);
            account.last_sync_at = None;
        }
        let every = i64::from(account.sync_interval_mins);
        if account.connected
            && !account.paused
            && every > 0
            && is_due(account.last_sync_at.as_deref(), every, now)
            && !waits(&key(vault.root(), &account.id), every, now)
            && let Some(provider) = OAuthProvider::from_str_id(&account.id)
        {
            let worked = sync_oauth_provider(vault, provider).await.is_ok();
            tried(key(vault.root(), &account.id), worked, now);
        }
    }
}

fn is_due(last: Option<&str>, minutes: i64, now: DateTime<Utc>) -> bool {
    let last = last.and_then(|t| DateTime::parse_from_rfc3339(t).ok());
    last.is_none_or(|t| now - t.to_utc() >= chrono::Duration::minutes(minutes))
}
