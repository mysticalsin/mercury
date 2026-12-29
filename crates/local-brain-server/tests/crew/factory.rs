//! End-to-end HTTP integration tests for the Enterprise Software Factory (`GET /api/w/{wid}/factory`),
//! covering fail-closed auth & DNS-rebinding defense, full 4-bot + coordination-room + ticket lifecycle,
//! multi-user same-workspace private isolation, cross-workspace access denial, cryptographic WORM
//! audit chain reporting, and AES-256-GCM locked-note privacy (Security Invariant #5).

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use crew_core::Config;
use serde_json::json;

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
