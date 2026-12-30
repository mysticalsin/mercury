//! Enterprise Multi-Tenant Administration, Governance Posture, Legal Holds,
//! Scoped Principal API Tokens, Selective Single-Tenant Backup/Restore, Usage Metering,
//! and WORM Audit Trail HTTP API.

use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use crew_core::tenancy::{self, AuditEventInput, AuditQuery, OnboardTenantInput, TenantSnapshot};
use crew_core::{Result, allow, require, workspaces};
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::tenant::{
    DeploymentMode, IsolationModel, LOCAL_TENANT_ID, TenantConfig, TenantContext,
    TenantQuotaPolicy, TenantRole,
};

use crate::crew::{Body, CrewState, Inner, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/enterprise/posture", get(posture))
        .route("/api/enterprise/tenants", get(list_tenants).post(onboard_tenant))
        .route("/api/enterprise/tenants/{tid}", get(get_tenant))
        .route("/api/enterprise/tenants/{tid}/config", get(get_config).patch(update_config))
        .route("/api/enterprise/tenants/{tid}/quotas", get(get_quotas).put(update_quotas))
        .route("/api/enterprise/tenants/{tid}/members", get(list_members).post(set_member))
        .route("/api/enterprise/tenants/{tid}/tokens", get(list_tokens).post(create_token))
        .route("/api/enterprise/tenants/{tid}/tokens/{id}", delete(revoke_token))
        .route("/api/enterprise/tenants/{tid}/workspaces", post(create_workspace))
        .route("/api/enterprise/tenants/{tid}/suspend", post(suspend_tenant))
        .route("/api/enterprise/tenants/{tid}/offboard", post(offboard_tenant))
        .route("/api/enterprise/tenants/{tid}/legal-holds", get(list_legal_holds).post(place_legal_hold))
        .route("/api/enterprise/tenants/{tid}/legal-holds/{id}/release", post(release_legal_hold))
        .route("/api/enterprise/tenants/{tid}/backup", post(backup_tenant))
        .route("/api/enterprise/tenants/{tid}/restore", post(restore_tenant))
        .route("/api/enterprise/tenants/{tid}/rotate-key", post(rotate_key))
        .route("/api/enterprise/tenants/{tid}/usage", get(tenant_usage))
        .route("/api/enterprise/audit", get(list_audit))
        .route("/api/enterprise/audit/verify", get(verify_audit))
        .route("/api/enterprise/audit/export", get(export_audit))
}

#[derive(Clone)]
struct RequestIdentity {
    actor: String,
    is_launch_token: bool,
    bound_tenant_id: Option<String>,
    auth_method: String,
    trace_id: String,
}

impl FromRequestParts<CrewState> for RequestIdentity {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &CrewState,
    ) -> std::result::Result<Self, Self::Rejection> {
        let trace_id = parts
            .headers
            .get("x-request-id")
            .or_else(|| parts.headers.get("x-mercury-trace-id"))
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 128)
            .map(String::from)
            .unwrap_or_else(|| state.request_trace_id());

        if let Some(p) = crate::auth::current_principal()
            .or_else(|| parts.extensions.get::<crate::auth::AuthenticatedPrincipal>().cloned())
        {
            return Ok(RequestIdentity {
                actor: p.actor,
                is_launch_token: p.is_launch_token,
                bound_tenant_id: (!p.is_launch_token).then_some(p.tenant_id),
                auth_method: p.auth_method,
                trace_id,
            });
        }

        // Behind Opus's hosted `door`, only the server owner holds platform-admin onboarding privilege.
        if let Some(visit) = parts.extensions.get::<crate::door::Visit>() {
            return Ok(RequestIdentity {
                actor: state.request_actor(),
                is_launch_token: visit.owner,
                bound_tenant_id: (!visit.owner).then(|| state.request_tenant_id()),
                auth_method: "door_session".into(),
                trace_id,
            });
        }

        // Fail closed when neither `AuthenticatedPrincipal` nor `Visit` is present in server modes.
        let local_desktop = state.deployment_mode == DeploymentMode::LocalDesktop;
        Ok(RequestIdentity {
            actor: state.request_actor(),
            is_launch_token: local_desktop,
            bound_tenant_id: (!local_desktop).then(|| state.request_tenant_id()),
            auth_method: state.request_auth_method(),
            trace_id,
        })
    }
}

fn target_tenant(identity: &RequestIdentity, headers: &HeaderMap, query_tid: Option<&str>) -> String {
    if let Some(bound) = identity.bound_tenant_id.as_deref() {
        // Non-launch tokens are cryptographically bound to one tenant; never default to `tnt_local`.
        return query_tid
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                headers
                    .get("x-tenant-id")
                    .and_then(|v| v.to_str().ok())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or(bound)
            .to_string();
    }
    query_tid
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            headers
                .get("x-tenant-id")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or(LOCAL_TENANT_ID)
        .to_string()
}

/// Resolves an authoritative `TenantContext` fail-closed.
/// Every principal — including launch-token callers — MUST hold an active membership
/// in `tenant_memberships` for `tid` (zero god-mode bypass across tenants).
fn resolve_admin_context(s: &Inner, tid: &str, id: &RequestIdentity) -> Result<TenantContext> {
    if let Some(bound) = id.bound_tenant_id.as_deref() {
        require(bound == tid, 403, "Your credentials are scoped to a different tenant.")?;
    }
    tenancy::resolve_tenant_context(&s.store, tid, &id.actor, s.deployment_mode, &id.trace_id)
}

/// Governance & Compliance Posture summary surfaced in the persistent operator status chrome.
async fn posture(State(state): State<CrewState>, id: RequestIdentity, headers: HeaderMap) -> Reply {
    let tid = target_tenant(&id, &headers, None);
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let tenant = tenancy::get_tenant(&s.store, ctx.tenant_id().as_str())?;
            let quotas = tenancy::get_quotas(&s.store, ctx.tenant_id().as_str())?;
            let chain = tenancy::verify_audit_chain(&s.store, ctx.tenant_id().as_str())?;
            let tenants = tenancy::list_tenants_for_actor(&s.store, &id.actor, s.deployment_mode)?;
            let active_holds = tenancy::list_legal_holds(&s.store, &ctx)
                .map(|list| list.into_iter().filter(|h| h.released_at == 0).count())
                .unwrap_or(0);
            // A tenant's lock covers its own notes. Agents' runs follow the main folder, so nobody is
            // told "Air-Gapped" while only one of the two is shut.
            let main = s.store.config.root();
            let own = main.as_deref().map(|main| ctx.tenant_id().notes_in(main));
            let cut_off = [&main, &own].into_iter().all(|notes| guard::policy::cut_off(notes.as_deref()));
            Ok(Json(json!({
                "ok": true,
                "cutOff": cut_off,
                "deploymentMode": s.deployment_mode.as_str(),
                "isolationModel": tenant.isolation_mode.as_str(),
                "tenant": tenant,
                "quotas": quotas,
                "actor": id.actor,
                "authMethod": id.auth_method,
                "role": ctx.role().as_str(),
                "tenantsCount": tenants.len(),
                "activeLegalHoldsCount": active_holds,
                "auditChain": chain,
                "uptimeSeconds": s.metrics.uptime_seconds(),
            })))
        })
        .await
}

async fn list_tenants(State(state): State<CrewState>, id: RequestIdentity) -> Reply {
    state
        .run(move |s| {
            let tenants = tenancy::list_tenants_for_actor(&s.store, &id.actor, s.deployment_mode)?;
            Ok(Json(json!({ "ok": true, "tenants": tenants })))
        })
        .await
}

async fn onboard_tenant(
    State(state): State<CrewState>,
    id: RequestIdentity,
    Body(input): Body<OnboardTenantInput>,
) -> Reply<Response> {
    let owner_addr = input.owner_address.trim().to_ascii_lowercase();
    let ws_name = input
        .initial_workspace_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Default Workspace")
        .to_string();
    let (result, initial_owner_token) = state
        .run(move |s| {
            require(
                id.is_launch_token || s.deployment_mode == DeploymentMode::LocalDesktop,
                403,
                "Only platform administrators may onboard new tenants.",
            )?;
            let created = tenancy::onboard_tenant(&s.store, input, &id.trace_id)?;
            let policy = guard::net::egress_policy_for(s.deployment_mode, created.tenant.config.air_gapped);
            guard::net::set_tenant_egress_policy(&created.tenant.id, policy);
            if created.tenant.isolation_mode == IsolationModel::Bridged && !created.initial_workspace_id.is_empty() {
                s.tenant_pool.ensure_bridged_workspace(
                    &created.tenant.id,
                    &created.initial_workspace_id,
                    &owner_addr,
                    &ws_name,
                )?;
            }
            let bootstrap_token = if !created.idempotent_replay {
                let owner_ctx = tenancy::resolve_tenant_context(
                    &s.store,
                    &created.tenant.id,
                    &owner_addr,
                    s.deployment_mode,
                    &id.trace_id,
                )?;
                let minted = tenancy::create_principal_token(
                    &s.store,
                    &owner_ctx,
                    &owner_addr,
                    "Initial Owner Bootstrap Token",
                    None,
                )?;
                Some(minted.token)
            } else {
                None
            };
            Ok((created, bootstrap_token))
        })
        .await?;
    let status = if result.idempotent_replay {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({
            "ok": true,
            "result": result,
            "initialOwnerToken": initial_owner_token,
        })),
    )
        .into_response())
}

async fn get_tenant(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let tenant = tenancy::get_tenant(&s.store, ctx.tenant_id().as_str())?;
            let quotas = tenancy::get_quotas(&s.store, ctx.tenant_id().as_str())?;
            Ok(Json(json!({ "ok": true, "tenant": tenant, "quotas": quotas, "role": ctx.role().as_str() })))
        })
        .await
}

async fn get_config(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let tenant = tenancy::get_tenant(&s.store, ctx.tenant_id().as_str())?;
            Ok(Json(json!({ "ok": true, "config": tenant.config })))
        })
        .await
}

async fn update_config(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
    Body(config): Body<TenantConfig>,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let tenant = tenancy::update_tenant_config(&s.store, &ctx, config)?;
            // Propagate live Air-Gap / egress policy updates immediately without restart (Finding #9).
            let policy = guard::net::egress_policy_for(s.deployment_mode, tenant.config.air_gapped);
            guard::net::set_tenant_egress_policy(&tenant.id, policy);
            Ok(Json(json!({ "ok": true, "tenant": tenant })))
        })
        .await
}

async fn get_quotas(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let quotas = tenancy::get_quotas(&s.store, ctx.tenant_id().as_str())?;
            Ok(Json(json!({ "ok": true, "quotas": quotas })))
        })
        .await
}

async fn update_quotas(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
    Body(quotas): Body<TenantQuotaPolicy>,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let saved = tenancy::update_tenant_quotas(&s.store, &ctx, quotas)?;
            s.invalidate_quota_cache(ctx.tenant_id().as_str());
            let _ = s.tenant_pool.sync_quotas(ctx.tenant_id().as_str(), &saved);
            Ok(Json(json!({ "ok": true, "quotas": saved })))
        })
        .await
}

async fn list_members(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let members = tenancy::list_tenant_members(&s.store, &ctx)?;
            Ok(Json(json!({ "ok": true, "members": members })))
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetMemberReq {
    address: String,
    role: TenantRole,
}

async fn set_member(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
    Body(req): Body<SetMemberReq>,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let member = tenancy::set_tenant_member(&s.store, &ctx, &req.address, req.role)?;
            Ok(Json(json!({ "ok": true, "member": member })))
        })
        .await
}

async fn list_tokens(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let tokens = tenancy::list_principal_tokens(&s.store, &ctx)?;
            Ok(Json(json!({ "ok": true, "tokens": tokens })))
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateTokenReq {
    actor: String,
    label: String,
    #[serde(default)]
    expires_in_secs: Option<i64>,
}

async fn create_token(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
    Body(req): Body<CreateTokenReq>,
) -> Reply<Response> {
    let created = state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            tenancy::create_principal_token(&s.store, &ctx, &req.actor, &req.label, req.expires_in_secs)
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "ok": true, "created": created })),
    )
        .into_response())
}

async fn revoke_token(
    State(state): State<CrewState>,
    Path((tid, token_id)): Path<(String, String)>,
    id: RequestIdentity,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            tenancy::revoke_principal_token(&s.store, &ctx, &token_id)?;
            Ok(Json(json!({ "ok": true, "revoked": token_id })))
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateTenantWorkspaceReq {
    name: String,
}

async fn create_workspace(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
    Body(req): Body<CreateTenantWorkspaceReq>,
) -> Reply<Response> {
    let wid = state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            allow(ctx.role().can_manage_tenant())?;
            if ctx.isolation() == IsolationModel::Bridged {
                let bridged = s.tenant_pool.store_for_tenant(ctx.tenant_id().as_str())?;
                let wid = bridged.write(|db| {
                    workspaces::create_workspace_for_tenant(
                        db,
                        &bridged.config,
                        ctx.caller().as_str(),
                        ctx.tenant_id().as_str(),
                        &req.name,
                    )
                })?;
                tenancy::record_audit_best_effort(
                    &s.store,
                    AuditEventInput {
                        tenant_id: ctx.tenant_id().as_str(),
                        trace_id: ctx.trace_id(),
                        workspace_id: &wid,
                        caller_id: ctx.caller().as_str(),
                        subject_id: ctx.caller().as_str(),
                        auth_method: &id.auth_method,
                        action: "workspace.create",
                        resource_kind: "workspace",
                        resource_id: &wid,
                        decision: "ALLOW",
                        detail: json!({ "name": req.name.trim(), "isolation": "bridged" }),
                    },
                );
                Ok(wid)
            } else {
                tenancy::create_tenant_workspace(&s.store, &ctx, &req.name)
            }
        })
        .await?;
    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "id": wid }))).into_response())
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct ReasonReq {
    reason: String,
}

async fn suspend_tenant(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
    Body(req): Body<ReasonReq>,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let tenant = tenancy::suspend_tenant(&s.store, &ctx, &req.reason)?;
            Ok(Json(json!({ "ok": true, "tenant": tenant })))
        })
        .await
}

async fn offboard_tenant(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
    Body(req): Body<ReasonReq>,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let tenant = tenancy::offboard_tenant(&s.store, &ctx, &req.reason)?;
            s.invalidate_quota_cache(ctx.tenant_id().as_str());
            let purged_bridged_db = s.tenant_pool.purge_bridged_store(ctx.tenant_id().as_str()).unwrap_or(false);
            Ok(Json(json!({
                "ok": true,
                "tenant": tenant,
                "purgedBridgedStore": purged_bridged_db,
            })))
        })
        .await
}

async fn list_legal_holds(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let holds = tenancy::list_legal_holds(&s.store, &ctx)?;
            Ok(Json(json!({ "ok": true, "legalHolds": holds })))
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PlaceLegalHoldReq {
    #[serde(default)]
    workspace_id: Option<String>,
    reason: String,
}

async fn place_legal_hold(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
    Body(req): Body<PlaceLegalHoldReq>,
) -> Reply<Response> {
    let hold = state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            tenancy::place_legal_hold(&s.store, &ctx, req.workspace_id.as_deref(), &req.reason)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "legalHold": hold }))).into_response())
}

async fn release_legal_hold(
    State(state): State<CrewState>,
    Path((tid, hold_id)): Path<(String, String)>,
    id: RequestIdentity,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let hold = tenancy::release_legal_hold(&s.store, &ctx, &hold_id)?;
            Ok(Json(json!({ "ok": true, "legalHold": hold })))
        })
        .await
}

async fn backup_tenant(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            // Fail closed: never silently fall back to control-plane DB if Bridged DB fails to open (Finding #7).
            let data_store = s.tenant_pool.store_for_tenant(ctx.tenant_id().as_str())?;
            let snapshot = tenancy::export_tenant_snapshot_with_data_store(&s.store, &data_store, &ctx)?;
            Ok(Json(json!({ "ok": true, "snapshot": snapshot })))
        })
        .await
}

async fn restore_tenant(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
    Body(snapshot): Body<TenantSnapshot>,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            // Fail closed: never silently restore into control-plane DB if Bridged DB fails to open (Finding #7).
            let data_store = s.tenant_pool.store_for_tenant(ctx.tenant_id().as_str())?;
            let restored =
                tenancy::restore_tenant_snapshot_with_data_store(&s.store, &data_store, &ctx, &snapshot)?;
            Ok(Json(json!({ "ok": true, "restoredEntries": restored })))
        })
        .await
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct RotateKeyReq {
    #[serde(default = "default_true")]
    rewrap_existing: bool,
}

fn default_true() -> bool {
    true
}

async fn rotate_key(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
    Body(req): Body<RotateKeyReq>,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            // Fail closed: never silently rotate/rewrap control-plane DB if Bridged DB fails to open (Finding #7).
            let data_store = s.tenant_pool.store_for_tenant(ctx.tenant_id().as_str())?;
            let report = tenancy::rotate_tenant_key(&s.store, &data_store, &ctx, req.rewrap_existing)?;
            Ok(Json(json!({ "ok": true, "rotation": report })))
        })
        .await
}

async fn tenant_usage(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    id: RequestIdentity,
) -> Reply {
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            let mut summary = tenancy::usage_summary(&s.store, ctx.tenant_id().as_str())?;
            let data_store = s.tenant_pool.store_for_tenant(ctx.tenant_id().as_str())?;
            if data_store.path() != s.store.path() {
                let extra = tenancy::usage_summary(&data_store, ctx.tenant_id().as_str())?;
                for (metric, units) in extra.totals_by_metric {
                    *summary.totals_by_metric.entry(metric).or_insert(0) += units;
                }
                summary.event_count += extra.event_count;
            }
            Ok(Json(json!({ "ok": true, "usage": summary })))
        })
        .await
}

async fn list_audit(
    State(state): State<CrewState>,
    id: RequestIdentity,
    headers: HeaderMap,
    Query(mut query): Query<AuditQuery>,
) -> Reply {
    let tid = target_tenant(&id, &headers, query.tenant_id.as_deref());
    query.tenant_id = Some(tid.clone());
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            allow(ctx.role().can_read_audit())?;
            let events = tenancy::query_audit_events(&s.store, &query)?;
            let chain = tenancy::verify_audit_chain(&s.store, ctx.tenant_id().as_str())?;
            Ok(Json(json!({ "ok": true, "tenantId": tid, "events": events, "chain": chain })))
        })
        .await
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct TenantQuery {
    tenant_id: Option<String>,
    format: Option<String>,
}

async fn verify_audit(
    State(state): State<CrewState>,
    id: RequestIdentity,
    headers: HeaderMap,
    Query(q): Query<TenantQuery>,
) -> Reply {
    let tid = target_tenant(&id, &headers, q.tenant_id.as_deref());
    state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            allow(ctx.role().can_read_audit())?;
            let verification = tenancy::verify_audit_chain(&s.store, ctx.tenant_id().as_str())?;
            Ok(Json(json!({ "ok": true, "verification": verification })))
        })
        .await
}

async fn export_audit(
    State(state): State<CrewState>,
    id: RequestIdentity,
    headers: HeaderMap,
    Query(q): Query<TenantQuery>,
) -> Reply<Response> {
    let tid = target_tenant(&id, &headers, q.tenant_id.as_deref());
    let fmt = q.format.unwrap_or_else(|| "jsonl".into()).to_ascii_lowercase();
    let (content_type, ext, body) = state
        .run(move |s| {
            let ctx = resolve_admin_context(s, &tid, &id)?;
            allow(ctx.role().can_read_audit())?;
            match fmt.as_str() {
                "csv" => Ok((
                    "text/csv; charset=utf-8",
                    "csv",
                    tenancy::export_audit_csv(&s.store, ctx.tenant_id().as_str())?,
                )),
                _ => Ok((
                    "application/x-ndjson; charset=utf-8",
                    "jsonl",
                    tenancy::export_audit_jsonl(&s.store, ctx.tenant_id().as_str())?,
                )),
            }
        })
        .await?;
    let disp = format!("attachment; filename=\"mercury-audit.{ext}\"");
    let headers = [
        (header::CONTENT_TYPE, content_type.to_string()),
        (header::CONTENT_DISPOSITION, disp),
        (header::CACHE_CONTROL, "no-store".to_string()),
    ];
    Ok((headers, body).into_response())
}

#[allow(dead_code)]
fn _assert_value_used(_: Value) {}
