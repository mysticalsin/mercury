//! The server's side of folders kept in step: a Mac reads and changes the files of the person's own
//! notes folder, one at a time, and only as they were when it looked. The Mac decides what happens
//! (`workspace_core::sync`); nothing here replaces a file that is not the one it expects. These
//! routes are in a server's inner apps only, never in the Mac's.

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use workspace_core::WorkspaceVault;
use workspace_core::sync::folder::{Folder, MOST_BYTES, MOST_PATH, TOO_LONG, can_be_chosen, carried, folders};
use workspace_core::sync::{Cut, Done, Side};

use crate::AppState;
use crate::reply::{Answer, Fault, Reply};

pub(crate) fn router(app: AppState) -> Router {
    Router::new()
        .route("/api/step/folders", get(list_folders))
        .route("/api/step/list", get(list))
        .route("/api/step/file", get(read).put(write).layer(DefaultBodyLimit::max(MOST_BYTES as usize)))
        .route("/api/step/trash", post(trash))
        .route("/api/step/rename", post(rename))
        .route("/api/step/locked", post(locked))
        .route("/api/step/folder", post(make))
        .route("/api/step/settle", post(settle))
        .with_state(app)
}

type App = State<AppState>;

fn no(why: &str) -> Fault {
    Fault::new(StatusCode::UNPROCESSABLE_ENTITY, why)
}

async fn work<T: Send + 'static>(app: &AppState, step: impl FnOnce(&mut Folder) -> Result<T, Cut> + Send + 'static) -> Result<T, Fault> {
    app.work(move |vault: &WorkspaceVault| {
        step(&mut Folder::new(vault.clone())).map_err(|cut| Fault::new(StatusCode::SERVICE_UNAVAILABLE, cut.0))
    })
    .await
}

#[derive(Deserialize)]
struct Of {
    #[serde(default)]
    folder: String,
    #[serde(default)]
    path: String,
    expected: Option<String>,
    /// The id an open note had, and the id of the locked note that took its place.
    note: Option<String>,
    locked: Option<String>,
    /// The name a file has been renamed to: to move a file there, and to say where its words are.
    to: Option<String>,
    moved_to: Option<String>,
}

async fn list_folders(State(app): App) -> Answer {
    app.work(|vault| Ok(Json(json!({"folders": folders(vault)})))).await
}

async fn list(State(app): App, Query(of): Query<Of>) -> Answer {
    if !can_be_chosen(&of.folder) {
        return Err(no("This folder is not kept in step."));
    }
    let listing = work(&app, move |side| side.list(&of.folder)).await?;
    Ok(Json(json!(listing)))
}

async fn read(State(app): App, Query(of): Query<Of>) -> Reply {
    if !carried(&of.path) {
        return Err(Fault::missing("file"));
    }
    match work(&app, move |side| side.read(&of.path)).await? {
        Some(content) => Ok(([(header::CONTENT_TYPE, "application/octet-stream")], content).into_response()),
        None => Err(Fault::missing("file")),
    }
}

async fn write(State(app): App, Query(of): Query<Of>, content: Bytes) -> Answer {
    if !carried(&of.path) {
        return Err(no("This file is not kept in step."));
    }
    let done = app
        .work(move |vault: &WorkspaceVault| {
            let done = Folder::new(vault.clone())
                .write(&of.path, &content, of.expected.as_deref())
                .map_err(|cut| Fault::new(StatusCode::SERVICE_UNAVAILABLE, cut.0))?;
            if of.expected.is_none() && matches!(done, Done::Done(_)) {
                vault.arrived_locked(&of.path);
            }
            Ok(done)
        })
        .await?;
    Ok(Json(json!(done)))
}

async fn trash(State(app): App, Json(of): Json<Of>) -> Answer {
    if !carried(&of.path) || !(of.folder.is_empty() || can_be_chosen(&of.folder)) {
        return Err(no("This file is not kept in step."));
    }
    let done = work(&app, move |side| {
        // So that a folder that this empties stays.
        side.keeping(&of.folder);
        let expected = of.expected.as_deref().unwrap_or_default();
        match (&of.note, &of.locked, &of.moved_to) {
            (Some(note), Some(locked), _) => side.close(&of.path, expected, note, locked),
            (_, _, Some(to)) => side.moved(&of.path, expected, to),
            _ => side.trash(&of.path, expected),
        }
    })
    .await?;
    Ok(Json(json!(done)))
}

/// Capitals or accents of a name, which are all that may differ between the two.
async fn rename(State(app): App, Json(of): Json<Of>) -> Answer {
    let Some(to) = of.to.filter(|to| carried(&of.path) && carried(to)) else { return Err(no("This file is not kept in step.")) };
    let done = work(&app, move |side| side.rename(&of.path, &to, of.expected.as_deref().unwrap_or_default())).await?;
    Ok(Json(json!(done)))
}

/// Whether an open note was locked here. A POST, so that an id made from a title is in no address.
async fn locked(State(app): App, Json(of): Json<Of>) -> Answer {
    let note = of.note.unwrap_or_default();
    let locked = work(&app, move |side| side.locked_as(&of.path, &note)).await?;
    Ok(Json(json!({"locked": locked})))
}

async fn make(State(app): App, Json(of): Json<Of>) -> Answer {
    if !can_be_chosen(&of.folder) {
        return Err(no("This folder is not kept in step."));
    }
    // Said before the folder's own refusal, which would read as "try again".
    if of.folder.len() > MOST_PATH {
        return Err(no(TOO_LONG));
    }
    work(&app, move |side| side.make(&of.folder)).await?;
    Ok(Json(json!({})))
}

/// After a round: search and the open windows see what arrived, and locks that arrived are heeded.
async fn settle(State(app): App) -> Answer {
    let told = app.clone();
    app.work(move |vault| {
        vault.settle_arrived();
        if let Err(why) = told.note_locks_changed() {
            tracing::warn!("Runs that read locked notes could not be checked: {why}");
        }
        Ok(Json(json!({})))
    })
    .await
}
