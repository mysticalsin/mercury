//! Subscription programs and keys as the settings page sees them.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agent_engine::registry::{Kind, ProgramState, ProviderInput, Registry, State};
use agent_engine::*;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::mock::{Mock, fail, ok};

const KEY: &str = "sk-very-secret-key-9f3c";

/// A stand-in program. It notes every start, so a test can say that there was none.
fn program(dir: &std::path::Path, name: &str, body: &str) {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\necho \"$@\" >> {}/starts\n{body}\n", dir.display())).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn claude(dir: &std::path::Path, signed_in: bool, models: &str, run: &str) {
    let control = json!({ "type": "control_response", "response": { "response": { "models": serde_json::from_str::<serde_json::Value>(models).unwrap() } } });
    let body = format!(
        "case \"$*\" in\n--version) echo '2.1.0 (Claude Code)';;\n'auth status') echo '{{\"loggedIn\":{signed_in}}}';;\n\
         *--include-partial-messages*) cat > /dev/null\ncat <<'END'\n{run}\nEND\n;;\n*) cat > /dev/null\ncat <<'END'\n{control}\nEND\n;;\nesac"
    );
    program(dir, "claude", &body);
}

fn registry(dir: &std::path::Path, local: Arc<AtomicBool>) -> Registry {
    let places = vec![dir.to_owned(), "/usr/bin".into(), "/bin".into()];
    Registry::open_with(dir, Arc::new(move || local.load(Ordering::SeqCst)), places).unwrap()
}

fn kind(kind: Kind) -> ProviderInput {
    ProviderInput { kind: Some(kind), ..ProviderInput::default() }
}

async fn row(registry: &Registry, wanted: Kind) -> agent_engine::registry::ProgramRow {
    registry.programs().await.into_iter().find(|row| row.kind == wanted).unwrap()
}

#[tokio::test]
async fn each_program_row_says_what_it_is_and_whether_it_can_be_used() {
    let dir = tempfile::tempdir().unwrap();
    let local = Arc::new(AtomicBool::new(false));
    let registry = registry(dir.path(), local.clone());
    assert_eq!(row(&registry, Kind::ClaudeCode).await.state, ProgramState::NotInstalled);

    claude(dir.path(), false, r#"[{"value":"m1"}]"#, "");
    let found = row(&registry, Kind::ClaudeCode).await;
    assert_eq!((found.state, found.sign_in, found.added), (ProgramState::SignedOut, "claude auth login", None));
    assert_eq!(found.version.as_deref(), Some("2.1.0 (Claude Code)"));
    assert!(found.path.unwrap().ends_with("/claude"));

    claude(dir.path(), true, "[]", "");
    assert_eq!(row(&registry, Kind::ClaudeCode).await.state, ProgramState::NeedsUpdate);
    claude(dir.path(), true, r#"[{"value":"m1"}]"#, "");
    assert_eq!(row(&registry, Kind::ClaudeCode).await.state, ProgramState::Ready);
    let saved = registry.save(kind(Kind::ClaudeCode)).await.unwrap();
    assert_eq!(row(&registry, Kind::ClaudeCode).await.added, Some(saved.id.clone()));

    // Off means that nothing of it is started.
    std::fs::remove_file(dir.path().join("starts")).unwrap();
    local.store(true, Ordering::SeqCst);
    let off = row(&registry, Kind::ClaudeCode).await;
    assert_eq!(off.state, ProgramState::Off);
    assert!(off.detail.starts_with("On-device only is on."), "{}", off.detail);
    assert!(!dir.path().join("starts").exists());

    // Stop using forgets the program and runs nothing, so nobody is signed out.
    registry.remove(&saved.id).unwrap();
    assert!(!dir.path().join("starts").exists());
}

#[tokio::test]
async fn what_a_program_says_about_its_plan_is_kept_until_it_returns() {
    let dir = tempfile::tempdir().unwrap();
    let local = Arc::new(AtomicBool::new(false));
    let events = [
        json!({ "type": "rate_limit_event", "rate_limit_info": { "status": "allowed", "rateLimitType": "seven_day", "utilization": 0.25 } }),
        json!({ "type": "rate_limit_event", "rate_limit_info": { "status": "rejected", "rateLimitType": "five_hour", "resetsAt": 4_000_000_000u64 } }),
    ];
    claude(dir.path(), true, r#"[{"value":"m1"}]"#, &events.map(|event| event.to_string()).join("\n"));
    let registry = registry(dir.path(), local.clone());
    registry.save(kind(Kind::ClaudeCode)).await.unwrap();
    let (provider, model) = registry.provider("Claude Code · m1").unwrap();
    let request = ChatRequest {
        model,
        system: String::new(),
        messages: vec![Message::text(Role::User, "Hello")],
        tools: vec![],
        effort: Effort::Auto,
        max_tokens: 100,
    };
    let error = provider.stream(&request, &|_| {}, &CancellationToken::new()).await.unwrap_err();
    assert!(matches!(&error, EngineError::UsedUp { window, resets_at: Some(4_000_000_000), .. } if window == "five_hour"), "{error:?}");

    let again = self::registry(dir.path(), local);
    let mut kept = again.list().into_iter().find(|view| view.kind == Kind::ClaudeCode).unwrap().health;
    assert!(kept.windows.iter().all(|window| window.seen > 0), "each says when it was reported");
    kept.windows.iter_mut().for_each(|window| window.seen = 0);
    assert_eq!(
        kept.windows,
        [
            Window { name: "seven_day".into(), used: Some(0.25), resets_at: None, out: false, seen: 0 },
            Window { name: "five_hour".into(), used: None, resets_at: Some(4_000_000_000), out: true, seen: 0 },
        ]
    );
}

#[tokio::test]
async fn a_limit_without_a_return_time_is_not_shown_for_long() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path(), Arc::new(AtomicBool::new(false)));
    registry.save(kind(Kind::ClaudeCode)).await.unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let window = |name: &str, seen: u64, resets_at: Option<u64>| {
        json!({ "name": name, "used": null, "resets_at": resets_at, "out": true, "seen": seen })
    };
    let windows = [window("old", now - 7200, None), window("new", now - 60, None), window("timed", now - 7200, Some(now + 60))];
    std::fs::create_dir_all(dir.path().join(".rain")).unwrap();
    let file = json!({ "claude-code": { "windows": windows } });
    std::fs::write(dir.path().join(".rain/model-health.json"), file.to_string()).unwrap();

    let again = self::registry(dir.path(), Arc::new(AtomicBool::new(false)));
    let kept = again.list().into_iter().find(|view| view.kind == Kind::ClaudeCode).unwrap().health;
    let names: Vec<_> = kept.windows.iter().map(|window| window.name.as_str()).collect();
    assert_eq!(names, ["new", "timed"]);
}

#[tokio::test]
async fn a_refused_key_is_marked_until_another_one_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path(), Arc::new(AtomicBool::new(false)));
    let mock = Mock::start().await;
    mock.on("/v1/models", [fail(401, "{}")]);
    let at = format!("{}/v1", mock.url);
    let input = ProviderInput { endpoint: Some(at.clone()), key: Some(KEY.into()), ..kind(Kind::Custom) };
    let saved = registry.save(input).await.unwrap();
    assert_eq!((saved.tail.as_deref(), saved.health.refused), (Some("9f3c"), false));
    assert!(matches!(registry.test("custom").await, Err(EngineError::Auth { .. })));
    assert!(registry.list().iter().any(|view| view.id == "custom" && view.health.refused));

    let replaced = ProviderInput { id: Some("custom".into()), key: Some("another-long-key-1a2b".into()), ..ProviderInput::default() };
    let replaced = registry.save(replaced).await.unwrap();
    assert_eq!((replaced.tail.as_deref(), replaced.health.refused), (Some("1a2b"), false));
    let short = ProviderInput { id: Some("custom".into()), key: Some("short".into()), ..ProviderInput::default() };
    assert_eq!(registry.save(short).await.unwrap().tail, None, "most of a short secret is never shown");

    // A key is checked before it is saved, and nothing is kept from the check.
    mock.on("/v1/models", [ok(r#"{"data":[{"id":"m"}]}"#)]);
    registry.probe(Kind::Custom, &at, Some("probe-key".into())).await.unwrap();
    assert_eq!(mock.seen("/v1/models").last().unwrap().headers["authorization"], "Bearer probe-key");
    assert_eq!(registry.status("custom").await.unwrap().state, State::Connected);
}

#[test]
fn a_key_that_names_its_maker_is_known_by_it() {
    for (key, owner) in [
        ("sk-ant-api03-x", Some(Kind::Anthropic)),
        ("sk-or-v1-x", Some(Kind::OpenRouter)),
        ("sk-proj-x", Some(Kind::OpenAi)),
        ("AIzaSyX", Some(Kind::Gemini)),
        ("xai-x", Some(Kind::Xai)),
        ("gsk_x", Some(Kind::Groq)),
        // Several makers use these, so nothing is said.
        ("sk-abc", None),
        ("abc", None),
    ] {
        assert_eq!(Kind::of_key(key), owner, "{key}");
    }
}
