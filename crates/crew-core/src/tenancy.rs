//! Multi-Tenant Control Plane, Tamper-Evident WORM Audit Ledger, Legal Holds,
//! Idempotent Onboarding/Offboarding, Usage Metering, and Selective Single-Tenant Backup/Restore.
//!
//! Implements the complete 19-point multi-tenant engineering contract (Pooled, Bridged, and
//! On-Prem Silo isolation, M:N User↔Tenant memberships with per-tenant roles, server-trusted
//! `TenantContext`, WORM hash-chained audit ledger, legal holds, selective single-tenant
//! recovery, idempotent usage attribution, and structured tenant configuration).

use std::collections::BTreeMap;

use ring::digest::{SHA256, digest};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use workspace_core::tenant::{
    ActorAddress, DeploymentMode, IsolationModel, LOCAL_TENANT_ID, TenantConfig, TenantContext, TenantId,
    TenantQuotaPolicy, TenantRole, TenantStatus,
};

use crate::error::{Error, Result, allow, require, valid};
use crate::module::Module;
use crate::store::{Store, exists, now, uid};
use crate::workspaces;

pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

pub static MODULE: Module = Module {
    name: "tenancy",
    migrations: &[
        ("015_enterprise_multi_tenant", include_str!("../migrations/015_enterprise_multi_tenant.sql")),
        ("016_perf_indexes", include_str!("../migrations/016_perf_indexes.sql")),
        ("017_enterprise_auth_and_dek", include_str!("../migrations/017_enterprise_auth_and_dek.sql")),
    ],
    ..Module::NONE
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TenantRecord {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub isolation_mode: IsolationModel,
    pub status: TenantStatus,
    pub data_residency: String,
    pub config: TenantConfig,
    pub key_version: u32,
    pub created: i64,
    pub updated: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TenantMemberRecord {
    pub tenant_id: String,
    pub address: String,
    pub role: TenantRole,
    pub status: String,
    pub created: i64,
    pub updated: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegalHoldRecord {
    pub id: String,
    pub tenant_id: String,
    pub workspace_id: String,
    pub reason: String,
    pub placed_by: String,
    pub placed_at: i64,
    pub released_at: i64,
    pub released_by: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEvent {
    pub tenant_id: String,
    pub seq: i64,
    pub ts_ms: i64,
    pub trace_id: String,
    pub workspace_id: String,
    pub caller_id: String,
    pub subject_id: String,
    pub auth_method: String,
    pub action: String,
    pub resource_kind: String,
    pub resource_id: String,
    pub decision: String,
    pub payload_sha256: String,
    pub detail: Value,
    pub prev_hash: String,
    pub entry_hash: String,
}

#[derive(Clone, Debug)]
pub struct AuditEventInput<'a> {
    pub tenant_id: &'a str,
    pub trace_id: &'a str,
    pub workspace_id: &'a str,
    pub caller_id: &'a str,
    pub subject_id: &'a str,
    pub auth_method: &'a str,
    pub action: &'a str,
    pub resource_kind: &'a str,
    pub resource_id: &'a str,
    pub decision: &'a str,
    pub detail: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditChainVerification {
    pub tenant_id: String,
    pub valid: bool,
    pub total_events: usize,
    pub head_seq: i64,
    pub head_hash: String,
    pub first_broken_seq: Option<i64>,
    pub failure_reason: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditQuery {
    pub tenant_id: Option<String>,
    pub workspace_id: Option<String>,
    pub action: Option<String>,
    pub decision: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OnboardTenantInput {
    pub id: Option<String>,
    pub slug: String,
    pub name: String,
    pub owner_address: String,
    pub owner_name: Option<String>,
    pub isolation_mode: Option<IsolationModel>,
    pub data_residency: Option<String>,
    pub initial_workspace_name: Option<String>,
    pub onboarding_key: Option<String>,
    pub config: Option<TenantConfig>,
    pub quotas: Option<TenantQuotaPolicy>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardTenantResult {
    pub tenant: TenantRecord,
    pub initial_workspace_id: String,
    pub idempotent_replay: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub tenant_id: String,
    pub totals_by_metric: BTreeMap<String, i64>,
    pub event_count: usize,
}

/// Portable single-tenant backup snapshot for selective recovery in shared/pooled databases
/// (PlanningRoom Checklist #16: restore ONE tenant without overwriting any other tenant).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TenantSnapshot {
    pub format_version: u32,
    pub exported_at: i64,
    pub tenant: TenantRecord,
    pub quotas: TenantQuotaPolicy,
    pub memberships: Vec<TenantMemberRecord>,
    pub workspaces: Vec<SnapshotWorkspace>,
    pub audit_head_seq: i64,
    pub audit_head_hash: String,
    pub checksum_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotWorkspace {
    pub id: String,
    pub name: String,
    pub revision: i64,
    pub options: String,
    pub created: i64,
    pub members: Vec<SnapshotMember>,
    pub entries: Vec<SnapshotEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotMember {
    pub address: String,
    pub account_name: String,
    pub role: String,
    pub manager: Option<String>,
    pub prefs: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotEntry {
    pub id: String,
    pub kind: String,
    pub owner: String,
    pub scope: String,
    pub data: String,
    pub created: i64,
    pub updated: i64,
    pub version: i64,
}

fn sha256_hex(bytes: &[u8]) -> String {
    digest(&SHA256, bytes).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

struct AuditHashFields<'a> {
    prev_hash: &'a str,
    seq: i64,
    ts_ms: i64,
    trace_id: &'a str,
    tenant_id: &'a str,
    workspace_id: &'a str,
    caller_id: &'a str,
    subject_id: &'a str,
    auth_method: &'a str,
    action: &'a str,
    resource_kind: &'a str,
    resource_id: &'a str,
    decision: &'a str,
    payload_sha256: &'a str,
}

fn compute_audit_hash(f: &AuditHashFields<'_>) -> String {
    let canonical = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        f.prev_hash,
        f.seq,
        f.ts_ms,
        f.trace_id,
        f.tenant_id,
        f.workspace_id,
        f.caller_id,
        f.subject_id,
        f.auth_method,
        f.action,
        f.resource_kind,
        f.resource_id,
        f.decision,
        f.payload_sha256,
    );
    sha256_hex(canonical.as_bytes())
}

/// Appends one tamper-evident hash-chained row into `audit_ledger` inside the caller's transaction.
/// Uses O(1) reverse seek on `PRIMARY KEY(tenant_id, seq)` to fetch the chain tip.
pub fn record_audit_event(db: &Connection, input: AuditEventInput<'_>) -> Result<AuditEvent> {
    let ts_ms = now();
    let detail_json = serde_json::to_string(&input.detail)?;
    let payload_sha256 = sha256_hex(detail_json.as_bytes());
    let (prev_seq, prev_hash): (i64, String) = db
        .prepare_cached("SELECT seq, entry_hash FROM audit_ledger WHERE tenant_id=? ORDER BY seq DESC LIMIT 1")?
        .query_row([input.tenant_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .unwrap_or_else(|| (0, GENESIS_HASH.to_string()));
    let seq = prev_seq + 1;
    let entry_hash = compute_audit_hash(&AuditHashFields {
        prev_hash: &prev_hash,
        seq,
        ts_ms,
        trace_id: input.trace_id,
        tenant_id: input.tenant_id,
        workspace_id: input.workspace_id,
        caller_id: input.caller_id,
        subject_id: input.subject_id,
        auth_method: input.auth_method,
        action: input.action,
        resource_kind: input.resource_kind,
        resource_id: input.resource_id,
        decision: input.decision,
        payload_sha256: &payload_sha256,
    });
    db.prepare_cached(
        "INSERT INTO audit_ledger(
            tenant_id, seq, ts_ms, trace_id, workspace_id, caller_id, subject_id,
            auth_method, action, resource_kind, resource_id, decision, payload_sha256,
            detail_json, prev_hash, entry_hash
         ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
    )?
    .execute(params![
        input.tenant_id,
        seq,
        ts_ms,
        input.trace_id,
        input.workspace_id,
        input.caller_id,
        input.subject_id,
        input.auth_method,
        input.action,
        input.resource_kind,
        input.resource_id,
        input.decision,
        payload_sha256,
        detail_json,
        prev_hash,
        entry_hash,
    ])?;
    Ok(AuditEvent {
        tenant_id: input.tenant_id.into(),
        seq,
        ts_ms,
        trace_id: input.trace_id.into(),
        workspace_id: input.workspace_id.into(),
        caller_id: input.caller_id.into(),
        subject_id: input.subject_id.into(),
        auth_method: input.auth_method.into(),
        action: input.action.into(),
        resource_kind: input.resource_kind.into(),
        resource_id: input.resource_id.into(),
        decision: input.decision.into(),
        payload_sha256,
        detail: input.detail,
        prev_hash,
        entry_hash,
    })
}

/// Cryptographically verifies the entire audit hash chain for `tenant_id`.
pub fn verify_audit_chain(store: &Store, tenant_id: &str) -> Result<AuditChainVerification> {
    store.read(|db| {
        let mut stmt = db.prepare_cached(
            "SELECT seq, ts_ms, trace_id, workspace_id, caller_id, subject_id, auth_method,
                    action, resource_kind, resource_id, decision, payload_sha256, detail_json,
                    prev_hash, entry_hash
             FROM audit_ledger WHERE tenant_id=? ORDER BY seq ASC",
        )?;
        let mut rows = stmt.query([tenant_id])?;
        let mut expected_seq = 1i64;
        let mut expected_prev = GENESIS_HASH.to_string();
        let mut total = 0usize;
        let mut head_seq = 0i64;
        let mut head_hash = GENESIS_HASH.to_string();
        while let Some(r) = rows.next()? {
            let seq: i64 = r.get(0)?;
            let ts_ms: i64 = r.get(1)?;
            let trace_id: String = r.get(2)?;
            let workspace_id: String = r.get(3)?;
            let caller_id: String = r.get(4)?;
            let subject_id: String = r.get(5)?;
            let auth_method: String = r.get(6)?;
            let action: String = r.get(7)?;
            let resource_kind: String = r.get(8)?;
            let resource_id: String = r.get(9)?;
            let decision: String = r.get(10)?;
            let payload_sha256: String = r.get(11)?;
            let detail_json: String = r.get(12)?;
            let prev_hash: String = r.get(13)?;
            let entry_hash: String = r.get(14)?;

            if seq != expected_seq {
                return Ok(AuditChainVerification {
                    tenant_id: tenant_id.into(),
                    valid: false,
                    total_events: total,
                    head_seq,
                    head_hash,
                    first_broken_seq: Some(expected_seq),
                    failure_reason: Some(format!("Sequence gap: expected {expected_seq}, found {seq}.")),
                });
            }
            if prev_hash != expected_prev {
                return Ok(AuditChainVerification {
                    tenant_id: tenant_id.into(),
                    valid: false,
                    total_events: total,
                    head_seq,
                    head_hash,
                    first_broken_seq: Some(seq),
                    failure_reason: Some(format!("Broken prev_hash link at seq {seq}.")),
                });
            }
            if sha256_hex(detail_json.as_bytes()) != payload_sha256 {
                return Ok(AuditChainVerification {
                    tenant_id: tenant_id.into(),
                    valid: false,
                    total_events: total,
                    head_seq,
                    head_hash,
                    first_broken_seq: Some(seq),
                    failure_reason: Some(format!("Detail payload digest mismatch at seq {seq}.")),
                });
            }
            let recomputed = compute_audit_hash(&AuditHashFields {
                prev_hash: &prev_hash,
                seq,
                ts_ms,
                trace_id: &trace_id,
                tenant_id,
                workspace_id: &workspace_id,
                caller_id: &caller_id,
                subject_id: &subject_id,
                auth_method: &auth_method,
                action: &action,
                resource_kind: &resource_kind,
                resource_id: &resource_id,
                decision: &decision,
                payload_sha256: &payload_sha256,
            });
            if recomputed != entry_hash {
                return Ok(AuditChainVerification {
                    tenant_id: tenant_id.into(),
                    valid: false,
                    total_events: total,
                    head_seq,
                    head_hash,
                    first_broken_seq: Some(seq),
                    failure_reason: Some(format!("Entry hash mismatch at seq {seq}.")),
                });
            }
            total += 1;
            head_seq = seq;
            head_hash = entry_hash.clone();
            expected_prev = entry_hash;
            expected_seq += 1;
        }
        Ok(AuditChainVerification {
            tenant_id: tenant_id.into(),
            valid: true,
            total_events: total,
            head_seq,
            head_hash,
            first_broken_seq: None,
            failure_reason: None,
        })
    })
}

/// Lists audit events for a tenant (newest first) with optional workspace/action/decision filters.
pub fn query_audit_events(store: &Store, query: &AuditQuery) -> Result<Vec<AuditEvent>> {
    let tenant_id = query.tenant_id.as_deref().unwrap_or(LOCAL_TENANT_ID);
    let limit = query.limit.unwrap_or(100).clamp(1, 1000) as i64;
    store.read(|db| {
        let mut stmt = db.prepare_cached(
            "SELECT tenant_id, seq, ts_ms, trace_id, workspace_id, caller_id, subject_id,
                    auth_method, action, resource_kind, resource_id, decision, payload_sha256,
                    detail_json, prev_hash, entry_hash
             FROM audit_ledger
             WHERE tenant_id = ?1
               AND (?2 = '' OR workspace_id = ?2)
               AND (?3 = '' OR action = ?3)
               AND (?4 = '' OR decision = ?4)
             ORDER BY seq DESC
             LIMIT ?5",
        )?;
        let ws = query.workspace_id.as_deref().unwrap_or("");
        let act = query.action.as_deref().unwrap_or("");
        let dec = query.decision.as_deref().unwrap_or("");
        let rows = stmt
            .query_map(params![tenant_id, ws, act, dec, limit], |r| {
                let detail_raw: String = r.get(13)?;
                Ok(AuditEvent {
                    tenant_id: r.get(0)?,
                    seq: r.get(1)?,
                    ts_ms: r.get(2)?,
                    trace_id: r.get(3)?,
                    workspace_id: r.get(4)?,
                    caller_id: r.get(5)?,
                    subject_id: r.get(6)?,
                    auth_method: r.get(7)?,
                    action: r.get(8)?,
                    resource_kind: r.get(9)?,
                    resource_id: r.get(10)?,
                    decision: r.get(11)?,
                    payload_sha256: r.get(12)?,
                    detail: serde_json::from_str(&detail_raw).unwrap_or(Value::Null),
                    prev_hash: r.get(14)?,
                    entry_hash: r.get(15)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

/// Formats a tenant's audit ledger as NDJSON (JSON Lines) for regulator / SIEM ingestion.
pub fn export_audit_jsonl(store: &Store, tenant_id: &str) -> Result<String> {
    let events = query_audit_events(
        store,
        &AuditQuery {
            tenant_id: Some(tenant_id.into()),
            limit: Some(1000),
            ..Default::default()
        },
    )?;
    let mut lines = Vec::with_capacity(events.len());
    for ev in events.into_iter().rev() {
        lines.push(serde_json::to_string(&ev)?);
    }
    Ok(lines.join("\n"))
}

/// Formats a tenant's audit ledger as RFC-4180 CSV for FINRA/SOC2/DORA evidence exports.
pub fn export_audit_csv(store: &Store, tenant_id: &str) -> Result<String> {
    let events = query_audit_events(
        store,
        &AuditQuery {
            tenant_id: Some(tenant_id.into()),
            limit: Some(1000),
            ..Default::default()
        },
    )?;
    let esc = |s: &str| {
        // OWASP CSV Formula Injection defense: neutralize spreadsheet formula prefixes.
        let safe = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
            format!("'{s}")
        } else {
            s.to_string()
        };
        if safe.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", safe.replace('"', "\"\""))
        } else {
            safe
        }
    };
    let mut out = String::from(
        "seq,ts_ms,tenant_id,workspace_id,trace_id,caller_id,subject_id,auth_method,action,resource_kind,resource_id,decision,payload_sha256,prev_hash,entry_hash\n",
    );
    for ev in events.into_iter().rev() {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            ev.seq,
            ev.ts_ms,
            esc(&ev.tenant_id),
            esc(&ev.workspace_id),
            esc(&ev.trace_id),
            esc(&ev.caller_id),
            esc(&ev.subject_id),
            esc(&ev.auth_method),
            esc(&ev.action),
            esc(&ev.resource_kind),
            esc(&ev.resource_id),
            esc(&ev.decision),
            esc(&ev.payload_sha256),
            esc(&ev.prev_hash),
            esc(&ev.entry_hash),
        ));
    }
    Ok(out)
}

fn read_tenant(db: &Connection, tenant_id: &str) -> Result<Option<TenantRecord>> {
    db.prepare_cached(
        "SELECT id, slug, name, isolation_mode, status, data_residency, config_json, key_version, created, updated
         FROM tenants WHERE id=?",
    )?
    .query_row([tenant_id], |r| {
        let iso_raw: String = r.get(3)?;
        let status_raw: String = r.get(4)?;
        let cfg_raw: String = r.get(6)?;
        Ok(TenantRecord {
            id: r.get(0)?,
            slug: r.get(1)?,
            name: r.get(2)?,
            isolation_mode: IsolationModel::parse(&iso_raw).unwrap_or(IsolationModel::Silo),
            status: TenantStatus::parse(&status_raw).unwrap_or(TenantStatus::Active),
            data_residency: r.get(5)?,
            config: serde_json::from_str(&cfg_raw).unwrap_or_default(),
            key_version: r.get::<_, i64>(7)? as u32,
            created: r.get(8)?,
            updated: r.get(9)?,
        })
    })
    .optional()
    .map_err(Into::into)
}

fn read_quotas(db: &Connection, tenant_id: &str) -> Result<TenantQuotaPolicy> {
    let row = db
        .prepare_cached(
            "SELECT max_workspaces, max_concurrent_jobs, max_requests_per_sec, max_burst_requests, max_storage_bytes, max_tokens_per_day
             FROM tenant_quotas WHERE tenant_id=?",
        )?
        .query_row([tenant_id], |r| {
            Ok(TenantQuotaPolicy {
                max_workspaces: r.get::<_, i64>(0)? as u32,
                max_concurrent_jobs: r.get::<_, i64>(1)? as u32,
                max_requests_per_sec: r.get::<_, i64>(2)? as u32,
                max_burst_requests: r.get::<_, i64>(3)? as u32,
                max_storage_bytes: r.get::<_, i64>(4)? as u64,
                max_tokens_per_day: r.get::<_, i64>(5)? as u64,
            })
        })
        .optional()?;
    Ok(row.unwrap_or_default())
}

/// Trusted server-side `TenantContext` resolver (PlanningRoom Checklist #4/#5/#7).
/// NEVER trusts a client-supplied role; looks up actual active membership in `tenant_memberships`.
pub fn resolve_tenant_context(
    store: &Store,
    tenant_id: &str,
    actor: &str,
    deployment_mode: DeploymentMode,
    trace_id: &str,
) -> Result<TenantContext> {
    let tid = TenantId::parse(tenant_id).map_err(|e| Error::new(400, e))?;
    let actor_addr = ActorAddress::parse(actor).map_err(|e| Error::new(400, e))?;

    store.read(|db| {
        let Some(tenant) = read_tenant(db, tid.as_str())? else {
            return Err(Error::new(404, "This tenant does not exist."));
        };
        require(
            tenant.status.allows_data_access(),
            403,
            &format!("Tenant '{}' is currently {} and cannot serve requests.", tenant.slug, tenant.status.as_str()),
        )?;

        let membership: Option<(String, String)> = db
            .prepare_cached("SELECT role, status FROM tenant_memberships WHERE tenant_id=? AND address=?")?
            .query_row(params![tid.as_str(), actor_addr.as_str()], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;

        let role = match membership {
            Some((role_str, status)) => {
                require(status == "active", 403, "Your membership in this tenant is inactive.")?;
                TenantRole::parse(&role_str).map_err(|e| Error::new(500, e))?
            }
            None if tid.is_local() && deployment_mode == DeploymentMode::LocalDesktop => TenantRole::Owner,
            None => return Err(Error::new(403, "You do not belong to this tenant.")),
        };

        Ok(TenantContext::verified(
            tid,
            actor_addr,
            role,
            tenant.isolation_mode,
            deployment_mode,
            trace_id,
        ))
    })
}

/// Idempotent multi-step tenant onboarding workflow (PlanningRoom Checklist #17).
/// Re-submitting with the same `onboarding_key` safely returns the existing tenant without duplicating.
pub fn onboard_tenant(store: &Store, input: OnboardTenantInput, trace_id: &str) -> Result<OnboardTenantResult> {
    let slug = TenantId::parse(&input.slug).map_err(|e| Error::new(422, e))?;
    let tid = match input.id {
        Some(raw) => TenantId::parse(&raw).map_err(|e| Error::new(422, e))?,
        None => TenantId::parse(&format!("tnt_{}", slug.as_str())).map_err(|e| Error::new(422, e))?,
    };
    let owner = ActorAddress::parse(&input.owner_address).map_err(|e| Error::new(422, e))?;
    let name = input.name.trim().to_string();
    valid(!name.is_empty() && name.len() <= 120, "Tenant name must be 1..=120 characters.")?;
    let owner_name = input
        .owner_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Tenant Owner")
        .to_string();
    let isolation = input.isolation_mode.unwrap_or(IsolationModel::Bridged);
    let mut cfg = input.config.unwrap_or_default();
    if let Some(res) = input.data_residency.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        cfg.data_residency = res.to_string();
    }
    let quotas = input.quotas.unwrap_or_default();
    let onboarding_key = input.onboarding_key.unwrap_or_default().trim().to_string();
    let ws_name = input
        .initial_workspace_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Default Workspace")
        .to_string();

    store.write(|db| {
        if !onboarding_key.is_empty()
            && let Some(existing_id) = db
                .prepare_cached("SELECT id FROM tenants WHERE onboarding_key=?")?
                .query_row([&onboarding_key], |r| r.get::<_, String>(0))
                .optional()?
            && let Some(tenant) = read_tenant(db, &existing_id)?
        {
            let ws_id: String = db
                .prepare_cached("SELECT id FROM workspaces WHERE tenant_id=? ORDER BY created ASC LIMIT 1")?
                .query_row([&existing_id], |r| r.get(0))
                .optional()?
                .unwrap_or_default();
            return Ok(OnboardTenantResult {
                tenant,
                initial_workspace_id: ws_id,
                idempotent_replay: true,
            });
        }

        require(
            !exists(db, "SELECT 1 FROM tenants WHERE id=? OR slug=?", params![tid.as_str(), slug.as_str()])?,
            409,
            "A tenant with that ID or slug already exists.",
        )?;

        let ts = now();
        let cfg_json = serde_json::to_string(&cfg)?;
        db.execute(
            "INSERT INTO tenants(id, slug, name, isolation_mode, status, data_residency, config_json, key_version, onboarding_key, created, updated)
             VALUES(?,?,?,?,'active',?,?,1,?,?,?)",
            params![
                tid.as_str(),
                slug.as_str(),
                name,
                isolation.as_str(),
                cfg.data_residency,
                cfg_json,
                onboarding_key,
                ts,
                ts
            ],
        )?;
        db.execute(
            "INSERT INTO tenant_quotas(tenant_id, max_workspaces, max_concurrent_jobs, max_requests_per_sec, max_burst_requests, max_storage_bytes, max_tokens_per_day, updated)
             VALUES(?,?,?,?,?,?,?,?)",
            params![
                tid.as_str(),
                quotas.max_workspaces as i64,
                quotas.max_concurrent_jobs as i64,
                quotas.max_requests_per_sec as i64,
                quotas.max_burst_requests as i64,
                quotas.max_storage_bytes as i64,
                quotas.max_tokens_per_day as i64,
                ts
            ],
        )?;
        db.execute(
            "INSERT INTO tenant_memberships(tenant_id, address, role, status, created, updated)
             VALUES(?,?,'owner','active',?,?)",
            params![tid.as_str(), owner.as_str(), ts, ts],
        )?;

        // Ensure account row + initial workspace scoped to this tenant.
        db.execute(
            "INSERT OR IGNORE INTO accounts(address, name, prefs, instance) VALUES(?, ?, '{}', ?)",
            params![owner.as_str(), owner_name, uid()],
        )?;
        let ws_id = uid();
        db.execute(
            "INSERT INTO workspaces(id, name, created, revision, options, tenant_id) VALUES(?, ?, ?, 1, '{}', ?)",
            params![ws_id, ws_name, ts, tid.as_str()],
        )?;
        db.execute(
            "INSERT INTO members(workspace, address, role, prefs) VALUES(?, ?, 'owner', '{}')",
            params![ws_id, owner.as_str()],
        )?;

        record_audit_event(
            db,
            AuditEventInput {
                tenant_id: tid.as_str(),
                trace_id,
                workspace_id: &ws_id,
                caller_id: owner.as_str(),
                subject_id: owner.as_str(),
                auth_method: "enterprise_onboarding",
                action: "tenant.onboard",
                resource_kind: "tenant",
                resource_id: tid.as_str(),
                decision: "ALLOW",
                detail: json!({
                    "slug": slug.as_str(),
                    "isolationMode": isolation.as_str(),
                    "dataResidency": cfg.data_residency,
                    "initialWorkspaceId": ws_id,
                }),
            },
        )?;

        let tenant = read_tenant(db, tid.as_str())?.ok_or_else(|| Error::new(500, "Tenant disappeared after insert."))?;
        Ok(OnboardTenantResult {
            tenant,
            initial_workspace_id: ws_id,
            idempotent_replay: false,
        })
    })
}

/// Lists all tenants visible to `actor` (their active tenant memberships, plus `tnt_local` in desktop mode).
pub fn list_tenants_for_actor(store: &Store, actor: &str, mode: DeploymentMode) -> Result<Vec<TenantRecord>> {
    let addr = actor.trim().to_ascii_lowercase();
    store.read(|db| {
        let mut stmt = db.prepare_cached(
            "SELECT DISTINCT t.id, t.slug, t.name, t.isolation_mode, t.status, t.data_residency, t.config_json, t.key_version, t.created, t.updated
             FROM tenants t
             LEFT JOIN tenant_memberships m ON m.tenant_id = t.id AND m.address = ?1 AND m.status = 'active'
             WHERE m.address IS NOT NULL OR (?2 = 1 AND t.id = 'tnt_local')
             ORDER BY t.created ASC, t.id ASC",
        )?;
        let include_local = i64::from(mode == DeploymentMode::LocalDesktop);
        let rows = stmt
            .query_map(params![addr, include_local], |r| {
                let iso: String = r.get(3)?;
                let st: String = r.get(4)?;
                let cfg: String = r.get(6)?;
                Ok(TenantRecord {
                    id: r.get(0)?,
                    slug: r.get(1)?,
                    name: r.get(2)?,
                    isolation_mode: IsolationModel::parse(&iso).unwrap_or(IsolationModel::Silo),
                    status: TenantStatus::parse(&st).unwrap_or(TenantStatus::Active),
                    data_residency: r.get(5)?,
                    config: serde_json::from_str(&cfg).unwrap_or_default(),
                    key_version: r.get::<_, i64>(7)? as u32,
                    created: r.get(8)?,
                    updated: r.get(9)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

pub fn get_tenant(store: &Store, tenant_id: &str) -> Result<TenantRecord> {
    store.read(|db| read_tenant(db, tenant_id))?.ok_or_else(|| Error::new(404, "Tenant not found."))
}

pub fn get_quotas(store: &Store, tenant_id: &str) -> Result<TenantQuotaPolicy> {
    store.read(|db| read_quotas(db, tenant_id))
}

/// Adds or updates a user's per-tenant membership and role (M:N User↔Tenant model).
pub fn set_tenant_member(
    store: &Store,
    ctx: &TenantContext,
    address: &str,
    role: TenantRole,
) -> Result<TenantMemberRecord> {
    allow(ctx.role().can_manage_tenant())?;
    let target = ActorAddress::parse(address).map_err(|e| Error::new(422, e))?;
    let ts = now();
    store.write(|db| {
        db.execute(
            "INSERT INTO tenant_memberships(tenant_id, address, role, status, created, updated)
             VALUES(?,?,?,'active',?,?)
             ON CONFLICT(tenant_id, address) DO UPDATE SET role=excluded.role, status='active', updated=excluded.updated",
            params![ctx.tenant_id().as_str(), target.as_str(), role.as_str(), ts, ts],
        )?;
        record_audit_event(
            db,
            AuditEventInput {
                tenant_id: ctx.tenant_id().as_str(),
                trace_id: ctx.trace_id(),
                workspace_id: "",
                caller_id: ctx.caller().as_str(),
                subject_id: target.as_str(),
                auth_method: "tenant_admin",
                action: "tenant.member.set",
                resource_kind: "tenant_membership",
                resource_id: target.as_str(),
                decision: "ALLOW",
                detail: json!({ "role": role.as_str() }),
            },
        )?;
        Ok(TenantMemberRecord {
            tenant_id: ctx.tenant_id().as_str().into(),
            address: target.as_str().into(),
            role,
            status: "active".into(),
            created: ts,
            updated: ts,
        })
    })
}

pub fn list_tenant_members(store: &Store, ctx: &TenantContext) -> Result<Vec<TenantMemberRecord>> {
    allow(ctx.role().can_read_audit())?;
    store.read(|db| {
        let mut stmt = db.prepare_cached(
            "SELECT tenant_id, address, role, status, created, updated
             FROM tenant_memberships WHERE tenant_id=? ORDER BY created ASC, address ASC",
        )?;
        let rows = stmt
            .query_map([ctx.tenant_id().as_str()], |r| {
                let role_raw: String = r.get(2)?;
                Ok(TenantMemberRecord {
                    tenant_id: r.get(0)?,
                    address: r.get(1)?,
                    role: TenantRole::parse(&role_raw).unwrap_or(TenantRole::Member),
                    status: r.get(3)?,
                    created: r.get(4)?,
                    updated: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

pub fn update_tenant_config(store: &Store, ctx: &TenantContext, config: TenantConfig) -> Result<TenantRecord> {
    allow(ctx.role().can_manage_tenant())?;
    let ts = now();
    let cfg_json = serde_json::to_string(&config)?;
    let updated = store.write(|db| {
        db.execute(
            "UPDATE tenants SET data_residency=?, config_json=?, updated=? WHERE id=?",
            params![config.data_residency, cfg_json, ts, ctx.tenant_id().as_str()],
        )?;
        record_audit_event(
            db,
            AuditEventInput {
                tenant_id: ctx.tenant_id().as_str(),
                trace_id: ctx.trace_id(),
                workspace_id: "",
                caller_id: ctx.caller().as_str(),
                subject_id: ctx.subject().as_str(),
                auth_method: "tenant_admin",
                action: "tenant.config.update",
                resource_kind: "tenant",
                resource_id: ctx.tenant_id().as_str(),
                decision: "ALLOW",
                detail: json!({
                    "airGapped": config.air_gapped,
                    "dataResidency": config.data_residency,
                    "retentionDays": config.retention_days,
                    "enforceFinancialDlp": config.enforce_financial_dlp,
                }),
            },
        )?;
        read_tenant(db, ctx.tenant_id().as_str())?.ok_or_else(|| Error::new(404, "Tenant not found."))
    })?;
    let live_policy = guard::net::egress_policy_for(ctx.deployment_mode(), updated.config.air_gapped);
    guard::net::set_tenant_egress_policy(ctx.tenant_id().as_str(), live_policy.clone());
    if ctx.tenant_id().is_local() || ctx.deployment_mode() == DeploymentMode::OnPremSilo {
        guard::net::set_default_egress_policy(live_policy);
    }
    Ok(updated)
}

pub fn update_tenant_quotas(
    store: &Store,
    ctx: &TenantContext,
    quotas: TenantQuotaPolicy,
) -> Result<TenantQuotaPolicy> {
    allow(ctx.role().can_manage_tenant())?;
    valid(quotas.max_workspaces >= 1 && quotas.max_concurrent_jobs >= 1 && quotas.max_requests_per_sec >= 1, "Quotas must be positive.")?;
    let ts = now();
    store.write(|db| {
        db.execute(
            "INSERT INTO tenant_quotas(tenant_id, max_workspaces, max_concurrent_jobs, max_requests_per_sec, max_burst_requests, max_storage_bytes, max_tokens_per_day, updated)
             VALUES(?,?,?,?,?,?,?,?)
             ON CONFLICT(tenant_id) DO UPDATE SET
               max_workspaces=excluded.max_workspaces,
               max_concurrent_jobs=excluded.max_concurrent_jobs,
               max_requests_per_sec=excluded.max_requests_per_sec,
               max_burst_requests=excluded.max_burst_requests,
               max_storage_bytes=excluded.max_storage_bytes,
               max_tokens_per_day=excluded.max_tokens_per_day,
               updated=excluded.updated",
            params![
                ctx.tenant_id().as_str(),
                quotas.max_workspaces as i64,
                quotas.max_concurrent_jobs as i64,
                quotas.max_requests_per_sec as i64,
                quotas.max_burst_requests as i64,
                quotas.max_storage_bytes as i64,
                quotas.max_tokens_per_day as i64,
                ts
            ],
        )?;
        record_audit_event(
            db,
            AuditEventInput {
                tenant_id: ctx.tenant_id().as_str(),
                trace_id: ctx.trace_id(),
                workspace_id: "",
                caller_id: ctx.caller().as_str(),
                subject_id: ctx.subject().as_str(),
                auth_method: "tenant_admin",
                action: "tenant.quotas.update",
                resource_kind: "tenant_quotas",
                resource_id: ctx.tenant_id().as_str(),
                decision: "ALLOW",
                detail: serde_json::to_value(&quotas)?,
            },
        )?;
        Ok(quotas)
    })
}

/// Creates a workspace strictly underneath `ctx.tenant_id()`, enforcing `max_workspaces` quota.
pub fn create_tenant_workspace(store: &Store, ctx: &TenantContext, name: &str) -> Result<String> {
    allow(ctx.role().can_manage_tenant())?;
    let clean = name.trim();
    valid(!clean.is_empty() && clean.len() <= 120, "Workspace name is required.")?;
    store.write(|db| {
        let quotas = read_quotas(db, ctx.tenant_id().as_str())?;
        let count: i64 = db.query_row(
            "SELECT COUNT(*) FROM workspaces WHERE tenant_id=?",
            [ctx.tenant_id().as_str()],
            |r| r.get(0),
        )?;
        require(
            count < quotas.max_workspaces as i64,
            429,
            "Tenant workspace quota reached. Increase tenant quotas or archive unused workspaces.",
        )?;
        let ws_id = workspaces::create_workspace_for_tenant(
            db,
            &store.config,
            ctx.caller().as_str(),
            ctx.tenant_id().as_str(),
            clean,
        )?;
        record_audit_event(
            db,
            AuditEventInput {
                tenant_id: ctx.tenant_id().as_str(),
                trace_id: ctx.trace_id(),
                workspace_id: &ws_id,
                caller_id: ctx.caller().as_str(),
                subject_id: ctx.caller().as_str(),
                auth_method: "tenant_admin",
                action: "workspace.create",
                resource_kind: "workspace",
                resource_id: &ws_id,
                decision: "ALLOW",
                detail: json!({ "name": clean }),
            },
        )?;
        Ok(ws_id)
    })
}

/// Checks whether `workspace_id` belongs to `tenant_id`. Returns 404 (not 403) to avoid existence oracle.
pub fn assert_workspace_in_tenant(db: &Connection, tenant_id: &str, workspace_id: &str) -> Result<()> {
    let ok = exists(
        db,
        "SELECT 1 FROM workspaces WHERE id=? AND tenant_id=?",
        params![workspace_id, tenant_id],
    )?;
    require(ok, 404, "This workspace isn’t available.")
}

/// Places an immutable compliance Legal Hold blocking workspace deletion & tenant offboarding.
pub fn place_legal_hold(
    store: &Store,
    ctx: &TenantContext,
    workspace_id: Option<&str>,
    reason: &str,
) -> Result<LegalHoldRecord> {
    allow(ctx.role().can_manage_legal_holds())?;
    let reason = reason.trim();
    valid(!reason.is_empty() && reason.len() <= 500, "Legal hold reason is required.")?;
    let ws = workspace_id.unwrap_or("").trim().to_string();
    let ts = now();
    let id = format!("hold_{}", uid());
    store.write(|db| {
        if !ws.is_empty() {
            assert_workspace_in_tenant(db, ctx.tenant_id().as_str(), &ws)?;
        }
        db.execute(
            "INSERT INTO legal_holds(id, tenant_id, workspace_id, reason, placed_by, placed_at, released_at, released_by)
             VALUES(?,?,?,?,?,?,0,'')",
            params![id, ctx.tenant_id().as_str(), ws, reason, ctx.caller().as_str(), ts],
        )?;
        db.execute(
            "UPDATE tenants SET status='legal_hold', updated=? WHERE id=? AND status='active'",
            params![ts, ctx.tenant_id().as_str()],
        )?;
        record_audit_event(
            db,
            AuditEventInput {
                tenant_id: ctx.tenant_id().as_str(),
                trace_id: ctx.trace_id(),
                workspace_id: &ws,
                caller_id: ctx.caller().as_str(),
                subject_id: ctx.caller().as_str(),
                auth_method: "compliance_officer",
                action: "legal_hold.place",
                resource_kind: "legal_hold",
                resource_id: &id,
                decision: "ALLOW",
                detail: json!({ "reason": reason, "workspaceId": ws }),
            },
        )?;
        Ok(LegalHoldRecord {
            id,
            tenant_id: ctx.tenant_id().as_str().into(),
            workspace_id: ws,
            reason: reason.into(),
            placed_by: ctx.caller().as_str().into(),
            placed_at: ts,
            released_at: 0,
            released_by: String::new(),
        })
    })
}

pub fn release_legal_hold(store: &Store, ctx: &TenantContext, hold_id: &str) -> Result<LegalHoldRecord> {
    allow(ctx.role().can_manage_legal_holds())?;
    let ts = now();
    store.write(|db| {
        let updated = db.execute(
            "UPDATE legal_holds SET released_at=?, released_by=? WHERE id=? AND tenant_id=? AND released_at=0",
            params![ts, ctx.caller().as_str(), hold_id, ctx.tenant_id().as_str()],
        )?;
        require(updated == 1, 404, "Active legal hold not found for this tenant.")?;
        let still_held = exists(
            db,
            "SELECT 1 FROM legal_holds WHERE tenant_id=? AND released_at=0",
            [ctx.tenant_id().as_str()],
        )?;
        if !still_held {
            db.execute(
                "UPDATE tenants SET status='active', updated=? WHERE id=? AND status='legal_hold'",
                params![ts, ctx.tenant_id().as_str()],
            )?;
        }
        record_audit_event(
            db,
            AuditEventInput {
                tenant_id: ctx.tenant_id().as_str(),
                trace_id: ctx.trace_id(),
                workspace_id: "",
                caller_id: ctx.caller().as_str(),
                subject_id: ctx.caller().as_str(),
                auth_method: "compliance_officer",
                action: "legal_hold.release",
                resource_kind: "legal_hold",
                resource_id: hold_id,
                decision: "ALLOW",
                detail: json!({ "holdId": hold_id }),
            },
        )?;
        db.query_row(
            "SELECT id, tenant_id, workspace_id, reason, placed_by, placed_at, released_at, released_by
             FROM legal_holds WHERE id=?",
            [hold_id],
            |r| {
                Ok(LegalHoldRecord {
                    id: r.get(0)?,
                    tenant_id: r.get(1)?,
                    workspace_id: r.get(2)?,
                    reason: r.get(3)?,
                    placed_by: r.get(4)?,
                    placed_at: r.get(5)?,
                    released_at: r.get(6)?,
                    released_by: r.get(7)?,
                })
            },
        )
        .map_err(Into::into)
    })
}

pub fn list_legal_holds(store: &Store, ctx: &TenantContext) -> Result<Vec<LegalHoldRecord>> {
    allow(ctx.role().can_read_audit())?;
    store.read(|db| {
        let mut stmt = db.prepare_cached(
            "SELECT id, tenant_id, workspace_id, reason, placed_by, placed_at, released_at, released_by
             FROM legal_holds WHERE tenant_id=? ORDER BY placed_at DESC",
        )?;
        let rows = stmt
            .query_map([ctx.tenant_id().as_str()], |r| {
                Ok(LegalHoldRecord {
                    id: r.get(0)?,
                    tenant_id: r.get(1)?,
                    workspace_id: r.get(2)?,
                    reason: r.get(3)?,
                    placed_by: r.get(4)?,
                    placed_at: r.get(5)?,
                    released_at: r.get(6)?,
                    released_by: r.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

/// Suspends a tenant immediately (revoking data access while preserving data for retention/audit).
pub fn suspend_tenant(store: &Store, ctx: &TenantContext, reason: &str) -> Result<TenantRecord> {
    allow(ctx.role().can_manage_tenant())?;
    require(!ctx.tenant_id().is_local(), 422, "Cannot suspend the built-in local desktop tenant.")?;
    let ts = now();
    store.write(|db| {
        db.execute(
            "UPDATE tenants SET status='suspended', updated=? WHERE id=?",
            params![ts, ctx.tenant_id().as_str()],
        )?;
        record_audit_event(
            db,
            AuditEventInput {
                tenant_id: ctx.tenant_id().as_str(),
                trace_id: ctx.trace_id(),
                workspace_id: "",
                caller_id: ctx.caller().as_str(),
                subject_id: ctx.caller().as_str(),
                auth_method: "tenant_admin",
                action: "tenant.suspend",
                resource_kind: "tenant",
                resource_id: ctx.tenant_id().as_str(),
                decision: "ALLOW",
                detail: json!({ "reason": reason }),
            },
        )?;
        read_tenant(db, ctx.tenant_id().as_str())?.ok_or_else(|| Error::new(404, "Tenant not found."))
    })
}

/// Complete tenant offboarding workflow (PlanningRoom Checklist #17):
/// 1) Refuses if any active Legal Hold exists.
/// 2) Disables memberships & pending invitations, stops schedules/imports/websites/sources,
///    deletes workspaces (triggering `personal_exports` purge), increments `key_version`,
///    marks status `purged`, and records an immutable compliance receipt in `audit_ledger`.
pub fn offboard_tenant(store: &Store, ctx: &TenantContext, reason: &str) -> Result<TenantRecord> {
    allow(ctx.role().can_manage_tenant())?;
    require(!ctx.tenant_id().is_local(), 422, "Cannot offboard the built-in local desktop tenant.")?;
    let ts = now();
    store.write(|db| {
        let held = exists(
            db,
            "SELECT 1 FROM legal_holds WHERE tenant_id=? AND released_at=0",
            [ctx.tenant_id().as_str()],
        )?;
        if held {
            let _ = record_audit_event(
                db,
                AuditEventInput {
                    tenant_id: ctx.tenant_id().as_str(),
                    trace_id: ctx.trace_id(),
                    workspace_id: "",
                    caller_id: ctx.caller().as_str(),
                    subject_id: ctx.caller().as_str(),
                    auth_method: "tenant_admin",
                    action: "tenant.offboard",
                    resource_kind: "tenant",
                    resource_id: ctx.tenant_id().as_str(),
                    decision: "DENY",
                    detail: json!({ "reason": "active_legal_hold" }),
                },
            );
            return Err(Error::new(
                409,
                "Tenant cannot be offboarded while an active compliance Legal Hold is in place.",
            ));
        }

        // Disable active memberships, revoke all scoped API tokens, crypto-shred DEKs, and purge workspaces.
        db.execute(
            "UPDATE tenant_memberships SET status='revoked', updated=? WHERE tenant_id=?",
            params![ts, ctx.tenant_id().as_str()],
        )?;
        let tokens_revoked = db.execute(
            "UPDATE principal_tokens SET revoked_at=? WHERE tenant_id=? AND revoked_at=0",
            params![ts, ctx.tenant_id().as_str()],
        )?;
        let deks_shredded = crate::dek::shred_tenant_deks(db, ctx.tenant_id().as_str())?;
        let ws_deleted = db.execute("DELETE FROM workspaces WHERE tenant_id=?", [ctx.tenant_id().as_str()])?;
        db.execute(
            "UPDATE tenants SET status='purged', key_version=key_version+1, updated=? WHERE id=?",
            params![ts, ctx.tenant_id().as_str()],
        )?;

        record_audit_event(
            db,
            AuditEventInput {
                tenant_id: ctx.tenant_id().as_str(),
                trace_id: ctx.trace_id(),
                workspace_id: "",
                caller_id: ctx.caller().as_str(),
                subject_id: ctx.caller().as_str(),
                auth_method: "tenant_admin",
                action: "tenant.offboard",
                resource_kind: "tenant",
                resource_id: ctx.tenant_id().as_str(),
                decision: "ALLOW",
                detail: json!({
                    "reason": reason,
                    "workspacesPurged": ws_deleted,
                    "tokensRevoked": tokens_revoked,
                    "deksShredded": deks_shredded,
                }),
            },
        )?;
        read_tenant(db, ctx.tenant_id().as_str())?.ok_or_else(|| Error::new(404, "Tenant not found."))
    })
}

/// Idempotent per-tenant usage metering (PlanningRoom Checklist #14: retries never double-bill).
pub fn record_usage(
    store: &Store,
    tenant_id: &str,
    idempotency_key: &str,
    metric: &str,
    units: i64,
    metadata: Value,
) -> Result<bool> {
    let tid = TenantId::parse(tenant_id).map_err(|e| Error::new(422, e))?;
    valid(!idempotency_key.trim().is_empty() && !metric.trim().is_empty() && units >= 0, "Invalid usage event.")?;
    let meta = serde_json::to_string(&metadata)?;
    let ts = now();
    store.write_silent(|db| {
        let inserted = db.execute(
            "INSERT OR IGNORE INTO tenant_usage_ledger(tenant_id, idempotency_key, metric, units, metadata_json, recorded_at)
             VALUES(?,?,?,?,?,?)",
            params![tid.as_str(), idempotency_key.trim(), metric.trim(), units, meta, ts],
        )?;
        Ok(inserted == 1)
    })
}

pub fn usage_summary(store: &Store, tenant_id: &str) -> Result<UsageSummary> {
    store.read(|db| {
        let mut stmt = db.prepare_cached(
            "SELECT metric, SUM(units), COUNT(*) FROM tenant_usage_ledger WHERE tenant_id=? GROUP BY metric",
        )?;
        let mut totals = BTreeMap::new();
        let mut count = 0usize;
        let rows = stmt.query_map([tenant_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })?;
        for row in rows {
            let (metric, sum, n) = row?;
            totals.insert(metric, sum);
            count += n as usize;
        }
        Ok(UsageSummary {
            tenant_id: tenant_id.into(),
            totals_by_metric: totals,
            event_count: count,
        })
    })
}

fn snapshot_checksum(
    tenant: &TenantRecord,
    quotas: &TenantQuotaPolicy,
    memberships: &[TenantMemberRecord],
    workspaces: &[SnapshotWorkspace],
) -> Result<String> {
    let payload = serde_json::to_vec(&json!({
        "tenant": tenant,
        "quotas": quotas,
        "memberships": memberships,
        "workspaces": workspaces,
    }))?;
    Ok(sha256_hex(&payload))
}

/// Exports a single tenant's complete relational graph into a checksummed snapshot
/// without reading or locking any other tenant's data (PlanningRoom Checklist #16).
pub fn export_tenant_snapshot(store: &Store, ctx: &TenantContext) -> Result<TenantSnapshot> {
    export_tenant_snapshot_with_data_store(store, store, ctx)
}

/// Bridged-aware snapshot exporter: reads tenant metadata & WORM audit head from `control_store`
/// and reads workspace relational rows from `data_store` (`tenants/<tid>.sqlite` when `Bridged`).
pub fn export_tenant_snapshot_with_data_store(
    control_store: &Store,
    data_store: &Store,
    ctx: &TenantContext,
) -> Result<TenantSnapshot> {
    allow(ctx.role().can_manage_tenant() || ctx.role() == TenantRole::ComplianceAuditor)?;
    let tid = ctx.tenant_id().as_str();
    let exported_at = now();
    let (tenant, quotas, memberships, audit_head_seq, audit_head_hash) = control_store.read(|db| {
        let tenant = read_tenant(db, tid)?.ok_or_else(|| Error::new(404, "Tenant not found."))?;
        let quotas = read_quotas(db, tid)?;
        let mut m_stmt = db.prepare_cached(
            "SELECT tenant_id, address, role, status, created, updated FROM tenant_memberships WHERE tenant_id=? ORDER BY address",
        )?;
        let memberships: Vec<TenantMemberRecord> = m_stmt
            .query_map([tid], |r| {
                let role_raw: String = r.get(2)?;
                Ok(TenantMemberRecord {
                    tenant_id: r.get(0)?,
                    address: r.get(1)?,
                    role: TenantRole::parse(&role_raw).unwrap_or(TenantRole::Member),
                    status: r.get(3)?,
                    created: r.get(4)?,
                    updated: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let (audit_head_seq, audit_head_hash): (i64, String) = db
            .prepare_cached("SELECT seq, entry_hash FROM audit_ledger WHERE tenant_id=? ORDER BY seq DESC LIMIT 1")?
            .query_row([tid], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .unwrap_or_else(|| (0, GENESIS_HASH.to_string()));
        Ok((tenant, quotas, memberships, audit_head_seq, audit_head_hash))
    })?;

    let workspaces = data_store.read(|db| {
        let mut ws_stmt = db.prepare_cached(
            "SELECT id, name, revision, options, created FROM workspaces WHERE tenant_id=? ORDER BY created, id",
        )?;
        let raw_ws: Vec<(String, String, i64, String, i64)> = ws_stmt
            .query_map([tid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut workspaces = Vec::with_capacity(raw_ws.len());
        for (id, name, revision, options, created) in raw_ws {
            let mut mem_stmt = db.prepare_cached(
                "SELECT m.address, a.name, m.role, m.manager, m.prefs
                 FROM members m JOIN accounts a ON a.address = m.address
                 WHERE m.workspace=? ORDER BY m.address",
            )?;
            let members: Vec<SnapshotMember> = mem_stmt
                .query_map([&id], |r| {
                    Ok(SnapshotMember {
                        address: r.get(0)?,
                        account_name: r.get(1)?,
                        role: r.get(2)?,
                        manager: r.get(3)?,
                        prefs: r.get(4)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;

            let mut ent_stmt = db.prepare_cached(
                "SELECT id, kind, owner, scope, data, created, updated, version
                 FROM entries WHERE workspace=? ORDER BY rowid",
            )?;
            let entries: Vec<SnapshotEntry> = ent_stmt
                .query_map([&id], |r| {
                    Ok(SnapshotEntry {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        owner: r.get(2)?,
                        scope: r.get(3)?,
                        data: r.get(4)?,
                        created: r.get(5)?,
                        updated: r.get(6)?,
                        version: r.get(7)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;

            workspaces.push(SnapshotWorkspace { id, name, revision, options, created, members, entries });
        }
        Ok(workspaces)
    })?;

    let checksum_sha256 = snapshot_checksum(&tenant, &quotas, &memberships, &workspaces)?;
    let snapshot = TenantSnapshot {
        format_version: 1,
        exported_at,
        tenant,
        quotas,
        memberships,
        workspaces,
        audit_head_seq,
        audit_head_hash,
        checksum_sha256,
    };
    record_audit_best_effort(
        control_store,
        AuditEventInput {
            tenant_id: tid,
            trace_id: ctx.trace_id(),
            workspace_id: "",
            caller_id: ctx.caller().as_str(),
            subject_id: ctx.caller().as_str(),
            auth_method: "tenant_admin",
            action: "tenant.snapshot.export",
            resource_kind: "tenant",
            resource_id: tid,
            decision: "ALLOW",
            detail: json!({
                "workspacesCount": snapshot.workspaces.len(),
                "checksumSha256": snapshot.checksum_sha256,
            }),
        },
    );
    Ok(snapshot)
}

/// Selectively restores ONE tenant's workspaces and entries from a verified `TenantSnapshot`
/// WITHOUT touching or overwriting ANY other tenant's data in a shared/pooled database!
pub fn restore_tenant_snapshot(store: &Store, ctx: &TenantContext, snapshot: &TenantSnapshot) -> Result<usize> {
    restore_tenant_snapshot_with_data_store(store, store, ctx, snapshot)
}

/// Bridged-aware selective tenant restore: restores workspaces & entries into `data_store`
/// while recording the immutable compliance receipt in `control_store`.
pub fn restore_tenant_snapshot_with_data_store(
    control_store: &Store,
    data_store: &Store,
    ctx: &TenantContext,
    snapshot: &TenantSnapshot,
) -> Result<usize> {
    allow(ctx.role().can_manage_tenant())?;
    require(
        snapshot.tenant.id == ctx.tenant_id().as_str(),
        403,
        "Snapshot tenant ID does not match the authorized target tenant.",
    )?;
    let expected = snapshot_checksum(&snapshot.tenant, &snapshot.quotas, &snapshot.memberships, &snapshot.workspaces)?;
    require(
        guard::ct_eq(expected.as_bytes(), snapshot.checksum_sha256.as_bytes()),
        422,
        "Snapshot integrity checksum mismatch.",
    )?;

    let tid = ctx.tenant_id().as_str();
    let ts = now();
    let restored_entries = data_store.write(|db| {
        // Refuse restore if any workspace ID in the snapshot belongs to ANOTHER tenant!
        for ws in &snapshot.workspaces {
            let owned_by_other = exists(
                db,
                "SELECT 1 FROM workspaces WHERE id=? AND tenant_id<>?",
                params![ws.id, tid],
            )?;
            require(!owned_by_other, 409, "Snapshot workspace ID conflicts with another tenant.")?;
        }

        // Replace ONLY this tenant's workspaces (never touches other tenants).
        db.execute("DELETE FROM workspaces WHERE tenant_id=?", [tid])?;
        let mut restored_entries = 0usize;
        for ws in &snapshot.workspaces {
            db.execute(
                "INSERT INTO workspaces(id, name, created, revision, options, tenant_id) VALUES(?,?,?,?,?,?)",
                params![ws.id, ws.name, ws.created, ws.revision, ws.options, tid],
            )?;
            for m in &ws.members {
                db.execute(
                    "INSERT OR IGNORE INTO accounts(address, name, prefs, instance) VALUES(?, ?, '{}', ?)",
                    params![m.address, m.account_name, uid()],
                )?;
                db.execute(
                    "INSERT INTO members(workspace, address, role, manager, prefs) VALUES(?,?,?,?,?)",
                    params![ws.id, m.address, m.role, m.manager, m.prefs],
                )?;
            }
            for e in &ws.entries {
                db.execute(
                    "INSERT OR IGNORE INTO accounts(address, name, prefs, instance) VALUES(?, ?, '{}', ?)",
                    params![e.owner, e.owner, uid()],
                )?;
                db.execute(
                    "INSERT INTO entries(id, workspace, kind, owner, scope, data, created, updated, version)
                     VALUES(?,?,?,?,?,?,?,?,?)",
                    params![e.id, ws.id, e.kind, e.owner, e.scope, e.data, e.created, e.updated, e.version],
                )?;
                restored_entries += 1;
            }
        }
        db.execute("UPDATE tenants SET updated=? WHERE id=?", params![ts, tid])?;
        Ok(restored_entries)
    })?;

    control_store.write(|db| {
        db.execute("UPDATE tenants SET updated=? WHERE id=?", params![ts, tid])?;
        record_audit_event(
            db,
            AuditEventInput {
                tenant_id: tid,
                trace_id: ctx.trace_id(),
                workspace_id: "",
                caller_id: ctx.caller().as_str(),
                subject_id: ctx.caller().as_str(),
                auth_method: "tenant_admin",
                action: "tenant.snapshot.restore",
                resource_kind: "tenant",
                resource_id: tid,
                decision: "ALLOW",
                detail: json!({
                    "workspacesRestored": snapshot.workspaces.len(),
                    "entriesRestored": restored_entries,
                    "snapshotChecksum": snapshot.checksum_sha256,
                }),
            },
        )?;
        Ok(())
    })?;
    Ok(restored_entries)
}

/// Rotates a tenant's AES-256-GCM DEK (`key_version += 1`), optionally re-encrypting all existing
/// binary artifacts in place (across `control_store` and dedicated `Bridged` `data_store`),
/// and records an immutable WORM audit receipt.
pub fn rotate_tenant_key(
    control_store: &Store,
    data_store: &Store,
    ctx: &TenantContext,
    rewrap_existing: bool,
) -> Result<crate::dek::KeyRotationReport> {
    allow(ctx.role().can_manage_tenant())?;
    let tid = ctx.tenant_id().as_str();
    let is_bridged = control_store.path() != data_store.path();
    let mut report = control_store.write(|db| {
        crate::dek::rotate_tenant_dek(db, tid, !is_bridged && rewrap_existing)
    })?;
    if is_bridged {
        let data_report = data_store.write(|db| crate::dek::rotate_tenant_dek(db, tid, rewrap_existing))?;
        report.rewrapped_blobs = data_report.rewrapped_blobs;
    }
    record_audit_best_effort(
        control_store,
        AuditEventInput {
            tenant_id: tid,
            trace_id: ctx.trace_id(),
            workspace_id: "",
            caller_id: ctx.caller().as_str(),
            subject_id: ctx.caller().as_str(),
            auth_method: "tenant_admin",
            action: "tenant.key.rotate",
            resource_kind: "tenant_key_ring",
            resource_id: tid,
            decision: "ALLOW",
            detail: json!({
                "previousVersion": report.previous_version,
                "newVersion": report.new_version,
                "rewrappedBlobs": report.rewrapped_blobs,
            }),
        },
    );
    Ok(report)
}

/// Resolves the `tenant_id` owning `workspace_id`, defaulting to `tnt_local` if absent.
pub fn tenant_id_for_workspace(db: &Connection, workspace_id: &str) -> Result<String> {
    let tid: Option<String> = db
        .prepare_cached("SELECT tenant_id FROM workspaces WHERE id=?")?
        .query_row([workspace_id], |r| r.get(0))
        .optional()?;
    Ok(tid.unwrap_or_else(|| LOCAL_TENANT_ID.to_string()))
}

/// Enforces `tenant_quotas.max_workspaces` inside an active DB transaction.
pub fn enforce_workspace_quota(db: &Connection, tenant_id: &str) -> Result<()> {
    let quotas = read_quotas(db, tenant_id)?;
    let count: i64 = db
        .prepare_cached("SELECT count(*) FROM workspaces WHERE tenant_id=?")?
        .query_row([tenant_id], |r| r.get(0))?;
    require(
        count < quotas.max_workspaces as i64,
        429,
        &format!("Tenant workspace quota exceeded ({count}/{}).", quotas.max_workspaces),
    )
}

/// Enforces a bounded per-tenant active queue backlog on job submission (`max_concurrent_jobs * 16`, min `64`),
/// while `queueing::start` strictly caps simultaneously executing (`status = 'running'`) jobs at `max_concurrent_jobs`.
pub fn enforce_concurrent_job_quota(db: &Connection, workspace_id: &str) -> Result<()> {
    let tenant_id = tenant_id_for_workspace(db, workspace_id)?;
    let quotas = read_quotas(db, &tenant_id)?;
    let backlog_cap = (quotas.max_concurrent_jobs as i64).saturating_mul(16).max(64);
    let active: i64 = db
        .prepare_cached(
            "SELECT count(*) FROM entries e JOIN workspaces w ON w.id = e.workspace \
             WHERE w.tenant_id = ? AND e.kind = 'job' \
               AND json_extract(e.data, '$.status') IN ('queued', 'running', 'waiting')",
        )?
        .query_row([&tenant_id], |r| r.get(0))?;
    require(
        active < backlog_cap,
        429,
        &format!("Tenant job queue backlog exceeded ({active}/{backlog_cap} active/queued jobs)."),
    )
}

/// Enforces `tenant_quotas.max_storage_bytes` before writing binary payloads for `workspace_id`'s tenant.
pub fn enforce_storage_quota(db: &Connection, workspace_id: &str, incoming_bytes: u64) -> Result<()> {
    let tenant_id = tenant_id_for_workspace(db, workspace_id)?;
    let quotas = read_quotas(db, &tenant_id)?;
    let used: i64 = db
        .prepare_cached(
            "SELECT COALESCE(SUM(length(b.content)), 0) \
             FROM binaries b \
             JOIN entries e ON e.id = b.entry \
             JOIN workspaces w ON w.id = e.workspace \
             WHERE w.tenant_id = ?",
        )?
        .query_row([&tenant_id], |r| r.get(0))?;
    let projected = (used.max(0) as u64).saturating_add(incoming_bytes);
    require(
        projected <= quotas.max_storage_bytes,
        413,
        &format!(
            "Tenant storage quota exceeded ({projected} / {} bytes).",
            quotas.max_storage_bytes
        ),
    )
}

/// Enforces `tenant_quotas.max_tokens_per_day` against the trailing 24-hour `tenant_usage_ledger`.
pub fn enforce_daily_token_quota(db: &Connection, workspace_id: &str) -> Result<()> {
    let tenant_id = tenant_id_for_workspace(db, workspace_id)?;
    let quotas = read_quotas(db, &tenant_id)?;
    let since = now() - 86_400_000;
    let used: i64 = db
        .prepare_cached(
            "SELECT COALESCE(SUM(units), 0) FROM tenant_usage_ledger \
             WHERE tenant_id = ? AND metric = 'llm_tokens' AND recorded_at >= ?",
        )?
        .query_row(params![tenant_id, since], |r| r.get(0))?;
    require(
        (used.max(0) as u64) < quotas.max_tokens_per_day,
        429,
        &format!(
            "Tenant daily token quota exceeded ({used} / {} tokens in last 24h).",
            quotas.max_tokens_per_day
        ),
    )
}

/// Synchronizes persisted tenant `airGapped` egress policies into the live `guard::net` runtime registry.
pub fn sync_egress_policies_from_store(store: &Store, mode: DeploymentMode) -> Result<()> {
    guard::net::set_default_egress_policy(guard::net::egress_policy_for(mode, false));
    store.read(|db| {
        let mut stmt = db.prepare_cached("SELECT id, config_json FROM tenants WHERE status='active'")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (tid, cfg_raw) = row?;
            let cfg: TenantConfig = serde_json::from_str(&cfg_raw).unwrap_or_default();
            let policy = guard::net::egress_policy_for(mode, cfg.air_gapped);
            guard::net::set_tenant_egress_policy(&tid, policy.clone());
            if tid == LOCAL_TENANT_ID || mode == DeploymentMode::OnPremSilo {
                guard::net::set_default_egress_policy(policy);
            }
        }
        Ok(())
    })
}

/// Best-effort WORM audit event writer for HTTP guards, Vault routes, and security denials.
pub fn record_audit_best_effort(store: &Store, input: AuditEventInput<'_>) {
    if let Err(err) = store.write_silent(|db| {
        record_audit_event(db, input)?;
        Ok(())
    }) {
        tracing::warn!(error = %err, "Failed to record WORM audit event");
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrincipalTokenRecord {
    pub id: String,
    pub tenant_id: String,
    pub actor: String,
    pub label: String,
    pub scopes: Vec<String>,
    pub expires_at: i64,
    pub revoked_at: i64,
    pub created_by: String,
    pub created_at: i64,
    pub last_used_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedPrincipalToken {
    pub record: PrincipalTokenRecord,
    /// Returned ONCE at creation; stored only as a SHA-256 digest in `principal_tokens`.
    pub token: String,
}

#[derive(Clone, Debug)]
pub struct VerifiedPrincipalToken {
    pub token_id: String,
    pub tenant_id: String,
    pub actor: String,
    pub role: TenantRole,
}

/// Mints a tenant- and actor-bound `merc_pat_...` bearer token for real multi-user SaaS/On-Prem authentication.
pub fn create_principal_token(
    store: &Store,
    ctx: &TenantContext,
    actor: &str,
    label: &str,
    expires_in_secs: Option<i64>,
) -> Result<CreatedPrincipalToken> {
    allow(ctx.role().can_manage_tenant())?;
    let actor_addr = ActorAddress::parse(actor).map_err(|e| Error::new(422, e))?;
    let clean_label = label.trim();
    valid((1..=120).contains(&clean_label.len()), "Token label must be between 1 and 120 characters.")?;

    let mut random_bytes = [0u8; 24];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut random_bytes)
        .map_err(|_| Error::new(500, "CSPRNG unavailable."))?;
    let secret_hex: String = random_bytes.iter().map(|b| format!("{b:02x}")).collect();
    let token_id = format!("tok_{}", uid());
    let raw_token = format!("merc_pat_{token_id}_{secret_hex}");
    let token_hash = sha256_hex(raw_token.as_bytes());
    let ts = now();
    let expires_at = expires_in_secs
        .filter(|s| *s > 0)
        .map(|s| ts.saturating_add(s.saturating_mul(1000)))
        .unwrap_or(0);

    let record = store.write(|db| {
        let member_ok = exists(
            db,
            "SELECT 1 FROM tenant_memberships WHERE tenant_id=? AND address=? AND status='active'",
            params![ctx.tenant_id().as_str(), actor_addr.as_str()],
        )?;
        require(member_ok, 422, "Actor must be an active member of this tenant before minting a token.")?;
        workspaces::introduce(db, actor_addr.as_str())?;
        db.execute(
            "INSERT INTO principal_tokens(id, tenant_id, actor, label, token_hash, scopes_json, expires_at, revoked_at, created_by, created_at, last_used_at) \
             VALUES(?, ?, ?, ?, ?, '[\"*\"]', ?, 0, ?, ?, 0)",
            params![
                token_id,
                ctx.tenant_id().as_str(),
                actor_addr.as_str(),
                clean_label,
                token_hash,
                expires_at,
                ctx.caller().as_str(),
                ts,
            ],
        )?;
        record_audit_event(
            db,
            AuditEventInput {
                tenant_id: ctx.tenant_id().as_str(),
                trace_id: ctx.trace_id(),
                workspace_id: "",
                caller_id: ctx.caller().as_str(),
                subject_id: actor_addr.as_str(),
                auth_method: "tenant_admin",
                action: "token.create",
                resource_kind: "principal_token",
                resource_id: &token_id,
                decision: "ALLOW",
                detail: json!({ "label": clean_label, "expiresAt": expires_at }),
            },
        )?;
        Ok(PrincipalTokenRecord {
            id: token_id,
            tenant_id: ctx.tenant_id().as_str().to_string(),
            actor: actor_addr.as_str().to_string(),
            label: clean_label.to_string(),
            scopes: vec!["*".into()],
            expires_at,
            revoked_at: 0,
            created_by: ctx.caller().as_str().to_string(),
            created_at: ts,
            last_used_at: 0,
        })
    })?;
    Ok(CreatedPrincipalToken { record, token: raw_token })
}

pub fn list_principal_tokens(store: &Store, ctx: &TenantContext) -> Result<Vec<PrincipalTokenRecord>> {
    allow(ctx.role().can_manage_tenant() || ctx.role().can_read_audit())?;
    store.read(|db| {
        let mut stmt = db.prepare_cached(
            "SELECT id, tenant_id, actor, label, scopes_json, expires_at, revoked_at, created_by, created_at, last_used_at \
             FROM principal_tokens WHERE tenant_id=? ORDER BY created_at DESC",
        )?;
        let rows = stmt
            .query_map([ctx.tenant_id().as_str()], |r| {
                let scopes_raw: String = r.get(4)?;
                Ok(PrincipalTokenRecord {
                    id: r.get(0)?,
                    tenant_id: r.get(1)?,
                    actor: r.get(2)?,
                    label: r.get(3)?,
                    scopes: serde_json::from_str(&scopes_raw).unwrap_or_default(),
                    expires_at: r.get(5)?,
                    revoked_at: r.get(6)?,
                    created_by: r.get(7)?,
                    created_at: r.get(8)?,
                    last_used_at: r.get(9)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

pub fn revoke_principal_token(store: &Store, ctx: &TenantContext, token_id: &str) -> Result<()> {
    allow(ctx.role().can_manage_tenant())?;
    let ts = now();
    store.write(|db| {
        let updated = db.execute(
            "UPDATE principal_tokens SET revoked_at=? WHERE id=? AND tenant_id=? AND revoked_at=0",
            params![ts, token_id, ctx.tenant_id().as_str()],
        )?;
        require(updated == 1, 404, "Token not found or already revoked.")?;
        record_audit_event(
            db,
            AuditEventInput {
                tenant_id: ctx.tenant_id().as_str(),
                trace_id: ctx.trace_id(),
                workspace_id: "",
                caller_id: ctx.caller().as_str(),
                subject_id: ctx.caller().as_str(),
                auth_method: "tenant_admin",
                action: "token.revoke",
                resource_kind: "principal_token",
                resource_id: token_id,
                decision: "ALLOW",
                detail: json!({}),
            },
        )?;
        Ok(())
    })
}

/// Verifies a `merc_pat_...` token fail-closed against `principal_tokens`, tenant status, and active membership.
pub fn authenticate_principal_token(store: &Store, raw_token: &str) -> Result<Option<VerifiedPrincipalToken>> {
    if !raw_token.starts_with("merc_pat_") {
        return Ok(None);
    }
    let candidate_hash = sha256_hex(raw_token.as_bytes());
    let ts = now();
    store.write(|db| {
        let row: Option<(String, String, String, String, i64, i64)> = db
            .prepare_cached(
                "SELECT id, tenant_id, actor, token_hash, expires_at, revoked_at \
                 FROM principal_tokens WHERE token_hash=? AND revoked_at=0",
            )?
            .query_row([&candidate_hash], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
            })
            .optional()?;
        let Some((token_id, tenant_id, actor, stored_hash, expires_at, revoked_at)) = row else {
            return Ok(None);
        };
        if !guard::ct_eq(candidate_hash.as_bytes(), stored_hash.as_bytes()) {
            return Ok(None);
        }
        if revoked_at > 0 || (expires_at > 0 && ts >= expires_at) {
            return Ok(None);
        }
        let Some(tenant) = read_tenant(db, &tenant_id)? else {
            return Ok(None);
        };
        if !tenant.status.allows_data_access() {
            return Ok(None);
        }
        let membership: Option<(String, String)> = db
            .prepare_cached("SELECT role, status FROM tenant_memberships WHERE tenant_id=? AND address=?")?
            .query_row(params![tenant_id, actor], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((role_raw, mem_status)) = membership else {
            return Ok(None);
        };
        if mem_status != "active" {
            return Ok(None);
        }
        let role = TenantRole::parse(&role_raw).map_err(|e| Error::new(500, e))?;
        let _ = db.execute("UPDATE principal_tokens SET last_used_at=? WHERE id=?", params![ts, token_id]);
        Ok(Some(VerifiedPrincipalToken { token_id, tenant_id, actor, role }))
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::store::Config;

    fn test_store() -> (tempfile::TempDir, Arc<Store>) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("enterprise.sqlite"), Arc::new(Config::default())).unwrap();
        (dir, store)
    }

    #[test]
    fn multi_tenant_onboarding_mn_memberships_and_isolation_boundaries() {
        let (_dir, store) = test_store();

        // 1. Idempotent tenant onboarding
        let bank_a = onboard_tenant(
            &store,
            OnboardTenantInput {
                id: Some("bank_alpha".into()),
                slug: "bank-alpha".into(),
                name: "Alpha Bank AG".into(),
                owner_address: "alice@consult.example".into(),
                owner_name: Some("Alice".into()),
                isolation_mode: Some(IsolationModel::Bridged),
                data_residency: Some("eu-central-1".into()),
                initial_workspace_name: Some("M&A Desk".into()),
                onboarding_key: Some("onboard-alpha-1".into()),
                config: None,
                quotas: None,
            },
            "trace-a",
        )
        .unwrap();
        assert!(!bank_a.idempotent_replay);

        // Retrying with the same onboarding_key replays idempotently without duplicate tenants
        let replay = onboard_tenant(
            &store,
            OnboardTenantInput {
                id: Some("bank_alpha".into()),
                slug: "bank-alpha".into(),
                name: "Alpha Bank AG".into(),
                owner_address: "alice@consult.example".into(),
                owner_name: None,
                isolation_mode: None,
                data_residency: None,
                initial_workspace_name: None,
                onboarding_key: Some("onboard-alpha-1".into()),
                config: None,
                quotas: None,
            },
            "trace-a2",
        )
        .unwrap();
        assert!(replay.idempotent_replay);
        assert_eq!(replay.initial_workspace_id, bank_a.initial_workspace_id);

        let bank_b = onboard_tenant(
            &store,
            OnboardTenantInput {
                id: Some("bank_beta".into()),
                slug: "bank-beta".into(),
                name: "Beta Custody Bank".into(),
                owner_address: "bob@beta.example".into(),
                owner_name: Some("Bob".into()),
                isolation_mode: Some(IsolationModel::Pooled),
                data_residency: Some("us-east-1".into()),
                initial_workspace_name: Some("Treasury".into()),
                onboarding_key: Some("onboard-beta-1".into()),
                config: None,
                quotas: None,
            },
            "trace-b",
        )
        .unwrap();

        // 2. Same user belongs to two tenants with DIFFERENT roles (Owner in Alpha, ComplianceAuditor in Beta)
        let bob_beta = resolve_tenant_context(&store, "bank_beta", "bob@beta.example", DeploymentMode::SaasMultiTenant, "t1").unwrap();
        set_tenant_member(&store, &bob_beta, "alice@consult.example", TenantRole::ComplianceAuditor).unwrap();

        let alice_alpha = resolve_tenant_context(&store, "bank_alpha", "alice@consult.example", DeploymentMode::SaasMultiTenant, "t2").unwrap();
        let alice_beta = resolve_tenant_context(&store, "bank_beta", "alice@consult.example", DeploymentMode::SaasMultiTenant, "t3").unwrap();
        assert_eq!(alice_alpha.role(), TenantRole::Owner);
        assert_eq!(alice_beta.role(), TenantRole::ComplianceAuditor);

        // Unauthorized user cannot resolve Bank Alpha context
        assert!(resolve_tenant_context(&store, "bank_alpha", "bob@beta.example", DeploymentMode::SaasMultiTenant, "t4").is_err());

        // Cross-tenant workspace boundary fails closed (404)
        store.read(|db| {
            assert!(assert_workspace_in_tenant(db, "bank_alpha", &bank_a.initial_workspace_id).is_ok());
            assert!(assert_workspace_in_tenant(db, "bank_alpha", &bank_b.initial_workspace_id).is_err());
            Ok(())
        }).unwrap();
    }

    #[test]
    fn worm_audit_ledger_legal_hold_and_selective_single_tenant_recovery() {
        let (_dir, store) = test_store();

        let bank_a = onboard_tenant(
            &store,
            OnboardTenantInput {
                id: Some("bank_a".into()),
                slug: "bank-a".into(),
                name: "Bank A".into(),
                owner_address: "ciso@banka.example".into(),
                owner_name: Some("CISO A".into()),
                isolation_mode: Some(IsolationModel::Pooled),
                data_residency: Some("eu-central-1".into()),
                initial_workspace_name: Some("Risk".into()),
                onboarding_key: None,
                config: None,
                quotas: None,
            },
            "trace-1",
        )
        .unwrap();
        let bank_b = onboard_tenant(
            &store,
            OnboardTenantInput {
                id: Some("bank_b".into()),
                slug: "bank-b".into(),
                name: "Bank B".into(),
                owner_address: "ciso@bankb.example".into(),
                owner_name: Some("CISO B".into()),
                isolation_mode: Some(IsolationModel::Pooled),
                data_residency: Some("us-east-1".into()),
                initial_workspace_name: Some("Audit".into()),
                onboarding_key: None,
                config: None,
                quotas: None,
            },
            "trace-2",
        )
        .unwrap();

        let ctx_a = resolve_tenant_context(&store, "bank_a", "ciso@banka.example", DeploymentMode::SaasMultiTenant, "t-a").unwrap();
        let ctx_b = resolve_tenant_context(&store, "bank_b", "ciso@bankb.example", DeploymentMode::SaasMultiTenant, "t-b").unwrap();

        // Add entries in both tenants
        store.edit(&bank_a.initial_workspace_id, "ciso@banka.example", |ctx| {
            ctx.create("knowledge", json!({ "title": "Basel III Report", "text": "Capital ratio 14.2%" }), "workspace")?;
            Ok(())
        }).unwrap();
        store.edit(&bank_b.initial_workspace_id, "ciso@bankb.example", |ctx| {
            ctx.create("knowledge", json!({ "title": "Bank B Secret", "text": "Untouched data" }), "workspace")?;
            Ok(())
        }).unwrap();

        // Take selective snapshot of Bank A BEFORE accidental deletion
        let snap_a = export_tenant_snapshot(&store, &ctx_a).unwrap();
        assert_eq!(snap_a.workspaces.len(), 1);
        assert_eq!(snap_a.workspaces[0].entries.len(), 1);

        // Bank B adds new valid data AFTER Bank A's backup
        store.edit(&bank_b.initial_workspace_id, "ciso@bankb.example", |ctx| {
            ctx.create("knowledge", json!({ "title": "Bank B Post-Backup Trade", "text": "Must survive Bank A restore!" }), "workspace")?;
            Ok(())
        }).unwrap();

        // Wipe Bank A's knowledge entry accidentally, then selectively restore ONLY Bank A
        store.write(|db| {
            db.execute("DELETE FROM entries WHERE workspace=?", [&bank_a.initial_workspace_id])?;
            Ok(())
        }).unwrap();
        assert_eq!(restore_tenant_snapshot(&store, &ctx_a, &snap_a).unwrap(), 1);

        // Verify Bank A recovered its entry AND Bank B kept BOTH its old and post-backup entries!
        let a_count = store.view(&bank_a.initial_workspace_id, "ciso@banka.example", |ctx| Ok(ctx.all("knowledge")?.len())).unwrap();
        let b_count = store.view(&bank_b.initial_workspace_id, "ciso@bankb.example", |ctx| Ok(ctx.all("knowledge")?.len())).unwrap();
        assert_eq!(a_count, 1);
        assert_eq!(b_count, 2);

        // Cross-tenant restore forgery is rejected
        assert!(restore_tenant_snapshot(&store, &ctx_b, &snap_a).is_err());

        // WORM audit triggers forbid UPDATE and DELETE on audit_ledger
        let update_res = store.write(|db| {
            db.execute("UPDATE audit_ledger SET decision='TAMPERED' WHERE tenant_id='bank_a'", [])?;
            Ok(())
        });
        assert!(update_res.is_err());
        let delete_res = store.write(|db| {
            db.execute("DELETE FROM audit_ledger WHERE tenant_id='bank_a'", [])?;
            Ok(())
        });
        assert!(delete_res.is_err());

        // Cryptographic audit chain verifies cleanly + exports JSONL & CSV
        let verified = verify_audit_chain(&store, "bank_a").unwrap();
        assert!(verified.valid);
        assert!(verified.total_events >= 2);
        assert!(export_audit_jsonl(&store, "bank_a").unwrap().contains("tenant.snapshot.restore"));
        assert!(export_audit_csv(&store, "bank_a").unwrap().starts_with("seq,ts_ms,tenant_id"));

        // Legal Hold blocks BOTH raw workspace deletion AND tenant offboarding until released
        let hold = place_legal_hold(&store, &ctx_a, Some(&bank_a.initial_workspace_id), "FINRA 2026 Exam").unwrap();
        let del_ws = store.write(|db| {
            db.execute("DELETE FROM workspaces WHERE id=?", [&bank_a.initial_workspace_id])?;
            Ok(())
        });
        assert!(del_ws.is_err());
        assert!(offboard_tenant(&store, &ctx_a, "premature").is_err());

        // Release hold -> offboarding succeeds & leaves Bank B untouched
        release_legal_hold(&store, &ctx_a, &hold.id).unwrap();
        let purged = offboard_tenant(&store, &ctx_a, "contract ended").unwrap();
        assert_eq!(purged.status, TenantStatus::Purged);
        assert_eq!(purged.key_version, 2);
        assert!(resolve_tenant_context(&store, "bank_a", "ciso@banka.example", DeploymentMode::SaasMultiTenant, "t-dead").is_err());
        assert_eq!(store.view(&bank_b.initial_workspace_id, "ciso@bankb.example", |ctx| Ok(ctx.all("knowledge")?.len())).unwrap(), 2);

        // Idempotent usage metering never double-counts retries
        assert!(record_usage(&store, "bank_b", "run-123", "llm_tokens", 1500, json!({"model": "local"})).unwrap());
        assert!(!record_usage(&store, "bank_b", "run-123", "llm_tokens", 1500, json!({"model": "local"})).unwrap());
        let summary = usage_summary(&store, "bank_b").unwrap();
        assert_eq!(summary.totals_by_metric.get("llm_tokens"), Some(&1500));
        assert_eq!(summary.event_count, 1);
    }
}
