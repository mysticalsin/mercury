//! Per-Request Multi-Principal Authentication & Task-Local Tenant Context Propagation.
//!
//! Supports three real fail-closed authentication mechanisms:
//! 1. **Launch Token / Session Cookie (`LocalDesktop` & bootstrap operator):**
//!    Constant-time SHA-256 verification against `CrewState.token`.
//! 2. **Scoped Per-User Tenant API Tokens (`merc_pat_<id>_<secret>`):**
//!    Verified against `principal_tokens` + active `tenant_memberships` + tenant status;
//!    strictly pins BOTH `actor` and `tenant_id` (refusing cross-tenant `X-Tenant-Id` spoofs).
//! 3. **Signed JWT Bearer Tokens (HS256 via `MERCURY_JWT_HS256_SECRET`):**
//!    Pure-Rust `ring::hmac::verify` signature check + `exp`/`nbf`/`iss`/`aud` claims validation,
//!    extracting `sub`/`email` as `actor` and verifying active membership in `tenant_memberships`.
//!
//! Once verified by `crew/guard.rs`, `REQUEST_PRINCIPAL` propagates the verified principal
//! via `tokio::task_local!` across both Crew and Vault (`TenantVaultPool` + WORM audit) routes.

use std::future::Future;

use axum::http::{HeaderMap, header};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use crew_core::tenancy;
use crew_core::{Error, Result, Store, now, require};
use ring::hmac;
use serde::Deserialize;
use workspace_core::tenant::{DeploymentMode, LOCAL_TENANT_ID, TenantId, TenantRole};

#[derive(Clone, Debug)]
pub struct AuthenticatedPrincipal {
    pub actor: String,
    pub tenant_id: String,
    pub role: Option<TenantRole>,
    pub auth_method: String,
    pub is_launch_token: bool,
    pub trace_id: String,
}

tokio::task_local! {
    pub static REQUEST_PRINCIPAL: AuthenticatedPrincipal;
}

/// Runs `fut` with `principal` bound as the authoritative task-local request context.
pub async fn scope_principal<F: Future>(principal: AuthenticatedPrincipal, fut: F) -> F::Output {
    REQUEST_PRINCIPAL.scope(principal, fut).await
}

pub fn current_principal() -> Option<AuthenticatedPrincipal> {
    REQUEST_PRINCIPAL.try_with(Clone::clone).ok()
}

pub fn current_actor() -> Option<String> {
    REQUEST_PRINCIPAL.try_with(|p| p.actor.clone()).ok()
}

pub fn current_tenant_id() -> Option<String> {
    REQUEST_PRINCIPAL.try_with(|p| p.tenant_id.clone()).ok()
}

pub fn current_trace_id() -> Option<String> {
    REQUEST_PRINCIPAL.try_with(|p| p.trace_id.clone()).ok()
}

pub fn current_auth_method() -> Option<String> {
    REQUEST_PRINCIPAL.try_with(|p| p.auth_method.clone()).ok()
}

pub fn extract_trace_id(headers: &HeaderMap) -> String {
    headers
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .map(String::from)
        .unwrap_or_else(|| format!("req_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]))
}

pub fn requested_tenant_header(headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-tenant-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

/// Extracts bearer token from `Authorization: Bearer ...` or session cookie `mercury_<port>=...`.
pub fn extract_presented_token(headers: &HeaderMap, cookie_name: &str) -> Option<String> {
    if let Some(auth) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        return auth.strip_prefix("Bearer ").map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    }
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split("; "))
        .filter_map(|pair| pair.split_once('='))
        .find_map(|(key, token)| (key == cookie_name && !token.is_empty()).then(|| token.to_string()))
}

#[derive(Deserialize)]
struct JwtHeader {
    alg: String,
}

#[derive(Deserialize)]
struct JwtClaims {
    sub: Option<String>,
    email: Option<String>,
    tid: Option<String>,
    tenant_id: Option<String>,
    iss: Option<String>,
    aud: Option<serde_json::Value>,
    exp: Option<i64>,
    nbf: Option<i64>,
}

use std::sync::{LazyLock, RwLock};

static JWT_SECRET_OVERRIDE: LazyLock<RwLock<Option<String>>> = LazyLock::new(|| RwLock::new(None));

/// Overrides the HS256 JWT verification secret in-process (safe alternative to env mutation for tests).
pub fn set_jwt_secret_override(secret: Option<String>) {
    *JWT_SECRET_OVERRIDE.write().unwrap_or_else(|e| e.into_inner()) = secret;
}

fn active_jwt_secret() -> Option<String> {
    if let Some(s) = JWT_SECRET_OVERRIDE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .filter(|s| !s.trim().is_empty())
    {
        return Some(s.clone());
    }
    std::env::var("MERCURY_JWT_HS256_SECRET")
        .ok()
        .filter(|s| !s.trim().is_empty())
}

/// Verifies an HS256 JWT against `MERCURY_JWT_HS256_SECRET` (plus optional `MERCURY_OIDC_ISSUER` / `MERCURY_OIDC_AUDIENCE`)
/// and checks active membership in `tenant_memberships`.
pub fn verify_hs256_jwt(
    store: &Store,
    raw_token: &str,
    header_tenant: Option<&str>,
    mode: DeploymentMode,
    trace_id: &str,
) -> Result<Option<AuthenticatedPrincipal>> {
    let Some(secret) = active_jwt_secret() else {
        return Ok(None);
    };
    let parts: Vec<&str> = raw_token.split('.').collect();
    if parts.len() != 3 {
        return Ok(None);
    }
    let header_bytes = match URL_SAFE_NO_PAD.decode(parts[0]) {
        Ok(b) => b,
        Err(_) => return Ok(None),
    };
    let hdr: JwtHeader = match serde_json::from_slice(&header_bytes) {
        Ok(h) => h,
        Err(_) => return Ok(None),
    };
    if hdr.alg != "HS256" {
        return Err(Error::new(401, "Unsupported JWT signature algorithm."));
    }
    let sig_bytes = URL_SAFE_NO_PAD
        .decode(parts[2])
        .map_err(|_| Error::new(401, "Invalid JWT signature encoding."))?;
    let signing_input = format!("{}.{}", parts[0], parts[1]);
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    hmac::verify(&key, signing_input.as_bytes(), &sig_bytes)
        .map_err(|_| Error::new(401, "Invalid JWT signature."))?;

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(parts[1])
        .map_err(|_| Error::new(401, "Invalid JWT payload encoding."))?;
    let claims: JwtClaims =
        serde_json::from_slice(&payload_bytes).map_err(|_| Error::new(401, "Malformed JWT claims."))?;

    let now_secs = now() / 1000;
    let exp = claims.exp.ok_or_else(|| Error::new(401, "JWT is missing required exp claim."))?;
    require(now_secs < exp, 401, "JWT token has expired.")?;
    if let Some(nbf) = claims.nbf {
        require(now_secs >= nbf - 30, 401, "JWT token is not yet valid.")?;
    }

    if let Ok(expected_iss) = std::env::var("MERCURY_OIDC_ISSUER")
        && !expected_iss.trim().is_empty()
    {
        require(
            claims.iss.as_deref() == Some(expected_iss.trim()),
            401,
            "JWT issuer does not match configured MERCURY_OIDC_ISSUER.",
        )?;
    }
    if let Ok(expected_aud) = std::env::var("MERCURY_OIDC_AUDIENCE")
        && !expected_aud.trim().is_empty()
    {
        let expected = expected_aud.trim();
        let aud_ok = match &claims.aud {
            Some(serde_json::Value::String(s)) => s == expected,
            Some(serde_json::Value::Array(arr)) => arr.iter().any(|v| v.as_str() == Some(expected)),
            _ => false,
        };
        require(aud_ok, 401, "JWT audience does not match configured MERCURY_OIDC_AUDIENCE.")?;
    }

    let actor = claims
        .email
        .or(claims.sub)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::new(401, "JWT is missing sub/email principal claim."))?;

    let claim_tid = claims.tid.or(claims.tenant_id);
    if let (Some(bound), Some(req_tid)) = (claim_tid.as_deref(), header_tenant) {
        require(bound == req_tid, 403, "X-Tenant-Id does not match the JWT's bound tenant.")?;
    }
    let tid = claim_tid
        .or_else(|| header_tenant.map(String::from))
        .unwrap_or_else(|| LOCAL_TENANT_ID.to_string());
    let parsed_tid = TenantId::parse(&tid).map_err(|e| Error::new(400, e))?;

    // Also enforce per-tenant configured oidcIssuer if set on the tenant record!
    let tenant = tenancy::get_tenant(store, parsed_tid.as_str())?;
    if let Some(tenant_iss) = tenant.config.oidc_issuer.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        require(
            claims.iss.as_deref() == Some(tenant_iss),
            401,
            "JWT issuer does not match tenant's configured OIDC issuer.",
        )?;
    }

    let ctx = tenancy::resolve_tenant_context(store, parsed_tid.as_str(), &actor, mode, trace_id)?;
    Ok(Some(AuthenticatedPrincipal {
        actor: ctx.caller().as_str().to_string(),
        tenant_id: ctx.tenant_id().as_str().to_string(),
        role: Some(ctx.role()),
        auth_method: "jwt_hs256".into(),
        is_launch_token: false,
        trace_id: trace_id.to_string(),
    }))
}

/// Resolves a verified `AuthenticatedPrincipal` for any incoming token (launch token, `merc_pat_...`, or HS256 JWT).
#[allow(clippy::too_many_arguments)]
pub fn resolve_principal(
    store: &Store,
    default_actor: &str,
    launch_matches: impl Fn(&str) -> bool,
    raw_token: Option<&str>,
    header_tenant: Option<&str>,
    mode: DeploymentMode,
    trace_id: &str,
    entering_via_launch: bool,
) -> Result<Option<AuthenticatedPrincipal>> {
    if entering_via_launch {
        let tid = header_tenant.unwrap_or(LOCAL_TENANT_ID).to_string();
        return Ok(Some(AuthenticatedPrincipal {
            actor: default_actor.to_string(),
            tenant_id: tid,
            role: None,
            auth_method: "launch_token".into(),
            is_launch_token: true,
            trace_id: trace_id.to_string(),
        }));
    }
    let Some(token) = raw_token else {
        return Ok(None);
    };

    // 1. Launch token / bootstrap cookie
    if launch_matches(token) {
        let tid = header_tenant.unwrap_or(LOCAL_TENANT_ID).to_string();
        return Ok(Some(AuthenticatedPrincipal {
            actor: default_actor.to_string(),
            tenant_id: tid,
            role: None,
            auth_method: "launch_token".into(),
            is_launch_token: true,
            trace_id: trace_id.to_string(),
        }));
    }

    // 2. Scoped per-user tenant API token (`merc_pat_...`)
    if token.starts_with("merc_pat_") {
        let Some(verified) = tenancy::authenticate_principal_token(store, token)? else {
            return Ok(None);
        };
        if let Some(req_tid) = header_tenant {
            require(
                req_tid == verified.tenant_id,
                403,
                "This API token is scoped to a different tenant.",
            )?;
        }
        return Ok(Some(AuthenticatedPrincipal {
            actor: verified.actor,
            tenant_id: verified.tenant_id,
            role: Some(verified.role),
            auth_method: "principal_token".into(),
            is_launch_token: false,
            trace_id: trace_id.to_string(),
        }));
    }

    // 3. Signed HS256 JWT bearer token (if MERCURY_JWT_HS256_SECRET is configured)
    if token.contains('.') {
        return verify_hs256_jwt(store, token, header_tenant, mode, trace_id);
    }

    Ok(None)
}

/// Signs an HS256 JWT (used in tests and tooling with a caller-supplied secret).
pub fn sign_hs256_jwt_for_test(claims: &serde_json::Value, secret: &str) -> String {
    let header_b64 = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
    let payload_b64 = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap_or_default());
    let signing_input = format!("{header_b64}.{payload_b64}");
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let tag = hmac::sign(&key, signing_input.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(tag.as_ref());
    format!("{signing_input}.{sig_b64}")
}
