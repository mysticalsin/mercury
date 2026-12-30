use std::fs;

use reqwest::Method;
use tempfile::{TempDir, tempdir};
use workspace_core::NoteEdit;

use super::*;

/// The whole server with a vault of its own, asked over HTTP like the interface does.
pub(crate) struct Mercury {
    pub http: reqwest::Client,
    pub base: String,
    pub state: AppState,
    dir: TempDir,
}

impl Mercury {
    pub async fn open() -> Self {
        let dir = tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let state = AppState::new(vault, "/opt/mercury".into(), base.clone());
        let app = build_router(state.clone(), None);
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { http: reqwest::Client::new(), base, state, dir }
    }

    pub async fn ask(&self, method: Method, path: &str, body: Value) -> (u16, Value) {
        let request = self.http.request(method, format!("{}{path}", self.base));
        let answer = if body.is_null() { request.send().await } else { request.json(&body).send().await }.unwrap();
        (answer.status().as_u16(), answer.json().await.unwrap_or_default())
    }

    async fn get(&self, path: &str) -> Value {
        let (status, body) = self.ask(Method::GET, path, Value::Null).await;
        assert_eq!(status, 200, "{path}: {body}");
        body
    }

    pub async fn post(&self, path: &str, body: Value) -> Value {
        let (status, body) = self.ask(Method::POST, path, body).await;
        assert!((200..=202).contains(&status), "{path}: {status} {body}");
        body
    }

    async fn note(&self, title: &str, body: &str) -> Value {
        self.post("/api/notes", json!({ "title": title, "body": body })).await["note"].clone()
    }

    /// Presses Save on the first draft of an answer and returns the id of what was made.
    async fn save_draft(&self, asked: &Value) -> String {
        let path = format!("/api/agent/threads/{}/messages/{}/drafts/0", id(&asked["thread"]), id(&asked["reply"]));
        let saved = self.post(&path, json!({ "save": true })).await;
        let messages = saved["thread"]["messages"].as_array().unwrap();
        let reply = messages.iter().find(|m| m["id"] == asked["reply"]["id"]).unwrap();
        id(reply["citations"].as_array().unwrap().last().unwrap()).to_string()
    }

    pub fn get_note(&self, id: &str) -> Value {
        json!(self.vault().note(id).unwrap())
    }

    pub fn vault(&self) -> WorkspaceVault {
        self.state.current_vault()
    }
}

fn id(item: &Value) -> &str {
    item["id"].as_str().unwrap()
}

#[tokio::test]
async fn a_new_vault_is_empty_and_leaves_as_an_archive() {
    let mercury = Mercury::open().await;
    let health = mercury.get("/api/health").await;
    assert_eq!((health["ok"].as_bool(), health["app"].as_str()), (Some(true), Some("mercury")));
    let overview = mercury.get("/api/overview").await;
    let count = |key: &str| overview[key].as_array().unwrap().len();
    assert_eq!((count("notes"), count("tasks"), count("meetings"), count("orbs"), count("skills")), (1, 0, 0, 0, 0));
    for path in ["/api/insights", "/api/alerts", "/api/privacy", "/api/hindsight/graph", "/api/hindsight/labels", "/api/onboarding", "/api/connectors", "/api/smart-folders", "/api/oauth/providers", "/api/custom-mcp", "/api/gateway/rules", "/api/gateway/suggestions", "/api/enterprise/status", "/api/agent/threads", "/api/connect/status"] {
        mercury.get(path).await;
    }

    mercury.note("Harbor", "The mooring costs 40 a month.").await;
    let page = mercury.post("/api/genui", json!({ "prompt": "mooring" })).await;
    assert!(page["blocks"].to_string().contains("Harbor"), "{page}");

    let answer = mercury.http.get(format!("{}/api/export/noura", mercury.base)).send().await.unwrap();
    assert!(answer.headers()["content-disposition"].to_str().unwrap().contains("mercury-vault.zip"));
    let zip = answer.bytes().await.unwrap();
    let other = Mercury::open().await;
    let answer = other.http.post(format!("{}/api/import/noura", other.base)).body(zip).send().await.unwrap();
    let report: Value = answer.json().await.unwrap();
    assert_eq!(report["ok"], true, "{report}");
    let found = other.get("/api/search?q=mooring").await;
    assert_eq!((found["results"][0]["title"].as_str(), found["engine"].as_str()), (Some("Harbor"), Some("keyword")));
    let (status, refusal) = other.ask(Method::POST, "/api/import/noura", json!("no archive")).await;
    assert_eq!(status, 422, "{refusal}");
}

#[tokio::test]
async fn two_windows_cannot_overwrite_each_other() {
    let mercury = Mercury::open().await;
    let note = mercury.note("Plan", "- [ ] pack\n- [ ] sail").await;
    let edit = |body: &str| json!({ "id": note["id"], "body": body, "version": note["version"] });
    let (status, saved) = mercury.ask(Method::POST, "/api/notes", edit("first window")).await;
    assert_eq!((status, saved["note"]["title"].as_str()), (200, Some("Plan")));
    let (status, refusal) = mercury.ask(Method::POST, "/api/notes", edit("second window")).await;
    assert_eq!(status, 409, "{refusal}");
    assert_eq!(refusal["detail"], refusal["error"]);
    let toggle = json!({ "index": 0, "version": note["version"] });
    assert_eq!(mercury.ask(Method::POST, &format!("/api/notes/{}/checklist/toggle", id(&note)), toggle).await.0, 409);
    assert_eq!(mercury.get(&format!("/api/notes/{}", id(&note))).await["note"]["body"], "first window\n");

    let task = mercury.post("/api/tasks", json!({ "id": "", "title": "Paint the hull", "due": "2026-12-30", "assignee": "Kim" })).await["task"].clone();
    let path = format!("/api/tasks/{}", id(&task));
    let changed = mercury.ask(Method::PATCH, &path, json!({ "status": "in-progress", "version": task["version"] })).await.1["task"].clone();
    assert_eq!((changed["due"].as_str(), changed["assignee"].as_str()), (Some("2026-12-30"), Some("Kim")));
    let cleared = mercury.ask(Method::PATCH, &path, json!({ "due": null, "version": changed["version"] })).await.1["task"].clone();
    assert!(cleared["due"].is_null() && cleared["assignee"] == "Kim", "{cleared}");
    assert_eq!(mercury.ask(Method::PATCH, &path, json!({ "status": "done", "version": task["version"] })).await.0, 409);

    let meeting = mercury.post("/api/meetings", json!({ "title": "Crew", "transcript": "Decision: sail on Friday." })).await["meeting"].clone();
    let path = format!("/api/meetings/{}", id(&meeting));
    let edit = json!({ "title": "Crew meeting", "version": meeting["version"] });
    assert_eq!(mercury.ask(Method::PATCH, &path, edit.clone()).await.1["meeting"]["title"], "Crew meeting");
    assert_eq!(mercury.ask(Method::PATCH, &path, edit).await.0, 409);

    let orb = mercury.post("/api/orbs", json!({ "name": "Watch", "instructions": "Look for weather notes.", "tools": ["notes__search"] })).await["orb"].clone();
    let path = format!("/api/orbs/{}", id(&orb));
    let edit = json!({ "instructions": "Look for tides.", "version": orb["version"] });
    assert_eq!(mercury.ask(Method::PATCH, &path, edit.clone()).await.1["orb"]["instructions"], "Look for tides.");
    assert_eq!(mercury.ask(Method::PATCH, &path, edit).await.0, 409);
    assert_eq!(mercury.ask(Method::PATCH, &path, json!({ "paused": true })).await.1["orb"]["paused"], true);
    assert_eq!(mercury.ask(Method::POST, &format!("{path}/run"), json!({ "manual": false, "heartbeat": true })).await.0, 409);
}

#[tokio::test]
async fn what_is_deleted_can_come_back() {
    let mercury = Mercury::open().await;
    let note = mercury.note("Rigging", "New ropes").await;
    let task = mercury.post("/api/tasks", json!({ "title": "Buy rope" })).await["task"].clone();
    let view = mercury.post("/api/views", json!({ "title": "Ropes", "prompt": "rope", "lens": "topic" })).await["view"].clone();
    let meeting = mercury.post("/api/meetings", json!({ "title": "Crew", "transcript": "We sail." })).await["meeting"].clone();
    for (path, item) in [("notes", &note), ("tasks", &task), ("views", &view), ("meetings", &meeting)] {
        let path = format!("/api/{path}/{}", id(item));
        assert_eq!(mercury.ask(Method::DELETE, &path, Value::Null).await.0, 200, "{path}");
        assert_eq!(mercury.ask(Method::DELETE, &path, Value::Null).await.0, 404, "{path}");
    }
    assert_eq!(mercury.ask(Method::GET, &format!("/api/notes/{}", id(&note)), Value::Null).await.0, 404);
    let trash = mercury.get("/api/trash").await["items"].clone();
    let trash = trash.as_array().unwrap();
    assert_eq!(trash.len(), 4);
    let of = |kind: &str| id(trash.iter().find(|t| t["kind"] == kind).unwrap());
    mercury.post(&format!("/api/trash/{}/restore", of("note")), Value::Null).await;
    assert_eq!(mercury.get(&format!("/api/notes/{}", id(&note))).await["note"]["title"], "Rigging");
    assert_eq!(mercury.ask(Method::DELETE, &format!("/api/trash/{}", of("task")), Value::Null).await.0, 200);
    assert_eq!(mercury.ask(Method::POST, &format!("/api/trash/{}/restore", of("task")), Value::Null).await.0, 404);
    assert_eq!(mercury.ask(Method::DELETE, "/api/trash", Value::Null).await.1["deletedCount"], 2);
    assert_eq!(mercury.get("/api/trash").await["items"], json!([]));
}

#[tokio::test]
async fn folders_change_without_losing_notes() {
    let mercury = Mercury::open().await;
    mercury.post("/api/folders", json!({ "name": "Boat" })).await;
    let note = mercury.post("/api/notes", json!({ "title": "Keel", "body": "Lead", "folder": "Boat" })).await["note"].clone();
    let path = format!("/api/notes/{}", id(&note));
    let (status, renamed) = mercury.ask(Method::PATCH, "/api/folders", json!({ "from": "Boat", "to": "Ship/Hull" })).await;
    assert_eq!(status, 200, "{renamed}");
    assert_eq!(mercury.get(&path).await["note"]["folder"], "Ship/Hull");
    assert_eq!(mercury.ask(Method::PATCH, "/api/folders", json!({ "from": "Nowhere", "to": "Else" })).await.0, 404);
    let (status, left) = mercury.ask(Method::DELETE, "/api/folders?name=Ship%2FHull", Value::Null).await;
    assert_eq!(status, 200, "{left}");
    assert!(!left["folders"].as_array().unwrap().contains(&json!("Ship/Hull")));
    // Its notes wait in the Trash, and one that is restored is back where it was.
    assert_eq!(left["trashed"], 1);
    assert_eq!(mercury.ask(Method::GET, &path, Value::Null).await.0, 404);
    let trashed = mercury.get("/api/trash").await["items"][0].clone();
    mercury.post(&format!("/api/trash/{}/restore", id(&trashed)), Value::Null).await;
    assert_eq!(mercury.get(&path).await["note"]["folder"], "Ship/Hull");

    mercury.post("/api/smart-folders", json!({ "id": "sf_1", "name": "Pinned", "icon": "pin", "pinnedOnly": true })).await;
    assert_eq!(mercury.ask(Method::DELETE, "/api/smart-folders/sf_1", Value::Null).await.0, 200);
    assert!(!mercury.get("/api/smart-folders").await.to_string().contains("sf_1"));
}

#[tokio::test]
async fn notes_and_tasks_are_duplicated_and_a_note_is_exported() {
    let mercury = Mercury::open().await;
    let note = mercury.note("Überfahrt 🚢", "Take the *early* ferry.").await;
    let copy = mercury.post(&format!("/api/notes/{}/duplicate", id(&note)), Value::Null).await["note"].clone();
    assert_ne!(copy["id"], note["id"]);
    assert_eq!(copy["body"], note["body"]);
    let task = mercury.post("/api/tasks", json!({ "title": "Book" })).await["task"].clone();
    assert_ne!(mercury.post(&format!("/api/tasks/{}/duplicate", id(&task)), Value::Null).await["task"]["id"], task["id"]);

    let answer = mercury.http.get(format!("{}/api/notes/{}/export", mercury.base, id(&note))).send().await.unwrap();
    let named = answer.headers()["content-disposition"].to_str().unwrap().to_string();
    assert!(named.starts_with("attachment;") && named.contains("filename*=UTF-8''%C3%9Cberfahrt"), "{named}");
    assert!(answer.text().await.unwrap().contains("Take the *early* ferry."));
}

#[tokio::test]
async fn attachments_are_kept_opened_and_locked_with_the_note() {
    let mercury = Mercury::open().await;
    let note = mercury.note("Chart", "See the map.").await;
    let path = format!("/api/notes/{}", id(&note));
    let content = vec![7u8; 9 * 1024 * 1024];
    let encode = |b: &[u8]| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b);
    let made = mercury.post(&format!("{path}/attachments"), json!({ "filename": "Küste.png", "mime": "image/png", "contentBase64": encode(&content) })).await;
    let file = format!("{path}/attachments/{}", id(&made["attachment"]));
    let answer = mercury.http.get(format!("{}{file}", mercury.base)).send().await.unwrap();
    let named = answer.headers()["content-disposition"].to_str().unwrap().to_string();
    assert!(named.starts_with("inline;") && named.contains("K%C3%BCste.png"), "{named}");
    assert_eq!(answer.bytes().await.unwrap(), content);

    let page = mercury.post(&format!("{path}/attachments"), json!({ "filename": "a.svg", "mime": "image/svg+xml", "contentBase64": encode(b"<svg onload=alert(1)>") })).await;
    let answer = mercury.http.get(format!("{}{path}/attachments/{}", mercury.base, id(&page["attachment"]))).send().await.unwrap();
    assert!(answer.headers()["content-disposition"].to_str().unwrap().starts_with("attachment;"));
    assert_eq!(answer.headers()["content-type"], "application/octet-stream");

    mercury.post(&format!("{path}/lock"), json!({ "passphrase": "seven seas west" })).await;
    assert_eq!(mercury.ask(Method::GET, &file, Value::Null).await.0, 422);
    assert_eq!(mercury.ask(Method::POST, &file, json!({ "passphrase": "wrong seas" })).await.0, 401);
    let answer = mercury.http.post(format!("{}{file}", mercury.base)).json(&json!({ "passphrase": "seven seas west" })).send().await.unwrap();
    assert_eq!(answer.bytes().await.unwrap(), content);
    mercury.post(&format!("{path}/unlock"), json!({ "passphrase": "seven seas west", "persistUnlocked": true })).await;
    let (status, left) = mercury.ask(Method::DELETE, &file, Value::Null).await;
    assert_eq!((status, left["note"]["attachments"].as_array().unwrap().len()), (200, 1));
    assert_eq!(mercury.ask(Method::GET, &file, Value::Null).await.0, 404);
}

#[tokio::test]
async fn a_lock_comes_off_without_a_file_only_for_the_files_that_were_named() {
    let mercury = Mercury::open().await;
    let note = mercury.note("Chart", "See the map.").await;
    let path = format!("/api/notes/{}", id(&note));
    mercury.post(&format!("{path}/attachments"), json!({ "filename": "a.txt", "mime": "text/plain", "contentBase64": "cm9wZQ==" })).await;
    let locked = mercury.post(&format!("{path}/lock"), json!({ "passphrase": "seven seas west" })).await;
    std::fs::write(mercury.vault().root().join(locked["note"]["attachments"][0]["path"].as_str().unwrap()), "damaged").unwrap();
    let unlock = |give_up: &str| json!({ "passphrase": "seven seas west", "persistUnlocked": true, "giveUp": give_up });
    let (status, refused) = mercury.ask(Method::POST, &format!("{path}/unlock"), unlock("another list of files")).await;
    assert_eq!(status, 409, "{refused}");
    let opened = mercury.post(&format!("{path}/unlock"), unlock(refused["error"].as_str().unwrap())).await;
    assert_eq!(opened["note"]["locked"], false);
}

#[tokio::test]
async fn notes_lists_locks_meetings_and_questions_work_together() {
    let mercury = Mercury::open().await;
    let created = mercury.post("/api/notes", json!({ "title": "Board Checklist", "folder": "Office", "pinned": true, "body": "- [ ] Approve budget\n- [ ] Secret token zephyr-9988\n", "tags": ["board"] })).await["note"].clone();
    assert_eq!((created["pinned"].as_bool(), created["folder"].as_str()), (Some(true), Some("Office")));
    let path = format!("/api/notes/{}", id(&created));
    let toggled = mercury.post(&format!("{path}/checklist/toggle"), json!({ "index": 0 })).await;
    assert!(toggled["note"]["body"].as_str().unwrap().contains("- [x] Approve budget"));

    assert_eq!(mercury.get("/api/search?q=zephyr-9988").await["results"].as_array().unwrap().len(), 1);
    let locked = mercury.post(&format!("{path}/lock"), json!({ "passphrase": "rain-mac-pass" })).await;
    assert_eq!(locked["note"]["locked"], true);
    assert_eq!(mercury.get("/api/search?q=zephyr-9988").await["results"], json!([]));
    assert_eq!(mercury.ask(Method::POST, &format!("{path}/unlock"), json!({ "passphrase": "wrong-password" })).await.0, 401);
    let opened = mercury.post(&format!("{path}/unlock"), json!({ "passphrase": "rain-mac-pass", "persistUnlocked": false })).await;
    assert!(opened["note"]["body"].as_str().unwrap().contains("zephyr-9988"));

    let meeting = mercury.post("/api/meetings", json!({ "title": "Cache", "transcript": "Decision: Ship the edge cache.\nAction: @alex will verify latency by 2026-12-30." })).await["meeting"].clone();
    assert_eq!(meeting["decisions"].as_array().unwrap().len(), 1);
    let tasks = format!("/api/meetings/{}/actions-to-tasks", id(&meeting));
    let first = mercury.post(&tasks, Value::Null).await;
    assert_eq!((first["createdCount"].as_u64(), first["tasks"][0]["priority"].as_str()), (Some(1), Some("medium")));
    assert_eq!(mercury.post(&tasks, Value::Null).await["createdCount"], 0, "the button may be pressed twice");

    let asked = mercury.post("/api/agent/ask", json!({ "prompt": "Remind me to send the proposal tomorrow at 10" })).await;
    let thread = format!("/api/agent/threads/{}", id(&asked["thread"]));
    let saved = mercury.post(&format!("{thread}/messages/{}/drafts/0", id(&asked["reply"])), json!({ "save": true })).await;
    assert!(saved["thread"]["messages"][1]["toolCalls"].as_array().unwrap().iter().any(|t| t["tool"] == "create_reminder_task" && t["ok"] == true));
    assert_eq!(mercury.ask(Method::DELETE, &thread, Value::Null).await.0, 200);
    assert_eq!(mercury.ask(Method::DELETE, &thread, Value::Null).await.0, 404);
}

#[tokio::test]
async fn a_vault_that_is_away_is_not_started_again() {
    let mercury = Mercury::open().await;
    let (here, away) = (mercury.dir.path().join("vault"), mercury.dir.path().join("away"));
    fs::rename(&here, &away).unwrap();
    for (path, body) in [
        ("/api/notes", json!({ "title": "New", "body": "x" })),
        ("/api/agent/ask", json!({ "prompt": "What is due today?" })),
        ("/api/privacy", json!({ "modelMode": "on_device_only" })),
        ("/api/onboarding/complete", json!({})),
    ] {
        let (status, refusal) = mercury.ask(Method::POST, path, body).await;
        assert!(status == 503 && refusal["detail"].as_str().unwrap().contains("not available right now"), "{path}: {status} {refusal}");
    }
    assert!(!here.exists());
    let other = mercury.dir.path().join("other");
    mercury.post("/api/vault/switch", json!({ "path": other })).await;
    mercury.note("New", "x").await;
    fs::rename(&away, &here).unwrap();
}

#[tokio::test]
async fn a_note_called_matching_can_be_read() {
    let mercury = Mercury::open().await;
    fs::write(mercury.vault().root().join("Notes/matching.md"), "found\n").unwrap();
    let id = mercury.get("/api/overview").await["notes"].as_array().unwrap().iter().find(|n| n["title"] == "matching").unwrap()["id"].clone();
    assert_eq!(id, "matching");
    assert_eq!(mercury.get("/api/notes/matching").await["note"]["title"], "matching");
}

#[tokio::test]
async fn the_folder_is_left_alone_while_no_window_asks() {
    let mercury = Mercury::open().await;
    let before = mercury.vault().revision();
    fs::write(mercury.vault().root().join("Notes/Unasked.md"), "x\n").unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    assert_eq!(mercury.vault().revision(), before);
    mercury.get("/api/changes").await;
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    assert_ne!(mercury.vault().revision(), before);
}

#[tokio::test]
async fn a_folder_edited_elsewhere_is_seen_and_a_new_title_says_what_it_rewrote() {
    let mercury = Mercury::open().await;
    let revision = mercury.get("/api/changes").await["revision"].as_u64().unwrap();
    let root = mercury.vault().root().to_path_buf();
    fs::create_dir_all(root.join("Projects")).unwrap();
    fs::write(root.join("Projects/Outside.md"), "See [[Harbour]].\n- [ ] a tamarillo\n").unwrap();
    let asked = std::time::Instant::now();
    while mercury.get("/api/changes").await["revision"] == revision {
        assert!(asked.elapsed().as_secs_f64() < 2.0, "not seen");
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let found = mercury.get("/api/matching-notes?words=tamarillo&checklist=true").await;
    assert_eq!(found["ids"].as_array().unwrap().len(), 1, "{found}");

    let note = mercury.note("Harbour", "x").await;
    let saved = mercury.post("/api/notes", json!({ "id": note["id"], "title": "Port" })).await;
    assert_eq!(saved["renamed"]["links"], 1, "{saved}");
    assert!(fs::read_to_string(root.join("Projects/Outside.md")).unwrap().contains("[[Port]]"));
}

#[tokio::test]
async fn a_copy_of_the_folder_is_opened_only_after_the_person_says_which_it_is() {
    let mercury = Mercury::open().await;
    let copy = mercury.dir.path().join("copy");
    fs::create_dir_all(copy.join(".noura")).unwrap();
    fs::copy(mercury.dir.path().join("vault/.noura/workspace.yaml"), copy.join(".noura/workspace.yaml")).unwrap();
    let (status, question) = mercury.ask(Method::POST, "/api/vault/switch", json!({ "path": copy })).await;
    assert_eq!(status, 409, "{question}");
    assert!(question["twin"].as_str().unwrap().ends_with("vault"), "{question}");
    assert!(question["detail"].as_str().unwrap().contains("copy"), "{question}");
    let opened = mercury.post("/api/vault/switch", json!({ "path": copy, "copy": "this" })).await;
    assert!(opened["overview"]["workspace_path"].as_str().unwrap().ends_with("copy"), "{opened}");
}

#[tokio::test]
async fn a_folder_of_notes_is_left_as_it_was_by_the_running_server() {
    let mercury = Mercury::open().await;
    let root = mercury.dir.path().join("obsidian");
    let files = [(".obsidian/app.json", "{}"), ("Home.md", "[[Plan]]\n"), ("Projects/Plan.md", "- [ ] sail\n")];
    for (rel, text) in files {
        fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
        fs::write(root.join(rel), text).unwrap();
    }
    mercury.post("/api/vault/switch", json!({ "path": root })).await;
    for path in ["/api/overview", "/api/insights", "/api/alerts", "/api/hindsight/graph", "/api/agent/threads", "/api/search?q=sail"] {
        mercury.get(path).await;
    }
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let mut found = Vec::new();
    let mut open = vec![root.clone()];
    while let Some(folder) = open.pop() {
        for path in fs::read_dir(folder).unwrap().flatten().map(|entry| entry.path()) {
            let rel = path.strip_prefix(&root).unwrap().to_string_lossy().into_owned();
            if rel.starts_with(".noura") {
                continue;
            }
            if path.is_dir() {
                open.push(path);
            } else {
                assert_eq!(files.iter().find(|f| f.0 == rel).map(|f| f.1.to_string()), Some(fs::read_to_string(&path).unwrap()), "{rel}");
                found.push(rel);
            }
        }
    }
    assert_eq!(found.len(), files.len(), "{found:?}");
}

#[tokio::test]
async fn a_conversation_does_not_keep_the_text_of_a_locked_note() {
    let mercury = Mercury::open().await;
    let asked = mercury.post("/api/agent/ask", json!({ "prompt": "Remember that the harbour gate opens with zephyr-9988" })).await;
    let note = mercury.save_draft(&asked).await;
    let thread = id(&asked["thread"]);
    let again = mercury.post("/api/agent/ask", json!({ "prompt": "What opens the harbour gate?", "threadId": thread })).await;
    assert!(again["reply"].to_string().contains("zephyr-9988"), "{again}");
    mercury.post("/api/agent/ask", json!({ "prompt": "What is due today?", "threadId": thread })).await;

    mercury.post(&format!("/api/notes/{note}/lock"), json!({ "passphrase": "rain-mac-pass" })).await;
    let kept = mercury.get("/api/agent/threads").await;
    // The whole conversation is hidden, also what did not quote the note: any later message of it
    // could retell it.
    assert!(!kept.to_string().contains("zephyr-9988") && !kept.to_string().contains("What is due today?"), "{kept}");
    let messages = kept["threads"][0]["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 6);
    assert!(messages.iter().all(|m| m["text"] == "This part of the conversation used a note that is locked now."), "{kept}");
}

#[tokio::test]
async fn a_folder_closed_to_agents_is_left_out_of_answers_and_stays_for_the_person() {
    let mercury = Mercury::open().await;
    // As a workspace of the app does, so that there is a record of actions to write into.
    let db = mercury.dir.path().join("mercury.db");
    let store = crew_core::Store::open(&db, std::sync::Arc::new(crew_core::Config::default())).unwrap();
    store.write(|db| Ok(db.execute("INSERT INTO accounts(address,name) VALUES('you@example.com','You')", [])?)).unwrap();
    crew_core::actions::follow(mercury.vault().root(), &db, "you@example.com");
    let saved = mercury.post("/api/notes", json!({ "title": "Harbour gate", "body": "It opens with zephyr-9988", "folder": "Private" })).await;
    let note = id(&saved["note"]).to_string();
    let question = json!({ "prompt": "What opens the harbour gate?" });
    assert!(mercury.post("/api/agent/ask", question.clone()).await["reply"].to_string().contains("zephyr-9988"));

    mercury.post("/api/folders/closed", json!({ "name": "Private", "closed": true })).await;
    assert_eq!(mercury.get("/api/folders/closed").await["folders"], json!(["Private"]));
    let answer = mercury.post("/api/agent/ask", question.clone()).await["reply"].to_string();
    assert!(!answer.contains("zephyr-9988") && !answer.contains("Harbour gate**"), "{answer}");
    // The person still opens it, finds it and sees it beside other notes.
    assert_eq!(mercury.get(&format!("/api/notes/{note}")).await["note"]["title"], "Harbour gate");
    assert!(mercury.get("/api/search?q=zephyr-9988").await.to_string().contains(&note));
    mercury.get(&format!("/api/notes/{note}/related")).await;
    let told = mercury.get(&format!("/api/notes/{note}/readers")).await;
    assert_eq!((told["closedFolder"].as_str(), told["closed"].as_bool()), (Some("Private"), Some(false)));
    assert!(told["since"].as_i64().unwrap() > 0 && told["readers"] == json!([]), "{told}");

    mercury.post("/api/folders/closed", json!({ "name": "Private", "closed": false })).await;
    let told = mercury.post(&format!("/api/notes/{note}/closed"), json!({ "closed": true })).await;
    assert_eq!((told["closedFolder"].as_str(), told["closed"].as_bool()), (None, Some(true)));
    assert!(!mercury.post("/api/agent/ask", question).await["reply"].to_string().contains("zephyr-9988"));
    // Each change of who may read is in the record.
    let rows: i64 = rusqlite::Connection::open(&db).unwrap().query_row("SELECT count(*) FROM action_record WHERE kind='setting'", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 3);
}

#[tokio::test]
async fn a_lock_that_reports_a_readable_file_names_the_readable_copies_too() {
    let mercury = Mercury::open().await;
    let note = mercury.note("Quinceplum", "first").await;
    let path = format!("/api/notes/{}", id(&note));
    mercury.post(&format!("{path}/attachments"), json!({ "filename": "a.txt", "mime": "text/plain", "contentBase64": "cm9wZQ==" })).await;
    // A copy made by hand uses the same attachment, so it stays readable and the lock says so.
    let root = mercury.vault().root().to_path_buf();
    let original = mercury.get(&path).await;
    let stored = original["note"]["path"].as_str().or_else(|| original["path"].as_str()).unwrap().to_string();
    std::fs::copy(root.join(&stored), root.join("Notes/Quinceplum copied.md")).unwrap();
    mercury.vault().sync_index().unwrap();
    let (status, answer) = mercury.ask(Method::POST, &format!("{path}/lock"), json!({ "passphrase": "rain-mac-pass" })).await;
    let answer = answer.to_string();
    assert_eq!(status, 409, "{answer}");
    assert!(answer.contains("still readable") && answer.contains("Readable copies remain") && answer.contains("Quinceplum copied.md"), "{answer}");
}

#[tokio::test]
async fn a_lock_that_arrives_from_another_computer_leaves_the_conversations_too() {
    let mercury = Mercury::open().await;
    let asked = mercury.post("/api/agent/ask", json!({ "prompt": "Remember that the harbour gate opens with zephyr-9988" })).await;
    let note = mercury.save_draft(&asked).await;
    // Locked without this server's lock route, as a synced file is.
    mercury.vault().lock_note(&note, "rain-mac-pass").unwrap();
    let kept = mercury.get("/api/agent/threads").await;
    assert!(!kept.to_string().contains("zephyr-9988"), "{kept}");
}

#[tokio::test]
async fn a_note_carries_a_version_and_an_edit_of_an_older_one_is_refused() {
    let mercury = Mercury::open().await;
    let note = mercury.note("Plan", "one").await;
    let save = |body: &str| json!({ "id": note["id"], "body": body, "version": note["version"] });
    let newer = mercury.post("/api/notes", save("two")).await;
    assert!(newer["note"]["version"] != note["version"] && newer["note"]["version"].is_string(), "{newer}");
    assert_eq!(mercury.ask(Method::POST, "/api/notes", save("three")).await.0, 409);
}

#[tokio::test]
async fn assistants_need_a_token_and_get_what_it_allows() {
    let mercury = Mercury::open().await;
    let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} });
    let answer = mercury.http.post(format!("{}/mcp", mercury.base)).json(&list).send().await.unwrap();
    assert_eq!((answer.status().as_u16(), answer.headers()["www-authenticate"].to_str().unwrap()), (401, "Bearer"));

    let made = mercury.post("/api/connect/clients", json!({ "name": "My script", "access": "full" })).await;
    let token = made["token"].as_str().unwrap();
    // What each level sees comes from the tool table itself, so a tool added there is expected here too.
    let names = |tools: &Value| -> Vec<String> {
        tools.as_array().unwrap().iter().map(|tool| tool["name"].as_str().unwrap().to_string()).collect()
    };
    let table = |access: mcp_server::clients::Access| names(&Value::Array(mcp_server::tools::definitions(access)));
    let listed_for = async |token: &str| {
        let answer = mercury.http.post(format!("{}/mcp", mercury.base)).bearer_auth(token).json(&list).send().await.unwrap();
        let body: Value = answer.json().await.unwrap();
        body["result"]["tools"].clone()
    };
    let (read, append, full) = (table(mcp_server::clients::Access::Read), table(mcp_server::clients::Access::Append), table(mcp_server::clients::Access::Full));
    // The two Hindsight tools only read, so every level sees them and none of them gains a change.
    for name in ["recall_context", "reflect_context"] {
        assert!(read.iter().any(|t| t == name), "{name} is missing from what a key that only reads sees: {read:?}");
    }
    for tool in mcp_server::tools::definitions(mcp_server::clients::Access::Read) {
        assert_eq!(tool["annotations"]["readOnlyHint"], true, "{tool}");
        assert_eq!(tool["annotations"]["destructiveHint"], false, "{tool}");
    }
    assert!(read.iter().all(|t| append.contains(t)) && append.iter().all(|t| full.contains(t)), "a wider key never sees less");
    assert!(append.iter().filter(|t| !read.contains(t)).all(|t| ["write_note", "create_task", "run_orb"].contains(&t.as_str())), "{append:?}");
    assert!(full.iter().filter(|t| !append.contains(t)).all(|t| ["link_mention", "update_task_status"].contains(&t.as_str())), "{full:?}");

    let privacy = mercury.get("/api/privacy").await;
    assert_eq!(privacy["mcpSafeAppendOnly"], true, "the switch for safe assistants is on in a new vault: {privacy}");
    let safe = listed_for(token).await;
    assert_eq!(names(&safe), append, "a full key is held to what append allows while the switch for safe assistants is on");
    let mut open = privacy.clone();
    open["mcpSafeAppendOnly"] = false.into();
    mercury.post("/api/privacy", open).await;
    assert_eq!(names(&listed_for(token).await), full, "with the switch off, a full key sees every tool");
    let client = format!("/api/connect/clients/{}", id(&made["client"]));
    assert_eq!(mercury.ask(Method::PATCH, &client, json!({ "access": "read" })).await.0, 200);
    let only_reads = listed_for(token).await;
    assert_eq!(names(&only_reads), read, "a key set to read sees only the tools that read");
    assert!(only_reads.as_array().unwrap().iter().all(|tool| tool["annotations"]["readOnlyHint"] == true), "{only_reads}");
    let listed = mercury.get("/api/connect/clients").await;
    assert!(listed["clients"][0]["name"] == "My script" && !listed.to_string().contains(token), "{listed}");
    assert_eq!(names(&mercury.get("/api/connect/tools").await["tools"]), full);

    // Mercury as a server for another Mercury.
    let added = mercury.post("/api/custom-mcp", json!({ "name": "Loopback", "url": format!("{}/mcp", mercury.base), "bearerToken": token })).await;
    assert_eq!((added["server"]["status"].as_str(), added["server"]["tools"].as_array().unwrap().len()), (Some("connected"), read.len()), "{added}");

    assert_eq!(mercury.ask(Method::DELETE, &client, Value::Null).await.0, 200);
    assert!(listed_for(token).await.is_null(), "a removed key lists no tools");
    assert_eq!(mercury.ask(Method::DELETE, &client, Value::Null).await.0, 404);
    assert_eq!(mercury.ask(Method::POST, "/api/connect/install", json!({ "client_id": "nobody" })).await.0, 400);
}

#[tokio::test]
async fn automations_start_from_events_and_from_the_clock() {
    let mercury = Mercury::open().await;
    let make = |name: &str, how: Value| {
        let mut body = json!({ "name": name, "instructions": "Look for sails.", "tools": ["notes__search"] });
        body.as_object_mut().unwrap().extend(how.as_object().unwrap().clone());
        body
    };
    mercury.post("/api/orbs", make("On notes", json!({ "triggers": ["event note.created"] }))).await;
    mercury.post("/api/orbs", make("Often", json!({ "triggers": ["schedule */5 * * * *"] }))).await;
    mercury.note("Sails", "Two sails").await;
    for _ in 0..100 {
        if !mercury.get("/api/orbs").await["runs"].as_array().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let after_note = mercury.get("/api/orbs").await["runs"].clone();
    assert_eq!(after_note.as_array().unwrap().len(), 1, "{after_note}");

    let now = chrono::Local::now();
    background::tick(&mercury.state, now - chrono::Duration::minutes(5), now).await;
    assert_eq!(mercury.get("/api/orbs").await["runs"].as_array().unwrap().len(), 2);
    background::tick(&mercury.state, now - chrono::Duration::minutes(5), now).await;
    assert_eq!(mercury.get("/api/orbs").await["runs"].as_array().unwrap().len(), 2, "the same time runs once");
}

#[tokio::test]
async fn connected_folders_are_read_again_and_refusals_say_what_to_do() {
    let mercury = Mercury::open().await;
    let folder = mercury.dir.path().join("Obsidian");
    fs::create_dir_all(folder.join(".obsidian")).unwrap();
    fs::write(folder.join("Tide.md"), "High water at six.").unwrap();
    let synced = mercury.post("/api/connectors/obsidian/sync", json!({ "customPath": folder })).await;
    assert_eq!(synced["report"]["added"], 1, "{synced}");
    assert_eq!(mercury.get("/api/search?q=high+water").await["results"][0]["title"], "Tide");

    let (status, refusal) = mercury.ask(Method::POST, "/api/connectors/messages/sync", json!({ "customPath": mercury.dir.path().join("none.db") })).await;
    assert_eq!((status, refusal["kind"].as_str()), (400, Some("missing")), "{refusal}");
    assert!(refusal["detail"].is_string() && refusal["settingsPath"].is_null());
    assert_eq!(mercury.ask(Method::PATCH, "/api/connectors/obsidian", json!({ "paused": true })).await.0, 200);
    assert_eq!(mercury.ask(Method::POST, "/api/connectors/obsidian/sync", Value::Null).await.1["kind"], "paused");
    let left = mercury.post("/api/connectors/obsidian/disconnect", json!({ "removeSyncedCopies": true })).await;
    assert_eq!(left["removedCopies"], 1);
    assert_eq!(mercury.get("/api/trash").await["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn the_search_model_is_downloaded_only_after_a_yes() {
    let mercury = Mercury::open().await;
    let status = mercury.get("/api/search/model").await;
    assert_eq!((status["engine"].as_str(), status["installed"].as_bool(), status["downloading"].as_bool()), (Some("keyword"), Some(false), Some(false)));
    assert!(status["totalBytes"].as_u64().unwrap() > 20_000_000 && status["license"] == "MIT", "{status}");
    for answer in [json!({}), json!({ "agreed": false })] {
        assert_eq!(mercury.ask(Method::POST, "/api/search/model", answer).await.0, 422);
    }
    assert_eq!(mercury.get("/api/search/model").await["downloading"], false);
}

#[tokio::test]
async fn links_are_kept_without_what_does_not_belong_in_a_note() {
    let mercury = Mercury::open().await;
    let saved = mercury.post("/api/capture/link", json!({ "url": "https://kim:secret@www.example.org/tides?day=1", "note": "Tide table" })).await["note"].clone();
    assert_eq!((saved["title"].as_str(), saved["folder"].as_str()), (Some("Link: example.org"), Some("Inbox")));
    assert!(saved["body"].as_str().unwrap().contains("https://www.example.org/tides?day=1") && !saved.to_string().contains("secret"), "{saved}");
    for url in ["file:///etc/passwd", "javascript:alert(1)", "tides"] {
        assert_eq!(mercury.ask(Method::POST, "/api/capture/link", json!({ "url": url })).await.0, 422, "{url}");
    }
}

#[tokio::test]
async fn another_vault_can_be_opened() {
    let mercury = Mercury::open().await;
    mercury.note("Only here", "one").await;
    let own = workspace_core::state::base_dir();
    let (status, _) = mercury.ask(Method::POST, "/api/vault/switch", json!({ "path": own })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "a vault may not hold Mercury's own database");
    let (status, refusal) = mercury.ask(Method::POST, "/api/vault/switch", json!({ "path": "notes" })).await;
    assert_eq!(status, 422, "{refusal}");
    let path = mercury.dir.path().join("second");
    let opened = mercury.post("/api/vault/switch", json!({ "path": path, "name": "Second" })).await;
    assert_eq!(opened["overview"]["notes"].as_array().unwrap().len(), 1);
    assert_eq!(mercury.get("/api/search?q=only+here").await["results"], json!([]));
    mercury.vault().save_note(NoteEdit { title: Some("There".into()), ..Default::default() }).unwrap();
    assert_eq!(mercury.get("/api/overview").await["notes"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_request_without_a_host_is_refused_with_the_hardened_headers() {
    use std::io::{Read, Write};
    let mercury = Mercury::open().await;
    let address = mercury.base.trim_start_matches("http://").to_owned();
    let answer = tokio::task::spawn_blocking(move || {
        let mut stream = std::net::TcpStream::connect(address).unwrap();
        write!(stream, "GET /api/health HTTP/1.0\r\n\r\n").unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer.to_lowercase()
    })
    .await
    .unwrap();
    assert!(answer.starts_with("http/1.0 403"), "{answer}");
    assert!(answer.contains("x-frame-options: deny") && answer.contains("x-content-type-options: nosniff"), "{answer}");
}

#[tokio::test]
async fn security_middleware_blocks_dns_rebinding_csrf_and_ssrf_and_seals_pat() {
    let mercury = Mercury::open().await;
    let (client, base) = (&mercury.http, &mercury.base);

    // 1. Malicious website Origin header -> 403 Forbidden
    let csrf = client
        .get(format!("{base}/api/overview"))
        .header("Origin", "https://evil.com")
        .send()
        .await
        .unwrap();
    assert_eq!(csrf.status(), StatusCode::FORBIDDEN);

    // 2. DNS-rebinding Host header -> 403 Forbidden
    let rebind = client
        .get(format!("{base}/api/overview"))
        .header("Host", "attacker.evil:47200")
        .send()
        .await
        .unwrap();
    assert_eq!(rebind.status(), StatusCode::FORBIDDEN);

    // 3. Valid Tauri Origin -> 200 OK + hardened security headers
    let ok = client
        .get(format!("{base}/api/health"))
        .header("Origin", "tauri://localhost")
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    assert_eq!(
        ok.headers().get("x-frame-options").and_then(|v| v.to_str().ok()),
        Some("DENY")
    );
    assert_eq!(
        ok.headers().get("x-content-type-options").and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );

    // 4. SSRF attempt to cloud metadata via Custom MCP -> rejected
    let ssrf = client
        .post(format!("{base}/api/custom-mcp"))
        .json(&json!({
            "name": "Metadata Probe",
            "url": "https://169.254.169.254/latest/meta-data"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(ssrf.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn ask_saves_nothing_until_a_person_says_so() {
    let mercury = Mercury::open().await;
    let mut drafted = Vec::new();
    for prompt in ["Remember that the gate opens at noon", "Remind me to oil the winch tomorrow"] {
        let asked = mercury.post("/api/agent/ask", json!({ "prompt": prompt })).await;
        drafted.push(format!("/api/agent/threads/{}/messages/{}/drafts/0", id(&asked["thread"]), id(&asked["reply"])));
    }
    let count = || (mercury.vault().load_notes().len(), mercury.vault().load_tasks().len());
    assert_eq!(count(), (1, 0), "a draft is not a note or a task");
    let thread = mercury.post(&drafted[0], json!({ "save": true })).await["thread"].clone();
    assert_eq!(thread["messages"][1]["drafts"][0]["state"], "saved", "{thread}");
    assert_eq!(count(), (2, 0));
    assert_eq!(mercury.ask(Method::POST, &drafted[0], json!({ "save": true })).await.0, 409, "saved once");
    let thread = mercury.post(&drafted[1], json!({ "save": false })).await["thread"].clone();
    assert_eq!(thread["messages"][1]["drafts"][0]["state"], "discarded");
    assert_eq!(mercury.ask(Method::POST, &drafted[1], json!({ "save": true })).await.0, 409);
    assert_eq!(count(), (2, 0));
}

#[tokio::test]
async fn tidy_folders_lists_moves_and_undoes() {
    let mercury = Mercury::open().await;
    let root = mercury.vault().root().to_path_buf();
    // As an earlier version saved it: a folder by name, the file directly in Notes.
    fs::write(root.join("Notes/Old.md"), "---\nid: \"note_old\"\nfolder: \"Work\"\n---\n\nStays.\n").unwrap();
    let plan = mercury.get("/api/tidy").await;
    assert_eq!((plan["moves"][0]["from"].as_str(), plan["moves"][0]["to"].as_str()), (Some("Notes/Old.md"), Some("Notes/Work/Old.md")), "{plan}");
    let done = mercury.post("/api/tidy", json!({ "moves": plan["moves"] })).await;
    assert_eq!(done["moved"].as_array().unwrap().len(), 1, "{done}");
    assert!(root.join("Notes/Work/Old.md").exists() && !root.join("Notes/Old.md").exists());
    assert_eq!(mercury.get("/api/tidy").await["canUndo"], true);
    let back = mercury.post("/api/tidy/undo", json!({})).await;
    assert_eq!(back["moved"].as_array().unwrap().len(), 1, "{back}");
    assert!(root.join("Notes/Old.md").exists() && !root.join("Notes/Work").exists());
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_lock_that_fails_at_a_late_step_still_clears_the_conversations() {
    let mercury = Mercury::open().await;
    let asked = mercury.post("/api/agent/ask", json!({ "prompt": "Remember that the harbour gate opens with zephyr-9988" })).await;
    let note = mercury.save_draft(&asked).await;
    mercury.post("/api/agent/ask", json!({ "prompt": "What opens the harbour gate?", "threadId": id(&asked["thread"]) })).await;
    let vault = mercury.vault();
    let file = vault.add_note_attachment(&note, "gate.txt", "text/plain", b"zephyr-9988").unwrap().1;
    let file = vault.root().join(file.path);
    let flag = |flag: &str| assert!(std::process::Command::new("chflags").arg(flag).arg(&file).status().unwrap().success());
    // It can be read but not removed, which is found out after the note was written locked.
    flag("uchg");
    let (status, answer) = mercury.ask(Method::POST, &format!("/api/notes/{note}/lock"), json!({ "passphrase": "rain-mac-pass" })).await;
    let alerts = mercury.get("/api/alerts").await.to_string();
    flag("nouchg");
    assert!(status >= 400 && answer.to_string().contains("is locked") && answer.to_string().contains("gate.txt"), "{status} {answer}");
    assert!(alerts.contains("still readable") && alerts.contains("gate.txt"), "{alerts}");
    assert!(vault.note(&note).unwrap().locked);
    for chat in fs::read_dir(vault.root().join(".rain/chats")).unwrap() {
        let text = fs::read_to_string(chat.unwrap().path()).unwrap();
        assert!(!text.contains("zephyr-9988"), "{text}");
    }
}

#[tokio::test]
async fn older_versions_are_listed_shown_and_restored() {
    let mercury = Mercury::open().await;
    let note = mercury.note("Keel", "first").await;
    let path = format!("/api/notes/{}", id(&note));
    mercury.post("/api/notes", json!({ "id": note["id"], "body": "second" })).await;
    let kept = mercury.get(&format!("{path}/versions")).await["versions"][0].clone();
    assert_eq!(kept["title"], "Keel");
    let version = format!("{path}/versions/{}", id(&kept));
    assert_eq!(mercury.get(&version).await["version"]["body"], "first");
    assert_eq!(mercury.ask(Method::POST, &format!("{version}/restore"), json!({ "version": "old" })).await.0, 409);
    assert_eq!(mercury.post(&format!("{version}/restore"), json!({})).await["note"]["body"].as_str().unwrap().trim(), "first");
    assert_eq!(mercury.get(&format!("{path}/versions")).await["versions"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_note_becomes_a_template_that_is_read_and_removed() {
    let mercury = Mercury::open().await;
    let note = mercury.note("Monday", "## Agenda").await;
    mercury.post(&format!("/api/notes/{}/template", id(&note)), json!({ "name": "Weekly" })).await;
    assert_eq!(mercury.get("/api/templates").await["templates"], json!(["Weekly"]));
    assert_eq!(mercury.get("/api/templates/Weekly").await["body"], "## Agenda\n");
    assert_eq!(mercury.ask(Method::DELETE, "/api/templates/Weekly", Value::Null).await.0, 200);
    assert_eq!(mercury.ask(Method::GET, "/api/templates/Weekly", Value::Null).await.0, 404);
    assert_eq!(mercury.get("/api/trash").await["items"][0]["kind"], "template");
}

#[tokio::test]
async fn a_locked_note_is_saved_locked_with_its_passphrase() {
    let mercury = Mercury::open().await;
    let note = mercury.note("Keel", "first").await;
    let path = format!("/api/notes/{}", id(&note));
    let pass = "a long passphrase";
    mercury.post(&format!("{path}/lock"), json!({ "passphrase": pass })).await;
    let open = mercury.post(&format!("{path}/unlock"), json!({ "passphrase": pass })).await["note"].clone();
    let mut edit = json!({ "passphrase": "not the one", "title": "Keel", "body": "quinceplum", "tags": [], "version": open["version"] });
    assert_eq!(mercury.ask(Method::POST, &format!("{path}/locked"), edit.clone()).await.0, 401);
    edit["passphrase"] = pass.into();
    let saved = mercury.post(&format!("{path}/locked"), edit).await["note"].clone();
    assert_eq!((saved["body"].as_str(), saved["locked"].as_bool()), (Some("quinceplum"), Some(true)));
    let stored = mercury.get(&path).await;
    assert!(!stored.to_string().contains("quinceplum"), "{stored}");
}

#[tokio::test]
async fn a_phrase_for_a_day_does_not_stop_the_tasks_of_a_meeting() {
    let mercury = Mercury::open().await;
    let transcript = "Action: Call the yard by friday\nAction: Send the offer by tomorrow\nAction: Book the crane by 2026-13-45\nAction: Pay the fee";
    let meeting = mercury.post("/api/meetings", json!({ "title": "Yard", "transcript": transcript, "date": "2026-03-04" })).await["meeting"].clone();
    let made = mercury.post(&format!("/api/meetings/{}/actions-to-tasks", id(&meeting)), Value::Null).await;
    let tasks = made["tasks"].as_array().unwrap();
    let due: Vec<_> = tasks.iter().map(|t| t["due"].as_str()).collect();
    assert_eq!(due, [None, Some("2026-03-05"), None, None], "{made}");
    assert!(tasks[0]["body"].as_str().unwrap().contains("by friday"), "{made}");
}

#[tokio::test]
async fn a_task_and_its_meeting_action_stay_one_thing() {
    let mercury = Mercury::open().await;
    let meeting = mercury.post("/api/meetings", json!({ "title": "Yard", "transcript": "Action: Call the yard\nAction: Pay the fee" })).await["meeting"].clone();
    let path = format!("/api/meetings/{}", id(&meeting));
    let made = mercury.post(&format!("{path}/actions-to-tasks"), Value::Null).await;
    let task = id(&made["tasks"][0]).to_string();
    assert_eq!(mercury.ask(Method::PATCH, &format!("/api/tasks/{task}"), json!({ "title": "Ring the yard" })).await.0, 200);
    assert_eq!(mercury.ask(Method::PATCH, &path, json!({ "title": "Harbour" })).await.0, 200);
    assert_eq!(mercury.post(&format!("{path}/actions-to-tasks"), Value::Null).await["createdCount"], 0);
    assert_eq!(mercury.ask(Method::PATCH, &format!("/api/tasks/{task}"), json!({ "status": "done" })).await.0, 200);
    let actions = mercury.vault().meeting(id(&meeting)).unwrap().action_items;
    assert_eq!(actions.iter().map(|a| (a.text.as_str(), a.done)).collect::<Vec<_>>(), [("Call the yard", true), ("Pay the fee", false)]);
}

#[tokio::test]
async fn a_recording_makes_one_note_however_often_it_is_finished() {
    let mercury = Mercury::open().await;
    let body = json!({ "title": "Yard", "transcript": "You: Hello", "recording": "rec-1" });
    let first = mercury.post("/api/meetings", body.clone()).await;
    let again = mercury.post("/api/meetings", body).await;
    assert_eq!(id(&first["meeting"]), id(&again["meeting"]));
    assert_eq!(mercury.get("/api/meetings").await["meetings"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn today_is_the_day_in_the_chosen_time_zone() {
    let mercury = Mercury::open().await;
    let day = chrono::NaiveDate::from_ymd_opt(2001, 5, 4).unwrap();
    assert!(mercury.state.chosen_day.set(Box::new(move || Some(day))).is_ok());
    mercury.post("/api/tasks", json!({ "title": "Call", "due": "2001-05-04" })).await;
    let alerts = mercury.get("/api/alerts").await.to_string();
    assert!(alerts.contains("Due today"), "{alerts}");
    assert!(mercury.get("/api/overview").await["insights"]["insights"].to_string().contains("Due today"));
    let asked = mercury.post("/api/agent/ask", json!({ "prompt": "Remind me to ring tomorrow" })).await;
    assert!(asked.to_string().contains("2001-05-05"), "{asked}");
}

#[tokio::test]
async fn a_link_is_kept_when_reading_its_page_needs_a_yes_and_anything_else_is_kept_at_once() {
    let mercury = Mercury::open().await;
    // On-device only is how Mercury starts, so nothing is contacted.
    let saved = mercury.post("/api/capture/link", json!({ "url": "https://www.example.org/tides" })).await;
    assert_eq!(saved["page"]["read"], false, "{saved}");
    assert!(saved["page"]["ask"].as_str().is_some_and(|ask| ask.contains("example.org")), "{saved}");
    let id = saved["note"]["id"].clone();
    let (status, refusal) = mercury.ask(Method::POST, "/api/capture/page", json!({ "id": id })).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refusal}");
    assert_eq!(refusal["ask"], saved["page"]["ask"]);

    let kept = mercury.post("/api/capture", json!({ "text": "Order the sailcloth" })).await;
    assert_eq!(kept["message"], "Saved, and searchable.");
    assert_eq!(mercury.get("/api/search?q=sailcloth").await["results"][0]["title"], "Order the sailcloth");
    let file = mercury.post("/api/capture", json!({ "name": "a.txt", "contentBase64": "c3Bpbm5ha2Vy", "folder": "Boat" })).await;
    assert_eq!(file["notes"][0]["title"], "a", "{file}");
    // More than a plain request may carry.
    let large = mercury.post("/api/capture", json!({ "name": "big.txt", "contentBase64": "YWJj".repeat(1_000_000) })).await;
    assert_eq!(large["notes"].as_array().unwrap().len(), 1, "{large}");
}

#[tokio::test]
async fn a_feed_asks_before_it_is_read() {
    let mercury = Mercury::open().await;
    // On-device only is how Mercury starts.
    let watched = json!({ "watchedFolders": ["https://feeds.example.org/harbour.xml"] });
    let (status, changed) = mercury.ask(Method::PATCH, "/api/connectors/feeds", watched).await;
    assert_eq!(status, 200, "{changed}");
    let (status, refusal) = mercury.ask(Method::POST, "/api/connectors/feeds/sync", json!({})).await;
    assert_eq!(status, 403, "{refusal}");
    assert!(refusal["ask"].as_str().is_some_and(|ask| ask.contains("feeds.example.org")), "{refusal}");
}

/// `/mcp` as a server's door hands it on: with something that says whether the key still stands.
/// `stands` is told how often it was asked before.
async fn outside(stands: impl Fn(usize) -> bool + Send + Sync + 'static) -> (TempDir, WorkspaceVault, reqwest::RequestBuilder) {
    let dir = tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    let (_, token) = mcp_server::clients::issue(&vault, "other", "Busy", mcp_server::clients::Access::Append).unwrap();
    let state = AppState::new(vault.clone(), "/opt/mercury".into(), "http://127.0.0.1:1".into());
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let stands = move || stands(asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst));
    let layer = axum::Extension(crate::connect_routes::Stands(std::sync::Arc::new(stands)));
    let app = crate::connect_routes::router().layer(layer).with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}/mcp", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "create_task", "arguments": {"title": "Flood"}}});
    let request = reqwest::Client::new().post(address).bearer_auth(token).json(&vec![call; 10]);
    (dir, vault, request)
}

#[tokio::test]
async fn a_list_of_calls_stops_when_the_key_it_came_with_ends() {
    let (_dir, vault, request) = outside(|asked| asked < 3).await;
    assert_eq!(request.send().await.unwrap().status(), 401);
    assert_eq!(vault.load_tasks().len(), 3);
}

#[tokio::test]
async fn a_key_that_ends_during_long_work_gets_no_answer_and_no_more_work() {
    // The first look takes two seconds, as long work does. By the next one the key has ended.
    let (_dir, vault, request) = outside(|asked| {
        if asked == 0 {
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        asked == 0
    })
    .await;
    assert_eq!(request.send().await.unwrap().status(), 401);
    assert_eq!(vault.load_tasks().len(), 0, "it was looked at while the work went on");
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    assert_eq!(vault.load_tasks().len(), 1);
}

#[tokio::test]
async fn work_stops_when_the_caller_has_gone() {
    let (_dir, vault, request) = outside(|asked| {
        if asked == 0 {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        true
    })
    .await;
    assert!(request.timeout(std::time::Duration::from_millis(300)).send().await.is_err());
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    assert_eq!(vault.load_tasks().len(), 1);
}

/// An archive is received before the turn to unpack it is taken.
#[tokio::test]
async fn an_archive_that_stops_arriving_keeps_nobody_else_waiting() {
    use std::io::{Read, Write};
    let mercury = Mercury::open().await;
    let address = mercury.base.trim_start_matches("http://").to_owned();
    let mut first = std::net::TcpStream::connect(&address).unwrap();
    write!(first, "POST /api/import/noura HTTP/1.1\r\nhost: {address}\r\nconnection: close\r\ncontent-length: 10\r\n\r\nhalf.").unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let soon = std::time::Duration::from_secs(10);
    let other = Mercury::open().await;
    let second = other.http.post(format!("{}/api/import/noura", other.base)).body("no archive").send();
    let second = tokio::time::timeout(soon, second).await.expect("another person's import did not wait");
    assert_eq!(second.unwrap().status(), 422);
    // The same person is told to wait for the first one, so that only one of theirs is on its way.
    let again = mercury.http.post(format!("{}/api/import/noura", mercury.base)).body("no archive").send();
    let again = tokio::time::timeout(soon, again).await.expect("an answer to a second upload").unwrap();
    assert_eq!(again.status(), 409);
    write!(first, "rest.").unwrap();
    let answer = tokio::task::spawn_blocking(move || {
        let mut answer = String::new();
        first.read_to_string(&mut answer).unwrap();
        answer
    })
    .await
    .unwrap();
    assert!(answer.starts_with("HTTP/1.1 422"), "{answer}");
}
