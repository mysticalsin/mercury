//! End-to-end HTTP integration tests for Mercury 0.2.0 Field Guide features:
//! - G-Style: Writing Style Profile (max 12 unlocked notes, never locked) + Adapt Draft
//! - G-Share: Temporary scoped note share (<=8 unlocked notes, <=15 min TTL, 1 named client,
//!   SHA-256 token hashing, live lock-state re-verification, audit receipts, and immediate revoke)

use local_brain_server::{AppState, build_router};
use reqwest::Client;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use workspace_core::WorkspaceVault;

async fn start_vault_server() -> (tempfile::TempDir, String, Client) {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path(), "FieldGuideTest").unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    let app = build_router(AppState::new(vault, "local-brain".into(), base.clone()), None);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = Client::builder().no_proxy().build().unwrap();
    (dir, base, http)
}

#[tokio::test]
async fn g_style_and_g_share_work_end_to_end_and_protect_locked_notes() {
    let (_dir, base, http) = start_vault_server().await;

    // Seed 9 unlocked notes + 1 locked note.
    let mut unlocked_ids = Vec::new();
    for i in 0..9 {
        let resp: Value = http
            .post(format!("{base}/api/notes"))
            .json(&json!({
                "title": format!("Studio Note {i}"),
                "body": format!("## Brief {i}\n- We'll review exhibition lighting.\n- Don't delay typography proofs.\n- Keep surfaces monochrome."),
                "folder": "Notes"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        unlocked_ids.push(resp["note"]["id"].as_str().unwrap().to_string());
    }
    let locked_resp: Value = http
        .post(format!("{base}/api/notes"))
        .json(&json!({
            "title": "Private Diary",
            "body": "SECRETDIARYTOKEN SECRETDIARYTOKEN never share this.",
            "folder": "Notes"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let locked_id = locked_resp["note"]["id"].as_str().unwrap().to_string();
    let lock_status = http
        .post(format!("{base}/api/notes/{locked_id}/lock"))
        .json(&json!({ "passphrase": "correct horse battery staple" }))
        .send()
        .await
        .unwrap()
        .status();
    assert_eq!(lock_status.as_u16(), 200);

    // 1. G-Style: profile excludes locked note and adapts draft locally.
    let style_resp: Value = http
        .get(format!("{base}/api/style/profile"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let profile = &style_resp["profile"];
    assert!(profile["sampleCount"].as_u64().unwrap() <= 12);
    assert!(!profile["sourceNoteIds"].as_array().unwrap().iter().any(|v| v == locked_id.as_str()));
    assert!(!style_resp.to_string().contains("SECRETDIARYTOKEN"));

    let adapt_resp: Value = http
        .post(format!("{base}/api/style/adapt"))
        .json(&json!({
            "draft": "In order to ship Friday, we will not delay proofing. It is ready for final review. We are aligned on surfaces."
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let adapted_text = adapt_resp["result"]["adapted"].as_str().unwrap();
    assert!(adapted_text.contains("To ship Friday"));
    assert!(adapted_text.contains("- "));

    // 3. G-Share: refuses >8 notes, >15 minutes, and locked notes.
    let too_many = http
        .post(format!("{base}/api/share/grants"))
        .json(&json!({ "clientName": "Claude Code", "noteIds": unlocked_ids, "ttlMinutes": 10 }))
        .send()
        .await
        .unwrap();
    assert_eq!(too_many.status().as_u16(), 422);

    let too_long = http
        .post(format!("{base}/api/share/grants"))
        .json(&json!({ "clientName": "Claude Code", "noteIds": [&unlocked_ids[0]], "ttlMinutes": 20 }))
        .send()
        .await
        .unwrap();
    assert_eq!(too_long.status().as_u16(), 422);

    let locked_share = http
        .post(format!("{base}/api/share/grants"))
        .json(&json!({ "clientName": "Claude Code", "noteIds": [&locked_id], "ttlMinutes": 10 }))
        .send()
        .await
        .unwrap();
    assert_eq!(locked_share.status().as_u16(), 422);

    // Valid grant for 2 notes (expires in 15 min) for "Claude Code".
    let created: Value = http
        .post(format!("{base}/api/share/grants"))
        .json(&json!({ "clientName": "Claude Code", "noteIds": [&unlocked_ids[0], &unlocked_ids[1]], "ttlMinutes": 15 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = created["token"].as_str().unwrap().to_string();
    let grant_id = created["grant"]["id"].as_str().unwrap().to_string();
    assert!(token.starts_with("merc_share_"));

    // Listing grants NEVER leaks the raw token.
    let listed: Value = http.get(format!("{base}/api/share/grants")).send().await.unwrap().json().await.unwrap();
    assert!(!listed.to_string().contains(&token));

    // External client reads ONLY the 2 shared notes; unshared note returns 404.
    let read_ok: Value = http
        .get(format!("{base}/api/share/read"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(read_ok["clientName"], "Claude Code");
    assert_eq!(read_ok["notes"].as_array().unwrap().len(), 2);

    let unshared = http
        .get(format!("{base}/api/share/read?id={}", unlocked_ids[2]))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(unshared.status().as_u16(), 404);

    // If a shared note is later locked, subsequent reads immediately exclude it!
    http.post(format!("{base}/api/notes/{}/lock", unlocked_ids[1]))
        .json(&json!({ "passphrase": "lock after share" }))
        .send()
        .await
        .unwrap();
    let after_lock: Value = http
        .get(format!("{base}/api/share/read"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(after_lock["notes"].as_array().unwrap().len(), 1);
    assert_eq!(after_lock["notes"][0]["id"], unlocked_ids[0]);

    // Audit trail recorded both reads; revoking blocks subsequent access with 401.
    let audited: Value = http.get(format!("{base}/api/share/grants")).send().await.unwrap().json().await.unwrap();
    assert_eq!(audited["grants"][0]["readCount"], 2);

    let revoked = http.delete(format!("{base}/api/share/grants/{grant_id}")).send().await.unwrap();
    assert_eq!(revoked.status().as_u16(), 200);
    let denied = http
        .get(format!("{base}/api/share/read"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status().as_u16(), 401);
}

#[tokio::test]
async fn share_read_count_keeps_counting_after_the_audit_keeps_only_the_latest_50() {
    let (_dir, base, http) = start_vault_server().await;
    let note: Value = http
        .post(format!("{base}/api/notes"))
        .json(&json!({ "title": "Shared brief", "body": "Lighting plan.", "folder": "Notes" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = note["id"].as_str().or_else(|| note["note"]["id"].as_str()).expect("note id").to_string();
    let created: Value = http
        .post(format!("{base}/api/share/grants"))
        .json(&json!({ "clientName": "Codex", "noteIds": [id], "ttlMinutes": 15 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = created["token"].as_str().expect("token").to_string();
    for _ in 0..55 {
        let read = http.get(format!("{base}/api/share/read")).bearer_auth(&token).send().await.unwrap();
        assert_eq!(read.status().as_u16(), 200);
    }
    let listed: Value = http.get(format!("{base}/api/share/grants")).send().await.unwrap().json().await.unwrap();
    assert_eq!(listed["grants"][0]["audit"].as_array().unwrap().len(), 50);
    assert_eq!(listed["grants"][0]["readCount"], 55);
}

#[tokio::test]
async fn ask_answers_from_a_file_handed_over_by_the_drop_orb_when_nothing_matches() {
    let (_dir, base, http) = start_vault_server().await;
    let prompt = "Help me organize and summarize \"plan.md\" (1 KB).\n\nAttached file contents:\nQuarterly plan: hire two engineers for the harbour project.";
    let asked: Value = http
        .post(format!("{base}/api/agent/ask"))
        .json(&json!({ "prompt": prompt }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let text = asked.to_string();
    assert!(text.contains("hire two engineers"), "{text}");
    assert!(!text.contains("Nothing in your notes"), "{text}");

    let plain: Value = http
        .post(format!("{base}/api/agent/ask"))
        .json(&json!({ "prompt": "What is the zebra migration schedule?" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(plain.to_string().contains("Nothing in your notes"), "{plain}");
}
