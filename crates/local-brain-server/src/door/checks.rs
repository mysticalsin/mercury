//! What every request has to pass, in this order: the host name, the rule for its path, the session,
//! the origin of a change, a fresh sign-in where the step is dangerous. Then it goes to the inner app
//! of its person.

use std::collections::HashSet;
use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router, ServiceExt};
use crew_core::sign_in::Session;
use crew_core::{Error, headroom};
use futures::{StreamExt, stream};
use tokio::time::{Instant, timeout};
use percent_encoding::percent_decode_str;
use serde_json::json;
use tower_http::services::{ServeDir, ServeFile};

use super::rules::{Rule, Who};
use super::{Attempt, Inner, accounts, backup, held, keys, returns, streams};
use crate::crew::guard::{declared, harden};
use crate::crew::identity::{self, ProofDue};
use crate::public::{self, Policy};

pub(super) const FRESH_FOR: i64 = 10 * 60_000;

/// What the inner app may know about the window that asks.
#[derive(Clone)]
pub(crate) struct Visit {
    pub session: String,
    pub owner: bool,
    /// The server's name, as people reach it.
    pub server: String,
}

/// `{"detail": "..."}`, the only shape the interface reads.
pub(crate) fn refused(status: u16, detail: &str) -> Response {
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut body = json!({"detail": detail});
    if detail == headroom::FULL {
        body["full"] = true.into();
    }
    (status, Json(body)).into_response()
}

/// A body that stands still is dropped: while the server waits for it, more than a trickle of it
/// has to arrive in each `window`, or its end. Time in which nobody reads it, as while an upload
/// waits for its turn, is not counted.
fn moving(body: Body, window: Duration) -> Body {
    /// Less than this in a whole window is standing still.
    const ENOUGH: usize = 256 * 1024;
    let start = (Some(body.into_data_stream()), window, 0);
    Body::from_stream(stream::unfold(start, move |(stream, left, got)| async move {
        let mut stream = stream?;
        let asked = Instant::now();
        let next = timeout(left, stream.next()).await;
        let left = left.saturating_sub(asked.elapsed());
        match next {
            Ok(Some(Ok(part))) if got + part.len() >= ENOUGH => Some((Ok(part), (Some(stream), window, 0))),
            Ok(Some(Ok(part))) => {
                let got = got + part.len();
                Some((Ok(part), (Some(stream), left, got)))
            }
            Ok(Some(Err(error))) => Some((Err(error), (None, left, got))),
            Ok(None) => None,
            Err(_) => {
                let stood = std::io::Error::new(std::io::ErrorKind::TimedOut, "The upload stood still.");
                Some((Err(axum::Error::new(stood)), (None, left, got)))
            }
        }
    }))
}

/// More than this is a large body: only two of them are taken in at once.
const LARGE: u64 = 5_000_000;

fn not_found() -> Response {
    refused(404, "Not Found")
}

pub(super) fn signed_out() -> Response {
    (StatusCode::UNAUTHORIZED, Json(json!({"detail": "Sign in to continue.", "signIn": true}))).into_response()
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    // A value that is not plain text can never match, but it still counts as sent.
    headers.get(name).map(|value| value.to_str().unwrap_or("\u{0}"))
}

fn reads(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD)
}

impl Inner {
    /// Browsers insist on `https` for the prefixed name.
    pub(super) fn cookie_name(&self) -> &'static str {
        if self.secure { "__Host-mercury" } else { "mercury_server" }
    }

    /// The token of this request, and whether a browser sent it by itself, as a cookie.
    fn tokens(&self, headers: &HeaderMap) -> Vec<(String, bool)> {
        if let Some(value) = text(headers, "authorization") {
            return value.strip_prefix("Bearer ").map(|token| (token.to_string(), false)).into_iter().collect();
        }
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split("; "))
            .filter_map(|pair| pair.split_once('='))
            .filter(|(name, _)| *name == self.cookie_name())
            .map(|(_, token)| (token.to_string(), true))
            .collect()
    }

    /// Who sent this, with the token and whether it came as a cookie. Also refuses a change that a
    /// page of the server did not send.
    pub(super) async fn visitor(
        self: &Arc<Self>,
        method: &Method,
        headers: &HeaderMap,
    ) -> Result<(Session, String, bool), Response> {
        let tokens = self.tokens(headers);
        let found = self.run(move |door| {
            let now = door.now();
            for (token, cookie) in tokens {
                match door.accounts.session(&token, now) {
                    Ok(session) => return Ok(Some((session, token, cookie))),
                    Err(error) if error.status == 401 => {}
                    // Not the same as signed out: the person stays signed in and tries again.
                    Err(error) => {
                        let why = format!("Mercury cannot read its database just now. {} Try again in a moment.", error.message);
                        return Err(Error::new(503, why));
                    }
                }
            }
            Ok(None)
        });
        let found = found.await.map_err(|error| refused(error.status, &error.message))?;
        let (session, token, cookie) = found.ok_or_else(signed_out)?;
        if !reads(method) {
            // A browser names the page a change comes from. A program has no such page.
            if cookie && text(headers, "origin").is_none() {
                return Err(refused(403, "Open the app to make changes."));
            }
            changes(headers)?;
        }
        let ended = text(headers, "x-session-epoch").is_some_and(|sent| sent != session.id);
        let other = text(headers, "x-account-instance").is_some_and(|sent| sent != session.person.account);
        if ended || other {
            let mut response = refused(410, "This session has ended.");
            response.headers_mut().insert("x-session-ended", HeaderValue::from_static("signed-out"));
            return Err(response);
        }
        Ok((session, token, cookie))
    }

    pub(super) fn fresh(&self, session: &Session) -> bool {
        self.now() - session.since < FRESH_FOR
    }

    /// Where the request came from, as far as it can be told.
    pub(crate) fn source(&self, headers: &HeaderMap, peer: Option<SocketAddr>) -> Option<String> {
        // A proxy adds the address it saw at the end. What stands before it, the visitor wrote.
        let forwarded = self.options.visitor_header.as_ref().and_then(|name| {
            let value = headers.get_all(name).iter().next_back()?.to_str().ok()?;
            value.rsplit(',').next()?.trim().parse::<IpAddr>().ok()
        });
        // The program serves plain HTTP, so behind `https` the peer is the proxy. Taking it for the
        // visitor would let one stranger's wrong tries keep everybody out.
        let peer = peer.filter(|_| !self.secure).map(|peer| peer.ip());
        forwarded.or(peer).map(one_source)
    }
}

/// One visitor's address as it is counted. Of an IPv6 address the first half: a single line gets
/// all the addresses that begin with it, so counted one by one they would never run out.
fn one_source(address: IpAddr) -> String {
    match address.to_canonical() {
        IpAddr::V6(six) => {
            let [a, b, c, d, ..] = six.segments();
            format!("{}/64", std::net::Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0))
        }
        four => four.to_string(),
    }
}

/// Only the app says this, and a form on another page can't.
pub(super) fn changes(headers: &HeaderMap) -> Result<(), Response> {
    match text(headers, "x-mercury") {
        Some("local") => Ok(()),
        _ => Err(refused(403, "Open the app to make changes.")),
    }
}

pub(super) fn needs_proof(reason: &str) -> Response {
    identity::refusal(reason)
}

/// The public name, the pages of this server, and the headers every answer carries.
async fn outside(State(door): State<Arc<Inner>>, mut request: Request, next: Next) -> Response {
    if !reads(request.method()) {
        let window = door.options.stall;
        request = request.map(|body| moving(body, window));
    }
    let full = headroom::for_change(&door.store.config, &door.data, request.method().as_str(), request.uri().path());
    let path = request.uri().path();
    let headers = request.headers();
    let host = text(headers, "host").or_else(|| request.uri().authority().map(|a| a.as_str()));
    let api = path == "/mcp" || path == "/api" || path.starts_with("/api/");
    let mut response = if path != "/healthz" && !host.is_some_and(|host| host.eq_ignore_ascii_case(&door.host)) {
        refused(403, "Use the address of this server.")
    } else if api
        // A browser comes back from another site to this one address, which checks for itself.
        && !(path == super::returns::PATH && reads(request.method()))
        && (text(headers, "origin").is_some_and(|origin| origin != door.address)
            || matches!(text(headers, "sec-fetch-site"), Some("cross-site" | "same-site")))
    {
        // A page may be opened from another site: it holds nothing private. Nothing else may.
        refused(403, "Use Mercury in its own window.")
    } else if percent_decode_str(path).decode_utf8().is_err() {
        not_found()
    } else if let Err(error) = full {
        refused(error.status, &error.message)
    } else {
        next.run(request).await
    };
    let closed = response.extensions().get::<Policy>().map(|policy| policy.0.clone());
    harden(&mut response);
    if let Some(policy) = closed {
        response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, policy);
    }
    if door.secure {
        let always = HeaderValue::from_static("max-age=31536000");
        response.headers_mut().insert(header::STRICT_TRANSPORT_SECURITY, always);
    }
    response
}

/// Calls a router, which is a service of a trait this crate has no dependency of its own on.
pub(super) async fn call<S>(mut service: S, request: Request) -> Response
where
    S: ServiceExt<Request, Response = Response, Error = Infallible>,
{
    let Ok(()) = std::future::poll_fn(|context| service.poll_ready(context)).await;
    let Ok(response) = service.call(request).await;
    response
}

/// The request as it came in. The door's router has noted the parts of the path on it, which the
/// inner router would take for its own a second time.
pub(super) fn unmatched(request: Request) -> Request {
    let (parts, body) = request.into_parts();
    let mut clean = Request::new(body);
    *clean.method_mut() = parts.method;
    *clean.uri_mut() = parts.uri;
    *clean.version_mut() = parts.version;
    *clean.headers_mut() = parts.headers;
    clean
}

/// What a dangerous step is called, when this request is one.
fn step(door: &Inner, rule: &Rule, method: &Method, path: &str) -> Option<&'static str> {
    let decoded: Vec<_> = path.split('/').map(|part| percent_decode_str(part).decode_utf8_lossy()).collect();
    let parts: Vec<&str> = decoded.iter().map(|part| part.as_ref()).collect();
    // A window asks this only before a download, which a link can't ask anybody about.
    if !reads(method) && matches!(parts.as_slice(), ["", "api", "identity", "check"]) {
        return Some("export your data");
    }
    // The Mac asks for a proof of identity before these, so a server asks for a fresh sign-in.
    if let Some(named) = identity::sensitive(method, &parts) {
        return Some(named);
    }
    let action = matches!(parts.as_slice(), ["", "api", "w", _, "action", op] if door.options.fresh_actions.contains(op));
    if reads(method) {
        return rule.fresh_read.then_some("see this");
    }
    (rule.fresh || action).then_some("make this change")
}

/// A request for a path of the table.
async fn forward(door: Arc<Inner>, rule: &'static Rule, mut request: Request) -> Response {
    let method = request.method().clone();
    let who = if reads(&method) { rule.read } else { rule.write };
    if who == Who::Never {
        return not_found();
    }
    let (session, _, _) = match door.visitor(&method, request.headers()).await {
        Ok(visitor) => visitor,
        Err(refusal) => return refusal,
    };
    let person = &session.person;
    if who == Who::Owner && !person.owner {
        return refused(403, "Only the owner of this server can do this.");
    }
    let fresh = door.fresh(&session);
    let dangerous = step(&door, rule, &method, request.uri().path());
    if let Some(reason) = dangerous
        && !fresh
    {
        return needs_proof(reason);
    }
    // Keys that a sign-out everywhere ended are gone before anybody sees the list.
    if rule.path.starts_with("/api/connect/clients") {
        let address = person.address.clone();
        let ended = door.run(move |door| {
            if let Some(vault) = door.store.config.notes_of(&address) {
                door.end_keys(&address, &vault)?;
            }
            Ok(())
        });
        if let Err(error) = ended.await {
            return refused(error.status, &error.message);
        }
    }
    let removal = method == Method::POST && request.uri().path() == "/api/account/removal";
    if removal && person.owner {
        return refused(422, "The server’s owner can’t delete their account.");
    }
    // Room and turns go by the declared size. A body that is sent in pieces declares none.
    if !reads(&method) && request.headers().contains_key(header::TRANSFER_ENCODING) {
        return refused(413, "Request is missing a valid size or is too large.");
    }
    let new = declared(request.headers());
    if headroom::brings(method.as_str(), request.uri().path()) {
        let address = person.address.clone();
        let asked = door.run(move |door| {
            door.store.read(|db| headroom::for_new(db, &door.store.config, &door.data, &address, new))
        });
        if let Err(error) = asked.await {
            return refused(error.status, &error.message);
        }
    }
    // The turn is taken before the body is read, and held while it is worked on.
    let _turn = match new > LARGE {
        false => None,
        true => match timeout(door.options.turn_wait, door.turns.acquire()).await {
            Ok(Ok(turn)) => Some(turn),
            _ => return refused(503, "The server is taking in other large files. Try again in a moment."),
        },
    };
    let app = match door.app(person).await {
        Ok(app) => app,
        Err(error) => return refused(error.status, &error.message),
    };
    if !person.owner {
        // Saying yes to an address past the company's privacy setting is not a member's to say.
        request.headers_mut().remove("x-mercury-allow");
    }
    let mut request = unmatched(request);
    if !fresh {
        request.extensions_mut().insert(ProofDue);
    }
    let visit = Visit { session: session.id.clone(), owner: person.owner, server: door.host.clone() };
    request.extensions_mut().insert(visit);
    let mut refusal = None;
    if !reads(&method) {
        // A change is made by who somebody is when it happens, not when its first bytes arrived.
        let (door, id) = (door.clone(), session.id.clone());
        let ask = move || still(door.clone(), id.clone(), dangerous);
        let (held, told) = held::while_allowed(request, ask);
        (request, refusal) = (held, Some(told));
    }
    // What the models are asked on the way is counted for this person.
    let mut response = agent_engine::meter::for_person(person.address.clone(), call(app, request)).await;
    if let Some(no) = refusal.and_then(|told| told.lock().unwrap_or_else(PoisonError::into_inner).take()) {
        return no;
    }
    // The route sent the person somewhere to sign in: this browser gets the cookie for coming back.
    if let Some(attempt) = response.extensions_mut().remove::<Attempt>()
        && let Some(cookie) = door.returns.keep(attempt, &session.id, door.now(), door.secure)
    {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    if removal {
        door.sweep().await;
        if response.status().is_success() {
            door.members.forget(&person.account);
        }
        return response;
    }
    // Signed out while the answer was being made: it goes nowhere.
    let id = session.id.clone();
    match door.run(move |door| door.accounts.alive(&id, door.now())).await {
        Ok(true) => {}
        Ok(false) => return signed_out(),
        Err(_) => return refused(503, "Mercury cannot read its database just now. Try again in a moment."),
    }
    streams::bound_to(&door, &session.id, response)
}

/// Why this session may no longer make the change it began, if it may not.
async fn still(door: Arc<Inner>, id: String, dangerous: Option<&'static str>) -> Option<Response> {
    let asked = door.run(move |door| Ok(door.accounts.since(&id, door.now())?.map(|since| door.now() - since < FRESH_FOR)));
    match (asked.await, dangerous) {
        (Ok(Some(false)), Some(reason)) => Some(needs_proof(reason)),
        (Ok(Some(_)), _) => None,
        (Ok(None), _) => Some(signed_out()),
        (Err(error), _) => Some(refused(error.status, &error.message)),
    }
}

pub(crate) fn peer(request: &Request) -> Option<SocketAddr> {
    request.extensions().get::<ConnectInfo<SocketAddr>>().map(|ConnectInfo(peer)| *peer)
}

/// 200 as long as the server answers, so that a host does not restart it in a circle. It says when
/// room runs short.
async fn health(State(door): State<Arc<Inner>>) -> &'static str {
    let full = headroom::free(&door.store.config, &door.data).is_some_and(|free| free < headroom::FLOOR);
    if full || door.low.load(Ordering::Relaxed) { "ok, disk low" } else { "ok" }
}

/// Paths the door answers itself, whatever a table says about them.
fn own(path: &str) -> bool {
    matches!(path, returns::PATH | "/mcp" | "/" | "/sign-in" | "/join" | "/healthz" | "/api" | "/api/server" | "/api/{*rest}" | "/api/hooks/{id}" | "/p/{token}")
        || path.starts_with("/api/door/")
        || path.starts_with("/api/admin/")
}

pub(super) fn router(door: Arc<Inner>) -> Router {
    let mut router: Router<Arc<Inner>> = accounts::routes()
        .layer(DefaultBodyLimit::max(64 * 1024))
        .merge(backup::routes())
        .merge(public::routes())
        .route("/healthz", get(health))
        .route("/api/oauth/return", get(returns::answer).fallback(|| async { StatusCode::NOT_FOUND }))
        .route("/mcp", post(keys::mcp).layer(DefaultBodyLimit::max(crate::connect_routes::MCP_LIMIT)))
        .route("/api", any(|| async { not_found() }))
        .route("/api/{*rest}", any(|| async { not_found() }));
    let mut registered = HashSet::new();
    for rule in door.options.rules {
        if own(rule.path) || !registered.insert(rule.path) {
            continue;
        }
        let handler = move |State(door): State<Arc<Inner>>, request: Request| forward(door, rule, request);
        router = router.route(rule.path, any(handler));
    }
    let router = router.method_not_allowed_fallback(|| async { refused(405, "Method Not Allowed") });
    let router = match &door.options.ui_dir {
        Some(folder) => router
            .route_service("/sign-in", ServeFile::new(folder.join("sign-in.html")))
            .route_service("/join", ServeFile::new(folder.join("join.html")))
            .fallback_service(ServeDir::new(folder)),
        None => router.fallback(|| async { not_found() }),
    };
    router.layer(from_fn_with_state(door.clone(), outside)).with_state(door)
}
