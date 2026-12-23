//! What Mercury would put in a diagnostics file, and that file. It goes to this window only.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use chrono::Utc;
use crew_core::{Error, Result};
use serde_json::{Value, json};

use super::{CrewState, Inner, Reply};
use crate::diagnostics::{clear_logs, contents, errors, log_bytes, system, zip};

pub fn routes() -> Router<CrewState> {
    Router::new().route("/api/diagnostics", get(show)).route("/api/diagnostics.zip", get(save)).route("/api/diagnostics/clear", post(clear))
}

/// The folder of the workspace, which in the app is Mercury's state folder.
fn folder(s: &Inner) -> &std::path::Path {
    s.store.path().parent().unwrap_or(s.store.path())
}

fn files(s: &Inner) -> Vec<(String, String)> {
    contents(folder(s))
}

fn listing(s: &Inner) -> Result<Value> {
    let found = files(s);
    let files: Vec<_> = found.iter().map(|(name, text)| json!({"name": name, "size": text.len()})).collect();
    // The last three are for a problem report.
    Ok(json!({"files": files, "logs": log_bytes(folder(s)), "version": env!("CARGO_PKG_VERSION"), "system": system(),
        "errors": errors(&found)}))
}

async fn show(State(state): State<CrewState>) -> Reply {
    state.read(|_, _| Ok(())).await?;
    state.run(|s| listing(s).map(Json)).await
}

async fn clear(State(state): State<CrewState>) -> Reply {
    state.read(|_, _| Ok(())).await?;
    state.run(|s| {
        clear_logs(folder(s)).map_err(|_| Error::new(500, "The logs could not be cleared."))?;
        listing(s).map(Json)
    })
    .await
}

async fn save(State(state): State<CrewState>) -> Reply<impl IntoResponse> {
    state.read(|_, _| Ok(())).await?;
    let made = state.run(|s| zip(&files(s)).map_err(|_| Error::new(500, "The file could not be made."))).await?;
    let name = format!("attachment; filename=\"mercury-diagnostics-{}.zip\"", Utc::now().format("%Y-%m-%d"));
    Ok(([(header::CONTENT_TYPE, "application/zip".to_string()), (header::CONTENT_DISPOSITION, name)], made))
}
