//! What a configured folder holds, before anything is read or connected.

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use crew_core::{folder_io, storage};
use crew_core::folders::Label;

use super::{Body, CrewState, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new().route("/api/w/{wid}/folder-files", post(files))
}

async fn files(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Label>) -> Reply {
    let (space, name) = (wid.clone(), p.name.to_string());
    let path = state.view(space, move |ctx| folder_io::location(ctx, &name)).await?;
    // The disk is read without holding the database, then access is checked again.
    let listing = state.run(move |_| folder_io::scan(&path, None)).await?;
    let database = state.store.path().to_path_buf();
    let room = state.view(wid, move |ctx| {
        folder_io::location(ctx, &p.name)?;
        storage::room(ctx, &database)
    });
    let mut choices = listing.choices();
    choices["room"] = room.await?;
    Ok(Json(choices))
}
