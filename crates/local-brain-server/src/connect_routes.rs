//! Assistants outside Mercury: who has access, how they are set up, and the server they use.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use mcp_server::clients::{self, Access};
use mcp_server::connect::{connect_other, install_client_config, remove_client_config};
use mcp_server::{handle_http, tools};
use serde::Deserialize;
use serde_json::json;

use crate::AppState;
use crate::reply::{Answer, Fault, Reply};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/connect/install", post(install))
        .route("/api/connect/uninstall", post(uninstall))
        .route("/api/connect/clients", get(list).post(create))
        .route("/api/connect/clients/{id}", patch(change).delete(revoke))
        .route("/api/connect/tools", get(tool_list))
        .route("/mcp", post(mcp))
}

type App = State<AppState>;

#[derive(Deserialize)]
struct Named {
    client_id: String,
}

async fn install(State(app): App, Json(which): Json<Named>) -> Answer {
    let binary = app.binary_path.clone();
    app.work(move |v| Ok(Json(json!(install_client_config(&which.client_id, &binary, &v.root().display().to_string(), None)?)))).await
}

async fn uninstall(State(app): App, Json(which): Json<Named>) -> Answer {
    app.work(move |v| Ok(Json(json!(remove_client_config(&which.client_id, &v.root().display().to_string(), None)?)))).await
}

async fn list(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "clients": clients::list(v)? })))).await
}

#[derive(Deserialize)]
struct New {
    name: String,
    #[serde(default)]
    access: Access,
}

/// The answer holds the token. It cannot be asked for again.
async fn create(State(app): App, Json(new): Json<New>) -> Reply {
    let (binary, url) = (app.binary_path.clone(), app.public_url.clone());
    let made = app.work(move |v| Ok(connect_other(v, &new.name, new.access, &binary, &url)?)).await?;
    Ok((StatusCode::CREATED, [(header::CACHE_CONTROL, "no-store")], Json(json!(made))).into_response())
}

#[derive(Deserialize)]
struct Change {
    access: Access,
}

async fn change(State(app): App, Path(id): Path<String>, Json(to): Json<Change>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "client": clients::set_access(v, &id, to.access)? })))).await
}

async fn revoke(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| if clients::revoke(v, &id)? { Ok(Json(json!({ "ok": true, "deleted": id }))) } else { Err(Fault::missing("access")) }).await
}

async fn tool_list() -> Answer {
    Ok(Json(json!({ "tools": tools::definitions(Access::Full) })))
}

async fn mcp(State(app): App, headers: HeaderMap, body: Bytes) -> Result<Response, Fault> {
    let reply = app.work(move |v| Ok(handle_http(v, |name| headers.get(name)?.to_str().ok().map(str::to_string), &body))).await?;
    let status = StatusCode::from_u16(reply.status).expect("a valid status");
    let mut response = match reply.body {
        Some(body) => (status, Json(body)).into_response(),
        None => status.into_response(),
    };
    if status == StatusCode::UNAUTHORIZED {
        response.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    Ok(response)
}
