//! Live workspace Software Factory telemetry: throughput, waffle matrix, 3-column board,
//! 5-layer capability stack, 4-role factory & coordination-room readiness, Mercury Second Brain
//! vault summary (strictly excluding locked note bodies/titles), and cryptographic WORM +
//! action-record governance posture.

use std::collections::{BTreeMap, HashMap};

use axum::extract::{Path, State};
use axum::routing::get;
use axum::{Json, Router};
use chrono::DateTime;
use crew_core::actions::{self, Check, Filter};
use crew_core::{Ctx, Entry, Result, attention, tenancy};
use guard::policy::Policy;
use serde_json::{Value, json};
use workspace_core::tenant::LOCAL_TENANT_ID;

use super::{CrewState, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new().route("/api/w/{wid}/factory", get(show))
}

async fn show(State(state): State<CrewState>, Path(wid): Path<String>) -> Reply {
    let tid = state.request_tenant_id();
    let actor = state.request_actor();
    let trace_id = state.request_trace_id();
    let wid_for_view = wid.clone();
    let mut snap = state.view(wid_for_view, snapshot).await?;

    // Enrich with authoritative tenant governance posture, cryptographic WORM + action-record
    // chain verification, and (in local desk mode only) Second Brain vault counts, Hindsight
    // Context Engine telemetry (strictly zero locked-note disclosure), and approved git repos.
    let extra = state
        .run(move |s| {
            let store = s.tenant_pool.store_for_tenant(&tid)?;
            let action_check = actions::verify(&store, &actor).ok();
            let worm_chain = tenancy::verify_audit_chain(&s.store, &tid).ok();
            let tenant_ctx = tenancy::resolve_tenant_context(&s.store, &tid, &actor, s.deployment_mode, &trace_id).ok();
            let tenant_rec = tenancy::get_tenant(&s.store, &tid).ok();
            let active_legal_holds = tenant_ctx
                .as_ref()
                .and_then(|tctx| tenancy::list_legal_holds(&s.store, tctx).ok())
                .map(|holds| holds.into_iter().filter(|h| h.released_at == 0).count())
                .unwrap_or(0);

            // The rule that is in force. Without a folder there is none to read, so nothing is said.
            let on_device_only = s.store.config.root().map(|root| guard::policy::on_device_only(Some(&root)));
            let mut vault_json = json!({
                "available": false,
                "unlockedNotes": 0,
                "lockedNotes": 0,
                "meetings": 0,
                "openTasks": 0,
                "doneTasks": 0,
                "automations": 0,
            });
            let mut context_engine = json!({
                "available": false,
                "engine": "unavailable",
                "indexedDocs": 0,
                "entityCount": 0,
                "observationCount": 0,
                "mentalModelCount": 0,
                "edgeCount": 0,
                "lastRecallMs": 0.0,
                "p50RecallMs": 0.0,
                "p95RecallMs": 0.0,
                "cacheHits": 0,
                "cacheMisses": 0,
                "totalRecalls": 0,
                "recentMs": [],
            });
            let mut repos_json: Vec<Value> = Vec::new();
            if tid == LOCAL_TENANT_ID
                && s.store.config.at_desk(&actor)
                && let Some(vault) = s.store.config.open_vault()
            {
                // Security Invariant #5: count locked notes ONLY — never emit locked titles or bodies.
                let notes = vault.load_notes();
                let locked_notes = notes.iter().filter(|n| n.locked).count();
                let unlocked_notes = notes.len().saturating_sub(locked_notes);
                let meetings = vault.load_meetings().len();
                let tasks = vault.load_tasks();
                let done_tasks = tasks.iter().filter(|t| t.status == "done").count();
                let open_tasks = tasks.iter().filter(|t| matches!(t.status.as_str(), "todo" | "in-progress")).count();
                let automations = vault.load_orbs().0.len();
                vault_json = json!({
                    "available": true,
                    "unlockedNotes": unlocked_notes,
                    "lockedNotes": locked_notes,
                    "meetings": meetings,
                    "openTasks": open_tasks,
                    "doneTasks": done_tasks,
                    "automations": automations,
                });

                // Hindsight Context Engine telemetry: NEVER include locked or agent-closed note counts.
                let metrics = vault.for_assistants().recall_metrics();
                let total_recalls = metrics.recent_ms.len() as u64;
                let mut ce = json!(metrics);
                if let Some(m) = ce.as_object_mut() {
                    m.insert("totalRecalls".into(), json!(total_recalls));
                }
                context_engine = ce;

                if !guard::policy::on_server() {
                    let policy = Policy::current(s.store.config.root().as_deref());
                    for (folder_name, folder_path) in &s.store.config.folders {
                        if policy.folder(folder_path).is_err() {
                            continue;
                        }
                        if let Some(repo) = workspace_core::inspect_repo(folder_path) {
                            let head_sha = repo
                                .recent_commits
                                .first()
                                .map(|c| c.sha.clone())
                                .unwrap_or_default();
                            repos_json.push(json!({
                                "name": folder_name,
                                "repoName": repo.name,
                                "path": repo.root,
                                "branch": repo.branch,
                                "headSha": head_sha,
                                "dirtyCount": repo.dirty_files.len(),
                                "symbolsCount": repo.symbols.len(),
                                "docsCount": repo.docs.len(),
                                "scannedFiles": repo.scanned_files,
                            }));
                        }
                    }
                }
            }

            let governance = json!({
                "deploymentMode": s.deployment_mode.as_str(),
                "tenantId": tid,
                "tenantSlug": tenant_rec.as_ref().map(|t| t.slug.as_str()).unwrap_or("local"),
                "isolationModel": tenant_rec.as_ref().map(|t| t.isolation_mode.as_str()).unwrap_or("pooled"),
                "activeLegalHolds": active_legal_holds,
                "onDeviceOnly": on_device_only,
                // Null when a check could not run. That is no proof.
                "wormAuditValid": worm_chain.as_ref().map(|c| c.valid),
                "wormAuditEvents": worm_chain.as_ref().map(|c| c.total_events).unwrap_or(0),
                "wormFailure": worm_chain.as_ref().and_then(|c| c.failure_reason.as_deref()).unwrap_or_default(),
                "wormHeadHash": worm_chain.as_ref().map(|c| c.head_hash.chars().take(12).collect::<String>()).unwrap_or_default(),
                "actionRecordValid": action_check.as_ref().and_then(proven),
                "actionRecordKeychainVerified": action_check.as_ref().map(|c| c.ok).unwrap_or(false),
                "actionRecordEntries": action_check.as_ref().map(|c| c.entries).unwrap_or(0),
                "actionRecordQuestions": action_check.as_ref()
                    .map(|c| c.confirm.iter().map(|asked| asked.text.as_str()).collect::<Vec<_>>())
                    .unwrap_or_default(),
                "actionRecordProblems": action_check.as_ref().map(|c| c.problems.clone()).unwrap_or_default(),
            });
            Ok((governance, vault_json, context_engine, repos_json))
        })
        .await?;

    if let Some(obj) = snap.as_object_mut() {
        let (governance, vault_json, context_engine, repos_json) = extra;
        if vault_json["available"] == true
            && let Some(layers) = obj.get_mut("layers").and_then(Value::as_array_mut)
        {
            let unlocked = vault_json["unlockedNotes"].as_u64().unwrap_or(0);
            let locked = vault_json["lockedNotes"].as_u64().unwrap_or(0);
            let meetings = vault_json["meetings"].as_u64().unwrap_or(0);
            let autos = vault_json["automations"].as_u64().unwrap_or(0);
            layers.push(json!({
                "id": "vault-notes",
                "layer": "Codebase",
                "name": "Mercury Second Brain Vault",
                "job": "Local markdown notes, backlinks & FTS5 search",
                "signal": format!("{unlocked} note{}{}", if unlocked == 1 { "" } else { "s" }, if locked > 0 { format!(" · {locked} locked") } else { String::new() }),
                "status": "Ready",
                "cmd": "go",
                "cmdKey": "mind/notes",
            }));
            if meetings > 0 {
                layers.push(json!({
                    "id": "vault-meetings",
                    "layer": "Intent",
                    "name": "Meetings & Decisions",
                    "job": "Local transcriptions, action items & follow-ups",
                    "signal": format!("{meetings} meeting{}", if meetings == 1 { "" } else { "s" }),
                    "status": "Ready",
                    "cmd": "go",
                    "cmdKey": "mind/meetings",
                }));
            }
            if autos > 0 {
                layers.push(json!({
                    "id": "vault-automations",
                    "layer": "Rules",
                    "name": "Vault Automations (Orbs)",
                    "job": "Local event & schedule automations over notes",
                    "signal": format!("{autos} automation{}", if autos == 1 { "" } else { "s" }),
                    "status": "Active",
                    "cmd": "go",
                    "cmdKey": "mind/automations",
                }));
            }
        }
        obj.insert("governance".into(), governance);
        obj.insert("vault".into(), vault_json);
        obj.insert("contextEngine".into(), context_engine);
        obj.insert("repos".into(), Value::Array(repos_json));
    }

    Ok(Json(snap))
}

/// Whether the record of actions is whole. `None` when it could not be read to its end: nobody would
/// notice missing entries then, so it is neither a proof nor an alarm.
fn proven(check: &Check) -> Option<bool> {
    if check.ok {
        return Some(true);
    }
    (!check.problems.is_empty() || !check.confirm.is_empty()).then_some(false)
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

/// The longest title a task may have, so a task is always shown with its whole title. The request of
/// a run can be longer. `factory.js` uses the same length.
const TITLE: usize = 180;

/// One line of at most `max` characters. A longer text ends after a whole word.
fn clip(text: &str, max: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((end, next)) = clean.char_indices().nth(max) else { return clean };
    let space = clean[..end + next.len_utf8()].rfind(' ').filter(|at| *at > end / 2);
    format!("{}…", &clean[..space.unwrap_or(end)])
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
    let mut rooms_list: Vec<&Entry> = Vec::new();
    let mut run_counts: HashMap<String, u64> = HashMap::new();
    let mut active_agent_ids: HashMap<String, &'static str> = HashMap::new();

    for e in &entries {
        if e.kind == "agent" {
            agent_map.insert(e.id.as_str(), e);
            if !e.has("archived") {
                active_agents.push(e);
            }
        } else if e.kind == "room" {
            rooms_list.push(e);
        }
    }

    let mut todo_cards: Vec<(i64, Value)> = Vec::new();
    let mut progress_cards: Vec<(i64, Value)> = Vec::new();
    let mut merged_cards: Vec<(i64, Value)> = Vec::new();
    let mut waffle: Vec<(i64, Value)> = Vec::new();
    let mut daily: BTreeMap<String, (u64, u64, u64)> = BTreeMap::new();

    let mut completed_count: u64 = 0;
    let mut verifying_count: u64 = 0;
    let mut building_count: u64 = 0;
    let mut verifying_stage_count: u64 = 0;
    let mut todo_count: u64 = 0;
    let mut reverted_count: u64 = 0;
    let mut waiting_approvals: u64 = 0;
    let mut rule_count: u64 = 0;
    let mut skill_count: u64 = 0;
    let mut schedule_count: u64 = 0;
    let mut source_count: u64 = 0;
    let mut artifact_count: u64 = 0;
    let mut knowledge_count: u64 = 0;
    let mut review_queue_count: u64 = 0;
    let mut stale_knowledge_count: u64 = 0;
    let mut room_count: u64 = 0;
    let mut site_count: u64 = 0;
    let mut cycle_mins: Vec<f64> = Vec::new();
    let mut citation_counts: HashMap<String, u64> = HashMap::new();
    let mut knowledge_index: HashMap<String, (String, String)> = HashMap::new();
    let stale_cutoff_ms = crew_core::now().saturating_sub(30_i64 * 86_400_000_i64);

    let mut knowledge_areas: BTreeMap<String, u64> = BTreeMap::new();
    let mut layers: Vec<Value> = Vec::new();

    for e in &entries {
        match e.kind.as_str() {
            "job" => {
                if let Some(cites) = e.data.get("citations").and_then(Value::as_array) {
                    for cite in cites {
                        if let Some(id) = cite.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                            *citation_counts.entry(id.to_string()).or_insert(0) += 1;
                        }
                    }
                }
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
                let title = clip(raw_title, TITLE);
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
                        building_count += 1;
                        active_agent_ids.insert(agent_id.to_string(), "Working");
                        ("inProgress", "verifying", "building", "Building")
                    }
                    "waiting" => {
                        verifying_count += 1;
                        verifying_stage_count += 1;
                        // Asked as the status bar asks it: a run can also wait for somebody else.
                        if attention::label(ctx, e)?.is_some() {
                            waiting_approvals += 1;
                            active_agent_ids.insert(agent_id.to_string(), "Needs you");
                            ("inProgress", "verifying", "needs-you", "Needs you")
                        } else {
                            ("inProgress", "verifying", "verifying", if wait == "sleep" { "Sleeping" } else { "Waiting" })
                        }
                    }
                    "completed" => {
                        completed_count += 1;
                        let ended = e.int("ended");
                        if ended > e.created && e.created > 0 {
                            cycle_mins.push((ended - e.created) as f64 / 60_000.0);
                        }
                        ("merged", "merged", "verified", "Done")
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
                    "version": e.version,
                    "isMine": e.owner == ctx.actor,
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
                let title = clip(e.text("title"), TITLE);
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
                        verifying_stage_count += 1;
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
                    "version": e.version,
                    "isMine": e.owner == ctx.actor,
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
                verifying_stage_count += 1;
                waiting_approvals += 1;
                let title = clip(e.text("name"), TITLE);
                let at = e.updated.max(e.created);
                let short_id = short_code("RUL", &e.id);
                progress_cards.push((
                    at,
                    json!({
                        "id": e.id,
                        "version": e.version,
                        "isMine": e.owner == ctx.actor,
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
            "knowledge" => {
                let state = e.text("state");
                let area = if e.text("area").is_empty() { "General" } else { e.text("area") };
                if state == "approved" {
                    knowledge_count += 1;
                    *knowledge_areas.entry(area.to_string()).or_insert(0) += 1;
                    knowledge_index.insert(e.id.clone(), (clip(e.text("title"), 72), area.to_string()));
                    if e.updated > 0 && e.updated < stale_cutoff_ms {
                        stale_knowledge_count += 1;
                    }
                } else if matches!(state, "pending" | "review") {
                    review_queue_count += 1;
                }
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

    layers.push(json!({
        "id": "proof-audit-record",
        "layer": "Proof",
        "name": "Tamper-evident Action Record",
        "job": "Hash-chained approvals, sends & file edits",
        "signal": format!("{} receipt{}", audit_entries.len(), if audit_entries.len() == 1 { "" } else { "s" }),
        "status": "Active",
        "cmd": "factory-proof",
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
        "signal": format!("{rule_count} rule{}", if rule_count == 1 { "" } else { "s" }),
        "status": "Active",
        "cmd": "go",
        "cmdKey": "mind/enterprise",
    }));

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

    let role_agent_ids: Vec<&str> = factory_roles
        .iter()
        .filter_map(|r| r["agentId"].as_str().filter(|id| !id.is_empty()))
        .collect();
    let factory_room = rooms_list
        .iter()
        .copied()
        .find(|r| {
            let name = r.text("name").to_lowercase();
            if name.contains("factory") {
                return true;
            }
            let members = r.strings("agents");
            role_agent_ids.len() >= 3 && role_agent_ids.iter().filter(|id| members.iter().any(|m| m == *id)).count() >= 3
        });
    let factory_room_json = match factory_room {
        Some(r) => json!({
            "exists": true,
            "roomId": r.id,
            "roomName": r.text("name"),
            "agentCount": r.strings("agents").len(),
            "hasRules": !r.text("rules").trim().is_empty(),
        }),
        None => json!({
            "exists": false,
            "roomId": "",
            "roomName": "",
            "agentCount": 0,
            "hasRules": false,
        }),
    };

    let recent_receipts: Vec<Value> = audit_entries
        .iter()
        .take(12)
        .map(|row| {
            let chain = row["chain"].as_str().unwrap_or("");
            json!({
                "seq": row["seq"],
                "at": row["at"],
                "kind": row["kind"],
                "agent": row["agent"],
                "destination": row["destination"],
                "decision": row["decision"],
                "outcome": row["outcome"],
                "chainPrefix": chain.chars().take(12).collect::<String>(),
            })
        })
        .collect();

    let total_terminal = completed_count + reverted_count;
    let revert_rate_pct = if total_terminal == 0 {
        0.0
    } else {
        ((reverted_count as f64 / total_terminal as f64) * 1000.0).round() / 10.0
    };

    let intent_count = knowledge_count + source_count + room_count;
    let total_work = todo_count + building_count + verifying_stage_count + completed_count + reverted_count;
    let pct = |num: u64, den: u64| -> Value {
        if den == 0 {
            Value::Null
        } else {
            let ratio = ((num.min(den) as f64 / den as f64) * 1000.0).round() / 10.0;
            json!(ratio)
        }
    };
    let active_plus_shipped = building_count + verifying_stage_count + completed_count;
    let verified_plus_shipped = verifying_stage_count + completed_count;
    let bottleneck_stage = [
        ("queued", todo_count),
        ("building", building_count),
        ("verifying", verifying_stage_count),
    ]
    .into_iter()
    .filter(|(_, c)| *c > 0)
    // The last of equals wins here, and the first of equals on the page.
    .rev()
    .max_by_key(|(_, c)| *c)
    .map(|(id, _)| id);

    cycle_mins.sort_by(|a, b| a.total_cmp(b));
    let median_cycle_mins: Option<f64> = if cycle_mins.is_empty() {
        None
    } else {
        let mid = cycle_mins.len() / 2;
        let med = if cycle_mins.len() % 2 == 1 {
            cycle_mins[mid]
        } else {
            (cycle_mins[mid - 1] + cycle_mins[mid]) / 2.0
        };
        Some((med * 10.0).round() / 10.0)
    };

    let mut cited_list: Vec<(u64, String, String, String)> = citation_counts
        .into_iter()
        .filter_map(|(id, count)| {
            knowledge_index
                .get(&id)
                .map(|(title, area)| (count, id, title.clone(), area.clone()))
        })
        .collect();
    cited_list.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(&b.2)));
    let most_cited: Vec<Value> = cited_list
        .into_iter()
        .take(5)
        .map(|(citations, id, title, area)| {
            json!({
                "id": id,
                "title": title,
                "area": area,
                "citations": citations,
            })
        })
        .collect();

    Ok(json!({
        "workspace": {
            "id": ctx.wid,
            "name": ctx.name,
            "actor": ctx.actor,
            "role": ctx.role,
            "admin": ctx.admin,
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
        "pipeline": {
            "stages": [
                { "id": "intent", "label": "Intent & Brain", "count": intent_count, "conversionPct": pct(total_work, intent_count.max(total_work)) },
                { "id": "queued", "label": "Queued", "count": todo_count, "conversionPct": pct(active_plus_shipped, total_work) },
                { "id": "building", "label": "Building", "count": building_count, "conversionPct": pct(verified_plus_shipped, active_plus_shipped) },
                { "id": "verifying", "label": "Waiting", "count": verifying_stage_count, "conversionPct": pct(completed_count, verified_plus_shipped + reverted_count) },
                { "id": "shipped", "label": "Shipped", "count": completed_count, "conversionPct": pct(completed_count, completed_count + reverted_count) },
            ],
            "medianCycleMins": median_cycle_mins,
            "activeSlots": building_count,
            "maxSlots": 3,
            "bottleneckStage": bottleneck_stage,
        },
        "knowledgeImpact": {
            "mostCited": most_cited,
            "reviewQueueCount": review_queue_count,
            "staleCount": stale_knowledge_count,
            "approvedCount": knowledge_count,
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
        "factoryRoom": factory_room_json,
        "recentReceipts": recent_receipts,
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crew_core::actions::{self, Check};
    use crew_core::{Config, Ctx, Store, workspaces};
    use serde_json::json;

    use super::{proven, snapshot};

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
        assert_eq!(snap["summary"]["contributors"], 2);
        assert_eq!(snap["factoryRoles"][0]["role"], "lead");
        assert_eq!(snap["factoryRoles"][0]["installed"], true);
        assert_eq!(snap["factoryRoles"][1]["installed"], false);
        assert_eq!(snap["factoryRoom"]["exists"], false);
        assert!(snap["waffle"].as_array().unwrap().is_empty());
        let guard = snap["layers"].as_array().unwrap().iter().find(|row| row["id"] == "rules-enterprise-guard").unwrap();
        assert_eq!((&snap["summary"]["rules"], &guard["signal"]), (&json!(0), &json!("0 rules")));
    }

    #[test]
    fn tasks_keep_their_whole_title_and_a_long_request_ends_after_a_whole_word() {
        let (_dir, store) = test_store();
        let title = ["Compare the offers"; 8].join(" and ");
        assert!((161..=180).contains(&title.len()), "{}", title.len());
        let wid = store
            .write(|db| {
                let wid = workspaces::create_workspace(db, &store.config, "alice@example.invalid", "Alpha")?;
                let ctx = Ctx::new(db, &wid, "alice@example.invalid", &store.config)?;
                ctx.create("todo", json!({"title": title, "state": "open", "type": "todo"}), "private")?;
                ctx.create("job", json!({"prompt": "Summarise the meeting ".repeat(20), "status": "queued"}), "private")?;
                Ok(wid)
            })
            .unwrap();
        let snap = store.read(|db| snapshot(&Ctx::new(db, &wid, "alice@example.invalid", &store.config)?)).unwrap();
        let shown = |kind: &str| {
            let cards = snap["board"]["todo"].as_array().unwrap();
            cards.iter().find(|card| card["kind"] == kind).unwrap()["title"].as_str().unwrap().to_string()
        };
        assert_eq!(shown("todo"), title);
        assert!(shown("job").ends_with(" the meeting…") && shown("job").chars().count() > 150, "{}", shown("job"));
    }

    /// A record that could not be read to its end is no proof. It is no alarm either.
    #[test]
    fn a_record_is_proven_only_by_a_whole_check_without_a_question() {
        let (_dir, store) = test_store();
        let clean = actions::verify(&store, "alice@example.invalid").unwrap();
        assert_eq!(proven(&clean), Some(true));
        assert_eq!(proven(&Check { ok: false, unchecked: true, ..clean }), None);
        let clean = actions::verify(&store, "alice@example.invalid").unwrap();
        let changed = vec!["Entry 1 was changed.".to_string()];
        assert_eq!(proven(&Check { ok: false, unchecked: true, problems: changed, ..clean }), Some(false));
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
        // One is queued and one waits. The page names the first of equals, so the server does too.
        assert_eq!(snap_a["pipeline"]["bottleneckStage"], "queued");
        assert!(snap_a["summary"]["rules"].as_u64().unwrap() >= 2);
        assert_eq!(snap_a["board"]["todo"].as_array().unwrap().len(), 1);
        assert_eq!(snap_a["board"]["todo"][0]["isMine"], true);
        assert_eq!(snap_a["board"]["inProgress"].as_array().unwrap().len(), 1);
        assert_eq!(snap_a["board"]["merged"].as_array().unwrap().len(), 1);
        assert_eq!(snap_a["waffle"].as_array().unwrap().len(), 3);
        assert_eq!(snap_a["factoryRoles"][1]["role"], "builder");
        assert_eq!(snap_a["factoryRoles"][1]["installed"], true);
        assert_eq!(snap_a["factoryRoles"][1]["agentName"], "Dango");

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
    fn four_bot_factory_hire_and_room_payloads_match_crew_core_schema() {
        let (_dir, store) = test_store();
        let wid = store.write(|db| workspaces::create_workspace(db, &store.config, "alice@example.invalid", "Acme")).unwrap();
        let lead_id = store
            .read(|db| {
                let ctx = Ctx::new(db, &wid, "alice@example.invalid", &store.config)?;
                Ok(ctx.all("agent")?.into_iter().find(|a| a.has("lead")).unwrap().id)
            })
            .unwrap();
        let mut agent_ids = vec![lead_id.clone()];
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
            let made = store
                .write(|db| {
                    let ctx = Ctx::new(db, &wid, "alice@example.invalid", &store.config)?;
                    crew_core::execute(&ctx, "agent.hire", payload)
                })
                .unwrap();
            agent_ids.push(made["id"].as_str().unwrap().to_string());
        }
        store
            .write(|db| {
                let ctx = Ctx::new(db, &wid, "alice@example.invalid", &store.config)?;
                crew_core::execute(
                    &ctx,
                    "room.save",
                    json!({
                        "name": "Software Factory",
                        "agents": agent_ids,
                        "lead": lead_id,
                        "members": [],
                        "shared": false,
                        "shareAgents": [],
                        "plan": "",
                        "permission": "Ask me first",
                        "goal": "Ship verified, regression-tested changes with explicit proof before merge.",
                        "rules": "Lead splits goals and writes zero code. Builder ships one ticket per run. Verifier runs the live app and records proof. Gardener turns repeated defects into checks."
                    }),
                )
            })
            .unwrap();
        let snap = store
            .read(|db| {
                let ctx = Ctx::new(db, &wid, "alice@example.invalid", &store.config)?;
                snapshot(&ctx)
            })
            .unwrap();
        assert_eq!(snap["summary"]["activeAgents"], 4);
        assert!(snap["factoryRoles"].as_array().unwrap().iter().all(|r| r["installed"] == true));
        assert_eq!(snap["factoryRoom"]["exists"], true);
        assert_eq!(snap["factoryRoom"]["roomName"], "Software Factory");
        assert_eq!(snap["factoryRoom"]["agentCount"], 4);
        assert_eq!(snap["factoryRoom"]["hasRules"], true);
    }
}
