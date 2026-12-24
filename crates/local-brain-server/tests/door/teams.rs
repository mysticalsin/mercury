//! A team as the audience of an agent, a room, a Brain item and a page: its people see them, nobody
//! else does, and leaving the team or deleting it ends that at once, also for work that is running.
//! The model is a server on this computer that never finishes. All people and words are made up.

use std::sync::Arc;
use std::time::Duration;

use agent_engine::{Kind, ProviderInput, Registry};
use local_brain_server::crew::models::Providers;
use serde_json::{Value, json};

use crate::case::{Browser, Case, Feed, MEMBER, Start, refused};

const MODEL: &str = "Office · m1";
const SECRET: &str = "kingfisher-7f3a";
const OUTSIDER: &str = "outsider@example.invalid";

async fn slow_provider() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let app = axum::Router::new()
        .route("/v1/models", axum::routing::get(|| async { r#"{"data":[{"id":"m1"}]}"# }))
        .route("/v1/chat/completions", axum::routing::post(|| async {
            tokio::time::sleep(Duration::from_secs(60)).await;
            "data: [DONE]\n\n"
        }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

struct Studio {
    case: Case,
    owner: Browser,
    member: Browser,
    outsider: Browser,
    wid: String,
    team: Value,
    _folder: tempfile::TempDir,
}

/// The owner and the member are in the team. The outsider is in the workspace only.
async fn studio() -> Studio {
    let folder = tempfile::tempdir().unwrap();
    let registry = Arc::new(Registry::open_with(folder.path(), Arc::new(|| false), vec![]).unwrap());
    let endpoint = slow_provider().await;
    guard::policy::allow_inside(&endpoint).unwrap();
    let saved = ProviderInput {
        kind: Some(Kind::Custom),
        name: Some("Office".into()),
        endpoint: Some(endpoint),
        ..ProviderInput::default()
    };
    registry.save(saved).await.unwrap();
    let providers = Providers::new(move || Ok((None, registry.clone())));
    let case = Case::with(Start { providers: Some(providers), real_rules: true, ..Start::default() }).await;
    let (owner, member, wid) = case.two().await;
    let outsider = case.invited(&owner, &wid, OUTSIDER).await;
    let owner_address = owner.get("/api/session").await["user"]["address"].clone();
    let group = json!({"name": "Harbour", "people": [owner_address, MEMBER]});
    let team = owner.act(&wid, "group.save", group).await;
    Studio { case, owner, member, outsider, wid, team, _folder: folder }
}

impl Studio {
    async fn item(&self, id: &Value) -> Value {
        let found = self.owner.get(&format!("/api/w/{}/item/{}", self.wid, id.as_str().unwrap())).await;
        if found["id"].is_string() { found } else { found["item"].clone() }
    }

    async fn share(&self, id: &Value) -> Value {
        let now = self.item(id).await;
        let shared = json!({"id": id, "version": now["version"], "team": self.team["id"]});
        self.owner.act(&self.wid, "team.share", shared).await
    }

    async fn sees(&self, browser: &Browser, id: &Value) -> bool {
        let path = format!("/api/w/{}/item/{}", self.wid, id.as_str().unwrap());
        match browser.try_get(&path).await.status().as_u16() {
            200 => true,
            404 => false,
            status => panic!("{path}: {status}"),
        }
    }

    async fn state(&self, browser: &Browser) -> String {
        browser.get(&format!("/api/w/{}", self.wid)).await.to_string()
    }

    /// Takes the member out of the team.
    async fn leaves(&self) {
        let now = self.item(&self.team["id"]).await;
        let without: Vec<_> = now["people"].as_array().unwrap().iter().filter(|p| *p != MEMBER).collect();
        let group = json!({"id": now["id"], "version": now["version"], "name": "Harbour", "people": without});
        self.owner.act(&self.wid, "group.save", group).await;
    }

    async fn agent(&self) -> Value {
        let hire = json!({"name": "Pilot", "purpose": SECRET, "permission": "Ask me first"});
        self.owner.act(&self.wid, "agent.hire", hire).await["id"].clone()
    }

    async fn page(&self) -> Value {
        let page = json!({"name": format!("{SECRET}.md"), "text": SECRET, "type": "Pages"});
        self.owner.act(&self.wid, "artifact.create", page).await["id"].clone()
    }

    async fn known(&self) -> Value {
        let item = json!({"title": "Tides", "text": format!("The {SECRET} tide turns at noon.")});
        self.owner.act(&self.wid, "brain.add", item).await["id"].clone()
    }
}

#[tokio::test]
async fn a_team_sees_what_was_shared_with_it_and_nobody_else_does() {
    let studio = studio().await;
    let (agent, page, known) = (studio.agent().await, studio.page().await, studio.known().await);
    for id in [&agent, &page, &known] {
        assert!(!studio.sees(&studio.member, id).await);
        studio.share(id).await;
        assert!(studio.sees(&studio.member, id).await);
        assert!(!studio.sees(&studio.outsider, id).await);
    }
    assert!(studio.state(&studio.member).await.contains(SECRET));
    let search = format!("/api/search?q={SECRET}");
    assert!(studio.member.get(&search).await["results"].to_string().contains("Tides"));
    // No title, count or score of it for anybody else.
    assert_eq!(studio.outsider.get(&search).await["results"], json!([]));
    assert!(!studio.state(&studio.outsider).await.contains(SECRET));
    let api = format!("/api/w/{}", studio.wid);
    let page_id = page.as_str().unwrap();
    let file = format!("{api}/files/{page_id}");
    assert!(studio.member.try_get(&file).await.status().is_success(), "{file}");
    refused(studio.outsider.try_get(&file).await, 404).await;
    // Earlier versions stay the owner's, as for a page shared with everybody.
    let history = format!("{api}/history/{page_id}");
    refused(studio.member.try_get(&history).await, 403).await;
    refused(studio.outsider.try_get(&history).await, 404).await;

    // The team reads. Only the owner changes, shares or takes away.
    let now = studio.item(&agent).await;
    let attempts = [
        ("agent.change", json!({"id": agent, "version": now["version"], "changes": {"purpose": "Mine now"}})),
        ("team.share", json!({"id": agent, "version": now["version"], "team": ""})),
    ];
    for (op, body) in attempts {
        let response = studio.member.try_post(&format!("{api}/action/{op}"), body).await;
        assert!(matches!(response.status().as_u16(), 403 | 404), "{op}: {}", response.status());
    }
    let page_now = studio.item(&page).await;
    let edit = json!({"id": page, "version": page_now["version"], "name": "Taken.md", "text": "Gone"});
    let response = studio.member.try_post(&format!("{api}/action/artifact.edit"), edit).await;
    assert!(response.status().is_client_error(), "{}", response.status());
    assert_eq!(studio.item(&page).await["text"], SECRET);
    assert_eq!(studio.item(&agent).await["purpose"], SECRET);

    studio.leaves().await;
    for id in [&agent, &page, &known] {
        assert!(!studio.sees(&studio.member, id).await);
    }
    assert!(!studio.state(&studio.member).await.contains(SECRET));
    assert_eq!(studio.member.get(&search).await["results"], json!([]));
}

#[tokio::test]
async fn leaving_the_team_stops_running_work_and_wakes_open_windows() {
    let studio = studio().await;
    let agent = studio.agent().await;
    studio.share(&agent).await;
    for _ in 0..200 {
        if studio.member.get("/api/models").await.to_string().contains(MODEL) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (member, wid) = (&studio.member, &studio.wid);
    let thread = member.act(wid, "thread.main", json!({"id": agent})).await;
    let chosen = json!({"id": thread["id"], "version": thread["version"], "changes": {"model": MODEL}});
    member.act(wid, "thread.change", chosen).await;
    let job = member.act(wid, "job.send", json!({"thread": thread["id"], "prompt": "Where to?"})).await;
    let job = job["id"].as_str().unwrap().to_string();
    let timed = json!({"name": "Morning", "prompt": "Where to?", "agent": agent, "zone": "Europe/Paris",
        "frequency": "Daily", "at": "07:00"});
    let schedule = member.act(wid, "schedule.save", timed).await["id"].as_str().unwrap().to_string();
    let path = format!("/api/w/{wid}/item/{job}");
    let status = async || {
        let found = member.get(&path).await;
        found["status"].as_str().or(found["item"]["status"].as_str()).unwrap_or_default().to_string()
    };
    for _ in 0..200 {
        if status().await == "running" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(status().await, "running");

    let mut feed = Feed::open(member).await;
    studio.leaves().await;
    assert_eq!(feed.next().await.as_deref(), Some("revision"));
    assert_eq!(status().await, "cancelled");
    let found = member.get(&format!("/api/w/{wid}/item/{schedule}")).await;
    let enabled = if found["id"].is_string() { &found["enabled"] } else { &found["item"]["enabled"] };
    assert_eq!(enabled, &json!(false), "{found}");
    let again = json!({"thread": thread["id"], "prompt": "Still there?"});
    refused(member.try_post(&format!("/api/w/{wid}/action/job.send"), again).await, 404).await;
}

#[tokio::test]
async fn a_room_follows_its_team_and_a_deleted_team_keeps_nothing() {
    let studio = studio().await;
    let agent = studio.agent().await;
    let now = studio.item(&agent).await;
    let shared = json!({"id": agent, "version": now["version"], "changes": {"scope": "workspace"}});
    studio.owner.act(&studio.wid, "agent.change", shared).await;
    let room = json!({"name": SECRET, "agents": [agent]});
    let room = studio.owner.act(&studio.wid, "room.save", room).await["id"].clone();
    studio.share(&room).await;
    assert!(studio.sees(&studio.member, &room).await);
    assert!(!studio.sees(&studio.outsider, &room).await);
    assert_eq!(studio.item(&room).await["members"], json!([MEMBER]));
    let api = format!("/api/w/{}", studio.wid);
    let now = studio.item(&room).await;
    let leave = json!({"id": room, "version": now["version"]});
    refused(studio.member.try_post(&format!("{api}/action/room.leave"), leave).await, 409).await;
    let widened = json!({"id": room, "version": now["version"], "name": SECRET, "agents": [agent],
        "members": [MEMBER, OUTSIDER]});
    refused(studio.owner.try_post(&format!("{api}/action/room.save"), widened).await, 422).await;

    studio.leaves().await;
    assert!(!studio.sees(&studio.member, &room).await);
    assert_eq!(studio.item(&room).await["members"], json!([]));

    let page = studio.page().await;
    studio.share(&page).await;
    let now = studio.item(&studio.team["id"]).await;
    let gone = json!({"id": now["id"], "version": now["version"]});
    studio.owner.act(&studio.wid, "group.delete", gone).await;
    for id in [&room, &page] {
        assert_eq!(studio.item(id).await.get("sharedTeam"), None);
    }
    assert!(!studio.sees(&studio.member, &page).await);
    drop(studio.case);
}

#[tokio::test]
async fn only_what_could_be_shared_at_all_is_shared_with_a_team() {
    let studio = studio().await;
    let api = format!("/api/w/{}/action/team.share", studio.wid);
    let state = studio.owner.get(&format!("/api/w/{}", studio.wid)).await;
    let entries = state["entries"].as_array().unwrap();
    let lead = entries.iter().find(|e| e["kind"] == "agent" && e["lead"] == true).unwrap();
    let body = json!({"id": lead["id"], "version": lead["version"], "team": studio.team["id"]});
    refused(studio.owner.try_post(&api, body).await, 422).await;
    let free = json!({"name": "Free", "purpose": "Go", "permission": "Just do it"});
    let free = studio.owner.act(&studio.wid, "agent.hire", free).await;
    let body = json!({"id": free["id"], "version": free["version"], "team": studio.team["id"]});
    refused(studio.owner.try_post(&api, body).await, 422).await;
    // Somebody outside a team cannot put their own things into it.
    let own = studio.outsider.act(&studio.wid, "artifact.create", json!({"name": "Own.md", "text": "x"})).await;
    let body = json!({"id": own["id"], "version": own["version"], "team": studio.team["id"]});
    refused(studio.outsider.try_post(&api, body).await, 422).await;
}

impl Studio {
    /// The member's own things in a team that the owner, who is the administrator, is not in.
    async fn group(&self, people: &[&str]) -> Value {
        self.owner.act(&self.wid, "group.save", json!({"name": "Delta", "people": people})).await
    }

    async fn regroup(&self, team: &Value, people: &[&str]) {
        let now = self.item(&team["id"]).await;
        let body = json!({"id": now["id"], "version": now["version"], "name": now["name"], "people": people});
        self.owner.act(&self.wid, "group.save", body).await;
    }

    async fn refuse(&self, op: &str, body: Value) {
        let path = format!("/api/w/{}/action/{op}", self.wid);
        refused(self.owner.try_post(&path, body).await, 422).await;
    }

    /// Changes stored fields of an entry from the side.
    fn set(&self, id: &Value, fields: Value) {
        let id = id.as_str().unwrap().to_string();
        let sql = "UPDATE entries SET data=json_patch(data,?1) WHERE id=?2";
        self.case.store().write(|db| Ok(db.execute(sql, [&fields.to_string(), &id])?)).unwrap();
    }
}

#[tokio::test]
async fn an_administrator_outside_the_team_never_learns_what_was_shared_with_it() {
    let studio = studio().await;
    let team = studio.group(&[MEMBER, OUTSIDER]).await;
    let page = json!({"name": format!("{SECRET}.md"), "text": "x", "type": "Pages"});
    let page = studio.member.act(&studio.wid, "artifact.create", page).await;
    let shared = json!({"id": page["id"], "version": page["version"], "team": team["id"]});
    studio.member.act(&studio.wid, "team.share", shared).await;
    studio.regroup(&team, &[MEMBER]).await;
    let now = studio.item(&team["id"]).await;
    studio.owner.act(&studio.wid, "group.delete", json!({"id": now["id"], "version": now["version"]})).await;
    let theirs = studio.owner.get("/api/actions").await.to_string();
    assert!(!theirs.contains(SECRET), "{theirs}");
    assert!(theirs.contains("Team members lost access") && theirs.contains("Delta"), "{theirs}");
    let own = studio.member.get("/api/actions").await.to_string();
    assert!(own.contains("Team members lost access") && own.contains(SECRET), "{own}");
}

#[tokio::test]
async fn a_room_of_a_team_keeps_the_rules_of_a_shared_room_while_nobody_else_is_in_it() {
    let studio = studio().await;
    let address = studio.owner.get("/api/session").await["user"]["address"].clone();
    let team = studio.group(&[address.as_str().unwrap()]).await;
    let public = studio.agent().await;
    let now = studio.item(&public).await;
    let change = json!({"id": public, "version": now["version"], "changes": {"scope": "workspace"}});
    studio.owner.act(&studio.wid, "agent.change", change).await;
    let private = studio.agent().await;
    let room = studio.owner.act(&studio.wid, "room.save", json!({"name": "Deck", "agents": [public]})).await;
    let room = room["id"].clone();
    let now = studio.item(&room).await;
    let shared = json!({"id": room, "version": now["version"], "team": team["id"]});
    studio.owner.act(&studio.wid, "team.share", shared).await;
    let now = studio.item(&room).await;
    assert_eq!((&now["shared"], &now["members"]), (&json!(true), &json!([])), "{now}");
    let save = |agent: &Value, permission: &str| {
        json!({"id": room, "version": now["version"], "name": "Deck", "agents": [agent], "members": [],
            "shared": false, "permission": permission})
    };
    studio.refuse("room.save", save(&private, "Ask me first")).await;
    studio.refuse("room.save", save(&public, "Just do it")).await;
    let now = studio.item(&public).await;
    studio.refuse("agent.change", json!({"id": public, "version": now["version"], "changes": {"scope": "private"}})).await;
    studio.regroup(&team, &[address.as_str().unwrap(), MEMBER]).await;
    assert!(studio.sees(&studio.member, &room).await);
}

#[tokio::test]
async fn what_you_know_about_people_never_reaches_a_team_through_an_edit() {
    let studio = studio().await;
    let add = json!({"area": "People", "title": "Ari", "text": "Ari likes early calls."});
    let id = studio.owner.act(&studio.wid, "brain.add", add).await["id"].clone();
    let first = studio.item(&id).await;
    let edit = |now: &Value, area: &str| {
        json!({"id": id, "version": now["version"], "area": area, "title": "Ari", "text": now["text"]})
    };
    studio.owner.act(&studio.wid, "brain.edit", edit(&first, "Business")).await;
    studio.share(&id).await;
    let now = studio.item(&id).await;
    studio.refuse("brain.edit", edit(&now, "People")).await;
    studio.refuse("restore", json!({"id": id, "version": now["version"], "revision": first["version"]})).await;
    assert_eq!(studio.item(&id).await["area"], "Business");
}

#[tokio::test]
async fn a_page_shared_with_a_team_keeps_its_private_origin_to_itself() {
    let studio = studio().await;
    let page = studio.page().await;
    let now = studio.item(&page).await;
    let chat = studio.owner.act(&studio.wid, "page.chat", json!({"id": page, "version": now["version"]})).await;
    studio.set(&chat["id"], json!({"parent": "private-thread", "fork": ["private-run"]}));
    studio.set(&page, json!({"job": "private-run", "thread": "private-thread",
        "lastEdit": {"job": "private-run", "agent": "private-agent", "revision": 1}}));
    studio.share(&page).await;
    let seen = studio.state(&studio.member).await;
    let item = studio.member.get(&format!("/api/w/{}/item/{}", studio.wid, page.as_str().unwrap())).await;
    for text in [seen, item.to_string()] {
        assert!(!text.contains("private-") && !text.contains("sharingChanged"), "{text}");
    }
    assert_eq!(studio.item(&page).await["sharingChanged"], json!(true));
    let chat = studio.item(&chat["id"]).await;
    assert_eq!((&chat["parent"], &chat["fork"]), (&json!(""), &json!([])), "{chat}");
}

#[tokio::test]
async fn the_document_behind_a_shared_item_goes_to_the_team_and_comes_back_with_it() {
    let studio = studio().await;
    let file = reqwest::multipart::Part::bytes(format!("The {SECRET} tide.").into_bytes()).file_name("tide.txt");
    let form = reqwest::multipart::Form::new().part("file", file).text("metadata", r#"{"purpose":"brain"}"#);
    let request = studio.owner.request(reqwest::Method::POST, &format!("/api/w/{}/upload", studio.wid));
    let response = request.multipart(form).send().await.unwrap();
    assert_eq!(response.status(), 200);
    let saved: Value = response.json().await.unwrap();
    let (file, known) = (saved["id"].clone(), saved["knowledge"].clone());
    let now = studio.item(&known).await;
    let accept = json!({"id": known, "version": now["version"], "decision": "approved"});
    studio.owner.act(&studio.wid, "brain.review", accept).await;
    let path = format!("/api/w/{}/files/{}", studio.wid, file.as_str().unwrap());
    let opens = async || studio.member.try_get(&path).await.status().as_u16();
    studio.share(&known).await;
    assert_eq!(opens().await, 200);
    let now = studio.item(&known).await;
    studio.owner.act(&studio.wid, "team.share", json!({"id": known, "version": now["version"], "team": ""})).await;
    assert_eq!(opens().await, 404);
    studio.share(&known).await;
    let now = studio.item(&known).await;
    studio.owner.act(&studio.wid, "brain.delete", json!({"id": known, "version": now["version"]})).await;
    assert_eq!(opens().await, 404);
}
