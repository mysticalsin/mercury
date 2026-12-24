//! Moving a workspace of this Mac to the company's server: what goes and what stays is named first,
//! it is copied, both sides count it, and only then the one here becomes read-only.

use axum::extract::{Path as Part, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use crew_core::keep::moving::{self, Counts};
use reqwest::Method;
use serde_json::{Value, json};

use super::sending::{ask, record};
use super::{Companies, look, may_contact, name, refuse, root};
use crate::AppState;
use crate::reply::{Answer, Fault};

type Result<T> = std::result::Result<T, Fault>;

fn fault(error: crew_core::Error) -> Fault {
    let status = axum::http::StatusCode::from_u16(error.status).unwrap_or(axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    Fault::new(status, error.message)
}

fn store(app: &AppState) -> Result<std::sync::Arc<crew_core::Store>> {
    let (store, _) = app.person.get().ok_or_else(|| refuse("No workspace is open."))?;
    Ok(store.clone())
}

async fn work<T: Send + 'static>(f: impl FnOnce() -> crew_core::Result<T> + Send + 'static) -> Result<T> {
    let done = tokio::task::spawn_blocking(f).await;
    done.map_err(|_| refuse("Mercury could not finish this because of an error of its own."))?.map_err(fault)
}

/// Copies the workspace and, once the server has as much of it as was sent, makes the one here
/// read-only. Sent again after a break, nothing is there twice.
pub async fn run(app: &AppState, companies: &Companies, id: &str, workspace: &str) -> Result<Counts> {
    let company = companies.find(id)?;
    let (kept, wid) = (store(app)?, workspace.to_string());
    let packed = work(move || moving::pack(&kept, &wid)).await?;
    let root = root(app);
    may_contact(&root, &company.address)?;
    look(&company.address).await?;
    record(&root, &company.address, &json!({"workspace": workspace, "counts": packed.counts}), "Moving a workspace")?;
    let answer = ask(companies, &company, Method::POST, "/api/moves/upload", Some(packed.data), "application/zip").await?;
    let arrived: Counts = serde_json::from_value(answer["counts"].clone()).unwrap_or_default();
    if arrived != packed.counts {
        return Err(refuse("The server does not have all of it, so nothing changed here. Try again."));
    }
    let (kept, wid, address) = (store(app)?, workspace.to_string(), company.address.clone());
    work(move || moving::mark(&kept, &wid, &address, &packed.was)).await?;
    Ok(arrived)
}

async fn plan(State(app): State<AppState>, Part((id, workspace)): Part<(String, String)>) -> Answer {
    let company = Companies::here().find(&id)?;
    let kept = store(&app)?;
    let plan = work(move || moving::plan(&kept, &workspace)).await?;
    let mut plan = json!(plan);
    plan["company"] = name(&company.address).into();
    Ok(Json(plan))
}

async fn start(State(app): State<AppState>, Part((id, workspace)): Part<(String, String)>) -> Answer {
    Ok(Json(json!({"counts": run(&app, &Companies::here(), &id, &workspace).await?})))
}

async fn back(State(app): State<AppState>, Part(workspace): Part<String>) -> Answer {
    let kept = store(&app)?;
    work(move || moving::back(&kept, &workspace)).await?;
    Ok(Json(json!({})))
}

async fn moved(State(app): State<AppState>) -> Answer {
    let Ok(kept) = store(&app) else { return Ok(Json(json!({"moved": []}))) };
    let away: Vec<Value> = work(move || moving::away(&kept)).await?;
    let away: Vec<Value> = away
        .into_iter()
        .map(|mut item| {
            item["name_of_company"] = name(item["address"].as_str().unwrap_or_default()).into();
            item
        })
        .collect();
    Ok(Json(json!({"moved": away})))
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/company/moved", get(moved))
        .route("/api/company/moved/{workspace}/back", post(back))
        .route("/api/company/{id}/move/{workspace}", get(plan).post(start))
}
