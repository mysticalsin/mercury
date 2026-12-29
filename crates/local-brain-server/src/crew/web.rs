//! Reading public pages for a window: preview, import, refresh and the website check.
//!
//! Every address is checked in `crew_core::web`, and access is checked again after the read.

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use crew_core::fields::{Edit, Line, Text};
use crew_core::library::{Audience, check_audience};
use crew_core::web::{self, ImportPage, Page};
use crew_core::{Ctx, Result, agents, allow, now, updates, valid};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Body, CrewState, Refusal, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/w/{wid}/read-page", post(read_page))
        .route("/api/w/{wid}/webpage", post(webpage))
        .route("/api/w/{wid}/refresh-page", post(refresh_page))
        .route("/api/w/{wid}/audit", post(audit))
}

async fn read(state: &CrewState, address: &str) -> std::result::Result<Page, Refusal> {
    let tid = state.request_tenant_id();
    let policy = guard::net::active_egress_policy_for_tenant(&tid);
    if matches!(policy, workspace_core::tenant::EgressPolicy::AirGapped) {
        return Err(Refusal(crew_core::Error::new(
            403,
            "Air-gapped deployment policy blocks all outbound network requests.",
        )));
    }
    let test_site_loopback = cfg!(any(test, debug_assertions))
        && state.deployment_mode != workspace_core::tenant::DeploymentMode::SaasMultiTenant
        && url::Url::parse(address).ok().is_some_and(|u| {
            let origin = u.origin().ascii_serialization();
            state.store.config.sites.contains(&origin)
        });
    if !test_site_loopback {
        guard::net::validate_outbound_url_with_policy(address, &policy)
            .await
            .map_err(|why| Refusal(crew_core::Error::new(403, why)))?;
    }
    web::fetch_by_hand(&state.store.config, address).await.map_err(|failure| Refusal(failure.into()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Browse {
    url: Text<1, 2048>,
    agent: Line,
    #[serde(default)]
    room: Line,
}

async fn read_page(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Browse>) -> Reply {
    let (room, agent) = (p.room.into_string(), p.agent.into_string());
    let access = move |ctx: &Ctx| -> Result<()> {
        if !room.is_empty() {
            let room = ctx.get(&room, "room")?;
            valid(room.text("lead") == agent, "The room lead changed. Reopen the browser.")?;
        }
        agents::available(ctx, &agent)?;
        Ok(())
    };
    let first = access.clone();
    state.view(wid.clone(), move |ctx| first(ctx)).await?;
    let page = read(&state, &p.url).await?;
    // Membership and the room lead may change while the page loads.
    state.view(wid, move |ctx| access(ctx)).await?;
    Ok(Json(json!(page)))
}

async fn webpage(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<ImportPage>) -> Reply {
    let audience =
        Audience { scope: p.scope.name().into(), room: p.room.to_string(), agent: p.agent.to_string() };
    state.view(wid.clone(), move |ctx| check_audience(ctx, &audience)).await?;
    let page = read(&state, &p.url).await?;
    let item = state.edit(wid, move |ctx| Ok(web::webpage(ctx, &p, &page)?.view())).await?;
    Ok(Json(item))
}

async fn refresh_page(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Edit>) -> Reply {
    let target = state
        .view(wid.clone(), move |ctx| updates::prepare(ctx, &ctx.own_at(&p.id, "source", p.version.0)?, ""))
        .await?;
    let page = read(&state, &target.url).await?;
    let outcome =
        state.edit(wid, move |ctx| updates::finish(ctx, &target, Some(&page), now(), "", "")).await?;
    Ok(Json(outcome))
}

async fn audit(State(state): State<CrewState>, Path(wid): Path<String>) -> Reply {
    let url = state
        .view(wid.clone(), |ctx| {
            allow(ctx.admin)?;
            let url = ctx.options.get("website").and_then(Value::as_str).unwrap_or("");
            valid(!url.is_empty(), "Choose your website in Workspace settings.")?;
            Ok(url.to_string())
        })
        .await?;
    let page = read(&state, &url).await?;
    let report = state.edit(wid, move |ctx| Ok(web::save_audit(ctx, &page, false, now())?.view())).await?;
    Ok(Json(report))
}
