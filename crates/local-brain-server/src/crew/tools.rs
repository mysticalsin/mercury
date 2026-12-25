//! Local tool services and reading text from a picture. Both wait outside any transaction.

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use crew_core::fields::Edit;
use crew_core::local_tools::{self, Connect, Listing};
use crew_core::transcription;

use super::{Body, CrewState, Refusal, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/w/{wid}/local-tools", post(connect))
        .route("/api/w/{wid}/local-tools/refresh", post(refresh))
        .route("/api/w/{wid}/read-text", post(read_text))
}

async fn listed(state: CrewState, wid: String, listing: Listing) -> Reply {
    let actor = state.request_actor();
    let server = local_tools::catalog(state.store.clone(), wid, actor, listing).await?;
    Ok(Json(server.view()))
}

async fn connect(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Connect>) -> Reply {
    listed(state, wid, Listing::Connect(p)).await
}

async fn refresh(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Edit>) -> Reply {
    listed(state, wid, Listing::Refresh { id: p.id.into_string(), version: p.version.0 }).await
}

async fn read_text(
    State(state): State<CrewState>,
    Path(wid): Path<String>,
    Body(p): Body<transcription::Request>,
) -> Reply {
    let p = std::sync::Arc::new(p);
    let wanted = p.clone();
    let (file, raw) = state.view(wid.clone(), move |ctx| transcription::original(ctx, wanted.pins())).await?;
    let suggestion = transcription::suggest(&state.store.config, file, raw, p.index()).await.map_err(Refusal)?;
    // Reading can outlive the person's access, or the file they chose.
    state.view(wid, move |ctx| transcription::inputs(ctx, p.pins()).map(drop)).await?;
    Ok(Json(suggestion))
}
