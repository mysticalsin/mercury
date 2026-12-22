//! What Mercury does on its own while it is open: automations with a schedule, and apps and
//! accounts that a person has connected.

use std::time::Duration;

use chrono::{DateTime, Local, Utc};
use workspace_core::{list_connectors, sync_connector};

use crate::AppState;
use crate::cloud_sync::sync_oauth_provider;
use crate::oauth::{OAuthProvider, list_oauth_providers};

const TICK: Duration = Duration::from_secs(20);
const APPS_EVERY: i64 = 15;

/// Runs until the program ends.
pub(crate) async fn run(app: AppState) {
    let mut before = Local::now();
    loop {
        tokio::time::sleep(TICK).await;
        let now = Local::now();
        tick(&app, before, now).await;
        before = now;
    }
}

pub(crate) async fn tick(app: &AppState, from: DateTime<Local>, to: DateTime<Local>) {
    let _ = app
        .work(move |v| {
            for outcome in orbs_runtime::run_schedules(v, from, to) {
                if let Err(why) = outcome {
                    tracing::warn!("An automation did not run on its schedule: {why}");
                }
            }
            for connector in list_connectors(v) {
                if connector.enabled && !connector.paused && is_due(connector.last_synced_at.as_deref(), APPS_EVERY) {
                    // The reason is kept with the connector and shown there.
                    let _ = sync_connector(v, &connector.id, None);
                }
            }
            Ok(())
        })
        .await;
    let vault = app.current_vault();
    for account in list_oauth_providers(vault.root(), &app.public_url, &app.pending_oauth) {
        let every = i64::from(account.sync_interval_mins);
        if account.connected
            && !account.paused
            && every > 0
            && is_due(account.last_sync_at.as_deref(), every)
            && let Some(provider) = OAuthProvider::from_str_id(&account.id)
        {
            let _ = sync_oauth_provider(&vault, provider).await;
        }
    }
}

fn is_due(last: Option<&str>, minutes: i64) -> bool {
    let last = last.and_then(|t| DateTime::parse_from_rfc3339(t).ok());
    last.is_none_or(|t| Utc::now() - t.to_utc() >= chrono::Duration::minutes(minutes))
}
