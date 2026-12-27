//! Live workspace Software Factory telemetry: throughput, waffle matrix, 3-column board,
//! 5-layer capability stack, and 4-role factory readiness — read directly from persisted
//! workspace records and the actor's action audit log.

use std::collections::{BTreeMap, HashMap};

use axum::extract::{Path, State};
use axum::routing::get;
use axum::{Json, Router};
use chrono::DateTime;
use crew_core::actions::{self, Filter};
use crew_core::{Ctx, Entry, Result};
use serde_json::{Value, json};

use super::{CrewState, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new().route("/api/w/{wid}/factory", get(show))
}

async fn show(State(state): State<CrewState>, Path(wid): Path<String>) -> Reply {
    state.view(wid, |ctx| Ok(Json(snapshot(ctx)?))).await
}

fn day_utc(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".to_string())
}

fn short_code(prefix: &str, id: &str) -> String {
    let tail: String = id.chars().filter(|c| c.is_ascii_alphanumeric()).take(4).collect();
    format!("{prefix}-{}", if tail.is_empty() { "0000".to_string() } else { tail.to_uppercase() })
}

fn clip(text: &str, max: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = clean.chars().take(max).collect();
    if clean.chars().count() > max {
        out.push('…');
    }
    out
}

fn category_for(kind: &str, title: &str, status: &str) -> &'static str {
    let lower = title.to_lowercase();
    if lower.contains("lint") || lower.contains("rule") || lower.contains("guard") || lower.contains("policy") {
        "Rule"
    } else if lower.contains("test") || lower.contains("verify") || lower.contains("proof") || lower.contains("audit") {
        "Proof"
    } else if lower.contains("bug") || lower.contains("fix") || lower.contains("crash") || status == "failed" {
        "Bug"
    } else if lower.contains("perf") || lower.contains("fast") || lower.contains("speed") || lower.contains("lag") {
        "Perf"
    } else {
        match kind {
            "job" => "Agent",
            "roomTask" | "todo" => "Task",
            "workflowProposal" => "Rule",
            _ => "Work",
        }
    }
}

fn matches_role(agent: &Entry, role: &str) -> bool {
    if role == "lead" && agent.has("lead") {
        return true;
    }
    let hay = format!(
        "{} {} {} {}",
        agent.text("name"),
        agent.text("title"),
        agent.text("purpose"),
        agent.text("instructions")
    )
    .to_lowercase();
    match role {
        "lead" => hay.contains("chief of staff") || hay.contains("lead") || hay.contains("planner") || hay.contains("matcha"),
        "builder" => hay.contains("builder") || hay.contains("engineer") || hay.contains("developer") || hay.contains("coder") || hay.contains("dango"),
        "verifier" => hay.contains("verifier") || hay.contains("verify") || hay.contains("qa") || hay.contains("proof") || hay.contains("wasabi"),
        "gardener" => hay.contains("gardener") || hay.contains("lint") || hay.contains("hygiene") || hay.contains("guardrail") || hay.contains("nori"),
        _ => false,
    }
}

fn bump_day(days: &mut BTreeMap<String, (u64, u64, u64)>, ms: i64, status: &str) {
    if ms <= 0 || !matches!(status, "merged" | "verifying" | "reverted") {
        return;
    }
    let entry = days.entry(day_utc(ms)).or_insert((0, 0, 0));
    match status {
        "merged" => entry.0 += 1,
        "verifying" => entry.1 += 1,
        "reverted" => entry.2 += 1,
        _ => {}
    }
}

/// Real workspace telemetry snapshot for the Mercury Software Factory section.
pub(crate) fn snapshot(ctx: &Ctx) -> Result<Value> {
    let entries = ctx.everything()?;
    let members: i64 = ctx
        .db
        .prepare_cached("SELECT COUNT(*) FROM members WHERE workspace=?")?
        .query_row([&ctx.wid], |r| r.get(0))?;

    let audit_page = actions::list(
        ctx.db,
        &ctx.actor,
        &Filter { from: None, to: None, kind: None, before: None, limit: Some(250) },
    )?;
    let audit_entries = audit_page["entries"].as_array().cloned().unwrap_or_default();

    let mut agent_map: HashMap<&str, &Entry> = HashMap::new();
    let mut active_agents: Vec<&Entry> = Vec::new();
    let mut run_counts: HashMap<String, u64> = HashMap::new();
    let mut active_agent_ids: HashMap<String, &'static str> = HashMap::new();

    for e in &entries {
        if e.kind == "agent" {
            agent_map.insert(e.id.as_str(), e);
            if !e.has("archived") {
                active_agents.push(e);
            }
        }
    }

    let mut todo_cards: Vec<(i64, Value)> = Vec::new();
    let mut progress_cards: Vec<(i64, Value)> = Vec::new();
    let mut merged_cards: Vec<(i64, Value)> = Vec::new();
    let mut waffle: Vec<(i64, Value)> = Vec::new();
    let mut daily: BTreeMap<String, (u64, u64, u64)> = BTreeMap::new();

    let mut completed_count: u64 = 0;
    let mut verifying_count: u64 = 0;
    let mut todo_count: u64 = 0;
    let mut reverted_count: u64 = 0;
    let mut waiting_approvals: u64 = 0;
    let mut rule_count: u64 = 0;
    let mut skill_count: u64 = 0;
    let mut schedule_count: u64 = 0;
    let mut source_count: u64 = 0;
    let mut artifact_count: u64 = 0;
    let mut knowledge_count: u64 = 0;
    let mut room_count: u64 = 0;
    let mut site_count: u64 = 0;

    let mut knowledge_areas: BTreeMap<String, u64> = BTreeMap::new();
    let mut layers: Vec<Value> = Vec::new();

    for e in &entries {
        match e.kind.as_str() {
            "job" => {
                if e.has("parentJob") || e.has("planCheck") {
                    continue;
                }
                let status = e.text("status");
                let wait = e.text("wait");
                let decision = e.text("decision");
                if status == "cancelled" && decision == "deferred" {
                    continue;
                }
                let agent_id = e.text("agent");
                let agent = agent_map.get(agent_id).copied();
                let agent_name = if !e.text("agentName").is_empty() {
                    e.text("agentName").to_string()
                } else {
                    agent.map(|a| a.text("name").to_string()).unwrap_or_else(|| "Agent".to_string())
                };
                let agent_face = agent.map(|a| a.text("face")).unwrap_or("orbit");
                *run_counts.entry(agent_id.to_string()).or_insert(0) += 1;

                let raw_title = if !e.text("prompt").is_empty() {
                    e.text("prompt")
                } else if !e.text("question").is_empty() {
                    e.text("question")
                } else {
                    "Agent run"
                };
                let title = clip(raw_title, 92);
                let steps = e.data.get("steps").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
                let at = if e.int("ended") > 0 { e.int("ended") } else { e.updated.max(e.created) };
                let cat = category_for("job", &title, status);
                let short_id = short_code("RUN", &e.id);

                let (column, waffle_status, stage, label) = match status {
                    "queued" => {
                        todo_count += 1;
                        ("todo", "todo", "queued", "Queued")
                    }
                    "running" => {
                        verifying_count += 1;
                        active_agent_ids.insert(agent_id.to_string(), "Working");
                        ("inProgress", "verifying", "building", "Building")
                    }
                    "waiting" => {
                        verifying_count += 1;
                        if wait == "approval" || wait == "question" || wait == "room" {
                            waiting_approvals += 1;
                            active_agent_ids.insert(agent_id.to_string(), "Needs you");
                            ("inProgress", "verifying", "needs-you", "Needs you")
                        } else {
                            ("inProgress", "verifying", "verifying", "Verifying")
                        }
                    }
                    "completed" => {
                        completed_count += 1;
                        ("merged", "merged", "verified", "Verified")
                    }
                    "failed" | "cancelled" => {
                        reverted_count += 1;
                        ("merged", "reverted", "failed", if status == "failed" { "Failed" } else { "Canceled" })
                    }
                    _ => continue,
                };

                bump_day(&mut daily, at, waffle_status);

                let card = json!({
                    "id": e.id,
                    "shortId": short_id,
                    "kind": "job",
                    "title": title,
                    "category": cat,
                    "stage": stage,
                    "statusLabel": label,
                    "agentId": agent_id,
                    "agentName": agent_name,
                    "agentFace": agent_face,
                    "steps": steps,
                    "at": at,
                    "cmd": "job",
                    "cmdKey": e.id,
                });
                match column {
                    "todo" => todo_cards.push((at, card)),
                    "inProgress" => progress_cards.push((at, card)),
                    _ => merged_cards.push((at, card)),
                }
                waffle.push((
                    at,
                    json!({
                        "id": e.id,
                        "shortId": short_id,
                        "kind": "job",
                        "title": title,
                        "status": waffle_status,
                        "category": cat,
                        "agentName": agent_name,
                        "at": at,
                        "cmd": "job",
                        "cmdKey": e.id,
                    }),
                ));
            }
            "roomTask" | "todo" => {
                let state = e.text("state");
                if matches!(state, "dismissed" | "not-promise" | "dropped") {
                    continue;
                }
                let title = clip(e.text("title"), 92);
                let at = e.updated.max(e.created);
                let cat = category_for(&e.kind, &title, state);
                let short_id = short_code("TSK", &e.id);
                let cmd = if e.kind == "roomTask" { "room-task" } else { "task-chat" };
                let (column, waffle_status, stage, label) = match state {
                    "done" => {
                        completed_count += 1;
                        ("merged", "merged", "verified", "Done")
                    }
                    "blocked" => {
                        verifying_count += 1;
                        waiting_approvals += 1;
                        ("inProgress", "verifying", "needs-you", "Blocked")
                    }
                    _ => {
                        todo_count += 1;
                        ("todo", "todo", "queued", "Open")
                    }
                };
                bump_day(&mut daily, at, waffle_status);
                let card = json!({
                    "id": e.id,
                    "shortId": short_id,
                    "kind": e.kind,
                    "title": title,
                    "category": cat,
                    "stage": stage,
                    "statusLabel": label,
                    "agentId": e.text("agent"),
                    "agentName": if e.kind == "roomTask" { "Room task" } else { "Mercury" },
                    "agentFace": "orbit",
                    "steps": 0,
                    "at": at,
                    "cmd": cmd,
                    "cmdKey": e.id,
                });
                match column {
                    "todo" => todo_cards.push((at, card)),
                    "inProgress" => progress_cards.push((at, card)),
                    _ => merged_cards.push((at, card)),
                }
                waffle.push((
                    at,
                    json!({
                        "id": e.id,
                        "shortId": short_id,
                        "kind": e.kind,
                        "title": title,
                        "status": waffle_status,
                        "category": cat,
                        "agentName": if e.kind == "roomTask" { "Room task" } else { "Mercury" },
                        "at": at,
                        "cmd": cmd,
                        "cmdKey": e.id,
                    }),
                ));
            }
            "workflowProposal" if e.text("state") == "pending" => {
                verifying_count += 1;
                waiting_approvals += 1;
                let title = clip(e.text("name"), 92);
                let at = e.updated.max(e.created);
                let short_id = short_code("RUL", &e.id);
                progress_cards.push((
                    at,
                    json!({
                        "id": e.id,
                        "shortId": short_id,
                        "kind": "workflowProposal",
                        "title": if title.is_empty() { "Workflow proposal".to_string() } else { title },
                        "category": "Rule",
                        "stage": "needs-you",
                        "statusLabel": "Proposal",
                        "agentId": "",
                        "agentName": "Workflow",
                        "agentFace": "shield",
                        "steps": 0,
                        "at": at,
                        "cmd": "go",
                        "cmdKey": "canvas",
                    }),
                ));
            }
            "skill" => {
                skill_count += 1;
                rule_count += 1;
                layers.push(json!({
                    "id": e.id,
                    "layer": "Rules",
                    "name": e.text("name"),
                    "job": clip(e.text("description"), 72),
                    "signal": if e.text("scope") == "workspace" { "Workspace skill" } else { "Personal skill" },
                    "status": "Ready",
                    "cmd": "go",
                    "cmdKey": "marketplace/skills",
                }));
            }
            "schedule" => {
                schedule_count += 1;
                if e.has("enabled") {
                    rule_count += 1;
                }
                layers.push(json!({
                    "id": e.id,
                    "layer": "Intent",
                    "name": clip(e.text("name"), 44),
                    "job": clip(e.text("prompt"), 72),
                    "signal": if e.has("enabled") { "Scheduled" } else { "Paused" },
                    "status": if e.has("enabled") { "Active" } else { "Paused" },
                    "cmd": "schedule",
                    "cmdKey": e.id,
                }));
            }
            "source" => {
                source_count += 1;
                layers.push(json!({
                    "id": e.id,
                    "layer": "Codebase",
                    "name": clip(e.text("title"), 44),
                    "job": format!("Brain source ({})", e.text("type")),
                    "signal": if e.has("enabled") { "Indexed" } else { "Disabled" },
                    "status": if e.has("enabled") { "Ready" } else { "Paused" },
                    "cmd": "source",
                    "cmdKey": e.id,
                }));
            }
            "artifact" => {
                artifact_count += 1;
            }
            "knowledge" if e.text("state") == "approved" => {
                knowledge_count += 1;
                let area = if e.text("area").is_empty() { "General" } else { e.text("area") };
                *knowledge_areas.entry(area.to_string()).or_insert(0) += 1;
            }
            "room" => {
                room_count += 1;
                if !e.text("rules").trim().is_empty() {
                    rule_count += 1;
                }
                layers.push(json!({
                    "id": e.id,
                    "layer": "Intent",
                    "name": clip(e.text("name"), 44),
                    "job": "Multi-agent coordination room",
                    "signal": format!("{} agents", e.data.get("agents").and_then(Value::as_array).map_or(0, Vec::len)),
                    "status": "Active",
                    "cmd": "agent",
                    "cmdKey": e.id,
                }));
            }
            "site" => {
                site_count += 1;
                rule_count += 1;
                layers.push(json!({
                    "id": e.id,
                    "layer": "Proof",
                    "name": clip(e.text("url"), 44),
                    "job": "Watched site & health monitor",
                    "signal": "Monitor",
                    "status": "Ready",
                    "cmd": "go",
                    "cmdKey": "canvas",
                }));
            }
            _ => {}
        }
    }

    // Add active agents & custom rules into the stack inventory.
    for a in &active_agents {
        if !a.text("rules").trim().is_empty() {
            rule_count += 1;
        }
        let runs = run_counts.get(&a.id).copied().unwrap_or(0);
        let st = active_agent_ids.get(&a.id).copied().unwrap_or("Ready");
        layers.push(json!({
            "id": a.id,
            "layer": "Agents",
            "name": a.text("name"),
            "job": clip(if !a.text("title").is_empty() { a.text("title") } else { a.text("purpose") }, 72),
            "signal": format!("{runs} run{}", if runs == 1 { "" } else { "s" }),
            "status": st,
            "cmd": "agent",
            "cmdKey": a.id,
        }));
    }

    // Add Knowledge areas to Intent layer.
    for (area, count) in knowledge_areas {
        layers.push(json!({
            "id": format!("brain-{area}"),
            "layer": "Intent",
            "name": format!("Brain · {area}"),
            "job": "Approved organizational context",
            "signal": format!("{count} note{}", if count == 1 { "" } else { "s" }),
            "status": "Ready",
            "cmd": "go",
            "cmdKey": "brain",
        }));
    }

    // Add configured local folders to Codebase layer.
    let folder_count = ctx.config.folders.len() as u64;
    for name in ctx.config.folders.keys() {
        layers.push(json!({
            "id": format!("folder-{name}"),
            "layer": "Codebase",
            "name": name,
            "job": "Consented local repository / folder",
            "signal": "Local disk",
            "status": "Ready",
            "cmd": "go",
            "cmdKey": "brain",
        }));
    }

    // Add Proof & Rules core Mercury guardrails.
    layers.push(json!({
        "id": "proof-audit-record",
        "layer": "Proof",
        "name": "Tamper-evident Action Record",
        "job": "Hash-chained approvals, sends & file edits",
        "signal": format!("{} receipt{}", audit_entries.len(), if audit_entries.len() == 1 { "" } else { "s" }),
        "status": "Active",
        "cmd": "action-record",
        "cmdKey": "",
    }));
    if artifact_count > 0 {
        layers.push(json!({
            "id": "proof-artifacts",
            "layer": "Proof",
            "name": "Artifacts & Output Library",
            "job": "Saved pages, documents, code & proofs",
            "signal": format!("{artifact_count} file{}", if artifact_count == 1 { "" } else { "s" }),
            "status": "Ready",
            "cmd": "go",
            "cmdKey": "artifacts",
        }));
    }
    layers.push(json!({
        "id": "rules-enterprise-guard",
        "layer": "Rules",
        "name": "Mercury Policy & Privacy Firewall",
        "job": "Approval gates, SSRF guard & tenant isolation",
        "signal": format!("{} rule{}", rule_count.max(1), if rule_count.max(1) == 1 { "" } else { "s" }),
        "status": "Active",
        "cmd": "go",
        "cmdKey": "mind/enterprise",
    }));

    // Sort boards newest-first, waffle chronologically ascending.
    todo_cards.sort_by_key(|a| std::cmp::Reverse(a.0));
    progress_cards.sort_by_key(|a| std::cmp::Reverse(a.0));
    merged_cards.sort_by_key(|a| std::cmp::Reverse(a.0));
    waffle.sort_by_key(|a| a.0);

    let daily_series: Vec<Value> = daily
        .into_iter()
        .map(|(day, (completed, verifying, failed))| {
            json!({ "day": day, "completed": completed, "verifying": verifying, "failed": failed })
        })
        .collect();

    let role_defs = [
        ("lead", "Lead Planner", "Splits goals into scoped tickets and writes zero code"),
        ("builder", "Builder", "Implements one scoped change per run with clean diffs"),
        ("verifier", "Verifier", "Runs the real app, tests user flows, and records proof"),
        ("gardener", "Gardener", "Turns repeated mistakes into permanent lint rules & skills"),
    ];
    let factory_roles: Vec<Value> = role_defs
        .into_iter()
        .map(|(role, title, job)| {
            let found = active_agents.iter().copied().find(|a| matches_role(a, role));
            let runs = found.and_then(|a| run_counts.get(&a.id).copied()).unwrap_or(0);
            let status = found
                .and_then(|a| active_agent_ids.get(&a.id).copied())
                .unwrap_or(if found.is_some() { "Ready" } else { "Not hired" });
            json!({
                "role": role,
                "title": title,
                "job": job,
                "installed": found.is_some(),
                "agentId": found.map(|a| a.id.as_str()).unwrap_or(""),
                "agentName": found.map(|a| a.text("name")).unwrap_or(""),
                "runs": runs,
                "status": status,
            })
        })
        .collect();

    let total_terminal = completed_count + reverted_count;
    let revert_rate_pct = if total_terminal == 0 {
        0.0
    } else {
        ((reverted_count as f64 / total_terminal as f64) * 1000.0).round() / 10.0
    };

    Ok(json!({
        "workspace": {
            "id": ctx.wid,
            "name": ctx.name,
            "actor": ctx.actor,
            "members": members,
        },
        "summary": {
            "completed": completed_count,
            "verifying": verifying_count,
            "todo": todo_count,
            "reverted": reverted_count,
            "waitingApprovals": waiting_approvals,
            "contributors": active_agents.len() as u64 + members.max(0) as u64,
            "activeAgents": active_agents.len() as u64,
            "rules": rule_count,
            "skills": skill_count,
            "schedules": schedule_count,
            "folders": folder_count,
            "sources": source_count,
            "artifacts": artifact_count,
            "knowledge": knowledge_count,
            "rooms": room_count,
            "sites": site_count,
            "auditTotal": audit_entries.len() as u64,
            "revertRatePct": revert_rate_pct,
        },
        "daily": daily_series,
        "waffle": waffle.into_iter().rev().take(240).collect::<Vec<_>>().into_iter().rev().map(|(_, v)| v).collect::<Vec<_>>(),
        "board": {
            "todo": todo_cards.into_iter().take(60).map(|(_, v)| v).collect::<Vec<_>>(),
            "inProgress": progress_cards.into_iter().take(60).map(|(_, v)| v).collect::<Vec<_>>(),
            "merged": merged_cards.into_iter().take(80).map(|(_, v)| v).collect::<Vec<_>>(),
        },
        "layers": layers,
        "factoryRoles": factory_roles,
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crew_core::{Config, Ctx, Store, workspaces};
    use serde_json::json;

    use super::snapshot;

    fn test_store() -> (tempfile::TempDir, Arc<Store>) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("crew.sqlite"), Arc::new(Config::default())).unwrap();
        (dir, store)
    }

    #[test]
    fn empty_workspace_reports_honest_zero_counts_and_lead_role() {
        let (_dir, store) = test_store();
        let wid = store.write(|db| workspaces::create_workspace(db, &store.config, "alice@example.invalid", "Acme Factory")).unwrap();
        let snap = store
            .read(|db| {
                let ctx = Ctx::new(db, &wid, "alice@example.invalid", &store.config)?;
                snapshot(&ctx)
            })
            .unwrap();
        assert_eq!(snap["workspace"]["name"], "Acme Factory");
        assert_eq!(snap["summary"]["completed"], 0);
        assert_eq!(snap["summary"]["verifying"], 0);
        assert_eq!(snap["summary"]["reverted"], 0);
        assert_eq!(snap["summary"]["activeAgents"], 1);
        assert_eq!(snap["summary"]["contributors"], 2); // 1 member + 1 lead agent
        assert_eq!(snap["factoryRoles"][0]["role"], "lead");
        assert_eq!(snap["factoryRoles"][0]["installed"], true);
        assert_eq!(snap["factoryRoles"][1]["installed"], false);
        assert!(snap["waffle"].as_array().unwrap().is_empty());
    }

    #[test]
    fn snapshot_aggregates_real_runs_tasks_skills_and_isolates_workspaces() {
        let (_dir, store) = test_store();
        let (wid_a, wid_b) = store
            .write(|db| {
                let a = workspaces::create_workspace(db, &store.config, "alice@example.invalid", "Alpha")?;
                let b = workspaces::create_workspace(db, &store.config, "bob@example.invalid", "Beta")?;
                let ctx_a = Ctx::new(db, &a, "alice@example.invalid", &store.config)?;
                let builder = ctx_a.create(
                    "agent",
                    json!({"name": "Dango", "title": "Builder", "purpose": "Ships scoped code", "face": "badge", "rules": "No unwrap() in production."}),
                    "workspace",
                )?;
                ctx_a.create(
                    "job",
                    json!({"agent": builder.id, "agentName": "Dango", "prompt": "Fix login race condition", "status": "completed", "ended": 1_766_800_000_000_i64, "steps": [{"text": "done"}]}),
                    "private",
                )?;
                ctx_a.create(
                    "job",
                    json!({"agent": builder.id, "agentName": "Dango", "prompt": "Verify audit hash chain", "status": "waiting", "wait": "approval"}),
                    "private",
                )?;
                ctx_a.create(
                    "todo",
                    json!({"title": "Cut cold launch by 100 ms", "state": "open", "type": "todo"}),
                    "private",
                )?;
                ctx_a.create(
                    "skill",
                    json!({"name": "no-silent-errors", "description": "Check every error path", "scope": "workspace"}),
                    "workspace",
                )?;
                Ok((a, b))
            })
            .unwrap();

        let snap_a = store
            .read(|db| {
                let ctx = Ctx::new(db, &wid_a, "alice@example.invalid", &store.config)?;
                snapshot(&ctx)
            })
            .unwrap();
        assert_eq!(snap_a["summary"]["completed"], 1);
        assert_eq!(snap_a["summary"]["verifying"], 1);
        assert_eq!(snap_a["summary"]["waitingApprovals"], 1);
        assert_eq!(snap_a["summary"]["todo"], 1);
        assert_eq!(snap_a["summary"]["skills"], 1);
        assert!(snap_a["summary"]["rules"].as_u64().unwrap() >= 2);
        assert_eq!(snap_a["board"]["todo"].as_array().unwrap().len(), 1);
        assert_eq!(snap_a["board"]["inProgress"].as_array().unwrap().len(), 1);
        assert_eq!(snap_a["board"]["merged"].as_array().unwrap().len(), 1);
        assert_eq!(snap_a["waffle"].as_array().unwrap().len(), 3);
        assert_eq!(snap_a["factoryRoles"][1]["role"], "builder");
        assert_eq!(snap_a["factoryRoles"][1]["installed"], true);
        assert_eq!(snap_a["factoryRoles"][1]["agentName"], "Dango");

        // Workspace B (different actor & workspace) sees ZERO data from Workspace A.
        let snap_b = store
            .read(|db| {
                let ctx = Ctx::new(db, &wid_b, "bob@example.invalid", &store.config)?;
                snapshot(&ctx)
            })
            .unwrap();
        assert_eq!(snap_b["summary"]["completed"], 0);
        assert_eq!(snap_b["summary"]["todo"], 0);
        assert_eq!(snap_b["waffle"].as_array().unwrap().len(), 0);
        assert!(store.read(|db| Ctx::new(db, &wid_a, "bob@example.invalid", &store.config).map(|_| ())).is_err());
    }

    #[test]
    fn four_bot_factory_hire_payload_matches_crew_core_schema() {
        let (_dir, store) = test_store();
        let wid = store.write(|db| workspaces::create_workspace(db, &store.config, "alice@example.invalid", "Acme")).unwrap();
        for (name, title, face) in [
            ("Builder", "Software Factory · Builder", "badge"),
            ("Verifier", "Software Factory · Verifier", "shield"),
            ("Gardener", "Software Factory · Gardener", "bug"),
        ] {
            let payload = json!({
                "name": name,
                "title": title,
                "face": face,
                "purpose": format!("Runs {name} workflow"),
                "instructions": "Verify before reporting done.",
                "rules": "Never skip proof.",
                "model": "",
                "effort": "Medium",
                "permission": "Ask me first",
                "tools": ["Brain", "Attachments", "Artifacts", "Drafts", "Memory", "Delegation"],
                "template": ""
            });
            store
                .write(|db| {
                    let ctx = Ctx::new(db, &wid, "alice@example.invalid", &store.config)?;
                    crew_core::execute(&ctx, "agent.hire", payload)
                })
                .unwrap();
        }
        let snap = store
            .read(|db| {
                let ctx = Ctx::new(db, &wid, "alice@example.invalid", &store.config)?;
                snapshot(&ctx)
            })
            .unwrap();
        assert_eq!(snap["summary"]["activeAgents"], 4);
        assert!(snap["factoryRoles"].as_array().unwrap().iter().all(|r| r["installed"] == true));
    }
}
