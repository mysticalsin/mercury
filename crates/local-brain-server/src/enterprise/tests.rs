use std::fs;
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Uri};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use reqwest::Method;
use workspace_core::{CreateMeetingInput, NoteEdit};

use super::*;
use crate::tests::Mercury;

const TOKEN: &str = "sec_pat_demo.0123456789abcdef0123456789abcdef0123456789abcdef";

/// A department server that answers like the real one, with the rules of its bridge.
#[derive(Clone, Default)]
struct Department {
    seen: Arc<Mutex<Vec<(String, Value)>>>,
    /// What the next pushes answer instead of taking the text.
    refusal: Arc<Mutex<Option<(u16, Value)>>>,
}

fn hub() -> Value {
    let target = |id: &str, label: &str, publication: &str| {
        json!({ "brainId": id, "label": label, "type": "team", "publication": publication, "canDirectPublish": publication == "direct", "restricted": false })
    };
    json!({
        "principal": { "id": "u_kim", "email": "kim@example.org", "tenantId": "tenant_demo" },
        "personalBrainId": "me",
        "items": [], "pages": [], "memories": [],
        "targets": [target("c_sail", "Sailing", "review"), target("c_dock", "Dock", "direct")]
    })
}

fn pushed(body: &Value) -> Value {
    let dry = body["dryRun"] == true;
    let direct = body["targetBrainId"] == "c_dock";
    let text = body["content"].as_str().unwrap();
    json!({
        "dryRun": dry,
        "targetBrainId": body["targetBrainId"],
        "targetLabel": if direct { "Dock" } else { "Sailing" },
        "targetPublication": if direct { "direct" } else { "review" },
        "route": if direct { "direct_publish" } else { "review_queue" },
        "willQueueForReview": !direct,
        "proposalId": if dry { Value::Null } else { json!("prop_1") },
        "pageId": if dry { Value::Null } else { json!("mast") },
        "pageStatus": "candidate",
        "createdObjects": if dry { json!([]) } else { json!([{ "id": "obj_1", "typeId": "account", "title": "Mast" }]) },
        "createdLinksCount": 0,
        "retainedMemoriesCount": 0,
        "personalItemId": null,
        "firewall": {
            "cleanTitle": body["title"], "cleanText": text,
            "excludedSegments": [{ "line": 1, "category": "gossip", "excerpt": "seen there" }],
            "redactedSecrets": [], "blockedBySecrets": false, "contactsMaskedCount": 0, "sensitivityFlags": []
        },
        "structured": { "records": [], "memoryNotes": [], "warnings": [] }
    })
}

fn skill(id: &str, slug: &str, department: (&str, &str), status: &str) -> Value {
    json!({
        "id": id, "slug": slug, "name": format!("Skill {id}"), "summary": "How the crew does it.",
        "departmentId": department.0, "departmentLabel": department.1, "category": "operations", "status": status,
        "visibility": "department", "version": "2.1.0", "skillMd": format!("# Skill {id}\n\nDo it like this.")
    })
}

async fn answer(State(department): State<Department>, method: axum::http::Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
    let refuse = |status: u16, error: &str| (StatusCode::from_u16(status).unwrap(), Json(json!({ "error": error }))).into_response();
    if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some(&format!("Bearer {TOKEN}")) {
        return refuse(401, "unauthorized");
    }
    if body.len() > 48 * 1024 {
        return refuse(413, "payload_too_large");
    }
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    department.seen.lock().unwrap().push((format!("{method} {}", uri.path()), body.clone()));
    match (method.as_str(), uri.path()) {
        ("GET", "/v1/personal/hub") => Json(hub()).into_response(),
        ("POST", "/v1/personal/push-to-enterprise") => {
            if let Some((status, refusal)) = department.refusal.lock().unwrap().clone() {
                return (StatusCode::from_u16(status).unwrap(), Json(refusal)).into_response();
            }
            let modes = ["meeting_notes", "table", "records"];
            if !modes.contains(&body["mode"].as_str().unwrap_or("meeting_notes")) || body["sourceType"] != "inline" {
                return refuse(400, "invalid_push_mode");
            }
            let status = if body["dryRun"] == true { StatusCode::OK } else { StatusCode::CREATED };
            (status, Json(pushed(&body))).into_response()
        }
        ("GET", "/v1/skills/registry") => {
            let (sail, dock) = (("c_sail", "Sailing"), ("c_dock", "Dock"));
            Json(json!({ "skills": [skill("one", "knots", sail, "published"), skill("two", "knots", dock, "published"), skill("three", "splice", sail, "suggested")] })).into_response()
        }
        ("GET", "/v1/ontologies") => {
            let brain = json!({
                "brainId": "c_sail", "scope": "c_sail", "label": "Sailing", "brainType": "team", "role": "editor", "restricted": false, "canManage": false, "canContribute": true,
                "objectTypesCount": 3, "linkTypesCount": 1, "actionTypesCount": 0, "linksCount": 2, "countsByType": { "mast": 4, "rope": 10 }, "topTypes": [], "handoffTargets": [], "rollups": { "totalObjects": 14 }
            });
            Json(json!({ "ontologies": [brain], "totals": { "ontologiesCount": 1, "totalObjects": 14 } })).into_response()
        },
        ("POST", "/v1/memory/recall") => {
            assert!((1..=500).contains(&body["query"].as_str().unwrap().encode_utf16().count()));
            Json(json!({ "results": [{ "brainId": "c_sail", "brainName": "Sailing", "finalScore": 0.94, "unit": { "id": "mem_1", "text": "The new mast is carbon." } }] })).into_response()
        }
        _ => refuse(404, "not_found"),
    }
}

async fn open() -> (Mercury, Department, String) {
    let department = Department::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(answer).with_state(department.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (Mercury::open().await, department, url)
}

async fn signed_in() -> (Mercury, Department) {
    let (mercury, department, url) = open().await;
    mercury.post("/api/enterprise/connect", json!({ "serverUrl": url, "token": format!("Bearer {TOKEN}") })).await;
    (mercury, department)
}

fn note(mercury: &Mercury, title: &str, body: &str) -> String {
    mercury.vault().save_note(NoteEdit { title: Some(title.into()), body: Some(body.into()), ..Default::default() }).unwrap().id
}

#[test]
fn a_token_goes_to_the_address_given_and_no_domain_is_built_in() {
    let real = "https://brain.example/bridge";
    for raw in ["https://brain.example", "https://brain.example/", "https://brain.example/bridge/", " https://brain.example/bridge?tab=1 "] {
        assert_eq!(validate_enterprise_url(raw).unwrap(), real, "{raw}");
        assert_eq!(sign_in_page(raw).unwrap(), "https://brain.example/settings", "{raw}");
    }
    assert_eq!(validate_enterprise_url("https://a.b.example:8443/x/bridge").unwrap(), "https://a.b.example:8443/x/bridge");
    assert_eq!(validate_enterprise_url("http://localhost:8787/").unwrap(), "http://localhost:8787");
    for raw in [
        "http://insecure.example.com",
        "https://brain.example@example.com",
        "http://localhost.example.com",
        "http://127.0.0.1@example.com",
        "brain.example",
        "",
    ] {
        assert!(validate_enterprise_url(raw).is_err(), "{raw}");
    }
    assert!(is_token(TOKEN));
    for wrong in ["sec_pat_demo", "sec_pat_a.0123456789abcdef0123456789abcdef0123456789abcdef", "sec_pat_demo.0123", "keychain:enterprise_pat_1", ""] {
        assert!(!is_token(wrong), "{wrong}");
    }
}

#[tokio::test]
async fn signing_in_keeps_the_token_sealed() {
    let (mercury, _department, url) = open().await;
    let (status, refusal) = mercury.ask(Method::POST, "/api/enterprise/connect", json!({ "serverUrl": url, "token": "sec_pat_demo" })).await;
    assert_eq!(status, 422, "{refusal}");
    let wrong = format!("sec_pat_demo.{}", "0".repeat(48));
    let (status, refusal) = mercury.ask(Method::POST, "/api/enterprise/connect", json!({ "serverUrl": url, "token": wrong })).await;
    assert!(status == 403 && refusal["detail"].as_str().unwrap().contains("did not accept the token"), "{refusal}");

    let status = mercury.post("/api/enterprise/connect", json!({ "serverUrl": url, "token": TOKEN })).await;
    assert_eq!((status["connected"].as_bool(), status["email"].as_str(), status["tokenHint"].as_str()), (Some(true), Some("kim@example.org"), Some("sec_pat_••••cdef")));
    assert_eq!(status["targets"].as_array().unwrap().len(), 2);
    let root = mercury.vault().root().to_path_buf();
    assert!(!fs::read_to_string(config_path(&root)).unwrap().contains("0123456789abcdef"));

    // A vault copied to another computer has the file but not the key.
    let mut config = load(&root).unwrap().unwrap();
    config.token = "keychain:enterprise_pat_gone".into();
    save(&root, &config).unwrap();
    let status = load_enterprise_status(&root);
    assert!(!status.connected && status.problem.unwrap().contains("Sign in again"));
    assert!(query_enterprise_memory(&root, "mast").await.is_err());

    mercury.post("/api/enterprise/disconnect", Value::Null).await;
    // The address stays, so that the person can sign in again. The token and who it was are gone.
    let status = load_enterprise_status(&root);
    assert_eq!((status.server_url.as_deref(), status.connected, status.email, status.problem), (Some(url.as_str()), false, None, None));
    let kept = fs::read_to_string(config_path(&root)).unwrap();
    assert!(!kept.contains("keychain:") && !kept.contains("kim@example.org"), "{kept}");
    assert!(query_enterprise_memory(&root, "mast").await.is_err());
    let page = mercury.post("/api/enterprise/browser-connect/start", json!({ "serverUrl": "https://brain.example/bridge", "openBrowser": false })).await;
    assert_eq!((page["pairingUrl"].as_str(), page["launchedBrowser"].as_bool()), (Some("https://brain.example/settings"), Some(false)));
}

#[tokio::test]
async fn the_address_the_organization_names_counts_before_any_sign_in() {
    let mercury = Mercury::open().await;
    let root = mercury.vault().root().to_path_buf();
    let named = "https://brain.example/bridge";
    let policy = guard::policy::Policy { enterprise_server: Some(named.into()), ..Default::default() };
    guard::policy::set_for_test(&root, policy);
    let status = mercury.ask(Method::GET, "/api/enterprise/status", Value::Null).await.1;
    assert_eq!((status["serverUrl"].as_str(), status["connected"].as_bool()), (Some(named), Some(false)), "{status}");
}

#[tokio::test]
async fn private_lines_stay_and_the_rest_is_sent_as_the_bridge_expects() {
    let (mercury, department) = signed_in().await;
    let id = note(&mercury, "Mast", "The mast is carbon.\nI saw my doctor on Monday.\n");
    let push = |dry: bool| json!({ "noteId": id, "targetBrainId": "c_sail", "dryRun": dry });
    let preview = mercury.post("/api/enterprise/push", push(true)).await;
    let excluded = &preview["firewall"]["excludedSegments"];
    assert_eq!((excluded[0]["category"].as_str(), excluded[1]["category"].as_str()), (Some("health"), Some("gossip")));
    assert!(mercury.get_note(&id)["pushed_to"].is_null());

    let sent = mercury.post("/api/enterprise/push", push(false)).await;
    assert_eq!(sent["proposalId"], "prop_1");
    let (path, body) = department.seen.lock().unwrap().last().unwrap().clone();
    assert_eq!(path, "POST /v1/personal/push-to-enterprise");
    assert_eq!(
        body,
        json!({ "sourceType": "inline", "sourceApp": "Mercury", "targetBrainId": "c_sail", "title": "Mast", "content": "The mast is carbon.", "mode": "meeting_notes", "dryRun": false, "acknowledgedFlags": false, "includePage": true, "includeStructured": true })
    );
    assert!(mercury.get_note(&id)["pushed_to"].to_string().contains("Sailing"));
    let status = load_enterprise_status(mercury.vault().root());
    let receipt = &status.recent_pushes[0];
    assert_eq!((status.recent_pushes.len(), receipt.target_label.as_str(), receipt.route.as_str(), receipt.excluded_private_count, receipt.created_objects_count), (1, "Sailing", "review_queue", 2, 1));

    let meeting = CreateMeetingInput { title: "Crew".into(), transcript: "Decision: buy the mast.".into(), attendees: vec![], department: None, duration_minutes: None, date: None, recording: None };
    let meeting = mercury.vault().create_meeting(meeting).unwrap();
    mercury.post("/api/enterprise/push", json!({ "meetingId": meeting.id, "targetBrainId": "c_dock" })).await;
    let (_, body) = department.seen.lock().unwrap().last().unwrap().clone();
    assert!(body["content"].as_str().unwrap().contains("Decision: buy the mast."), "{body}");
    assert!(mercury.vault().meeting(&meeting.id).unwrap().pushed_to.is_some());
}

#[tokio::test]
async fn what_must_not_leave_is_refused_before_anything_is_sent() {
    let (mercury, department) = signed_in().await;
    let locked = note(&mercury, "Code", "The code is 4711.");
    mercury.vault().lock_note(&locked, "seven seas west").unwrap();
    let plain = note(&mercury, "Mast", "The mast is carbon.");
    let private = note(&mercury, "Private", "I saw my doctor.");
    let before = department.seen.lock().unwrap().len();
    for (body, status, reason) in [
        (json!({ "noteId": locked, "targetBrainId": "c_sail" }), 422, "locked"),
        (json!({ "noteId": locked, "content": "The code is 4711.", "targetBrainId": "c_sail" }), 422, "locked"),
        (json!({ "noteId": private, "targetBrainId": "c_sail" }), 422, "private"),
        (json!({ "title": "Keys", "content": "Use ghp_1234567890abcdefghijklmnop", "targetBrainId": "c_sail" }), 422, "password or key"),
        (json!({ "title": "Long", "content": "a".repeat(48_001), "targetBrainId": "c_sail" }), 413, "too long"),
        // Fewer characters than the limit, but more bytes than the bridge takes.
        (json!({ "title": "Long", "content": "ä".repeat(30_000), "targetBrainId": "c_sail" }), 413, "too long"),
        (json!({ "title": "Empty", "targetBrainId": "c_sail" }), 422, "no text"),
        (json!({ "noteId": "note_gone", "targetBrainId": "c_sail" }), 404, "no longer"),
    ] {
        let (got, refusal) = mercury.ask(Method::POST, "/api/enterprise/push", body).await;
        assert!(got == status && refusal["detail"].as_str().unwrap().contains(reason), "{reason}: {got} {refusal}");
    }
    assert_eq!(department.seen.lock().unwrap().len(), before);

    let (status, refusal) = mercury.ask(Method::POST, "/api/enterprise/push", json!({ "noteId": plain, "targetBrainId": "c_secret" })).await;
    assert_eq!(status, 403, "{refusal}");
    assert!(department.seen.lock().unwrap()[before..].iter().all(|(path, _)| path == "GET /v1/personal/hub"));
}

#[tokio::test]
async fn refusals_of_the_department_are_explained() {
    let (mercury, department) = signed_in().await;
    let id = note(&mercury, "Mast", "The mast is carbon.");
    for (status, answer, code, reason) in [
        (503, json!({ "error": "switched_off", "switch": "contribute" }), "switched_off", "switched off"),
        (503, json!({ "error": "audit_unavailable" }), "audit_unavailable", "nothing was sent"),
        (403, json!({ "error": "blocked_by_rule", "reason": "No drafts from outside.", "ruleId": "r1" }), "blocked_by_rule", "No drafts from outside."),
        (422, json!({ "error": "sensitivity_flags_pending", "reason": "Acknowledge.", "flags": ["salary"] }), "sensitivity_flags_pending", "sensitive"),
        (422, json!({ "error": "nothing_left_after_firewall", "reason": "All." }), "nothing_left_after_firewall", "every line"),
        (422, json!({ "error": "memory_defense_blocked", "reason": "Blocked credentials: aws", "matchedTypes": ["aws"] }), "memory_defense_blocked", "Blocked credentials"),
        (400, json!({ "error": "invalid_content" }), "invalid_content", "invalid_content"),
    ] {
        *department.refusal.lock().unwrap() = Some((status, answer.clone()));
        let (got, refusal) = mercury.ask(Method::POST, "/api/enterprise/push", json!({ "noteId": id, "targetBrainId": "c_sail" })).await;
        assert!(got == status && refusal["code"] == code && refusal["detail"].as_str().unwrap().contains(reason), "{got} {refusal}");
        assert_eq!((&refusal["flags"], &refusal["matchedTypes"]), (&answer["flags"], &answer["matchedTypes"]));
    }
    // The server can take the text and make nothing of it.
    let mut nothing = pushed(&json!({ "targetBrainId": "c_sail", "content": "The mast is carbon.", "title": "Mast" }));
    for (key, value) in [("pageStatus", json!("skipped")), ("pageId", Value::Null), ("proposalId", Value::Null), ("createdObjects", json!([])), ("structured", json!({ "records": [], "memoryNotes": [], "warnings": ["no_table_found"] }))] {
        nothing[key] = value;
    }
    *department.refusal.lock().unwrap() = Some((201, nothing));
    let (got, refusal) = mercury.ask(Method::POST, "/api/enterprise/push", json!({ "noteId": id, "targetBrainId": "c_sail" })).await;
    assert!(got == 422 && refusal["code"] == "nothing_created" && refusal["detail"].as_str().unwrap().contains("no table found"), "{got} {refusal}");
    assert!(mercury.get_note(&id)["pushed_to"].is_null());
    assert!(load_enterprise_status(mercury.vault().root()).recent_pushes.is_empty());

    *department.refusal.lock().unwrap() = None;
    let items: Vec<Value> = (0..25).map(|n| json!({ "noteId": note(&mercury, &format!("Rope {n}"), "Hemp"), "targetBrainId": "c_sail" })).chain([json!({ "noteId": "note_gone", "targetBrainId": "c_sail" })]).collect();
    let batch = mercury.post("/api/enterprise/batch-push", json!({ "items": items })).await;
    let outcomes = batch["outcomes"].as_array().unwrap();
    assert_eq!((outcomes.len(), outcomes.iter().filter(|o| o["ok"] == true).count()), (26, 25));
    assert!(outcomes[25]["error"].is_string());
}

#[tokio::test]
async fn skills_knowledge_and_rules_come_from_the_department() {
    let (mercury, _department) = signed_in().await;
    let pulled = mercury.post("/api/enterprise/pull-skills", Value::Null).await["report"].clone();
    assert_eq!((pulled["pulledCount"].as_u64(), &pulled["departments"]), (Some(2), &json!(["Dock", "Sailing"])), "only published skills: {pulled}");
    let skills = mercury.vault().load_skills();
    assert!(skills.len() == 2 && skills.iter().all(|s| s.description == "How the crew does it." && s.version == "2.1.0"), "{skills:?}");
    mercury.post("/api/enterprise/pull-skills", Value::Null).await;
    assert_eq!(mercury.vault().load_skills().len(), 2, "pulling again replaces them");

    let (status, brains) = mercury.ask(Method::GET, "/api/enterprise/ontologies", Value::Null).await;
    let brain = &brains["brains"][0];
    assert_eq!((status, brain["label"].as_str(), brain["typeCount"].as_u64(), brain["objectCount"].as_u64()), (200, Some("Sailing"), Some(3), Some(14)));
    let asked = mercury.post("/api/agent/ask", json!({ "prompt": format!("What is the mast made of? {}", "ä".repeat(600)), "includeEnterprise": true })).await;
    let cited = asked["reply"]["citations"].as_array().unwrap().iter().find(|c| c["kind"] == "enterprise").unwrap();
    assert_eq!((cited["title"].as_str(), cited["excerpt"].as_str()), (Some("Sailing"), Some("The new mast is carbon.")));

    let rule = json!({ "name": "Masts", "targetBrainId": "c_sail", "targetLabel": "Sailing", "matchField": "keyword", "matchValue": "mast", "pushMode": "table" });
    mercury.post("/api/gateway/rules", rule).await;
    let id = note(&mercury, "Mast", "mast,price\ncarbon,40");
    let suggested = mercury.ask(Method::GET, "/api/gateway/suggestions", Value::Null).await.1["suggestions"].clone();
    assert!(suggested.to_string().contains(&id), "{suggested}");
    mercury.post("/api/enterprise/push", json!({ "noteId": id, "targetBrainId": "c_sail" })).await;
    let suggested = mercury.ask(Method::GET, "/api/gateway/suggestions", Value::Null).await.1["suggestions"].clone();
    assert!(!suggested.to_string().contains(&id), "what was sent is not suggested again");
}

#[tokio::test]
async fn with_on_device_only_on_the_question_says_how_many_items_go_where() {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
    let (root, server) = (vault.root(), "https://brain.example/bridge");
    let signed_in = Stored {
        server_url: server.into(),
        token: seal_bound(root, &vault_account(root, FIELD), TOKEN, server).unwrap(),
        token_hint: None,
        email: "kim@example.org".into(),
        tenant_id: "tenant_demo".into(),
        targets: Vec::new(),
        recent_pushes: Vec::new(),
    };
    save(root, &signed_in).unwrap();
    guard::approved::approve_address(root, server).unwrap();
    let item = || BatchPushItem { note_id: Some("a".into()), meeting_id: None, target_brain_id: "c_sail".into(), acknowledged_flags: false };

    let batch = BatchPushRequest { items: vec![item(), item(), item()], dry_run: false };
    let (asked, _) = guard::policy::by_hand(None, batch_push_to_enterprise(&vault, batch)).await;
    let why = asked.unwrap_err().message;
    assert!(why.contains("3 items to https://brain.example/bridge"), "{why}");

    let one = EnterprisePushRequest { note_id: Some("a".into()), target_brain_id: "c_sail".into(), ..Default::default() };
    let (asked, _) = guard::policy::by_hand(None, push_to_enterprise(&vault, one)).await;
    let why = asked.unwrap_err().message;
    assert!(why.contains("1 item to https://brain.example/bridge"), "{why}");
}
