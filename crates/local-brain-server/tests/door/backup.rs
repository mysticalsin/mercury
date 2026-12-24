//! Backups over the door: who may see and fetch them, and restoring on a new, empty server.

use reqwest::Method;
use serde_json::{Value, json};

use super::case::{Browser, Case, MEMBER, OWNER, Start, code, refused};
use super::keys;

const FIRST: &str = "first-server-secret-0123456789abcdef";
const SECOND: &str = "second-server-secret-0123456789abcdef";

async fn server(secret: &'static str) -> Case {
    Case::with(Start { secret: Some(secret), real_rules: true, ..Start::default() }).await
}

/// "Restore from a backup", as the first page sends it.
pub(crate) async fn restore(browser: &Browser, owner_code: &str, key: &str, file: Vec<u8>) -> reqwest::Response {
    browser
        .request(Method::POST, "/api/door/restore")
        .header("x-owner-code", owner_code)
        .header("x-backup-key", key)
        .body(file)
        .send()
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_owner_sees_backups_and_fetching_one_or_the_key_needs_a_fresh_sign_in() {
    let case = server(FIRST).await;
    let (owner, member, _) = case.two().await;
    for path in ["/api/admin/status", "/api/admin/backup/newest", "/api/admin/backup/newest/file"] {
        refused(member.try_get(path).await, 403).await;
        refused(case.browser().try_get(path).await, 401).await;
    }
    refused(member.try_post("/api/admin/backup", json!({})).await, 403).await;
    refused(member.try_post("/api/admin/backup/key", json!({})).await, 403).await;

    let made = owner.post("/api/admin/backup", json!({})).await;
    assert_eq!(made["people"], 2);
    let checked = owner.post("/api/admin/backup/check", json!({})).await;
    assert_eq!(checked["backup"]["checked"]["ok"], true);
    assert_eq!(checked["backup"]["keyShown"], false);
    let key = owner.post("/api/admin/backup/key", json!({})).await["key"].as_str().unwrap().to_string();
    assert_eq!(key.replace('-', "").len(), 32);
    refused(owner.try_post("/api/admin/backup/key", json!({})).await, 409).await;

    let newest = owner.get("/api/admin/backup/newest").await;
    let whole = owner.try_get("/api/admin/backup/newest/file").await;
    assert_eq!(whole.status(), 200);
    let whole = whole.bytes().await.unwrap();
    assert_eq!(whole.len() as u64, newest["size"].as_u64().unwrap());
    assert_eq!(crew_core::keep::server::newest(&case.data()).unwrap().unwrap().sha256, newest["sha256"]);
    // A download that broke off goes on where it stopped.
    let rest = owner.request(Method::GET, "/api/admin/backup/newest/file").header("range", "bytes=10-").send().await.unwrap();
    assert_eq!(rest.status(), 206);
    assert_eq!(rest.bytes().await.unwrap(), whole.slice(10..));

    case.let_pass(11 * 60_000);
    let again = refused(owner.try_get("/api/admin/backup/newest/file").await, 403).await;
    assert_eq!(again["proof"], "download a backup", "{again}");
    refused(owner.try_post("/api/admin/backup/key", json!({"again": true})).await, 403).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_empty_server_takes_a_backup_of_another_one_and_people_sign_in_with_their_passwords() {
    let first = server(FIRST).await;
    let (owner, member, _) = first.two().await;
    let (tool, ..) = keys::key(&member, json!({"name": "Desk tool"})).await;
    assert_eq!(keys::ask(&first, &tool, "tools/list", json!({})).await.0, 200);
    owner.post("/api/admin/backup", json!({})).await;
    let key = owner.post("/api/admin/backup/key", json!({})).await["key"].as_str().unwrap().to_string();
    let file = owner.try_get("/api/admin/backup/newest/file").await.bytes().await.unwrap().to_vec();

    // A server somebody has joined takes no upload, whatever the link.
    refused(restore(&owner, "x.y", &key, file.clone()).await, 409).await;

    let second = server(SECOND).await;
    let visitor = second.browser();
    refused(restore(&visitor, "made-up.code", &key, file.clone()).await, 404).await;
    let link = second.door.owner_link().unwrap().unwrap();
    let wrong = "0000-0000-0000-0000-0000-0000-0000-0000";
    refused(restore(&visitor, code(&link), wrong, file.clone()).await, 422).await;
    refused(restore(&visitor, code(&link), &key, file[..file.len() - 9].to_vec()).await, 422).await;
    assert!(!second.data().join("backups/.upload").exists());

    let done = restore(&visitor, code(&link), &key, file).await;
    assert_eq!(done.status(), 200);
    let done: Value = done.json().await.unwrap();
    assert_eq!(done["counts"]["people"], 2, "{done}");
    assert!(second.door.again().is_cancelled(), "the server has to be opened again");

    let second = second.restart(Start { secret: Some(SECOND), real_rules: true, ..Start::default() }).await;
    assert_eq!(second.door.owner_link().unwrap(), None);
    for address in [OWNER, MEMBER] {
        let mut browser = second.browser();
        browser.sign_in(address, "Laptop").await;
        assert!(browser.cookie.is_some(), "{address}");
    }
    // It may have been taken away after the backup was made, so a tool gets a new key too.
    assert_eq!(keys::ask(&second, &tool, "tools/list", json!({})).await.0, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_nightly_backup_is_made_by_the_clock_of_the_server() {
    let case = server(FIRST).await;
    case.owner().await;
    for _ in 0..100 {
        if crew_core::keep::server::newest(&case.data()).unwrap().is_some() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("no backup after ten seconds");
}
