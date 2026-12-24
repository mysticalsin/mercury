//! Meetings the program looks after itself. It is the only writer of a recording's note: the note
//! is made when the recording ends, with no window open, and at start for recordings that have none.
//! The recording goes only after its note is stored.

#[cfg(feature = "desk")]
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::Bytes;
use axum::extract::DefaultBodyLimit;
#[cfg(feature = "desk")]
use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
#[cfg(feature = "desk")]
use guard::policy::Policy;
#[cfg(feature = "desk")]
use chrono::{DateTime, Local, SecondsFormat};
use serde_json::json;
#[cfg(feature = "desk")]
use tokio::sync::broadcast::Receiver;
#[cfg(feature = "desk")]
use tokio::sync::broadcast::error::RecvError;
#[cfg(feature = "desk")]
use voice::meeting::Status;
#[cfg(feature = "desk")]
use voice::{Event, Line, Silenced, Speaker, Voice};
#[cfg(feature = "desk")]
use workspace_core::transcript::{self, Meta, Said, Spoken};
#[cfg(feature = "desk")]
use workspace_core::{CreateMeetingInput, MeetingRecord, WorkspaceVault};

use crate::AppState;
use crate::reply::{Answer, Fault};

/// A Word transcript of a long meeting is well below this.
const DOCUMENT: usize = 15 * 1024 * 1024;
const WORDS: usize = 2_000_000;

pub(crate) fn router() -> Router<AppState> {
    let router = Router::new();
    #[cfg(feature = "desk")]
    let router = router.route("/api/meetings/from-recording/{id}", post(from_recording)).merge(super::call_help::router());
    router
        .merge(crate::meeting_keep::router())
        .route("/api/meetings/words", post(words).layer(DefaultBodyLimit::max(DOCUMENT)))
        .merge(super::minutes::router())
        .merge(super::around::router())
}

#[cfg(feature = "desk")]
/// The note of a recording, made now if the program has not made it yet. Null when nothing was said.
async fn from_recording(State(app): State<AppState>, Path(id): Path<String>) -> Answer {
    let (meeting, new, unkept) = make(&app, id, true).await?;
    if let Some(meeting) = meeting.as_ref().filter(|_| new) {
        app.announce("meeting.created", &meeting.id);
        write_up(app.clone(), meeting.id.clone());
    }
    if let Some(why) = unkept {
        let words = format!("The note is saved, but its sound could not be kept. {} The recording is still under Unfinished recordings.", why.message);
        return Err(conflict(&words));
    }
    Ok(Json(json!({ "ok": true, "meeting": meeting })))
}

/// The words of a `.docx` transcript, for the person to look over before it is saved.
async fn words(data: Bytes) -> Answer {
    let text = tokio::task::spawn_blocking(move || crew_core::office::transcript_text(&data, WORDS))
        .await
        .map_err(|_| Fault::from("This document could not be read.".to_string()))?
        .map_err(|error| Fault::from(error.message))?;
    Ok(Json(json!({ "text": text })))
}

#[cfg(feature = "desk")]
async fn make(app: &AppState, id: String, asked: bool) -> Result<Noted, Fault> {
    let voice = app.voice.clone();
    app.work(move |vault| note_of(vault, &voice, &id, asked)).await
}

#[cfg(feature = "desk")]
/// The note, whether it is new, and why the sound that was to be kept could not be.
type Noted = (Option<MeetingRecord>, bool, Option<Fault>);

/// The window and the program both ask when a recording ends.
#[cfg(feature = "desk")]
static TURN: Mutex<()> = Mutex::new(());

/// Seals the sound that is to be kept, then deletes the recording. When it cannot be sealed the
/// recording stays.
#[cfg(feature = "desk")]
fn put_away(vault: &WorkspaceVault, voice: &Voice, meeting: &str, recording: &str) -> Result<(), Fault> {
    // A locked meeting takes no new sound.
    if !vault.locked_meetings().iter().any(|locked| locked.id == meeting) {
        crate::meeting_keep::sound::keep(voice, vault, meeting, recording)?;
    }
    voice.meetings.delete(recording).map_err(fault)
}

/// Finishes with the recordings of a meeting whose sound could not be put away before.
#[cfg(feature = "desk")]
pub(crate) fn settle(vault: &WorkspaceVault, voice: &Voice, meeting: &str) -> Result<(), Fault> {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let waiting = voice.meetings.list().into_iter().filter(|m| !m.keep_audio && m.note.as_deref() == Some(meeting));
    for recording in waiting {
        put_away(vault, voice, meeting, &recording.id)?;
    }
    Ok(())
}

#[cfg(feature = "desk")]
/// Returns the note and whether it is new. `asked` is a person's press: only then does a
/// recording of an earlier version, which names no folder, go into the open one.
fn note_of(vault: &WorkspaceVault, voice: &Voice, id: &str, asked: bool) -> Result<Noted, Fault> {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let (state, lines) = match voice.meetings.get(id) {
        Ok(found) => found,
        Err(voice::Error::Missing(_)) => return Ok((vault.meeting_of_recording(id), false, None)),
        Err(error) => return Err(fault(error)),
    };
    if let Some(note) = &state.note {
        // Cut off, or failed, between the note and the sealed sound.
        let here = state.folder.as_ref().is_none_or(|folder| *folder == vault.load_manifest().id);
        let unkept = if here && !state.keep_audio { put_away(vault, voice, note, id).err() } else { None };
        return Ok((vault.meeting(note).ok(), false, unkept));
    }
    if state.status != Status::Done {
        return Err(conflict("The transcript of this recording is not complete."));
    }
    if state.folder.as_ref().is_some_and(|folder| *folder != vault.load_manifest().id) {
        return Err(conflict(
            "This recording started in another vault folder, so no note was made. Open that folder and finish it under Unfinished recordings.",
        ));
    }
    if state.folder.is_none() && !asked {
        return Ok((None, false, None));
    }
    // Stored before, and Mercury ended before it could say so.
    let made = vault.meeting_of_recording(id);
    let new = made.is_none() && !lines.is_empty();
    let note = match made {
        Some(note) => Some(note),
        None if lines.is_empty() => None,
        None => Some(write(vault, &state, &voice::merge(&lines))?),
    };
    if let Some(note) = &note {
        voice.meetings.noted(id, &note.id).map_err(fault)?;
    }
    let unkept = match &note {
        _ if state.keep_audio => None,
        Some(note) => put_away(vault, voice, &note.id, id).err(),
        None => {
            voice.meetings.delete(id).map_err(fault)?;
            None
        }
    };
    Ok((note, new, unkept))
}

#[cfg(feature = "desk")]
fn write(vault: &WorkspaceVault, state: &voice::State, lines: &[Line]) -> Result<MeetingRecord, Fault> {
    let at = |millis: u64| DateTime::from_timestamp_millis(millis as i64).unwrap_or_default();
    let started = at(state.started).with_timezone(&Local);
    // The microphone hears everybody in a room. Only beside the computer's side is it the person's own.
    let sides = lines.iter().any(|line| line.speaker == Speaker::Others);
    let mut said: Vec<Said> = lines
        .iter()
        .map(|line| Said {
            start: Some(line.span.start as f64 / 1000.0),
            end: Some(line.span.end as f64 / 1000.0),
            speaker: sides.then(|| line.speaker.label().into()),
            text: line.span.text.clone(),
        })
        .collect();
    let remark = |at: u64, text: String| Said { start: Some(at as f64 / 1000.0), end: Some(at as f64 / 1000.0), speaker: None, text };
    let mut remarks: Vec<Said> = state.gaps.iter().map(|gap| remark(gap.at, gap_words(gap.why, gap.seconds))).collect();
    if state.crashed {
        // A quit the person chose and a crash leave the same trace.
        let words = "(Mercury closed during this recording. It was finished at the next start.)";
        remarks.push(remark(state.recorded, words.into()));
    }
    for remark in remarks {
        let after = said.iter().position(|line| line.start > remark.start).unwrap_or(said.len());
        said.insert(after, remark);
    }
    let speakers = [Speaker::You, Speaker::Others].map(Speaker::label);
    let meta = Meta {
        source: "mic".into(),
        language: state.language.clone(),
        model: state.model.clone(),
        consent_at: state.consent_at.map(|millis| at(millis).to_rfc3339_opts(SecondsFormat::Secs, true)),
        speakers: speakers.iter().filter(|_| sides).enumerate().map(|(n, name)| (format!("s{}", n + 1), name.to_string())).collect(),
        draft: None,
    };
    let times = said.iter().filter_map(|s| {
        let (start, end) = (s.start?, s.end?);
        let id = meta.speakers.iter().find(|(_, name)| Some(name.as_str()) == s.speaker.as_deref()).map(|(id, _)| id.clone());
        Some(transcript::Line { start, end, speaker: id.unwrap_or_default(), text: s.text.clone() })
    });
    let spoken = Spoken { lines: times.collect(), meta };
    let title = if state.title.trim().is_empty() { format!("Meeting {}", started.format("%Y-%m-%d %H:%M")) } else { state.title.clone() };
    let input = CreateMeetingInput {
        title,
        transcript: transcript::write(&said),
        attendees: state.attendees.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect(),
        department: state.department.clone(),
        duration_minutes: Some(((state.recorded + 30_000) / 60_000).max(1) as u32),
        date: Some(started.format("%Y-%m-%d").to_string()),
        recording: Some(state.id.clone()),
    };
    let note = vault.create_recorded_meeting(input, spoken)?;
    still_open(vault, note, &state.agenda)
}

#[cfg(feature = "desk")]
/// What was to be covered and still was not is an open question of the meeting.
fn still_open(vault: &WorkspaceVault, note: MeetingRecord, agenda: &[String]) -> Result<MeetingRecord, Fault> {
    if agenda.iter().all(|point| point.trim().is_empty()) {
        return Ok(note);
    }
    let edit = workspace_core::MeetingEdit { still_open: Some(agenda.to_vec()), ..Default::default() };
    Ok(vault.update_meeting(&note.id, edit)?)
}

#[cfg(feature = "desk")]
fn gap_words(why: Silenced, seconds: u64) -> String {
    let long = match seconds {
        ..120 => format!("{seconds} seconds"),
        _ => format!("{} minutes", seconds / 60),
    };
    match why {
        Silenced::Sleep => format!("(Not recorded: the computer was asleep for {long}.)"),
        Silenced::Microphone => format!("(Not recorded: there was no microphone for {long}.)"),
    }
}

#[cfg(feature = "desk")]
fn conflict(why: &str) -> Fault {
    Fault::new(axum::http::StatusCode::CONFLICT, why)
}

#[cfg(feature = "desk")]
fn fault(error: voice::Error) -> Fault {
    let status = axum::http::StatusCode::from_u16(error.status()).unwrap_or(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    Fault::new(status, error.to_string())
}

#[cfg(feature = "desk")]
/// Tells the recorder which folder is open and how much room the disk has.
pub(crate) fn connect(app: &AppState) {
    let vault = app.vault.clone();
    app.voice.meetings.folder_is(Arc::new(move || vault.read().expect("vault lock").load_manifest().id));
    let vault = app.vault.clone();
    app.voice.meetings.keeps_is(Arc::new(move || crate::meeting_keep::choice(&vault.read().expect("vault lock")).sound_days > 0));
    let recordings = app.voice.meetings.root().to_path_buf();
    app.voice.meetings.disk_is(Arc::new(move || {
        // The folder is made with the first recording.
        recordings.ancestors().find(|folder| folder.is_dir()).and_then(crew_core::storage::free_space)
    }));
    let vault = app.vault.clone();
    app.voice.recorder.allowed_is(Arc::new(move || {
        let root = vault.read().expect("vault lock").root().to_path_buf();
        Policy::current(Some(&root)).dictation().map_err(|refused| refused.to_string())
    }));
}

#[cfg(feature = "desk")]
/// Makes the note of every recording that ends, and at the start of those that have none.
/// `ended` is taken before this runs, so that no recording can end unheard.
pub(crate) async fn watch(app: AppState, mut ended: Receiver<Event>) {
    sweep(&app).await;
    loop {
        match ended.recv().await {
            Ok(Event::Meeting(state)) if state.status == Status::Done && state.note.is_none() => finish(&app, state.id).await,
            Ok(_) => {}
            Err(RecvError::Lagged(_)) => sweep(&app).await,
            Err(RecvError::Closed) => return,
        }
    }
}

#[cfg(feature = "desk")]
async fn finish(app: &AppState, id: String) {
    match make(app, id, false).await {
        Ok((meeting, new, unkept)) => {
            if let Some(why) = unkept {
                tracing::warn!("the sound of a meeting could not be kept: {}", why.message);
            }
            if let Some(meeting) = meeting.filter(|_| new) {
                app.announce("meeting.created", &meeting.id);
                write_up(app.clone(), meeting.id);
            }
        }
        // It stays under Unfinished recordings, where the person is told why.
        Err(why) => tracing::info!("a meeting note was not made: {why:?}"),
    }
}

#[cfg(feature = "desk")]
/// Right after a meeting a model on this computer writes the minutes, for the person to look over.
/// Words go to another computer only on their press.
fn write_up(app: AppState, id: String) {
    tokio::spawn(async move {
        if let Err(why) = super::minutes::run(&app, &id, None, false).await {
            tracing::info!("no minutes were written: {why:?}");
        }
    });
}

#[cfg(feature = "desk")]
async fn sweep(app: &AppState) {
    let (voice, vault) = (app.voice.clone(), app.vault.clone());
    let ended = tokio::task::spawn_blocking(move || {
        let (here, may_listen) = {
            let vault = vault.read().expect("vault lock");
            // No request comes in here, so the rule the speech routes follow is asked for itself.
            (vault.load_manifest().id, Policy::current(Some(vault.root())).dictation().is_ok())
        };
        // A recording with a note is here still when its sound was not put away.
        let waits = |m: &voice::State| m.note.is_none() || !m.keep_audio;
        let mine = voice.meetings.list().into_iter().filter(|m| waits(m) && m.folder.as_deref() == Some(&*here));
        let mut ended = Vec::new();
        for state in mine {
            match state.status {
                Status::Done => ended.push(state.id),
                // Cut off when Mercury ended. Once only, in case the recording is what ended it.
                Status::Interrupted if may_listen && !state.crashed && state.audio_bytes > 0 => {
                    if let Err(why) = voice.meetings.recover(&state.id) {
                        tracing::warn!("a recording could not be finished: {why}");
                    }
                }
                _ => {}
            }
        }
        ended
    })
    .await
    .unwrap_or_default();
    for id in ended {
        finish(app, id).await;
    }
}
