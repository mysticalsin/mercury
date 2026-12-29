//! Workspace-scoped Hindsight Context Pack & Reflect HTTP endpoints (`/api/w/{wid}/context/*`).
//! Enforces authenticated workspace membership, tenant isolation, desk-only personal vault &
//! policy-approved local git repository inspection, and strict budget/item clamping.

use std::path::PathBuf;

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use crew_core::{Ctx, Error};
use guard::policy::Policy;
use serde::Deserialize;
use serde_json::Value;
use workspace_core::tenant::LOCAL_TENANT_ID;
use workspace_core::{ContextPackRequest, ReflectRequest, RepoSnapshot, inspect_repo};

use super::{Body, CrewState, Reply};

const MIN_BUDGET: usize = 256;
const MAX_BUDGET: usize = 16_000;
const DEFAULT_BUDGET: usize = 4_000;
const MAX_ITEMS: usize = 40;
const DEFAULT_ITEMS: usize = 12;
const MAX_QUERY_CHARS: usize = 4_000;

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/w/{wid}/context/pack", post(pack))
        .route("/api/w/{wid}/context/reflect", post(reflect))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PackBody {
    query: String,
    #[serde(default)]
    agent_id: Option<String>,
    #[serde(default)]
    room_id: Option<String>,
    #[serde(default)]
    token_budget: Option<usize>,
    #[serde(default)]
    max_items: Option<usize>,
    #[serde(default)]
    domain: Option<String>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    include_graph: Option<bool>,
    #[serde(default)]
    include_repos: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReflectBody {
    topic: String,
    #[serde(default)]
    agent_id: Option<String>,
    #[serde(default)]
    room_id: Option<String>,
    #[serde(default)]
    token_budget: Option<usize>,
    #[serde(default)]
    domain: Option<String>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    include_repos: Option<bool>,
}

fn clamp_text(raw: &str) -> String {
    raw.trim().chars().take(MAX_QUERY_CHARS).collect()
}

fn normalize_format(fmt: Option<String>) -> String {
    match fmt.as_deref().map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("xml") => "xml".into(),
        _ => "markdown".into(),
    }
}

fn resolve_agent_id(ctx: &Ctx, requested: Option<&str>) -> crew_core::Result<String> {
    if let Some(id) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(id.to_string());
    }
    let agents = ctx.all("agent")?;
    if let Some(lead) = agents.iter().find(|a| !a.has("archived") && a.has("lead")) {
        return Ok(lead.id.clone());
    }
    if let Some(first) = agents.iter().find(|a| !a.has("archived")) {
        return Ok(first.id.clone());
    }
    Err(Error::new(404, "No active agent exists in this workspace."))
}

fn approved_repo_roots(state: &CrewState, tid: &str, actor: &str, room_id: Option<&str>, include_repos: bool) -> Vec<PathBuf> {
    if !include_repos
        || room_id.is_some()
        || tid != LOCAL_TENANT_ID
        || guard::policy::on_server()
        || !state.store.config.at_desk(actor)
    {
        return Vec::new();
    }
    let policy = Policy::current(state.store.config.root().as_deref());
    state
        .store
        .config
        .folders
        .values()
        .filter(|path| policy.folder(path).is_ok())
        .take(4)
        .cloned()
        .collect()
}

async fn inspect_repos_off_thread(roots: Vec<PathBuf>) -> Vec<RepoSnapshot> {
    if roots.is_empty() {
        return Vec::new();
    }
    tokio::task::spawn_blocking(move || {
        roots.into_iter().filter_map(|root| inspect_repo(&root)).collect()
    })
    .await
    .unwrap_or_default()
}

async fn pack(State(state): State<CrewState>, Path(wid): Path<String>, Body(body): Body<PackBody>) -> Reply<Json<Value>> {
    // Verify authenticated workspace membership before touching disk repos or vault.
    state.view(wid.clone(), |_| Ok(())).await?;
    let tid = state.request_tenant_id();
    let actor = state.request_actor();
    let room_id = body.room_id.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
    let include_repos = body.include_repos.unwrap_or(true);
    let repo_roots = approved_repo_roots(&state, &tid, &actor, room_id.as_deref(), include_repos);
    let repos = inspect_repos_off_thread(repo_roots).await;
    let use_vault = room_id.is_none() && tid == LOCAL_TENANT_ID && state.store.config.at_desk(&actor);
    let vault = use_vault.then(|| state.store.config.open_vault()).flatten();

    let req = ContextPackRequest {
        query: clamp_text(&body.query),
        token_budget: body.token_budget.unwrap_or(DEFAULT_BUDGET).clamp(MIN_BUDGET, MAX_BUDGET),
        max_items: body.max_items.unwrap_or(DEFAULT_ITEMS).clamp(1, MAX_ITEMS),
        domain: body.domain.map(|d| d.trim().to_string()).filter(|d| !d.is_empty()),
        format: normalize_format(body.format),
        include_graph: body.include_graph.unwrap_or(true),
    };
    let agent_req = body.agent_id;

    state
        .view(wid, move |ctx| {
            let agent_id = resolve_agent_id(ctx, agent_req.as_deref())?;
            let packed = crew_core::retrieval::pack_context(
                ctx,
                &agent_id,
                room_id.as_deref(),
                vault.as_ref(),
                &repos,
                req,
            )?;
            Ok(Json(packed))
        })
        .await
}

async fn reflect(State(state): State<CrewState>, Path(wid): Path<String>, Body(body): Body<ReflectBody>) -> Reply<Json<Value>> {
    // Verify authenticated workspace membership before touching disk repos or vault.
    state.view(wid.clone(), |_| Ok(())).await?;
    let tid = state.request_tenant_id();
    let actor = state.request_actor();
    let room_id = body.room_id.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
    let include_repos = body.include_repos.unwrap_or(true);
    let repo_roots = approved_repo_roots(&state, &tid, &actor, room_id.as_deref(), include_repos);
    let repos = inspect_repos_off_thread(repo_roots).await;
    let use_vault = room_id.is_none() && tid == LOCAL_TENANT_ID && state.store.config.at_desk(&actor);
    let vault = use_vault.then(|| state.store.config.open_vault()).flatten();

    let req = ReflectRequest {
        topic: clamp_text(&body.topic),
        token_budget: body.token_budget.unwrap_or(DEFAULT_BUDGET).clamp(MIN_BUDGET, MAX_BUDGET),
        domain: body.domain.map(|d| d.trim().to_string()).filter(|d| !d.is_empty()),
        format: normalize_format(body.format),
    };
    let agent_req = body.agent_id;

    state
        .view(wid, move |ctx| {
            let agent_id = resolve_agent_id(ctx, agent_req.as_deref())?;
            let brief = crew_core::retrieval::reflect_context(
                ctx,
                &agent_id,
                room_id.as_deref(),
                vault.as_ref(),
                &repos,
                req,
            )?;
            Ok(Json(brief))
        })
        .await
}
