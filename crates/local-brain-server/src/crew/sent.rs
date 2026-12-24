//! What a person's Mac sends here: one item, or a whole workspace that moves.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{FromRequest, Path, Request, State};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use crew_core::extract::{Purpose, inspect};
use crew_core::keep::moving;
use crew_core::library::Share;
use crew_core::sent::{Item, put};
use crew_core::Error;
use serde::Deserialize;
use serde_json::json;

use super::{Body, CrewState, Reply};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct File {
    name: String,
    data: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sent {
    from: String,
    title: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    share: Share,
    /// Where a record of the Brain goes. A Mac of an earlier version names none.
    #[serde(default)]
    area: String,
    #[serde(default)]
    slot: String,
    #[serde(default)]
    file: Option<File>,
}

pub(super) async fn sent(State(state): State<CrewState>, Path(wid): Path<String>, request: Request) -> Reply {
    // Only a member may make this computer read a file, so this is asked before the file is.
    state.view(wid.clone(), |_| Ok(())).await?;
    let Body(p) = Body::<Sent>::from_request(request, &state).await?;
    let (area, slot) = (p.area, p.slot);
    let file = state
        .run(move |_| {
            let Some(file) = p.file else { return Ok((None, p.from, p.title, p.text, p.share)) };
            let data = B64.decode(file.data).map_err(|_| Error::new(422, "The file did not arrive complete."))?;
            let details = inspect(&file.name, &data, Purpose::Library)?;
            Ok((Some((file.name, data, details)), p.from, p.title, p.text, p.share))
        })
        .await?;
    let (file, from, title, text, share) = file;
    let item = Item { from, title, text, share, area, slot, file };
    Ok(Json(state.edit(wid, move |ctx| put(ctx, item)).await?))
}

pub(super) async fn moved_in(State(state): State<CrewState>, data: Bytes) -> Reply {
    let counts = state.run(move |s| moving::take_in(&s.store, &s.actor, &data)).await?;
    Ok(Json(json!({"counts": counts})))
}
