//! What a request must prove before any route sees it.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use crew_core::tenancy::{self, AuditEventInput};
use crew_core::{Error, Result, require};
use percent_encoding::percent_decode_str;
use ring::digest::{Digest, SHA256, digest};
use serde_json::json;
use workspace_core::tenant::LOCAL_TENANT_ID;

use super::{CrewState, Refusal};
use crate::auth::{self, AuthenticatedPrincipal};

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

    pub(crate) fn matches(&self, value: &str) -> bool {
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
    // Skip throttling only on the unauthenticated probes (not mounted here) or static assets.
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

/// Authenticates the request and returns the verified `AuthenticatedPrincipal` (Launch Token, `merc_pat_...`, or HS256/RS256/ES256 JWT).
fn admit(state: &CrewState, request: &Request, entering: bool) -> std::result::Result<AuthenticatedPrincipal, Refusal> {
    let headers = request.headers();
    own_page(headers, state.deployment_mode)?;
    let trace_id = auth::extract_trace_id(headers);
    let header_tenant = auth::requested_tenant_header(headers);
    let presented = auth::extract_presented_token(headers, &cookie_name(state));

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
            return Err(Error::new(
                401,
                "Open Mercury from the app, or from the address it shows when it starts.",
            )
            .into());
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
    Ok(principal)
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

/// `GET /?k=<token>` trades the launch or scoped `merc_pat_...` token for a cookie, so it leaves the address bar.
fn enter(state: &CrewState, request: &Request) -> Option<Response> {
    let query = request.uri().query().filter(|_| request.uri().path() == "/" && request.method() == Method::GET)?;
    let token = query.split('&').find_map(|pair| pair.strip_prefix("k="))?;
    let valid_token = state.token.matches(token)
        || (token.starts_with("merc_pat_")
            && tenancy::authenticate_principal_token(&state.store, token).ok().flatten().is_some());
    if !valid_token {
        return None;
    }
    let cookie = format!("{}={token}; HttpOnly; SameSite=Strict; Path=/", cookie_name(state));
    Some((StatusCode::SEE_OTHER, [(header::LOCATION, "/"), (header::SET_COOKIE, &cookie)]).into_response())
}

fn has_jwt_bearer(state: &CrewState, headers: &HeaderMap) -> bool {
    auth::extract_presented_token(headers, &cookie_name(state)).is_some_and(|t| t.contains('.'))
}

pub async fn check(State(state): State<CrewState>, mut request: Request, next: Next) -> Response {
    let immutable_asset = matches!(*request.method(), Method::GET | Method::HEAD)
        && request.uri().path().starts_with("/assets/");
    let path = request.uri().path().to_string();
    if has_jwt_bearer(&state, request.headers()) {
        auth::refresh_jwks_if_needed().await;
    }
    let entering = enter(&state, &request);
    let admitted = admit(&state, &request, entering.is_some()).and_then(|principal| {
        fits(&request)?;
        Ok(principal)
    });
    let mut response = match (admitted, entering) {
        (Err(refusal), _) => refusal.into_response(),
        (Ok(_), Some(response)) => response,
        (Ok(principal), None) => {
            if let Some(throttled) = check_rate_limit(&state, &principal, &path) {
                throttled
            } else {
                request.extensions_mut().insert(principal.clone());
                auth::scope_principal(principal, next.run(request)).await
            }
        }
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

/// The same sign-in, rate-limit, and task-local `TenantId` scoping for the vault's routes.
/// External callers bring a token of their own to `/mcp` or `GET /api/share/read`, and an OAuth provider
/// sends the browser back to a callback checked against the sign-in it answers.
pub async fn check_vault(State(state): State<CrewState>, mut request: Request, next: Next) -> Response {
    let path = request.uri().path().to_string();
    let returning = request.method() == Method::GET && path.starts_with("/api/oauth/") && path.ends_with("/callback");
    let shared_read = request.method() == Method::GET && path == "/api/share/read";
    if returning {
        return match addressed(request.headers(), state.deployment_mode) {
            Ok(()) => next.run(request).await,
            Err(refusal) => refusal.into_response(),
        };
    }
    if path == "/mcp" || shared_read {
        if let Err(refusal) = own_page(request.headers(), state.deployment_mode) {
            return refusal.into_response();
        }
        // If the external caller also presents a verified `merc_pat_...` or JWT, bind its tenant scope!
        let trace_id = auth::extract_trace_id(request.headers());
        let header_tid = auth::requested_tenant_header(request.headers());
        let presented = auth::extract_presented_token(request.headers(), &cookie_name(&state));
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
            if let Some(throttled) = check_rate_limit(&state, &principal, &path) {
                return throttled;
            }
            request.extensions_mut().insert(principal.clone());
            return auth::scope_principal(principal, next.run(request)).await;
        }
        return next.run(request).await;
    }

    if has_jwt_bearer(&state, request.headers()) {
        auth::refresh_jwks_if_needed().await;
    }
    let principal = match admit(&state, &request, false) {
        Ok(p) => p,
        Err(refusal) => return refusal.into_response(),
    };
    if let Err(refusal) = state.read(|_, _| Ok(())).await {
        return refusal.into_response();
    }
    if let Some(throttled) = check_rate_limit(&state, &principal, &path) {
        return throttled;
    }
    request.extensions_mut().insert(principal.clone());
    auth::scope_principal(principal, next.run(request)).await
}
