//! `local-brain server`, run as whoever runs a server would run it.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use serde_json::Value;

/// A server with no models to look for, and what it printed first.
fn start(data: &Path, more: &[&str]) -> (Child, Value) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_local-brain"))
        .args(["server", "--with-parent", "--port", "0", "--data"])
        .arg(data)
        .args(more)
        .env("HOME", data)
        .env("MERCURY_OLLAMA_MODELS", "")
        .env_remove("MERCURY_PUBLIC_URL")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let said = serde_json::from_str(&line).unwrap_or_else(|_| panic!("{line:?}"));
    (child, said)
}

fn refusal(data: &Path, more: &[&str]) -> String {
    let (mut child, said) = start(data, more);
    assert_eq!(child.wait().unwrap().code(), Some(2), "{said}");
    said["refused"].as_str().unwrap().to_string()
}

#[test]
fn an_address_that_hands_out_the_keys_of_the_machine_cannot_be_named() {
    let data = tempfile::tempdir().unwrap();
    let why = refusal(data.path(), &["--public-url", "http://localhost:0", "--inside", "http://169.254.169.254"]);
    assert!(why.contains("keys of this machine"), "{why}");
}

#[test]
fn it_prints_one_line_and_ends_with_its_parent() {
    let dir = tempfile::tempdir().unwrap();
    let address = ["--public-url", "http://localhost:47300"];
    assert!(refusal(&dir.path().join("missing"), &address).contains("does not exist"));
    assert!(refusal(dir.path(), &[]).contains("--public-url"));
    assert!(refusal(dir.path(), &["--public-url", "http://mercury.example.com"]).contains("https://"));

    let (mut first, said) = start(dir.path(), &address);
    assert_eq!(said["address"], "http://localhost:47300");
    assert!(said["link"].as_str().unwrap().starts_with("http://localhost:47300/join#"), "{said}");
    assert!(refusal(dir.path(), &address).contains("already using this data folder"));
    drop(first.stdin.take());
    assert!(first.wait().unwrap().success());

    // The address was remembered.
    let (mut again, said) = start(dir.path(), &[]);
    assert_eq!(said["address"], "http://localhost:47300");
    drop(again.stdin.take());
    assert!(again.wait().unwrap().success());
}

#[test]
fn the_help_names_the_header_a_proxy_must_set() {
    let output = Command::new(env!("CARGO_BIN_EXE_local-brain")).args(["server", "--help"]).output().unwrap();
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(help.contains("--visitor-header") && help.contains("MERCURY_VISITOR_HEADER"), "{help}");
}

#[test]
fn serve_listens_for_this_computer_alone() {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_local-brain"))
        .args(["serve", "--host", "0.0.0.0", "--port", "0", "--vault"])
        .arg(dir.path().join("notes"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("only listens on this computer"));
}
