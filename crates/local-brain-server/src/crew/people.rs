//! The account, its workspaces and what a member sees in them.

use std::collections::HashSet;
use std::sync::LazyLock;

use axum::body::Body as Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use crew_core::account_removal::{self, Confirmation};
use crew_core::catalog::CATALOG;
use crew_core::fields::{Line, List, Text};
use crew_core::outside::{self, Card, Message};
use crew_core::{Ctx, Entry, Error, Result, attention, execute, exports, local_sessions, model_status, module, notch};
use crew_core::{now, org, settings, storage, valid, workspaces};
use futures::stream::try_unfold;
use regex::Regex;
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Body, CrewState, Reply};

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
        .route("/api/w/{wid}/outside/{key}", post(ask_outside))
}

async fn session(State(state): State<CrewState>) -> Reply {
    state.touch().await?;
    let actor = state.request_actor();
    let tid = state.request_tenant_id();
    let is_launch = crate::auth::current_principal().is_none_or(|p| p.is_launch_token);
    let session = state.run(move |s| {
        let store = s.tenant_pool.store_for_tenant(&tid).unwrap_or_else(|_| s.store.clone());
        let tenant_filter = (s.deployment_mode == workspace_core::tenant::DeploymentMode::SaasMultiTenant
            || tid != workspace_core::tenant::LOCAL_TENANT_ID)
            .then_some(tid.as_str());
        store.write(|db| {
            let config = &store.config;
            let mut result = workspaces::session_for_tenant(db, &actor, tenant_filter)?;
            if is_launch && actor == s.actor
                && let Some(user) = result.get_mut("user").and_then(Value::as_object_mut)
            {
                // Keep the control-plane account instance epoch across Pooled & Bridged tenant switches
                // so guard.rs never falsely emits HTTP 410 account-changed when switching into a Bridged DB.
                user.insert("instance".into(), json!(s.instance));
            }
            result.insert("local".into(), serde_json::to_value(&s.client)?);
            let capabilities = json!({
                "models": config.models(), "sites": config.sites, "anySite": config.sites.is_empty(),
                "saveFolders": config.save_folders(), "folders": config.folder_names(),
                "localTools": !config.tool_urls.is_empty(),
            });
            result.insert("capabilities".into(), capabilities);
            result.insert("archive".into(), exports::status(db, &actor, now())?);
            Ok(Json(result.into()))
        })
    });
    session.await
}

async fn sessions(State(state): State<CrewState>) -> Reply<Json<Vec<Value>>> {
    let actor = state.request_actor();
    state.read(move |db, s| local_sessions::listing(db, &actor, s.client.id).map(Json)).await
}

async fn sign_out(State(state): State<CrewState>, Body(request): Body<local_sessions::End>) -> Reply {
    let actor = state.request_actor();
    state.write(move |db, s| local_sessions::end(db, &actor, s.client.id, &request).map(Json)).await
}

async fn removal_preview(State(state): State<CrewState>) -> Reply {
    let actor = state.request_actor();
    state.read(move |db, _| account_removal::preview(db, &actor).map(Json)).await
}

async fn remove_account(State(state): State<CrewState>, Body(request): Body<Confirmation>) -> Reply {
    let actor = state.request_actor();
    state.write(move |db, s| account_removal::remove(db, &s.store.config, &actor, &request).map(Json)).await
}

async fn models(State(state): State<CrewState>) -> Reply {
    state.read(|_, _| Ok(())).await?;
    Ok(Json(model_status::check(&state.store.config.models(), model_status::OLLAMA).await))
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
    let actor = state.request_actor();
    let tid = state.request_tenant_id();
    let trace = state.request_trace_id();
    let auth_method = state.request_auth_method();
    state
        .run(move |s| {
            let store = s.tenant_pool.store_for_tenant(&tid).unwrap_or_else(|_| s.store.clone());
            let id = store.write(|db| workspaces::create_workspace_for_tenant(db, &store.config, &actor, &tid, &p.name))?;
            crew_core::tenancy::record_audit_best_effort(
                &s.store,
                crew_core::tenancy::AuditEventInput {
                    tenant_id: &tid,
                    trace_id: &trace,
                    workspace_id: &id,
                    caller_id: &actor,
                    subject_id: &actor,
                    auth_method: &auth_method,
                    action: "workspace.create",
                    resource_kind: "workspace",
                    resource_id: &id,
                    decision: "ALLOW",
                    detail: json!({ "name": &*p.name }),
                },
            );
            Ok(Json(json!({"id": id})))
        })
        .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    accept: bool,
}

async fn answer_invite(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Answer>) -> Reply {
    let actor = state.request_actor();
    let tid = state.request_tenant_id();
    let trace = state.request_trace_id();
    let auth_method = state.request_auth_method();
    state
        .run(move |s| {
            let store = s.tenant_pool.store_for_tenant(&tid).unwrap_or_else(|_| s.store.clone());
            store.write(|db| workspaces::answer_invite(db, &store.config, &actor, &wid, p.accept))?;
            crew_core::tenancy::record_audit_best_effort(
                &s.store,
                crew_core::tenancy::AuditEventInput {
                    tenant_id: &tid,
                    trace_id: &trace,
                    workspace_id: &wid,
                    caller_id: &actor,
                    subject_id: &actor,
                    auth_method: &auth_method,
                    action: "workspace.invite.answer",
                    resource_kind: "workspace",
                    resource_id: &wid,
                    decision: "ALLOW",
                    detail: json!({ "accepted": p.accept }),
                },
            );
            Ok(Json(json!({"accepted": p.accept})))
        })
        .await
}

async fn export_status(State(state): State<CrewState>) -> Reply {
    let actor = state.request_actor();
    state.read(move |db, _| exports::status(db, &actor, now()).map(Json)).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportRequest {
    #[serde(default)]
    previous: Text<0, 32>,
}

async fn request_export(State(state): State<CrewState>, Body(p): Body<ExportRequest>) -> Reply {
    let actor = state.request_actor();
    let tid = state.request_tenant_id();
    let trace = state.request_trace_id();
    let auth_method = state.request_auth_method();
    state
        .write(move |db, _| {
            let out = exports::request(db, &actor, &p.previous)?;
            let _ = crew_core::tenancy::record_audit_event(
                db,
                crew_core::tenancy::AuditEventInput {
                    tenant_id: &tid,
                    trace_id: &trace,
                    workspace_id: "",
                    caller_id: &actor,
                    subject_id: &actor,
                    auth_method: &auth_method,
                    action: "export.request",
                    resource_kind: "personal_export",
                    resource_id: out["id"].as_str().unwrap_or(""),
                    decision: "ALLOW",
                    detail: json!({}),
                },
            );
            Ok(Json(out))
        })
        .await
}

async fn remove_export(State(state): State<CrewState>, Path(key): Path<String>) -> Reply {
    let actor = state.request_actor();
    let remove = move |db: &_, _s: &super::Inner| {
        exports::remove(db, &actor, &key)?;
        exports::status(db, &actor, now()).map(Json)
    };
    state.write(remove).await
}

async fn download_export(State(state): State<CrewState>, Path(key): Path<String>) -> Reply<Response> {
    let actor = state.request_actor();
    let tid = state.request_tenant_id();
    let trace = state.request_trace_id();
    let auth_method = state.request_auth_method();
    let id = key.clone();
    let actor_check = actor.clone();
    let size = state.read(move |db, _| exports::downloadable(db, &actor_check, &id, now())).await?;
    let store_audit = state.store.clone();
    let key_audit = key.clone();
    let actor_audit = actor.clone();
    tokio::task::spawn_blocking(move || {
        crew_core::tenancy::record_audit_best_effort(
            &store_audit,
            crew_core::tenancy::AuditEventInput {
                tenant_id: &tid,
                trace_id: &trace,
                workspace_id: "",
                caller_id: &actor_audit,
                subject_id: &actor_audit,
                auth_method: &auth_method,
                action: "export.download",
                resource_kind: "personal_export",
                resource_id: &key_audit,
                decision: "ALLOW",
                detail: json!({ "bytes": size }),
            },
        );
    });
    // Every part checks the export again. One that was withdrawn breaks off the download.
    let parts = try_unfold(0, move |offset| {
        let (state, key, actor) = (state.clone(), key.clone(), actor.clone());
        async move {
            if offset >= size {
                return Ok(None);
            }
            let part = move |s: &super::Inner| exports::chunk(&s.store, &actor, &key, offset, exports::BLOCK);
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

fn payload_digest(payload: &Map<String, Value>) -> String {
    let bytes = serde_json::to_vec(payload).unwrap_or_default();
    workspace_core::embed::sha256_hex(&bytes)
}

/// Run a submission, or return what the same request id already produced.
/// Returns `409 Conflict` if the same `X-Request-Id` is reused with a different `op` or payload (B10).
fn once(
    ctx: &Ctx,
    op: &str,
    request_id: &str,
    payload_hash: &str,
    run: impl FnOnce() -> Result<Value>,
) -> Result<Value> {
    let Some(kind) = replayed(op).filter(|_| !request_id.is_empty()) else { return run() };
    valid(REQUEST_ID.is_match(request_id), "Invalid request ID.")?;
    let key = if kind == "job" { request_id.to_string() } else { format!("{kind}/{request_id}") };
    if let Some(id) = submitted(ctx, &key)? {
        let guard_row: Option<(String, String)> = ctx
            .db
            .prepare_cached("SELECT op, payload_hash FROM submission_guards WHERE workspace=? AND actor=? AND request_id=?")?
            .query_row(params![ctx.wid, ctx.actor, key], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if let Some((prev_op, prev_hash)) = guard_row
            && (prev_op != op || prev_hash != payload_hash)
        {
            return Err(Error::new(
                409,
                "This X-Request-Id was already used for a different action or payload.",
            ));
        }
        return Ok(ctx.own(&id, kind)?.view());
    }
    let result = run()?;
    ctx.db.execute(
        "INSERT INTO submissions VALUES(?,?,?,?)",
        params![ctx.wid, ctx.actor, key, result["id"].as_str()],
    )?;
    ctx.db.execute(
        "INSERT OR REPLACE INTO submission_guards(workspace, actor, request_id, op, payload_hash, created) VALUES(?,?,?,?,?,?)",
        params![ctx.wid, ctx.actor, key, op, payload_hash, now()],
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
    let hash = payload_digest(&payload);
    let op_audit = op.clone();
    let wid_audit = wid.clone();
    let actor = state.request_actor();
    let tid = state.request_tenant_id();
    let trace = state.request_trace_id();
    let auth_method = state.request_auth_method();
    let act = move |ctx: &Ctx| {
        once(ctx, &op, &request_id.unwrap_or_default(), &hash, || execute(ctx, &op, payload.into()))
    };
    let res = state.edit(wid, act).await.map(public)?;
    if matches!(
        op_audit.as_str(),
        "people.invite"
            | "people.remove"
            | "people.role"
            | "job.decide"
            | "tool.review"
            | "workspace.delete"
            | "workspace.rename"
            | "agent.hire"
            | "agent.archive"
    ) {
        let store = state.store.clone();
        let resource_id = res["id"].as_str().unwrap_or(&wid_audit).to_string();
        tokio::task::spawn_blocking(move || {
            crew_core::tenancy::record_audit_best_effort(
                &store,
                crew_core::tenancy::AuditEventInput {
                    tenant_id: &tid,
                    trace_id: &trace,
                    workspace_id: &wid_audit,
                    caller_id: &actor,
                    subject_id: &actor,
                    auth_method: &auth_method,
                    action: &format!("action.{op_audit}"),
                    resource_kind: "workspace_action",
                    resource_id: &resource_id,
                    decision: "ALLOW",
                    detail: json!({ "op": op_audit }),
                },
            );
        });
    }
    Ok(Json(res))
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
        let mine = ctx.everything()?.into_iter().filter(|item| item.owner == ctx.actor);
        let records: Vec<_> = mine.map(|item| public(item.view())).collect();
        Ok(Json(json!({"workspace": ctx.name, "personal": settings::personal(ctx)?, "records": records})))
    };
    state.view(wid, export).await
}

async fn add_outside(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Card>) -> Reply {
    state.view(wid.clone(), |_| Ok(())).await?;
    let card = outside::load_card(&state.store.config, &p).await?;
    let connect = move |ctx: &Ctx| {
        let known = ctx.all("outside")?.iter().any(|agent| agent.text("url") == &*p.url);
        valid(!known, "Already connected.")?;
        Ok(Json(ctx.create("outside", card, "private")?.view()))
    };
    state.edit(wid, connect).await
}

async fn ask_outside(
    State(state): State<CrewState>,
    Path((wid, key)): Path<(String, String)>,
    Body(p): Body<Message>,
) -> Reply {
    let id = key.clone();
    let agent = state.view(wid.clone(), move |ctx| ctx.own(&id, "outside")).await?;
    let result = outside::ask(&state.store.config, agent.text("endpoint"), &p).await?;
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
        let send = |op: &str, kind: &'static str, id: &str, hash: &str| {
            store.edit(&wid, "owner@example.invalid", |ctx| {
                once(ctx, op, id, hash, || Ok(ctx.create(kind, json!({"prompt": "/today"}), "private")?.view()))
            })
        };
        let count = |kind: &str| store.view(&wid, "owner@example.invalid", |ctx| Ok(ctx.all(kind)?.len())).unwrap();
        let first = send("job.send", "job", "client-event-123", "hash-a").unwrap();
        assert_eq!(send("job.send", "job", "client-event-123", "hash-a").unwrap()["id"], first["id"]);
        assert_eq!(count("job"), 1);
        // B10: Reusing the same X-Request-Id with a different op or payload returns 409 Conflict.
        assert_eq!(send("job.send", "job", "client-event-123", "hash-different").unwrap_err().status, 409);
        assert_eq!(send("mail.prepare", "job", "client-event-123", "hash-a").unwrap_err().status, 409);
        // The same id for another kind of record is a separate submission.
        let todo = send("todo.create", "todo", "client-event-123", "hash-todo").unwrap();
        assert_eq!(send("todo.create", "todo", "client-event-123", "hash-todo").unwrap()["id"], todo["id"]);
        assert_eq!((count("todo"), count("job")), (1, 1));
        assert_eq!(send("job.send", "job", "short", "hash-a").unwrap_err().status, 422);
        // Without an id, or for any other action, every submission runs.
        send("job.send", "job", "", "hash-a").unwrap();
        send("agent.hire", "job", "client-event-123", "hash-a").unwrap();
        assert_eq!(count("job"), 3);
    }
}
