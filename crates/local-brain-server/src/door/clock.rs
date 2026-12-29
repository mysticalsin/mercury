//! The clock for the automations kept in people's notes. It runs whether or not anybody is signed in,
//! and each automation works in the notes of its own person only.

use std::sync::{Arc, Weak};

use chrono::{DateTime, Local};

use super::Inner;
use super::layout::Layout;

/// Whether anything may start by itself. After a restore that waits for the owner's word.
fn starts(store: &crew_core::Store) -> bool {
    matches!(store.read(crew_core::keep::server::resting), Ok(false))
}

pub(super) async fn run(door: Weak<Inner>, notes: Arc<Layout>) {
    let time = |door: &Inner| DateTime::from_timestamp_millis(door.now()).unwrap_or_default().with_timezone(&Local);
    let Some(mut before) = door.upgrade().map(|door| time(&door)) else { return };
    let mut keeping: Option<tokio::task::JoinHandle<()>> = None;
    let mut copying: Option<tokio::task::JoinHandle<()>> = None;
    loop {
        let Some(open) = door.upgrade() else { return };
        let (tick, closed) = (open.options.tick, open.streams.closed());
        drop(open);
        tokio::select! {
            () = closed.cancelled() => return,
            () = tokio::time::sleep(tick) => {}
        }
        let Some(open) = door.upgrade() else { return };
        let (now, store, notes) = (time(&open), open.store.clone(), notes.clone());
        // Connected accounts are copied with every browser closed, each into its own person's notes.
        // A slow vendor holds up no automation.
        if copying.as_ref().is_none_or(|done| done.is_finished()) {
            let (notes, address, store) = (notes.clone(), open.address.clone(), open.store.clone());
            copying = Some(tokio::spawn(async move {
                let pending = crate::oauth::new_pending_oauth_store();
                // Not on a server that rests after a restore: it may be a second one, for practice, and
                // renewing the same sign-ins there can end those of the first.
                let people = move || if starts(&store) { notes.kept() } else { Default::default() };
                let people = tokio::task::spawn_blocking(people).await.unwrap_or_default();
                for (person, vault) in people {
                    let copy = crate::background::accounts(&vault, &address, &pending, now.to_utc());
                    agent_engine::meter::for_person(person, copy).await;
                }
            }));
        }
        // On a thread of its own, one at a time, so that a long backup holds up no automation.
        if keeping.as_ref().is_none_or(|done| done.is_finished()) {
            keeping = Some(tokio::task::spawn_blocking(move || open.keep()));
        } else {
            drop(open);
        }
        let looked = tokio::task::spawn_blocking(move || {
            // After a restore no automation starts by itself until the owner says so. A time that
            // goes by meanwhile is not made up for.
            let starts = starts(&store);
            for (person, vault) in notes.kept() {
                // Their own day, in the time zone they chose.
                let day = store.read(|db| crew_core::settings::chosen_day(db, &person)).ok().flatten();
                let zoned = |db: &_| crew_core::settings::chosen_span(db, &person, before.to_utc(), now.to_utc());
                let vault = vault.on_day(day);
                // How long their transcripts stay is theirs to say too.
                crate::meeting_keep::expire_transcripts(&vault);
                if !starts {
                    continue;
                }
                // "9 o'clock" is theirs, not the server's.
                let ran = match store.read(zoned).ok().flatten() {
                    Some((from, to)) => orbs_runtime::run_schedules(&vault, from, to),
                    None => orbs_runtime::run_schedules(&vault, before, now),
                };
                for outcome in ran {
                    if let Err(why) = outcome {
                        tracing::warn!("An automation did not run on its schedule: {why}");
                    }
                }
            }
        });
        if let Err(error) = looked.await {
            tracing::error!("automations: {error}");
        }
        before = now;
    }
}
