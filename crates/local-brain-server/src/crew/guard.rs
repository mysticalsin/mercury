//! What a request must prove before any route sees it.

use std::sync::LazyLock;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use crew_core::{Error, Result, headroom, require};
use percent_encoding::percent_decode_str;
use regex::Regex;
use ring::digest::{Digest, SHA256, digest};

use super::{CrewState, Refusal, identity};

const REQUEST_LIMIT: u64 = 2_000_000;
const UPLOAD_LIMIT: u64 = 102_000_000;

const HEADERS: &[(&str, &str)] = &[
    ("cache-control", "no-store"),
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "DENY"),
    ("referrer-policy", "no-referrer"),
    ("cross-origin-resource-policy", "same-origin"),
    // A page that opened this one cannot send its tab elsewhere.
    ("cross-origin-opener-policy", "same-origin"),
    (
        "content-security-policy",
        "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; style-src 'self' 'unsafe-inline'; \
         script-src 'self'; connect-src 'self' ipc: http://ipc.localhost; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'",
    ),
];

/// The launch token, kept as a digest so comparing takes the same time for every guess.
pub struct Token(Digest);

impl Token {
    pub fn new(value: &str) -> Result<Self> {
        let safe = |c: char| c.is_ascii_alphanumeric() || "-_.~".contains(c);
        let usable = !value.is_empty() && value.len() <= 200 && value.chars().all(safe);
        require(usable, 422, "The launch token can only use letters, numbers, dashes, dots and underscores.")?;
        Ok(Self(digest(&SHA256, value.as_bytes())))
    }

    fn matches(&self, value: &str) -> bool {
        digest(&SHA256, value.as_bytes()).as_ref() == self.0.as_ref()
    }
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    // A value that is not plain text can never match, but it still counts as sent.
    headers.get(name).map(|value| value.to_str().unwrap_or("\u{0}"))
}

/// Cookies ignore the port, so two local servers need cookies of their own.
fn cookie_name(port: u16) -> String {
    format!("mercury_{port}")
}

pub(super) fn signed_in(expected: &Token, port: u16, headers: &HeaderMap) -> bool {
    if let Some(value) = text(headers, "authorization") {
        return value.strip_prefix("Bearer ").is_some_and(|token| expected.matches(token));
    }
    let name = cookie_name(port);
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split("; "))
        .filter_map(|pair| pair.split_once('='))
        .any(|(key, token)| key == name && expected.matches(token))
}

/// Sent to this computer by its own name.
fn addressed(headers: &HeaderMap) -> std::result::Result<(), Refusal> {
    static HOST: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(localhost|127\.0\.0\.1)(:\d{1,5})?$").expect("host"));
    require(HOST.is_match(text(headers, "host").unwrap_or("")), 403, "Use the local app window.")?;
    Ok(())
}

/// Not sent by a page of another site, or of another program on this computer.
pub(super) fn own_page(headers: &HeaderMap) -> std::result::Result<(), Refusal> {
    addressed(headers)?;
    let host = text(headers, "host").unwrap_or("");
    let same_origin = text(headers, "origin").is_none_or(|origin| origin == format!("http://{host}"));
    let other_site = matches!(text(headers, "sec-fetch-site"), Some("cross-site" | "same-site"));
    require(same_origin && !other_site, 403, "Use the local app window.")?;
    Ok(())
}

/// `entering` is true when the address itself carried the token.
fn admit(state: &CrewState, request: &Request, entering: bool) -> std::result::Result<(), Refusal> {
    let headers = request.headers();
    own_page(headers)?;
    // A calendar app has no token. The secret part of the address is checked by the route.
    if request.method() == Method::GET && request.uri().path().starts_with("/calendar/") {
        return Ok(());
    }
    let known = entering || signed_in(&state.token, state.client.port, headers);
    require(known, 401, "Open Mercury from the app, or from the address it shows when it starts.")?;
    let same_account = text(headers, "x-account-instance").is_none_or(|instance| instance == state.instance);
    require(same_account, 410, "The local account changed. This session has ended.")?;
    let epoch = state.client.epoch.to_string();
    if text(headers, "x-session-epoch").is_some_and(|sent| sent != epoch) {
        let mut error = Error::new(410, "This session has ended.");
        error.ended = Some("signed-out");
        return Err(error.into());
    }
    let readable = percent_decode_str(request.uri().path()).decode_utf8().is_ok();
    require(readable, 404, "Not Found")?;
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        require(text(headers, "x-mercury") == Some("local"), 403, "Open the app to make changes.")?;
    }
    room_for(state, request)?;
    Ok(())
}

/// Whether the disk has room for what this request changes or brings.
fn room_for(state: &CrewState, request: &Request) -> std::result::Result<(), Refusal> {
    let (method, path) = (request.method().as_str(), request.uri().path());
    let store = &state.store;
    let folder = store.path().parent().unwrap_or(store.path());
    headroom::for_change(&store.config, folder, method, path)?;
    if headroom::brings(method, path) {
        let new = declared(request.headers());
        store.read(|db| headroom::for_new(db, &store.config, folder, &state.actor, new))?;
    }
    Ok(())
}

/// The size a request says its body has.
pub(crate) fn declared(headers: &HeaderMap) -> u64 {
    text(headers, "content-length").and_then(|size| size.parse().ok()).unwrap_or(0)
}

/// The addresses a whole file is sent to. Any other address that ends in the same word is not one.
fn takes_a_file(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    matches!(parts[..], ["", "api", "moves", "upload"] | ["", "api", "w", _, "upload"] | ["", "api", "w", _, "sent", "upload"])
}

/// The declared size of a write to the workspace.
fn fits(request: &Request) -> std::result::Result<(), Refusal> {
    if matches!(*request.method(), Method::GET | Method::HEAD) {
        return Ok(());
    }
    let headers = request.headers();
    let limit = if takes_a_file(request.uri().path()) { UPLOAD_LIMIT } else { REQUEST_LIMIT };
    let size = text(headers, "content-length").filter(|size| size.bytes().all(|b| b.is_ascii_digit()));
    let fits = size.and_then(|size| size.parse::<u64>().ok()).is_some_and(|size| size <= limit);
    let sized = fits && !headers.contains_key(header::TRANSFER_ENCODING);
    require(sized, 413, "Request is missing a valid size or is too large.")?;
    Ok(())
}

/// [`fits`] for routes that are served without [`check`].
pub(crate) async fn sized(request: Request, next: Next) -> Response {
    match fits(&request) {
        Ok(()) => next.run(request).await,
        Err(refusal) => refusal.into_response(),
    }
}

/// `GET /?k=<token>` trades the token for a cookie, so it leaves the address bar.
pub(super) fn enter(expected: &Token, port: u16, request: &Request) -> Option<Response> {
    let query = request.uri().query().filter(|_| request.uri().path() == "/" && request.method() == Method::GET)?;
    let token = query.split('&').find_map(|pair| pair.strip_prefix("k="))?;
    if !expected.matches(token) {
        return None;
    }
    let cookie = format!("{}={token}; HttpOnly; SameSite=Strict; Path=/", cookie_name(port));
    Some((StatusCode::SEE_OTHER, [(header::LOCATION, "/"), (header::SET_COOKIE, &cookie)]).into_response())
}

pub async fn check(State(state): State<CrewState>, mut request: Request, next: Next) -> Response {
    let entering = enter(&state.token, state.client.port, &request);
    let admitted = admit(&state, &request, entering.is_some()).and_then(|()| fits(&request));
    let mut response = match (admitted, entering) {
        (Err(refusal), _) => refusal.into_response(),
        (Ok(()), Some(response)) => response,
        (Ok(()), None) => match identity::gate(&state, &mut request).await {
            Ok(()) => next.run(request).await,
            Err(refusal) => refusal,
        },
    };
    harden(&mut response);
    response
}

pub(crate) fn harden(response: &mut Response) {
    for (name, value) in HEADERS {
        response.headers_mut().insert(*name, HeaderValue::from_static(value));
    }
}

/// The same sign-in for the vault's routes, which set their own size limits. Two callers cannot hold
/// the session: an assistant brings a token of its own to `/mcp`, and a provider sends the browser
/// back to an address that is checked against the sign-in it answers.
pub async fn check_vault(State(state): State<CrewState>, mut request: Request, next: Next) -> Response {
    let path = request.uri().path().to_string();
    let returning = request.method() == Method::GET && path.starts_with("/api/oauth/") && path.ends_with("/callback");
    let admitted = if returning {
        addressed(request.headers())
    } else if path == "/mcp" {
        own_page(request.headers())
    } else {
        match admit(&state, &request, false) {
            Ok(()) => state.read(|_, _| Ok(())).await,
            refused => refused,
        }
    };
    let refused = match admitted {
        Ok(()) if path == "/mcp" => return next.run(request).await,
        Ok(()) => match identity::gate(&state, &mut request).await {
            Ok(()) => return next.run(request).await,
            Err(refusal) => refusal,
        },
        Err(refusal) => refusal.into_response(),
    };
    let mut response = refused;
    harden(&mut response);
    response
}
