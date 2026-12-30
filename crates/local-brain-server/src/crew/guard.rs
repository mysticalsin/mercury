//! What a request must prove before any route sees it.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use crew_core::tenancy::{self, AuditEventInput};
use crew_core::{Error, Result, headroom, require};
use percent_encoding::percent_decode_str;
use ring::digest::{Digest, SHA256, digest};
use serde_json::json;
use workspace_core::tenant::{DeploymentMode, LOCAL_TENANT_ID};

use super::{CrewState, Refusal, identity};
use crate::auth::{self, AuthenticatedPrincipal};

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

/// The launch token, kept as a digest and verified in constant time (`guard::ct_eq`).
pub struct Token(Digest);

impl Token {
    pub fn new(value: &str) -> Result<Self> {
        let safe = |c: char| c.is_ascii_alphanumeric() || "-_.~".contains(c);
        let usable = !value.is_empty() && value.len() <= 200 && value.chars().all(safe);
        require(usable, 422, "The launch token can only use letters, numbers, dashes, dots and underscores.")?;
        Ok(Self(digest(&SHA256, value.as_bytes())))
    }

    pub(crate) fn matches(&self, value: &str) -> bool {
        let candidate = digest(&SHA256, value.as_bytes());
        ::guard::ct_eq(candidate.as_ref(), self.0.as_ref())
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

/// Sent to this computer by its own name (in LocalDesktop: `localhost` / `127.0.0.1` only;
/// in OnPrem/SaaS: operator-pinned `MERCURY_ALLOWED_HOSTS` as well).
fn addressed_mode(headers: &HeaderMap, mode: DeploymentMode) -> std::result::Result<(), Refusal> {
    let host = text(headers, "host").unwrap_or("");
    let ok = if mode == DeploymentMode::LocalDesktop {
        // Strict IPv4/localhost loopback only (rejects `[::1]`, userinfo `@`, invalid ports)
        !host.starts_with('[') && crate::security::is_allowed_host(host)
    } else {
        crate::security::is_allowed_host(host)
    };
    require(ok, 403, "Use the local app window.")?;
    Ok(())
}

/// Not sent by a page of another site, or of another program on this computer (LocalDesktop helper used by recovery).
pub(super) fn own_page(headers: &HeaderMap) -> std::result::Result<(), Refusal> {
    own_page_mode(headers, DeploymentMode::LocalDesktop)
}

fn own_page_mode(headers: &HeaderMap, mode: DeploymentMode) -> std::result::Result<(), Refusal> {
    addressed_mode(headers, mode)?;
    let host = text(headers, "host").unwrap_or("");
    let same_origin = text(headers, "origin").is_none_or(|origin| {
        if mode == DeploymentMode::LocalDesktop {
            origin == format!("http://{host}")
        } else {
            origin == format!("http://{host}") || origin == format!("https://{host}")
        }
    });
    let other_site = matches!(text(headers, "sec-fetch-site"), Some("cross-site" | "same-site"));
    require(same_origin && !other_site, 403, "Use the local app window.")?;
    Ok(())
}

fn route_class(path: &str) -> &'static str {
    if path.starts_with("/api/enterprise/") {
        "enterprise_admin"
    } else if path.contains("/upload") {
        "upload"
    } else if path.starts_with("/api/") {
        "api"
    } else {
        "static"
    }
}

fn check_rate_limit(state: &CrewState, principal: &AuthenticatedPrincipal, path: &str) -> Option<Response> {
    if !path.starts_with("/api/") {
        return None;
    }
    let quotas = state.quotas_cached(&principal.tenant_id);
    let class = route_class(path);
    if let Err(retry_after) = state.rate_limiter.check(
        &principal.tenant_id,
        &principal.actor,
        class,
        quotas.max_requests_per_sec,
        quotas.max_burst_requests,
    ) {
        let store = state.store.clone();
        let tid = principal.tenant_id.clone();
        let actor = principal.actor.clone();
        let trace = principal.trace_id.clone();
        let path_owned = path.to_string();
        let auth_method = principal.auth_method.clone();
        tokio::task::spawn_blocking(move || {
            tenancy::record_audit_best_effort(
                &store,
                AuditEventInput {
                    tenant_id: &tid,
                    trace_id: &trace,
                    workspace_id: "",
                    caller_id: &actor,
                    subject_id: &actor,
                    auth_method: &auth_method,
                    action: "rate_limit.throttled",
                    resource_kind: "http_route",
                    resource_id: &path_owned,
                    decision: "DENY",
                    detail: json!({ "retryAfterSeconds": retry_after }),
                },
            );
        });
        let mut resp = (
            StatusCode::TOO_MANY_REQUESTS,
            axum::Json(json!({ "detail": format!("Rate limit exceeded. Retry in {retry_after} seconds.") })),
        )
            .into_response();
        if let Ok(val) = HeaderValue::from_str(&retry_after.to_string()) {
            resp.headers_mut().insert(header::RETRY_AFTER, val);
        }
        return Some(resp);
    }
    None
}

/// `entering` is true when the address itself carried the token.
/// Returns `Ok(None)` only for public calendar feeds whose secret is checked by the route itself.
fn admit(state: &CrewState, request: &Request, entering: bool) -> std::result::Result<Option<AuthenticatedPrincipal>, Refusal> {
    let headers = request.headers();
    own_page_mode(headers, state.deployment_mode)?;
    // A calendar app has no token. The secret part of the address is checked by the route.
    if request.method() == Method::GET && request.uri().path().starts_with("/calendar/") {
        return Ok(None);
    }
    let trace_id = auth::extract_trace_id(headers);
    let header_tenant = auth::requested_tenant_header(headers);
    let presented = auth::extract_presented_token(headers, &cookie_name(state.client.port));

    let principal = auth::resolve_principal(
        &state.store,
        &state.actor,
        |candidate| state.token.matches(candidate),
        presented.as_deref(),
        header_tenant.as_deref(),
        state.deployment_mode,
        &trace_id,
        entering,
    );

    let principal = match principal {
        Ok(Some(p)) => p,
        Ok(None) => {
            if request.uri().path().starts_with("/api/") {
                let store = state.store.clone();
                let tid = header_tenant.unwrap_or_else(|| LOCAL_TENANT_ID.to_string());
                let path_owned = request.uri().path().to_string();
                let trace_owned = trace_id.clone();
                tokio::task::spawn_blocking(move || {
                    tenancy::record_audit_best_effort(
                        &store,
                        AuditEventInput {
                            tenant_id: &tid,
                            trace_id: &trace_owned,
                            workspace_id: "",
                            caller_id: "anonymous",
                            subject_id: "anonymous",
                            auth_method: "none",
                            action: "auth.denied",
                            resource_kind: "http_route",
                            resource_id: &path_owned,
                            decision: "DENY",
                            detail: json!({ "status": 401 }),
                        },
                    );
                });
            }
            return Err(Error::new(401, "Open Mercury from the app, or from the address it shows when it starts.").into());
        }
        Err(err) => {
            if request.uri().path().starts_with("/api/") {
                let store = state.store.clone();
                let tid = header_tenant.unwrap_or_else(|| LOCAL_TENANT_ID.to_string());
                let path_owned = request.uri().path().to_string();
                let trace_owned = trace_id.clone();
                let status = err.status;
                tokio::task::spawn_blocking(move || {
                    tenancy::record_audit_best_effort(
                        &store,
                        AuditEventInput {
                            tenant_id: &tid,
                            trace_id: &trace_owned,
                            workspace_id: "",
                            caller_id: "unverified",
                            subject_id: "unverified",
                            auth_method: "bearer",
                            action: "auth.denied",
                            resource_kind: "http_route",
                            resource_id: &path_owned,
                            decision: "DENY",
                            detail: json!({ "status": status }),
                        },
                    );
                });
            }
            return Err(err.into());
        }
    };

    if principal.is_launch_token {
        let same_account = text(headers, "x-account-instance").is_none_or(|instance| instance == state.instance);
        require(same_account, 410, "The local account changed. This session has ended.")?;
        let epoch = state.client.epoch.to_string();
        if text(headers, "x-session-epoch").is_some_and(|sent| sent != epoch) {
            let mut error = Error::new(410, "This session has ended.");
            error.ended = Some("signed-out");
            return Err(error.into());
        }
    }
    let readable = percent_decode_str(request.uri().path()).decode_utf8().is_ok();
    require(readable, 404, "Not Found")?;
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        require(text(headers, "x-mercury") == Some("local"), 403, "Open the app to make changes.")?;
    }
    room_for(state, request, &principal.actor)?;
    Ok(Some(principal))
}

/// Whether the disk has room for what this request changes or brings.
fn room_for(state: &CrewState, request: &Request, actor: &str) -> std::result::Result<(), Refusal> {
    let (method, path) = (request.method().as_str(), request.uri().path());
    let store = &state.store;
    let folder = store.path().parent().unwrap_or(store.path());
    headroom::for_change(&store.config, folder, method, path)?;
    if headroom::brings(method, path) {
        let new = declared(request.headers());
        store.read(|db| headroom::for_new(db, &store.config, folder, actor, new))?;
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
    if *request.method() == Method::DELETE
        && !headers.contains_key(header::CONTENT_LENGTH)
        && !headers.contains_key(header::TRANSFER_ENCODING)
    {
        return Ok(());
    }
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

enum Entered {
    Launch(Response),
    Principal(Response),
}

impl Entered {
    fn into_response(self) -> Response {
        match self {
            Self::Launch(r) | Self::Principal(r) => r,
        }
    }

    fn is_launch(&self) -> bool {
        matches!(self, Self::Launch(_))
    }
}

fn cookie_secure_attr(request: &Request) -> &'static str {
    if request
        .headers()
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|p| p.trim().eq_ignore_ascii_case("https"))
    {
        "; Secure"
    } else {
        ""
    }
}

/// `GET /?k=<token>` trades the token for a cookie, so it leaves the address bar.
pub(super) fn enter(expected: &Token, port: u16, request: &Request) -> Option<Response> {
    let query = request.uri().query().filter(|_| request.uri().path() == "/" && request.method() == Method::GET)?;
    let token = query.split('&').find_map(|pair| pair.strip_prefix("k="))?;
    if !expected.matches(token) {
        return None;
    }
    let secure = cookie_secure_attr(request);
    let cookie = format!("{}={token}; HttpOnly; SameSite=Strict; Path=/{secure}", cookie_name(port));
    Some((StatusCode::SEE_OTHER, [(header::LOCATION, "/"), (header::SET_COOKIE, &cookie)]).into_response())
}

fn enter_with_store(state: &CrewState, request: &Request) -> Option<Entered> {
    if let Some(resp) = enter(&state.token, state.client.port, request) {
        return Some(Entered::Launch(resp));
    }
    let query = request.uri().query().filter(|_| request.uri().path() == "/" && request.method() == Method::GET)?;
    let token = query.split('&').find_map(|pair| pair.strip_prefix("k="))?;
    if token.starts_with("merc_pat_")
        && tenancy::authenticate_principal_token(&state.store, token).ok().flatten().is_some()
    {
        let secure = cookie_secure_attr(request);
        let cookie = format!("{}={token}; HttpOnly; SameSite=Strict; Path=/{secure}", cookie_name(state.client.port));
        let resp = (StatusCode::SEE_OTHER, [(header::LOCATION, "/"), (header::SET_COOKIE, &cookie)]).into_response();
        return Some(Entered::Principal(resp));
    }
    None
}

fn has_jwt_bearer(port: u16, headers: &HeaderMap) -> bool {
    auth::extract_presented_token(headers, &cookie_name(port)).is_some_and(|t| t.contains('.'))
}

pub async fn check(State(state): State<CrewState>, mut request: Request, next: Next) -> Response {
    let immutable_asset = matches!(*request.method(), Method::GET | Method::HEAD)
        && request.uri().path().starts_with("/assets/");
    let path = request.uri().path().to_string();
    if has_jwt_bearer(state.client.port, request.headers()) {
        auth::refresh_jwks_if_needed().await;
    }
    let entering = enter_with_store(&state, &request);
    let entering_via_launch = entering.as_ref().is_some_and(Entered::is_launch);
    let admitted = if matches!(entering, Some(Entered::Principal(_))) {
        // Principal entry already verified the merc_pat_ token and only checks Host/Origin/size.
        addressed_mode(request.headers(), state.deployment_mode)
            .and_then(|()| fits(&request))
            .map(|()| None)
    } else {
        admit(&state, &request, entering_via_launch).and_then(|principal| {
            fits(&request)?;
            Ok(principal)
        })
    };
    let mut response = match (admitted, entering) {
        (Err(refusal), _) => refusal.into_response(),
        (Ok(_), Some(entered)) => entered.into_response(),
        (Ok(Some(principal)), None) => {
            if let Some(throttled) = check_rate_limit(&state, &principal, &path) {
                throttled
            } else {
                request.extensions_mut().insert(principal.clone());
                match identity::gate(&state, &mut request).await {
                    Ok(()) => auth::scope_principal(principal, next.run(request)).await,
                    Err(refusal) => refusal,
                }
            }
        }
        (Ok(None), None) => match identity::gate(&state, &mut request).await {
            Ok(()) => next.run(request).await,
            Err(refusal) => refusal,
        },
    };
    harden(&mut response);
    if immutable_asset && response.status().is_success() {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
    }
    response
}

pub(crate) fn harden(response: &mut Response) {
    for (name, value) in HEADERS {
        response.headers_mut().insert(*name, HeaderValue::from_static(value));
    }
}

/// The same sign-in, rate-limit, and task-local `TenantId` scoping for the vault's routes, which set
/// their own size limits. Two callers cannot hold the session: an assistant brings a token of its own
/// to `/mcp`, and a provider sends the browser back to an address checked against the sign-in it answers.
pub async fn check_vault(State(state): State<CrewState>, mut request: Request, next: Next) -> Response {
    let path = request.uri().path().to_string();
    let returning = request.method() == Method::GET && path.starts_with("/api/oauth/") && path.ends_with("/callback");
    if returning {
        let mut response = match addressed_mode(request.headers(), state.deployment_mode) {
            Ok(()) => match identity::gate(&state, &mut request).await {
                Ok(()) => return next.run(request).await,
                Err(refusal) => refusal,
            },
            Err(refusal) => refusal.into_response(),
        };
        harden(&mut response);
        return response;
    }
    // A program the person lent a few notes to brings the temporary token it was given.
    if request.method() == Method::GET && path == "/api/share/read" && state.deployment_mode == DeploymentMode::LocalDesktop {
        let mut response = match own_page_mode(request.headers(), state.deployment_mode) {
            Ok(()) => return next.run(request).await,
            Err(refusal) => refusal.into_response(),
        };
        harden(&mut response);
        return response;
    }
    if path == "/mcp" {
        if let Err(refusal) = own_page_mode(request.headers(), state.deployment_mode) {
            let mut response = refusal.into_response();
            harden(&mut response);
            return response;
        }
        let trace_id = auth::extract_trace_id(request.headers());
        let header_tid = auth::requested_tenant_header(request.headers());
        let presented = auth::extract_presented_token(request.headers(), &cookie_name(state.client.port));
        if presented.as_deref().is_some_and(|t| t.contains('.')) {
            auth::refresh_jwks_if_needed().await;
        }
        if let Ok(Some(principal)) = auth::resolve_principal(
            &state.store,
            &state.actor,
            |candidate| state.token.matches(candidate),
            presented.as_deref(),
            header_tid.as_deref(),
            state.deployment_mode,
            &trace_id,
            false,
        ) {
            if let Some(mut throttled) = check_rate_limit(&state, &principal, &path) {
                harden(&mut throttled);
                return throttled;
            }
            request.extensions_mut().insert(principal.clone());
            return auth::scope_principal(principal, next.run(request)).await;
        }
        return next.run(request).await;
    }

    if has_jwt_bearer(state.client.port, request.headers()) {
        auth::refresh_jwks_if_needed().await;
    }
    let principal = match admit(&state, &request, false) {
        Ok(p) => p,
        Err(refusal) => {
            let mut response = refusal.into_response();
            harden(&mut response);
            return response;
        }
    };
    if let Err(refusal) = state.read(|_, _| Ok(())).await {
        let mut response = refusal.into_response();
        harden(&mut response);
        return response;
    }
    if let Some(principal) = principal {
        if let Some(mut throttled) = check_rate_limit(&state, &principal, &path) {
            harden(&mut throttled);
            return throttled;
        }
        request.extensions_mut().insert(principal.clone());
        match identity::gate(&state, &mut request).await {
            Ok(()) => auth::scope_principal(principal, next.run(request)).await,
            Err(mut refusal) => {
                harden(&mut refusal);
                refusal
            }
        }
    } else {
        match identity::gate(&state, &mut request).await {
            Ok(()) => next.run(request).await,
            Err(mut refusal) => {
                harden(&mut refusal);
                refusal
            }
        }
    }
}
