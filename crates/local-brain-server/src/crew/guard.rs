//! What a request must prove before any route sees it.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use crew_core::{Error, Result, require};
use percent_encoding::percent_decode_str;
use ring::digest::{Digest, SHA256, digest};

use super::{CrewState, Refusal};

const REQUEST_LIMIT: u64 = 2_000_000;
const UPLOAD_LIMIT: u64 = 52_000_000;

const HEADERS: &[(&str, &str)] = &[
    ("cache-control", "no-store"),
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "DENY"),
    ("referrer-policy", "no-referrer"),
    ("cross-origin-resource-policy", "same-origin"),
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
        let candidate = digest(&SHA256, value.as_bytes());
        guard::ct_eq(candidate.as_ref(), self.0.as_ref())
    }
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    // A value that is not plain text can never match, but it still counts as sent.
    headers.get(name).map(|value| value.to_str().unwrap_or("\u{0}"))
}

/// Cookies ignore the port, so two local servers need cookies of their own.
fn cookie_name(state: &CrewState) -> String {
    format!("mercury_{}", state.client.port)
}

fn signed_in(state: &CrewState, headers: &HeaderMap) -> bool {
    if let Some(value) = text(headers, "authorization") {
        return value.strip_prefix("Bearer ").is_some_and(|token| state.token.matches(token));
    }
    let name = cookie_name(state);
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split("; "))
        .filter_map(|pair| pair.split_once('='))
        .any(|(key, token)| key == name && state.token.matches(token))
}

/// Sent to this computer by its own name (in LocalDesktop: `localhost` / `127.0.0.1` only;
/// in OnPrem/SaaS: operator-pinned `MERCURY_ALLOWED_HOSTS` as well).
fn addressed(headers: &HeaderMap, mode: workspace_core::tenant::DeploymentMode) -> std::result::Result<(), Refusal> {
    let host = text(headers, "host").unwrap_or("");
    let ok = if mode == workspace_core::tenant::DeploymentMode::LocalDesktop {
        // Strict IPv4/localhost loopback only (rejects `[::1]`, userinfo `@`, invalid ports)
        !host.starts_with('[') && crate::security::is_allowed_host(host)
    } else {
        crate::security::is_allowed_host(host)
    };
    require(ok, 403, "Use the local app window.")?;
    Ok(())
}

/// Not sent by a page of another site, or of another program on this computer.
fn own_page(headers: &HeaderMap, mode: workspace_core::tenant::DeploymentMode) -> std::result::Result<(), Refusal> {
    addressed(headers, mode)?;
    let host = text(headers, "host").unwrap_or("");
    let same_origin = text(headers, "origin").is_none_or(|origin| {
        if mode == workspace_core::tenant::DeploymentMode::LocalDesktop {
            origin == format!("http://{host}")
        } else {
            origin == format!("http://{host}") || origin == format!("https://{host}")
        }
    });
    let other_site = matches!(text(headers, "sec-fetch-site"), Some("cross-site" | "same-site"));
    require(same_origin && !other_site, 403, "Use the local app window.")?;
    Ok(())
}

/// `entering` is true when the address itself carried the token.
fn admit(state: &CrewState, request: &Request, entering: bool) -> std::result::Result<(), Refusal> {
    let headers = request.headers();
    own_page(headers, state.deployment_mode)?;
    let known = entering || signed_in(state, headers);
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
    Ok(())
}

/// The declared size of a write to the workspace.
fn fits(request: &Request) -> std::result::Result<(), Refusal> {
    if matches!(*request.method(), Method::GET | Method::HEAD) {
        return Ok(());
    }
    let headers = request.headers();
    if *request.method() == Method::DELETE
        && !headers.contains_key(header::CONTENT_LENGTH)
        && !headers.contains_key(header::TRANSFER_ENCODING)
    {
        return Ok(());
    }
    let limit = if request.uri().path().ends_with("/upload") { UPLOAD_LIMIT } else { REQUEST_LIMIT };
    let size = text(headers, "content-length").filter(|size| size.bytes().all(|b| b.is_ascii_digit()));
    let fits = size.and_then(|size| size.parse::<u64>().ok()).is_some_and(|size| size <= limit);
    let sized = fits && !headers.contains_key(header::TRANSFER_ENCODING);
    require(sized, 413, "Request is missing a valid size or is too large.")?;
    Ok(())
}

/// `GET /?k=<token>` trades the token for a cookie, so it leaves the address bar.
fn enter(state: &CrewState, request: &Request) -> Option<Response> {
    let query = request.uri().query().filter(|_| request.uri().path() == "/" && request.method() == Method::GET)?;
    let token = query.split('&').find_map(|pair| pair.strip_prefix("k="))?;
    if !state.token.matches(token) {
        return None;
    }
    let cookie = format!("{}={token}; HttpOnly; SameSite=Strict; Path=/", cookie_name(state));
    Some((StatusCode::SEE_OTHER, [(header::LOCATION, "/"), (header::SET_COOKIE, &cookie)]).into_response())
}

pub async fn check(State(state): State<CrewState>, request: Request, next: Next) -> Response {
    let immutable_asset = matches!(*request.method(), Method::GET | Method::HEAD)
        && request.uri().path().starts_with("/assets/");
    let entering = enter(&state, &request);
    let admitted = admit(&state, &request, entering.is_some()).and_then(|()| fits(&request));
    let mut response = match (admitted, entering) {
        (Err(refusal), _) => refusal.into_response(),
        (Ok(()), Some(response)) => response,
        (Ok(()), None) => next.run(request).await,
    };
    for (name, value) in HEADERS {
        response.headers_mut().insert(*name, HeaderValue::from_static(value));
    }
    if immutable_asset && response.status().is_success() {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
    }
    response
}

/// The same sign-in for the vault's routes, which set their own size limits. External callers
/// bring a token of their own to `/mcp` or `GET /api/share/read`, and an OAuth provider sends the
/// browser back to a callback checked against the sign-in it answers.
pub async fn check_vault(State(state): State<CrewState>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let returning = request.method() == Method::GET && path.starts_with("/api/oauth/") && path.ends_with("/callback");
    let shared_read = request.method() == Method::GET && path == "/api/share/read";
    let admitted = if returning {
        addressed(request.headers(), state.deployment_mode)
    } else if path == "/mcp" || shared_read {
        own_page(request.headers(), state.deployment_mode)
    } else {
        match admit(&state, &request, false) {
            Ok(()) => state.read(|_, _| Ok(())).await,
            refused => refused,
        }
    };
    match admitted {
        Ok(()) => next.run(request).await,
        Err(refusal) => refusal.into_response(),
    }
}
