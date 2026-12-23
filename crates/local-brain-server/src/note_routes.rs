//! Older versions of a note, templates, and saving a note that stays locked.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use workspace_core::LockedEdit;

use crate::AppState;
use crate::reply::{Answer, Fault, Reply};
use crate::vault_routes::refused;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/notes/{id}/versions", get(versions))
        .route("/api/notes/{id}/versions/{version}", get(version))
        .route("/api/notes/{id}/versions/{version}/restore", post(restore_version))
        .route("/api/notes/{id}/template", post(save_template))
        .route("/api/notes/{id}/locked", post(save_locked))
        .route("/api/templates", get(templates))
        .route("/api/templates/{name}", get(template).delete(delete_template))
}

type App = State<AppState>;

async fn versions(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "versions": v.versions(&id)? })))).await
}

async fn version(State(app): App, Path((id, version)): Path<(String, String)>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "version": v.version(&id, &version)? })))).await
}

#[derive(Deserialize)]
struct Seen {
    /// The version of the note the person was looking at.
    version: Option<String>,
}

async fn restore_version(State(app): App, Path((id, version)): Path<(String, String)>, Json(seen): Json<Seen>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "note": v.restore_version(&id, &version, seen.version.as_deref())? })))).await
}

#[derive(Deserialize)]
struct Name {
    name: String,
}

async fn save_template(State(app): App, Path(id): Path<String>, Json(new): Json<Name>) -> Reply {
    let name = app.work(move |v| Ok(v.save_as_template(&id, &new.name)?)).await?;
    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "name": name }))).into_response())
}

async fn templates(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "templates": v.templates()? })))).await
}

async fn template(State(app): App, Path(name): Path<String>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "name": name, "body": v.template(&name)? })))).await
}

async fn delete_template(State(app): App, Path(name): Path<String>) -> Answer {
    app.work(move |v| if v.delete_template(&name)? { Ok(Json(json!({ "ok": true, "deleted": name }))) } else { Err(Fault::missing("template")) }).await
}

#[derive(Deserialize)]
struct Locked {
    passphrase: String,
    #[serde(flatten)]
    edit: LockedEdit,
}

async fn save_locked(State(app): App, Path(id): Path<String>, Json(with): Json<Locked>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "note": v.save_locked(&id, &with.passphrase, with.edit).map_err(refused)? })))).await
}
