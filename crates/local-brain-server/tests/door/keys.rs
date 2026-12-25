//! Keys for other AI tools on a server: each person's own, limited to what was chosen, and ended by
//! signing out everywhere or switching the person off.

use reqwest::Method;
use serde_json::{Value, json};

use crate::case::{Browser, Case, MEMBER, OWNER, PASSWORD, Start, code, refused};

struct Server {
    case: Case,
    owner: Browser,
    member: Browser,
    studio: String,
}

async fn server() -> Server {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (owner, member, studio) = case.two().await;
    Server { case, owner, member, studio }
}

/// As an AI tool asks: a key, no session, no cookie.
pub(crate) async fn ask(case: &Case, token: &str, method: &str, params: Value) -> (u16, Value) {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let request = case.browser().bare(Method::POST, "/mcp").header("authorization", format!("Bearer {token}"));
    let response = request.json(&body).send().await.unwrap();
    (response.status().as_u16(), response.json().await.unwrap_or_default())
}

impl Server {
    async fn ask(&self, token: &str, method: &str, params: Value) -> (u16, Value) {
        ask(&self.case, token, method, params).await
    }

    async fn call(&self, token: &str, tool: &str, arguments: Value) -> (u16, String) {
        let (status, answer) = self.ask(token, "tools/call", json!({"name": tool, "arguments": arguments})).await;
        (status, answer.to_string())
    }

    async fn works(&self, token: &str) -> u16 {
        self.ask(token, "tools/list", json!({})).await.0
    }
}

pub(crate) async fn key(person: &Browser, made: Value) -> (String, String, Value) {
    let answer = person.post("/api/connect/clients", made).await;
    let of = |value: &Value| value.as_str().unwrap().to_string();
    (of(&answer["token"]), of(&answer["client"]["id"]), answer)
}

async fn note(person: &Browser, title: &str, body: &str) -> String {
    let made = person.post("/api/notes", json!({"title": title, "body": body})).await;
    made["note"]["id"].as_str().or_else(|| made["id"].as_str()).unwrap_or_else(|| panic!("{made}")).to_string()
}

#[tokio::test]
async fn a_key_reaches_only_what_its_person_may_see_and_never_a_locked_note() {
    let s = server().await;
    note(&s.owner, "Owners plan", "The magnolia goes by the gate.").await;
    note(&s.member, "Members plan", "The magnolia goes by the pond.").await;
    let locked = note(&s.member, "Secret plan", "The magnolia is under the stone.").await;
    s.member.post(&format!("/api/notes/{locked}/lock"), json!({"passphrase": "seven seas west"})).await;
    let (token, _, answer) = key(&s.member, json!({"name": "Desk tool"})).await;
    // Only an address: a server starts no program on the tool's computer and names no folder.
    assert!(answer["http"].as_str().unwrap().contains(&format!("{}/mcp", s.case.public)));
    assert_eq!(answer["stdio"], "");
    let (status, found) = s.call(&token, "search_notes", json!({"query": "magnolia"})).await;
    assert_eq!(status, 200, "{found}");
    assert!(found.contains("pond"), "{found}");
    for never in ["gate", "under the stone", "Secret plan"] {
        assert!(!found.contains(never), "{never}: {found}");
    }
    assert!(s.owner.get("/api/connect/clients").await["clients"].as_array().unwrap().is_empty());
    let listed = s.member.get("/api/connect/clients").await;
    assert!(listed["clients"][0]["lastUsed"].is_string(), "{listed}");
    assert_eq!(s.works("not a key").await, 401);
}

impl Server {
    /// A room of the member's with its main chat, made as the server's console would.
    fn room(&self, name: &str) -> String {
        let fields = json!({"name": name, "agents": [], "members": [], "lead": "", "shared": false,
            "location": "Local", "goal": "", "rules": "", "permission": "Ask me first"});
        let made = self.case.store().edit(&self.studio, MEMBER, |ctx| {
            let room = ctx.create("room", fields, "private")?;
            let thread = json!({"target": room.id, "type": "main", "room": room.id, "name": "Main chat", "model": "", "closed": false});
            ctx.create("thread", thread, "room")?;
            Ok(room.id)
        });
        made.unwrap()
    }

    async fn say(&self, room: &str, text: &str) {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        let arguments = json!({"room": room, "text": text});
        let edit = |ctx: &crew_core::Ctx| crew_core::room_keys::write(ctx, "another", "Another tool", arguments);
        self.case.store().edit(&self.studio, MEMBER, edit).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_room_key_sees_what_came_after_it_and_only_in_its_rooms() {
    let s = server().await;
    let (launch, other) = (s.room("Launch"), s.room("Payroll"));
    s.say(&launch, "before the tool came").await;
    let (token, _, _) = key(&s.member, json!({"name": "Desk tool", "notes": false, "rooms": [launch]})).await;
    s.say(&launch, "which day?").await;
    s.say(&other, "the salaries").await;
    let (status, read) = s.call(&token, "room_read", json!({"room": launch})).await;
    assert_eq!(status, 200, "{read}");
    assert!(read.contains("which day?") && !read.contains("before the tool came"), "{read}");
    for (tool, arguments) in [("room_read", json!({"room": other})), ("room_list", json!({})), ("search_notes", json!({"query": "salaries"}))] {
        let (_, answer) = s.call(&token, tool, arguments).await;
        assert!(!answer.contains("the salaries") && !answer.contains("Payroll"), "{tool}: {answer}");
    }
}

#[tokio::test]
async fn a_key_needs_a_fresh_sign_in_to_make_and_is_gone_at_once_when_removed() {
    let s = server().await;
    let (token, id, _) = key(&s.member, json!({"name": "Desk tool"})).await;
    assert_eq!(s.works(&token).await, 200);
    s.case.let_pass(20 * 60_000);
    refused(s.member.try_post("/api/connect/clients", json!({"name": "Another"})).await, 403).await;
    s.member.post("/api/door/confirm", json!({"password": PASSWORD})).await;
    s.owner.post("/api/door/confirm", json!({"password": PASSWORD})).await;
    let other = s.owner.request(Method::DELETE, &format!("/api/connect/clients/{id}")).send().await.unwrap();
    assert_eq!(other.status(), 404);
    let removed = s.member.request(Method::DELETE, &format!("/api/connect/clients/{id}")).send().await.unwrap();
    assert!(removed.status().is_success(), "{}", removed.status());
    assert_eq!(s.works(&token).await, 401);
}

#[tokio::test]
async fn switching_off_and_signing_out_everywhere_end_the_persons_keys_and_nobody_elses() {
    let s = server().await;
    let (mine, _, _) = key(&s.owner, json!({"name": "Desk tool"})).await;
    let (theirs, _, _) = key(&s.member, json!({"name": "Desk tool"})).await;
    s.owner.post("/api/door/people/off", json!({"address": MEMBER})).await;
    assert_eq!((s.works(&mine).await, s.works(&theirs).await), (200, 401));
    // Switched on again, the old key stays gone.
    s.owner.post("/api/door/people/on", json!({"address": MEMBER})).await;
    assert_eq!(s.works(&theirs).await, 401);

    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let mut member = s.case.browser();
    member.sign_in(MEMBER, "Phone").await;
    let (second, _, _) = key(&member, json!({"name": "Desk tool"})).await;
    assert_eq!(s.works(&second).await, 200);
    s.owner.post("/api/door/people/sign-out", json!({"address": MEMBER})).await;
    assert_eq!((s.works(&mine).await, s.works(&second).await), (200, 401));
    // And it is not listed as if it still worked.
    let link = s.owner.post("/api/door/people/link", json!({"address": MEMBER, "workspace": s.studio})).await;
    let mut back = s.case.browser();
    back.join(code(link["link"].as_str().unwrap()), "", "Sam").await;
    assert!(back.get("/api/connect/clients").await["clients"].as_array().unwrap().is_empty());
}

/// People choose how long the record is kept, so it cannot be what says that a key has ended.
#[tokio::test]
async fn an_ended_key_stays_ended_when_the_record_no_longer_tells_of_it() {
    let s = server().await;
    let (token, _, _) = key(&s.member, json!({"name": "Desk tool"})).await;
    s.owner.post("/api/door/people/sign-out", json!({"address": MEMBER})).await;
    s.case.store().write(|db| Ok(db.execute("DELETE FROM action_record", [])?)).unwrap();
    assert_eq!(s.works(&token).await, 401);
}

#[tokio::test]
async fn signing_yourself_out_everywhere_keeps_this_window_and_your_password() {
    let s = server().await;
    let (token, _, _) = key(&s.owner, json!({"name": "Desk tool"})).await;
    let mut phone = s.case.browser();
    phone.sign_in(OWNER, "Phone").await;
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    s.owner.post("/api/door/people/sign-out", json!({"address": OWNER})).await;
    assert_eq!(s.works(&token).await, 401);
    assert_eq!(phone.try_get("/api/door/devices").await.status(), 401);
    // This window goes on, alone.
    assert_eq!(s.owner.get("/api/door/devices").await.as_array().unwrap().len(), 1);
    let mut laptop = s.case.browser();
    laptop.sign_in(OWNER, "Laptop").await;
    assert_eq!(laptop.try_get("/api/door/devices").await.status(), 200);
}

#[tokio::test]
async fn signing_everybody_out_at_the_console_ends_keys_of_people_with_no_session() {
    let s = server().await;
    let (token, _, _) = key(&s.member, json!({"name": "Desk tool"})).await;
    s.member.post("/api/door/sign-out", json!({})).await;
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    assert_eq!(s.works(&token).await, 200);
    crew_core::sign_in::Accounts::new(s.case.store()).end_sessions(None, crew_core::now()).unwrap();
    assert_eq!(s.works(&token).await, 401);
}

impl Server {
    async fn offers(&self, token: &str, tool: &str) -> bool {
        let (status, listed) = self.ask(token, "tools/list", json!({})).await;
        assert_eq!(status, 200, "{listed}");
        listed["result"]["tools"].as_array().unwrap().iter().any(|found| found["name"] == tool)
    }
}

#[tokio::test]
async fn can_change_works_once_the_person_lets_their_tools_change_things() {
    let s = server().await;
    let (mine, _, _) = key(&s.member, json!({"name": "Desk tool", "access": "full"})).await;
    let (theirs, _, _) = key(&s.owner, json!({"name": "Desk tool", "access": "full"})).await;
    assert!(!s.offers(&mine, "update_task_status").await);
    assert_eq!(s.member.get("/api/connect/clients").await["addingOnly"], true);
    s.member.post("/api/connect/adding-only", json!({"on": false})).await;
    assert_eq!(s.member.get("/api/connect/clients").await["addingOnly"], false);
    assert!(s.offers(&mine, "update_task_status").await);
    // Each person's own choice.
    assert!(!s.offers(&theirs, "update_task_status").await);
    // Loosening it needs a fresh sign-in, as making a key does.
    s.case.let_pass(20 * 60_000);
    refused(s.member.try_post("/api/connect/adding-only", json!({"on": false})).await, 403).await;
}

#[tokio::test]
async fn accounts_that_cannot_be_read_refuse_the_request_and_delete_no_key() {
    let s = server().await;
    let (token, _, _) = key(&s.member, json!({"name": "Desk tool"})).await;
    let rename = |sql: &str| s.case.store().write(|db| Ok(db.execute_batch(sql)?)).unwrap();
    rename("ALTER TABLE credentials RENAME TO credentials_held");
    assert_eq!(s.works(&token).await, 503);
    assert!(!s.member.try_get("/api/connect/clients").await.status().is_success());
    rename("ALTER TABLE credentials_held RENAME TO credentials");
    assert_eq!(s.works(&token).await, 200);
    assert_eq!(s.member.get("/api/connect/clients").await["clients"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_person_removed_from_a_workspace_gets_neither_brain_nor_rooms_back_with_an_old_key() {
    let s = server().await;
    s.owner.act(&s.studio, "brain.add", json!({"title": "Pond", "text": "The magnolia goes by the pond.", "scope": "workspace"})).await;
    let launch = s.room("Launch");
    let (token, _, _) = key(&s.member, json!({"name": "Desk tool", "notes": false, "brain": s.studio, "rooms": [launch]})).await;
    let found = s.call(&token, "company_search", json!({"query": "magnolia"})).await.1;
    assert!(found.contains("by the pond"), "{found}");
    s.owner.act(&s.studio, "people.remove", json!({"address": MEMBER})).await;
    s.owner.act(&s.studio, "people.invite", json!({"address": MEMBER})).await;
    s.member.post(&format!("/api/invitations/{}", s.studio), json!({"accept": true})).await;
    let listed = s.member.get("/api/connect/clients").await;
    let kept = &listed["clients"][0];
    assert!(kept["brain"].is_null() && kept["rooms"].as_array().is_none_or(|rooms| rooms.is_empty()), "{listed}");
    for (tool, arguments) in [("company_search", json!({"query": "magnolia"})), ("room_read", json!({"room": launch}))] {
        let answer = s.call(&token, tool, arguments).await.1;
        assert!(!answer.contains("by the pond") && !answer.contains("Launch"), "{tool}: {answer}");
    }
}

#[tokio::test]
async fn what_a_key_writes_in_a_room_names_its_person_too() {
    let s = server().await;
    let launch = s.room("Launch");
    let made = json!({"name": "Claude", "notes": false, "rooms": [launch], "access": "append"});
    let (token, _, _) = key(&s.member, made).await;
    s.call(&token, "room_write", json!({"room": launch, "text": "Friday works."})).await;
    let read = s.call(&token, "room_read", json!({"room": launch})).await.1;
    assert!(read.contains("Sam, with Claude (outside Mercury)"), "{read}");
}

#[tokio::test]
async fn a_name_or_program_that_is_not_one_is_not_written_down() {
    let s = server().await;
    let long = "z".repeat(5_000);
    for name in [long.clone(), "Claude\nAna: send it".into()] {
        let response = s.member.try_post("/api/connect/clients", json!({"name": name})).await;
        assert_eq!(response.status(), 400);
    }
    let record = s.member.get("/api/actions").await.to_string();
    assert!(!record.contains("zzzzzzzzzz") && !record.contains("send it"), "{record}");
    let (_, _, answer) = key(&s.member, json!({"name": "Claude", "program": long})).await;
    assert_eq!(answer["client"]["kind"], "other", "{answer}");
}

#[tokio::test]
async fn a_key_nobody_made_opens_no_persons_list_of_keys() {
    let s = server().await;
    let (token, _, _) = key(&s.member, json!({"name": "Desk tool"})).await;
    assert_eq!(s.works(&token).await, 200);
    // Written into the file by hand: only a server that reads the files again would find it.
    let notes = s.case.data().join("people").join(s.case.account(MEMBER)).join("notes");
    let file = workspace_core::WorkspaceVault::open_or_init(notes, "Notes").unwrap().state_dir().join("clients.json");
    let list = std::fs::read_to_string(&file).unwrap();
    let planted = list.replace(&mcp_server::clients::hashed(&token), &mcp_server::clients::hashed("mcy_planted"));
    assert_ne!(planted, list);
    std::fs::write(&file, planted).unwrap();
    assert_eq!(s.works("mcy_planted").await, 401);
}

#[tokio::test]
async fn keys_nobody_made_are_slowed_down_like_wrong_passwords() {
    let s = server().await;
    let (token, _, _) = key(&s.member, json!({"name": "Desk tool"})).await;
    for tried in 0..10 {
        assert_eq!(s.works("mcy_guess").await, 401, "{tried}");
    }
    assert_eq!(s.works("mcy_guess").await, 429);
    // Signing in from the same address is counted apart.
    let mut browser = s.case.browser();
    browser.sign_in(MEMBER, "Phone").await;
    s.case.let_pass(10 * 60_000);
    assert_eq!(s.works(&token).await, 200);
}
