//! A preview of what a local Brain client may read. It attaches no client and issues no grant.

use axum::extract::{Path, State};
use axum::routing::get;
use axum::{Json, Router};
use crew_core::{require, shared_brain};
use serde_json::{Value, json};

use super::{CrewState, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new().route("/api/w/{wid}/brain-client", get(access))
}

async fn access(State(state): State<CrewState>, Path(wid): Path<String>) -> Reply {
    let shown = state.view(wid, |ctx| {
        require(ctx.admin, 403, "You don’t have access to this item.")?;
        let knowledge: Vec<Value> = shared_brain::approved(ctx)?
            .into_iter()
            .map(|(item, source)| json!({"id": item.id, "title": item.text("title"), "type": source.text("type")}))
            .collect();
        let skills: Vec<Value> = shared_brain::active_skills(ctx)?.into_iter().map(|skill| skill.meta).collect();
        Ok(json!({"revision": ctx.revision, "knowledge": knowledge, "skills": skills}))
    });
    Ok(Json(shown.await?))
}
