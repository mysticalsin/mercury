//! Locking a meeting, how long its sound and transcript live, playing from a line, and deleting
//! a meeting from every place it is in.

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use workspace_core::{FormatError, MeetingEdit, WorkspaceVault, atomic_write};

use crate::AppState;
use crate::agent::about_meeting;
use crate::reply::{Answer, Fault};

type App = State<AppState>;

const CHOICE: &str = ".rain/meeting-keep.json";
const REMOVED: &str = "(The transcript was removed after the time set on the Meetings page.)";
const MOST_DAYS: u32 = 3650;

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Keep {
    /// Days the sound is kept after the note is made. 0 deletes it then.
    pub sound_days: u32,
    /// Days a transcript is kept after the day of the meeting. 0 keeps it.
    pub transcript_days: u32,
}

pub(crate) fn choice(vault: &WorkspaceVault) -> Keep {
    let read = std::fs::read(vault.root().join(CHOICE)).ok();
    read.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

pub(crate) fn router() -> Router<AppState> {
    let router = Router::new()
        .route("/api/meetings/keep", get(shown).put(set))
        .route("/api/meetings/{id}/lock", post(lock))
        .route("/api/meetings/{id}/unlock", post(unlock))
        .route("/api/meetings/{id}/places", get(places))
        .route("/api/meetings/{id}/delete", post(delete));
    #[cfg(feature = "desk")]
    let router = router.route("/api/meetings/{id}/sound", get(sound::play));
    router
}

async fn shown(State(app): App) -> Answer {
    app.work(|vault| Ok(Json(json!(choice(vault))))).await
}

#[derive(Deserialize)]
struct Chosen {
    #[serde(flatten)]
    keep: Keep,
    /// The person saw how many transcripts go at once.
    #[serde(default)]
    confirmed: bool,
}

async fn set(State(app): App, Json(Chosen { keep, confirmed }): Json<Chosen>) -> Answer {
    if keep.sound_days > MOST_DAYS || keep.transcript_days > MOST_DAYS {
        return Err(Fault::from(format!("Choose at most {MOST_DAYS} days.")));
    }
    app.work(move |vault| {
        // A limit that removes something at once is saved only after the person was told.
        let removes = past_their_time(vault, keep.transcript_days).len();
        if removes > 0 && !confirmed {
            return Ok(Json(json!({ "removes": removes })));
        }
        atomic_write(&vault.root().join(CHOICE), json!(keep).to_string().as_bytes())?;
        Ok(Json(json!(keep)))
    })
    .await
}

#[derive(Deserialize)]
struct Passphrase {
    passphrase: String,
}

async fn lock(State(app): App, Path(id): Path<String>, Json(with): Json<Passphrase>) -> Answer {
    let runs = app.clone();
    app.work(move |vault| {
        vault.meeting(&id)?;
        let key = sound::take_key(&runs, vault, &id)?;
        if let Err(why) = vault.lock_meeting(&id, &with.passphrase, key.clone()) {
            sound::give_key(&runs, vault, &id, key.as_deref())?;
            return Err(why.into());
        }
        // The conversations and the runs that quote it close with it.
        about_meeting::hide_locked(vault.root(), &id)?;
        runs.note_locks_changed()?;
        Ok(Json(json!({ "ok": true })))
    })
    .await
}

async fn unlock(State(app): App, Path(id): Path<String>, Json(with): Json<Passphrase>) -> Answer {
    let runs = app.clone();
    app.work(move |vault| {
        let (meeting, key) = vault.unlock_meeting(&id, &with.passphrase).map_err(|error| match error {
            FormatError::Validation(why) => Fault::new(axum::http::StatusCode::UNAUTHORIZED, why),
            other => other.into(),
        })?;
        sound::give_key(&runs, vault, &id, key.as_deref())?;
        if let Err(why) = runs.note_locks_changed() {
            tracing::warn!("After an unlock: {why}");
        }
        Ok(Json(json!({ "ok": true, "meeting": meeting })))
    })
    .await
}

/// Every place a meeting is in, for the person to choose what goes.
async fn places(State(app): App, Path(id): Path<String>) -> Answer {
    let runs = app.clone();
    app.work(move |vault| {
        let meeting = vault.meeting(&id)?;
        let tasks: Vec<Value> = tasks_of(vault, &id).into_iter().map(|(id, title)| json!({ "id": id, "title": title })).collect();
        Ok(Json(json!({
            "note": meeting.path,
            "transcript": meeting.has_transcript() && !meeting.transcript.is_empty() && meeting.transcript != REMOVED,
            "sound": sound::about(&runs, &id),
            "tasks": tasks,
            "sentTo": meeting.pushed_to,
        })))
    })
    .await
}

fn tasks_of(vault: &WorkspaceVault, meeting: &str) -> Vec<(String, String)> {
    let of = |task: &workspace_core::TaskItem| workspace_core::fm_str(&task.extra, "meeting").as_deref() == Some(meeting);
    vault.load_tasks().into_iter().filter(of).map(|task| (task.id, task.title)).collect()
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Ticked {
    note: bool,
    transcript: bool,
    sound: bool,
    tasks: bool,
}

async fn delete(State(app): App, Path(id): Path<String>, Json(ticked): Json<Ticked>) -> Answer {
    let runs = app.clone();
    app.work(move |vault| {
        if vault.locked_meetings().iter().any(|locked| locked.id == id) {
            // All that is known of a locked meeting is that it is there, so it goes as a whole.
            vault.delete_locked_meeting(&id)?;
            sound::remove(&runs, &id)?;
            return Ok(Json(json!({ "ok": true })));
        }
        let meeting = vault.meeting(&id)?;
        if ticked.tasks {
            for (task, _) in tasks_of(vault, &id) {
                vault.delete_task(&task)?;
            }
        }
        // Without its note nothing reaches the sound.
        if ticked.sound || ticked.note {
            sound::remove(&runs, &id)?;
        }
        if ticked.note {
            vault.delete_meeting(&id)?;
        } else if ticked.transcript && meeting.has_transcript() {
            drop_transcript(vault, &id, "(The transcript was deleted.)")?;
        }
        Ok(Json(json!({ "ok": true })))
    })
    .await
}

fn drop_transcript(vault: &WorkspaceVault, id: &str, remark: &str) -> Result<(), FormatError> {
    // Minutes that wait for the person quote it line by line. They go first: a transcript that is gone is not looked at again.
    vault.set_minutes_draft(id, None)?;
    let version = vault.meeting(id)?.version;
    let edit = MeetingEdit { transcript: Some(remark.into()), version: Some(version), ..MeetingEdit::default() };
    vault.update_meeting(id, edit).map(|_| ())
}

/// The meetings whose transcript is older than `days`. 0 keeps every one.
fn past_their_time(vault: &WorkspaceVault, days: u32) -> Vec<String> {
    if days == 0 {
        return Vec::new();
    }
    let Some(oldest) = vault.today().checked_sub_days(chrono::Days::new(days.into())) else { return Vec::new() };
    let oldest = oldest.to_string();
    let spoken = |text: &str| text.lines().any(|line| !line.is_empty() && !line.starts_with('('));
    let past = |m: &workspace_core::MeetingRecord| m.date < oldest && m.has_transcript() && spoken(&m.transcript);
    vault.load_meetings().into_iter().filter(past).map(|m| m.id).collect()
}

/// Removes the transcripts that are past the time the person of this folder chose.
pub(crate) fn expire_transcripts(vault: &WorkspaceVault) {
    for id in past_their_time(vault, choice(vault).transcript_days) {
        if let Err(why) = drop_transcript(vault, &id, REMOVED) {
            tracing::warn!("an old transcript could not be removed: {why}");
        }
    }
}

/// Deletes what is past its time: at the start, for the days Mercury was closed, and on the clock.
pub(crate) fn expire(app: &AppState, vault: &WorkspaceVault) {
    sound::expire(app);
    expire_transcripts(vault);
}

#[cfg(feature = "desk")]
pub(crate) mod sound {
    use std::path::PathBuf;

    use axum::extract::{Path, Query, State};
    use axum::http::{HeaderMap, StatusCode};
    use serde::Deserialize;
    use voice::kept;
    use workspace_core::WorkspaceVault;

    use crate::AppState;
    use crate::reply::{Fault, Reply, file};

    /// The most one request plays, so that no more than this is ever opened at once.
    const MOST_SECONDS: u64 = 60;

    fn folder(app: &AppState) -> PathBuf {
        app.voice.meetings.root().with_file_name("kept")
    }

    fn now() -> u64 {
        chrono::Utc::now().timestamp_millis().max(0) as u64
    }

    fn fault(error: voice::Error) -> Fault {
        Fault::new(StatusCode::from_u16(error.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), error.to_string())
    }

    /// Keeps the sound of a recording for as many days as the person chose, before it is deleted.
    pub(crate) fn keep(app_voice: &voice::Voice, vault: &WorkspaceVault, meeting: &str, recording: &str) -> Result<(), Fault> {
        let days = u64::from(super::choice(vault).sound_days);
        if days == 0 {
            return Ok(());
        }
        let meetings = app_voice.meetings.root();
        // With no room the recording stays where it is and is put away later.
        let files = std::fs::read_dir(meetings.join(recording)).into_iter().flatten().flatten();
        let size = files.filter_map(|file| file.metadata().ok()).map(|file| file.len()).sum();
        crew_core::headroom::desk(vault.root(), size)
            .map_err(|error| Fault::new(StatusCode::INSUFFICIENT_STORAGE, error.message))?;
        let until = now() + days * 86_400_000;
        kept::keep(&meetings.with_file_name("kept"), vault.root(), meeting, &meetings.join(recording), until).map_err(fault)
    }

    pub(super) fn about(app: &AppState, id: &str) -> Option<kept::Sound> {
        kept::about(&folder(app), id, now())
    }

    /// The sealed sound, and a recording of this meeting that still waits to be sealed.
    pub(super) fn remove(app: &AppState, id: &str) -> Result<(), Fault> {
        kept::remove(&folder(app), id);
        let waiting = app.voice.meetings.list().into_iter().filter(|m| !m.keep_audio && m.note.as_deref() == Some(id));
        for recording in waiting {
            app.voice.meetings.delete(&recording.id).map_err(fault)?;
        }
        Ok(())
    }

    pub(super) fn expire(app: &AppState) {
        kept::expire(&folder(app), now());
    }

    pub(super) fn take_key(app: &AppState, vault: &WorkspaceVault, id: &str) -> Result<Option<String>, Fault> {
        // No readable sound may be left beside a locked meeting.
        crate::crew::meetings::settle(vault, &app.voice, id)?;
        kept::take_key(&folder(app), vault.root(), id).map_err(fault)
    }

    pub(super) fn give_key(app: &AppState, vault: &WorkspaceVault, id: &str, key: Option<&str>) -> Result<(), Fault> {
        match key {
            Some(key) => kept::give_key(&folder(app), vault.root(), id, key).map_err(fault),
            None => Ok(()),
        }
    }

    #[derive(Deserialize, Default)]
    #[serde(default)]
    pub(super) struct Part {
        from: u64,
        seconds: u64,
    }

    pub(super) async fn play(State(app): State<AppState>, Path(id): Path<String>, Query(part): Query<Part>, headers: HeaderMap) -> Reply {
        // Sound is for Mercury's own window: a page elsewhere cannot send this header.
        if headers.get("x-mercury").is_none_or(|value| value != "local") {
            return Err(Fault::new(StatusCode::FORBIDDEN, "Only Mercury's own window plays this."));
        }
        let seconds = if part.seconds == 0 { MOST_SECONDS } else { part.seconds.min(MOST_SECONDS) };
        let (runs, vault) = (app.clone(), app.current_vault());
        let played = tokio::task::spawn_blocking(move || {
            // A locked or deleted meeting plays nothing.
            vault.meeting(&id)?;
            kept::play(&folder(&runs), vault.root(), &id, part.from, seconds, now()).map_err(fault)
        });
        let bytes = played.await.map_err(|_| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, "The sound could not be read."))??;
        Ok(file("meeting.wav", "audio/wav", true, bytes))
    }
}

/// A server records nothing, so it keeps no sound.
#[cfg(not(feature = "desk"))]
mod sound {
    use workspace_core::WorkspaceVault;

    use crate::AppState;
    use crate::reply::Fault;

    pub(super) fn about(_: &AppState, _: &str) -> Option<()> {
        None
    }
    pub(super) fn remove(_: &AppState, _: &str) -> Result<(), Fault> {
        Ok(())
    }
    pub(super) fn expire(_: &AppState) {}
    pub(super) fn take_key(_: &AppState, _: &WorkspaceVault, _: &str) -> Result<Option<String>, Fault> {
        Ok(None)
    }
    pub(super) fn give_key(_: &AppState, _: &WorkspaceVault, _: &str, _: Option<&str>) -> Result<(), Fault> {
        Ok(())
    }
}
