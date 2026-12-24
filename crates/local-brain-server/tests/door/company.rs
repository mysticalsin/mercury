//! The company's models and limits over HTTP. The provider is a server on this computer.

use std::sync::Arc;
use std::time::Duration;

use agent_engine::{Kind, ProviderInput, Registry};
use local_brain_server::crew::models::Providers;
use serde_json::{Value, json};

use crate::case::{Browser, Case, Feed, MEMBER, OWNER, Start, refused};

const MODEL: &str = "Office · m1";

/// Answers every chat with one short line and says it used 15 tokens.
async fn provider() -> String {
    const ANSWER: &str = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"Done.\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":3}}\n\n",
        "data: [DONE]\n\n",
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let app = axum::Router::new()
        .route("/v1/models", axum::routing::get(|| async { r#"{"data":[{"id":"m1"}]}"# }))
        .route("/v1/chat/completions", axum::routing::post(|| async {
            ([("content-type", "text/event-stream")], ANSWER)
        }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

/// The job once it has stopped running, read from the server's own database: nobody has to be there.
async fn ended(case: &Case, sql: &str, value: &str) -> Value {
    let store = case.store();
    for _ in 0..600 {
        let found: Option<String> = store
            .read(|db| Ok(db.query_row(sql, [value], |r| r.get(0)).ok()))
            .unwrap();
        if let Some(job) = found.map(|data| serde_json::from_str::<Value>(&data).unwrap())
            && !matches!(job["status"].as_str(), Some("queued" | "running"))
        {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the run did not end");
}

async fn chat_on_the_model(browser: &Browser, wid: &str) -> (String, String) {
    for _ in 0..200 {
        if browser.get("/api/models").await.to_string().contains(MODEL) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let state = browser.get(&format!("/api/w/{wid}")).await;
    let lead = state["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "agent").unwrap()["id"].clone();
    let thread = browser.act(wid, "thread.main", json!({"id": lead})).await;
    let chosen = json!({"id": thread["id"], "version": thread["version"], "changes": {"model": MODEL}});
    browser.act(wid, "thread.change", chosen).await;
    (lead.as_str().unwrap().into(), thread["id"].as_str().unwrap().into())
}

/// A server whose model is the pretend one. The folder keeps its settings.
async fn office() -> (tempfile::TempDir, Case) {
    office_with(Start::default()).await
}

async fn office_with(start: Start) -> (tempfile::TempDir, Case) {
    let folder = tempfile::tempdir().unwrap();
    let registry = Arc::new(Registry::open_with(folder.path(), Arc::new(|| false), vec![]).unwrap());
    let endpoint = provider().await;
    guard::policy::allow_inside(&endpoint).unwrap();
    let saved = ProviderInput {
        kind: Some(Kind::Custom),
        name: Some("Office".into()),
        endpoint: Some(endpoint),
        ..ProviderInput::default()
    };
    registry.save(saved).await.unwrap();
    let kept = registry.clone();
    let providers = Providers::new(move || Ok((None, kept.clone())));
    (folder, Case::with(Start { providers: Some(providers), ..start }).await)
}

#[tokio::test]
async fn an_answer_in_a_shared_room_reaches_its_people_while_it_is_written() {
    let (_folder, case) = office().await;
    let (owner, member, wid) = case.two().await;
    let (_, private) = chat_on_the_model(&owner, &wid).await;
    let agent = owner.act(&wid, "agent.hire", json!({"name": "Planner", "purpose": "Plan", "model": MODEL})).await;
    let shared = json!([{"id": agent["id"], "version": agent["version"]}]);
    let room = json!({"name": "Launch", "agents": [agent["id"]], "members": [MEMBER], "shareAgents": shared});
    let room = owner.act(&wid, "room.save", room).await;
    let state = owner.get(&format!("/api/w/{wid}")).await;
    let entries = state["entries"].as_array().unwrap();
    let thread = entries.iter().find(|e| e["kind"] == "thread" && e["target"] == room["id"]).unwrap()["id"].clone();

    for (thread, reads) in [(json!(private), false), (thread, true)] {
        let mut feed = Feed::open(&member).await;
        let sent = owner.act(&wid, "job.send", json!({"thread": thread, "prompt": "Say something."})).await;
        let job = ended(&case, "SELECT data FROM entries WHERE id=?", sent["id"].as_str().unwrap()).await;
        assert_eq!((job["status"].as_str(), job["result"].as_str()), (Some("completed"), Some("Done.")), "{job}");
        let mut heard = false;
        // Everything the run sent is on its way by now.
        while let Ok(Some(name)) = tokio::time::timeout(Duration::from_secs(1), feed.next()).await {
            heard |= name == "delta";
        }
        assert_eq!(heard, reads, "{job}");
    }
}

#[tokio::test]
async fn a_schedule_runs_with_nobody_connected_and_is_counted_until_a_limit_stops_it() {
    let (_folder, case) = office().await;
    let (owner, member, wid) = case.two().await;

    // A member sees nothing of it and changes nothing.
    let none = json!({"stopped": true});
    refused(member.try_get("/api/limits").await, 403).await;
    refused(member.try_post("/api/limits", none).await, 403).await;
    assert_eq!(owner.get("/api/limits").await["limits"]["stopped"], false);

    let (lead, thread) = chat_on_the_model(&owner, &wid).await;
    let timed = json!({"name": "Morning", "prompt": "Say something.", "agent": lead, "zone": "Europe/Paris",
        "frequency": "Daily", "at": "07:00"});
    let schedule = owner.act(&wid, "schedule.save", timed).await;
    let schedule = schedule["id"].as_str().unwrap().to_string();
    drop((owner, member));
    // Its time has come.
    case.store()
        .write(|db| Ok(db.execute("UPDATE entries SET data=json_set(data,'$.next',1) WHERE id=?", [&schedule])?))
        .unwrap();
    let sql = "SELECT data FROM entries WHERE kind='job' AND json_extract(data,'$.schedule')=?";
    let job = ended(&case, sql, &schedule).await;
    assert_eq!((job["status"].as_str(), job["result"].as_str()), (Some("completed"), Some("Done.")), "{job}");

    let mut owner = case.browser();
    owner.sign_in(OWNER, "Phone").await;
    let used = owner.get("/api/limits").await;
    assert_eq!((&used["tokensMonth"], &used["runsToday"]), (&json!(15), &json!(1)), "{used}");
    assert_eq!(used["people"][0]["address"], OWNER, "{used}");

    let version = used["limits"]["version"].clone();
    let saved = owner.post("/api/limits", json!({"version": version, "personTokens": 15})).await;
    assert_eq!(saved["limits"]["personTokens"], 15);
    let sent = owner.act(&wid, "job.send", json!({"thread": thread, "prompt": "And again."})).await;
    let job = ended(&case, "SELECT data FROM entries WHERE id=?", sent["id"].as_str().unwrap()).await;
    assert_eq!((job["status"].as_str(), job["model"].as_str()), (Some("failed"), Some(MODEL)), "{job}");
    assert!(job["result"].as_str().unwrap().contains("used all of your tokens"), "{job}");
}

#[tokio::test]
async fn somebody_in_no_workspace_asks_no_model() {
    let (_folder, case) = office_with(Start { real_rules: true, ..Start::default() }).await;
    let (owner, member, wid) = case.two().await;
    owner.post("/api/connect/llm", json!({"provider": "custom", "model": "m1"})).await;
    let prompt = json!({"prompt": "Summarise the week."});
    assert!(member.post("/api/genui", prompt.clone()).await.to_string().contains("Done."));
    let used = owner.get("/api/limits").await["tokensMonth"].clone();
    owner.act(&wid, "people.remove", json!({"address": MEMBER, "takeover": OWNER})).await;

    // They keep their sign-in and their notes.
    member.post("/api/notes", json!({"title": "Mine", "body": "Still here."})).await;
    let said = member.post("/api/genui", prompt.clone()).await.to_string();
    assert!(said.contains("You are in no workspace on this server"), "{said}");
    assert_eq!(owner.get("/api/limits").await["tokensMonth"], used, "a model was asked for them");
    // The owner of the server is nobody's member here and may still ask.
    case.store().write(|db| Ok(db.execute("DELETE FROM members WHERE address=?", [OWNER])?)).unwrap();
    assert!(owner.post("/api/genui", prompt).await.to_string().contains("Done."));
}

#[tokio::test]
async fn a_window_that_shows_old_limits_changes_nothing() {
    let case = Case::new().await;
    let (owner, _, _) = case.two().await;
    let seen = owner.get("/api/limits").await["limits"].clone();
    // Another window stops all agents.
    owner.post("/api/limits", json!({"stopped": true})).await;
    let mut old = seen.clone();
    old["personPerDay"] = 20.into();
    refused(owner.try_post("/api/limits", old).await, 409).await;
    refused(owner.try_post("/api/limits", json!({"personPerDay": 1})).await, 409).await;
    refused(owner.try_post("/api/limits", json!({})).await, 409).await;
    let now = owner.get("/api/limits").await["limits"].clone();
    assert_eq!((&now["stopped"], &now["personPerDay"]), (&json!(true), &json!(0)), "{now}");
    // What a change does not name stays as it is.
    let change = json!({"version": now["version"], "allPerDay": 3});
    let saved = owner.post("/api/limits", change).await["limits"].clone();
    assert_eq!((&saved["stopped"], &saved["allPerDay"]), (&json!(true), &json!(3)), "{saved}");
    refused(owner.try_post("/api/limits", json!({"version": saved["version"], "allToken": 1})).await, 422).await;
}
