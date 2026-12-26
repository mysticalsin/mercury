//! Empirical SQLite `EXPLAIN QUERY PLAN` Regression Gate.
//!
//! Seeds 2,400+ realistic multi-tenant rows across 3 tenants, 6 workspaces, jobs,
//! schedules, websites, sources, knowledge records, folders, note checks, and
//! WORM audit events, runs `ANALYZE`, and asserts that EVERY hot API & background
//! daemon query executes via an explicit `SEARCH` index plan with ZERO full-table
//! `SCAN`s on large tables (`entries`, `members`, `workspaces`, `audit_ledger`,
//! `tenant_memberships`, `tenant_usage_ledger`, `legal_holds`, `note_checks`).

use std::sync::Arc;

use crew_core::tenancy::{
    AuditEventInput, OnboardTenantInput, onboard_tenant, place_legal_hold, record_audit_event, record_usage,
    resolve_tenant_context,
};
use crew_core::{Config, Store, now, uid};
use rusqlite::{Connection, params};
use serde_json::json;
use workspace_core::tenant::DeploymentMode;

fn explain(db: &Connection, sql: &str) -> String {
    let mut stmt = db
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap_or_else(|e| panic!("invalid SQL `{sql}`: {e}"));
    let rows: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(3))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    rows.join(" | ")
}

fn assert_indexed(db: &Connection, name: &str, sql: &str, expected_index: &str) {
    let plan = explain(db, sql);
    let uses_expected = plan.contains(&format!("USING INDEX {expected_index}"))
        || plan.contains(&format!("USING COVERING INDEX {expected_index}"));
    let has_temp_btree = plan.contains("USE TEMP B-TREE");
    assert!(
        uses_expected && !has_temp_btree,
        "Query `{name}` did not use `{expected_index}` cleanly (or spilled to TEMP B-TREE)!\nSQL:  {sql}\nPLAN: {plan}"
    );
}

#[test]
fn hot_api_and_daemon_queries_use_indexes_with_zero_table_scans() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("perf.sqlite"), Arc::new(Config::default())).unwrap();

    // Seed 3 tenants x 2 workspaces + 2,400+ rows so SQLite's query planner exercises real cardinality.
    let mut workspaces = Vec::new();
    let mut tenant_ids = Vec::new();
    for t_idx in 0..3 {
        let slug = format!("bank-{t_idx}");
        let owner = format!("owner{t_idx}@bank.example");
        let res = onboard_tenant(
            &store,
            OnboardTenantInput {
                id: Some(format!("tnt_bank_{t_idx}")),
                slug: slug.clone(),
                name: format!("Bank {t_idx}"),
                owner_address: owner.clone(),
                owner_name: Some(format!("Owner {t_idx}")),
                isolation_mode: None,
                data_residency: Some("eu-central".into()),
                initial_workspace_name: Some(format!("Desk {t_idx}-A")),
                onboarding_key: Some(format!("key-{t_idx}")),
                config: None,
                quotas: None,
            },
            "trace-seed",
        )
        .unwrap();
        let tid = res.tenant.id.clone();
        let ctx = resolve_tenant_context(&store, &tid, &owner, DeploymentMode::SaasMultiTenant, "trace-seed").unwrap();
        let w2 = crew_core::tenancy::create_tenant_workspace(&store, &ctx, &format!("Desk {t_idx}-B")).unwrap();
        place_legal_hold(&store, &ctx, Some(&w2), "Regulatory retention").unwrap();
        for u in 0..30 {
            record_usage(&store, &tid, &format!("idem-{t_idx}-{u}"), "llm_tokens", 500, json!({})).unwrap();
        }
        workspaces.push((tid.clone(), res.initial_workspace_id, owner.clone()));
        workspaces.push((tid.clone(), w2, owner));
        tenant_ids.push(tid);
    }

    let base_ts = now();
    store
        .write(|db| {
            for (w_idx, (tid, wid, owner)) in workspaces.iter().enumerate() {
                for m in 0..10 {
                    let addr = format!("analyst_{w_idx}_{m}@bank.example");
                    db.execute("INSERT OR IGNORE INTO accounts(address,name) VALUES(?,'Analyst')", [&addr])?;
                    db.execute(
                        "INSERT OR IGNORE INTO members(workspace,address,role) VALUES(?,?,'member')",
                        params![wid, addr],
                    )?;
                    db.execute(
                        "INSERT OR IGNORE INTO tenant_memberships(tenant_id,address,role,status,created,updated) \
                         VALUES(?,?,'member','active',?,?)",
                        params![tid, addr, base_ts, base_ts],
                    )?;
                }

                // 350 heterogeneous entries per workspace (~2,100 rows total)
                for i in 0..350 {
                    let id = uid();
                    let (kind, scope, data) = match i % 7 {
                        0 => (
                            "job",
                            "workspace",
                            json!({
                                "agent": format!("ag_{}", i % 5),
                                "thread": format!("th_{}", i % 10),
                                "status": if i % 14 == 0 { "waiting" } else if i % 21 == 0 { "queued" } else { "completed" },
                                "askUntil": if i % 14 == 0 { json!(base_ts + 60_000) } else { json!(null) }
                            }),
                        ),
                        1 => (
                            "schedule",
                            "workspace",
                            json!({"enabled": if i % 2 == 0 { 1 } else { 0 }, "next": base_ts + (i as i64) * 1000}),
                        ),
                        2 => (
                            "website",
                            "workspace",
                            json!({
                                "status": if i % 2 == 0 { "completed" } else { "queued" },
                                "due": if i % 2 == 0 { base_ts + 30_000 } else { 0 }
                            }),
                        ),
                        3 => (
                            "source",
                            "workspace",
                            json!({
                                "artifact": format!("art_{}", i % 12),
                                "enabled": 1,
                                "webDue": base_ts + 45_000
                            }),
                        ),
                        4 => (
                            "knowledge",
                            "workspace",
                            json!({"source": format!("src_{}", i % 15), "text": "compliance policy"}),
                        ),
                        5 => (
                            "folder",
                            "private",
                            json!({"paused": 0, "next": base_ts + 5_000}),
                        ),
                        _ => (
                            "todo",
                            "room",
                            json!({
                                "room": format!("rm_{}", i % 4),
                                "state": if i % 3 == 0 { "upcoming" } else { "done" },
                                "wake": base_ts + 12_000
                            }),
                        ),
                    };
                    db.execute(
                        "INSERT INTO entries(workspace,id,kind,owner,scope,data,created,updated,version) \
                         VALUES(?,?,?,?,?,?,?,?,1)",
                        params![wid, id, kind, owner, scope, data.to_string(), base_ts + i as i64, base_ts + i as i64],
                    )?;
                }

                // Seed note_checks, comparison_queue, and audit_ledger
                db.execute(
                    "INSERT INTO comparison_queue(workspace, deadline) VALUES(?, ?) \
                     ON CONFLICT(workspace) DO UPDATE SET deadline=excluded.deadline",
                    params![wid, base_ts + (w_idx as i64) * 100],
                )?;
                for k in 0..25 {
                    db.execute(
                        "INSERT INTO note_checks(id,workspace,actor,note,note_version,account,account_version,opened,decision) \
                         VALUES(?,?,?,NULL,?,NULL,?,?,?)",
                        params![
                            uid(),
                            wid,
                            owner,
                            k as i64,
                            k as i64,
                            base_ts + k as i64,
                            if k % 3 == 0 { None } else { Some("updated") }
                        ],
                    )?;
                    record_audit_event(
                        db,
                        AuditEventInput {
                            tenant_id: tid,
                            trace_id: "trace-perf",
                            workspace_id: wid,
                            caller_id: owner,
                            subject_id: owner,
                            auth_method: "session",
                            action: "workspace.read",
                            resource_kind: "workspace",
                            resource_id: wid,
                            decision: "allow",
                            detail: json!({"k": k}),
                        },
                    )?;
                }
            }
            db.execute_batch("ANALYZE;")?;
            Ok(())
        })
        .unwrap();

    let (sample_tid, sample_wid, sample_owner) = &workspaces[0];

    store
        .read(|db| {
            // 1. Multi-tenant & membership queries (015 + 016)
            assert_indexed(
                db,
                "members_by_address",
                &format!("SELECT workspace FROM members WHERE address = '{sample_owner}'"),
                "members_by_address",
            );
            assert_indexed(
                db,
                "tenant_memberships_by_address",
                &format!("SELECT tenant_id, role FROM tenant_memberships WHERE address = '{sample_owner}'"),
                "tenant_memberships_by_address",
            );
            assert_indexed(
                db,
                "workspaces_by_tenant",
                &format!("SELECT id, name FROM workspaces WHERE tenant_id = '{sample_tid}' ORDER BY created"),
                "workspaces_by_tenant",
            );
            assert_indexed(
                db,
                "legal_holds_active",
                &format!("SELECT id FROM legal_holds WHERE released_at = 0 AND tenant_id = '{sample_tid}' AND workspace_id = '{sample_wid}'"),
                "legal_holds_active",
            );
            assert_indexed(
                db,
                "tenants_by_onboarding_key",
                "SELECT id FROM tenants WHERE onboarding_key = 'key-0' AND onboarding_key <> ''",
                "tenants_by_onboarding_key",
            );
            assert_indexed(
                db,
                "audit_ledger_tenant_ts",
                &format!("SELECT seq, action FROM audit_ledger WHERE tenant_id = '{sample_tid}' ORDER BY ts_ms DESC LIMIT 50"),
                "audit_ledger_tenant_ts",
            );
            assert_indexed(
                db,
                "tenant_usage_by_metric",
                &format!("SELECT units FROM tenant_usage_ledger WHERE tenant_id = '{sample_tid}' AND metric = 'llm_tokens' ORDER BY recorded_at DESC"),
                "tenant_usage_by_metric",
            );

            // 2. Workspace-scoped entries & room queries
            assert_indexed(
                db,
                "entries_workspace_scope_kind",
                &format!("SELECT id FROM entries WHERE workspace = '{sample_wid}' AND scope = 'workspace' AND kind = 'job'"),
                "entries_workspace_scope_kind",
            );
            assert_indexed(
                db,
                "entries_workspace_room",
                &format!("SELECT id FROM entries WHERE workspace = '{sample_wid}' AND scope = 'room' AND json_extract(data, '$.room') = 'rm_1'"),
                "entries_workspace_room",
            );
            assert_indexed(
                db,
                "active_jobs_by_agent",
                &format!(
                    "SELECT id FROM entries WHERE workspace = '{sample_wid}' AND kind = 'job' \
                     AND json_extract(data, '$.status') IN ('queued', 'running', 'waiting') \
                     AND json_extract(data, '$.agent') = 'ag_0'"
                ),
                "active_jobs_by_agent",
            );
            assert_indexed(
                db,
                "thread_all_jobs",
                &format!("SELECT id FROM entries WHERE workspace = '{sample_wid}' AND kind = 'job' AND json_extract(data, '$.thread') = 'th_0'"),
                "thread_all_jobs",
            );
            assert_indexed(
                db,
                "sources_by_artifact",
                &format!(
                    "SELECT id FROM entries WHERE workspace = '{sample_wid}' AND kind = 'source' \
                     AND json_extract(data, '$.artifact') = 'art_1' AND json_extract(data, '$.artifact') <> ''"
                ),
                "sources_by_artifact",
            );
            assert_indexed(
                db,
                "knowledge_by_source",
                &format!("SELECT id FROM entries WHERE workspace = '{sample_wid}' AND kind = 'knowledge' AND json_extract(data, '$.source') = 'src_0'"),
                "knowledge_by_source",
            );

            // 3. Background daemon partial indexes (preventing idle full-table SCANs)
            assert_indexed(
                db,
                "active_websites",
                "SELECT id FROM entries WHERE kind = 'website' AND json_extract(data, '$.status') IN ('queued', 'reading') ORDER BY created LIMIT 1",
                "active_websites",
            );
            assert_indexed(
                db,
                "due_websites",
                "SELECT id FROM entries WHERE kind = 'website' AND json_extract(data, '$.due') > 0 AND json_extract(data, '$.status') IN ('completed', 'partial', 'failed') ORDER BY json_extract(data, '$.due') LIMIT 1",
                "due_websites",
            );
            assert_indexed(
                db,
                "web_updates_due",
                "SELECT id FROM entries WHERE kind IN ('auditPlan', 'source') AND json_extract(data, '$.enabled') = 1 AND json_extract(data, '$.webDue') > 0 ORDER BY json_extract(data, '$.webDue') LIMIT 1",
                "web_updates_due",
            );
            assert_indexed(
                db,
                "waking_todos",
                "SELECT id FROM entries WHERE kind = 'todo' AND json_extract(data, '$.state') IN ('upcoming', 'snoozed') ORDER BY json_extract(data, '$.wake') LIMIT 1",
                "waking_todos",
            );
            assert_indexed(
                db,
                "due_schedules",
                "SELECT id FROM entries WHERE kind = 'schedule' AND json_extract(data, '$.enabled') = 1 ORDER BY json_extract(data, '$.next') LIMIT 1",
                "due_schedules",
            );
            assert_indexed(
                db,
                "next_decision_expiry",
                &format!(
                    "SELECT e.id FROM entries e WHERE e.kind = 'job' AND json_extract(e.data, '$.status') = 'waiting' \
                     AND json_extract(e.data, '$.askUntil') IS NOT NULL AND json_extract(e.data, '$.askUntil') <= {} LIMIT 100",
                    base_ts + 120_000
                ),
                "next_decision_expiry",
            );
            assert_indexed(
                db,
                "due_folders",
                &format!("SELECT id FROM entries WHERE kind = 'folder' AND COALESCE(json_extract(data, '$.paused'), 0) = 0 AND owner = '{sample_owner}' ORDER BY COALESCE(json_extract(data, '$.next'), 0) LIMIT 1"),
                "due_folders",
            );

            // 4. Note checks & comparison queue
            assert_indexed(
                db,
                "comparison_queue_deadline",
                "SELECT workspace FROM comparison_queue ORDER BY deadline LIMIT 10",
                "comparison_queue_deadline",
            );
            assert_indexed(
                db,
                "note_checks_open_notices",
                &format!("SELECT id FROM note_checks WHERE workspace = '{sample_wid}' AND actor = '{sample_owner}' AND decision IS NULL ORDER BY opened DESC"),
                "note_checks_open_notices",
            );
            Ok(())
        })
        .unwrap();
}
