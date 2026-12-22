//! An assistant such as Claude Desktop starts this program the way its settings file says.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use mcp_server::connect::install_client_config;
use serde_json::{Value, json};

const APP: &str = env!("CARGO_BIN_EXE_mercury-desktop");

/// Any attempt to open a window fails here.
fn start(program: &str) -> Command {
    let mut command = Command::new(program);
    command.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

#[test]
fn an_assistant_that_starts_the_app_gets_answers_and_no_window() {
    let folder = tempfile::tempdir().unwrap();
    let (vault, settings) = (folder.path().join("Mercury"), folder.path().join("claude_desktop_config.json"));
    install_client_config("claude-desktop", APP, vault.to_str().unwrap(), Some(&settings)).unwrap();
    let settings: Value = serde_json::from_slice(&std::fs::read(settings).unwrap()).unwrap();
    let entry = settings["mcpServers"].as_object().unwrap().values().next().unwrap();
    let args = entry["args"].as_array().unwrap().iter().map(|arg| arg.as_str().unwrap());
    let variables = entry["env"].as_object().unwrap().iter().map(|(name, value)| (name, value.as_str().unwrap()));
    let mut app = start(entry["command"].as_str().unwrap()).args(args).envs(variables).spawn().unwrap();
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
    let ended = start(APP).arg("mcp").output().unwrap();
    assert!(!ended.status.success() && ended.stdout.is_empty());
    assert!(String::from_utf8_lossy(&ended.stderr).contains("--vault"));
}
