//! `GET /api/events`: tells open windows what changed, and streams a running job to those who may read it.

use std::convert::Infallible;
use std::pin::pin;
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
async fn frame(state: &CrewState, actor: &str, tenant_id: &str, event: Event) -> Reply<Option<Frame>> {
    match event {
        Event::Delta { workspace, owner, job, shared, thinking, text } => {
            let data = json!({"workspace": workspace, "job": job, "thinking": thinking, "text": text});
            let ws_check = workspace.clone();
            let actor_owned = actor.to_string();
            let tid_owned = tenant_id.to_string();
            let member_now = state.run(move |s| {
                let store = s.tenant_pool.store_for_tenant(&tid_owned)?;
                store.read(|db| {
                    if !ws_check.is_empty()
                        && (s.deployment_mode == workspace_core::tenant::DeploymentMode::SaasMultiTenant
                            || tid_owned != workspace_core::tenant::LOCAL_TENANT_ID)
                    {
                        crew_core::tenancy::assert_workspace_in_tenant(db, &tid_owned, &ws_check)?;
                    }
                    let member = "SELECT 1 FROM members WHERE workspace=? AND address=?";
                    Ok(ws_check.is_empty() || exists(db, member, [&ws_check, &actor_owned])?)
                })
            });
            let is_member = member_now.await.unwrap_or(false);
            if !is_member {
                return Ok(None);
            }
            // What the model thinks stays with the person who asked. Asked each time, because
            // somebody can be taken out of the room while it writes.
            let reads = owner == actor
                || (shared && !thinking && state.view(workspace, move |ctx| ctx.find(&job)).await.is_ok());
            Ok(reads.then(|| Frame::default().event("delta").data(data.to_string())))
        }
        Event::Talk { owner, state: shown } => Ok((owner == actor).then(|| Frame::default().event("talk").data(shown))),
        Event::Hover { owner } => Ok((owner == actor).then(|| Frame::default().event("hover").data("{}"))),
        Event::Revision { only: Some(person), .. } if person != actor => Ok(None),
        Event::Revision { workspace, .. } => {
            let frame = revision(&workspace);
            let actor_owned = actor.to_string();
            let tid_owned = tenant_id.to_string();
            let known = state.run(move |s| {
                let store = s.tenant_pool.store_for_tenant(&tid_owned)?;
                store.read(|db| {
                    if !workspace.is_empty()
                        && (s.deployment_mode == workspace_core::tenant::DeploymentMode::SaasMultiTenant
                            || tid_owned != workspace_core::tenant::LOCAL_TENANT_ID)
                        && crew_core::tenancy::assert_workspace_in_tenant(db, &tid_owned, &workspace).is_err()
                    {
                        return Ok(false);
                    }
                    let member = "SELECT 1 FROM members WHERE workspace=? AND address=?";
                    Ok(workspace.is_empty() || exists(db, member, [&workspace, &actor_owned])?)
                })
            });
            Ok(known.await?.then_some(frame))
        }
    }
}

async fn events(State(state): State<CrewState>) -> Reply<Sse<impl Stream<Item = Result<Frame, Infallible>>>> {
    let actor = state.request_actor();
    let tid = state.request_tenant_id();
    // Subscribe on the tenant's store before the first read, so nothing falls between the two.
    let tenant_store = state.tenant_pool.store_for_tenant(&tid)?;
    let feed = tenant_store.events.subscribe();
    state.touch().await?;
    let first = Some(revision(""));
    let stream = unfold((state, actor, tid, feed, first), |(state, actor, tid, mut feed, first)| async move {
        if let Some(frame) = first {
            return Some((Ok(frame), (state, actor, tid, feed, None)));
        }
        // Counted from this window's last frame, whatever others do meanwhile.
        let mut silent = pin!(sleep(HEARTBEAT));
        loop {
            let event = tokio::select! {
                () = state.closing.cancelled() => return None,
                event = feed.recv() => match event {
                    Ok(event) => event,
                    Err(RecvError::Lagged(_)) => Event::Revision { workspace: String::new(), only: None },
                    Err(RecvError::Closed) => return None,
                },
                () = &mut silent => {
                    state.touch().await.ok()?;
                    return Some((Ok(Frame::default().comment("")), (state, actor, tid, feed, None)));
                }
            };
            if let Some(frame) = frame(&state, &actor, &tid, event).await.ok()? {
                return Some((Ok(frame), (state, actor, tid, feed, None)));
            }
        }
    });
    Ok(Sse::new(stream))
}
