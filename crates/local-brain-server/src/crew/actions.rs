//! The record of actions: reading it, taking a copy, checking it and how long it is kept.

use axum::extract::{Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use crew_core::actions::{self, Filter};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Body, CrewState, Part, Reply};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Keep {
    days: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seen {
    entry: i64,
}

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/actions", get(show))
        .route("/api/actions/export", get(export))
        .route("/api/actions/verify", post(verify))
        .route("/api/actions/keep", post(keep))
        .route("/api/actions/confirm", post(confirm))
}

async fn show(State(state): State<CrewState>, Part(Query(filter)): Part<Query<Filter>>) -> Reply {
    state.read(move |db, s| actions::list(db, &s.actor, &filter).map(Json)).await
}

async fn export(State(state): State<CrewState>) -> Reply<Response> {
    let lines = state.run(|s| actions::export(&s.store, &s.actor)).await?;
    let headers = [
        (header::CONTENT_TYPE, "application/x-ndjson"),
        (header::CONTENT_DISPOSITION, "attachment; filename=\"mercury-record-of-actions.jsonl\""),
    ];
    Ok((headers, lines).into_response())
}

async fn verify(State(state): State<CrewState>, Body(_): Body<Nothing>) -> Reply {
    state.run(|s| Ok(Json(json!(actions::verify(&s.store, &s.actor)?)))).await
}

async fn confirm(State(state): State<CrewState>, Body(p): Body<Seen>) -> Reply {
    state
        .write(move |db, s| {
            actions::confirm(db, &s.actor, p.entry)?;
            Ok(Json(json!({"entry": p.entry})))
        })
        .await
}

async fn keep(State(state): State<CrewState>, Body(p): Body<Keep>) -> Reply<Json<Value>> {
    state
        .write(move |db, s| {
            actions::set_days(db, &s.actor, p.days)?;
            Ok(Json(json!({"days": p.days})))
        })
        .await
}
