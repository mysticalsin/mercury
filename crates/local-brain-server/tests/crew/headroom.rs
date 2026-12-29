//! Room on a person's own computer.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crew_core::headroom::Disk;
use reqwest::Method;
use reqwest::multipart::{Form, Part};
use serde_json::{Value, json};

use crate::case::{Case, OWNER, config};

#[tokio::test]
async fn on_a_persons_own_computer_a_gigabyte_stays_free_and_a_full_disk_says_so() {
    const PLENTY: u64 = 100_000_000_000;
    let case = Case::new();
    let free = Arc::new(AtomicU64::new(PLENTY));
    let disk = free.clone();
    let settings = config(OWNER);
    settings.disk.set(Disk(Arc::new(move |_| Some(disk.load(Ordering::Relaxed))))).unwrap();
    let me = case.serve_with(settings, 0, None).await;
    let made = me.post("/api/workspaces", json!({"name": "Studio"})).await;
    let wid = made["id"].as_str().unwrap();
    let upload = || {
        let file = Part::bytes(b"welcome here".to_vec()).file_name("sample.md");
        let form = Form::new().part("file", file).text("metadata", "{}");
        let request = me.request(Method::POST, &format!("/api/w/{wid}/upload")).multipart(form).build().unwrap();
        me.http.execute(request)
    };
    let add = format!("/api/w/{wid}/action/todo.create");

    free.store(900_000_000, Ordering::Relaxed);
    assert_eq!(upload().await.unwrap().status(), 507);
    me.post(&add, json!({"title": "Small things still go on"})).await;

    free.store(100_000_000, Ordering::Relaxed);
    let refused = me.try_post(&add, json!({"title": "No room"})).await;
    assert_eq!(refused.status(), 507);
    assert_eq!(refused.json::<Value>().await.unwrap()["full"], true);

    free.store(PLENTY, Ordering::Relaxed);
    assert_eq!(upload().await.unwrap().status(), 200);
}
