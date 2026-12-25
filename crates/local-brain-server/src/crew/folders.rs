//! Machine-local connected folder configuration and preview listings.

use axum::extract::{Path, State};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use crew_core::fields::{Line, Text};
use crew_core::folder_io;
use crew_core::folders::Label;
use crew_core::require;
use serde::Deserialize;
use serde_json::json;

use super::{Body, CrewState, Part, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/w/{wid}/folder-files", post(files))
        .route("/api/folders/configured", get(list_configured).post(add_configured))
        .route("/api/folders/configured/{label}", patch(patch_configured).delete(delete_configured))
}

async fn files(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Label>) -> Reply {
    let (space, name) = (wid.clone(), p.name.to_string());
    let path = state.view(space, move |ctx| folder_io::location(ctx, &name)).await?;
    // The disk is read without holding the database, then access is checked again.
    let listing = state.run(move |_| folder_io::scan(&path, None)).await?;
    state.view(wid, move |ctx| folder_io::location(ctx, &p.name)).await?;
    Ok(Json(listing.choices()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AddConfiguredReq {
    label: Line,
    path: Text<1, 2048>,
    #[serde(default)]
    allow_save: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PatchConfiguredReq {
    allow_save: bool,
}

async fn list_configured(State(state): State<CrewState>) -> Reply {
    state.touch().await?;
    let actor = state.request_actor();
    state
        .run(move |s| {
            require(actor == s.store.config.user, 403, "Folder configuration belongs to the local identity.")?;
            let folders = s.folder_config.list()?;
            Ok(Json(json!({ "folders": folders })))
        })
        .await
}

async fn add_configured(State(state): State<CrewState>, Body(req): Body<AddConfiguredReq>) -> Reply {
    state.touch().await?;
    let actor = state.request_actor();
    let label = req.label.into_string();
    let path = req.path.into_string();
    let allow_save = req.allow_save;
    state
        .run(move |s| {
            require(actor == s.store.config.user, 403, "Folder configuration belongs to the local identity.")?;
            let folder = s.folder_config.add(&s.store.config, &label, &path, allow_save)?;
            let folders = s.folder_config.list()?;
            Ok(Json(json!({ "folder": folder, "folders": folders })))
        })
        .await
}

async fn patch_configured(
    State(state): State<CrewState>,
    Part(Path(label)): Part<Path<String>>,
    Body(req): Body<PatchConfiguredReq>,
) -> Reply {
    state.touch().await?;
    let actor = state.request_actor();
    let allow_save = req.allow_save;
    state
        .run(move |s| {
            require(actor == s.store.config.user, 403, "Folder configuration belongs to the local identity.")?;
            let folder = s.folder_config.set_allow_save(&s.store.config, &label, allow_save)?;
            let folders = s.folder_config.list()?;
            Ok(Json(json!({ "folder": folder, "folders": folders })))
        })
        .await
}

async fn delete_configured(State(state): State<CrewState>, Part(Path(label)): Part<Path<String>>) -> Reply {
    state.touch().await?;
    let actor = state.request_actor();
    state
        .run(move |s| {
            require(actor == s.store.config.user, 403, "Folder configuration belongs to the local identity.")?;
            let removed = s.folder_config.remove(&s.store.config, &label)?;
            let folders = s.folder_config.list()?;
            Ok(Json(json!({ "removed": removed, "folders": folders })))
        })
        .await
}
