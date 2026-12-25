//! Public website HTTP routes (`/audit`, `/webpage`, `/refresh-page`, `/read-page`) and the
//! background web crawl / scheduled update monitor.

use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use crew_core::fields::{Id, Line, Text, Version};
use crew_core::site_policy::{fetch_public_page, public_link};
use crew_core::updates::WebpageInput;
use crew_core::{Store, require, sites, updates, valid, web};
use serde::Deserialize;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::{Body, CrewState, Part, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/w/{wid}/audit", post(audit))
        .route("/api/w/{wid}/webpage", post(webpage))
        .route("/api/w/{wid}/refresh-page", post(refresh_page))
        .route("/api/w/{wid}/read-page", post(read_page))
}

async fn audit(State(state): State<CrewState>, Part(Path(wid)): Part<Path<String>>) -> Reply {
    state.touch().await?;
    let actor = state.request_actor();
    let entry = updates::run_audit(&state.store, &wid, &actor, false).await?;
    Ok(Json(entry.view()))
}

async fn webpage(
    State(state): State<CrewState>,
    Part(Path(wid)): Part<Path<String>>,
    Body(input): Body<WebpageInput>,
) -> Reply {
    state.touch().await?;
    let actor = state.request_actor();
    let entry = updates::add_webpage(&state.store, &wid, &actor, input).await?;
    Ok(Json(entry.view()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RefreshInput {
    id: Id,
    version: Version,
}

async fn refresh_page(
    State(state): State<CrewState>,
    Part(Path(wid)): Part<Path<String>>,
    Body(input): Body<RefreshInput>,
) -> Reply {
    state.touch().await?;
    let actor = state.request_actor();
    let result = updates::refresh_page(&state.store, &wid, &actor, &input.id, input.version.0).await?;
    Ok(Json(result))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadPageInput {
    agent: Id,
    #[serde(default)]
    room: Line,
    url: Text<1, 2048>,
}

async fn read_page(
    State(state): State<CrewState>,
    Part(Path(wid)): Part<Path<String>>,
    Body(input): Body<ReadPageInput>,
) -> Reply {
    state.touch().await?;
    let url = input.url.into_string();
    let agent_id = input.agent.into_string();
    let room_id = input.room.into_string();
    let check_url = url.clone();
    let check_agent = agent_id.clone();
    let check_room = room_id.clone();
    state
        .view(wid.clone(), move |ctx| {
            let agent = ctx.get(&check_agent, "agent")?;
            require(!agent.has("archived"), 403, "This agent is archived.")?;
            require(agent.contains("tools", "Browser"), 403, "Browser is off for this agent.")?;
            if !check_room.is_empty() {
                let room = ctx.get(&check_room, "room")?;
                let in_room = room.owner == ctx.actor || room.contains("members", &ctx.actor);
                require(in_room, 403, "You are not a member of this room.")?;
                require(room.contains("agents", &agent.id), 403, "This agent is not in this room.")?;
            }
            web::checked_origin(ctx.config, &check_url)?;
            valid(public_link(&check_url), "Choose a public HTML page without account actions.")?;
            Ok(())
        })
        .await?;

    let fetched = fetch_public_page(&state.store.config, &url).await?;

    // Recheck membership, room roster, and Browser access after fetching so a revoked agent or
    // departed member never receives a late page result.
    state
        .view(wid, move |ctx| {
            let agent = ctx.get(&agent_id, "agent")?;
            require(!agent.has("archived"), 403, "This agent is archived.")?;
            require(agent.contains("tools", "Browser"), 403, "Browser is off for this agent.")?;
            if !room_id.is_empty() {
                let room = ctx.get(&room_id, "room")?;
                let in_room = room.owner == ctx.actor || room.contains("members", &ctx.actor);
                require(in_room, 403, "You are not a member of this room.")?;
                require(room.contains("agents", &agent.id), 403, "This agent is not in this room.")?;
            }
            Ok(())
        })
        .await?;

    Ok(Json(json!({
        "url": fetched.url,
        "title": fetched.title,
        "text": fetched.text,
        "truncated": fetched.truncated,
        "links": fetched.links,
        "duration": fetched.duration,
    })))
}

/// Runs queued website crawls and due daily/weekly refreshes while this process leads its database.
pub struct WebMonitor {
    cancel: CancellationToken,
    thread: Option<JoinHandle<()>>,
}

impl WebMonitor {
    pub fn start(store: Arc<Store>, leading: impl Fn() -> bool + Send + 'static) -> Self {
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let thread = thread::Builder::new()
            .name("mercury-web".into())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
                    return;
                };
                runtime.block_on(async move {
                    while !stop.is_cancelled() {
                        let worked = if leading() {
                            let s = tokio::select! {
                                biased;
                                () = stop.cancelled() => break,
                                res = sites::step_due_websites(&store) => res.unwrap_or(false),
                            };
                            let u = tokio::select! {
                                biased;
                                () = stop.cancelled() => break,
                                res = updates::step_due_updates(&store) => res.unwrap_or(false),
                            };
                            s || u
                        } else {
                            false
                        };
                        let pause = if worked { Duration::from_millis(80) } else { Duration::from_millis(450) };
                        tokio::select! {
                            biased;
                            () = stop.cancelled() => break,
                            () = tokio::time::sleep(pause) => {}
                        }
                    }
                });
            })
            .ok();
        Self { cancel, thread }
    }

    pub fn stop(mut self) {
        self.cancel.cancel();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}
