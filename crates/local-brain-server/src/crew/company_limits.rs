//! The owner's limits of a server and what was used of them. A Mac on its own has neither.

use axum::{Extension, Json, Router};
use axum::extract::State;
use axum::routing::get;
use crew_core::company_limits::{self, Change};
use crew_core::Error;

use super::{Body, CrewState, Refusal, Reply};
use crate::door::Visit;

pub fn routes() -> Router<CrewState> {
    Router::new().route("/api/limits", get(shown).post(save))
}

/// The door has asked already. This holds by itself, whatever a table of rules says.
fn owner(visit: Option<Extension<Visit>>) -> Result<(), Refusal> {
    match visit {
        Some(visit) if visit.owner => Ok(()),
        Some(_) => Err(Refusal(Error::new(403, "Only the owner of this server can do this."))),
        None => Err(Refusal(Error::new(404, "Only a server has limits."))),
    }
}

async fn shown(State(state): State<CrewState>, visit: Option<Extension<Visit>>) -> Reply {
    owner(visit)?;
    Ok(Json(state.read(|db, s| company_limits::report(db, &s.store.config)).await?))
}

/// Only what is named changes, and only when the page that asks showed the limits as they are now.
async fn save(State(state): State<CrewState>, visit: Option<Extension<Visit>>, Body(asked): Body<Change>) -> Reply {
    owner(visit)?;
    let saved = state.write(move |db, s| {
        company_limits::change(db, &s.store.config, &s.actor, asked)?;
        company_limits::report(db, &s.store.config)
    });
    Ok(Json(saved.await?))
}
