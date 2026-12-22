//! The local tool and text reading routes over real loopback connections.

use std::sync::atomic::Ordering::SeqCst;

use crew_core::Config;
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, config, refused};

#[allow(dead_code)]
#[path = "../../../crew-core/tests/people/mcp_fixture.rs"]
mod mcp_fixture;

#[tokio::test]
async fn local_tools_connect_and_refresh_only_for_the_operator_and_the_exact_address() {
    let case = Case::new();
    let service = mcp_fixture::service();
    let enabled = Config { tool_urls: vec![service.url.clone()], ..config(OWNER) };
    let me = case.serve_with(enabled, 0, None).await;
    let made = me.post("/api/workspaces", json!({"name": "Studio"})).await;
    let wid = made["id"].as_str().unwrap();
    let path = format!("/api/w/{wid}/local-tools");
    let request = json!({"name": "Directory", "url": service.url});

    let guest = case.serve(OTHER).await;
    me.join(wid, &guest, "member").await;
    refused(guest.try_post(&path, request.clone()).await, 403).await;
    refused(me.try_post(&path, json!({"name": "Directory", "url": service.url, "key": "x"})).await, 422).await;
    assert!(service.envelopes.lock().unwrap().is_empty());

    let server = me.post(&path, request).await;
    assert_eq!(server["tools"][0]["name"], "directory");
    let snapshot = me.get(&format!("/api/w/{wid}")).await;
    let items = snapshot["entries"].as_array().unwrap();
    let shown = items.iter().find(|item| item["kind"] == "toolServer").unwrap();
    assert_eq!(shown["available"], true);
    assert_eq!(me.get("/api/session").await["capabilities"]["localTools"], true);

    let pinned = json!({"id": server["id"], "version": server["version"]});
    service.failure.store(502, SeqCst);
    let failed = me.post(&format!("{path}/refresh"), pinned.clone()).await;
    assert_eq!(failed["failure"], "Local tool service returned HTTP 502.");
    refused(me.try_post(&format!("{path}/refresh"), pinned).await, 409).await;
}

#[tokio::test]
async fn text_is_read_for_a_manager_and_dropped_when_the_source_is_withdrawn_meanwhile() {
    use std::os::unix::fs::PermissionsExt;

    let case = Case::new();
    let folder = case.folder();
    let reader = folder.join("reader");
    let at = folder.display();
    // Waits for `go` once `hold` exists, so a change can land during the reading.
    let script = format!(
        "#!/bin/sh\ncat > /dev/null\n: > '{at}/started'\n\
         while [ -e '{at}/hold' ] && [ ! -e '{at}/go' ]; do sleep 0.05; done\necho LAKE VIEW\n"
    );
    std::fs::write(&reader, script).unwrap();
    std::fs::set_permissions(&reader, std::fs::Permissions::from_mode(0o700)).unwrap();
    let me = case.serve_with(Config { text_reader: Some(reader), ..config(OWNER) }, 0, None).await;
    let made = me.post("/api/workspaces", json!({"name": "Studio"})).await;
    let wid = made["id"].as_str().unwrap().to_string();

    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(4, 4).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let form = reqwest::multipart::Form::new()
        .part("file", reqwest::multipart::Part::bytes(png.into_inner()).file_name("Meet.png"))
        .text("metadata", json!({"scope": "private", "purpose": "brain"}).to_string());
    let request = me.request(reqwest::Method::POST, &format!("/api/w/{wid}/upload")).multipart(form);
    let record: Value = request.send().await.unwrap().json().await.unwrap();
    let find = |id: &Value| case.open(&wid, OWNER, |ctx| ctx.find(id.as_str().unwrap()));
    let entry = find(&record["knowledge"]);
    let source = find(&entry.get("source").clone());
    let file = find(&record["id"]);
    let pins = json!({"id": entry.id, "version": entry.version, "sourceVersion": source.version,
        "fileVersion": file.version});
    let path = format!("/api/w/{wid}/read-text");

    let reading = me.post(&path, pins.clone()).await;
    assert_eq!((reading["text"].as_str(), reading["count"].as_i64()), (Some("LAKE VIEW"), Some(1)));
    let mut far = pins.clone();
    far["index"] = 100_000.into();
    refused(me.try_post(&path, far).await, 422).await;

    std::fs::write(folder.join("hold"), "").unwrap();
    std::fs::remove_file(folder.join("started")).unwrap();
    let late = me.try_post(&path, pins);
    let withdraw = async {
        while !folder.join("started").exists() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let off = json!({"id": source.id, "version": source.version, "enabled": false});
        me.act(&wid, "source.toggle", off).await;
        std::fs::write(folder.join("go"), "").unwrap();
    };
    let (late, ()) = tokio::join!(late, withdraw);
    let message = refused(late, 409).await;
    assert!(!message.contains("LAKE"));
}
