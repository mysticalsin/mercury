//! The room on the disk: what is refused and when, who sees it, and what a disk that is full must not
//! do to anybody's sign-in. Free room is what the test says it is.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use reqwest::{Method, Response};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::case::{Browser, Case, MEMBER, Start, refused};

const SECRET: &str = "a-server-secret-of-at-least-32-characters";
const PLENTY: u64 = 100_000_000_000;
/// Above the floor, and under the reserve of a server.
const SHORT: u64 = 400_000_000;
/// Under the floor.
const FULL: u64 = 100_000_000;

async fn served() -> (Case, Arc<AtomicU64>) {
    let free = Arc::new(AtomicU64::new(PLENTY));
    let case = Case::with(Start { real_rules: true, free: Some(free.clone()), ..Start::default() }).await;
    (case, free)
}

async fn upload(person: &Browser, workspace: &str, bytes: usize) -> Response {
    let file = reqwest::multipart::Part::bytes(vec![b'a'; bytes]).file_name("notes.txt");
    let form = reqwest::multipart::Form::new().part("file", file);
    let request = person.request(Method::POST, &format!("/api/w/{workspace}/upload"));
    request.multipart(form).send().await.unwrap()
}

async fn id_of(response: Response) -> String {
    assert_eq!(response.status(), 200);
    let value: Value = response.json().await.unwrap();
    value["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn what_brings_bytes_in_stops_at_the_reserve_and_small_changes_go_on() {
    let (case, free) = served().await;
    let (_, mut member, studio) = case.two().await;
    let file = id_of(upload(&member, &studio, 1_000_000).await).await;
    let note = member.post("/api/notes", json!({"title": "Plan", "body": "Words"})).await;
    let note = note["note"]["id"].as_str().unwrap().to_string();
    free.store(SHORT, Ordering::Relaxed);

    refused(upload(&member, &studio, 1_000).await, 507).await;
    let copy = json!({"id": file, "version": 1, "name": "again.txt"});
    refused(member.try_post(&format!("/api/w/{studio}/action/artifact.copy"), copy).await, 507).await;
    let attached = json!({"filename": "a.txt", "contentBase64": "d29yZHM="});
    refused(member.try_post(&format!("/api/notes/{note}/attachments"), attached).await, 507).await;
    refused(member.try_post(&format!("/api/notes/{note}/duplicate"), json!({})).await, 507).await;
    let step = member.request(Method::PUT, "/api/step/file?path=Projects/a.md").body("x").send().await.unwrap();
    refused(step, 507).await;

    member.act(&studio, "todo.create", json!({"title": "Still here"})).await;
    member.act(&studio, "artifact.delete", json!({"id": file, "version": 1})).await;
    member.sign_in(MEMBER, "Phone").await;
}

#[tokio::test]
async fn an_all_but_full_disk_takes_no_change_but_what_frees_room() {
    let (case, free) = served().await;
    let (_, mut member, studio) = case.two().await;
    let note = member.post("/api/notes", json!({"title": "Plan", "body": "Words"})).await;
    let note = note["note"]["id"].as_str().unwrap().to_string();
    free.store(FULL, Ordering::Relaxed);

    let todo = json!({"title": "No room"});
    let said = refused(member.try_post(&format!("/api/w/{studio}/action/todo.create"), todo).await, 507).await;
    assert_eq!(said["detail"], crew_core::headroom::FULL);
    assert_eq!(said["full"], true);
    refused(member.try_post("/api/notes", json!({"title": "Two", "body": ""})).await, 507).await;
    let deleted = member.request(Method::DELETE, &format!("/api/notes/{note}")).send().await.unwrap();
    assert_eq!(deleted.status(), 200);
    member.sign_in(MEMBER, "Phone").await;
    member.get("/api/session").await;
    let health = member.try_get("/healthz").await;
    assert_eq!(health.status(), 200);
    assert!(health.text().await.unwrap().contains("disk low"));
}

#[tokio::test]
async fn each_person_has_the_room_the_owner_gives_and_only_the_owner_sees_the_disk() {
    let (case, _) = served().await;
    let (owner, member, studio) = case.two().await;
    let version = owner.get("/api/limits").await["limits"]["version"].clone();
    owner.post("/api/limits", json!({"version": version, "personRoom": 3_000_000})).await;
    assert_eq!(upload(&member, &studio, 2_000_000).await.status(), 200);
    let said = refused(upload(&member, &studio, 2_000_000).await, 507).await;
    assert!(said["detail"].as_str().unwrap().contains("each person"), "{said}");
    // The owner's own is not taken up by the member's.
    assert_eq!(upload(&owner, &studio, 2_000_000).await.status(), 200);

    let storage = format!("/api/w/{studio}/storage");
    assert_eq!(member.get(&storage).await["free"], Value::Null);
    assert!(owner.get(&storage).await["free"].is_u64());
    let report = owner.get("/api/limits").await;
    let room = report["room"].as_array().unwrap();
    let theirs = room.iter().find(|person| person["address"] == MEMBER).unwrap();
    assert!(theirs["bytes"].as_u64().unwrap() >= 2_000_000, "{report}");
}

#[tokio::test]
async fn a_database_that_cannot_be_written_or_read_signs_nobody_out() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (owner, member, _) = case.two().await;
    let db = rusqlite::Connection::open(case.data().join("workspace.sqlite")).unwrap();
    db.execute_batch("CREATE TRIGGER stuck BEFORE UPDATE ON sessions BEGIN SELECT RAISE(ABORT,'full'); END")
        .unwrap();
    case.let_pass(120_000);
    member.get("/api/session").await;
    owner.get("/api/admin/status").await;

    db.execute_batch("ALTER TABLE sessions RENAME TO elsewhere").unwrap();
    let said = refused(member.try_get("/api/session").await, 503).await;
    assert!(said["detail"].as_str().unwrap().contains("database"), "{said}");
    db.execute_batch("ALTER TABLE elsewhere RENAME TO sessions").unwrap();
    member.get("/api/session").await;
}

/// Says that a large file is coming, sends its first bytes and then nothing.
async fn standing_still(person: &Browser, base: &str, workspace: &str) -> TcpStream {
    let mut line = TcpStream::connect(base.strip_prefix("http://").unwrap()).await.unwrap();
    let head = format!(
        "POST /api/w/{workspace}/upload HTTP/1.1\r\nhost: {}\r\norigin: {}\r\ncookie: {}\r\nx-mercury: local\r\n\
         content-type: multipart/form-data; boundary=x\r\ncontent-length: 20000000\r\n\r\n--x\r\n\
         content-disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\n\r\nwords",
        person.host, person.origin, person.cookie.as_deref().unwrap(),
    );
    line.write_all(head.as_bytes()).await.unwrap();
    line
}

#[tokio::test]
async fn two_large_uploads_at_a_time_and_one_that_stands_still_is_dropped() {
    let (turn_wait, stall) = (Some(Duration::from_millis(500)), Some(Duration::from_secs(3)));
    let case = Case::with(Start { real_rules: true, turn_wait, stall, ..Start::default() }).await;
    let (owner, member, studio) = case.two().await;
    let mut first = standing_still(&member, &case.base, &studio).await;
    let _second = standing_still(&member, &case.base, &studio).await;
    tokio::time::sleep(Duration::from_millis(500)).await;

    let said = refused(upload(&owner, &studio, 6_000_000).await, 503).await;
    assert!(said["detail"].as_str().unwrap().contains("Try again"), "{said}");
    // A small file waits for nobody.
    assert_eq!(upload(&owner, &studio, 1_000).await.status(), 200);
    let mut answer = [0; 12];
    let read = tokio::time::timeout(Duration::from_secs(20), first.read_exact(&mut answer)).await;
    read.expect("the upload that stands still is answered").unwrap();
    assert!(answer.starts_with(b"HTTP/1.1 4"), "{}", String::from_utf8_lossy(&answer));
    assert_eq!(upload(&owner, &studio, 6_000_000).await.status(), 200);
}

#[tokio::test]
async fn a_server_keeps_no_open_copy_of_its_database_beside_its_sealed_backups() {
    let start = || Start { real_rules: true, secret: Some(SECRET), ..Start::default() };
    let case = Case::with(start()).await;
    case.two().await;
    let case = case.restart(start()).await;
    let copies = case.data().join("workspace.sqlite.backups");
    let daily = || {
        let found = std::fs::read_dir(&copies).into_iter().flatten().flatten();
        found.filter(|entry| entry.file_name().to_string_lossy().contains("-daily")).count()
    };
    assert_eq!(daily(), 0);
    // One from before goes once a backup was made and checked.
    std::fs::create_dir_all(&copies).unwrap();
    std::fs::write(copies.join("20260101T000000000-daily.sqlite"), "old").unwrap();
    let mut owner = case.browser();
    owner.sign_in(crate::case::OWNER, "Desk").await;
    owner.post("/api/admin/backup", json!({})).await;
    owner.post("/api/admin/backup/check", json!({})).await;
    assert_eq!(daily(), 0);
}

#[tokio::test]
async fn room_running_short_sends_one_line_and_the_status_page_says_what_the_next_update_needs() {
    let hook = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let alert = Some(format!("http://127.0.0.1:{}/alert", hook.local_addr().unwrap().port()));
    // A server calls nothing on its own machine. This one stands where a public address would.
    guard::policy::stand_in_for_test(alert.as_deref().unwrap());
    let free = Arc::new(AtomicU64::new(PLENTY));
    let start = Start { real_rules: true, free: Some(free.clone()), secret: Some(SECRET), alert, ..Start::default() };
    let case = Case::with(start).await;
    let (owner, ..) = case.two().await;
    assert_eq!(owner.get("/api/admin/status").await["room"], json!({"short": false, "update": true}));
    free.store(FULL, Ordering::Relaxed);
    assert_eq!(owner.get("/api/admin/status").await["room"], json!({"short": true, "update": false}));

    let line = async {
        let (mut from, _) = hook.accept().await.unwrap();
        let mut heard = Vec::new();
        let mut part = [0; 1024];
        while !String::from_utf8_lossy(&heard).contains("room.") {
            let read = from.read(&mut part).await.unwrap();
            assert!(read > 0, "{}", String::from_utf8_lossy(&heard));
            heard.extend_from_slice(&part[..read]);
        }
        from.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").await.unwrap();
        String::from_utf8_lossy(&heard).into_owned()
    };
    let line = tokio::time::timeout(Duration::from_secs(10), line).await.expect("a line");
    let said = line.split_once("\r\n\r\n").unwrap().1;
    assert!(!said.contains('@') && !said.contains('/'), "{said}");
    let again = tokio::time::timeout(Duration::from_secs(2), hook.accept()).await;
    assert!(again.is_err(), "the same reason is told once a day");
}

/// Signs a line's request as `person`, with what a window's request carries.
fn head(person: &Browser, path: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nhost: {}\r\norigin: {}\r\ncookie: {}\r\nx-mercury: local\r\n",
        person.host, person.origin, person.cookie.as_deref().unwrap(),
    )
}

async fn answered(line: &mut TcpStream) -> String {
    let mut answer = [0; 12];
    let read = tokio::time::timeout(Duration::from_secs(30), line.read_exact(&mut answer)).await;
    read.expect("an answer").unwrap();
    String::from_utf8_lossy(&answer).into_owned()
}

#[tokio::test]
async fn a_body_that_names_no_size_is_not_taken_past_the_room_check() {
    let (case, _) = served().await;
    let (owner, member, _) = case.two().await;
    let version = owner.get("/api/limits").await["limits"]["version"].clone();
    owner.post("/api/limits", json!({"version": version, "personRoom": 1_000_000})).await;
    let note = member.post("/api/notes", json!({"title": "Plan", "body": "Words"})).await;
    let note = note["note"]["id"].as_str().unwrap().to_string();
    // Two megabytes, more than the person's room, sent in pieces that name no size.
    let body = json!({"filename": "a.txt", "contentBase64": "d29y".repeat(700_000)}).to_string();
    let mut line = TcpStream::connect(case.base.strip_prefix("http://").unwrap()).await.unwrap();
    let start = format!(
        "{}content-type: application/json\r\ntransfer-encoding: chunked\r\n\r\n{:x}\r\n",
        head(&member, &format!("/api/notes/{note}/attachments")), body.len(),
    );
    line.write_all(start.as_bytes()).await.unwrap();
    let _ = line.write_all(body.as_bytes()).await;
    let _ = line.write_all(b"\r\n0\r\n\r\n").await;
    assert_eq!(answered(&mut line).await, "HTTP/1.1 413");
}

#[tokio::test]
async fn what_is_captured_asks_for_room_too() {
    let (case, free) = served().await;
    let (_, member, _) = case.two().await;
    free.store(SHORT, Ordering::Relaxed);
    let file = json!({"name": "a.txt", "contentBase64": "d29yZHM="});
    refused(member.try_post("/api/capture", file).await, 507).await;
    let link = json!({"url": "https://example.com/page"});
    refused(member.try_post("/api/capture/link", link).await, 507).await;
}

#[tokio::test]
async fn an_upload_that_waited_for_its_turn_is_not_dropped_for_the_wait() {
    let (turn_wait, stall) = (Some(Duration::from_secs(20)), Some(Duration::from_secs(2)));
    let case = Case::with(Start { real_rules: true, turn_wait, stall, ..Start::default() }).await;
    let (owner, member, studio) = case.two().await;
    // Two that keep moving hold both turns for longer than a body may stand still.
    let mut holders = vec![
        standing_still(&member, &case.base, &studio).await,
        standing_still(&member, &case.base, &studio).await,
    ];
    tokio::time::sleep(Duration::from_millis(300)).await;

    let start = "--x\r\ncontent-disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\n\r\n";
    let (piece, pieces, end) = (vec![b'a'; 1_000_000], 6, "\r\n--x--\r\n");
    let length = start.len() + pieces * piece.len() + end.len();
    let mut line = TcpStream::connect(case.base.strip_prefix("http://").unwrap()).await.unwrap();
    let request = format!(
        "{}content-type: multipart/form-data; boundary=x\r\ncontent-length: {length}\r\n\r\n{start}",
        head(&owner, &format!("/api/w/{studio}/upload")),
    );
    line.write_all(request.as_bytes()).await.unwrap();

    let part = vec![b'a'; 200_000];
    for _ in 0..16 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        for holder in &mut holders {
            holder.write_all(&part).await.unwrap();
        }
    }
    holders.clear();
    for _ in 0..pieces {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let _ = line.write_all(&piece).await;
    }
    let _ = line.write_all(end.as_bytes()).await;
    assert_eq!(answered(&mut line).await, "HTTP/1.1 200");
}

#[tokio::test]
async fn an_all_but_full_disk_still_answers_what_is_only_read() {
    let (case, free) = served().await;
    let (_, member, studio) = case.two().await;
    free.store(FULL, Ordering::Relaxed);
    for op in ["tasks.list", "records.list"] {
        let response = member.try_post(&format!("/api/w/{studio}/action/{op}"), json!({})).await;
        assert_eq!(response.status(), 200, "{op}: {}", response.text().await.unwrap());
    }
}
