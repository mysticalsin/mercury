//! What an outsider or a person on the way out did at the door: kept somebody waiting, kept a
//! session fresh without the password, and finished a change after being signed out.

use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::case::{Browser, Case, MEMBER, OWNER, PASSWORD, Start, refused};
use crate::keys::{ask, key};

/// Sends the head and the first byte of a change, does `meanwhile`, sends the rest and returns the
/// status of the answer.
async fn slowly(case: &Case, who: &Browser, path: &str, extra: &str, body: Value, meanwhile: impl Future<Output = ()>) -> u16 {
    let body = body.to_string();
    let head = format!(
        "POST {path} HTTP/1.1\r\nhost: {}\r\norigin: {}\r\nx-mercury: local\r\ncontent-type: application/json\r\n\
         content-length: {}\r\nconnection: close\r\n{}{extra}\r\n",
        who.host,
        who.origin,
        body.len(),
        who.cookie.as_ref().map(|cookie| format!("cookie: {cookie}\r\n")).unwrap_or_default(),
    );
    let mut line = TcpStream::connect(case.base.strip_prefix("http://").unwrap()).await.unwrap();
    line.write_all(format!("{head}{}", &body[..1]).as_bytes()).await.unwrap();
    // The server has taken the request and waits for the rest.
    tokio::time::sleep(Duration::from_millis(500)).await;
    meanwhile.await;
    line.write_all(&body.as_bytes()[1..]).await.unwrap();
    let mut answer = Vec::new();
    tokio::time::timeout(Duration::from_secs(20), line.read_to_end(&mut answer)).await.unwrap().unwrap();
    let answer = String::from_utf8_lossy(&answer).into_owned();
    answer.split_whitespace().nth(1).and_then(|status| status.parse().ok()).unwrap_or_else(|| panic!("{answer}"))
}

#[tokio::test]
async fn a_change_that_is_still_arriving_is_not_made_for_somebody_who_was_switched_off() {
    let case = Case::new().await;
    let (owner, member, studio) = case.two().await;
    let off = async { owner.post("/api/door/people/off", json!({"address": MEMBER})).await; };
    let added = json!({"title": "Parting gift", "text": "kumquat", "scope": "workspace"});
    let status = slowly(&case, &member, &format!("/api/w/{studio}/action/brain.add"), "", added, off).await;
    assert_eq!(status, 401);
    let seen = owner.get(&format!("/api/w/{studio}")).await.to_string();
    assert!(!seen.contains("Parting gift"), "{seen}");
}

#[tokio::test]
async fn the_doors_own_changes_are_not_made_for_a_session_that_ended_on_the_way() {
    let case = Case::new().await;
    let (owner, _, _) = case.two().await;
    let mut other = case.browser();
    other.sign_in(OWNER, "Old tablet").await;
    let end = async {
        let devices = owner.get("/api/door/devices").await;
        for device in devices.as_array().unwrap().iter().filter(|device| device["here"] != true) {
            owner.post(&format!("/api/door/devices/{}/end", device["id"].as_str().unwrap()), json!({})).await;
        }
    };
    let status = slowly(&case, &other, "/api/door/people/off", "", json!({"address": MEMBER}), end).await;
    assert_eq!(status, 401);
    let people = owner.get("/api/door/people").await;
    assert!(people.as_array().unwrap().iter().all(|person| person["disabled"] == false), "{people}");
}

#[tokio::test]
async fn a_tools_call_that_is_still_arriving_is_not_made_once_its_key_has_ended() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (owner, member, _) = case.two().await;
    let (token, _, _) = key(&member, json!({"name": "Desk tool"})).await;
    let (status, tools) = ask(&case, &token, "tools/list", json!({})).await;
    assert_eq!(status, 200, "{tools}");
    let end = async { owner.post("/api/door/people/sign-out", json!({"address": MEMBER})).await; };
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "write_note", "arguments": {"title": "After the end", "content": "kumquat"}}});
    let tool = case.browser();
    let status = slowly(&case, &tool, "/mcp", &format!("authorization: Bearer {token}\r\n"), call, end).await;
    assert_eq!(status, 401);
    let notes = case.data().join("people").join(case.account(MEMBER)).join("notes").join("Notes");
    let written = std::fs::read_dir(notes).into_iter().flatten().flatten();
    assert!(written.map(|file| file.file_name()).all(|name| !name.to_string_lossy().contains("After the end")));
}

#[tokio::test]
async fn a_device_code_does_not_make_a_session_fresh_again() {
    let case = Case::new().await;
    let owner = case.owner().await;
    case.let_pass(9 * 60_000);
    let code = owner.post("/api/door/device-code", json!({})).await["code"].clone();
    let mut second = case.browser();
    let response = second.try_post("/api/door/device", json!({"code": code, "device": "Second"})).await;
    second.keep(response).await;
    // Two more minutes: eleven since anybody typed the password.
    case.let_pass(2 * 60_000);
    for browser in [&owner, &second] {
        let said = refused(browser.try_post("/api/door/device-code", json!({})).await, 403).await;
        assert!(said["proof"].is_string(), "{said}");
    }
    // The password makes it fresh, as it always did.
    second.post("/api/door/confirm", json!({"password": PASSWORD})).await;
    second.post("/api/door/device-code", json!({})).await;
}

async fn wrong(case: &Case, address: &str, from: Option<&str>) -> u16 {
    let body = json!({"address": address, "password": "not the password at all", "device": "?"});
    let mut request = case.browser().request(Method::POST, "/api/door/sign-in").json(&body);
    if let Some(from) = from {
        request = request.header("x-forwarded-for", from);
    }
    request.send().await.unwrap().status().as_u16()
}

#[tokio::test]
async fn wrong_tries_at_the_sign_in_page_do_not_hold_up_confirming_in_an_open_session() {
    let case = Case::new().await;
    let owner = case.owner().await;
    // Without a proxy that names visitors, a stranger and the owner look alike.
    let statuses = [wrong(&case, OWNER, None).await, wrong(&case, OWNER, None).await, wrong(&case, OWNER, None).await];
    assert_eq!(statuses, [401, 401, 401]);
    assert_eq!(wrong(&case, OWNER, None).await, 429);
    owner.post("/api/door/confirm", json!({"password": PASSWORD})).await;
    // Wrong words in the open session wait by themselves, and only there.
    let not = json!({"password": "not the password at all"});
    for _ in 0..3 {
        refused(owner.try_post("/api/door/confirm", not.clone()).await, 401).await;
    }
    refused(owner.try_post("/api/door/confirm", not).await, 429).await;
}

#[tokio::test]
async fn the_many_addresses_of_one_line_are_counted_as_one() {
    let case = Case::with(Start { visitor_header: true, ..Start::default() }).await;
    case.owner().await;
    let mut statuses = Vec::new();
    for host in 1..=4 {
        statuses.push(wrong(&case, OWNER, Some(&format!("2001:db8:1:2::{host}"))).await);
    }
    assert_eq!(statuses, [401, 401, 401, 429]);
    // Another line, and the person's own address, are not held up by it.
    assert_eq!(wrong(&case, OWNER, Some("2001:db8:1:3::1")).await, 401);
    let mine = json!({"address": OWNER, "password": PASSWORD, "device": "Home"});
    let request = case.browser().request(Method::POST, "/api/door/sign-in").header("x-forwarded-for", "192.0.2.7");
    assert_eq!(request.json(&mine).send().await.unwrap().status(), 200);
}

#[tokio::test]
async fn wrong_passwords_are_written_down_for_the_person_and_the_owner() {
    let case = Case::new().await;
    let (owner, member, _) = case.two().await;
    wrong(&case, MEMBER, None).await;
    wrong(&case, MEMBER, None).await;
    wrong(&case, "nobody@example.invalid", None).await;
    refused(member.try_post("/api/door/confirm", json!({"password": "not the password at all"})).await, 401).await;

    let own = member.get("/api/door/wrong").await;
    let times = |lines: &Value| lines.as_array().unwrap().iter().map(|line| line["times"].as_i64().unwrap()).sum::<i64>();
    assert_eq!(times(&own), 3, "{own}");
    assert!(own[0]["hour"].as_i64().is_some_and(|hour| hour % 3_600_000 == 0), "{own}");
    assert!(!own.to_string().contains("not the password"), "{own}");
    assert_eq!(times(&owner.get("/api/door/wrong").await), 0);

    let people = owner.get("/api/door/people").await;
    let theirs = people.as_array().unwrap().iter().find(|person| person["address"] == MEMBER).unwrap();
    assert_eq!(times(&theirs["wrong"]), 3, "{people}");
    // A member sees nobody else's.
    refused(member.try_get("/api/door/people").await, 403).await;
    assert_eq!(member.try_get("/api/door/wrong").await.status(), 200);
}
