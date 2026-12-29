//! Connected apps. A connection belongs to the person, not to a workspace, so these routes have no
//! workspace in their address. All waiting on vendors happens outside any transaction.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use crew_core::apps::{Hub, Level};
use crew_core::{Error, require};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Body, CrewState, Part, Refusal, Reply};
use crate::door::Attempt;

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/apps", get(catalog))
        .route("/api/connections", get(overview).post(connect))
        .route("/api/connections/server", post(add_server))
        .route("/api/connections/program", post(add_program))
        .route("/api/sign-ins/{id}/finish", post(finish))
        .route("/api/sign-ins/{id}/cancel", post(cancel))
        .route("/api/connections/{id}", get(detail))
        .route("/api/connections/{id}/reconnect", post(reconnect))
        .route("/api/connections/{id}/check", post(check))
        .route("/api/connections/{id}/tools", post(set_tool))
        .route("/api/connections/{id}/agents", post(set_agent))
        .route("/api/connections/{id}/default", post(make_default))
        .route("/api/connections/{id}/disconnect", post(disconnect))
        .route("/api/connections/{id}/stop", post(stop))
}

/// The connections, once this window's session still stands.
async fn hub(state: &CrewState) -> Result<Arc<Hub>, Refusal> {
    state.read(|_, _| Ok(())).await?;
    let hub = state.store.config.apps.get().cloned();
    Ok(hub.ok_or_else(|| Error::new(500, "Connections are not available."))?)
}

fn done(result: crew_core::Result<Value>) -> Reply {
    Ok(Json(result?))
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    q: String,
}

async fn catalog(State(state): State<CrewState>, Part(Query(p)): Part<Query<Search>>) -> Reply {
    Ok(Json(hub(&state).await?.catalog(&p.q)))
}

async fn overview(State(state): State<CrewState>) -> Reply {
    let hub = hub(&state).await?;
    state.run(move |s| Ok(Json(hub.overview(&s.actor)))).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Connect {
    app: String,
    method: String,
    #[serde(default)]
    values: BTreeMap<String, String>,
}

/// An answer that may send the person to sign in somewhere else.
type Began = std::result::Result<(Option<Extension<Attempt>>, Json<Value>), Refusal>;

/// On a server the vendor's answer comes back to the door, which hands it to this.
pub(crate) fn began(hub: Arc<Hub>, owner: &str, result: crew_core::Result<Value>) -> Began {
    let answer = result?;
    let attempt = answer["signIn"]["url"].as_str().and_then(|page| {
        let (owner, id) = (owner.to_string(), answer["signIn"]["id"].as_str()?.to_string());
        Attempt::new(page, move |query| async move {
            let done = hub.answered(&owner, &id, query).await.map_err(|error| error.message)?;
            let name = done["connection"]["name"].as_str().unwrap_or("The app");
            Ok(format!("{name} is connected. You can close this tab and go back to Mercury."))
        })
    });
    Ok((attempt.map(Extension), Json(answer)))
}

async fn connect(State(state): State<CrewState>, Body(p): Body<Connect>) -> Began {
    let hub = hub(&state).await?;
    let result = hub.connect(&state.actor, &p.app, &p.method, &p.values).await;
    began(hub, &state.actor, result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Server {
    name: String,
    url: String,
    #[serde(default)]
    token: String,
    /// The header the key travels in, when it is not the usual one.
    #[serde(default)]
    header: String,
    #[serde(default, rename = "clientId")]
    client_id: String,
}

async fn add_server(State(state): State<CrewState>, Body(p): Body<Server>) -> Began {
    let hub = hub(&state).await?;
    let result = hub.add_server_with(&state.actor, &p.name, &p.url, &p.token, &p.header, &p.client_id).await;
    began(hub, &state.actor, result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Program {
    name: String,
    program: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
}

async fn add_program(State(state): State<CrewState>, Body(p): Body<Program>) -> Reply {
    done(hub(&state).await?.add_program(&state.actor, &p.name, &p.program, &p.args, &p.env).await)
}

async fn stop(State(state): State<CrewState>, Path(id): Path<String>) -> Reply {
    done(hub(&state).await?.stop_program(&state.actor, &id).await)
}

async fn finish(State(state): State<CrewState>, Path(id): Path<String>) -> Reply {
    let hub = hub(&state).await?;
    tokio::select! {
        // A server that stops does not wait for a browser.
        () = state.closing.cancelled() => Err(Error::new(503, "Mercury is closing.").into()),
        result = hub.finish(&state.actor, &id) => done(result),
    }
}

async fn cancel(State(state): State<CrewState>, Path(id): Path<String>) -> Reply {
    hub(&state).await?.cancel(&state.actor, &id).await?;
    Ok(Json(json!({})))
}

async fn detail(State(state): State<CrewState>, Path(id): Path<String>) -> Reply {
    done(hub(&state).await?.detail(&state.actor, &id).await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Again {
    #[serde(default)]
    values: BTreeMap<String, String>,
}

async fn reconnect(State(state): State<CrewState>, Path(id): Path<String>, Body(p): Body<Again>) -> Began {
    let hub = hub(&state).await?;
    let result = hub.reconnect(&state.actor, &id, &p.values).await;
    began(hub, &state.actor, result)
}

async fn check(State(state): State<CrewState>, Path(id): Path<String>) -> Reply {
    done(hub(&state).await?.check(&state.actor, &id).await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    name: String,
    on: bool,
    /// Of the definition shown, to switch a tool on.
    pin: Option<String>,
}

async fn set_tool(State(state): State<CrewState>, Path(id): Path<String>, Body(p): Body<Switch>) -> Reply {
    let hub = hub(&state).await?;
    state.run(move |s| hub.set_tool(&s.actor, &id, &p.name, p.on, p.pin.as_deref()).map(Json)).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Allow {
    workspace: String,
    agent: String,
    /// How far it may go. Missing or null leaves that to `allowed`.
    #[serde(default)]
    level: Option<Level>,
    /// On or off, as far as was chosen for the agent.
    #[serde(default)]
    allowed: bool,
}

async fn set_agent(State(state): State<CrewState>, Path(id): Path<String>, Body(p): Body<Allow>) -> Reply {
    let hub = hub(&state).await?;
    let (agent, allowed) = (p.agent.clone(), p.allowed || p.level.is_some());
    // Switching an agent off works even after the agent is gone.
    let found = if allowed {
        let own = state.view(p.workspace, move |ctx| {
            let agent = ctx.get(&agent, "agent")?;
            let mine = agent.owner == ctx.actor || agent.text(crew_core::agents::SEAT) == ctx.actor;
            require(mine, 403, "You can connect apps only to your own agents.")?;
            Ok(agent)
        });
        Some(own.await?)
    } else {
        None
    };
    state
        .run(move |s| {
            let set = match (p.level, found) {
                (None, Some(agent)) => hub.set_agent(&s.actor, &id, &agent, true),
                (level, _) => hub.set_level(&s.actor, &id, &p.agent, level),
            };
            set.map(Json)
        })
        .await
}

async fn make_default(State(state): State<CrewState>, Path(id): Path<String>) -> Reply {
    let hub = hub(&state).await?;
    state.run(move |s| hub.make_default(&s.actor, &id).map(Json)).await
}

async fn disconnect(State(state): State<CrewState>, Path(id): Path<String>) -> Reply {
    done(hub(&state).await?.disconnect(&state.actor, &id).await)
}
