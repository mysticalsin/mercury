//! Changes that wait for a proof of identity. The Mac app runs this server in its own process and
//! tells it directly that its prompt succeeded. No route can claim that.

use agent_engine::registry::ProviderView;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use crew_core::proof;
use percent_encoding::percent_decode_str;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Body, CrewState, Refusal, Reply};

/// Marks a request made without a fresh proof, for a route that only learns while it runs whether a
/// stored key would be replaced or removed.
#[derive(Clone, Copy)]
pub struct ProofDue;

pub fn refusal(reason: &str) -> Response {
    let body = json!({"detail": "Confirm that it is you first, in the Mercury window.", "proof": reason});
    (StatusCode::FORBIDDEN, Json(body)).into_response()
}

/// What saving a provider does to the key that is already stored for it, in the words of the prompt:
/// a typed key replaces it, an empty one or the address of another server drops it.
pub fn key_change(view: &ProviderView, address: Option<&str>, key: Option<&str>) -> Option<&'static str> {
    if !view.has_key {
        return None;
    }
    let moved = |to: &str| !to.is_empty() && !::guard::secrets::same_origin(&view.endpoint, to);
    match key.map(str::trim) {
        Some("") => Some("remove a stored key"),
        Some(_) => Some("replace a stored key"),
        None => address.map(str::trim).filter(|to| moved(to)).map(|_| "remove a stored key"),
    }
}

/// What the prompt says Mercury is about to do, for the changes that always need a proof.
pub(crate) fn sensitive(method: &Method, parts: &[&str]) -> Option<&'static str> {
    let read = matches!(*method, Method::GET | Method::HEAD);
    Some(match (method, parts) {
        (&Method::POST, ["", "api", "w", _, "action", "workspace.delete"]) => "delete a workspace",
        (&Method::POST, ["", "api", "w", _, "action", "people.role"]) => "change a role",
        (&Method::POST, ["", "api", "w", _, "action", "people.remove"]) => "remove a person",
        (&Method::POST, ["", "api", "account", "removal"]) => "delete your account",
        (&Method::POST, ["", "api", "exports"] | ["", "api", "keep", "everything" | "on"]) => "export your data",
        (&Method::POST, ["", "api", "keep", "bring"]) => "replace your workspace",
        (_, ["", "api", "exports", _] | ["", "api", "w", _, "export"] | ["", "api", "export", "noura"]) if read => {
            "export your data"
        }
        (&Method::DELETE, ["", "api", "custom-mcp", _]) => "remove a stored key",
        (&Method::POST, ["", "api", "connections", _, "disconnect"]) => "remove a stored key",
        (&Method::POST, ["", "api", "connections", _, "reconnect"]) => "replace a stored key",
        (&Method::POST, ["", "api", "connectors", _, "disconnect"]) => "remove a stored key",
        (&Method::POST, ["", "api", "enterprise", "disconnect"]) => "remove a stored key",
        (&Method::POST, ["", "api", "oauth", _, "disconnect"]) => "remove a stored key",
        (&Method::POST, ["", "api", "connect", "clients"] | ["", "api", "share", "grants"]) => "make a key for another program",
        (&Method::PATCH, ["", "api", "connect", "clients", _]) => "change what another program may do",
        (&Method::POST, ["", "api", "connect", "install"]) => "let another program use Mercury",
        (&Method::POST, ["", "api", "backups", "restore"]) => "restore a backup",
        (&Method::POST, ["", "api", "backups", "cancel"]) => "cancel a restore",
        (&Method::POST, ["", "api", "identity"] | ["", "api", "identity", "check"]) => "confirm it is you",
        _ => return None,
    })
}

/// Routes that only need a proof when a stored key is already there.
fn may_replace(method: &Method, parts: &[&str]) -> bool {
    matches!(
        (method, parts),
        (&Method::POST, ["", "api", "connect", "llm"] | ["", "api", "enterprise", "connect"] | ["", "api", "oauth", "apps"])
            | (&Method::POST, ["", "api", "model-setup", "key" | "remove"] | ["", "api", "oauth", _, "start"])
    )
}

/// Runs after sign-in, before any route.
pub async fn gate(state: &CrewState, request: &mut Request) -> Result<(), Response> {
    let decoded: Vec<_> =
        request.uri().path().split('/').map(|part| percent_decode_str(part).decode_utf8_lossy()).collect();
    let parts: Vec<&str> = decoded.iter().map(|part| part.as_ref()).collect();
    let reason = sensitive(request.method(), &parts);
    // Everything else passes without a look at the database or at what this Mac can ask with.
    if reason.is_none() && !may_replace(request.method(), &parts) {
        return Ok(());
    }
    let identity = state.identity.clone();
    let due = state.read(move |db, s| identity.due(db, &s.actor)).await.map_err(IntoResponse::into_response)?;
    if !due {
        return Ok(());
    }
    if let Some(reason) = reason {
        return Err(refusal(reason));
    }
    request.extensions_mut().insert(ProofDue);
    Ok(())
}

pub fn routes() -> Router<CrewState> {
    Router::new().route("/api/identity", get(show).post(switch)).route("/api/identity/check", post(check))
}

async fn show(State(state): State<CrewState>) -> Reply {
    let identity = state.identity.clone();
    state
        .read(move |db, s| {
            Ok(Json(json!({
                "available": identity.available(),
                "on": proof::on(db, &s.actor)?,
                "mayChange": proof::may_switch(db, &s.actor)?,
            })))
        })
        .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    on: bool,
}

async fn switch(State(state): State<CrewState>, Body(p): Body<Switch>) -> Reply {
    state.write(move |db, s| proof::set(db, &s.actor, p.on).map(|()| Json(json!({"on": p.on})))).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

/// Changes nothing. A window asks it before a download, so that the prompt comes first.
async fn check(State(state): State<CrewState>, Body(Nothing {}): Body<Nothing>) -> Result<Json<Value>, Refusal> {
    state.read(|_, _| Ok(Json(json!({})))).await
}
