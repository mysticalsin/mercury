//! How much one request may make a server read and keep in memory.

use std::time::Duration;

use reqwest::Method;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::case::{Browser, Case, Start, refused};

async fn raw(person: &Browser, path: &str, body: String) -> reqwest::Response {
    let request = person.request(Method::POST, path).header("content-type", "application/json");
    request.body(body).send().await.unwrap()
}

#[tokio::test]
async fn a_body_of_very_many_values_is_refused_before_it_is_parsed() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (_, member, studio) = case.two().await;
    let many = format!("{{\"title\":\"x\",\"more\":[{}0]}}", "0,".repeat(950_000));
    for action in ["todo.create", "no.such.action"] {
        let answer = refused(raw(&member, &format!("/api/w/{studio}/action/{action}"), many.clone()).await, 413).await;
        assert!(answer["detail"].as_str().unwrap().contains("too many values"), "{answer}");
    }
    // Commas and brackets inside a text are not values.
    let written = json!({"title": "[{,".repeat(60_000), "text": "x", "scope": "private"});
    member.act(&studio, "brain.add", json!({"title": "[{,", "text": "[{,".repeat(2_000), "scope": "private"})).await;
    assert_ne!(member.try_post(&format!("/api/w/{studio}/action/brain.add"), written).await.status(), 413);
}

#[tokio::test]
async fn only_the_addresses_a_file_is_sent_to_take_a_large_body() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (_, member, studio) = case.two().await;
    let large = format!("{{\"title\":\"{}\"}}", "x".repeat(3_000_000));
    // An action whose name is the word the upload addresses end in.
    let response = raw(&member, &format!("/api/w/{studio}/action/upload"), large).await;
    assert_eq!(response.status(), 413);
}

#[tokio::test]
async fn a_stranger_to_a_workspace_is_refused_before_their_file_is_read() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (owner, member, _) = case.two().await;
    let made = owner.post("/api/workspaces", json!({"name": "Owners only"})).await;
    let theirs = made["id"].as_str().unwrap();
    let mut line = TcpStream::connect(case.base.strip_prefix("http://").unwrap()).await.unwrap();
    // It says fifty megabytes are coming and then sends a few bytes and waits.
    let head = format!(
        "POST /api/w/{theirs}/sent/upload HTTP/1.1\r\nhost: {}\r\norigin: {}\r\ncookie: {}\r\nx-mercury: local\r\n\
         content-type: application/json\r\ncontent-length: 50000000\r\n\r\n{{\"from\":",
        member.host, member.origin, member.cookie.as_deref().unwrap(),
    );
    line.write_all(head.as_bytes()).await.unwrap();
    let mut answer = [0; 12];
    let read = tokio::time::timeout(Duration::from_secs(5), line.read_exact(&mut answer)).await;
    read.expect("an answer before the file arrived").unwrap();
    let answer = String::from_utf8_lossy(&answer);
    assert!(["HTTP/1.1 403", "HTTP/1.1 404"].contains(&answer.as_ref()), "{answer}");
}
