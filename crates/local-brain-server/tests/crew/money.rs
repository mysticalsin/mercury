//! Email drafts, to-dos, invoice reminders and page chats as the interface calls them.

use std::sync::Arc;
use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};

use crate::case::{Case, OTHER, Server, refused};
use crate::replies::Script;

async fn entries(me: &Server, wid: &str) -> Vec<Value> {
    me.get(&format!("/api/w/{wid}")).await["entries"].as_array().unwrap().clone()
}

async fn item(me: &Server, wid: &str, id: &Value) -> Value {
    entries(me, wid).await.into_iter().find(|e| &e["id"] == id).unwrap()
}

async fn main_chat(me: &Server, wid: &str) -> Value {
    let lead = entries(me, wid).await.into_iter().find(|e| e["kind"] == "agent").unwrap();
    me.act(wid, "thread.main", json!({"id": lead["id"]})).await
}

/// Wait until the worker has nothing left to do for this job.
async fn settled(me: &Server, wid: &str, id: &Value) -> Value {
    for _ in 0..1000 {
        let job = item(me, wid, id).await;
        if !matches!(job["status"].as_str(), Some("queued" | "running")) {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the run never settled");
}

fn rev(item: &Value, more: Value) -> Value {
    let mut data = json!({"id": item["id"], "version": item["version"]});
    data.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    data
}

fn action(wid: &str, op: &str) -> String {
    format!("/api/w/{wid}/action/{op}")
}

#[tokio::test]
async fn an_email_is_drafted_once_saved_as_a_file_and_downloaded_unsent() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let other = case.serve(OTHER).await;
    me.join(&wid, &other, "member").await;
    let background = me.state.start(Arc::new(Script));
    let thread = main_chat(&me, &wid).await;
    let note = json!({"to": ["reader@example.invalid"], "cc": [], "subject": "Hello", "text": "Body"});
    let mut spec = note.clone();
    spec["thread"] = thread["id"].clone();
    let send = || {
        let request = me.request(Method::POST, &action(&wid, "mail.prepare")).header("x-request-id", "mail-request-1");
        let request = request.json(&spec).send();
        async { request.await.unwrap().json::<Value>().await.unwrap() }
    };
    let draft = send().await;
    assert_eq!(send().await["id"], draft["id"]);
    assert_eq!((draft["status"].as_str(), draft["wait"].as_str()), (Some("waiting"), Some("draft")));
    let mut unknown = spec.clone();
    unknown["bcc"] = json!(["x@example.invalid"]);
    refused(me.try_post(&action(&wid, "mail.prepare"), unknown).await, 422).await;
    refused(other.try_post(&action(&wid, "mail.edit"), rev(&draft, note.clone())).await, 404).await;
    let edited = me.act(&wid, "mail.edit", rev(&draft, note.clone())).await;
    refused(me.try_post(&action(&wid, "mail.edit"), rev(&draft, note.clone())).await, 409).await;
    let aside = me.act(&wid, "mail.defer", rev(&edited, json!({}))).await;
    let back = me.act(&wid, "mail.restore", rev(&aside, json!({}))).await;
    let replaced = me.act(&wid, "mail.replace", rev(&back, note)).await;
    me.act(&wid, "job.respond", rev(&replaced, json!({"choice": "approve"}))).await;
    let done = settled(&me, &wid, &replaced["id"]).await;
    assert_eq!(done["result"], "Saved locally in Drafts. Not sent.");
    let url = format!("/api/w/{wid}/files/{}", done["output"].as_str().unwrap());
    let file = me.try_get(&url).await;
    assert_eq!(file.headers()["content-type"], "message/rfc822");
    let text = file.text().await.unwrap();
    assert!(text.contains("X-Unsent: 1"), "{text}");
    refused(other.try_get(&url).await, 404).await;
    tokio::task::spawn_blocking(move || background.stop()).await.unwrap();
}

#[tokio::test]
async fn todos_are_created_edited_delegated_and_cleared() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let background = me.state.start(Arc::new(Script));
    let made = me.act(&wid, "todo.create", json!({"title": "Check", "zone": "UTC"})).await;
    assert_eq!(item(&me, &wid, &made["id"]).await["available"], true);
    let edited = me.act(&wid, "todo.edit", rev(&made, json!({"title": "Check the route", "zone": "UTC"}))).await;
    let later = me.act(&wid, "todo.decide", rev(&edited, json!({"choice": "tomorrow", "zone": "UTC"}))).await;
    let open = me.act(&wid, "todo.decide", rev(&later, json!({"choice": "restore", "zone": "UTC"}))).await;
    refused(me.try_post(&action(&wid, "todo.decide"), rev(&open, json!({"choice": "later"}))).await, 422).await;
    let job = me.act(&wid, "todo.delegate", rev(&open, json!({"instructions": "/summary Check"}))).await;
    settled(&me, &wid, &job["id"]).await;
    let card = item(&me, &wid, &made["id"]).await;
    let next = me.act(&wid, "todo.create", json!({"title": "Second"})).await;
    let items: Vec<Value> = [&card, &next].iter().filter(|i| i["state"] == "open").map(|i| rev(i, json!({}))).collect();
    let cleared = me.act(&wid, "todo.clear", json!({"items": items})).await;
    assert_eq!(cleared["count"], items.len());
    let letter = json!({"to": ["a@example.invalid"], "subject": "Hello", "text": "A question"});
    let mine = me.act(&wid, "todo.create", json!({"title": "Third"})).await;
    let refusal = me.try_post(&action(&wid, "todo.followup"), rev(&mine, letter)).await;
    assert_eq!(refusal.status(), 422);
    assert!(refusal.text().await.unwrap().contains("Choose an overdue promise to you."));
    tokio::task::spawn_blocking(move || background.stop()).await.unwrap();
}

#[tokio::test]
async fn an_invoice_review_prepares_a_reminder_and_a_page_opens_its_own_chat() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let background = me.state.start(Arc::new(Script));
    let hire = json!({"name": "Collector", "template": "Collections", "purpose": "Review overdue invoices."});
    let agent = me.act(&wid, "agent.hire", hire).await;
    let thread = me.act(&wid, "thread.main", json!({"id": agent["id"]})).await;
    let bills = "id,account,email,due,amount,currency,status\nI-1,Oak,a@example.invalid,2020-01-02,10.50,usd,open\n";
    let data = json!({"name": "invoices.csv", "type": "Text and code", "text": bills});
    let file = me.act(&wid, "artifact.create", data).await;
    let send = json!({"thread": thread["id"], "prompt": "/collections", "attachments": [file["id"]]});
    let job = me.act(&wid, "job.send", send).await;
    let report = settled(&me, &wid, &job["id"]).await;
    assert_eq!(report["status"], "completed", "{report}");
    assert_eq!(report["invoiceReport"]["rows"][0]["amount"], "10.50");
    let draft = me.act(&wid, "invoice.reminder", rev(&report, json!({"invoice": "I-1"}))).await;
    assert_eq!(draft["proposal"]["to"], json!(["a@example.invalid"]));
    let page = me.act(&wid, "artifact.create", json!({"name": "Board", "text": "North"})).await;
    let chat = me.act(&wid, "page.chat", rev(&page, json!({}))).await;
    assert_eq!((chat["type"].as_str(), &chat["page"]), (Some("page"), &page["id"]));
    let send = json!({"thread": chat["id"], "prompt": "/append South", "pageVersion": page["version"]});
    let job = me.act(&wid, "job.send", send).await;
    let review = settled(&me, &wid, &job["id"]).await;
    assert_eq!(review["wait"], "approval", "{review}");
    me.act(&wid, "job.respond", rev(&review, json!({"choice": "approve"}))).await;
    settled(&me, &wid, &job["id"]).await;
    let saved = me.get(&format!("/api/w/{wid}/item/{}", page["id"].as_str().unwrap())).await;
    assert_eq!(saved["text"], "North\n\nSouth");
    tokio::task::spawn_blocking(move || background.stop()).await.unwrap();
}
