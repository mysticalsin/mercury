//! Enterprise Multi-Tenant Administration, Governance Posture, Legal Holds,
//! Selective Single-Tenant Backup/Restore, Usage Metering, and WORM Audit Trail HTTP API.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use crew_core::tenancy::{
    self, AuditQuery, OnboardTenantInput, TenantSnapshot,
};
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::tenant::{
    LOCAL_TENANT_ID, TenantConfig, TenantQuotaPolicy, TenantRole,
};

use crate::crew::{Body, CrewState, Refusal, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/enterprise/posture", get(posture))
        .route("/api/enterprise/tenants", get(list_tenants).post(onboard_tenant))
        .route("/api/enterprise/tenants/{tid}", get(get_tenant))
        .route("/api/enterprise/tenants/{tid}/config", get(get_config).patch(update_config))
        .route("/api/enterprise/tenants/{tid}/quotas", get(get_quotas).put(update_quotas))
        .route("/api/enterprise/tenants/{tid}/members", get(list_members).post(set_member))
        .route("/api/enterprise/tenants/{tid}/workspaces", post(create_workspace))
        .route("/api/enterprise/tenants/{tid}/suspend", post(suspend_tenant))
        .route("/api/enterprise/tenants/{tid}/offboard", post(offboard_tenant))
        .route("/api/enterprise/tenants/{tid}/legal-holds", get(list_legal_holds).post(place_legal_hold))
        .route("/api/enterprise/tenants/{tid}/legal-holds/{id}/release", post(release_legal_hold))
        .route("/api/enterprise/tenants/{tid}/backup", post(backup_tenant))
        .route("/api/enterprise/tenants/{tid}/restore", post(restore_tenant))
        .route("/api/enterprise/tenants/{tid}/usage", get(tenant_usage))
        .route("/api/enterprise/audit", get(list_audit))
        .route("/api/enterprise/audit/verify", get(verify_audit))
        .route("/api/enterprise/audit/export", get(export_audit))
}

fn trace_id(headers: &HeaderMap) -> String {
    headers
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .map(String::from)
        .unwrap_or_else(|| format!("req_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]))
}

fn target_tenant(headers: &HeaderMap, query_tid: Option<&str>) -> String {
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

/// Governance & Compliance Posture summary surfaced in the persistent operator status chrome.
async fn posture(State(state): State<CrewState>, headers: HeaderMap) -> Reply {
    let tid = target_tenant(&headers, None);
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            let tenant = tenancy::get_tenant(&s.store, ctx.tenant_id().as_str())?;
            let quotas = tenancy::get_quotas(&s.store, ctx.tenant_id().as_str())?;
            let chain = tenancy::verify_audit_chain(&s.store, ctx.tenant_id().as_str())?;
            let tenants = tenancy::list_tenants_for_actor(&s.store, &s.actor, s.deployment_mode)?;
            let active_holds = tenancy::list_legal_holds(&s.store, &ctx)
                .map(|list| list.into_iter().filter(|h| h.released_at == 0).count())
                .unwrap_or(0);
            Ok(Json(json!({
                "ok": true,
                "deploymentMode": s.deployment_mode.as_str(),
                "isolationModel": tenant.isolation_mode.as_str(),
                "tenant": tenant,
                "quotas": quotas,
                "actor": s.actor,
                "role": ctx.role().as_str(),
                "tenantsCount": tenants.len(),
                "activeLegalHoldsCount": active_holds,
                "auditChain": chain,
                "uptimeSeconds": s.metrics.uptime_seconds(),
            })))
        })
        .await
}

async fn list_tenants(State(state): State<CrewState>) -> Reply {
    state
        .run(|s| {
            let tenants = tenancy::list_tenants_for_actor(&s.store, &s.actor, s.deployment_mode)?;
            Ok(Json(json!({ "ok": true, "tenants": tenants })))
        })
        .await
}

async fn onboard_tenant(
    State(state): State<CrewState>,
    headers: HeaderMap,
    Body(input): Body<OnboardTenantInput>,
) -> Reply<Response> {
    let trace = trace_id(&headers);
    let result = state
        .run(move |s| {
            let created = tenancy::onboard_tenant(&s.store, input, &trace)?;
            Ok(created)
        })
        .await?;
    let status = if result.idempotent_replay {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((status, Json(json!({ "ok": true, "result": result }))).into_response())
}

async fn get_tenant(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            let tenant = tenancy::get_tenant(&s.store, ctx.tenant_id().as_str())?;
            let quotas = tenancy::get_quotas(&s.store, ctx.tenant_id().as_str())?;
            Ok(Json(json!({ "ok": true, "tenant": tenant, "quotas": quotas, "role": ctx.role().as_str() })))
        })
        .await
}

async fn get_config(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            let tenant = tenancy::get_tenant(&s.store, ctx.tenant_id().as_str())?;
            Ok(Json(json!({ "ok": true, "config": tenant.config })))
        })
        .await
}

async fn update_config(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    headers: HeaderMap,
    Body(config): Body<TenantConfig>,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            let tenant = tenancy::update_tenant_config(&s.store, &ctx, config)?;
            Ok(Json(json!({ "ok": true, "tenant": tenant })))
        })
        .await
}

async fn get_quotas(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            let quotas = tenancy::get_quotas(&s.store, ctx.tenant_id().as_str())?;
            Ok(Json(json!({ "ok": true, "quotas": quotas })))
        })
        .await
}

async fn update_quotas(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    headers: HeaderMap,
    Body(quotas): Body<TenantQuotaPolicy>,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            let saved = tenancy::update_tenant_quotas(&s.store, &ctx, quotas)?;
            Ok(Json(json!({ "ok": true, "quotas": saved })))
        })
        .await
}

async fn list_members(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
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
    headers: HeaderMap,
    Body(req): Body<SetMemberReq>,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            let member = tenancy::set_tenant_member(&s.store, &ctx, &req.address, req.role)?;
            Ok(Json(json!({ "ok": true, "member": member })))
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
    headers: HeaderMap,
    Body(req): Body<CreateTenantWorkspaceReq>,
) -> Reply<Response> {
    let trace = trace_id(&headers);
    let wid = state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            tenancy::create_tenant_workspace(&s.store, &ctx, &req.name)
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
    headers: HeaderMap,
    Body(req): Body<ReasonReq>,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            let tenant = tenancy::suspend_tenant(&s.store, &ctx, &req.reason)?;
            Ok(Json(json!({ "ok": true, "tenant": tenant })))
        })
        .await
}

async fn offboard_tenant(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    headers: HeaderMap,
    Body(req): Body<ReasonReq>,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            let tenant = tenancy::offboard_tenant(&s.store, &ctx, &req.reason)?;
            Ok(Json(json!({ "ok": true, "tenant": tenant })))
        })
        .await
}

async fn list_legal_holds(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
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
    headers: HeaderMap,
    Body(req): Body<PlaceLegalHoldReq>,
) -> Reply<Response> {
    let trace = trace_id(&headers);
    let hold = state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            tenancy::place_legal_hold(&s.store, &ctx, req.workspace_id.as_deref(), &req.reason)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "legalHold": hold }))).into_response())
}

async fn release_legal_hold(
    State(state): State<CrewState>,
    Path((tid, hold_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            let hold = tenancy::release_legal_hold(&s.store, &ctx, &hold_id)?;
            Ok(Json(json!({ "ok": true, "legalHold": hold })))
        })
        .await
}

async fn backup_tenant(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            let snapshot = tenancy::export_tenant_snapshot(&s.store, &ctx)?;
            Ok(Json(json!({ "ok": true, "snapshot": snapshot })))
        })
        .await
}

async fn restore_tenant(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    headers: HeaderMap,
    Body(snapshot): Body<TenantSnapshot>,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            let restored = tenancy::restore_tenant_snapshot(&s.store, &ctx, &snapshot)?;
            Ok(Json(json!({ "ok": true, "restoredEntries": restored })))
        })
        .await
}

async fn tenant_usage(
    State(state): State<CrewState>,
    Path(tid): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            let summary = tenancy::usage_summary(&s.store, ctx.tenant_id().as_str())?;
            Ok(Json(json!({ "ok": true, "usage": summary })))
        })
        .await
}

async fn list_audit(
    State(state): State<CrewState>,
    headers: HeaderMap,
    Query(mut query): Query<AuditQuery>,
) -> Reply {
    let tid = target_tenant(&headers, query.tenant_id.as_deref());
    let trace = trace_id(&headers);
    query.tenant_id = Some(tid.clone());
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            crew_core::allow(ctx.role().can_read_audit())?;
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
    headers: HeaderMap,
    Query(q): Query<TenantQuery>,
) -> Reply {
    let tid = target_tenant(&headers, q.tenant_id.as_deref());
    let trace = trace_id(&headers);
    state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            crew_core::allow(ctx.role().can_read_audit())?;
            let verification = tenancy::verify_audit_chain(&s.store, ctx.tenant_id().as_str())?;
            Ok(Json(json!({ "ok": true, "verification": verification })))
        })
        .await
}

async fn export_audit(
    State(state): State<CrewState>,
    headers: HeaderMap,
    Query(q): Query<TenantQuery>,
) -> Result<Response, Refusal> {
    let tid = target_tenant(&headers, q.tenant_id.as_deref());
    let trace = trace_id(&headers);
    let fmt = q.format.unwrap_or_else(|| "jsonl".into()).to_ascii_lowercase();
    let (content_type, ext, body) = state
        .run(move |s| {
            let ctx = tenancy::resolve_tenant_context(&s.store, &tid, &s.actor, s.deployment_mode, &trace)?;
            crew_core::allow(ctx.role().can_read_audit())?;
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
    ];
    Ok((headers, body).into_response())
}

#[allow(dead_code)]
fn _assert_value_used(_: Value) {}
