//! End-to-end HTTP integration tests for the Enterprise Software Factory (`GET /api/w/{wid}/factory`),
//! covering fail-closed auth & DNS-rebinding defense, full 4-bot + coordination-room + ticket lifecycle,
//! multi-user same-workspace private isolation, cross-workspace access denial, cryptographic WORM
//! audit chain reporting, and AES-256-GCM locked-note privacy (Security Invariant #5).

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use crew_core::Config;
use serde_json::json;
use workspace_core::privacy::{PrivacySettings, load_privacy_settings, remember_cloud_yes, save_privacy_settings};

use crate::case::{Case, OTHER, OWNER, TOKEN};

#[tokio::test]
async fn factory_endpoint_enforces_auth_and_host_rebinding_defense() {
    let case = Case::new();
    let (me, wid) = case.studio().await;

    // Unauthenticated request without launch token / session cookie -> 401.
    let unauth = me.http.get(format!("{}/api/w/{wid}/factory", me.base)).send().await.unwrap();
    assert_eq!(unauth.status().as_u16(), 401);

    // DNS-rebinding attack with non-loopback Host header (even with valid bearer token) -> 403.
    let rebind = me
        .http
        .get(format!("{}/api/w/{wid}/factory", me.base))
        .bearer_auth(TOKEN)
        .header("x-mercury", "local")
        .header("host", "evil.example.com")
        .send()
        .await
        .unwrap();
    assert_eq!(rebind.status().as_u16(), 403);
}

#[tokio::test]
async fn factory_full_end_to_end_lifecycle_hires_4_bots_creates_room_and_completes_tickets() {
    let case = Case::new();
    let (me, wid) = case.studio().await;

    // 1. Fresh workspace reports honest zero counts and valid governance/WORM chain.
    let initial = me.get(&format!("/api/w/{wid}/factory")).await;
    assert_eq!(initial["summary"]["completed"], 0);
    assert_eq!(initial["summary"]["todo"], 0);
    assert_eq!(initial["summary"]["activeAgents"], 1);
    assert_eq!(initial["factoryRoles"][0]["installed"], true);
    assert_eq!(initial["factoryRoles"][1]["installed"], false);
    assert_eq!(initial["factoryRoom"]["exists"], false);
    assert_eq!(initial["governance"]["wormAuditValid"], true);
    assert_eq!(initial["governance"]["actionRecordValid"], true);
    assert_eq!(initial["governance"]["activeLegalHolds"], 0);

    // Verify live cryptographic WORM & Action Record endpoints used by Factory Proof modal.
    let worm = me.get("/api/enterprise/audit/verify").await;
    assert_eq!(worm["ok"], true);
    assert_eq!(worm["verification"]["valid"], true);
    let act_verify = me.post("/api/actions/verify", json!({})).await;
    assert_eq!(act_verify["problems"].as_array().unwrap().len(), 0);

    // 2. Hire Builder, Verifier, and Gardener via real HTTP agent.hire endpoint.
    let lead_id = initial["factoryRoles"][0]["agentId"].as_str().unwrap().to_string();
    let mut room_agents = vec![lead_id.clone()];
    for (name, title, face) in [
        ("Builder", "Software Factory · Builder", "badge"),
        ("Verifier", "Software Factory · Verifier", "shield"),
        ("Gardener", "Software Factory · Gardener", "bug"),
    ] {
        let hired = me
            .act(
                &wid,
                "agent.hire",
                json!({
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
                }),
            )
            .await;
        room_agents.push(hired["id"].as_str().unwrap().to_string());
    }

    // 3. Create the shared Software Factory coordination room via real HTTP room.save.
    let room = me
        .act(
            &wid,
            "room.save",
            json!({
                "name": "Software Factory",
                "agents": room_agents,
                "lead": lead_id,
                "members": [],
                "shared": false,
                "shareAgents": [],
                "plan": "",
                "permission": "Ask me first",
                "goal": "Ship verified, regression-tested changes with explicit proof.",
                "rules": "No proof, no merge."
            }),
        )
        .await;
    assert!(room["id"].as_str().is_some_and(|s| !s.is_empty()));

    // 4. Create a ticket, confirm Todo -> mark Done -> confirm Completed + daily bar + waffle merged -> Reopen!
    let created = me
        .act(
            &wid,
            "todo.create",
            json!({
                "title": "Verify end-to-end WORM proof chain",
                "text": "Run real HTTP check and verify hash chain.",
                "due": "",
                "zone": "UTC"
            }),
        )
        .await;
    let todo_id = created["id"].as_str().unwrap().to_string();
    let todo_ver = created["version"].as_i64().unwrap();

    let after_create = me.get(&format!("/api/w/{wid}/factory")).await;
    assert_eq!(after_create["summary"]["activeAgents"], 4);
    assert_eq!(after_create["summary"]["todo"], 1);
    assert_eq!(after_create["summary"]["completed"], 0);
    assert_eq!(after_create["factoryRoom"]["exists"], true);
    assert_eq!(after_create["factoryRoom"]["agentCount"], 4);
    assert_eq!(after_create["board"]["todo"][0]["id"], todo_id);
    assert_eq!(after_create["board"]["todo"][0]["version"], todo_ver);
    assert_eq!(after_create["daily"].as_array().unwrap().len(), 0, "queued-only day must not create a bar");

    // Mark ticket done via real HTTP todo.decide.
    let completed = me
        .act(
            &wid,
            "todo.decide",
            json!({ "id": todo_id, "version": todo_ver, "choice": "done", "zone": "UTC" }),
        )
        .await;
    let done_ver = completed["version"].as_i64().unwrap();

    let after_done = me.get(&format!("/api/w/{wid}/factory")).await;
    assert_eq!(after_done["summary"]["todo"], 0);
    assert_eq!(after_done["summary"]["completed"], 1);
    assert_eq!(after_done["board"]["merged"][0]["id"], todo_id);
    assert_eq!(after_done["waffle"][0]["status"], "merged");
    assert_eq!(after_done["daily"].as_array().unwrap().len(), 1);
    assert_eq!(after_done["daily"][0]["completed"], 1);

    // Reopen ticket via real HTTP todo.decide restore.
    me.act(
        &wid,
        "todo.decide",
        json!({ "id": todo_id, "version": done_ver, "choice": "restore", "zone": "UTC" }),
    )
    .await;
    let after_reopen = me.get(&format!("/api/w/{wid}/factory")).await;
    assert_eq!(after_reopen["summary"]["todo"], 1);
    assert_eq!(after_reopen["summary"]["completed"], 0);
    assert_eq!(after_reopen["board"]["todo"][0]["id"], todo_id);
}

/// Every word about work and protection is known. Nothing here is checked, so nothing is called verified.
#[tokio::test]
async fn factory_says_only_what_is_known_about_work_and_protection() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    for (prompt, status, wait) in [
        ("Write the summary", "completed", ""),
        ("Send the reply", "waiting", "draft"),
        ("Look again tomorrow", "waiting", "sleep"),
    ] {
        case.seed(&wid, OWNER, "job", json!({"prompt": prompt, "status": status, "wait": wait}), "private");
    }
    let page = me.get(&format!("/api/w/{wid}/factory")).await;
    let label = |prompt: &str| {
        let cards = ["inProgress", "merged"].map(|column| page["board"][column].as_array().unwrap().clone()).concat();
        cards.iter().find(|card| card["title"] == prompt).unwrap()["statusLabel"].clone()
    };
    assert_eq!(label("Write the summary"), "Done");
    assert_eq!(label("Send the reply"), "Needs you");
    assert_eq!(label("Look again tomorrow"), "Sleeping");
    assert_eq!(page["summary"]["waitingApprovals"], 1, "a sleeping task asks nobody for anything");
    assert_eq!(page["pipeline"]["stages"][3]["label"], "Waiting");
    // No folder is open, so nobody knows yet whether words may go to a cloud model.
    assert_eq!(page["governance"]["onDeviceOnly"], serde_json::Value::Null);

    // With a folder it is the rule that is really in force, not a hopeful default.
    let vault = workspace_core::WorkspaceVault::open_or_init(case.folder().join("vault"), "Notes").unwrap();
    for (mode, only) in [("on_device_only", true), ("cloud_enabled", false)] {
        let settings = PrivacySettings { model_mode: mode.into(), ..load_privacy_settings(vault.root()) };
        save_privacy_settings(vault.root(), settings).unwrap();
        remember_cloud_yes(vault.root(), !only).unwrap();
        let open = Config {
            vault: Some(vault.root().into()),
            notebook: Some(Arc::new(RwLock::new(vault.clone()))),
            ..crate::case::config(OWNER)
        };
        let me = case.serve_with(open, 0, None).await;
        let page = me.get(&format!("/api/w/{wid}/factory")).await;
        assert_eq!(page["governance"]["onDeviceOnly"], only, "{mode}");
        me.state.close();
    }
}

/// The status bar counts a run only for the one who decides, and so does this page.
#[tokio::test]
async fn factory_says_needs_you_only_to_the_person_who_decides() {
    let case = Case::new();
    let (owner, wid) = case.studio().await;
    let member = case.serve(OTHER).await;
    owner.join(&wid, &member, "member").await;
    let run = json!({"prompt": "Publish the page", "status": "waiting", "wait": "approval"});
    case.seed(&wid, OTHER, "job", run, "workspace");
    for (who, label, asked) in [(&member, "Needs you", 1), (&owner, "Waiting", 0)] {
        let page = who.get(&format!("/api/w/{wid}/factory")).await;
        assert_eq!(page["board"]["inProgress"][0]["statusLabel"], label);
        assert_eq!(page["summary"]["waitingApprovals"], asked, "{label}");
    }
}

#[tokio::test]
async fn factory_isolates_private_work_between_members_and_blocks_outsiders() {
    let case = Case::new();
    let (owner, wid) = case.studio().await;
    let outsider = case.serve(OTHER).await;

    // Authenticated outsider cannot read Owner's workspace factory before invitation -> 403/404.
    let denied = outsider.try_get(&format!("/api/w/{wid}/factory")).await;
    assert!(
        matches!(denied.status().as_u16(), 403 | 404),
        "expected 403/404 for outsider, got {}",
        denied.status()
    );

    // Invite OTHER as member and have OTHER join the same workspace.
    owner.join(&wid, &outsider, "member").await;

    // Owner creates a private ticket containing sensitive text.
    owner
        .act(
            &wid,
            "todo.create",
            json!({"title": "SECRET-OWNER-BOARD-TICKET", "text": "Executive salary review", "due": "", "zone": "UTC"}),
        )
        .await;

    let owner_view = owner.get(&format!("/api/w/{wid}/factory")).await;
    assert_eq!(owner_view["summary"]["todo"], 1);
    assert!(owner_view.to_string().contains("SECRET-OWNER-BOARD-TICKET"));

    // Member in the SAME workspace must NEVER see Owner's private ticket.
    let member_view = outsider.get(&format!("/api/w/{wid}/factory")).await;
    assert_eq!(member_view["summary"]["todo"], 0);
    assert!(!member_view.to_string().contains("SECRET-OWNER-BOARD-TICKET"));
    assert!(!member_view.to_string().contains("Executive salary review"));
}

#[tokio::test]
async fn factory_exposes_vault_counts_without_ever_leaking_locked_note_titles_or_bodies() {
    let case = Case::new();
    let vault_dir = case.folder().join("vault");
    let vault = workspace_core::WorkspaceVault::open_or_init(&vault_dir, "Bank Vault").unwrap();
    let initial_unlocked = vault.load_notes().iter().filter(|n| !n.locked).count();
    vault
        .save_note(workspace_core::NoteEdit {
            title: Some("Public Runbook".into()),
            body: Some("Standard deployment checklist.".into()),
            ..Default::default()
        })
        .unwrap();
    let secret_note = vault
        .save_note(workspace_core::NoteEdit {
            title: Some("TOP-SECRET-MERGER-TITLE".into()),
            body: Some("CONFIDENTIAL-MERGER-PRICE-999M".into()),
            ..Default::default()
        })
        .unwrap();
    vault.lock_note(&secret_note.id, "bank-grade-passphrase-2026!").unwrap();

    let cfg = Config {
        models: RwLock::new(vec!["Local tools".into()]),
        user: OWNER.into(),
        vault: Some(PathBuf::from(&vault_dir)),
        notebook: Some(Arc::new(RwLock::new(vault))),
        ..Config::default()
    };
    let me = case.serve_with(cfg, 0, None).await;
    let made = me.post("/api/workspaces", json!({"name": "Bank Factory"})).await;
    let wid = made["id"].as_str().unwrap();

    let snap = me.get(&format!("/api/w/{wid}/factory")).await;
    assert_eq!(snap["vault"]["available"], true);
    assert_eq!(snap["vault"]["unlockedNotes"].as_u64().unwrap(), (initial_unlocked + 1) as u64);
    assert_eq!(snap["vault"]["lockedNotes"], 1);
    assert_eq!(snap["governance"]["onDeviceOnly"], true);

    let serialized = snap.to_string();
    assert!(!serialized.contains("TOP-SECRET-MERGER-TITLE"), "locked note title leaked into factory API!");
    assert!(!serialized.contains("CONFIDENTIAL-MERGER-PRICE-999M"), "locked note body leaked into factory API!");
}

#[tokio::test]
async fn workspace_delta_endpoint_returns_only_changed_authorized_entries_and_blocks_outsiders() {
    let case = Case::new();
    let (owner, wid) = case.studio().await;
    let outsider = case.serve(OTHER).await;

    // 1. Outsider is rejected (403/404) before joining.
    let denied = outsider.try_get(&format!("/api/w/{wid}/delta?since=1")).await;
    assert!(
        matches!(denied.status().as_u16(), 403 | 404),
        "expected 403/404 for outsider on delta, got {}",
        denied.status()
    );

    // 2. since=0 returns full snapshot payload.
    let full = owner.get(&format!("/api/w/{wid}/delta?since=0")).await;
    assert_eq!(full["full"], true, "since=0 must return full workspace: {full}");
    let rev1 = full["workspace"]["revision"].as_i64().unwrap();
    let initial_ids: Vec<String> = full["workspace"]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["id"].as_str().map(String::from))
        .collect();

    // 3. Unchanged revision returns incremental delta with 0 upserted entries.
    let noop = owner.get(&format!("/api/w/{wid}/delta?since={rev1}")).await;
    assert_eq!(noop["full"], false, "unchanged rev should return full: false: {noop}");
    assert_eq!(noop["revision"], rev1);
    assert_eq!(noop["upserted"].as_array().unwrap().len(), 0);
    assert_eq!(noop["ids"].as_array().unwrap().len(), initial_ids.len());

    // 4. Mutate one ticket -> incremental delta returns ONLY the changed entry (not the whole workspace).
    let created = owner
        .act(
            &wid,
            "todo.create",
            json!({"title": "Delta Sync Smoke Ticket", "text": "Only this entry should stream.", "due": "", "zone": "UTC"}),
        )
        .await;
    let todo_id = created["id"].as_str().unwrap().to_string();

    let delta = owner.get(&format!("/api/w/{wid}/delta?since={rev1}")).await;
    assert_eq!(delta["full"], false, "incremental mutation should return delta: {delta}");
    let rev2 = delta["revision"].as_i64().unwrap();
    assert!(rev2 > rev1);
    let upserted = delta["upserted"].as_array().unwrap();
    assert!(
        upserted.iter().any(|e| e["id"].as_str() == Some(todo_id.as_str())),
        "new todo must appear in upserted: {upserted:?}"
    );
    assert!(
        upserted.len() < initial_ids.len() + 1,
        "delta must not re-send unchanged workspace entries: upserted={} total={}",
        upserted.len(),
        initial_ids.len() + 1
    );
    assert!(
        delta["ids"].as_array().unwrap().iter().any(|id| id.as_str() == Some(todo_id.as_str())),
        "new todo id must appear in visible ids list"
    );

    // 5. Same-workspace member NEVER receives owner's private ticket in delta `ids` or `upserted`.
    owner.join(&wid, &outsider, "member").await;
    let member_full = outsider.get(&format!("/api/w/{wid}/delta?since=0")).await;
    let mrev = member_full["workspace"]["revision"].as_i64().unwrap();
    owner
        .act(
            &wid,
            "todo.create",
            json!({"title": "OWNER-PRIVATE-DELTA-SECRET", "text": "Never visible to member", "due": "", "zone": "UTC"}),
        )
        .await;
    let member_delta = outsider.get(&format!("/api/w/{wid}/delta?since={mrev}")).await;
    let text = member_delta.to_string();
    assert!(!text.contains("OWNER-PRIVATE-DELTA-SECRET"), "private entry leaked into member delta: {text}");
}

#[tokio::test]
async fn context_pack_and_reflect_endpoints_enforce_auth_isolation_and_clamping() {
    let case = Case::new();
    let vault_dir = case.folder().join("vault");
    let vault = workspace_core::WorkspaceVault::open_or_init(&vault_dir, "Context Vault").unwrap();
    vault
        .save_note(workspace_core::NoteEdit {
            title: Some("ADR-088 Zero-Copy IPC".into()),
            body: Some("Decision: Mercury IPC uses bounded ring buffers for sub-millisecond transport.".into()),
            tags: Some(vec!["engineering".into()]),
            ..Default::default()
        })
        .unwrap();
    let secret = vault
        .save_note(workspace_core::NoteEdit {
            title: Some("Locked CFO Forecast".into()),
            body: Some("Confidential CFO projection 88776655.".into()),
            ..Default::default()
        })
        .unwrap();
    vault.lock_note(&secret.id, "strong-passphrase-2026!").unwrap();

    let cfg = Config {
        models: RwLock::new(vec!["Local tools".into()]),
        user: OWNER.into(),
        vault: Some(PathBuf::from(&vault_dir)),
        notebook: Some(Arc::new(RwLock::new(vault))),
        ..Config::default()
    };
    let owner = case.serve_with(cfg, 0, None).await;
    let made = owner.post("/api/workspaces", json!({"name": "Context WS"})).await;
    let wid = made["id"].as_str().unwrap();

    owner
        .act(
            wid,
            "brain.add",
            json!({
                "scope": "workspace",
                "area": "Playbooks",
                "title": "IPC Latency Budget",
                "text": "Rule: Mercury IPC p95 must stay under 5 ms."
            }),
        )
        .await;

    // 1. Unauthenticated request -> 401.
    let unauth = owner
        .http
        .post(format!("{}/api/w/{wid}/context/pack", owner.base))
        .json(&json!({"query": "IPC"}))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status().as_u16(), 401);

    // 2. Outsider -> 403/404.
    let outsider = case.serve(OTHER).await;
    let denied = outsider
        .http
        .post(format!("{}/api/w/{wid}/context/pack", outsider.base))
        .bearer_auth(TOKEN)
        .header("x-mercury", "local")
        .json(&json!({"query": "IPC"}))
        .send()
        .await
        .unwrap();
    assert!(matches!(denied.status().as_u16(), 403 | 404));

    // 3. Authorized workspace context/pack clamps extreme tokenBudget and excludes locked notes.
    let pack = owner
        .post(
            &format!("/api/w/{wid}/context/pack"),
            json!({"query": "Mercury IPC", "tokenBudget": 999_999, "maxItems": 999, "format": "xml"}),
        )
        .await;
    let pack_str = pack.to_string();
    assert!(pack_str.contains("ADR-088 Zero-Copy IPC"), "expected vault ADR in pack: {pack_str}");
    assert!(pack_str.contains("IPC Latency Budget"), "expected Brain rule in pack: {pack_str}");
    assert!(pack["tokenBudget"].as_u64().unwrap() <= 16_000, "tokenBudget was not clamped: {pack}");
    assert!(!pack_str.contains("88776655") && !pack_str.contains("Locked CFO Forecast"), "locked note leaked: {pack_str}");

    // 4. Authorized workspace context/reflect synthesizes cited brief cleanly.
    let brief = owner
        .post(
            &format!("/api/w/{wid}/context/reflect"),
            json!({"topic": "Mercury IPC", "tokenBudget": 2000, "format": "markdown"}),
        )
        .await;
    let brief_str = brief.to_string();
    assert!(brief_str.contains("ADR-088 Zero-Copy IPC"), "expected ADR in reflect brief: {brief_str}");
    assert!(!brief_str.contains("88776655") && !brief_str.contains("Locked CFO Forecast"), "locked note leaked in reflect: {brief_str}");
}

#[tokio::test]
async fn factory_returns_5_stage_pipeline_knowledge_impact_repos_and_context_engine() {
    let case = Case::new();
    let vault_dir = case.folder().join("vault");
    let vault = workspace_core::WorkspaceVault::open_or_init(&vault_dir, "Factory Vault").unwrap();
    vault
        .save_note(workspace_core::NoteEdit {
            title: Some("ADR-091 Pipeline Architecture".into()),
            body: Some("Decision: Software Factory tracks 5 stages end-to-end.".into()),
            ..Default::default()
        })
        .unwrap();
    let secret = vault
        .save_note(workspace_core::NoteEdit {
            title: Some("Locked Salary Matrix".into()),
            body: Some("Confidential locked salary 44332211.".into()),
            ..Default::default()
        })
        .unwrap();
    vault.lock_note(&secret.id, "factory-passphrase-2026!").unwrap();

    // Initialize a real temporary git repo and register it as an approved folder.
    let repo_dir = case.folder().join("demo-repo");
    std::fs::create_dir_all(repo_dir.join("src")).unwrap();
    std::fs::write(repo_dir.join("src/lib.rs"), "pub fn factory_engine_boot() -> bool { true }\n").unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo_dir)
            .env("GIT_AUTHOR_NAME", "Mercury Test")
            .env("GIT_AUTHOR_EMAIL", "test@mercury.invalid")
            .env("GIT_COMMITTER_NAME", "Mercury Test")
            .env("GIT_COMMITTER_EMAIL", "test@mercury.invalid")
            .output()
            .expect("git");
        assert!(out.status.success(), "git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
    };
    git(&["init", "-b", "main"]);
    git(&["add", "."]);
    git(&["commit", "-m", "initial commit"]);

    let mut folders = std::collections::BTreeMap::new();
    folders.insert("demo-repo".into(), repo_dir.clone());
    let cfg = Config {
        models: RwLock::new(vec!["Local tools".into()]),
        user: OWNER.into(),
        vault: Some(PathBuf::from(&vault_dir)),
        notebook: Some(Arc::new(RwLock::new(vault))),
        folders,
        ..Config::default()
    };
    let me = case.serve_with(cfg, 0, None).await;
    let made = me.post("/api/workspaces", json!({"name": "Pipeline Factory"})).await;
    let wid = made["id"].as_str().unwrap();

    // Add 1 approved Brain item (owner) and 1 pending Brain suggestion (member) + 1 ticket + warm recall call.
    let member = case.serve(OTHER).await;
    me.join(wid, &member, "member").await;
    me.act(
        wid,
        "brain.add",
        json!({"scope": "workspace", "area": "Playbooks", "title": "Release Checklist", "text": "Verify build and tests."}),
    )
    .await;
    member
        .act(
            wid,
            "brain.add",
            json!({"scope": "workspace", "area": "Learnings", "title": "Inferred Lesson", "text": "Always check lock state."}),
        )
        .await;
    me.act(
        wid,
        "todo.create",
        json!({"title": "Ship 5-stage pipeline", "text": "End-to-end delivery tracking", "due": "", "zone": "UTC"}),
    )
    .await;
    // Trigger one recall so contextEngine metrics record a live timing sample.
    let _ = me.post(&format!("/api/w/{wid}/context/pack"), json!({"query": "Pipeline Architecture"})).await;

    let snap = me.get(&format!("/api/w/{wid}/factory")).await;
    // 5-stage pipeline present with exact stages & slot capacity.
    let stages = snap["pipeline"]["stages"].as_array().expect("pipeline.stages array");
    assert_eq!(stages.len(), 5, "expected 5 pipeline stages: {stages:?}");
    let stage_ids: Vec<&str> = stages.iter().filter_map(|s| s["id"].as_str()).collect();
    assert_eq!(stage_ids, ["intent", "queued", "building", "verifying", "shipped"]);
    assert_eq!(snap["pipeline"]["maxSlots"], 3);

    // knowledgeImpact tracks review queue (both pending & review states).
    assert!(snap["knowledgeImpact"]["reviewQueueCount"].as_u64().unwrap() >= 1, "expected reviewQueueCount >= 1: {}", snap["knowledgeImpact"]);
    assert!(snap["knowledgeImpact"]["approvedCount"].as_u64().unwrap() >= 1);

    // contextEngine exposes recall timing and graph counts WITHOUT locked-note counts.
    assert_eq!(snap["contextEngine"]["available"], true);
    assert!(snap["contextEngine"]["totalRecalls"].as_u64().unwrap() >= 1);
    assert!(snap["contextEngine"].get("lockedNotes").is_none(), "contextEngine must never expose locked-note counts");

    // repos lists approved local git repository summary.
    let repos = snap["repos"].as_array().expect("repos array");
    assert!(
        repos.iter().any(|r| r["name"] == "demo-repo" && r["branch"] == "main"),
        "expected demo-repo summary in factory.repos: {repos:?}"
    );
    assert!(!snap.to_string().contains("44332211"), "locked note body leaked in factory");
}

#[test]
fn cli_recall_and_reflect_output_formats_and_write_out_file() {
    let dir = tempfile::tempdir().unwrap();
    let vault_dir = dir.path().join("vault");
    let vault = workspace_core::WorkspaceVault::open_or_init(&vault_dir, "CLI Vault").unwrap();
    vault
        .save_note(workspace_core::NoteEdit {
            title: Some("ADR-077 CLI Engine".into()),
            body: Some("Decision: local-brain recall outputs Markdown, XML, or JSON context packs.".into()),
            ..Default::default()
        })
        .unwrap();
    let secret = vault
        .save_note(workspace_core::NoteEdit {
            title: Some("Locked Key Material".into()),
            body: Some("Top secret CLI vault token 77665544.".into()),
            ..Default::default()
        })
        .unwrap();
    vault.lock_note(&secret.id, "cli-lock-passphrase-2026!").unwrap();

    let bin = env!("CARGO_BIN_EXE_local-brain");

    // 1. `local-brain recall --format xml` -> stdout XML without locked note.
    let xml_out = std::process::Command::new(bin)
        .args(["--vault", vault_dir.to_str().unwrap(), "recall", "--format", "xml", "--budget", "2000", "CLI Engine"])
        .output()
        .expect("run local-brain recall xml");
    assert!(xml_out.status.success(), "recall xml failed: {}", String::from_utf8_lossy(&xml_out.stderr));
    let xml_stdout = String::from_utf8_lossy(&xml_out.stdout);
    assert!(xml_stdout.contains("<mercury_context") && xml_stdout.contains("ADR-077 CLI Engine"), "unexpected xml: {xml_stdout}");
    assert!(!xml_stdout.contains("77665544") && !xml_stdout.contains("Locked Key Material"), "locked note leaked in CLI recall");

    // 2. `local-brain recall --format json --out <file>` -> writes valid JSON file.
    let out_file = dir.path().join("pack.json");
    let json_out = std::process::Command::new(bin)
        .args([
            "--vault",
            vault_dir.to_str().unwrap(),
            "recall",
            "--format",
            "json",
            "--out",
            out_file.to_str().unwrap(),
            "CLI Engine",
        ])
        .output()
        .expect("run local-brain recall json --out");
    assert!(json_out.status.success(), "recall json failed: {}", String::from_utf8_lossy(&json_out.stderr));
    let written: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&out_file).unwrap()).unwrap();
    assert!(written["evidence"].as_array().unwrap().iter().any(|e| e["title"] == "ADR-077 CLI Engine"));

    // 3. `local-brain reflect --json` -> returns ReflectBrief JSON.
    let reflect_out = std::process::Command::new(bin)
        .args(["--vault", vault_dir.to_str().unwrap(), "reflect", "--json", "CLI Engine"])
        .output()
        .expect("run local-brain reflect --json");
    assert!(reflect_out.status.success(), "reflect failed: {}", String::from_utf8_lossy(&reflect_out.stderr));
    let brief: serde_json::Value = serde_json::from_slice(&reflect_out.stdout).unwrap();
    assert!(brief["citations"].as_array().unwrap().iter().any(|c| c["title"] == "ADR-077 CLI Engine"));
    assert!(!brief.to_string().contains("77665544"));

    // 4. `local-brain connect claude-code --hook-snippet` -> prints read-only opt-in JSON without mutating files.
    let hook_out = std::process::Command::new(bin)
        .args(["--vault", vault_dir.to_str().unwrap(), "connect", "claude-code", "--hook-snippet"])
        .output()
        .expect("run local-brain connect --hook-snippet");
    assert!(hook_out.status.success(), "connect --hook-snippet failed: {}", String::from_utf8_lossy(&hook_out.stderr));
    let hook: serde_json::Value = serde_json::from_slice(&hook_out.stdout).unwrap();
    assert_eq!(hook["client"], "claude-code");
    assert_eq!(hook["optInOnly"], true);
    assert_eq!(hook["readOnly"], true);
}

#[tokio::test]
async fn worktrees_http_lifecycle_enforces_auth_repo_approval_and_cli_commands() {
    let case = Case::new();
    let approved_repo = case.folder().join("approved-repo");
    let unapproved_repo = case.folder().join("unapproved-repo");
    for repo in [&approved_repo, &unapproved_repo] {
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join("src/main.rs"), "fn main() {\n    println!(\"v1\");\n}\n").unwrap();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(repo)
                .env("GIT_AUTHOR_NAME", "Mercury Test")
                .env("GIT_AUTHOR_EMAIL", "test@mercury.invalid")
                .env("GIT_COMMITTER_NAME", "Mercury Test")
                .env("GIT_COMMITTER_EMAIL", "test@mercury.invalid")
                .output()
                .expect("git");
            assert!(out.status.success(), "git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
        };
        git(&["init", "-b", "main"]);
        git(&["config", "user.name", "Mercury Test"]);
        git(&["config", "user.email", "test@mercury.invalid"]);
        git(&["add", "."]);
        git(&["commit", "-m", "initial commit"]);
    }

    let mut folders = std::collections::BTreeMap::new();
    folders.insert("approved-repo".into(), approved_repo.clone());
    let cfg = Config {
        models: RwLock::new(vec!["Local tools".into()]),
        user: OWNER.into(),
        folders,
        ..Config::default()
    };
    let owner = case.serve_with(cfg, 0, None).await;
    let made = owner.post("/api/workspaces", json!({"name": "Code WS"})).await;
    let wid = made["id"].as_str().unwrap();

    // 1. Outsider is refused (403/404).
    let outsider = case.serve(OTHER).await;
    let denied = outsider.try_get(&format!("/api/w/{wid}/worktrees")).await;
    assert!(matches!(denied.status().as_u16(), 403 | 404));

    // 2. Listing shows approved repo only.
    let listed = owner.get(&format!("/api/w/{wid}/worktrees")).await;
    assert_eq!(listed["available"], true);
    let repos = listed["repos"].as_array().unwrap();
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0]["name"], "approved-repo");

    // 3. Unapproved arbitrary repo directory MUST be refused (403).
    let bad_repo = owner
        .http
        .post(format!("{}/api/w/{wid}/worktrees", owner.base))
        .bearer_auth(TOKEN)
        .header("x-mercury", "local")
        .json(&json!({"repo": unapproved_repo.to_str().unwrap(), "branch": "feat/sneaky"}))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_repo.status().as_u16(), 403, "unapproved repo must return 403");

    // 4. Create worktree on approved repo -> edit file -> inspect diff -> run terminal command -> commit -> delete.
    let created = owner
        .post(
            &format!("/api/w/{wid}/worktrees"),
            json!({"repo": "approved-repo", "branch": "feat/http-wt", "baseRef": "main"}),
        )
        .await;
    let wt_id = created["worktree"]["id"].as_str().unwrap().to_string();
    let wt_path = PathBuf::from(created["worktree"]["path"].as_str().unwrap());
    assert!(wt_path.exists());

    std::fs::write(wt_path.join("src/main.rs"), "fn main() {\n    println!(\"v2\");\n}\n").unwrap();
    let diff = owner.get(&format!("/api/w/{wid}/worktrees/{wt_id}/diff")).await;
    assert_eq!(diff["totalFiles"], 1);
    assert_eq!(diff["files"][0]["path"], "src/main.rs");

    // Run allowlisted `git status --short` inside worktree terminal.
    let _ = owner
        .post(
            &format!("/api/w/{wid}/worktrees/{wt_id}/run"),
            json!({"program": "git", "args": ["status", "--short"]}),
        )
        .await;
    let mut saw_status = false;
    for _ in 0..40 {
        let term = owner.get(&format!("/api/w/{wid}/worktrees/{wt_id}/terminal")).await;
        if term["running"] == false {
            assert_eq!(term["exitCode"], 0);
            saw_status = term["lines"]
                .as_array()
                .unwrap()
                .iter()
                .any(|l| l["text"].as_str().unwrap_or("").contains("src/main.rs"));
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(saw_status, "expected git status output in worktree terminal");

    // Commit reviewed change cleanly.
    let committed = owner
        .post(
            &format!("/api/w/{wid}/worktrees/{wt_id}/commit"),
            json!({"message": "feat: update main to v2", "files": ["src/main.rs"]}),
        )
        .await;
    assert!(!committed["receipt"]["sha"].as_str().unwrap_or_default().is_empty());
    let clean_diff = owner.get(&format!("/api/w/{wid}/worktrees/{wt_id}/diff")).await;
    assert_eq!(clean_diff["totalFiles"], 0);

    // Delete managed worktree cleanly.
    let deleted = owner
        .http
        .delete(format!("{}/api/w/{wid}/worktrees/{wt_id}", owner.base))
        .bearer_auth(TOKEN)
        .header("x-mercury", "local")
        .send()
        .await
        .unwrap();
    assert_eq!(deleted.status().as_u16(), 200);
    assert!(!wt_path.exists());

    // 5. CLI `local-brain worktree list --repo <path>` outputs JSON array cleanly.
    let bin = env!("CARGO_BIN_EXE_local-brain");
    let cli_out = std::process::Command::new(bin)
        .args(["worktree", "list", "--repo", approved_repo.to_str().unwrap()])
        .output()
        .expect("run local-brain worktree list");
    assert!(cli_out.status.success(), "worktree list failed: {}", String::from_utf8_lossy(&cli_out.stderr));
    let parsed: serde_json::Value = serde_json::from_slice(&cli_out.stdout).unwrap();
    assert_eq!(parsed.as_array().unwrap().len(), 1);
}


