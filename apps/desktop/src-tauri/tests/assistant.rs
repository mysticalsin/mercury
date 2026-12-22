//! Settings connects an assistant such as Claude Desktop by naming this program and `mcp --vault FOLDER`.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn mercury() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mercury-desktop"));
    command.arg("mcp").env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

#[test]
fn an_assistant_that_starts_the_app_gets_answers_and_no_window() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = mercury().arg("--vault").arg(folder.path().join("Mercury")).spawn().unwrap();
    let (mut ask, mut answers) = (app.stdin.take().unwrap(), BufReader::new(app.stdout.take().unwrap()));
    let hello = json!({ "jsonrpc": "2.0", "id": 7, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } } });
    writeln!(ask, "{hello}").unwrap();
    let mut answer = String::new();
    answers.read_line(&mut answer).unwrap();
    let answer: Value = serde_json::from_str(&answer).unwrap_or_else(|_| panic!("{answer:?}"));
    assert_eq!((&answer["id"], answer["result"]["serverInfo"].is_object()), (&json!(7), true), "{answer}");
    drop(ask);
    assert!(app.wait().unwrap().success(), "it ends with the assistant");
}

#[test]
fn an_assistant_without_a_folder_is_told_why() {
    let ended = mercury().output().unwrap();
    assert!(!ended.status.success() && ended.stdout.is_empty());
    assert!(String::from_utf8_lossy(&ended.stderr).contains("--vault"));
}
