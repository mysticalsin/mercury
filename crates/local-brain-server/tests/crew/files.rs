//! Uploads, downloads, the viewer and what each person may reach.

use reqwest::multipart::{Form, Part};
use reqwest::{Method, Response};
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, Server, refused};

async fn upload(me: &Server, wid: &str, name: &str, data: &[u8], details: &str) -> Response {
    let file = Part::bytes(data.to_vec()).file_name(name.to_string());
    let form = Form::new().part("file", file).text("metadata", details.to_string());
    // Browsers send the exact size, and the server needs it.
    let request = me.request(Method::POST, &format!("/api/w/{wid}/upload")).multipart(form).build().unwrap();
    me.http.execute(request).await.unwrap()
}

async fn saved(me: &Server, wid: &str, name: &str, data: &[u8]) -> String {
    let reply = upload(me, wid, name, data, "{}").await;
    assert_eq!(reply.status(), 200);
    reply.json::<Value>().await.unwrap()["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn an_upload_is_private_and_served_in_parts() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let other = case.serve(OTHER).await;
    me.join(&wid, &other, "member").await;
    let reply = upload(&me, &wid, "sample.md", b"welcome here", r#"{"purpose":"brain"}"#).await;
    assert_eq!(reply.status(), 200);
    let made: Value = reply.json().await.unwrap();
    let (key, note) = (made["id"].as_str().unwrap(), made["knowledge"].as_str().unwrap());
    let url = format!("/api/w/{wid}/files/{key}");
    let whole = me.try_get(&url).await;
    assert_eq!(whole.headers()["content-disposition"], "attachment; filename*=UTF-8''sample.md");
    assert_eq!(whole.bytes().await.unwrap(), "welcome here");
    let part = |range: &str| me.request(Method::GET, &url).header("range", range).send();
    let some = part("bytes=1-3").await.unwrap();
    assert_eq!((some.status().as_u16(), &some.headers()["content-range"]), (206, &"bytes 1-3/12".parse().unwrap()));
    assert_eq!(some.bytes().await.unwrap(), "elc");
    let past = part("bytes=60-80").await.unwrap();
    assert_eq!((past.status().as_u16(), &past.headers()["content-range"]), (416, &"bytes */12".parse().unwrap()));
    for path in [url.clone(), format!("/api/w/{wid}/history/{key}"), format!("/api/w/{wid}/item/{note}")] {
        refused(other.try_get(&path).await, 404).await;
    }
}

#[tokio::test]
async fn an_upload_with_wrong_details_is_refused() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let stranger = case.serve(OTHER).await;
    for details in ["oops", "[]", r#"{"extra":1}"#, r#"{"scope":"everyone"}"#, r#"{"purpose":"other"}"#] {
        refused(upload(&me, &wid, "sample.md", b"text", details).await, 422).await;
    }
    refused(upload(&me, &wid, "folder/sample.md", b"text", "{}").await, 422).await;
    refused(upload(&me, &wid, "empty.md", b"", "{}").await, 422).await;
    refused(upload(&me, &wid, "big.md", &vec![b'x'; 100_000_001], "{}").await, 422).await;
    refused(upload(&stranger, &wid, "sample.md", b"text", "{}").await, 404).await;
    assert_eq!(case.open(&wid, OWNER, |ctx| ctx.all("artifact")).len(), 0);
}

#[tokio::test]
async fn only_media_opens_in_the_window() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    for (name, mode) in [("clip.mp4", "inline"), ("page.html", "attachment"), ("drawing.svg", "attachment")] {
        let key = saved(&me, &wid, name, b"<script>alert(1)</script>").await;
        let reply = me.try_get(&format!("/api/w/{wid}/files/{key}?inline=true")).await;
        let shown = reply.headers()["content-disposition"].to_str().unwrap();
        assert!(shown.starts_with(mode), "{name}: {shown}");
        assert_eq!(reply.headers()["x-content-type-options"], "nosniff");
    }
}

#[tokio::test]
async fn pages_are_found_and_exported_by_those_who_can_see_them() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let other = case.serve(OTHER).await;
    me.join(&wid, &other, "member").await;
    let page = me.act(&wid, "artifact.create", json!({"name": "Outlook", "text": "forecast Àpril"})).await;
    let id = page["id"].as_str().unwrap();
    let (search, query) = (format!("/api/w/{wid}/library-search"), json!({"query": "àPRIL"}));
    assert_eq!(me.post(&search, query.clone()).await, json!([id]));
    assert_eq!(other.post(&search, query.clone()).await, json!([]));
    me.act(&wid, "artifact.share", json!({"id": id, "version": 1, "scope": "workspace"})).await;
    assert_eq!(other.post(&search, query).await, json!([id]));
    let file = other.try_get(&format!("/api/w/{wid}/files/{id}?fmt=pdf")).await;
    assert_eq!(file.headers()["content-type"], "application/pdf");
    assert!(file.bytes().await.unwrap().starts_with(b"%PDF-"));
    refused(other.try_get(&format!("/api/w/{wid}/files/{id}?fmt=exe")).await, 422).await;
}

#[tokio::test]
async fn the_viewer_needs_the_current_version() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let other = case.serve(OTHER).await;
    me.join(&wid, &other, "member").await;
    let key = saved(&me, &wid, "list.csv", b"name\nAda\n").await;
    let path = format!("/api/w/{wid}/preview/{key}");
    let view = me.get(&format!("{path}?version=1&index=0")).await;
    assert_eq!((&view["kind"], &view["rows"]), (&json!("grid"), &json!([[1, ["name"]], [2, ["Ada"]]])));
    refused(me.try_get(&format!("{path}?version=2&index=0")).await, 409).await;
    refused(me.try_get(&format!("{path}?version=1&index=1")).await, 422).await;
    refused(me.try_get(&format!("{path}?version=x")).await, 422).await;
    refused(other.try_get(&format!("{path}?version=1&index=0")).await, 404).await;
}

#[tokio::test]
async fn schedules_offer_a_calendar_and_their_skipped_times() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let agents = case.open(&wid, OWNER, |ctx| ctx.all("agent"));
    let lead = agents.iter().find(|agent| agent.has("lead")).unwrap();
    let plan = json!({"agent": lead.id, "name": "Rounds", "prompt": "/today", "frequency": "Daily", "at": "09:00"});
    let made = me.act(&wid, "schedule.save", plan).await;
    let file = me.try_get(&format!("/api/w/{wid}/schedules.ics")).await;
    assert_eq!(file.headers()["content-disposition"], "attachment; filename=\"schedules.ics\"");
    assert!(file.text().await.unwrap().contains("SUMMARY:Rounds"));
    let gaps = format!("/api/w/{wid}/schedules/{}/gaps", made["id"].as_str().unwrap());
    refused(me.try_get(&format!("{gaps}/1")).await, 404).await;
    for wrong in ["0", "-1", "x", "9223372036854775808", "1?before=-1", "1?before=x"] {
        refused(me.try_get(&format!("{gaps}/{wrong}")).await, 422).await;
    }
}

#[tokio::test]
async fn a_calendar_address_needs_no_sign_in_and_stops_working_when_reset() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let agents = case.open(&wid, OWNER, |ctx| ctx.all("agent"));
    let lead = agents.iter().find(|agent| agent.has("lead")).unwrap();
    let plan = json!({"agent": lead.id, "name": "Rounds", "prompt": "/today", "frequency": "Daily", "at": "09:00"});
    me.act(&wid, "schedule.save", plan).await;
    let address = me.act(&wid, "calendar.link", json!({})).await["path"].as_str().unwrap().to_string();
    // What a calendar app sends: no token and no cookie.
    let open = |path: &str| reqwest::get(format!("{}{path}", me.base));
    let reply = open(&address).await.unwrap();
    assert_eq!(reply.status(), 200);
    assert!(reply.text().await.unwrap().contains("SUMMARY:Rounds"));
    let shown = me.get(&format!("/api/w/{wid}")).await.to_string();
    let secret = address.trim_start_matches("/calendar/").trim_end_matches(".ics");
    assert!(!shown.contains(secret) && !shown.contains("\"digest\""), "the secret is not kept or shown");
    let again = me.act(&wid, "calendar.link", json!({})).await["path"].as_str().unwrap().to_string();
    assert_eq!(open(&address).await.unwrap().status(), 404);
    assert_eq!(open(&again).await.unwrap().status(), 200);
    me.act(&wid, "calendar.off", json!({})).await;
    assert_eq!(open(&again).await.unwrap().status(), 404);
}

#[tokio::test]
async fn brain_uploads_work_as_the_interface_sends_them() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    // The fields add-knowledge.js sends for a document, a picture and a folder.
    let details = json!({"area": "Business", "slot": "s".repeat(100), "title": "", "description": "d".repeat(1200),
        "scope": "private", "room": "", "agent": "", "purpose": "brain", "text": ""});
    let folder = json!({"purpose": "brain", "scope": "private", "folder": "Reports"});
    let own = json!({"purpose": "brain", "scope": "private", "text": "A red door"});
    for (details, field, value) in
        [(details, "slot", "s".repeat(100)), (folder, "folder", "Reports".into()), (own, "text", "A red door".into())]
    {
        // Each its own words: the very same file would be the one already there.
        let reply = upload(&me, &wid, "plan.md", format!("walnut plan {field}").as_bytes(), &details.to_string()).await;
        assert_eq!(reply.status(), 200, "{field}");
        let made: Value = reply.json().await.unwrap();
        let note = me.get(&format!("/api/w/{wid}/item/{}", made["knowledge"].as_str().unwrap())).await;
        let source = me.get(&format!("/api/w/{wid}/item/{}", note["source"].as_str().unwrap())).await;
        assert!(note[field] == value || source[field] == value, "{field}: {note} {source}");
    }
}

#[tokio::test]
async fn an_unread_document_is_read_again_through_its_own_route() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let reply = upload(&me, &wid, "x.pdf", b"unreadable", r#"{"purpose":"brain"}"#).await;
    let note = reply.json::<Value>().await.unwrap()["knowledge"].as_str().unwrap().to_string();
    let path = format!("/api/w/{wid}/action/brain.retry-file");
    let again = me.post(&path, json!({"id": note, "version": 1})).await;
    assert_eq!((&again["state"], &again["version"]), (&json!("pending"), &json!(2)));
    refused(me.try_post(&path, json!({"id": note, "version": 1})).await, 409).await;
    refused(me.try_post(&path, json!({"id": note})).await, 422).await;
}

#[tokio::test]
async fn a_file_of_an_unknown_kind_past_the_old_limit_is_kept() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let key = saved(&me, &wid, "scan.bin", &vec![0; 60_000_000]).await;
    let reply = me.try_get(&format!("/api/w/{wid}/files/{key}?inline=true")).await;
    assert_eq!(reply.headers()["content-type"], "application/octet-stream");
    assert!(reply.headers()["content-disposition"].to_str().unwrap().starts_with("attachment"));
}

#[tokio::test]
async fn the_same_file_added_again_uses_the_one_that_is_there() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let add = |name: &'static str, data: &'static [u8], details: &'static str| {
        let (me, wid) = (&me, &wid);
        async move {
            let reply = upload(me, wid, name, data, details).await;
            assert_eq!(reply.status(), 200);
            reply.json::<Value>().await.unwrap()
        }
    };
    let chat = r#"{"purpose":"chat"}"#;
    let first = add("payments.csv", b"amount\n1\n", chat).await;
    let again = add("payments.csv", b"amount\n1\n", chat).await;
    assert_eq!((&again["id"], &again["existing"]), (&first["id"], &json!(true)));
    let other = add("payments.csv", b"amount\n2\n", chat).await;
    assert_ne!(other["id"], first["id"]);
    let brain = r#"{"purpose":"brain"}"#;
    let note = add("call.txt", b"Nordlys wants a plan.", brain).await;
    let repeat = add("call copy.txt", b"Nordlys wants a plan.", brain).await;
    assert_eq!((&repeat["knowledge"], &repeat["existing"]), (&note["knowledge"], &json!(true)));
    assert_eq!(case.open(&wid, OWNER, |ctx| ctx.all("source")).len(), 1);
    assert_eq!(case.open(&wid, OWNER, |ctx| ctx.all("artifact")).len(), 3);
    // Words typed about the same picture are not thrown away: they make their own entry.
    let described = add("call.txt", b"Nordlys wants a plan.", r#"{"purpose":"brain","text":"A red door"}"#).await;
    assert_ne!(described["knowledge"], note["knowledge"]);
}
