//! Backups over the door: who may see and fetch them, and restoring on a new, empty server.

use reqwest::Method;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::case::{Browser, Case, MEMBER, OWNER, PASSWORD, Start, code, refused};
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

/// A server with an owner and one workspace, its backup and the key to it.
async fn taken() -> (String, Vec<u8>) {
    let first = server(FIRST).await;
    let (owner, ..) = first.two().await;
    owner.post("/api/admin/backup", json!({})).await;
    let key = owner.post("/api/admin/backup/key", json!({})).await["key"].as_str().unwrap().to_string();
    let file = owner.try_get("/api/admin/backup/newest/file").await.bytes().await.unwrap().to_vec();
    (key, file)
}

/// Whoever has the link to a new server's first owner starts a restore of a backup of their own and
/// holds it back halfway. The person the server is meant for claims it meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_restore_begun_before_the_owner_claimed_the_server_changes_nothing() {
    const REAL: &str = "admin@example.invalid";
    let (key, file) = taken().await;
    let second = server(SECOND).await;
    let link = second.door.owner_link().unwrap().unwrap();
    let visitor = second.browser();

    let head = format!(
        "POST /api/door/restore HTTP/1.1\r\nhost: {}\r\norigin: {}\r\nx-mercury: local\r\nx-owner-code: {}\r\n\
         x-backup-key: {key}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        visitor.host,
        visitor.origin,
        code(&link),
        file.len()
    );
    let mut held = TcpStream::connect(second.base.strip_prefix("http://").unwrap()).await.unwrap();
    held.write_all(head.as_bytes()).await.unwrap();
    held.write_all(&file[..file.len() / 2]).await.unwrap();
    // The server has let the upload through once it writes it down.
    let upload = second.data().join("backups/.upload");
    for _ in 0..200 {
        if upload.exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(upload.exists(), "the upload was not taken");

    let mut real = second.browser();
    real.join(code(&link), REAL, "Alex").await;
    real.post("/api/workspaces", json!({"name": "Ours"})).await;

    held.write_all(&file[file.len() / 2..]).await.unwrap();
    let mut answer = String::new();
    held.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 409"), "{answer}");
    assert!(answer.contains("owner"), "{answer}");
    assert!(!second.door.again().is_cancelled(), "nothing was to be taken into use");
    assert!(!second.data().join("restore.next").exists());

    let second = second.restart(Start { secret: Some(SECOND), real_rules: true, ..Start::default() }).await;
    let mut real = second.browser();
    real.sign_in(REAL, "Laptop").await;
    assert!(real.cookie.is_some());
    let mut other = second.browser();
    let body = json!({"address": OWNER, "password": PASSWORD, "device": "Laptop"});
    let response = other.try_post("/api/door/sign-in", body).await;
    assert_ne!(response.status(), 200, "the backup's owner got in");
    other.cookie = None;
}

/// A member makes folders so deep that no copy of the server can be unpacked any more.
#[tokio::test(flavor = "multi_thread")]
async fn a_member_cannot_make_folders_that_stop_the_backups_of_everybody() {
    let case = server(FIRST).await;
    let (owner, member, _) = case.two().await;
    member.post("/api/step/folder", json!({"folder": "Projects"})).await;
    let notes = case.data().join("people").join(case.account(MEMBER)).join("notes");
    let mut left = 1000 - notes.as_os_str().len();
    let mut deep = String::from("Projects");
    left -= deep.len();
    while left > 1 {
        let part = (left - 1).min(100);
        deep = format!("{deep}/{}", "d".repeat(part));
        left -= part + 1;
    }
    let made = member.try_post("/api/step/folder", json!({"folder": deep})).await;
    let status = made.status();
    let said = made.text().await.unwrap();

    owner.post("/api/admin/backup", json!({})).await;
    let checked = owner.post("/api/admin/backup/check", json!({})).await;
    assert_eq!(checked["backup"]["checked"]["ok"], true, "{checked}");
    assert_eq!(status, 422, "{said}");
    assert!(said.contains("too long"), "{said}");
    let body = json!({"folder": "Projects/kept"});
    member.post("/api/step/folder", body).await;
    // A file as well as a folder.
    let path = format!("/api/step/file?path={deep}/a.md");
    let written = member.request(Method::PUT, &path).body("# a").send().await.unwrap().text().await.unwrap();
    assert!(written.contains("too long"), "{written}");
    assert!(!notes.join(deep.split('/').take(8).collect::<Vec<_>>().join("/")).exists());
}

/// The copies of the database beside it hold nothing of anybody's notes and keys, and putting one
/// back would bring back every password and session of that day.
#[tokio::test(flavor = "multi_thread")]
async fn on_a_server_nobody_can_put_a_copy_of_the_database_back() {
    let case = server(FIRST).await;
    let owner = case.owner().await;
    let listed = owner.try_get("/api/backups").await;
    let status = listed.status();
    assert_eq!(status, 404, "{}", listed.text().await.unwrap());
    let ask = json!({"database": "workspace", "file": "x"});
    refused(owner.try_post("/api/backups/restore", ask).await, 404).await;
    refused(owner.try_post("/api/backups/cancel", json!({})).await, 404).await;
}

/// Somebody deletes their account: their notes go with it, and no later backup holds them.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_an_account_takes_the_notes_folder_of_it() {
    let case = server(FIRST).await;
    let (owner, member, _) = case.two().await;
    member.post("/api/step/folder", json!({"folder": "Projects"})).await;
    let account = case.account(MEMBER);
    let folder = case.data().join("people").join(&account);
    let file = "/api/step/file?path=Projects/Mine.md";
    let written = member.request(Method::PUT, file).body("Only I read this.\n").send().await.unwrap();
    assert_eq!(written.status(), 200);
    // As the last restore keeps what was there before it.
    let aside = case.data().join("before-restore/20260101-000000/people").join(&account);
    std::fs::create_dir_all(aside.join("notes")).unwrap();
    std::fs::write(aside.join("notes/Old.md"), "Also mine.\n").unwrap();
    let before = owner.post("/api/admin/backup", json!({})).await;
    let notes = before["backup"]["newest"]["counts"]["notes"].as_u64().unwrap();

    // Its index, which holds the words of the notes.
    let index = workspace_core::state::dir_for(&folder.join("notes"));
    assert!(index.exists());

    let review = member.get("/api/account/removal").await;
    member.post("/api/account/removal", json!({"email": MEMBER, "review": review})).await;
    assert!(!folder.exists(), "the folder is still there");
    assert!(!index.exists(), "the index of the folder is still there");
    assert!(!aside.exists(), "the folder set aside by a restore is still there");
    let made = owner.post("/api/admin/backup", json!({})).await;
    assert_eq!(made["people"], 1, "{made}");
    // The one they wrote, and the one every new folder starts with.
    assert_eq!(made["backup"]["newest"]["counts"]["notes"], notes - 2, "{made}");
}

/// What a backup that was cut off leaves holds the database and the notes of everybody, unsealed.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_of_the_server_clears_what_a_cut_off_backup_left() {
    let case = server(FIRST).await;
    case.owner().await;
    let backups = case.data().join("backups");
    for folder in ["work-a1B2c3", "check-a1B2c3", "restore-a1B2c3"] {
        std::fs::create_dir_all(backups.join(folder)).unwrap();
        std::fs::write(backups.join(folder).join("workspace.sqlite"), "plain").unwrap();
    }
    for file in ["mercury-abc-1.mbk.partial", ".upload", "kept-by-somebody"] {
        std::fs::write(backups.join(file), "left").unwrap();
    }
    let case = case.restart(Start { secret: Some(FIRST), real_rules: true, ..Start::default() }).await;
    for gone in ["work-a1B2c3", "check-a1B2c3", "restore-a1B2c3", "mercury-abc-1.mbk.partial", ".upload"] {
        assert!(!backups.join(gone).exists(), "{gone}");
    }
    assert!(backups.join("kept-by-somebody").exists());
    drop(case);
}
