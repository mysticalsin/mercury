//! What Mercury would put in a diagnostics file, and that file. It goes to this window only.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::get;
use chrono::Utc;
use crew_core::{Error, Result};
use serde_json::{Value, json};

use super::{CrewState, Inner, Reply};
use crate::diagnostics::{contents, zip};

pub fn routes() -> Router<CrewState> {
    Router::new().route("/api/diagnostics", get(show)).route("/api/diagnostics.zip", get(save))
}

/// The files, read from the folder of the workspace, which in the app is Mercury's state folder.
fn files(s: &Inner) -> Vec<(String, String)> {
    contents(s.store.path().parent().unwrap_or(s.store.path()))
}

fn listing(s: &Inner) -> Result<Value> {
    let files: Vec<_> = files(s).iter().map(|(name, text)| json!({"name": name, "size": text.len()})).collect();
    Ok(json!({ "files": files }))
}

async fn show(State(state): State<CrewState>) -> Reply {
    state.read(|_, _| Ok(())).await?;
    state.run(|s| listing(s).map(Json)).await
}

async fn save(State(state): State<CrewState>) -> Reply<impl IntoResponse> {
    state.read(|_, _| Ok(())).await?;
    let made = state.run(|s| zip(&files(s)).map_err(|_| Error::new(500, "The file could not be made."))).await?;
    let name = format!("attachment; filename=\"mercury-diagnostics-{}.zip\"", Utc::now().format("%Y-%m-%d"));
    Ok(([(header::CONTENT_TYPE, "application/zip".to_string()), (header::CONTENT_DISPOSITION, name)], made))
}
