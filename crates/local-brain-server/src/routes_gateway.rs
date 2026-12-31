//! Connected apps and accounts, questions about the vault, alerts, privacy and the bridge to
//! department brains over HTTP.


use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Extension, Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use crew_core::actions::{self, Act};
use crew_core::capture;
use guard::policy::Policy;
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::{
    AlertEvalContext, AlertPreferences, ConnectorUpdateInput, CreateRoutingRuleInput, OntologyLabelsConfig, WorkspaceVault, add_routing_rule,
    compute_routing_suggestions, delete_routing_rule, disconnect_connector, dismiss_alert, evaluate_proactive_alerts_on, list_connectors,
    load_alerts_state, load_onboarding_state, load_ontology_labels, load_routing_rules, preview_privacy_firewall, restore_dismissed_alerts,
    save_onboarding_state, save_ontology_labels, snooze_alert, source_copies, source_copy_counts, sync_connector,
    trash_source_copies, update_alert_preferences, update_connector, account_copy,
};

use crate::AppState;
use crate::agent::{AskMindRequest, ask_mind_with, delete_thread, hide_now_locked, list_threads, resolve_draft};
use crate::cloud_sync::{purge_oauth_synced_notes, retry_copy, sync_oauth_provider};
use crate::custom_mcp::{AddCustomMcpRequest, add_custom_mcp_server, delete_custom_mcp_server, list_custom_mcp_servers, open_server};
use crate::crew::began;
use crate::door::{Attempt, Visit};
use crate::enterprise::{
    BatchPushRequest, batch_push_to_enterprise, fetch_enterprise_ontologies, load_enterprise_status, pull_enterprise_skills, query_enterprise_memory,
    sign_in_page,
};
use crate::oauth::{
    OAuthProvider, OAuthProviderView, SaveOAuthAppRequest, complete_oauth_callback, disconnect_oauth_provider, get_oauth_apps_summary,
    launch_system_browser, list_oauth_providers, render_callback_html, replaces_app_secret, save_oauth_app_config, signed_in,
    start_oauth_flow, update_oauth_connection_settings,
};
use crate::privacy::{PrivacySettings, asks_again, in_folder, load_privacy_settings, remember_cloud_yes, save_privacy_settings};
use crate::reply::{Answer, Fault, Reply};
use crate::shared_tools::Shared;

/// A ZIP of up to 25 MB, as text.
const CAPTURE_LIMIT: usize = 36 * 1024 * 1024;

pub fn gateway_router() -> Router<AppState> {
    Router::new()
        .route("/api/capture/link", post(capture_link))
        .route("/api/capture/page", post(capture_page))
        .route("/api/capture", post(capture_anything).layer(DefaultBodyLimit::max(CAPTURE_LIMIT)))
        .route("/api/firewall/preview", post(firewall_preview))
        .route("/api/hindsight/graph", get(hindsight_graph))
        .route("/api/hindsight/reflect", post(hindsight_reflect))
        .route("/api/hindsight/labels", get(hindsight_labels).post(save_hindsight_labels))
        .route("/api/context/pack", post(context_pack))
        .route("/api/context/reflect", post(context_reflect))
        .route("/api/alerts", get(alerts))
        .route("/api/alerts/{id}/dismiss", post(dismiss))
        .route("/api/alerts/{id}/snooze", post(snooze))
        .route("/api/alerts/restore", post(restore_alerts))
        .route("/api/alerts/preferences", get(alert_preferences).post(save_alert_preferences))
        .route("/api/onboarding", get(onboarding))
        .route("/api/onboarding/complete", post(complete_onboarding))
        .route("/api/onboarding/reset", post(reset_onboarding))
        .route("/api/oauth/providers", get(oauth_providers))
        .route("/api/oauth/apps", get(oauth_apps).post(save_oauth_app))
        .route("/api/oauth/{provider}/start", post(oauth_start))
        .route("/api/oauth/{provider}/callback", get(oauth_callback))
        .route("/api/oauth/{provider}/sync", post(oauth_sync))
        .route("/api/oauth/{provider}/retry", post(oauth_retry))
        .route("/api/copies", get(copy_counts))
        .route("/api/copies/{source}", get(copies))
        .route("/api/copies/{source}/trash", post(trash_copies))
        .route("/api/oauth/{provider}/disconnect", post(oauth_disconnect))
        .route("/api/oauth/{provider}", patch(oauth_update))
        .route("/api/connectors", get(connectors))
        .route("/api/connectors/{id}", patch(change_connector))
        .route("/api/connectors/{id}/sync", post(run_connector))
        .route("/api/connectors/{id}/disconnect", post(remove_connector))
        .route("/api/agent/threads", get(threads))
        .route("/api/agent/ask", post(api_ask_mind))
        .route("/api/agent/threads/{id}", delete(remove_thread))
        .route("/api/agent/threads/{id}/messages/{message}/drafts/{index}", post(decide_draft))
        .route("/api/insights", get(insights))
        .route("/api/privacy", get(privacy).post(set_privacy))
        .route("/api/policy", get(policy))
        .route("/api/custom-mcp", get(custom_mcp).post(add_custom_mcp))
        .route("/api/custom-mcp/{id}", delete(remove_custom_mcp))
        .route("/api/custom-mcp/{id}/move", post(move_custom_mcp))
        .route("/api/gateway/rules", get(rules).post(create_rule))
        .route("/api/gateway/rules/{id}", delete(remove_rule))
        .route("/api/gateway/suggestions", get(suggestions))
        .route("/api/enterprise/browser-connect/start", post(enterprise_page))
        .route("/api/enterprise/batch-push", post(enterprise_batch))
        .route("/api/enterprise/pull-skills", post(enterprise_skills))
        .route("/api/enterprise/ontologies", get(enterprise_ontologies))
        .route("/api/enterprise/recall", post(enterprise_recall))
}

type App = State<AppState>;

fn yes() -> bool {
    true
}

fn gone(found: bool, id: String, what: &str) -> Answer {
    if found { Ok(Json(json!({ "ok": true, "deleted": id }))) } else { Err(Fault::missing(what)) }
}

// ---- Apps on this computer ----

async fn connectors(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "platform": std::env::consts::OS, "connectors": list_connectors(v) })))).await
}

async fn change_connector(State(app): App, AxumPath(id): AxumPath<String>, Json(input): Json<ConnectorUpdateInput>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "connector": update_connector(v, &id, input)? })))).await
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SyncFrom {
    custom_path: Option<String>,
}

async fn run_connector(State(app): App, AxumPath(id): AxumPath<String>, body: Option<Json<SyncFrom>>) -> Answer {
    let path = body.and_then(|b| b.0.custom_path);
    guard::policy::never_on_a_server("A folder or app of this computer")
        .map_err(|why| Fault::new(StatusCode::FORBIDDEN, why.message))?;
    // Feeds are read over the web, so they ask first where the privacy setting says so.
    if id == "feeds" {
        let vault = app.current_vault();
        let report = crew_core::feeds::sync(app.web_config(&vault), vault, true).await.map_err(worded)?;
        return Ok(Json(json!({ "ok": true, "report": report })));
    }
    app.work(move |v| Ok(Json(json!({ "ok": true, "report": sync_connector(v, &id, path.as_deref())? })))).await
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RemoveConnector {
    remove_synced_copies: bool,
}

async fn remove_connector(State(app): App, AxumPath(id): AxumPath<String>, body: Option<Json<RemoveConnector>>) -> Answer {
    let copies = body.is_some_and(|b| b.remove_synced_copies);
    app.work(move |v| Ok(Json(json!({ "ok": true, "removedCopies": disconnect_connector(v, &id, copies)? })))).await
}

// ---- Questions about the vault ----

async fn threads(State(app): App) -> Answer {
    app.work(|v| {
        hide_now_locked(v)?;
        Ok(Json(json!({ "threads": list_threads(v.root()) })))
    })
    .await
}

async fn api_ask_mind(State(st): App, Json(req): Json<AskMindRequest>) -> Response {
    let (state, question) = (st.clone(), req.prompt.clone());
    // The files are read by the answer itself; these are the records of the Brain.
    let known = tokio::task::spawn_blocking(move || state.sources(None, &question)).await;
    let (known, weights) = known.unwrap_or_default();
    let answered = match st.opened().await {
        Ok((vault, registry)) => ask_mind_with(&vault, &st.settings_root(&vault), &registry, req, known, weights).await,
        Err(error) => Err(error),
    };
    match answered {
        Ok((thread, reply)) => Json(json!({ "ok": true, "thread": thread, "reply": reply })).into_response(),
        Err(e) => Fault::from(e).into_response(),
    }
}

async fn remove_thread(State(app): App, AxumPath(id): AxumPath<String>) -> Answer {
    app.work(move |v| gone(delete_thread(v.root(), &id)?, id, "conversation")).await
}

#[derive(Deserialize)]
struct Decision {
    save: bool,
}

async fn decide_draft(State(app): App, AxumPath((thread, message, index)): AxumPath<(String, String, usize)>, Json(decision): Json<Decision>) -> Answer {
    let (thread, made) = app.work(move |v| resolve_draft(v, &thread, &message, index, decision.save)).await?;
    if let Some((event, id)) = made {
        app.announce(event, &id);
    }
    Ok(Json(json!({ "ok": true, "thread": thread })))
}

// ---- Insights and privacy ----

async fn insights(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!(crate::overview(v).insights)))).await
}

/// The settings in force. `managed` says that the person cannot switch "on-device only" off, and
/// `held` what holds it on and who can change that.
fn privacy_in_force(root: &std::path::Path) -> Value {
    let mut settings = load_privacy_settings(root);
    let held = guard::policy::held(Some(root));
    if held.is_some() {
        settings.model_mode = PrivacySettings::default().model_mode;
    }
    let mut shown = json!(settings);
    shown["managed"] = held.is_some().into();
    shown["askAgain"] = (held.is_none() && asks_again(root)).into();
    shown["held"] = held.map_or(Value::Null, |held| json!({ "why": held.why, "who": held.who_can_change_it }));
    shown
}

/// Refused before anything is saved, so that nothing changes when that rule ends.
fn may_choose(root: &std::path::Path, model_mode: &str) -> Result<(), Fault> {
    if model_mode == "cloud_enabled"
        && let Some(held) = guard::policy::held(Some(root))
    {
        return Err(Fault::new(StatusCode::FORBIDDEN, format!("{} {}", held.why, held.who_can_change_it)));
    }
    Ok(())
}

async fn privacy(State(app): App) -> Answer {
    let held = app.clone();
    app.work(move |v| Ok(Json(privacy_in_force(&held.settings_root(v))))).await
}

/// On a server the setting is everybody's, so only its owner changes it. On a Mac nobody is asked.
fn may_set(visit: Option<&Extension<Visit>>) -> Result<(), Fault> {
    match visit {
        Some(visit) if !visit.owner => {
            Err(Fault::new(StatusCode::FORBIDDEN, "Only the owner of this server can do this."))
        }
        _ => Ok(()),
    }
}

/// What a page may ask to change. What it leaves out stays as it is.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AskedPrivacy {
    storage_mode: Option<String>,
    model_mode: Option<String>,
    mcp_safe_append_only: Option<bool>,
    /// What [`privacy_in_force`] says about the settings comes back with them, and is not a setting.
    #[serde(rename = "managed")]
    _managed: Option<bool>,
    #[serde(rename = "askAgain")]
    _ask_again: Option<bool>,
    #[serde(rename = "held")]
    _held: Option<Value>,
}

/// One of the two words a setting has.
fn either(asked: Option<&str>, words: [&str; 2]) -> Result<(), Fault> {
    match asked.is_none_or(|word| words.contains(&word)) {
        true => Ok(()),
        false => {
            let why = format!("Choose {} or {}.", words[0], words[1]);
            Err(Fault::new(StatusCode::UNPROCESSABLE_ENTITY, why))
        }
    }
}

const WHERE_MODELS_RUN: [&str; 2] = ["on_device_only", "cloud_enabled"];

/// Without `modelMode` nothing is said about where models may run: the folder's own value and the
/// yes on this Mac both stay as they are.
async fn set_privacy(State(app): App, visit: Option<Extension<Visit>>, Json(asked): Json<Value>) -> Answer {
    may_set(visit.as_ref())?;
    let asked: AskedPrivacy = crate::reply::settings(asked)?;
    either(asked.storage_mode.as_deref(), ["this_mac", "enterprise_connected"])?;
    either(asked.model_mode.as_deref(), WHERE_MODELS_RUN)?;
    let held = app.clone();
    app.work(move |v| {
        let root = held.settings_root(v);
        let says_where = asked.model_mode.is_some();
        let before = in_folder(&root);
        let settings = PrivacySettings {
            storage_mode: asked.storage_mode.unwrap_or(before.storage_mode),
            model_mode: asked.model_mode.unwrap_or(before.model_mode),
            mcp_safe_append_only: asked.mcp_safe_append_only.unwrap_or(before.mcp_safe_append_only),
        };
        if says_where {
            may_choose(&root, &settings.model_mode)?;
            choose(&root, v.root(), settings)?;
        } else {
            save_privacy_settings(&root, settings)?;
            privacy_recorded(&root, v.root());
        }
        Ok(Json(json!({ "ok": true, "privacy": privacy_in_force(&root) })))
    })
    .await
}

/// Saves what the person chose here, in the folder and as their yes on this Mac. `record` is the vault
/// of whoever chose.
fn choose(root: &std::path::Path, record: &std::path::Path, settings: PrivacySettings) -> Result<(), Fault> {
    let saved = save_privacy_settings(root, settings)?;
    remember_cloud_yes(root, saved.model_mode == "cloud_enabled")?;
    privacy_recorded(root, record);
    Ok(())
}

/// Where models may run is a protection, so a change of it goes into the record of actions.
fn privacy_recorded(root: &std::path::Path, record: &std::path::Path) {
    let cloud = load_privacy_settings(root).model_mode == "cloud_enabled";
    let outcome = if cloud { "Cloud models allowed" } else { "On this computer only" };
    actions::noted(record, &Act { kind: "setting", destination: "Where models run", outcome, ..Act::default() });
}

// ---- What the organization set ----

async fn policy(State(app): App) -> Answer {
    let held = app.clone();
    app.work(move |v| {
        let policy = Policy::current(Some(&held.settings_root(v)));
        Ok(Json(json!({
            "onDeviceOnly": policy.on_device_only,
            "allowCustomServers": !policy.no_custom_servers,
            "allowPrograms": !policy.no_programs,
            "allowHover": !policy.no_hover,
            "allowDictation": !policy.no_dictation,
            "allowCommands": !policy.no_commands,
            "enterpriseServer": policy.enterprise_server,
            "damaged": policy.damaged,
        })))
    })
    .await
}

// ---- Other servers with tools ----

async fn custom_mcp(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "servers": list_custom_mcp_servers(v.root())? })))).await
}

async fn add_custom_mcp(State(app): App, Json(req): Json<AddCustomMcpRequest>) -> Reply {
    let server = add_custom_mcp_server(app.current_vault().root(), req).await?;
    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "server": server }))).into_response())
}

async fn remove_custom_mcp(State(app): App, AxumPath(id): AxumPath<String>) -> Answer {
    app.work(move |v| gone(delete_custom_mcp_server(v.root(), &id)?, id, "server")).await
}

/// Moves a server added under Mind, Connections into the one list of connections, where agents can
/// be allowed to use it. No agent may until the person says so.
async fn move_custom_mcp(State(app): App, AxumPath(id): AxumPath<String>) -> Reply {
    let closed = || Fault::new(StatusCode::CONFLICT, "Open this in the Mercury app to move the server.");
    let Some(Shared::App(store, actor)) = app.company.get() else { return Err(closed()) };
    let hub = store.config.apps.get().cloned().ok_or_else(closed)?;
    let root = app.current_vault().root().to_path_buf();
    let server = open_server(&root, &id)?;
    let token = server.token.as_deref().unwrap_or_default();
    let added = hub.add_server(actor, &server.name, &server.url, token).await;
    let added = added.map_err(|error| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, error.message))?;
    // One that still waits for a sign-in stays here, so that giving up loses nothing.
    if added.get("connection").is_some() {
        delete_custom_mcp_server(&root, &id)?;
    }
    // On a server a sign-in comes back to the door, which needs this browser's cookie for it.
    let began = began(hub, actor, Ok(added)).map_err(|_| closed())?;
    Ok(began.into_response())
}

// ---- Department brains ----

async fn rules(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "rules": load_routing_rules(v.root()) })))).await
}

async fn create_rule(State(app): App, Json(input): Json<CreateRoutingRuleInput>) -> Reply {
    let rule = app.work(move |v| Ok(add_routing_rule(v.root(), input)?)).await?;
    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "rule": rule }))).into_response())
}

async fn remove_rule(State(app): App, AxumPath(id): AxumPath<String>) -> Answer {
    app.work(move |v| gone(delete_routing_rule(v.root(), &id)?, id, "rule")).await
}

async fn suggestions(State(app): App) -> Answer {
    app.work(|v| {
        let status = load_enterprise_status(v.root());
        let rules = load_routing_rules(v.root());
        let targets: Vec<(String, String)> = status.targets.iter().map(|t| (t.brain_id.clone(), t.label.clone())).collect();
        let notes = v.load_notes();
        let sent: Vec<String> = notes.iter().filter(|n| n.pushed_to.is_some()).map(|n| n.id.clone()).collect();
        let found = compute_routing_suggestions(&rules, &targets, &notes, &v.load_meetings(), &sent);
        Ok(Json(json!({ "connected": status.connected, "rules": rules, "suggestions": found })))
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SignInPage {
    server_url: String,
    #[serde(default = "yes")]
    open_browser: bool,
}

/// Opens the page where a person makes a token for Mercury.
async fn enterprise_page(Json(page): Json<SignInPage>) -> Answer {
    let url = sign_in_page(&page.server_url)?;
    let opened = page.open_browser && launch_system_browser(&url);
    Ok(Json(json!({ "ok": true, "pairingUrl": url, "launchedBrowser": opened })))
}

async fn enterprise_batch(State(app): App, Json(req): Json<BatchPushRequest>) -> Answer {
    Ok(Json(json!({ "ok": true, "outcomes": batch_push_to_enterprise(&app.current_vault(), req).await? })))
}

async fn enterprise_skills(State(app): App) -> Answer {
    Ok(Json(json!({ "ok": true, "report": pull_enterprise_skills(&app.current_vault()).await? })))
}

async fn enterprise_ontologies(State(app): App) -> Answer {
    Ok(Json(fetch_enterprise_ontologies(app.current_vault().root()).await?))
}

#[derive(Deserialize)]
struct Recall {
    query: String,
}

async fn enterprise_recall(State(app): App, Json(recall): Json<Recall>) -> Answer {
    Ok(Json(json!({ "ok": true, "results": query_enterprise_memory(app.current_vault().root(), &recall.query).await? })))
}

// ---- Quick capture and the privacy preview ----

#[derive(Deserialize)]
struct Link {
    url: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    folder: Option<String>,
}

fn worded(error: crew_core::Error) -> Fault {
    Fault::new(StatusCode::from_u16(error.status).unwrap_or(StatusCode::UNPROCESSABLE_ENTITY), &error.message)
}

async fn capture_link(State(app): App, Json(link): Json<Link>) -> Reply {
    let refuse = |why: &str| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, why);
    let mut url = Url::parse(link.url.trim()).map_err(|_| refuse("This is not a web address. It starts with https:// or http://."))?;
    if !matches!(url.scheme(), "https" | "http") {
        return Err(refuse("A web address starts with https:// or http://."));
    }
    // A password in an address does not belong in a note.
    let _ = (url.set_username(""), url.set_password(None));
    let given = |text: Option<String>| text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let host = url.host_str().unwrap_or_default().trim_start_matches("www.");
    let title = given(link.title).unwrap_or_else(|| format!("Link: {host}"));
    let body = match given(link.note) {
        Some(note) => format!("<{url}>\n\n{note}\n"),
        None => format!("<{url}>\n"),
    };
    let mut tags = link.tags;
    if !tags.iter().any(|t| t.eq_ignore_ascii_case("link")) {
        tags.push("link".into());
    }
    let address = url.to_string();
    let folder = given(link.folder).unwrap_or_else(|| capture::FOLDER.into());
    let reference = address.clone();
    let mut note = app
        .work(move |v| {
            let note = v.upsert_note_full(None, &title, &body, Some("link"), None, tags, Some(&folder), None, Some("web_link"), Some(&reference))?;
            v.searchable(&note.id)?;
            Ok(note)
        })
        .await?;
    app.announce("note.created", &note.id);
    // The link is kept first. Reading its page may need a yes, which the window then asks for.
    let vault = app.current_vault();
    let page = match guard::policy::outbound(Some(&app.settings_root(&vault)), &address, true) {
        Err(refused) => json!({ "read": false, "why": refused.message, "ask": refused.ask }),
        Ok(()) => match capture::read_page(app.web_config(&vault), vault, &note.id).await {
            Ok(found) => {
                note = found.note;
                json!({ "read": found.read, "why": found.why })
            }
            Err(error) => json!({ "read": false, "why": error.message }),
        },
    };
    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "note": note, "page": page, "message": "Saved, and searchable." }))).into_response())
}

#[derive(Deserialize)]
struct Page {
    id: String,
}

/// Reads the page of a link that is already kept.
async fn capture_page(State(app): App, Json(page): Json<Page>) -> Answer {
    let vault = app.current_vault();
    let found = capture::read_page(app.web_config(&vault), vault, &page.id).await.map_err(worded)?;
    Ok(Json(json!(found)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Anything {
    #[serde(default)]
    text: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    folder: String,
    /// The name of a file, sent with its bytes.
    #[serde(default)]
    name: String,
    #[serde(default)]
    content_base64: String,
}

/// Keeps words or one file, without asking where they go.
async fn capture_anything(State(app): App, Json(thing): Json<Anything>) -> Reply {
    let saved = app
        .work(move |v| {
            if thing.content_base64.is_empty() {
                return capture::text(v, &thing.title, &thing.text, &thing.folder).map_err(worded);
            }
            let data = STANDARD.decode(thing.content_base64.as_bytes());
            let data = data.map_err(|_| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, "This file did not arrive whole. Try again."))?;
            capture::file(v, &thing.name, &data, &thing.folder).map_err(worded)
        })
        .await?;
    for note in &saved.notes {
        app.announce("note.created", &note.id);
    }
    Ok((StatusCode::CREATED, Json(json!(saved))).into_response())
}

#[derive(Deserialize)]
struct Preview {
    #[serde(default)]
    title: String,
    content: String,
}

async fn firewall_preview(Json(text): Json<Preview>) -> Json<Value> {
    Json(json!({ "ok": true, "firewall": preview_privacy_firewall(text.title.trim(), &text.content) }))
}

// ---- What the vault says about itself ----

async fn hindsight_graph(State(app): App) -> Answer {
    let state = app.clone();
    app.work(move |v| {
        let mut graph = v.hindsight_graph();
        state.draw_records(&mut graph);
        Ok(Json(json!(graph)))
    })
    .await
}

async fn hindsight_reflect(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "ok": true, "graph": v.reflect_hindsight()? })))).await
}

async fn hindsight_labels(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!(load_ontology_labels(v.root()))))).await
}

async fn save_hindsight_labels(State(app): App, Json(labels): Json<OntologyLabelsConfig>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "labels": save_ontology_labels(v.root(), labels)? })))).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ContextPackBody {
    query: String,
    #[serde(default)]
    token_budget: Option<usize>,
    #[serde(default)]
    max_items: Option<usize>,
    #[serde(default)]
    domain: Option<String>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    include_graph: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ContextReflectBody {
    topic: String,
    #[serde(default)]
    token_budget: Option<usize>,
    #[serde(default)]
    domain: Option<String>,
    #[serde(default)]
    format: Option<String>,
}

async fn context_pack(State(app): App, Json(body): Json<ContextPackBody>) -> Answer {
    let req = workspace_core::ContextPackRequest {
        query: body.query.trim().chars().take(4_000).collect(),
        token_budget: body.token_budget.unwrap_or(4_000).clamp(256, 16_000),
        max_items: body.max_items.unwrap_or(12).clamp(1, 40),
        domain: body.domain.map(|d| d.trim().to_string()).filter(|d| !d.is_empty()),
        format: if body.format.as_deref().is_some_and(|f| f.eq_ignore_ascii_case("xml")) {
            "xml".into()
        } else {
            "markdown".into()
        },
        include_graph: body.include_graph.unwrap_or(true),
    };
    app.work(move |v| Ok(Json(json!(v.for_assistants().context_pack(req))))).await
}

async fn context_reflect(State(app): App, Json(body): Json<ContextReflectBody>) -> Answer {
    let req = workspace_core::ReflectRequest {
        topic: body.topic.trim().chars().take(4_000).collect(),
        token_budget: body.token_budget.unwrap_or(4_000).clamp(256, 16_000),
        domain: body.domain.map(|d| d.trim().to_string()).filter(|d| !d.is_empty()),
        format: if body.format.as_deref().is_some_and(|f| f.eq_ignore_ascii_case("xml")) {
            "xml".into()
        } else {
            "markdown".into()
        },
    };
    app.work(move |v| Ok(Json(json!(v.for_assistants().reflect_context(req, &[]))))).await
}

// ---- Accounts ----

fn provider(id: &str) -> Result<OAuthProvider, Fault> {
    OAuthProvider::from_str_id(id).ok_or_else(|| Fault::new(StatusCode::NOT_FOUND, format!("Mercury has no connector called {id}.")))
}

/// The accounts as a screen may list them: a failed document that has a copy takes its name from
/// it, and one whose copy is locked is not listed.
fn accounts(app: &AppState, vault: &WorkspaceVault) -> Vec<OAuthProviderView> {
    let mut accounts = list_oauth_providers(vault.root(), &app.public_url, &app.pending_oauth);
    for account in &mut accounts {
        let id = account.id.clone();
        account.failed.retain_mut(|failed| match account_copy(vault, &id, &failed.reference) {
            Some((true, _)) => false,
            Some((false, title)) => {
                failed.name = title;
                true
            }
            None => true,
        });
    }
    accounts
}

async fn oauth_providers(State(app): App) -> Json<Value> {
    let vault = app.current_vault();
    Json(json!({ "providers": accounts(&app, &vault), "apps": get_oauth_apps_summary(vault.root()) }))
}

async fn oauth_apps(State(app): App) -> Json<Value> {
    Json(json!(get_oauth_apps_summary(app.current_vault().root())))
}

async fn save_oauth_app(State(app): App, due: crate::Due, Json(req): Json<SaveOAuthAppRequest>) -> Reply {
    if due.is_some() && replaces_app_secret(app.current_vault().root(), &req)? {
        return Ok(crate::crew::identity::refusal("replace a stored key"));
    }
    Ok(Json(json!({ "ok": true, "apps": save_oauth_app_config(app.current_vault().root(), req).await? })).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartSignIn {
    #[serde(default = "yes")]
    open_browser: bool,
}

async fn oauth_start(
    State(app): App,
    due: crate::Due,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<StartSignIn>>,
) -> Reply {
    let (vault, provider) = (app.current_vault(), provider(&id)?);
    if due.is_some() && signed_in(vault.root(), provider) {
        return Ok(crate::crew::identity::refusal("replace a stored key"));
    }
    let open = body.is_none_or(|b| b.open_browser);
    let started = start_oauth_flow(vault.root(), &app.public_url, &app.pending_oauth, provider, open, None)?;
    // On a server the answer comes back to the door, which hands it to this.
    let attempt = guard::policy::on_server().then(|| {
        Attempt::new(&started.authorize_url, move |mut query| {
            let mut of = |name: &str| query.remove(name);
            let back = Callback { code: of("code").unwrap_or_default(), state: of("state").unwrap_or_default(), error: of("error"), error_description: of("error_description") };
            async move { returned(app, provider, back).await.map_err(|(_, why)| why) }
        })
    });
    Ok((attempt.flatten().map(Extension), Json(json!(started))).into_response())
}

#[derive(Deserialize)]
struct Callback {
    #[serde(default)]
    code: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
}

/// Finishes a sign-in with what the vendor sent back, and starts the first copy. Says what to show.
async fn returned(app: AppState, provider: OAuthProvider, q: Callback) -> Result<String, (String, String)> {
    let name = provider.display_name();
    if let Some(code) = q.error.filter(|s| !s.trim().is_empty()) {
        let why = q.error_description.unwrap_or_else(|| format!("{name} did not allow the sign-in ({code})."));
        return Err((format!("{name} sign-in canceled"), why));
    }
    let vault = app.current_vault();
    let account = complete_oauth_callback(vault.root(), &app.pending_oauth, provider, &q.code, &q.state).await;
    let account = account.map_err(|why| (format!("Could not connect {name}"), why))?;
    tokio::spawn(async move {
        // A failure is kept with the account and shown there.
        let _ = sync_oauth_provider(&vault, provider).await;
    });
    let who = account.account_email.or(account.account_name).map(|w| format!(" as {w}")).unwrap_or_default();
    Ok(format!("Mercury is signed in{who} and has started to copy into your vault. You can close this page."))
}

async fn oauth_callback(State(app): App, AxumPath(id): AxumPath<String>, Query(q): Query<Callback>) -> Response {
    let page = |status: StatusCode, title: String, detail: &str| (status, Html(render_callback_html(&title, detail, status.is_success()))).into_response();
    let Some(provider) = OAuthProvider::from_str_id(&id) else {
        return page(StatusCode::NOT_FOUND, "Unknown service".into(), "Mercury has no connector for this sign-in.");
    };
    match returned(app, provider, q).await {
        Ok(detail) => page(StatusCode::OK, format!("Connected to {}", provider.display_name()), &detail),
        Err((title, why)) => page(StatusCode::BAD_REQUEST, title, &why),
    }
}

async fn oauth_sync(State(app): App, AxumPath(id): AxumPath<String>) -> Answer {
    Ok(Json(json!({ "ok": true, "report": sync_oauth_provider(&app.current_vault(), provider(&id)?).await? })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangeAccount {
    paused: Option<bool>,
    sync_interval_mins: Option<u32>,
}

async fn oauth_update(State(app): App, AxumPath(id): AxumPath<String>, Json(to): Json<ChangeAccount>) -> Answer {
    let vault = app.current_vault();
    update_oauth_connection_settings(vault.root(), provider(&id)?, to.paused, to.sync_interval_mins)?;
    Ok(Json(json!({ "ok": true, "providers": accounts(&app, &vault) })))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RemoveAccount {
    purge_copies: bool,
}

async fn oauth_disconnect(State(app): App, AxumPath(id): AxumPath<String>, body: Option<Json<RemoveAccount>>) -> Answer {
    let (provider, purge) = (provider(&id)?, body.is_some_and(|b| b.purge_copies));
    let removed = app
        .work(move |v| {
            disconnect_oauth_provider(v.root(), provider)?;
            Ok(if purge { purge_oauth_synced_notes(v, provider)? } else { 0 })
        })
        .await?;
    let providers = accounts(&app, &app.current_vault());
    Ok(Json(json!({ "ok": true, "removedCopies": removed, "providers": providers })))
}

#[derive(Deserialize)]
struct Retry {
    reference: String,
}

async fn oauth_retry(State(app): App, AxumPath(id): AxumPath<String>, Json(one): Json<Retry>) -> Answer {
    let report = retry_copy(&app.current_vault(), provider(&id)?, &one.reference).await?;
    Ok(Json(json!({ "ok": true, "report": report })))
}

// ---- Copies kept from a source ----

async fn copy_counts(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "counts": source_copy_counts(v) })))).await
}

async fn copies(State(app): App, AxumPath(source): AxumPath<String>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "copies": source_copies(v, &source) })))).await
}

#[derive(Deserialize)]
struct Chosen {
    ids: Vec<String>,
}

async fn trash_copies(State(app): App, AxumPath(source): AxumPath<String>, Json(chosen): Json<Chosen>) -> Answer {
    let by = OAuthProvider::from_str_id(&source).map_or_else(|| source.clone(), |p| p.display_name().into());
    let removed = app.work(move |v| Ok(trash_source_copies(v, &source, &chosen.ids, &by)?)).await?;
    Ok(Json(json!({ "ok": true, "removedCopies": removed })))
}

// ---- Alerts and the first start ----

fn alerts_now(app: &AppState, vault: &WorkspaceVault) -> Value {
    let overview = crate::overview(vault);
    let hindsight = vault.hindsight_graph();
    let accounts = list_oauth_providers(vault.root(), &app.public_url, &app.pending_oauth);
    let errors = accounts.iter().filter_map(|a| Some((a.id.clone(), a.name.clone(), a.last_error.clone().filter(|e| !e.trim().is_empty())?)));
    // A server has no apps of a computer to bring in, and its first sign-ins belong to its owner,
    // so there nobody is asked to connect anything.
    let served = usize::from(guard::policy::on_server());
    json!(evaluate_proactive_alerts_on(
        vault.today(),
        vault.root(),
        &AlertEvalContext {
            notes: &overview.notes,
            tasks: &overview.tasks,
            meetings: &overview.meetings,
            unlinked_mentions: &overview.unlinked_mentions,
            mental_models: &hindsight.mental_models,
            connected_oauth_count: accounts.iter().filter(|a| a.connected).count() + served,
            connected_mac_count: list_connectors(vault).iter().filter(|c| c.enabled || c.synced_count > 0).count() + served,
            oauth_errors: &errors.collect::<Vec<_>>(),
            old_key_file: crate::keychain::vault_key_left(vault.root()),
            unfinished: &vault.unfinished_locks(),
        },
    ))
}

async fn after(app: AppState, change: impl FnOnce(&WorkspaceVault) -> Result<Value, Fault> + Send + 'static) -> Answer {
    let state = app.clone();
    app.work(move |v| {
        let mut body = change(v)?;
        body["ok"] = true.into();
        body["alerts"] = alerts_now(&state, v);
        Ok(Json(body))
    })
    .await
}

async fn alerts(State(app): App) -> Answer {
    let state = app.clone();
    app.work(move |v| Ok(Json(alerts_now(&state, v)))).await
}

async fn dismiss(State(app): App, AxumPath(id): AxumPath<String>) -> Answer {
    after(app, move |v| Ok(dismiss_alert(v.root(), &id).map(|_| json!({}))?)).await
}

#[derive(Deserialize)]
struct Snooze {
    minutes: i64,
}

async fn snooze(State(app): App, AxumPath(id): AxumPath<String>, body: Option<Json<Snooze>>) -> Answer {
    let minutes = body.map_or(240, |b| b.minutes);
    after(app, move |v| Ok(snooze_alert(v.root(), &id, minutes).map(|_| json!({}))?)).await
}

async fn restore_alerts(State(app): App) -> Answer {
    after(app, |v| Ok(restore_dismissed_alerts(v.root()).map(|_| json!({}))?)).await
}

async fn alert_preferences(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "preferences": load_alerts_state(v.root()).preferences })))).await
}

async fn save_alert_preferences(State(app): App, Json(wanted): Json<AlertPreferences>) -> Answer {
    after(app, move |v| Ok(json!({ "preferences": update_alert_preferences(v.root(), wanted)? }))).await
}

async fn onboarding(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!(load_onboarding_state(v.root()))))).await
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct Finished {
    skipped: bool,
    /// Where models may run: "on_device_only" or "cloud_enabled".
    selected_posture: Option<String>,
}

async fn complete_onboarding(State(app): App, visit: Option<Extension<Visit>>, body: Option<Json<Value>>) -> Answer {
    let done: Finished = body.map(|b| crate::reply::settings(b.0)).transpose()?.unwrap_or_default();
    either(done.selected_posture.as_deref(), WHERE_MODELS_RUN)?;
    // Anybody finishes setup. Saying where models run is the part that may be somebody else's.
    if done.selected_posture.is_some() {
        may_set(visit.as_ref())?;
    }
    let held = app.clone();
    app.work(move |v| {
        let mode = done.selected_posture.as_deref();
        if let Some(mode) = mode {
            let root = held.settings_root(v);
            may_choose(&root, mode)?;
            let settings = PrivacySettings { model_mode: mode.into(), ..load_privacy_settings(&root) };
            choose(&root, v.root(), settings)?;
        }
        Ok(Json(json!({ "ok": true, "onboarding": save_onboarding_state(v.root(), true, done.skipped, mode)? })))
    })
    .await
}

async fn reset_onboarding(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "ok": true, "onboarding": save_onboarding_state(v.root(), false, false, None)? })))).await
}
