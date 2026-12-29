//! "Agents may not read this", on a folder or a note, and who read a note or a Brain item.

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use crew_core::actions::{self, Act};
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::WorkspaceVault;

use crate::AppState;
use crate::reply::{Answer, Fault};

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/notes/{id}/readers", get(note_readers))
        .route("/api/notes/{id}/closed", post(close_note))
        .route("/api/items/{id}/readers", get(item_readers))
        .route("/api/folders/closed", get(closed_folders).post(close_folder))
}

type App = State<AppState>;

fn readers(v: &WorkspaceVault, kind: &str, id: &str) -> Result<Value, Fault> {
    Ok(json!(v.readers(kind, id)?))
}

/// Written before the change, which is one of who may read what.
fn record(v: &WorkspaceVault, what: &str, about: &Value) -> Result<(), Fault> {
    let act = Act { kind: "setting", destination: what, arguments: Some(about), outcome: "asked", ..Act::default() };
    actions::outside(v.root(), &act).map(drop).map_err(|error| Fault::from(error.message))
}

/// Whether agents may read the note, and who did.
fn about(v: &WorkspaceVault, id: &str) -> Result<Value, Fault> {
    let note = v.note(id)?;
    // A choice that cannot be read closes everything, and is then told as the trouble it is.
    v.closed_folders()?;
    let closed = v.closed();
    let mut told = readers(v, "note", id)?;
    told["closed"] = closed.marked(&note).into();
    told["closedFolder"] = closed.folder_of(&note.folder).into();
    Ok(told)
}

async fn note_readers(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| Ok(Json(about(v, &id)?))).await
}

async fn item_readers(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| Ok(Json(readers(v, "item", &id)?))).await
}

#[derive(Deserialize)]
struct Note {
    closed: bool,
}

async fn close_note(State(app): App, Path(id): Path<String>, Json(with): Json<Note>) -> Answer {
    app.work(move |v| {
        let what = if with.closed { "a note closed to agents" } else { "a note opened to agents" };
        record(v, what, &json!(id))?;
        v.set_note_closed(&id, with.closed)?;
        Ok(Json(about(v, &id)?))
    })
    .await
}

async fn closed_folders(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "folders": v.closed_folders()? })))).await
}

#[derive(Deserialize)]
struct Folder {
    name: String,
    closed: bool,
}

async fn close_folder(State(app): App, Json(with): Json<Folder>) -> Answer {
    app.work(move |v| {
        let what = if with.closed { "a folder closed to agents" } else { "a folder opened to agents" };
        record(v, what, &json!(with.name))?;
        Ok(Json(json!({ "folders": v.set_folder_closed(&with.name, with.closed)? })))
    })
    .await
}
