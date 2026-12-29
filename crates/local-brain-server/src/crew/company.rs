//! Reading the company's own pages for its profile. The work goes on after the window moves on.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use crew_core::company::{self, Reading};
use crew_core::model_run::Models;
use serde::Deserialize;
use serde_json::json;

use super::{Body, CrewState, Reply};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    model: String,
}

pub fn routes() -> Router<CrewState> {
    Router::new().route("/api/w/{wid}/company/read", post(read))
}

async fn read(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Read>) -> Reply {
    let workspace = wid.clone();
    let run = state.edit(wid, move |ctx| company::start(ctx, &p.model)).await?;
    let reading = Reading { store: state.store.clone(), workspace, actor: state.actor.clone(), run };
    let models = state.providers.get().map(|providers| providers.clone() as Arc<dyn Models>);
    tokio::spawn(async move {
        if let Err(error) = reading.finish(models).await {
            tracing::warn!("The company pages could not be noted: {}", error.message);
        }
    });
    Ok(Json(json!({"reading": true})))
}
