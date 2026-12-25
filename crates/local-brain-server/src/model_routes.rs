//! Live model provider settings (`/api/models/providers`) and Command Secrets Vault HTTP routes.

use agent_engine::ProviderInput;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{delete, get};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::command_vault::{delete_command_secret, list_command_secrets, save_command_secret};
use crate::privacy::load_privacy_settings;
use crate::reply::{Answer, Fault, Reply};
use crate::{AppState, llm};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/models/providers", get(list_providers).post(save_provider))
        .route("/api/models/providers/status", get(providers_status))
        .route("/api/models/providers/{id}", delete(remove_provider))
        .route("/api/vault/command-secrets", get(list_secrets).post(save_secret))
        .route("/api/vault/command-secrets/{name}", delete(remove_secret))
}

type App = State<AppState>;

fn recommended_models() -> Value {
    json!({
        "claude-code": ["claude-opus-4-6", "claude-sonnet-4-6"],
        "codex": ["gpt-5.4", "gpt-5.4-mini"],
        "gemini-cli": ["gemini-2.5-pro", "gemini-2.5-flash"],
        "antigravity-cli": ["gemini-2.5-pro", "gemini-2.5-flash"],
        "grok-build": ["grok-4", "grok-3"],
        "anthropic": ["claude-opus-4-6", "claude-sonnet-4-6"],
        "openai": ["gpt-5.4", "o4-mini"],
        "gemini": ["gemini-2.5-pro", "gemini-2.5-flash"],
        "xai": ["grok-4", "grok-3"],
        "ollama": ["qwen3", "llama3.3"]
    })
}

async fn list_providers(State(app): App) -> Answer {
    let registry = app.registry().map_err(|e| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let vault = app.current_vault();
    let on_device_only = load_privacy_settings(vault.root()).model_mode != "cloud_enabled";
    let providers = registry.list();
    let installed_clis = registry.installed();
    let active_llm = llm::active(&registry, vault.root());
    Ok(Json(json!({
        "providers": providers,
        "installedClis": installed_clis,
        "onDeviceOnly": on_device_only,
        "activeLlm": active_llm,
        "usageStatus": "Usage not available yet",
        "recommendedModels": recommended_models(),
    })))
}

async fn providers_status(State(app): App) -> Answer {
    let registry = app.registry().map_err(|e| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let vault = app.current_vault();
    let on_device_only = load_privacy_settings(vault.root()).model_mode != "cloud_enabled";
    let statuses = registry.statuses().await;
    Ok(Json(json!({
        "statuses": statuses,
        "installedClis": registry.installed(),
        "onDeviceOnly": on_device_only,
        "usageStatus": "Usage not available yet",
    })))
}

async fn save_provider(State(app): App, Json(input): Json<ProviderInput>) -> Reply {
    let registry = app.registry().map_err(|e| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let saved = registry
        .save(input)
        .await
        .map_err(|e| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, e))?;
    Ok((
        StatusCode::OK,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "ok": true, "provider": saved })),
    )
        .into_response())
}

async fn remove_provider(State(app): App, Path(id): Path<String>) -> Answer {
    let registry = app.registry().map_err(|e| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    registry
        .remove(&id)
        .map_err(|e| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, e))?;
    Ok(Json(json!({ "ok": true, "deleted": id })))
}

// ---- Command Secrets Vault ----

async fn list_secrets(State(app): App) -> Answer {
    app.work(|v| {
        let secrets = list_command_secrets(v.root()).map_err(|e| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        Ok(Json(json!({ "secrets": secrets })))
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveSecretReq {
    name: String,
    value: String,
    #[serde(default)]
    description: String,
}

async fn save_secret(State(app): App, Json(req): Json<SaveSecretReq>) -> Reply {
    let meta = app
        .work(move |v| {
            save_command_secret(v.root(), &req.name, &req.value, &req.description)
                .map_err(|e| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, e))
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "ok": true, "secret": meta })),
    )
        .into_response())
}

async fn remove_secret(State(app): App, Path(name): Path<String>) -> Answer {
    app.work(move |v| {
        let deleted = delete_command_secret(v.root(), &name)
            .map_err(|e| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, e))?;
        if deleted {
            Ok(Json(json!({ "ok": true, "deleted": name })))
        } else {
            Err(Fault::missing("secret"))
        }
    })
    .await
}
