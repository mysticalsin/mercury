//! The account, its workspaces and what a member sees in them.

use std::collections::HashSet;
use std::sync::LazyLock;

use axum::body::Body as Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use crew_core::actions::{self, Act};
use crew_core::account_removal::{self, Confirmation};
use crew_core::backup;
use crew_core::catalog::CATALOG;
use crew_core::fields::{Line, List, Text};
use crew_core::model_run::Models;
use crew_core::outside::{self, Card, Message};
use crew_core::{Config, Ctx, Entry, Error, Host, Result, attention, execute, exports, local_sessions, model_status, module};
use crew_core::{notch, now, org, settings, storage, valid, workspaces};
use futures::stream::try_unfold;
use regex::Regex;
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Body, CrewState, Refusal, Reply, computer};
use crate::door::Visit;

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/session", get(session))
        .route("/api/account/sessions", get(sessions))
        .route("/api/account/sign-out", post(sign_out))
        .route("/api/account/removal", get(removal_preview).post(remove_account))
        .route("/api/models", get(models))
        .route("/api/catalog", get(catalog))
        .route("/api/workspaces", post(create_workspace))
        .route("/api/invitations/{wid}", post(answer_invite))
        .route("/api/exports", get(export_status).post(request_export))
        .route("/api/exports/{key}", get(download_export))
        .route("/api/exports/{key}/remove", post(remove_export))
        .route("/api/w/{wid}", get(state))
        .route("/api/w/{wid}/revision", get(revision))
        .route("/api/w/{wid}/confirmations", post(confirmations))
        .route("/api/w/{wid}/action/{op}", post(act))
        .route("/api/w/{wid}/item/{key}", get(item))
        .route("/api/w/{wid}/org", get(org_history))
        .route("/api/w/{wid}/storage", get(storage_usage))
        .route("/api/w/{wid}/export", get(export_workspace))
        .route("/api/w/{wid}/outside", post(add_outside))
        .route("/api/w/{wid}/outside-look", post(look_outside))
        .route("/api/w/{wid}/outside/{key}", post(ask_outside))
}

/// Who pays for each found model and where it runs. Left out until one has been found.
fn add_offers(config: &Config, into: &mut Value) {
    let offers = config.offers.read().expect("offers");
    if !offers.is_empty() {
        into["offers"] = json!(&*offers);
    }
}

async fn session(State(state): State<CrewState>, visit: Option<Extension<Visit>>) -> Reply {
    state.touch().await?;
    let session = state.read(move |db, s| {
        let config = &s.store.config;
        let mut result = workspaces::session(db, &s.actor)?;
        result.insert("local".into(), serde_json::to_value(&s.client)?);
        let mut capabilities = json!({
            "models": config.listed_models(), "sites": config.sites, "anySite": config.sites.is_empty(),
            "saveFolders": config.save_folders, "folders": config.folders.keys().collect::<Vec<_>>(),
            "localTools": !config.tool_addresses().is_empty(),
            "meaningSearch": crew_core::recall::model(config).is_some(),
            "pictureModels": crew_core::pictures::models(config),
            // Whether what needs the person's own computer is there.
            "desk": config.at_desk(&s.actor),
        });
        add_offers(config, &mut capabilities);
        result.insert("capabilities".into(), capabilities);
        result.insert("archive".into(), exports::status(db, &s.actor, now())?);
        // Through a server's door the window belongs to a sign-in, not to a process on this computer.
        if let Some(Extension(visit)) = visit {
            result.insert("server".into(), json!({"name": visit.server, "owner": visit.owner}));
            result.insert("local".into(), json!({"id": visit.session, "epoch": visit.session, "port": null}));
        }
        Ok(Json(result.into()))
    });
    session.await
}

async fn sessions(State(state): State<CrewState>) -> Reply<Json<Vec<Value>>> {
    state.read(|db, s| local_sessions::listing(db, &s.actor, s.client.id).map(Json)).await
}

async fn sign_out(State(state): State<CrewState>, Body(request): Body<local_sessions::End>) -> Reply {
    state.write(move |db, s| local_sessions::end(db, &s.actor, s.client.id, &request).map(Json)).await
}

async fn removal_preview(State(state): State<CrewState>) -> Reply {
    state.read(|db, s| account_removal::preview(db, &s.actor).map(Json)).await
}

async fn remove_account(State(state): State<CrewState>, Body(request): Body<Confirmation>) -> Reply {
    let removed = state
        .write(move |db, s| {
            let removed = account_removal::remove(db, &s.store.config, &s.actor, &request)?;
            // Noted before the commit, so that a quit can't leave copies of what is being deleted.
            backup::forget_later(s.store.path(), &s.instance)?;
            #[cfg(feature = "desk")]
            s.hover.erase()?;
            // The folders and tool addresses chosen for agents are kept by address too.
            computer::forget(s.store.path(), &s.actor)?;
            Ok(Json(removed))
        })
        .await?;
    // Copies and free pages still hold what was just deleted. A new copy is made of what stays. This
    // comes first, because the rest goes over the network.
    let cleared = state
        .run(|s| {
            let db = s.store.path();
            backup::finish_forgetting(db)?;
            // On a server the person's notes folder goes too.
            if let (Host::Shared { .. }, Some(data)) = (&s.store.config.host, db.parent()) {
                crew_core::keep::server::drop_deleted(data)?;
            }
            backup::copy(db, backup::Kind::Daily).map(drop)
        })
        .await;
    // The account is gone, so are its sign-ins and keys.
    if let Some(hub) = state.store.config.apps.get() {
        hub.disconnect_all(&state.actor).await;
    }
    cleared?;
    Ok(removed)
}

/// Searches again, because a model program may have started or a choice may have changed since the last time.
async fn models(State(state): State<CrewState>) -> Reply {
    state.read(|_, _| Ok(())).await?;
    let config = &state.store.config;
    let searched = match state.providers.get() {
        Some(providers) => providers.refresh(config).await,
        None => false,
    };
    let models = config.listed_models();
    let mut found = if searched {
        let available: Vec<_> = models.iter().filter(|label| *label != model_status::LOCAL).collect();
        let status = if available.is_empty() { "none" } else { "ready" };
        json!({"status": status, "enabled": !available.is_empty(), "available": available, "missing": []})
    } else {
        model_status::check(&models, model_status::OLLAMA).await
    };
    found["models"] = json!(models);
    add_offers(config, &mut found);
    // Setup says "on this computer" only about a model its provider vouches for.
    let mut here = Vec::new();
    if let Some(providers) = state.providers.get() {
        for label in &models {
            let model = label.split_once(" · ").map_or(label.as_str(), |(_, model)| model);
            let Ok(provider) = Models::provider(&**providers, label) else { continue };
            if matches!(provider.model_on_device(model).await, Ok(true)) {
                here.push(label);
            }
        }
    }
    if !here.is_empty() {
        found["onDevice"] = json!(here);
    }
    Ok(Json(found))
}

async fn catalog(State(state): State<CrewState>) -> Reply<Json<&'static Value>> {
    state.read(|_, _| Ok(Json(&*CATALOG))).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewWorkspace {
    name: Text<1, 80>,
}

async fn create_workspace(State(state): State<CrewState>, Body(p): Body<NewWorkspace>) -> Reply {
    let create = move |db: &_, s: &super::Inner| {
        let id = workspaces::create_workspace(db, &s.store.config, &s.actor, &p.name)?;
        Ok(Json(json!({"id": id})))
    };
    state.write(create).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    accept: bool,
}

async fn answer_invite(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Answer>) -> Reply {
    let answer = move |db: &_, s: &super::Inner| {
        workspaces::answer_invite(db, &s.store.config, &s.actor, &wid, p.accept)?;
        Ok(Json(json!({"accepted": p.accept})))
    };
    state.write(answer).await
}

async fn export_status(State(state): State<CrewState>) -> Reply {
    state.read(|db, s| exports::status(db, &s.actor, now()).map(Json)).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportRequest {
    #[serde(default)]
    previous: Text<0, 32>,
}

async fn request_export(State(state): State<CrewState>, Body(p): Body<ExportRequest>) -> Reply {
    state.write(move |db, s| exports::request(db, &s.actor, &p.previous).map(Json)).await
}

async fn remove_export(State(state): State<CrewState>, Path(key): Path<String>) -> Reply {
    let remove = move |db: &_, s: &super::Inner| {
        exports::remove(db, &s.actor, &key)?;
        exports::status(db, &s.actor, now()).map(Json)
    };
    state.write(remove).await
}

async fn download_export(State(state): State<CrewState>, Path(key): Path<String>) -> Reply<Response> {
    let id = key.clone();
    let size = state.read(move |db, s| exports::downloadable(db, &s.actor, &id, now())).await?;
    // Every part checks the export again. One that was withdrawn breaks off the download.
    let parts = try_unfold(0, move |offset| {
        let (state, key) = (state.clone(), key.clone());
        async move {
            if offset >= size {
                return Ok(None);
            }
            let part = move |s: &super::Inner| exports::chunk(&s.store, &s.actor, &key, offset, exports::BLOCK);
            let part = state.run(part).await.map_err(|refusal| refusal.0)?.filter(|part| !part.is_empty());
            let part = part.ok_or_else(|| Error::new(404, "This export is unavailable."))?;
            let next = offset + part.len() as u64;
            Ok::<_, Error>(Some((part, next)))
        }
    });
    let headers = [
        (header::CONTENT_TYPE, "application/zip".to_string()),
        (header::CONTENT_LENGTH, size.to_string()),
        (header::CONTENT_DISPOSITION, "attachment; filename=\"local-data.zip\"".to_string()),
    ];
    Ok((headers, Bytes::from_stream(parts)).into_response())
}

/// Worker state never leaves the server.
pub(super) fn public(mut item: Value) -> Value {
    if item["kind"] == "job"
        && let Some(job) = item.as_object_mut()
    {
        job.shift_remove("claim");
        job.shift_remove("run");
    }
    item
}

/// Records as each feature presents them.
fn present(ctx: &Ctx, entries: &[Entry]) -> Result<Vec<Value>> {
    let mut items = entries.iter().map(Entry::view).collect();
    for hook in module::all().filter_map(|m| m.present) {
        hook(ctx, &mut items)?;
    }
    Ok(items.into_iter().map(public).collect())
}

/// An action's answer can be a run that has finished since it was first sent, so a run is shown as
/// the snapshot shows it.
fn answered(ctx: &Ctx, result: Value) -> Result<Value> {
    let id = result["id"].as_str().filter(|_| result["kind"] == "job");
    let Some(entry) = id.map(|id| ctx.load(id)).transpose()?.flatten() else { return Ok(result) };
    Ok(present(ctx, &[entry])?.into_iter().find(|item| item["id"] == result["id"]).unwrap_or(result))
}

fn account_revision(ctx: &Ctx) -> Result<i64> {
    Ok(ctx.db.query_row("SELECT revision FROM accounts WHERE address=?", [&ctx.actor], |r| r.get(0))?)
}

/// Everything the interface shows of one workspace.
fn snapshot(ctx: &Ctx) -> Result<Value> {
    let mut entries = ctx.everything()?;
    entries.extend(attention::notices(ctx, &entries)?);
    Ok(json!({
        "id": ctx.wid, "name": ctx.name, "revision": ctx.revision, "userRevision": account_revision(ctx)?,
        "role": ctx.role, "admin": ctx.admin, "inbox": attention::summary(ctx, &entries)?,
        "notch": notch::visible(ctx, &entries)?, "actor": ctx.actor, "entries": present(ctx, &entries)?,
        "members": workspaces::members(ctx)?, "invitations": workspaces::invitations(ctx)?,
        "member": settings::member(ctx)?, "personal": settings::personal(ctx)?, "workspace": settings::workspace(ctx)?,
        "resting": crew_core::keep::server::resting(ctx.db)?,
    }))
}

async fn state(State(state): State<CrewState>, Path(wid): Path<String>) -> Reply {
    state.view(wid, |ctx| snapshot(ctx).map(Json)).await
}

async fn revision(State(state): State<CrewState>, Path(wid): Path<String>) -> Reply {
    state.touch().await?;
    let listener = state.client.id;
    let revision = state.view(wid, move |ctx| {
        Ok(Json(json!({
            "workspace": ctx.revision, "user": account_revision(ctx)?,
            "archive": exports::status(ctx.db, &ctx.actor, now())?, "listener": listener,
        })))
    });
    revision.await
}

static REQUEST_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[a-zA-Z0-9-]{10,80}$").expect("request id"));

/// The record a request id already produced.
fn submitted(ctx: &Ctx, key: &str) -> Result<Option<String>> {
    let saved = "SELECT result FROM submissions WHERE workspace=? AND actor=? AND request_id=?";
    let saved = ctx.db.prepare_cached(saved)?.query_row(params![ctx.wid, ctx.actor, key], |r| r.get(0)).optional()?;
    Ok(saved)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirmations {
    requests: List<Line, 0, 100>,
}

/// Reconcile an ambiguous response without resubmitting any message.
async fn confirmations(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Confirmations>) -> Reply {
    let confirm = move |ctx: &Ctx| {
        let requested: HashSet<String> = p.requests.0.into_iter().map(Line::into_string).collect();
        valid(requested.iter().all(|key| REQUEST_ID.is_match(key)), "Invalid request ID.")?;
        let mut accepted = vec![];
        for key in requested {
            if let Some(id) = submitted(ctx, &key)?
                && let Some(job) = ctx.load(&id)?
                && ctx.visible(&job)?
                && job.kind == "job"
                && job.owner == ctx.actor
            {
                accepted.push(key);
            }
        }
        Ok(Json(json!({"accepted": accepted})))
    };
    state.view(wid, confirm).await
}

/// Actions whose `X-Request-Id` makes a repeated submission return the first result, and the kind
/// of record they create.
fn replayed(op: &str) -> Option<&'static str> {
    match op {
        "job.send" | "tool.review" | "mail.prepare" | "todo.delegate" | "todo.followup" => Some("job"),
        "agent.import" => Some("agentImport"),
        "room.assign" => Some("roomTask"),
        "todo.create" => Some("todo"),
        _ => None,
    }
}

/// Run a submission, or return what the same request id already produced.
fn once(ctx: &Ctx, op: &str, request_id: &str, run: impl FnOnce() -> Result<Value>) -> Result<Value> {
    let Some(kind) = replayed(op).filter(|_| !request_id.is_empty()) else { return run() };
    valid(REQUEST_ID.is_match(request_id), "Invalid request ID.")?;
    let key = if kind == "job" { request_id.to_string() } else { format!("{kind}/{request_id}") };
    if let Some(id) = submitted(ctx, &key)? {
        return Ok(ctx.own(&id, kind)?.view());
    }
    let result = run()?;
    ctx.db.execute(
        "INSERT INTO submissions VALUES(?,?,?,?)",
        params![ctx.wid, ctx.actor, key, result["id"].as_str()],
    )?;
    Ok(result)
}

async fn act(
    State(state): State<CrewState>,
    Path((wid, op)): Path<(String, String)>,
    headers: HeaderMap,
    Body(payload): Body<Map<String, Value>>,
) -> Reply {
    let request_id = headers.get("x-request-id").map(|id| String::from_utf8_lossy(id.as_bytes()).to_string());
    let act = move |ctx: &Ctx| {
        let result = once(ctx, &op, &request_id.unwrap_or_default(), || execute(ctx, &op, payload.into()))?;
        answered(ctx, result)
    };
    state.edit(wid, act).await.map(public).map(Json)
}

/// One record with its full text, which the snapshot can leave out.
async fn item(State(state): State<CrewState>, Path((wid, key)): Path<(String, String)>) -> Reply {
    let item = move |ctx: &Ctx| {
        let entry = ctx.find(&key)?;
        let full = entry.view();
        let shown = present(ctx, &[entry])?.into_iter().find(|item| item["id"] == full["id"]);
        let mut item = shown.unwrap_or_else(|| public(full.clone()));
        for field in ["text", "original"] {
            if let Some(value) = full.get(field) {
                item[field] = value.clone();
            }
        }
        Ok(Json(item))
    };
    state.view(wid, item).await
}

async fn org_history(State(state): State<CrewState>, Path(wid): Path<String>) -> Reply {
    state.view(wid, |ctx| org::history(ctx).map(Json)).await
}

async fn storage_usage(State(state): State<CrewState>, Path(wid): Path<String>) -> Reply {
    let database = state.store.path().to_path_buf();
    state.view(wid, move |ctx| storage::measure(ctx, &database).map(Json)).await
}

async fn export_workspace(State(state): State<CrewState>, Path(wid): Path<String>) -> Reply {
    let export = |ctx: &Ctx| {
        let mine: Vec<_> = ctx.everything()?.into_iter().filter(|item| item.owner == ctx.actor).collect();
        // Runs as the snapshot shows them, with the words of a locked note hidden, and secrets without
        // their sealed value. Other records are kept whole, because the snapshot leaves long text out.
        let records: Vec<_> = mine
            .iter()
            .zip(present(ctx, &mine)?)
            .map(|(entry, shown)| {
                let mut record = if matches!(entry.kind.as_str(), "job" | "secret") { shown } else { public(entry.view()) };
                outside::hide_key(&mut record);
                record
            })
            .collect();
        Ok(Json(json!({"workspace": ctx.name, "personal": settings::personal(ctx)?, "records": records})))
    };
    state.view(wid, export).await
}

/// What the server at an address says about itself, read after the person said yes to asking it.
async fn look_outside(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Card>) -> Reply {
    state.view(wid, |_| Ok(())).await?;
    let about = read_card(&state, &p).await?;
    Ok(Json(json!({
        "name": about.name, "description": about.description, "endpoint": about.endpoint, "wants": about.wants,
    })))
}

/// Reads what a server says about itself. The record gets one row when the request leaves and one
/// for how the read ended, and none when a check stopped it here.
async fn read_card(state: &CrewState, p: &Card) -> std::result::Result<outside::About, Refusal> {
    let url = json!(&*p.url);
    let act = Act { kind: "web read", destination: &p.url, arguments: Some(&url), ..Act::default() };
    let decision = if p.allow { "allowed by you" } else { "allowed when Mercury started" };
    let note = |outcome| state.store.write(|db| actions::append(db, &state.actor, &Act { decision, outcome, ..act }));
    let mut left = false;
    let about = outside::look(&state.store.config, p, || {
        note("started")?;
        left = true;
        Ok(())
    })
    .await;
    if left && let Err(error) = note(if about.is_ok() { "done" } else { "failed" }) {
        tracing::warn!("how a description was read was not recorded: {error}");
    }
    Ok(about?)
}

async fn add_outside(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Card>) -> Reply {
    let folder = state.view(wid.clone(), |ctx| Ok(data_folder(ctx))).await?;
    let mut card = outside::entry(read_card(&state, &p).await?, &p)?;
    let mut sealed = None;
    if card.get("method").is_some() {
        let (field, key) = outside::seal(&folder, &p.key, card["endpoint"].as_str().unwrap_or(""))?;
        card["keyField"] = field.as_str().into();
        card["key"] = key.as_str().into();
        sealed = Some((field, key));
    }
    let connect = move |ctx: &Ctx| {
        let known = ctx.all("outside")?.iter().any(|agent| agent.text("url") == &*p.url);
        valid(!known, "Already connected.")?;
        // The yes is recorded in the same write that makes it count.
        let endpoint = card["endpoint"].as_str().unwrap_or("").to_string();
        let name = card["name"].as_str().unwrap_or("").to_string();
        let act = Act { kind: "setting", agent: &name, destination: &endpoint, ..Act::default() };
        let act = Act { decision: "allowed by you", outcome: "may be sent messages", ..act };
        actions::append(ctx.db, &ctx.actor, &act)?;
        let mut view = ctx.create("outside", card, "private")?.view();
        outside::hide_key(&mut view);
        Ok(Json(view))
    };
    let added = state.edit(wid, connect).await;
    if added.is_err()
        && let Some((field, key)) = sealed
    {
        outside::forget(&field, &key);
    }
    added
}

/// Where the database is, which is where a sealed key belongs to.
fn data_folder(ctx: &Ctx) -> std::path::PathBuf {
    let database = std::path::Path::new(ctx.db.path().unwrap_or_default());
    database.parent().map(std::path::Path::to_path_buf).unwrap_or_default()
}

async fn ask_outside(
    State(state): State<CrewState>,
    Path((wid, key)): Path<(String, String)>,
    Body(p): Body<Message>,
) -> Reply {
    let id = key.clone();
    let (agent, folder) =
        state.view(wid.clone(), move |ctx| Ok((ctx.own(&id, "outside")?, data_folder(ctx)))).await?;
    let access = outside::access(&folder, &agent.view())?;
    let (store, actor) = (state.store.clone(), state.actor.clone());
    let (endpoint, name) = (agent.text("endpoint").to_string(), agent.text("name").to_string());
    let words = json!(&*p.prompt);
    let act = Act { kind: "send", agent: &name, destination: &endpoint, ..Act::default() };
    let note = |act: Act| store.write(|db| actions::append(db, &actor, &act));
    let mut left = false;
    let result = outside::ask(&state.store.config, &endpoint, &p, &access, || {
        note(Act { arguments: Some(&words), decision: "asked by you", outcome: "started", ..act })?;
        left = true;
        Ok(())
    })
    .await;
    if left {
        let outcome = if result.is_ok() { "done" } else { "failed or unknown" };
        if let Err(error) = note(Act { outcome, ..act }) {
            tracing::warn!("how a message ended was not recorded: {error}");
        }
    }
    let result = result?;
    let save = move |ctx: &Ctx| {
        ctx.own_at(&key, "outside", agent.version)?;
        let turn = json!({"agent": key, "prompt": p.prompt, "result": result});
        Ok(Json(ctx.create("outsideTurn", turn, "private")?.view()))
    };
    state.edit(wid, save).await
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crew_core::{Config, Store};

    use super::*;

    #[test]
    fn a_repeated_submission_returns_the_first_record() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("workspace.sqlite"), Arc::new(Config::default())).unwrap();
        let wid = store
            .write(|db| {
                workspaces::introduce(db, "owner@example.invalid")?;
                workspaces::create_workspace(db, &store.config, "owner@example.invalid", "Studio")
            })
            .unwrap();
        let send = |op: &str, kind: &'static str, id: &str| {
            store.edit(&wid, "owner@example.invalid", |ctx| {
                once(ctx, op, id, || Ok(ctx.create(kind, json!({"prompt": "/today"}), "private")?.view()))
            })
        };
        let count = |kind: &str| store.view(&wid, "owner@example.invalid", |ctx| Ok(ctx.all(kind)?.len())).unwrap();
        let first = send("job.send", "job", "client-event-123").unwrap();
        assert_eq!(send("job.send", "job", "client-event-123").unwrap()["id"], first["id"]);
        assert_eq!(count("job"), 1);
        // The same id for another kind of record is a separate submission.
        let todo = send("todo.create", "todo", "client-event-123").unwrap();
        assert_eq!(send("todo.create", "todo", "client-event-123").unwrap()["id"], todo["id"]);
        assert_eq!((count("todo"), count("job")), (1, 1));
        assert_eq!(send("job.send", "job", "short").unwrap_err().status, 422);
        // Without an id, or for any other action, every submission runs.
        send("job.send", "job", "").unwrap();
        send("agent.hire", "job", "client-event-123").unwrap();
        assert_eq!(count("job"), 3);
    }
}
