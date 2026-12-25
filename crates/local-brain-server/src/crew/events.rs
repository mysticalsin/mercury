//! `GET /api/events`: tells open windows what changed, and streams a running job to its owner.

use std::convert::Infallible;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::response::sse::{Event as Frame, Sse};
use axum::routing::get;
use crew_core::Event;
use crew_core::store::exists;
use futures::Stream;
use futures::stream::unfold;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::sleep;

use super::{CrewState, Reply};

const HEARTBEAT: Duration = Duration::from_secs(15);

pub fn routes() -> Router<CrewState> {
    Router::new().route("/api/events", get(events))
}

/// An empty workspace means that anything this member can see may have changed.
fn revision(workspace: &str) -> Frame {
    Frame::default().event("revision").data(json!({"workspace": workspace}).to_string())
}

/// What this member's windows may learn from an event. Refused once the session is over.
async fn frame(state: &CrewState, actor: &str, event: Event) -> Reply<Option<Frame>> {
    match event {
        Event::Delta { workspace, owner, job, thinking, text } => {
            if owner != actor {
                return Ok(None);
            }
            let ws_check = workspace.clone();
            let actor_owned = actor.to_string();
            let member_now = state.read(move |db, _| {
                let member = "SELECT 1 FROM members WHERE workspace=? AND address=?";
                Ok(ws_check.is_empty() || exists(db, member, [&ws_check, &actor_owned])?)
            });
            if !member_now.await? {
                return Ok(None);
            }
            let data = json!({"workspace": workspace, "job": job, "thinking": thinking, "text": text});
            Ok(Some(Frame::default().event("delta").data(data.to_string())))
        }
        Event::Revision { workspace } => {
            let frame = revision(&workspace);
            let actor_owned = actor.to_string();
            let known = state.read(move |db, _| {
                let member = "SELECT 1 FROM members WHERE workspace=? AND address=?";
                Ok(workspace.is_empty() || exists(db, member, [&workspace, &actor_owned])?)
            });
            Ok(known.await?.then_some(frame))
        }
    }
}

async fn events(State(state): State<CrewState>) -> Reply<Sse<impl Stream<Item = Result<Frame, Infallible>>>> {
    let actor = state.request_actor();
    // Subscribe before the first read, so nothing falls between the two.
    let feed = state.store.events.subscribe();
    state.touch().await?;
    let first = Some(revision(""));
    let stream = unfold((state, actor, feed, first), |(state, actor, mut feed, first)| async move {
        if let Some(frame) = first {
            return Some((Ok(frame), (state, actor, feed, None)));
        }
        loop {
            let event = tokio::select! {
                () = state.closing.cancelled() => return None,
                event = feed.recv() => match event {
                    Ok(event) => event,
                    Err(RecvError::Lagged(_)) => Event::Revision { workspace: String::new() },
                    Err(RecvError::Closed) => return None,
                },
                () = sleep(HEARTBEAT) => {
                    state.touch().await.ok()?;
                    return Some((Ok(Frame::default().comment("")), (state, actor, feed, None)));
                }
            };
            if let Some(frame) = frame(&state, &actor, event).await.ok()? {
                return Some((Ok(frame), (state, actor, feed, None)));
            }
        }
    });
    Ok(Sse::new(stream))
}
