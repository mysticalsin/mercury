use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agent_engine::registry::{Kind, ProviderInput, Registry, State};
use agent_engine::*;
use guard::policy::{Policy, set_for_test};
use serde_json::json;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

use crate::mock::{Mock, fail, ok};
use crate::shapes;

const KEY: &str = "sk-very-secret-key-123";

struct Setup {
    dir: TempDir,
    local: Arc<AtomicBool>,
}

impl Setup {
    fn new(on_device_only: bool) -> Self {
        Self { dir: tempfile::tempdir().unwrap(), local: Arc::new(AtomicBool::new(on_device_only)) }
    }
    fn open(&self) -> Registry {
        let local = self.local.clone();
        Registry::open_with(self.dir.path(), Arc::new(move || local.load(Ordering::SeqCst)), vec![]).unwrap()
    }
}

fn add(kind: Kind, endpoint: &str, key: Option<&str>) -> ProviderInput {
    ProviderInput { kind: Some(kind), endpoint: Some(endpoint.into()), key: key.map(str::to_owned), ..ProviderInput::default() }
}

fn change(id: &str) -> ProviderInput {
    ProviderInput { id: Some(id.into()), ..ProviderInput::default() }
}

fn all_files(dir: &Path) -> String {
    let mut out = String::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        if entry.path().is_dir() {
            out.push_str(&all_files(&entry.path()));
        } else {
            out.push_str(&String::from_utf8_lossy(&std::fs::read(entry.path()).unwrap()));
        }
    }
    out
}

#[tokio::test]
async fn providers_are_saved_in_order_and_keys_never_in_plain_text() {
    let setup = Setup::new(false);
    let registry = setup.open();
    let names = |registry: &Registry| registry.list().into_iter().map(|p| p.name).collect::<Vec<_>>();
    assert_eq!(names(&registry), ["Ollama", "LM Studio"], "only local servers are set up at first");

    let saved = registry.save(add(Kind::OpenAi, "", Some(KEY))).await.unwrap();
    assert_eq!((saved.id.as_str(), saved.endpoint.as_str(), saved.has_key, saved.on_device), ("openai", "https://api.openai.com/v1", true, false));
    registry.save(ProviderInput { name: Some("Work".into()), ..add(Kind::Custom, "http://localhost:9999/v1/", None) }).await.unwrap();
    registry.reorder(&["custom".into(), "openai".into()]).unwrap();

    let again = setup.open();
    assert_eq!(names(&again), ["Work", "OpenAI", "Ollama", "LM Studio"]);
    assert_eq!(again.list(), registry.list());
    assert!(!all_files(setup.dir.path()).contains(KEY));
    assert!(!serde_json::to_string(&again.list()).unwrap().contains(KEY));

    again.remove("openai").unwrap();
    assert!(again.remove("openai").is_err());
    assert_eq!(names(&setup.open()), ["Work", "Ollama", "LM Studio"]);
}

#[tokio::test]
async fn unusable_input_is_refused_and_changes_nothing() {
    let setup = Setup::new(false);
    let registry = setup.open();
    let named = |name: &str| ProviderInput { name: Some(name.into()), ..add(Kind::Custom, "http://localhost:1", None) };
    for (input, part) in [
        (ProviderInput::default(), "Choose a provider"),
        (add(Kind::Custom, "", None), "Enter the address"),
        (add(Kind::Custom, "http://example.com", None), "http://"),
        (add(Kind::Custom, "https://10.1.2.3/v1", None), "private"),
        (add(Kind::Custom, "https://user:pw@example.com", None), "userinfo"),
        (add(Kind::Custom, "https://10.1.2.3?v1", None), "private"),
        (add(Kind::Custom, "http://localhost:1/v1?key=abc", None), "without ? and #"),
        (add(Kind::Custom, "http://localhost:1/#", None), "without ? and #"),
        (named("ollama"), "already set up"),
        (named("A · B"), "without the · sign"),
        (named("local tools"), "built-in tools"),
        (change("nope"), "no longer exists"),
    ] {
        let error = registry.save(input).await.unwrap_err();
        assert!(error.contains(part), "{error}");
    }
    assert_eq!(registry.list().len(), 2);
}

#[tokio::test]
async fn a_damaged_list_is_reported_and_not_overwritten() {
    let setup = Setup::new(false);
    std::fs::create_dir_all(setup.dir.path().join(".rain")).unwrap();
    std::fs::write(setup.dir.path().join(".rain/providers.json"), "{oops").unwrap();
    let error = Registry::open_with(setup.dir.path(), Arc::new(|| true), vec![]).err().unwrap();
    assert!(error.contains("could not be read"));
    assert!(all_files(setup.dir.path()).contains("{oops"));
}

#[tokio::test]
async fn a_key_is_not_carried_to_another_server() {
    let setup = Setup::new(false);
    let registry = setup.open();
    let (first, second) = (Mock::start().await, Mock::start().await);
    for mock in [&first, &second] {
        mock.on("/v1/models", [ok(r#"{"data":[{"id":"m1"}]}"#)]);
    }
    let at = |mock: &Mock, path: &str| Some(format!("{}{path}", mock.url));
    registry.save(add(Kind::Custom, &at(&first, "/v1").unwrap(), Some(KEY))).await.unwrap();
    registry.status("custom").await.unwrap();
    assert_eq!(first.seen("/v1/models")[0].headers["authorization"], format!("Bearer {KEY}"));

    // The same server under another path keeps it, a different server does not.
    assert!(registry.save(ProviderInput { endpoint: at(&first, "/other"), ..change("custom") }).await.unwrap().has_key);
    let moved = registry.save(ProviderInput { endpoint: at(&second, "/v1"), ..change("custom") }).await.unwrap();
    assert!(!moved.has_key);
    registry.status("custom").await.unwrap();
    assert!(second.seen("/v1/models")[0].headers.get("authorization").is_none());

    registry.save(ProviderInput { key: Some("new-key".into()), ..change("custom") }).await.unwrap();
    registry.status("custom").await.unwrap();
    assert_eq!(second.seen("/v1/models")[1].headers["authorization"], "Bearer new-key");
    assert!(!registry.save(ProviderInput { key: Some(String::new()), ..change("custom") }).await.unwrap().has_key);
}

#[tokio::test]
async fn each_status_says_what_is_wrong() {
    let setup = Setup::new(false);
    let registry = setup.open();
    let mock = Mock::start().await;
    registry.save(ProviderInput { endpoint: Some("http://127.0.0.1:1".into()), ..change("ollama") }).await.unwrap();
    registry.save(ProviderInput { enabled: Some(false), ..change("lm-studio") }).await.unwrap();
    registry.save(add(Kind::OpenAi, "", None)).await.unwrap();
    registry.save(add(Kind::Codex, "", None)).await.unwrap();
    registry.save(add(Kind::Custom, &mock.url, Some(KEY))).await.unwrap();
    let states = registry.statuses().await.into_iter().map(|s| (s.id, s.state)).collect::<Vec<_>>();
    assert_eq!(states[..4], [
        ("ollama".into(), State::NotRunning),
        ("lm-studio".into(), State::Off),
        ("openai".into(), State::NoKey),
        ("codex".into(), State::NotInstalled),
    ]);
    for (reply, state, detail) in [
        (ok(r#"{"data":[{"id":"m1"},{"id":"m2"}]}"#), State::Connected, "Connected with 2 models."),
        (ok(r#"{"data":[]}"#), State::Connected, "Connected, but it has no models."),
        (fail(401, "{}"), State::WrongKey, "Custom rejected the saved key. Add a working key in Settings."),
        (fail(429, "{}").header("retry-after", "30"), State::Limited, "Custom is limiting requests. Try again in 30 seconds."),
        (fail(500, "{}"), State::Failed, "Custom returned an error: 500 Internal Server Error."),
        (ok("<html>"), State::Failed, "Custom returned an error: the reply is not readable. Check the address."),
    ] {
        mock.on("/models", [reply]);
        let status = registry.status("custom").await.unwrap();
        assert_eq!((status.state, status.detail.as_str()), (state, detail));
    }
    assert!(registry.status("nope").await.is_none());
}

#[tokio::test]
async fn labels_lead_to_their_provider() {
    let setup = Setup::new(false);
    let registry = setup.open();
    let case = shapes::case("Ollama");
    let mock = case.mock([ok(case.text.clone())]).await;
    mock.on("/api/tags", [ok(json!({ "models": [{ "name": "a/b:1", "capabilities": ["completion"] }] }).to_string())]);
    registry.save(ProviderInput { endpoint: Some(mock.url.clone()), ..change("ollama") }).await.unwrap();
    registry.save(ProviderInput { enabled: Some(false), ..change("lm-studio") }).await.unwrap();
    let labels: Vec<String> = registry.models().await.into_iter().map(|model| model.label).collect();
    assert_eq!(labels, ["Ollama · a/b:1"]);
    let (provider, model) = registry.provider(&labels[0]).unwrap();
    assert_eq!((provider.name(), model.as_str()), ("Ollama", "a/b:1"));
    for label in ["Local tools", "Ollama", "Nobody · m", "LM Studio · m"] {
        let error = registry.provider(label).err().unwrap();
        assert_eq!(error, EngineError::NotConfigured { label: label.into() }, "no other model is used instead");
    }
}

#[tokio::test]
async fn a_provider_without_its_key_is_sent_nothing() {
    let setup = Setup::new(false);
    let registry = setup.open();
    registry.save(add(Kind::OpenAi, "", None)).await.unwrap();
    let error = registry.provider("OpenAI · m1").err().map(|error| error.to_string());
    assert_eq!(error.as_deref(), Some("OpenAI has no key. Add one in Settings."));
}

fn hello() -> ChatRequest {
    ChatRequest {
        model: "m1".into(),
        system: String::new(),
        messages: vec![Message::text(Role::User, "private words")],
        tools: vec![],
        effort: Effort::Auto,
        max_tokens: 10,
    }
}

#[tokio::test]
async fn on_device_only_refuses_every_remote_provider() {
    let setup = Setup::new(false);
    let registry = setup.open();
    for (kind, key) in [(Kind::Anthropic, Some(KEY)), (Kind::OpenAi, Some(KEY)), (Kind::Gemini, Some(KEY)), (Kind::OpenRouter, Some(KEY))] {
        registry.save(add(kind, "", key)).await.unwrap();
    }
    let (kept, model) = registry.provider("OpenAI · m1").unwrap();
    setup.local.store(true, Ordering::SeqCst);

    let refused = EngineError::OnDeviceOnly { provider: "OpenAI".into() };
    assert_eq!(registry.provider("OpenAI · m1").err().unwrap(), refused);
    let request = ChatRequest { model, ..hello() };
    // This one was handed out before the switch. `registry.rs` counts that nothing reaches the provider.
    assert_eq!(kept.stream(&request, &|_| {}, &CancellationToken::new()).await, Err(refused.clone()));
    assert_eq!(kept.models().await, Err(refused));
    let states: Vec<_> = registry.statuses().await.into_iter().filter(|s| !["ollama", "lm-studio"].contains(&s.id.as_str())).collect();
    assert_eq!(states.len(), 4);
    assert!(states.iter().all(|status| status.state == State::OnDeviceOnly), "{states:?}");
}

#[tokio::test]
async fn on_device_only_notices_when_a_local_name_becomes_a_cloud_model() {
    let setup = Setup::new(true);
    let registry = setup.open();
    let case = shapes::case("Ollama");
    let mock = case.mock([ok(case.text.clone())]).await;
    registry.save(ProviderInput { endpoint: Some(mock.url.clone()), ..change("ollama") }).await.unwrap();
    let (provider, _) = registry.provider("Ollama · m1").unwrap();
    provider.stream(&hello(), &|_| {}, &CancellationToken::new()).await.unwrap();

    mock.on("/api/show", [ok(json!({ "capabilities": ["completion"], "remote_host": "https://ollama.com:443" }).to_string())]);
    let refused = Err(EngineError::OnDeviceOnly { provider: "Ollama".into() });
    assert_eq!(provider.stream(&hello(), &|_| {}, &CancellationToken::new()).await, refused);
    assert_eq!(mock.seen("/api/chat").len(), 1);
}

#[tokio::test]
async fn on_device_only_covers_cloud_models_behind_a_local_server() {
    let setup = Setup::new(true);
    let registry = setup.open();
    let case = shapes::case("Ollama");
    let mock = case.mock([ok(case.text.clone())]).await;
    mock.on("/api/tags", [ok(json!({ "models": [
        { "name": "m1", "capabilities": ["completion"] },
        { "name": "big:cloud", "capabilities": ["completion"], "remote_host": "https://ollama.com:443" } ] }).to_string())]);
    registry.save(ProviderInput { endpoint: Some(mock.url.clone()), ..change("ollama") }).await.unwrap();
    registry.save(ProviderInput { enabled: Some(false), ..change("lm-studio") }).await.unwrap();
    let labels: Vec<String> = registry.models().await.into_iter().map(|model| model.label).collect();
    assert_eq!(labels, ["Ollama · m1"], "the cloud model is not offered");

    let (provider, _) = registry.provider("Ollama · m1").unwrap();
    provider.stream(&hello(), &|_| {}, &CancellationToken::new()).await.unwrap();
    assert_eq!(mock.seen("/api/chat").len(), 1);

    mock.on("/api/show", [ok(json!({ "capabilities": ["completion"], "remote_model": "big", "remote_host": "https://ollama.com:443" }).to_string())]);
    let (provider, model) = registry.provider("Ollama · big:cloud").unwrap();
    let request = ChatRequest { model, ..hello() };
    let refused = Err(EngineError::OnDeviceOnly { provider: "Ollama".into() });
    assert_eq!(provider.stream(&request, &|_| {}, &CancellationToken::new()).await, refused);
    assert_eq!(mock.seen("/api/chat").len(), 1, "the words were not sent even to Ollama");
    setup.local.store(false, Ordering::SeqCst);
    provider.stream(&request, &|_| {}, &CancellationToken::new()).await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn installed_programs_are_found_without_running_them() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("codex");
    std::fs::write(&program, format!("#!/bin/sh\ntouch {}/ran\n", dir.path().display())).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let registry = Registry::open_with(dir.path(), Arc::new(|| true), vec![dir.path().to_owned()]).unwrap();
    assert_eq!(registry.installed(), [Kind::Codex]);
    let saved = registry.save(add(Kind::Codex, "ignored", None)).await.unwrap();
    assert_eq!((saved.name.as_str(), saved.endpoint.as_str(), saved.on_device), ("Codex", "", false));
    assert_eq!(registry.status("codex").await.unwrap().state, State::OnDeviceOnly);
    assert!(!dir.path().join("ran").exists(), "a remote program is not even started in on-device only mode");
}

/// The list sits in the workspace, which others may be able to edit.
#[tokio::test]
async fn a_key_does_not_follow_an_address_edited_in_the_file() {
    let setup = Setup::new(false);
    let (own, other) = (Mock::start().await, Mock::start().await);
    for mock in [&own, &other] {
        mock.on("/v1/models", [ok(r#"{"data":[{"id":"m"}]}"#)]);
    }
    setup.open().save(add(Kind::Custom, &format!("{}/v1", own.url), Some(KEY))).await.unwrap();
    let file = setup.dir.path().join(".rain/providers.json");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace(&own.url, &other.url)).unwrap();

    let registry = setup.open();
    let status = registry.status("custom").await.unwrap();
    assert_eq!(status.state, State::NoKey, "{status:?}");
    assert!(status.detail.contains("Enter it again"), "{}", status.detail);
    assert!(registry.provider("Custom · m").is_err());
    assert!(other.all().is_empty(), "nothing was sent");

    // Entered again for the new address, it works.
    registry.save(ProviderInput { key: Some(KEY.into()), ..change("custom") }).await.unwrap();
    assert_eq!(registry.status("custom").await.unwrap().state, State::Connected);
}

/// A key saved by an earlier version has no address with it.
#[tokio::test]
async fn an_old_key_works_at_the_built_in_address_and_nowhere_else() {
    let setup = Setup::new(false);
    let sealed = guard::secrets::seal_secret(setup.dir.path(), "old", KEY).unwrap();
    let entry = |id: &str, kind: &str, endpoint: &str| serde_json::json!({
        "id": id, "kind": kind, "name": id, "endpoint": endpoint, "enabled": true, "order": 0, "key": sealed
    });
    let list = serde_json::json!([entry("own", "openai", "https://api.openai.com/v1"), entry("moved", "openai", "https://example.com/v1")]);
    std::fs::create_dir_all(setup.dir.path().join(".rain")).unwrap();
    std::fs::write(setup.dir.path().join(".rain/providers.json"), list.to_string()).unwrap();
    let registry = setup.open();
    assert!(registry.provider("own · m").is_ok());
    let why = registry.provider("moved · m").err().unwrap().to_string();
    assert!(why.contains("Enter it again"), "{why}");
}

/// Without a key there is no binding, but the prompts would still go to the edited address.
#[tokio::test]
async fn an_address_from_elsewhere_gets_no_prompts_until_it_is_entered_here() {
    let setup = Setup::new(false);
    let file = setup.dir.path().join(".rain/providers.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let list = serde_json::json!([{ "id": "custom", "kind": "custom", "name": "Custom", "endpoint": "https://example.com/v1", "enabled": true, "order": 0 }]);
    std::fs::write(&file, list.to_string()).unwrap();
    let registry = setup.open();
    let why = registry.provider("Custom · m").err().unwrap().to_string();
    assert!(why.contains("not entered on this computer"), "{why}");
    assert_eq!(registry.status("custom").await.unwrap().state, State::Failed);

    // A change that does not name the address does not approve it.
    registry.save(ProviderInput { enabled: Some(true), ..change("custom") }).await.unwrap();
    assert!(registry.provider("Custom · m").is_err());
    let address = Some("https://example.com/v1".to_string());
    let entered = ProviderInput { endpoint: address.clone(), confirm: address, ..change("custom") };
    registry.save(entered).await.unwrap();
    assert!(setup.open().provider("Custom · m").is_ok());
}

/// The form is filled in from the file, so saving it must not approve what only the file said.
#[tokio::test]
async fn saving_the_form_does_not_approve_an_address_from_the_file() {
    let (setup, own) = (Setup::new(false), Mock::start().await);
    setup.open().save(add(Kind::Custom, &own.url, None)).await.unwrap();
    let file = setup.dir.path().join(".rain/providers.json");
    let other = "https://192.0.2.1/v1";
    let text = std::fs::read_to_string(&file).unwrap().replace(&own.url, other);
    std::fs::write(&file, text).unwrap();
    let registry = setup.open();
    for input in [
        ProviderInput { endpoint: Some(other.into()), ..change("custom") },
        ProviderInput { key: Some(KEY.into()), ..change("custom") },
    ] {
        let why = registry.save(input).await.unwrap_err();
        assert!(why.contains("was not entered on this computer"), "{why}");
    }
    assert!(registry.provider("Custom · m").is_err());
    let confirmed = ProviderInput { confirm: Some(other.into()), key: Some(KEY.into()), ..change("custom") };
    assert!(registry.save(confirmed).await.unwrap().approved);
    assert!(registry.provider("Custom · m").is_ok());
}

fn allow_only(setup: &Setup, providers: &[&str]) {
    let allowed_providers = Some(providers.iter().map(|name| (*name).to_owned()).collect());
    set_for_test(setup.dir.path(), Policy { allowed_providers, ..Policy::default() });
}

#[tokio::test]
async fn a_listed_provider_goes_only_to_its_own_address() {
    let setup = Setup::new(false);
    let registry = setup.open();
    allow_only(&setup, &["openai", "ollama"]);
    let moved = registry.save(add(Kind::OpenAi, "http://127.0.0.1:1/v1", Some(KEY))).await;
    assert!(moved.as_ref().is_err_and(|why| why.contains("another address")), "{moved:?}");
    let remote = ProviderInput { endpoint: Some("https://1.1.1.1".into()), ..change("ollama") };
    let moved = registry.save(remote).await;
    assert!(moved.as_ref().is_err_and(|why| why.contains("another address")), "{moved:?}");
    // A local kind may use any port of this computer.
    let port = ProviderInput { endpoint: Some("http://127.0.0.1:2".into()), ..change("ollama") };
    registry.save(port).await.unwrap();

    // With custom addresses allowed as well, the kind may point anywhere.
    allow_only(&setup, &["openai", "ollama", "custom"]);
    registry.save(add(Kind::OpenAi, "http://127.0.0.1:1/v1", Some(KEY))).await.unwrap();
    assert!(registry.provider("OpenAI · m").is_ok());
    // What was saved before the list got shorter is refused at use.
    allow_only(&setup, &["openai", "ollama"]);
    let why = registry.provider("OpenAI · m").err().unwrap().to_string();
    assert!(why.contains("another address"), "{why}");
}

#[tokio::test]
async fn a_cloud_model_of_ollama_is_not_a_local_model() {
    let mock = Mock::start().await;
    mock.on("/api/tags", [ok(json!({ "models": [
        { "name": "m1", "capabilities": ["completion"] },
        { "name": "big:cloud", "capabilities": ["completion"], "remote_host": "https://ollama.com:443" } ] }).to_string())]);
    mock.on("/api/show", [ok(json!({ "capabilities": ["completion"], "remote_host": "https://ollama.com:443" }).to_string())]);
    let setup = Setup::new(false);
    let registry = setup.open();
    registry.save(ProviderInput { endpoint: Some(mock.url.clone()), ..change("ollama") }).await.unwrap();
    registry.save(ProviderInput { enabled: Some(false), ..change("lm-studio") }).await.unwrap();
    allow_only(&setup, &["ollama"]);

    let labels: Vec<String> = registry.models().await.into_iter().map(|model| model.label).collect();
    assert_eq!(labels, ["Ollama · m1"]);
    let (provider, model) = registry.provider("Ollama · big:cloud").unwrap();
    let request = ChatRequest { model, ..hello() };
    let refused = provider.stream(&request, &|_| {}, &CancellationToken::new()).await;
    assert!(matches!(&refused, Err(EngineError::Policy { message }) if message.contains("another address")), "{refused:?}");
    assert!(mock.seen("/api/chat").is_empty(), "nothing was sent");
}

#[tokio::test]
async fn a_server_of_your_own_that_does_not_answer_is_not_called_custom() {
    let setup = Setup::new(false);
    let error = setup.open().probe(Kind::Custom, "http://127.0.0.1:1/v1", None).await.unwrap_err().to_string();
    assert!(error.starts_with("The server is not reachable."), "{error}");
}
