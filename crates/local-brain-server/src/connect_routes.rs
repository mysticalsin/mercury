//! Assistants outside Mercury: who has access, how they are set up, and the server they use.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Extension, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use crew_core::actions::{self, Act};
use mcp_server::clients::{self, Access, Client, Reach, Rights, Seat};
use mcp_server::connect::{connect_other, install_client_config, remove_client_config};
use mcp_server::{Company, handle_http_while, tools};
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::WorkspaceVault;
use workspace_core::privacy::{PrivacySettings, load_privacy_settings, save_privacy_settings};

use crate::AppState;
use crate::reply::{Answer, Fault, Reply};
use crate::shared_tools::Shared;

/// Room for a page of 2 MB once it is written as JSON.
pub(crate) const MCP_LIMIT: usize = 6 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/connect/install", post(install))
        .route("/api/connect/uninstall", post(uninstall))
        .route("/api/connect/clients", get(list).post(create))
        .route("/api/connect/clients/{id}", patch(change).delete(revoke))
        .route("/api/connect/tools", get(tool_list))
        .route("/api/connect/adding-only", post(adding_only))
        .route("/mcp", post(mcp).layer(DefaultBodyLimit::max(MCP_LIMIT)))
}

type App = State<AppState>;

#[derive(Deserialize)]
struct Named {
    client_id: String,
}

/// The settings of other programs on the machine, which a server leaves alone.
fn on_a_computer() -> Result<(), Fault> {
    guard::policy::never_on_a_server("Connecting a program on this computer")
        .map_err(|why| Fault::new(StatusCode::FORBIDDEN, why.message))
}

/// A row in the record before who may reach Mercury changes.
fn recorded(vault: &WorkspaceVault, kind: &str, name: &str, outcome: &str) -> Result<(), Fault> {
    let act = Act { kind, agent: name, destination: "outside tool access", outcome, ..Act::default() };
    actions::outside(vault.root(), &act).map_err(|error| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, error.message))
}

fn described(rights: &Rights) -> String {
    let access = match rights.access {
        Access::Read => "Read only",
        Access::Append => "Can add",
        Access::Full => "Can change",
    };
    let rooms = match rights.rooms.len() {
        0 => String::new(),
        1 => "1 room".into(),
        more => format!("{more} rooms"),
    };
    let covers = [(rights.notes, "My notes"), (rights.brain.is_some(), "Company Brain"), (!rooms.is_empty(), rooms.as_str())];
    let covers: Vec<&str> = covers.iter().filter(|c| c.0).map(|c| c.1).collect();
    let mut said = format!("{access}: {}", covers.join(" and "));
    if !rights.only.is_empty() {
        said += &format!(", only {} chosen", rights.only.len());
    }
    if let Some(ends) = &rights.ends {
        said += &format!(", until {ends}");
    }
    said
}

async fn install(State(app): App, Json(which): Json<Named>) -> Answer {
    let binary = app.binary_path.clone();
    app.work(move |v| {
        on_a_computer()?;
        recorded(v, "setting", &which.client_id, "set up to use Mercury")?;
        Ok(Json(json!(install_client_config(&which.client_id, &binary, &v.root().display().to_string(), None)?)))
    })
    .await
}

async fn uninstall(State(app): App, Json(which): Json<Named>) -> Answer {
    app.work(move |v| {
        on_a_computer()?;
        recorded(v, "disconnect", &which.client_id, "removed")?;
        Ok(Json(json!(remove_client_config(&which.client_id, &v.root().display().to_string(), None)?)))
    })
    .await
}

fn workspaces(company: Option<&Shared>) -> Result<Vec<Value>, Fault> {
    let listed = company.map_or_else(|| Ok(Vec::new()), Shared::workspaces);
    listed.map_err(|error| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, error.message))
}

/// The company Brain of one of the person's own workspaces, or none when no id is named.
fn reach(company: Option<&Shared>, workspace: &str) -> Result<Option<Reach>, Fault> {
    if workspace.is_empty() {
        return Ok(None);
    }
    let known = workspaces(company)?.iter().any(|w| w["id"] == workspace);
    let person = company.and_then(Shared::person).filter(|_| known);
    let person = person.ok_or_else(|| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, "Choose one of your workspaces."))?;
    Ok(Some(Reach { workspace: workspace.into(), person: person.into() }))
}

/// The named rooms of the person. A room the key already had keeps the day it was let in.
fn seats(company: Option<&Shared>, ids: &[String], earlier: &[Seat]) -> Result<Vec<Seat>, Fault> {
    let listed = rooms(company)?;
    let unknown = || Fault::new(StatusCode::UNPROCESSABLE_ENTITY, "Choose one of your rooms.");
    let mut seats: Vec<Seat> = Vec::new();
    for id in ids {
        if seats.iter().any(|seat| seat.room == *id) {
            continue;
        }
        let Some(room) = listed.iter().find(|room| room["id"] == id.as_str()) else {
            // Deleted or left since the key got it: it goes, and the rest can still be changed.
            if earlier.iter().any(|seat| seat.room == *id) {
                continue;
            }
            return Err(unknown());
        };
        let person = company.and_then(Shared::person).ok_or_else(unknown)?;
        let seat = earlier.iter().find(|seat| seat.room == *id).cloned().unwrap_or_else(|| Seat {
            workspace: room["workspace"].as_str().unwrap_or_default().into(),
            person: person.into(),
            room: id.clone(),
            since: crew_core::now(),
        });
        seats.push(seat);
    }
    Ok(seats)
}

fn rooms(company: Option<&Shared>) -> Result<Vec<Value>, Fault> {
    let listed = company.map_or_else(|| Ok(Vec::new()), Shared::rooms);
    listed.map_err(|error| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, error.message))
}

async fn list(State(app): App) -> Answer {
    let (company, url) = (app.company.clone(), format!("{}/mcp", app.public_url));
    app.work(move |v| {
        let (mut keys, rooms) = (clients::list(v)?, rooms(company.get())?);
        clients::name_chosen(v, &mut keys);
        // A room that was deleted or left is not counted.
        keys.iter_mut().for_each(|key| key.rooms.retain(|seat| rooms.iter().any(|room| room["id"] == seat.room.as_str())));
        let mut listed = json!({ "clients": keys, "workspaces": workspaces(company.get())?, "rooms": rooms, "url": url, "max": clients::MAX_KEYS });
        if guard::policy::on_server() {
            listed["addingOnly"] = load_privacy_settings(v.root()).mcp_safe_append_only.into();
        }
        Ok(Json(listed))
    })
    .await
}

#[derive(Deserialize)]
struct AddingOnly {
    on: bool,
}

/// On a server each person says for their own keys whether a tool may change what exists. A Mac has
/// the same switch among its privacy settings.
async fn adding_only(State(app): App, Json(asked): Json<AddingOnly>) -> Answer {
    app.work(move |v| {
        if !guard::policy::on_server() {
            return Err(Fault::new(StatusCode::FORBIDDEN, "Change this among the privacy settings."));
        }
        let outcome = if asked.on { "may only add" } else { "may change what exists" };
        recorded(v, "setting", "AI tools", outcome)?;
        let settings = PrivacySettings { mcp_safe_append_only: asked.on, ..load_privacy_settings(v.root()) };
        save_privacy_settings(v.root(), settings)?;
        Ok(Json(json!({ "addingOnly": asked.on })))
    })
    .await
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
struct New {
    name: String,
    /// Read only unless the person chose more.
    #[serde(default)]
    access: Access,
    #[serde(default = "yes")]
    notes: bool,
    /// The workspace whose Brain the key covers, or empty.
    #[serde(default)]
    brain: String,
    /// The rooms the key is let into.
    #[serde(default)]
    rooms: Vec<String>,
    /// The program the steps are for.
    #[serde(default)]
    program: String,
    /// The only notes it may see, or none for all.
    #[serde(default)]
    only: Vec<String>,
    /// When it ends, or empty for never.
    #[serde(default)]
    ends: String,
}

/// An end that is chosen now lies ahead.
fn ahead(ends: &str) -> Result<Option<String>, Fault> {
    if ends.is_empty() {
        return Ok(None);
    }
    if chrono::DateTime::parse_from_rfc3339(ends).is_ok_and(|at| at <= chrono::Utc::now()) {
        return Err(Fault::new(StatusCode::BAD_REQUEST, "That time has passed. Choose a later one."));
    }
    Ok(Some(ends.into()))
}

/// The programs the window can show the steps for.
const PROGRAMS: [&str; 6] = ["claude-code", "claude-desktop", "cursor", "codex", "windsurf", "vscode"];

/// The answer holds the token. It cannot be asked for again.
async fn create(State(app): App, Json(new): Json<New>) -> Reply {
    let (binary, url, company) = (app.binary_path.clone(), app.public_url.clone(), app.company.clone());
    let made = app
        .work(move |v| {
            let brain = reach(company.get(), &new.brain)?;
            let rights = Rights { access: new.access, notes: new.notes, brain, rooms: seats(company.get(), &new.rooms, &[])?, only: new.only, ends: ahead(&new.ends)? };
            // Any other word is kept as "other": it goes into the person's list of keys.
            let program = PROGRAMS.iter().find(|known| **known == new.program).copied().unwrap_or("other");
            clients::may_issue(v, &new.name, &rights)?;
            recorded(v, "setting", new.name.trim(), &format!("key added. {}", described(&rights)))?;
            let mut made = connect_other(v, program, &new.name, rights, &binary, &url)?;
            // A server runs nothing on a tool's own computer, and its folders are nobody's to know.
            if guard::policy::on_server() {
                made.stdio.clear();
            }
            Ok(made)
        })
        .await?;
    Ok((StatusCode::CREATED, [(header::CACHE_CONTROL, "no-store")], Json(json!(made))).into_response())
}

/// What is not named stays as it is.
#[derive(Deserialize)]
struct Change {
    access: Option<Access>,
    notes: Option<bool>,
    brain: Option<String>,
    rooms: Option<Vec<String>>,
    only: Option<Vec<String>>,
    ends: Option<String>,
}

fn known(vault: &WorkspaceVault, id: &str) -> Result<Client, Fault> {
    clients::list(vault)?.into_iter().find(|c| c.id == id).ok_or_else(|| Fault::missing("access"))
}

async fn change(State(app): App, Path(id): Path<String>, Json(to): Json<Change>) -> Answer {
    let company = app.company.clone();
    app.work(move |v| {
        let now = known(v, &id)?;
        let brain = match &to.brain {
            Some(workspace) => reach(company.get(), workspace)?,
            None => now.brain,
        };
        let rooms = match &to.rooms {
            Some(ids) => seats(company.get(), ids, &now.rooms)?,
            None => now.rooms,
        };
        let ends = match &to.ends {
            Some(ends) => ahead(ends)?,
            None => now.ends,
        };
        let rights = Rights { access: to.access.unwrap_or(now.access), notes: to.notes.unwrap_or(now.notes), brain, rooms, only: to.only.unwrap_or(now.only), ends };
        clients::may_set(&rights)?;
        recorded(v, "setting", &now.name, &format!("key changed. {}", described(&rights)))?;
        Ok(Json(json!({ "ok": true, "client": clients::set_rights(v, &id, rights)? })))
    })
    .await
}

async fn revoke(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| {
        let now = known(v, &id)?;
        recorded(v, "disconnect", &now.name, "key removed")?;
        clients::revoke(v, &id)?;
        Ok(Json(json!({ "ok": true, "deleted": id })))
    })
    .await
}

async fn tool_list() -> Answer {
    Ok(Json(json!({ "tools": tools::definitions(Access::Full) })))
}

/// Says whether the key a request came with still stands. A server gives one, because signing a
/// person out or switching them off ends their keys.
#[derive(Clone)]
pub(crate) struct Stands(pub Arc<dyn Fn() -> bool + Send + Sync>);

/// How often a key is looked at while its request is worked on.
const LOOKS: Duration = Duration::from_secs(1);

/// Raised when the request is over, answered or not: a caller that goes away drops it.
#[derive(Default)]
struct Over(Arc<AtomicBool>);

impl Drop for Over {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

async fn stands_now(stands: &Stands) -> bool {
    let stands = stands.clone();
    tokio::task::spawn_blocking(move || (stands.0)()).await.unwrap_or(false)
}

fn ended() -> Response {
    let why = "This key has ended. Make one in Mercury.";
    (StatusCode::UNAUTHORIZED, [(header::WWW_AUTHENTICATE, "Bearer")], why).into_response()
}

async fn mcp(State(app): App, stands: Option<Extension<Stands>>, headers: HeaderMap, body: Bytes) -> Result<Response, Fault> {
    let company = app.company.clone();
    let stands = stands.map_or_else(|| Stands(Arc::new(|| true)), |Extension(stands)| stands);
    let over = Over::default();
    let (stop, still) = (over.0.clone(), stands.clone());
    let asked = app.clone();
    let work = app.work(move |v| {
        let company = company.get().map(|c| c as &dyn Company);
        if mcp_server::writes(company, &body) {
            asked.room(body.len() as u64)?;
        }
        let header = |name: &str| headers.get(name)?.to_str().ok().map(str::to_string);
        let go = || !stop.load(Ordering::Relaxed) && (still.0)();
        Ok(handle_http_while(v, company, header, &body, &go))
    });
    tokio::pin!(work);
    let reply = loop {
        tokio::select! {
            done = &mut work => break done?,
            () = tokio::time::sleep(LOOKS) => if !stands_now(&stands).await { return Ok(ended()) },
        }
    };
    // Nothing is handed to a key that ended while the answer was made.
    if !stands_now(&stands).await {
        return Ok(ended());
    }
    let status = StatusCode::from_u16(reply.status).expect("a valid status");
    let wait = reply.body.as_ref().and_then(|body| body["error"]["data"]["retryAfterSeconds"].as_u64());
    let mut response = match reply.body {
        Some(body) => (status, Json(body)).into_response(),
        None => status.into_response(),
    };
    if status == StatusCode::UNAUTHORIZED {
        response.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    if let Some(wait) = wait {
        response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from(wait));
    }
    Ok(response)
}
