//! Setting up what agents think with: programs the person already pays for, and their own keys.
//! Mercury never signs anyone in or out, and never reads a program's sign-in.

use std::sync::Arc;

use agent_engine::registry::{Kind, ProviderView};
use agent_engine::{EngineError, ProviderInput, Registry};
use axum::Router;
use axum::extract::State;
use axum::routing::{get, post};
use axum::Json;
use crew_core::actions::{self, Act};
use crew_core::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Body, CrewState, Refusal, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/models/limits", get(limits))
        .route("/api/model-setup", get(setup))
        .route("/api/model-setup/programs", get(programs))
        .route("/api/model-setup/program", post(use_program))
        .route("/api/model-setup/key", post(save_key))
        .route("/api/model-setup/test", post(test))
        .route("/api/model-setup/remove", post(remove))
}

async fn registry(state: &CrewState) -> std::result::Result<Arc<Registry>, Refusal> {
    state.read(|_, _| Ok(())).await?;
    let providers = state.providers.get().cloned();
    let registry = state.run(move |_| {
        let providers = providers.ok_or_else(|| Error::new(503, "Mercury is still starting. Try again."))?;
        providers.registry().map_err(|why| Error::new(422, why))
    });
    registry.await
}

/// The row in the record, written before anything happens.
async fn record(state: &CrewState, kind: &'static str, destination: String, outcome: String) -> std::result::Result<(), Refusal> {
    let write = move |db: &_, s: &super::Inner| {
        let act = Act { kind, destination: &destination, outcome: &outcome, decision: "by you", ..Act::default() };
        actions::append(db, &s.actor, &act)
    };
    state.write(write).await
}

fn refused(message: impl Into<String>) -> Refusal {
    Refusal(Error::new(422, message))
}

/// Asks the person where On-device only calls for it, naming the address.
fn allowed(registry: &Registry, address: &str) -> std::result::Result<(), Refusal> {
    let checked = ::guard::policy::outbound(Some(registry.root()), address, true);
    checked.map_err(|why| Refusal(Error::new(403, why.message)))
}

fn program_kind(kind: Kind) -> Result<()> {
    crew_core::valid(kind.program().is_some(), "Choose one of the programs.")
}

async fn limits(State(state): State<CrewState>) -> Reply {
    state.read(|_, _| Ok(())).await?;
    let config = &state.store.config;
    if let Some(providers) = state.providers.get() {
        providers.refresh_limits(config);
    }
    Ok(Json(json!({ "offers": &*config.offers.read().expect("offers") })))
}

/// The saved keys. Nothing is asked of any provider.
async fn setup(State(state): State<CrewState>) -> Reply {
    let registry = registry(&state).await?;
    let saved = registry.list();
    let row = |kind: Kind, view: Option<&ProviderView>| {
        json!({ "kind": kind, "name": kind.defaults().0, "address": kind.defaults().1, "saved": view })
    };
    // A key row stands for the maker's own address. Another address of the same kind is "another server".
    let own = |kind: Kind| {
        saved.iter().find(|view| view.kind == kind && ::guard::secrets::same_origin(&view.endpoint, kind.defaults().1))
    };
    let keys: Vec<Value> = Kind::KEYED.into_iter().map(|kind| row(kind, own(kind))).collect();
    let others: Vec<&ProviderView> = saved.iter().filter(|view| view.kind == Kind::Custom).collect();
    let config = &state.store.config;
    let vault = registry.root().to_path_buf();
    Ok(Json(json!({
        "keys": keys, "others": others,
        "onDeviceOnly": ::guard::policy::on_device_only(Some(&vault)),
        "models": config.models(),
    })))
}

/// Starts each installed program to ask what it is, unless it may not be used.
async fn programs(State(state): State<CrewState>) -> Reply {
    let registry = registry(&state).await?;
    Ok(Json(json!({ "programs": registry.programs().await })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Program {
    kind: Kind,
}

async fn use_program(State(state): State<CrewState>, Body(p): Body<Program>) -> Reply {
    let registry = registry(&state).await?;
    program_kind(p.kind)?;
    if registry.list().iter().any(|view| view.kind == p.kind) {
        return Ok(Json(json!({})));
    }
    let outcome = format!("{} added. It sends what it reads to its maker.", p.kind.defaults().0);
    record(&state, "setting", String::new(), outcome).await?;
    let input = ProviderInput { kind: Some(p.kind), ..ProviderInput::default() };
    registry.save(input).await.map_err(refused)?;
    Ok(Json(json!({})))
}

/// It holds a key as typed, so it cannot be printed.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    kind: Kind,
    #[serde(default)]
    key: String,
    /// Only for another server.
    #[serde(default)]
    address: String,
    /// The saved server this replaces.
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    /// Save although the provider could not be reached.
    #[serde(default)]
    unchecked: bool,
}

async fn save_key(State(state): State<CrewState>, Body(p): Body<Key>) -> Reply {
    let registry = registry(&state).await?;
    let custom = p.kind == Kind::Custom;
    if !custom && !Kind::KEYED.contains(&p.kind) {
        return Err(refused("Choose a provider that takes a key."));
    }
    let key = p.key.trim();
    if !custom && key.is_empty() {
        return Err(refused("Paste the key first."));
    }
    let maker = p.kind.defaults().0;
    if let Some(owner) = Kind::of_key(key).filter(|owner| !custom && *owner != p.kind) {
        let owner = owner.defaults().0;
        return Err(refused(format!("This looks like a key from {owner}, not from {maker}. Add it on the {owner} row.")));
    }
    let address = if custom { p.address.trim().trim_end_matches('/') } else { p.kind.defaults().1 }.to_string();
    if address.is_empty() {
        return Err(refused("Enter the address of the server."));
    }
    let known = registry.list().into_iter().find(|view| {
        if custom { view.id == p.id } else { view.kind == p.kind && ::guard::secrets::same_origin(&view.endpoint, &address) }
    });
    let typed = (!key.is_empty()).then(|| key.to_string());
    if !p.unchecked {
        allowed(&registry, &address)?;
        record(&state, "web read", address.clone(), "Asked for the list of models to check a key".into()).await?;
        match registry.probe(p.kind, &address, typed.clone()).await {
            Ok(()) => {}
            Err(EngineError::Auth { .. }) => {
                return Err(refused("The provider did not accept this key. Check it and paste it again."));
            }
            Err(error @ EngineError::Unreachable { .. }) => {
                return Ok(Json(json!({ "saved": false, "offline": true, "detail": error.to_string() })));
            }
            Err(error) => return Err(refused(error.to_string())),
        }
    }
    record(&state, "setting", address.clone(), "Key saved".into()).await?;
    let name = Some(p.name).filter(|name| custom && !name.trim().is_empty());
    let other = (custom && known.is_none() && name.is_none()).then(|| "Another server".to_string());
    let input = ProviderInput {
        id: known.map(|view| view.id),
        kind: Some(p.kind),
        name: name.or(other),
        endpoint: Some(address),
        enabled: Some(true),
        key: typed,
        confirm: None,
    };
    let view = registry.save(input).await.map_err(refused)?;
    Ok(Json(json!({ "saved": true, "id": view.id, "checked": !p.unchecked })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    id: String,
}

fn found(registry: &Registry, id: &str) -> std::result::Result<ProviderView, Refusal> {
    let view = registry.list().into_iter().find(|view| view.id == id);
    view.ok_or_else(|| Refusal(Error::new(404, "This provider no longer exists.")))
}

async fn test(State(state): State<CrewState>, Body(p): Body<Saved>) -> Reply {
    let registry = registry(&state).await?;
    let view = found(&registry, &p.id)?;
    if view.kind.program().is_some() {
        return Err(refused("Use Check again for a program."));
    }
    allowed(&registry, &view.endpoint)?;
    record(&state, "web read", view.endpoint.clone(), "Asked for the list of models to test a key".into()).await?;
    let detail = registry.test(&p.id).await.err().map(|error| error.to_string());
    Ok(Json(json!({ "working": detail.is_none(), "detail": detail.unwrap_or_default() })))
}

/// Forgets a key or stops using a program. A program stays signed in.
async fn remove(State(state): State<CrewState>, Body(p): Body<Saved>) -> Reply {
    let registry = registry(&state).await?;
    let view = found(&registry, &p.id)?;
    let what = if view.kind.program().is_some() { "no longer used" } else { "and its key removed" };
    record(&state, "setting", view.endpoint.clone(), format!("{} {what}", view.name)).await?;
    registry.remove(&p.id).map_err(refused)?;
    Ok(Json(json!({})))
}
