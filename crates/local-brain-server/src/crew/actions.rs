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

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/actions", get(show))
        .route("/api/actions/export", get(export))
        .route("/api/actions/verify", post(verify))
        .route("/api/actions/keep", post(keep))
}

async fn show(State(state): State<CrewState>, Part(Query(filter)): Part<Query<Filter>>) -> Reply {
    state.read(move |db, s| actions::list(db, &s.actor, &filter).map(Json)).await
}

async fn export(State(state): State<CrewState>) -> Reply<Response> {
    // A write transaction, so that no row is added while the record is checked.
    let lines = state.write(|db, s| actions::export(db, &s.actor)).await?;
    let headers = [
        (header::CONTENT_TYPE, "application/x-ndjson"),
        (header::CONTENT_DISPOSITION, "attachment; filename=\"mercury-record-of-actions.jsonl\""),
    ];
    Ok((headers, lines).into_response())
}

async fn verify(State(state): State<CrewState>, Body(_): Body<Nothing>) -> Reply {
    state.write(|db, s| Ok(Json(json!(actions::verify(db, &s.actor)?)))).await
}

async fn keep(State(state): State<CrewState>, Body(p): Body<Keep>) -> Reply<Json<Value>> {
    state
        .write(move |db, s| {
            actions::set_days(db, &s.actor, p.days)?;
            Ok(Json(json!({"days": p.days})))
        })
        .await
}
