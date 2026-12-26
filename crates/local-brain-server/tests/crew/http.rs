use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crew_core::Config;
use reqwest::Method;
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, Server, config, refused};

#[tokio::test]
async fn scope_and_membership_checks() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let other = case.serve(OTHER).await;
    let api = format!("/api/w/{wid}");
    assert_eq!(refused(other.try_get(&api).await, 404).await, "This workspace isn’t available.");
    me.act(&wid, "people.invite", json!({"address": OTHER})).await;
    refused(other.try_get(&api).await, 404).await;
    let invited = other.get("/api/session").await;
    assert_eq!(invited["invitations"][0]["inviter"], OWNER);
    assert_eq!(other.post(&format!("/api/invitations/{wid}"), json!({"accept": true})).await, json!({"accepted": true}));
    refused(other.try_post(&format!("/api/invitations/{wid}"), json!({"accept": true})).await, 404).await;
    let seen = other.get(&api).await;
    assert_eq!((&seen["role"], &seen["admin"], &seen["invitations"]), (&json!("member"), &json!(false), &json!([])));
    let invite = other.try_post(&format!("{api}/action/people.invite"), json!({"address": "new@example.invalid"}));
    refused(invite.await, 403).await;
    let mine = me.get(&api).await;
    let lead = mine["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "agent").unwrap();
    refused(other.try_get(&format!("{api}/item/{}", lead["id"].as_str().unwrap())).await, 404).await;
    assert_eq!(me.get("/api/session").await["user"]["address"], OWNER);
    assert_eq!(me.get("/api/catalog").await["agents"].as_array().unwrap().len(), 15);
}

#[tokio::test]
async fn the_session_names_what_this_server_can_do() {
    let case = Case::new();
    let folders = [("Notes".to_string(), "/tmp/notes".into()), ("Board".to_string(), "/tmp/board".into())];
    let config = Config {
        sites: vec!["https://site.invalid".into()],
        tool_urls: vec!["http://127.0.0.1:4000/mcp".into()],
        folders: folders.into(),
        save_folders: vec!["Board".into()],
        ..config(OWNER)
    };
    let me = case.serve_with(config, 0, None).await;
    let session = me.get("/api/session").await;
    let expected = json!({
        "models": ["Local tools"], "sites": ["https://site.invalid"], "anySite": false, "saveFolders": ["Board"],
        "folders": ["Board", "Notes"], "localTools": true, "desk": true, "meaningSearch": false,
        "pictureModels": {"local": null, "cloud": null},
    });
    assert_eq!(session["capabilities"], expected);
    assert_eq!(session["archive"], json!({"state": "none"}));
    assert_eq!(session["user"]["name"], "owner");
    assert_eq!((&session["local"]["port"], &session["local"]["epoch"]), (&json!(me.port), &json!(0)));
    let disabled = json!({"enabled": false, "available": [], "missing": [], "status": "disabled", "models": ["Local tools"]});
    assert_eq!(me.get("/api/models").await, disabled);
}

#[tokio::test]
async fn a_snapshot_has_everything_the_interface_reads() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let api = format!("/api/w/{wid}");
    let agent = me.act(&wid, "agent.hire", json!({"name": "Analyst", "purpose": "Numbers"})).await;
    let thread = me.act(&wid, "thread.main", json!({"id": agent["id"]})).await;
    let job = json!({
        "thread": thread["id"], "agent": agent["id"], "status": "waiting", "wait": "approval", "claim": "worker-1",
        "run": {"system": "never shown"},
    });
    let job = case.seed(&wid, OWNER, "job", job, "private");
    let state = me.get(&api).await;
    let fields: Vec<_> = state.as_object().unwrap().keys().map(String::as_str).collect();
    let expected = [
        "id", "name", "revision", "userRevision", "role", "admin", "inbox", "notch", "actor", "entries", "members",
        "invitations", "member", "personal", "workspace", "resting",
    ];
    assert_eq!(fields, expected);
    assert_eq!((&state["name"], &state["actor"], &state["admin"]), (&json!("Studio"), &json!(OWNER), &json!(true)));
    let member = json!({"address": OWNER, "role": "owner", "manager": null, "name": "owner", "title": null});
    assert_eq!(state["members"], json!([member]));
    assert_eq!(state["inbox"]["ids"], json!([job.id]));
    assert_eq!(state["notch"], json!({"dismissed": [], "reminded": []}));
    assert_eq!((&state["personal"]["look"], &state["member"]["panelWidth"]), (&json!("Graphite"), &json!(381)));
    let item = me.get(&format!("{api}/item/{}", job.id)).await;
    assert_eq!(item["status"], "waiting");
    let export = me.get(&format!("{api}/export")).await;
    assert!(![&state, &export].iter().any(|shown| shown.to_string().contains("never shown")));
    assert_eq!((&export["workspace"], &export["records"].as_array().unwrap().len()), (&json!("Studio"), &5));
    for body in [&state, &item, &export] {
        assert!(!body.to_string().contains("worker-1"));
    }
    let revision = me.get(&format!("{api}/revision")).await;
    assert_eq!((&revision["workspace"], &revision["user"]), (&state["revision"], &state["userRevision"]));
    assert_eq!(revision["listener"], me.local["id"]);
    assert_eq!(me.get(&format!("{api}/org")).await["past"], json!([]));
    assert!(me.get(&format!("{api}/storage")).await["total"].as_i64() > Some(0));
}

#[tokio::test]
async fn actions_report_what_went_wrong() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let api = format!("/api/w/{wid}/action");
    let send = |op: &str, body: Value| me.try_post(&format!("{api}/{op}"), body);
    assert_eq!(refused(send("nothing.real", json!({})).await, 422).await, "Unknown operation.");
    for body in [json!([]), json!("text"), Value::Null] {
        let message = refused(send("agent.hire", body).await, 422).await;
        assert_eq!(message, "Check the required fields and try again.");
    }
    refused(send("agent.hire", json!({"name": "A"})).await, 422).await;
    refused(send("agent.hire", json!({"name": "A", "purpose": "B", "extra": 1})).await, 422).await;
    let agent = me.act(&wid, "agent.hire", json!({"name": "A", "purpose": "B"})).await;
    let edit = json!({"id": agent["id"], "version": agent["version"], "changes": {"title": "C"}});
    me.act(&wid, "agent.change", edit.clone()).await;
    refused(send("agent.change", edit).await, 409).await;
    let broken = me.request(Method::POST, &format!("{api}/agent.hire")).body("{").send().await.unwrap();
    refused(broken, 422).await;
}

#[tokio::test]
async fn a_replayed_request_id_and_workspace_deletion() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let other = case.serve(OTHER).await;
    me.join(&wid, &other, "member").await;
    let api = format!("/api/w/{wid}");
    let job = case.seed(&wid, OWNER, "job", json!({"status": "queued", "claim": "worker-1"}), "private");
    case.open(&wid, OWNER, |ctx| {
        let row = (&ctx.wid, OWNER, "client-event-123", &job.id);
        Ok(ctx.db.execute("INSERT INTO submissions VALUES(?,?,?,?)", row)?)
    });
    let again = me.request(Method::POST, &format!("{api}/action/job.send")).header("x-request-id", "client-event-123");
    let again: Value = again.json(&json!({})).send().await.unwrap().json().await.unwrap();
    assert_eq!((&again["id"], again.get("claim")), (&json!(job.id), None));
    let batch = json!({"requests": ["client-event-123", "never-delivered"]});
    for (server, accepted) in [(&me, json!(["client-event-123"])), (&other, json!([]))] {
        assert_eq!(server.post(&format!("{api}/confirmations"), batch.clone()).await, json!({"accepted": accepted}));
    }
    let bad = me.try_post(&format!("{api}/confirmations"), json!({"requests": ["bad"]})).await;
    assert_eq!(refused(bad, 422).await, "Invalid request ID.");
    let many = json!({"requests": vec!["client-event-123"; 101]});
    refused(me.try_post(&format!("{api}/confirmations"), many).await, 422).await;

    let action = format!("{api}/action/workspace.delete");
    let body = json!({"name": "Studio", "revision": me.get(&api).await["revision"]});
    refused(other.try_post(&action, body.clone()).await, 403).await;
    refused(me.try_post(&action, json!({"name": "Other", "revision": body["revision"]})).await, 422).await;
    me.post(&action, body).await;
    refused(me.try_get(&api).await, 404).await;
    let left = case.store.read(|db| Ok(db.query_row("SELECT count(*) FROM entries", [], |r| r.get::<_, i64>(0))?));
    assert_eq!(left.unwrap(), 0);
}

/// An outside agent that serves a card and answers messages.
fn outside_agent() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (seen, card) = (Arc::new(Mutex::new(vec![])), json!({"name": "Test agent", "url": format!("{origin}/a2a")}));
    let requests = seen.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().map_while(Result::ok) {
            let (mut request, mut buffer) = (String::new(), [0; 8192]);
            while !request.contains("\r\n\r\n") || (request.starts_with("POST") && !request.ends_with('}')) {
                let size = stream.read(&mut buffer).unwrap();
                request += &String::from_utf8_lossy(&buffer[..size]);
            }
            let mut body = card.clone();
            if let Some((_, sent)) = request.split_once("\r\n\r\n").filter(|(_, sent)| !sent.is_empty()) {
                let sent: Value = serde_json::from_str(sent).unwrap();
                let parts = json!([{"kind": "text", "text": "Fixture reply"}]);
                body = json!({"id": sent["id"], "result": {"kind": "message", "role": "agent", "parts": parts}});
            }
            requests.lock().unwrap().push(request);
            let body = body.to_string();
            let head = format!("HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: {}", body.len());
            stream.write_all(format!("{head}\r\n\r\n{body}").as_bytes()).unwrap();
        }
    });
    (origin, seen)
}

#[tokio::test]
async fn an_outside_agent_gets_one_message_and_no_credentials() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let other = case.serve(OTHER).await;
    let (origin, seen) = outside_agent();
    let enabled = case.serve_with(Config { agent_origins: vec![origin.clone()], ..config(OWNER) }, 0, None).await;
    let (url, card) = (format!("/api/w/{wid}/outside"), json!({"url": format!("{origin}/card.json")}));
    let message = refused(me.try_post(&url, card.clone()).await, 403).await;
    assert_eq!(message, "This Agent Card origin is not enabled by the local operator.");
    refused(other.try_post(&url, card.clone()).await, 404).await;
    let agent = enabled.post(&url, card.clone()).await;
    assert_eq!((&agent["name"], &agent["scope"]), (&json!("Test agent"), &json!("private")));
    assert_eq!(refused(enabled.try_post(&url, card).await, 422).await, "Already connected.");
    let endpoint = format!("{url}/{}", agent["id"].as_str().unwrap());
    me.join(&wid, &other, "member").await;
    refused(other.try_post(&endpoint, json!({"prompt": "Denied"})).await, 404).await;
    let turn = enabled.post(&endpoint, json!({"prompt": "Review"})).await;
    assert_eq!((&turn["result"], &turn["kind"]), (&json!("Fixture reply"), &json!("outsideTurn")));
    let sent = enabled.get("/api/actions?kind=send").await["entries"].clone();
    let outcomes: Vec<&str> = sent.as_array().unwrap().iter().filter_map(|row| row["outcome"].as_str()).collect();
    assert_eq!(outcomes, ["done", "started"], "{sent}");
    assert_eq!(sent[0]["destination"], "127.0.0.1");
    assert!(!sent.to_string().contains("Review"), "{sent}");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 3);
    assert!(seen.iter().all(|r| !r.to_lowercase().contains("authorization") && !r.contains("cookie")));
    let sent: Value = serde_json::from_str(seen[2].split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(sent["params"].as_object().unwrap().keys().collect::<Vec<_>>(), ["message"]);
    assert_eq!(sent["params"]["message"]["parts"], json!([{"kind": "text", "text": "Review"}]));
    me.act(&wid, "outside.remove", json!({"id": agent["id"], "version": agent["version"]})).await;
    assert!(case.open(&wid, OWNER, |ctx| ctx.all("outsideTurn")).is_empty());
}

async fn reached(me: &Server, wid: &str, id: &Value, status: &str) -> Value {
    for _ in 0..1000 {
        let state = me.get(&format!("/api/w/{wid}")).await;
        let job = state["entries"].as_array().unwrap().iter().find(|e| e["id"] == *id).unwrap().clone();
        if job["status"] == status {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the run never got to {status}");
}

#[tokio::test]
async fn a_room_guest_gets_only_the_message_sent_to_it_and_only_after_a_yes() {
    let case = Case::new();
    let (_, wid) = case.studio().await;
    let (origin, seen) = outside_agent();
    let me = case.serve_with(Config { agent_origins: vec![origin.clone()], ..config(OWNER) }, 0, None).await;
    let url = format!("/api/w/{wid}/outside");
    let scout = me.post(&url, json!({"url": format!("{origin}/card.json")})).await;
    let ada = me.act(&wid, "agent.hire", json!({"name": "Ada", "purpose": "Leads"})).await;
    let fields = json!({"name": "Team", "agents": [ada["id"]], "lead": ada["id"], "guests": [scout["id"]]});
    let room = me.act(&wid, "room.save", fields).await;
    assert_eq!(room["guests"][0]["host"], "127.0.0.1");
    let background = me.state.start(Arc::new(crate::replies::Script));
    let state = me.get(&format!("/api/w/{wid}")).await;
    let chats = state["entries"].as_array().unwrap().iter();
    let thread = chats.filter(|e| e["kind"] == "thread").find(|e| e["room"] == room["id"]).unwrap().clone();
    let send = json!({"thread": thread["id"], "prompt": "@Test agent what do you think?"});
    let asked = me.act(&wid, "job.send", send).await;
    let waiting = reached(&me, &wid, &asked["id"], "waiting").await;
    assert_eq!(waiting["proposal"]["text"], "@Test agent what do you think?");
    assert_eq!(seen.lock().unwrap().len(), 1, "only the card was read before the yes");
    me.act(&wid, "job.respond", json!({"id": waiting["id"], "version": waiting["version"], "choice": "approve"})).await;
    let done = reached(&me, &wid, &asked["id"], "completed").await;
    assert!(done["result"].as_str().unwrap().contains("Fixture reply"), "{done}");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2);
    let sent: Value = serde_json::from_str(seen[1].split_once("\r\n\r\n").unwrap().1).unwrap();
    let parts = json!([{"kind": "text", "text": "@Test agent what do you think?"}]);
    assert_eq!(sent["params"]["message"]["parts"], parts);
    tokio::task::spawn_blocking(move || background.stop()).await.unwrap();
}

#[tokio::test]
async fn a_request_that_is_never_answered_ends_the_test_instead_of_hanging_it() {
    let case = Case::new();
    let server = case.serve(OWNER).await;
    // It takes the connection and never says anything.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let request = server.http.get(format!("http://{}", silent.local_addr().unwrap())).send();
    let ended = tokio::time::timeout(Duration::from_secs(40), request).await.expect("the client has no time limit");
    assert!(ended.unwrap_err().is_timeout());
}

#[tokio::test]
async fn an_outside_agent_that_is_switched_off_is_said_to_be_unreachable() {
    let case = Case::new();
    let (_, wid) = case.studio().await;
    // A port that nothing listens on.
    let origin = format!("http://{}", TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap());
    let me = case.serve_with(Config { agent_origins: vec![origin.clone()], ..config(OWNER) }, 0, None).await;
    let card = json!({"url": format!("{origin}/card.json")});
    let message = refused(me.try_post(&format!("/api/w/{wid}/outside"), card).await, 422).await;
    assert!(message.starts_with("Could not reach the outside agent."), "{message}");
}
