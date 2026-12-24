//! `/api/server` and `/api/door/*`: joining, signing in, devices and the people of a server.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, Method, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use crew_core::sign_in::{DEVICE_CODE_FOR, Joining, LINK_FOR, Person, Session, Signed, link_address};
use crew_core::{Error, Result, require, workspaces};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::Inner;
use super::checks::{changes, needs_proof, peer, refused};
use crate::crew::Body;

type Door = State<Arc<Inner>>;
type Answer = std::result::Result<Response, Response>;

pub(super) fn routes() -> Router<Arc<Inner>> {
    Router::new()
        .route("/api/server", get(server))
        .route("/api/door/link", post(link))
        .route("/api/door/join", post(join))
        .route("/api/door/sign-in", post(sign_in))
        .route("/api/door/device", post(device))
        .route("/api/door/sign-out", post(sign_out))
        .route("/api/door/confirm", post(confirm))
        .route("/api/door/password", post(password))
        .route("/api/door/devices", get(devices))
        .route("/api/door/devices/{id}/end", post(end_device))
        .route("/api/door/device-code", post(device_code))
        .route("/api/door/people/link", post(people_link))
        .route("/api/door/people", get(people))
        .route("/api/door/people/off", post(off))
        .route("/api/door/people/on", post(on))
        .route("/api/door/people/sign-out", post(sign_out_all))
}

fn said(error: Error) -> Response {
    refused(error.status, &error.message)
}

fn done(value: Value) -> Response {
    Json(value).into_response()
}

/// A JSON body as the rest of Mercury reads it.
async fn body<T: DeserializeOwned>(request: Request) -> std::result::Result<T, Response> {
    let read = <Body<T> as axum::extract::FromRequest<()>>::from_request(request, &()).await;
    read.map(|Body(value)| value).map_err(IntoResponse::into_response)
}

/// A request of somebody who is not signed in yet: only the app may send it.
async fn anyone<T: DeserializeOwned>(request: Request) -> std::result::Result<(T, HeaderMap, Option<SocketAddr>), Response> {
    changes(request.headers())?;
    let (headers, peer) = (request.headers().clone(), peer(&request));
    Ok((body(request).await?, headers, peer))
}

/// A request of somebody who is signed in, with their token.
async fn member<T: DeserializeOwned>(
    door: &Arc<Inner>,
    request: Request,
) -> std::result::Result<(Session, String, T, HeaderMap, Option<SocketAddr>), Response> {
    let (headers, peer) = (request.headers().clone(), peer(&request));
    let (session, token, _) = door.visitor(request.method(), &headers).await?;
    Ok((session, token, body(request).await?, headers, peer))
}

/// The same, for a step that needs a sign-in of the last ten minutes.
async fn fresh<T: DeserializeOwned>(
    door: &Arc<Inner>,
    request: Request,
    reason: &str,
) -> std::result::Result<(Session, String, T), Response> {
    let (session, token, value, ..) = member(door, request).await?;
    if !door.fresh(&session) {
        return Err(needs_proof(reason));
    }
    Ok((session, token, value))
}

fn owner(session: &Session) -> std::result::Result<(), Response> {
    match session.person.owner {
        true => Ok(()),
        false => Err(refused(403, "Only the owner of this server can do this.")),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

async fn server(State(door): Door) -> Answer {
    let owned = door.run(|door| door.accounts.has_owner()).await.map_err(said)?;
    let version = env!("CARGO_PKG_VERSION");
    Ok(done(json!({"name": door.host, "version": version, "features": [], "owned": owned})))
}

/// The invitations of an address that can still be accepted: workspace id and name.
fn invitations(door: &Inner, address: &str) -> Result<Vec<(String, String)>> {
    let session = door.store.read(|db| workspaces::session(db, address))?;
    let open = session["invitations"].as_array().into_iter().flatten();
    let text = |item: &Value, field: &str| item[field].as_str().unwrap_or("").to_string();
    Ok(open.filter(|item| item["expired"] == false).map(|item| (text(item, "id"), text(item, "name"))).collect())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Code {
    code: String,
}

async fn link(State(door): Door, request: Request) -> Answer {
    let (p, ..) = anyone::<Code>(request).await?;
    let found = door.run(move |door| {
        Ok(match door.accounts.link_for(&p.code, door.now())? {
            None => json!({"for": "owner"}),
            Some(person) => {
                let names: Vec<_> = invitations(door, &person.address)?.into_iter().map(|(_, name)| name).collect();
                json!({"for": "person", "address": person.address, "name": person.name, "workspaces": names})
            }
        })
    });
    found.await.map(done).map_err(said)
}

fn who(person: &Person) -> Value {
    json!({"address": person.address, "name": person.name, "owner": person.owner})
}

impl Inner {
    fn cookie(&self, token: &str, seconds: i64) -> String {
        let secure = if self.secure { "; Secure" } else { "" };
        format!("{}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={seconds}{secure}", self.cookie_name())
    }

    /// A new sign-in: the person, and the cookie or, for a program, the token.
    fn welcome(&self, signed: Signed, program: bool) -> Response {
        let mut answer = json!({"person": who(&signed.person)});
        if program {
            answer["token"] = signed.token.into();
            return done(answer);
        }
        let cookie = self.cookie(&signed.token, crew_core::sign_in::SESSION_FOR / 1000);
        ([(header::SET_COOKIE, cookie)], Json(answer)).into_response()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Join {
    code: String,
    #[serde(default)]
    address: String,
    #[serde(default)]
    name: String,
    password: String,
    #[serde(default)]
    device: String,
}

async fn join(State(door): Door, request: Request) -> Answer {
    let (p, ..) = anyone::<Join>(request).await?;
    let joined = door.run(move |door| {
        let joining = Joining { address: &p.address, name: &p.name, password: &p.password };
        let signed = door.accounts.use_code(&p.code, joining, &p.device, door.now())?;
        let address = &signed.person.address;
        for (workspace, _) in invitations(door, address)? {
            let config = &door.store.config;
            door.store.write(|db| workspaces::answer_invite(db, config, address, &workspace, true))?;
        }
        Ok(signed)
    });
    let signed = joined.await.map_err(said)?;
    // Every earlier session of this person has ended.
    door.sweep().await;
    Ok(door.welcome(signed, false))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignIn {
    address: String,
    password: String,
    #[serde(default)]
    device: String,
}

async fn sign_in(State(door): Door, request: Request) -> Answer {
    let (p, headers, peer) = anyone::<SignIn>(request).await?;
    let source = door.source(&headers, peer);
    let signed = door.run(move |door| {
        door.accounts.sign_in(&p.address, &p.password, source.as_deref(), &p.device, door.now())
    });
    Ok(door.welcome(signed.await.map_err(said)?, false))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Device {
    code: String,
    #[serde(default)]
    device: String,
    #[serde(default)]
    program: bool,
}

async fn device(State(door): Door, request: Request) -> Answer {
    let (p, ..) = anyone::<Device>(request).await?;
    let program = p.program;
    let signed = door.run(move |door| door.accounts.use_device_code(&p.code, &p.device, door.now()));
    Ok(door.welcome(signed.await.map_err(said)?, program))
}

async fn sign_out(State(door): Door, request: Request) -> Answer {
    let (session, _, Nothing {}, ..) = member(&door, request).await?;
    let ended = door.run(move |door| door.accounts.end_session(&session.person, &session.id, door.now()));
    ended.await.map_err(said)?;
    door.sweep().await;
    let cookie = door.cookie("", 0);
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({}))).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Password {
    password: String,
}

async fn confirm(State(door): Door, request: Request) -> Answer {
    let (_, token, p, headers, peer) = member::<Password>(&door, request).await?;
    let source = door.source(&headers, peer);
    let proven = door.run(move |door| door.accounts.confirm(&token, &p.password, source.as_deref(), door.now()));
    proven.await.map_err(said)?;
    Ok(done(json!({})))
}

async fn password(State(door): Door, request: Request) -> Answer {
    let (_, token, p) = fresh::<Password>(&door, request, "choose a new password").await?;
    let changed = door.run(move |door| door.accounts.set_password(&token, &p.password, door.now()));
    changed.await.map_err(said)?;
    door.sweep().await;
    Ok(done(json!({})))
}

async fn devices(State(door): Door, headers: HeaderMap) -> Answer {
    let (session, ..) = door.visitor(&Method::GET, &headers).await?;
    let listed = door.run(move |door| {
        let devices = door.accounts.sessions(&session.person.account, door.now())?;
        let shown = |d: crew_core::sign_in::Device| {
            let here = d.id == session.id;
            json!({"id": d.id, "name": d.name, "since": d.since, "used": d.used, "here": here})
        };
        Ok(Value::from(devices.into_iter().map(shown).collect::<Vec<_>>()))
    });
    listed.await.map(done).map_err(said)
}

async fn end_device(State(door): Door, Path(id): Path<String>, request: Request) -> Answer {
    let (session, _, Nothing {}, ..) = member(&door, request).await?;
    let ended = door.run(move |door| door.accounts.end_session(&session.person, &id, door.now()));
    ended.await.map_err(said)?;
    door.sweep().await;
    Ok(done(json!({})))
}

async fn device_code(State(door): Door, request: Request) -> Answer {
    let (_, token, Nothing {}) = fresh(&door, request, "connect another device").await?;
    let made = door.run(move |door| {
        let now = door.now();
        let code = door.accounts.device_code(&token, now)?;
        Ok(json!({"code": code, "until": now + DEVICE_CODE_FOR}))
    });
    made.await.map(done).map_err(said)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invited {
    address: String,
    #[serde(default)]
    workspace: String,
}

/// Whether this member may make a link for this address. The owner of the server may for anybody.
///
/// A link sets a password, and whoever holds it can use it. So an admin of a workspace, which anybody
/// can become by making one, gets links only for people who never had a password: never one that
/// would open an account that already holds somebody's notes.
fn may_link(door: &Inner, session: &Session, address: &str, workspace: &str) -> Result<()> {
    if session.person.owner {
        return Ok(());
    }
    let refusal = "Only an admin of the workspace can make a link for somebody invited or a member there.";
    door.store.view(workspace, &session.person.address, |ctx| {
        let invited = "SELECT 1 FROM invitations WHERE workspace=? AND address=?";
        let there = ctx.member(address)?.is_some()
            || crew_core::store::exists(ctx.db, invited, [&ctx.wid, &address.to_string()])?;
        require(ctx.admin && there, 403, refusal)
    })?;
    let owner = door.accounts.people(door.now())?.into_iter().any(|p| p.owner && p.address == address);
    let joined = owner || door.accounts.has_joined(address)?;
    require(!joined, 403, "This person has joined already. The owner of the server can make them a new link.")
}

async fn people_link(State(door): Door, request: Request) -> Answer {
    let (session, _, p) = fresh::<Invited>(&door, request, "make a link that sets a password").await?;
    let made = door.run(move |door| {
        let address = workspaces::address(&p.address)?;
        may_link(door, &session, &address, &p.workspace)?;
        let now = door.now();
        let code = door.accounts.link_code(&address, now)?;
        Ok(json!({"link": link_address(&door.address, &code)?, "until": now + LINK_FOR}))
    });
    made.await.map(done).map_err(said)
}

async fn people(State(door): Door, headers: HeaderMap) -> Answer {
    let (session, ..) = door.visitor(&Method::GET, &headers).await?;
    owner(&session)?;
    let listed = door.run(|door| door.accounts.people(door.now())).await.map_err(said)?;
    Ok(Json(listed).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Address {
    address: String,
}

/// A step of the server's owner on one person.
async fn on_person(
    door: Arc<Inner>,
    request: Request,
    reason: &str,
    step: impl FnOnce(&Inner, &str) -> Result<()> + Send + 'static,
) -> Answer {
    let (session, _, p, ..) = member::<Address>(&door, request).await?;
    // Before the question for a password, which would lead nowhere for anybody else.
    owner(&session)?;
    if !door.fresh(&session) {
        return Err(needs_proof(reason));
    }
    door.run(move |door| step(door, &p.address)).await.map_err(said)?;
    door.sweep().await;
    Ok(done(json!({})))
}

async fn off(State(door): Door, request: Request) -> Answer {
    on_person(door, request, "switch a person off", |door, address| door.accounts.disable(address, door.now())).await
}

async fn on(State(door): Door, request: Request) -> Answer {
    on_person(door, request, "switch a person on", |door, address| door.accounts.enable(address, door.now())).await
}

async fn sign_out_all(State(door): Door, request: Request) -> Answer {
    let reason = "sign a person out everywhere";
    on_person(door, request, reason, |door, address| door.accounts.end_sessions(Some(address), door.now()).map(drop)).await
}
