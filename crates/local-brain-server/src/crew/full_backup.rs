//! Full backup and full export to a folder the person chooses, and bringing everything back. Paths
//! are on the computer this server runs on.

use std::path::{Path, PathBuf};

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use crew_core::{keep, now};
use guard::policy;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Body, CrewState, Reply};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Folder {
    folder: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Back {
    file: PathBuf,
    #[serde(default)]
    key: String,
    notes: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/keep", get(show))
        .route("/api/keep/on", post(on))
        .route("/api/keep/off", post(off))
        .route("/api/keep/now", post(make))
        .route("/api/keep/list", post(list))
        .route("/api/keep/bring", post(bring))
        .route("/api/keep/everything", post(everything))
}

/// A folder typed with `~` is in the person's home.
fn full(path: &Path) -> PathBuf {
    match (path.strip_prefix("~"), directories::UserDirs::new()) {
        (Ok(rest), Some(dirs)) => dirs.home_dir().join(rest),
        _ => path.to_path_buf(),
    }
}

async fn show(State(state): State<CrewState>) -> Reply {
    state.read(|_, _| Ok(())).await?;
    state.run(|s| keep::status(&s.store).map(Json)).await
}

async fn on(State(state): State<CrewState>, Body(p): Body<Folder>) -> Reply {
    state.read(|_, _| Ok(())).await?;
    // A cloud folder is asked about on the thread that writes, so the request goes there too.
    let hand = policy::carry();
    let key = state.run(move |s| hand.during(|| keep::switch_on(&s.store, &full(&p.folder), now()))).await?;
    Ok(Json(json!({ "recoveryKey": key })))
}

async fn off(State(state): State<CrewState>, Body(Nothing {}): Body<Nothing>) -> Reply {
    state.read(|_, _| Ok(())).await?;
    state.run(|s| keep::switch_off(&s.store).and_then(|()| keep::status(&s.store)).map(Json)).await
}

async fn make(State(state): State<CrewState>, Body(Nothing {}): Body<Nothing>) -> Reply {
    state.read(|_, _| Ok(())).await?;
    let hand = policy::carry();
    state.run(|s| hand.during(|| keep::make(&s.store, now())).and_then(|_| keep::status(&s.store)).map(Json)).await
}

async fn list(State(state): State<CrewState>, Body(p): Body<Folder>) -> Reply {
    state.read(|_, _| Ok(())).await?;
    state.run(move |_| Ok(Json(json!({ "archives": keep::archives(&full(&p.folder)) })))).await
}

async fn everything(State(state): State<CrewState>, Body(p): Body<Folder>) -> Reply {
    state.read(|_, _| Ok(())).await?;
    let hand = policy::carry();
    state.run(move |s| hand.during(|| keep::export_everything(&s.store, &full(&p.folder), now())).map(Json)).await
}

async fn bring(State(state): State<CrewState>, Body(p): Body<Back>) -> Reply<Json<Value>> {
    state.read(|_, _| Ok(())).await?;
    state
        .run(move |s| {
            let brought = keep::bring_back(&s.store, &full(&p.file), Some(&p.key), &full(&p.notes), |notes| {
                workspace_core::state::remember_vault(notes)
            })?;
            Ok(Json(json!(brought)))
        })
        .await
}
