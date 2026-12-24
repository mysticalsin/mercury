//! Bringing an old second brain along: a list first, then the import, and one Undo.

use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::imports::{File, MOST_BYTES};

use crate::AppState;
use crate::reply::{Answer, Fault};

/// The largest export, as text.
const LIMIT: usize = MOST_BYTES / 3 * 4 + 2 * 1024 * 1024;

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/import", get(runs))
        .route("/api/import/preview", post(preview).layer(DefaultBodyLimit::max(LIMIT)))
        .route("/api/import/run", post(run).layer(DefaultBodyLimit::max(LIMIT)))
        .route("/api/import/undo", post(undo))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Given {
    files: Vec<Sent>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sent {
    path: String,
    content_base64: String,
}

fn files(given: Given) -> Result<Vec<File>, Fault> {
    given
        .files
        .into_iter()
        .map(|sent| {
            let data = STANDARD.decode(sent.content_base64);
            let data = data.map_err(|_| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, "A file did not arrive whole. Try again."))?;
            Ok(File { path: sent.path, data })
        })
        .collect()
}

fn said(error: impl std::fmt::Display) -> Fault {
    Fault::new(StatusCode::UNPROCESSABLE_ENTITY, error.to_string())
}

async fn preview(State(app): State<AppState>, Json(given): Json<Given>) -> Answer {
    app.work(move |v| Ok(Json(json!(v.import_preview(files(given)?).map_err(said)?)))).await
}

async fn run(State(app): State<AppState>, Json(given): Json<Given>) -> Answer {
    app.work(move |v| Ok(Json(json!(v.import_run(files(given)?).map_err(said)?)))).await
}

#[derive(Deserialize)]
struct Chosen {
    id: String,
}

async fn undo(State(app): State<AppState>, Json(chosen): Json<Chosen>) -> Answer {
    app.work(move |v| Ok(Json(json!(v.import_undo(&chosen.id).map_err(said)?)))).await
}

async fn runs(State(app): State<AppState>) -> Json<Value> {
    Json(json!({ "runs": app.current_vault().import_runs() }))
}
