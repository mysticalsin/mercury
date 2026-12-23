//! Rooms, standing work, discovery and imports as the window calls them.

use reqwest::Method;
use serde_json::{Value, json};

use crate::case::{Case, Server, refused};

async fn once(me: &Server, wid: &str, op: &str, id: &str, body: &Value) -> Value {
    let path = format!("/api/w/{wid}/action/{op}");
    let request = me.request(Method::POST, &path).header("x-request-id", id).json(body);
    let reply = request.send().await.unwrap();
    assert_eq!(reply.status(), 200);
    reply.json().await.unwrap()
}

fn rev(item: &Value) -> Value {
    json!({"id": item["id"], "version": item["version"]})
}

fn with(item: &Value, more: Value) -> Value {
    let mut data = rev(item);
    data.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    data
}

#[tokio::test]
async fn room_actions_answer_with_records_and_plain_refusals() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let agent = me.act(&wid, "catalog.hire", json!({"template": "Research partner"})).await;
    let form = json!({"name": "Launch", "agents": [agent["id"]]});
    let room = me.act(&wid, "room.save", form.clone()).await;
    assert_eq!((&room["kind"], &room["name"]), (&json!("room"), &json!("Launch")));
    let task = with(&room, json!({"assignee": me.state.actor, "title": "Check"}));
    let first = once(&me, &wid, "room.assign", "assign-form-1", &task).await;
    assert_eq!(first, once(&me, &wid, "room.assign", "assign-form-1", &task).await);
    let done = me.act(&wid, "room.task", with(&first, json!({"operation": "complete", "note": "OK"}))).await;
    assert_eq!(done["state"], "completed");

    let spec = json!({"workers": [agent["id"]], "reviewer": agent["id"], "parallel": 1});
    let path = format!("/api/w/{wid}/action/workflow.propose");
    let body = json!({"room": room["id"], "revision": 0, "spec": spec});
    let message = refused(me.try_post(&path, body).await, 422).await;
    assert_eq!(message, "Choose a reviewer who is not doing the work.");

    let path = format!("/api/w/{wid}/action/room.save");
    let mut unknown = form.clone();
    unknown["owner"] = "someone@example.invalid".into();
    refused(me.try_post(&path, unknown).await, 422).await;
    let path = format!("/api/w/{wid}/action/room.delete");
    let message = refused(me.try_post(&path, with(&room, json!({"name": "launch"}))).await, 422).await;
    assert_eq!(message, "Type the exact room name to confirm.");
    me.act(&wid, "room.delete", with(&room, json!({"name": "Launch"}))).await;
}

#[tokio::test]
async fn a_repeated_import_confirmation_has_one_result() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let role = json!({"name": "Trail planner", "purpose": "Plan", "origin": "Markdown", "instructions": "List."});
    let body = json!({"roles": [role]});
    let first = once(&me, &wid, "agent.import", "import-test-form", &body).await;
    assert_eq!(first["kind"], "agentImport");
    assert_eq!(first, once(&me, &wid, "agent.import", "import-test-form", &body).await);
}

#[tokio::test]
async fn discovery_and_team_hiring_work_over_the_api() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let rows = json!([{"template": "Research partner", "count": 4}]);
    let record = me.act(&wid, "discovery.save", json!({"total": 9, "rows": rows})).await;
    let skip = with(&record, json!({"template": "Research partner", "operation": "skip"}));
    let record = me.act(&wid, "discovery.update", skip).await;
    assert_eq!(record["rows"][0]["skipped"], true);
    let undo = with(&record, json!({"template": "Research partner", "operation": "undo"}));
    let record = me.act(&wid, "discovery.update", undo).await;
    let hire = with(&record, json!({"choices": [{"template": "Research partner"}]}));
    let record = me.act(&wid, "discovery.hire", hire).await;
    assert!(!record["rows"][0]["target"].as_str().unwrap().is_empty());
    me.act(&wid, "discovery.clear", rev(&record)).await;
    let team = me.act(&wid, "team.hire", json!({"template": "Finance team", "name": "Money"})).await;
    assert_eq!(team["room"]["template"], "Finance team");
}
