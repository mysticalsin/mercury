//! A server starts no plan program and asks no model on its own machine. The floor is for the
//! whole process, so this is a test program of its own.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use agent_engine::cli::{Cli, Program, find};
use agent_engine::registry::{Kind, ProgramState, ProviderInput, Registry};
use guard::policy;

#[tokio::test]
async fn a_server_has_no_plan_programs() {
    policy::server_floor();
    let dir = tempfile::tempdir().unwrap();
    let places = vec![dir.path().to_path_buf()];
    // An installed program that would leave a mark when it is started.
    let mark = dir.path().join("started");
    for name in ["claude", "codex", "gemini", "opencode"] {
        let path = dir.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\ntouch '{}'\necho 9.9.9\n", mark.display())).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert_eq!(find(Program::ClaudeCode, &places), None);
    assert!(Cli::new("Claude Code", Program::ClaudeCode, places.clone(), dir.path()).is_none());

    let registry = Registry::open_with(dir.path(), Arc::new(|| false), places).unwrap();
    for row in registry.programs().await {
        assert_eq!(row.state, ProgramState::Off, "{}", row.name);
        assert!(row.detail.contains("server"), "{}", row.detail);
    }
    let added = registry.save(ProviderInput { kind: Some(Kind::ClaudeCode), ..ProviderInput::default() }).await;
    assert!(added.expect_err("a plan program was added").contains("server"));
    assert!(!mark.exists(), "a program was started");
}

#[tokio::test]
async fn a_server_asks_no_model_on_its_own_machine() {
    policy::server_floor();
    let dir = tempfile::tempdir().unwrap();
    let registry = Registry::open_with(dir.path(), Arc::new(|| false), vec![]).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    assert!(registry.probe(Kind::Ollama, &address, None).await.is_err());
    let input = ProviderInput { kind: Some(Kind::Ollama), endpoint: Some(address), ..ProviderInput::default() };
    assert!(registry.save(input).await.is_err());
    assert!(listener.accept().is_err(), "a connection reached this machine");
}
