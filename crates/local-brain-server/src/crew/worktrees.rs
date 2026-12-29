//! Local-desk HTTP API for parallel Git Worktrees, live structured Diffs, streaming Terminal
//! runs, explicit Revert/Commit gates, and BYOS CLI launch (`/api/w/{wid}/worktrees*`).
//!
//! Security boundary (fail-closed):
//! - Requires authenticated workspace membership (`state.view`).
//! - Strictly restricted to local desk mode (`tid == LOCAL_TENANT_ID && at_desk && !on_server`).
//! - Only operates on repositories explicitly registered in `config.folders` AND allowed by
//!   enterprise `Policy::folder`.
//! - Every mutating or command-executing operation writes a tamper-evident Action Record receipt.

use std::fs;
use std::path::{Path, PathBuf};

use axum::extract::{Path as AxumPath, State};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use crew_core::actions::{self, Act};
use crew_core::worktrees::{
    WorktreeInfo, commit_worktree, create_worktree, detected_clis, diff_worktree, ensure_git_repo,
    list_worktrees, remove_worktree, revert_file,
};
use crew_core::{Error, Result};
use guard::policy::Policy;
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::tenant::LOCAL_TENANT_ID;
use workspace_core::{ContextPackRequest, inspect_repo};

use super::{Body, CrewState, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/w/{wid}/worktrees", get(list_all).post(create_one))
        .route("/api/w/{wid}/worktrees/{id}", delete(delete_one))
        .route("/api/w/{wid}/worktrees/{id}/diff", get(show_diff))
        .route("/api/w/{wid}/worktrees/{id}/terminal", get(show_terminal))
        .route("/api/w/{wid}/worktrees/{id}/run", post(run_command))
        .route("/api/w/{wid}/worktrees/{id}/stop", post(stop_command))
        .route("/api/w/{wid}/worktrees/{id}/revert", post(revert_one))
        .route("/api/w/{wid}/worktrees/{id}/commit", post(commit_one))
}

fn ensure_local_desk(state: &CrewState, tid: &str, actor: &str) -> Result<()> {
    if tid != LOCAL_TENANT_ID || guard::policy::on_server() || !state.store.config.at_desk(actor) {
        return Err(Error::new(
            403,
            "Parallel git worktrees are only available on this Mac in local desk mode.",
        ));
    }
    Ok(())
}

fn approved_git_repos(state: &CrewState) -> Vec<(String, PathBuf)> {
    let policy = Policy::current(state.store.config.root().as_deref());
    let mut out = Vec::new();
    for (name, path) in &state.store.config.folders {
        if policy.folder(path).is_err() {
            continue;
        }
        if let Ok(canon) = ensure_git_repo(path) {
            out.push((name.clone(), canon));
        }
    }
    out
}

fn resolve_approved_repo(state: &CrewState, requested: &str) -> Result<(String, PathBuf)> {
    let req = requested.trim();
    if req.is_empty() {
        return Err(Error::new(400, "Choose an approved repository."));
    }
    let approved = approved_git_repos(state);
    if let Some(found) = approved.iter().find(|(name, _)| name == req) {
        return Ok(found.clone());
    }
    let req_canon = fs::canonicalize(req).ok();
    if let Some(ref c) = req_canon
        && let Some(found) = approved.iter().find(|(_, path)| path == c)
    {
        return Ok(found.clone());
    }
    Err(Error::new(
        403,
        "Repository is not in this workspace's approved local folders.",
    ))
}

fn find_approved_worktree(state: &CrewState, id: &str) -> Result<(PathBuf, WorktreeInfo)> {
    for (_, repo_root) in approved_git_repos(state) {
        if let Ok(list) = list_worktrees(&repo_root)
            && let Some(wt) = list.into_iter().find(|w| w.id == id)
        {
            return Ok((repo_root, wt));
        }
    }
    Err(Error::new(404, "Worktree was not found in approved local repositories."))
}

async fn find_approved_worktree_async(state: &CrewState, id: String) -> Result<(PathBuf, WorktreeInfo)> {
    let state_clone = state.clone();
    tokio::task::spawn_blocking(move || find_approved_worktree(&state_clone, &id))
        .await
        .map_err(|e| Error::new(500, format!("Worktree lookup task failed: {e}")))?
}

fn is_on_device_only(state: &CrewState) -> bool {
    let root = state.store.config.root();
    guard::policy::on_device_only(root.as_deref())
}

async fn audit_worktree(
    state: &CrewState,
    actor: &str,
    wid: &str,
    kind: &str,
    destination: &str,
    mut arguments: Value,
    outcome: &str,
) {
    let store = state.store.clone();
    let actor = actor.to_string();
    if let Some(obj) = arguments.as_object_mut() {
        obj.insert("workspace".into(), json!(wid));
    }
    let kind = kind.to_string();
    let destination = destination.to_string();
    let outcome = outcome.to_string();
    let res = tokio::task::spawn_blocking(move || {
        store.write(move |db| {
            actions::append(
                db,
                &actor,
                &Act {
                    kind: &kind,
                    agent: "Worktree",
                    destination: &destination,
                    arguments: Some(&arguments),
                    decision: "approved",
                    outcome: &outcome,
                    ..Act::default()
                },
            )
        })
    })
    .await;
    match res {
        Ok(Ok(())) => {}
        Ok(Err(e)) => tracing::warn!("worktree audit write failed: {}", e.message),
        Err(e) => tracing::warn!("worktree audit task failed: {e}"),
    }
}

async fn list_all(State(state): State<CrewState>, AxumPath(wid): AxumPath<String>) -> Reply<Json<Value>> {
    let tid = state.request_tenant_id();
    let actor = state.request_actor();
    // Authorize workspace membership first (outsiders get 403/404).
    state.view(wid, |_| Ok(())).await?;
    ensure_local_desk(&state, &tid, &actor)?;

    let state_clone = state.clone();
    let payload = tokio::task::spawn_blocking(move || {
        let on_device = is_on_device_only(&state_clone);
        let approved = approved_git_repos(&state_clone);
        let mut repos_json = Vec::new();
        let mut worktrees_json = Vec::new();
        for (name, root) in approved {
            let snap = inspect_repo(&root);
            let branch = snap.as_ref().map(|r| r.branch.clone()).unwrap_or_else(|| "main".into());
            let head_sha = snap
                .as_ref()
                .and_then(|r| r.recent_commits.first())
                .map(|c| c.sha.clone())
                .unwrap_or_default();
            let dirty = snap.as_ref().map_or(0, |r| r.dirty_files.len());
            repos_json.push(json!({
                "name": name,
                "path": root.to_string_lossy(),
                "branch": branch,
                "headSha": head_sha,
                "dirtyCount": dirty,
            }));
            if let Ok(list) = list_worktrees(&root) {
                for wt in list {
                    let term = state_clone.worktrees.snapshot(&wt.id);
                    let mut val = json!(wt);
                    if let Some(obj) = val.as_object_mut() {
                        obj.insert("repoLabel".into(), json!(name));
                        obj.insert("running".into(), json!(term.running));
                        obj.insert("lastExitCode".into(), json!(term.exit_code));
                    }
                    worktrees_json.push(val);
                }
            }
        }
        let clis: Vec<Value> = detected_clis()
            .into_iter()
            .map(|cli| {
                let blocked = on_device && crew_core::worktrees::is_cloud_cli_program(&cli.command);
                json!({
                    "id": cli.id,
                    "command": cli.command,
                    "available": cli.available && !blocked,
                    "installed": cli.available,
                    "blockedByPolicy": blocked,
                    "path": cli.path,
                })
            })
            .collect();
        json!({
            "available": true,
            "onDeviceOnly": on_device,
            "repos": repos_json,
            "worktrees": worktrees_json,
            "clis": clis,
        })
    })
    .await
    .map_err(|e| Error::new(500, format!("Could not inspect worktrees: {e}")))?;

    Ok(Json(payload))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateWorktreeBody {
    repo: String,
    branch: String,
    #[serde(default)]
    base_ref: Option<String>,
    #[serde(default)]
    context_query: Option<String>,
}

async fn create_one(
    State(state): State<CrewState>,
    AxumPath(wid): AxumPath<String>,
    Body(body): Body<CreateWorktreeBody>,
) -> Reply<Json<Value>> {
    let tid = state.request_tenant_id();
    let actor = state.request_actor();
    state.view(wid.clone(), |_| Ok(())).await?;
    ensure_local_desk(&state, &tid, &actor)?;

    let state_for_repo = state.clone();
    let requested_repo = body.repo.clone();
    let (repo_label, repo_root) = tokio::task::spawn_blocking(move || resolve_approved_repo(&state_for_repo, &requested_repo))
        .await
        .map_err(|e| Error::new(500, format!("Repo lookup task failed: {e}")))??;
    let branch = body.branch.clone();
    let base_ref = body.base_ref.clone();
    let context_query = body
        .context_query
        .map(|q| q.trim().to_string())
        .filter(|q| !q.is_empty());
    let vault = context_query.as_ref().and_then(|_| state.store.config.open_vault());

    let repo_for_task = repo_root.clone();
    let wt = tokio::task::spawn_blocking(move || {
        let context_prompt = context_query.as_deref().and_then(|q| {
            let v = vault.as_ref()?;
            let repos: Vec<_> = inspect_repo(&repo_for_task).into_iter().collect();
            let pack = v.for_assistants().context_pack_with_repos(
                ContextPackRequest {
                    query: q.chars().take(4_000).collect(),
                    token_budget: 3_000,
                    max_items: 12,
                    domain: Some("engineering".into()),
                    format: "markdown".into(),
                    include_graph: true,
                },
                &repos,
            );
            Some(pack.formatted_prompt)
        });
        create_worktree(&repo_for_task, &branch, base_ref.as_deref(), context_prompt.as_deref())
    })
    .await
    .map_err(|e| Error::new(500, format!("Worktree task failed: {e}")))??;

    audit_worktree(
        &state,
        &actor,
        &wid,
        "worktree.create",
        &format!("{repo_label}:{}", wt.branch),
        json!({"repo": repo_label, "branch": wt.branch, "worktreeId": wt.id}),
        "done",
    )
    .await;

    Ok(Json(json!({ "ok": true, "worktree": wt })))
}

async fn show_diff(
    State(state): State<CrewState>,
    AxumPath((wid, id)): AxumPath<(String, String)>,
) -> Reply<Json<Value>> {
    let tid = state.request_tenant_id();
    let actor = state.request_actor();
    state.view(wid, |_| Ok(())).await?;
    ensure_local_desk(&state, &tid, &actor)?;

    let (_, wt) = find_approved_worktree_async(&state, id).await?;
    let path = PathBuf::from(&wt.path);
    let diff = tokio::task::spawn_blocking(move || diff_worktree(&path))
        .await
        .map_err(|e| Error::new(500, format!("Diff task failed: {e}")))??;
    Ok(Json(json!(diff)))
}

async fn show_terminal(
    State(state): State<CrewState>,
    AxumPath((wid, id)): AxumPath<(String, String)>,
) -> Reply<Json<Value>> {
    let tid = state.request_tenant_id();
    let actor = state.request_actor();
    state.view(wid, |_| Ok(())).await?;
    ensure_local_desk(&state, &tid, &actor)?;

    let (_, wt) = find_approved_worktree_async(&state, id).await?;
    Ok(Json(json!(state.worktrees.snapshot(&wt.id))))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RunBody {
    program: String,
    #[serde(default)]
    args: Vec<String>,
}

async fn run_command(
    State(state): State<CrewState>,
    AxumPath((wid, id)): AxumPath<(String, String)>,
    Body(body): Body<RunBody>,
) -> Reply<Json<Value>> {
    let tid = state.request_tenant_id();
    let actor = state.request_actor();
    state.view(wid.clone(), |_| Ok(())).await?;
    ensure_local_desk(&state, &tid, &actor)?;

    let (_, wt) = find_approved_worktree_async(&state, id).await?;
    let allow_cloud_cli = !is_on_device_only(&state);
    let snap = state
        .worktrees
        .start_with_policy(&wt.id, Path::new(&wt.path), &body.program, &body.args, allow_cloud_cli)
        .await?;

    audit_worktree(
        &state,
        &actor,
        &wid,
        "worktree.run",
        &format!("{}:{}", wt.branch, body.program),
        json!({"worktreeId": wt.id, "program": body.program, "args": body.args}),
        "done",
    )
    .await;

    Ok(Json(json!({ "ok": true, "terminal": snap })))
}

async fn stop_command(
    State(state): State<CrewState>,
    AxumPath((wid, id)): AxumPath<(String, String)>,
) -> Reply<Json<Value>> {
    let tid = state.request_tenant_id();
    let actor = state.request_actor();
    state.view(wid, |_| Ok(())).await?;
    ensure_local_desk(&state, &tid, &actor)?;

    let (_, wt) = find_approved_worktree_async(&state, id).await?;
    let stopped = state.worktrees.stop(&wt.id);
    Ok(Json(json!({ "ok": true, "stopped": stopped, "terminal": state.worktrees.snapshot(&wt.id) })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RevertBody {
    path: String,
}

async fn revert_one(
    State(state): State<CrewState>,
    AxumPath((wid, id)): AxumPath<(String, String)>,
    Body(body): Body<RevertBody>,
) -> Reply<Json<Value>> {
    let tid = state.request_tenant_id();
    let actor = state.request_actor();
    state.view(wid.clone(), |_| Ok(())).await?;
    ensure_local_desk(&state, &tid, &actor)?;

    let (_, wt) = find_approved_worktree_async(&state, id).await?;
    let wt_path = PathBuf::from(&wt.path);
    let rel = body.path.clone();
    tokio::task::spawn_blocking(move || revert_file(&wt_path, &rel))
        .await
        .map_err(|e| Error::new(500, format!("Revert task failed: {e}")))??;

    audit_worktree(
        &state,
        &actor,
        &wid,
        "worktree.revert",
        &format!("{}:{}", wt.branch, body.path),
        json!({"worktreeId": wt.id, "path": body.path}),
        "done",
    )
    .await;

    Ok(Json(json!({ "ok": true, "reverted": body.path })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommitBody {
    message: String,
    #[serde(default)]
    files: Vec<String>,
}

async fn commit_one(
    State(state): State<CrewState>,
    AxumPath((wid, id)): AxumPath<(String, String)>,
    Body(body): Body<CommitBody>,
) -> Reply<Json<Value>> {
    let tid = state.request_tenant_id();
    let actor = state.request_actor();
    state.view(wid.clone(), |_| Ok(())).await?;
    ensure_local_desk(&state, &tid, &actor)?;

    let (_, wt) = find_approved_worktree_async(&state, id).await?;
    let wt_path = PathBuf::from(&wt.path);
    let msg = body.message.clone();
    let files = body.files.clone();
    let receipt = tokio::task::spawn_blocking(move || commit_worktree(&wt_path, &msg, &files))
        .await
        .map_err(|e| Error::new(500, format!("Commit task failed: {e}")))??;

    audit_worktree(
        &state,
        &actor,
        &wid,
        "worktree.commit",
        &format!("{}:{}", receipt.branch, receipt.sha),
        json!({"worktreeId": wt.id, "sha": receipt.sha, "filesCommitted": receipt.files_committed}),
        "done",
    )
    .await;

    Ok(Json(json!({ "ok": true, "receipt": receipt })))
}

async fn delete_one(
    State(state): State<CrewState>,
    AxumPath((wid, id)): AxumPath<(String, String)>,
) -> Reply<Json<Value>> {
    let tid = state.request_tenant_id();
    let actor = state.request_actor();
    state.view(wid.clone(), |_| Ok(())).await?;
    ensure_local_desk(&state, &tid, &actor)?;

    let (repo_root, wt) = find_approved_worktree_async(&state, id.clone()).await?;
    if !wt.is_managed {
        return Err(Error::new(
            403,
            "Only Mercury-managed worktrees inside .mercury-worktrees/ can be removed.",
        )
        .into());
    }
    state.worktrees.remove(&wt.id);
    let wt_path = PathBuf::from(&wt.path);
    tokio::task::spawn_blocking(move || remove_worktree(&repo_root, &wt_path, true))
        .await
        .map_err(|e| Error::new(500, format!("Remove task failed: {e}")))??;

    audit_worktree(
        &state,
        &actor,
        &wid,
        "worktree.delete",
        &wt.branch,
        json!({"worktreeId": wt.id, "branch": wt.branch}),
        "done",
    )
    .await;

    Ok(Json(json!({ "ok": true, "deleted": id })))
}
