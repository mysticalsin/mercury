//! Two people in two browsers on one store.

use serde_json::{Value, json};

use crate::case::{Case, Feed, MEMBER, OWNER, PASSWORD, Start, code, refused};

const SECRET: &str = "only-the-owner-7f3a";

fn entries<'a>(state: &'a Value, kind: &'a str) -> impl Iterator<Item = &'a Value> {
    state["entries"].as_array().unwrap().iter().filter(move |entry| entry["kind"] == kind)
}

#[tokio::test]
async fn joining_accepts_the_invitations_the_link_named() {
    let case = Case::new().await;
    let owner = case.owner().await;
    let workspace = owner.post("/api/workspaces", json!({"name": "Studio"})).await["id"].as_str().unwrap().to_string();
    owner.act(&workspace, "people.invite", json!({"address": MEMBER})).await;
    let made = owner.post("/api/door/people/link", json!({"address": MEMBER, "workspace": workspace})).await;
    let code = code(made["link"].as_str().unwrap());
    let mut member = case.browser();
    let named = member.post("/api/door/link", json!({"code": code})).await;
    assert_eq!((&named["for"], &named["address"]), (&json!("person"), &json!(MEMBER)));
    assert_eq!(named["workspaces"], json!(["Studio"]));
    // Looking at it used nothing up.
    member.post("/api/door/link", json!({"code": code})).await;
    let joined = member.join(code, "", "Sam").await;
    assert_eq!(joined["person"], json!({"address": MEMBER, "name": "Sam", "owner": false}));
    let session = member.get("/api/session").await;
    assert_eq!(session["server"]["owner"], false);
    assert_eq!(session["workspaces"][0]["id"], workspace.as_str());
    assert_eq!(session["invitations"], json!([]));
    refused(case.browser().try_post("/api/door/link", json!({"code": code})).await, 404).await;
}

#[tokio::test]
async fn private_items_never_reach_the_other_person() {
    let case = Case::new().await;
    let (owner, member, workspace) = case.two().await;
    let todo = owner.act(&workspace, "todo.create", json!({"title": SECRET})).await;
    let agent = owner.act(&workspace, "agent.hire", json!({"name": SECRET, "purpose": SECRET})).await;
    let note = json!({"title": SECRET, "body": SECRET});
    let note = owner.post("/api/notes", note).await["note"]["id"].as_str().unwrap().to_string();

    let api = format!("/api/w/{workspace}");
    let paths = ["/api/session".to_string(), api.clone(), "/api/actions".into(), format!("/api/search?q={SECRET}")];
    for path in paths {
        let seen = member.get(&path).await.to_string();
        // A search repeats the question.
        let seen = seen.replace(&format!("\"query\":\"{SECRET}\""), "");
        assert!(!seen.contains(SECRET), "{path}: {seen}");
    }
    member.post("/api/door/confirm", json!({"password": PASSWORD})).await;
    assert!(!member.get(&format!("{api}/export")).await.to_string().contains(SECRET));
    for id in [&todo["id"], &agent["id"]] {
        refused(member.try_get(&format!("{api}/item/{}", id.as_str().unwrap())).await, 404).await;
    }
    assert_eq!(member.try_get(&format!("/api/notes/{note}")).await.status(), 404);
    assert!(owner.get(&api).await.to_string().contains(SECRET));
    // A workspace somebody is not in is not there for them.
    let own = member.post("/api/workspaces", json!({"name": "Mine"})).await["id"].as_str().unwrap().to_string();
    refused(owner.try_get(&format!("/api/w/{own}")).await, 404).await;
}

#[tokio::test]
async fn each_person_has_notes_of_their_own_made_on_first_use() {
    let case = Case::new().await;
    let (owner, member, _) = case.two().await;
    let account = member.get("/api/session").await["user"]["instance"].as_str().unwrap().to_string();
    let saved = member.post("/api/notes", json!({"title": "Ferry times", "body": "Seven and nine."})).await;
    let folder = case.data().join("people").join(&account).join("notes");
    assert!(folder.join(".noura/workspace.yaml").is_file(), "{}", folder.display());
    let found = member.get("/api/search?q=ferry").await;
    assert!(found["results"].to_string().contains("Ferry times"), "{found}");
    let others = owner.get("/api/search?q=ferry").await;
    assert_eq!(others["results"], json!([]));
    let id = saved["note"]["id"].as_str().unwrap();
    assert_eq!(owner.try_get(&format!("/api/notes/{id}")).await.status(), 404);
    // Folders are named by account, never by address.
    let names: Vec<_> = std::fs::read_dir(case.data().join("people")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert!(names.iter().all(|name| !name.to_string_lossy().contains('@')), "{names:?}");
}

#[tokio::test]
async fn what_one_person_writes_in_a_shared_room_reaches_the_other() {
    // With room for one app only, each person's next request puts the other's away.
    let case = Case::with(Start { open_apps: Some(1), ..Start::default() }).await;
    let (owner, member, workspace) = case.two().await;
    let api = format!("/api/w/{workspace}");
    let agent = owner.act(&workspace, "agent.hire", json!({"name": "Planner", "purpose": "Plan"})).await;
    let shared = json!([{"id": agent["id"], "version": agent["version"]}]);
    let room = json!({"name": "Launch", "agents": [agent["id"]], "members": [MEMBER], "shareAgents": shared});
    let room = owner.act(&workspace, "room.save", room).await;
    let state = owner.get(&api).await;
    let thread = entries(&state, "thread").find(|thread| thread["target"] == room["id"]).unwrap().clone();

    let mut feed = Feed::open(&member).await;
    owner.act(&workspace, "job.send", json!({"thread": thread["id"], "prompt": "Ferry at nine"})).await;
    assert_eq!(feed.next().await.as_deref(), Some("revision"));
    let seen = member.get(&api).await;
    assert!(entries(&seen, "job").any(|job| job["prompt"] == "Ferry at nine"), "{seen}");
}

#[tokio::test]
async fn signing_in_a_second_person_interrupts_nothing() {
    let case = Case::new().await;
    let owner = case.owner().await;
    let workspace = owner.post("/api/workspaces", json!({"name": "Studio"})).await["id"].as_str().unwrap().to_string();
    owner.get(&format!("/api/w/{workspace}")).await;
    let store = case.store();
    let reading = json!({"status": "reading", "run": "one"});
    let held = store.edit(&workspace, OWNER, |ctx| ctx.create("company", reading, "workspace")).unwrap();
    let member = case.invited(&owner, &workspace, MEMBER).await;
    member.get(&format!("/api/w/{workspace}")).await;
    let after = store.view(&workspace, OWNER, |ctx| ctx.get(&held.id, "company")).unwrap();
    assert_eq!(after.text("status"), "reading");
}

#[tokio::test]
async fn only_the_owner_makes_links() {
    let case = Case::new().await;
    let (owner, member, workspace) = case.two().await;
    let link = |address: &str, workspace: &str| json!({"address": address, "workspace": workspace});
    let path = "/api/door/people/link";
    refused(member.try_post(path, link("new@example.invalid", &workspace)).await, 403).await;
    // Anybody can be the admin of a workspace of their own, and invite whom they like.
    let own = member.post("/api/workspaces", json!({"name": "Mine"})).await["id"].as_str().unwrap().to_string();
    for address in [OWNER, "new@example.invalid"] {
        member.act(&own, "people.invite", json!({"address": address})).await;
        refused(member.try_post(path, link(address, &own)).await, 403).await;
    }
    // Also for somebody who lost their password.
    assert!(owner.post(path, link(MEMBER, "")).await["link"].is_string());
}

#[tokio::test]
async fn an_invitation_of_the_owner_can_not_be_taken_over_by_another_admin() {
    let case = Case::new().await;
    let (owner, member, workspace) = case.two().await;
    let carol = "carol@example.invalid";
    owner.act(&workspace, "people.invite", json!({"address": carol})).await;
    let own = member.post("/api/workspaces", json!({"name": "Mine"})).await["id"].as_str().unwrap().to_string();
    member.act(&own, "people.invite", json!({"address": carol})).await;
    let body = json!({"address": carol, "workspace": own});
    refused(member.try_post("/api/door/people/link", body).await, 403).await;
    // The owner's link still joins the person it was meant for.
    let made = owner.post("/api/door/people/link", json!({"address": carol, "workspace": workspace})).await;
    let mut joining = case.browser();
    joining.join(code(made["link"].as_str().unwrap()), "", "Carol").await;
    let session = joining.get("/api/session").await;
    assert!(session["workspaces"].to_string().contains(&workspace), "{session}");
}

#[tokio::test]
async fn people_are_the_owners_to_see_and_switch() {
    let case = Case::new().await;
    let (owner, member, _) = case.two().await;
    refused(member.try_get("/api/door/people").await, 403).await;
    refused(member.try_post("/api/door/people/off", json!({"address": OWNER})).await, 403).await;
    let listed = owner.get("/api/door/people").await;
    assert_eq!((&listed[1]["address"], &listed[1]["joined"], &listed[1]["sessions"]), (&json!(MEMBER), &json!(true), &json!(1)));
    let mut feed = Feed::open(&member).await;
    owner.post("/api/door/people/off", json!({"address": MEMBER})).await;
    assert!(feed.ends().await, "a person who is switched off gets nothing more");
    refused(member.try_get("/api/session").await, 401).await;
    owner.post("/api/door/people/on", json!({"address": MEMBER})).await;
    let mut again = case.browser();
    again.sign_in(MEMBER, "Laptop").await;
    again.get("/api/session").await;
    // The server's owner can't leave it without one.
    owner.post("/api/door/confirm", json!({"password": PASSWORD})).await;
    refused(owner.try_post("/api/account/removal", json!({})).await, 422).await;
}

#[tokio::test]
async fn a_link_accepts_only_what_it_was_made_for() {
    let case = Case::new().await;
    let (owner, member, studio) = case.two().await;
    let new = "new@example.invalid";
    let link = |address: &str, workspace: &str| json!({"address": address, "workspace": workspace});
    let names = |found: &Value, field: &str| -> Vec<String> {
        found[field].as_array().unwrap().iter().map(|w| w["name"].as_str().unwrap().into()).collect()
    };
    owner.act(&studio, "people.invite", json!({"address": new})).await;
    let made = owner.post("/api/door/people/link", link(new, &studio)).await;
    // Invited to another workspace after the link was made.
    let lab = member.post("/api/workspaces", json!({"name": "Lab"})).await["id"].as_str().unwrap().to_string();
    member.act(&lab, "people.invite", json!({"address": new})).await;
    let mut joining = case.browser();
    joining.join(code(made["link"].as_str().unwrap()), "", "New").await;
    let session = joining.get("/api/session").await;
    assert_eq!(names(&session, "workspaces").len(), 1, "{session}");
    assert_eq!(names(&session, "invitations"), ["Lab"], "{session}");

    // A link for a new password accepts nothing: the invitation is answered in the app.
    let annex = owner.post("/api/workspaces", json!({"name": "Annex"})).await["id"].as_str().unwrap().to_string();
    owner.act(&annex, "people.invite", json!({"address": MEMBER})).await;
    let made = owner.post("/api/door/people/link", link(MEMBER, &annex)).await;
    let mut back = case.browser();
    back.join(code(made["link"].as_str().unwrap()), "", "Back").await;
    let session = back.get("/api/session").await;
    assert_eq!(names(&session, "invitations"), ["Annex"], "{session}");
    assert!(!names(&session, "workspaces").contains(&"Annex".to_string()), "{session}");
}

#[tokio::test]
async fn a_server_offers_nothing_of_a_mac() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (_, member, _) = case.two().await;
    let shown = [
        member.get("/api/alerts").await,
        member.get("/api/overview").await["smart_folders"].clone(),
        member.get("/api/smart-folders").await,
        member.get("/api/notes/note_welcome").await,
    ];
    for seen in shown {
        let seen = seen.to_string();
        for word in ["Apple", "this Mac", "Connect Gmail", "Any editor"] {
            assert!(!seen.contains(word), "{word}: {seen}");
        }
    }
}
