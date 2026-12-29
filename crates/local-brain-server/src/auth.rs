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
        .or_else(|| headers.get("x-mercury-trace-id"))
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

use std::sync::{LazyLock, Mutex, RwLock};
use std::time::{Duration, Instant};

use ring::signature;

#[derive(Deserialize)]
struct JwtHeader {
    alg: String,
    #[serde(default)]
    kid: Option<String>,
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

#[derive(Clone, Debug, Deserialize)]
struct JwkSet {
    keys: Vec<JwkKey>,
}

#[derive(Clone, Debug, Deserialize)]
struct JwkKey {
    kty: String,
    #[serde(default)]
    kid: Option<String>,
    #[serde(default)]
    alg: Option<String>,
    #[serde(default, rename = "use")]
    key_use: Option<String>,
    // RSA components (RFC 7518 §6.3)
    #[serde(default)]
    n: Option<String>,
    #[serde(default)]
    e: Option<String>,
    // EC P-256 components (RFC 7518 §6.2)
    #[serde(default)]
    crv: Option<String>,
    #[serde(default)]
    x: Option<String>,
    #[serde(default)]
    y: Option<String>,
}

struct CachedJwks {
    fetched_at: Instant,
    keys: Vec<JwkKey>,
}

const JWKS_CACHE_TTL: Duration = Duration::from_secs(300);

static JWT_SECRET_OVERRIDE: LazyLock<RwLock<Option<String>>> = LazyLock::new(|| RwLock::new(None));
static JWKS_JSON_OVERRIDE: LazyLock<RwLock<Option<String>>> = LazyLock::new(|| RwLock::new(None));
static REMOTE_JWKS_CACHE: LazyLock<Mutex<Option<CachedJwks>>> = LazyLock::new(|| Mutex::new(None));

/// Overrides the HS256 JWT verification secret in-process (safe alternative to env mutation for tests).
pub fn set_jwt_secret_override(secret: Option<String>) {
    *JWT_SECRET_OVERRIDE.write().unwrap_or_else(|e| e.into_inner()) = secret;
}

/// Overrides the static OIDC JWKS JSON payload in-process (air-gapped/test alternative to `MERCURY_OIDC_JWKS_JSON`).
pub fn set_jwks_json_override(jwks_json: Option<String>) {
    *JWKS_JSON_OVERRIDE.write().unwrap_or_else(|e| e.into_inner()) = jwks_json;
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

fn static_jwks_keys() -> Option<Vec<JwkKey>> {
    let raw = JWKS_JSON_OVERRIDE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("MERCURY_OIDC_JWKS_JSON").ok().filter(|s| !s.trim().is_empty()))?;
    serde_json::from_str::<JwkSet>(&raw).ok().map(|set| set.keys)
}

fn active_jwks_keys() -> Vec<JwkKey> {
    if let Some(keys) = static_jwks_keys() {
        return keys;
    }
    REMOTE_JWKS_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|c| c.keys.clone())
        .unwrap_or_default()
}

/// Refreshes the cached remote OIDC JWKS keyset (`MERCURY_OIDC_JWKS_URL`) asynchronously
/// through `guard::net::client_builder()` (honoring SSRF & Air-Gap egress locks) when TTL expires.
pub async fn refresh_jwks_if_needed() {
    if static_jwks_keys().is_some() {
        return;
    }
    let Ok(url) = std::env::var("MERCURY_OIDC_JWKS_URL") else {
        return;
    };
    let url = url.trim().to_string();
    if url.is_empty() {
        return;
    }
    {
        let cache = REMOTE_JWKS_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = cache.as_ref()
            && c.fetched_at.elapsed() < JWKS_CACHE_TTL
        {
            return;
        }
    }
    if guard::net::validate_outbound_url_ssrf(&url, false).await.is_err() {
        tracing::warn!(url = %url, "Refused MERCURY_OIDC_JWKS_URL due to SSRF/Air-Gap egress policy");
        return;
    }
    let Ok(client) = guard::net::client_builder().timeout(Duration::from_secs(5)).build() else {
        return;
    };
    let Ok(resp) = client.get(&url).send().await else {
        return;
    };
    if !resp.status().is_success() {
        return;
    }
    let Ok(body) = resp.bytes().await else {
        return;
    };
    if body.len() > 256 * 1024 {
        return;
    }
    if let Ok(set) = serde_json::from_slice::<JwkSet>(&body) {
        let mut cache = REMOTE_JWKS_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        *cache = Some(CachedJwks { fetched_at: Instant::now(), keys: set.keys });
    }
}

fn verify_rs256_with_jwk(key: &JwkKey, signing_input: &[u8], sig_bytes: &[u8]) -> bool {
    if key.kty != "RSA" {
        return false;
    }
    if let Some(u) = key.key_use.as_deref()
        && u != "sig"
    {
        return false;
    }
    if let Some(a) = key.alg.as_deref()
        && a != "RS256"
    {
        return false;
    }
    let (Some(n_b64), Some(e_b64)) = (key.n.as_deref(), key.e.as_deref()) else {
        return false;
    };
    let (Ok(n), Ok(e)) = (URL_SAFE_NO_PAD.decode(n_b64), URL_SAFE_NO_PAD.decode(e_b64)) else {
        return false;
    };
    let rsa_pub = signature::RsaPublicKeyComponents { n, e };
    rsa_pub
        .verify(&signature::RSA_PKCS1_2048_8192_SHA256, signing_input, sig_bytes)
        .is_ok()
}

fn verify_es256_with_jwk(key: &JwkKey, signing_input: &[u8], sig_bytes: &[u8]) -> bool {
    if key.kty != "EC" || key.crv.as_deref() != Some("P-256") {
        return false;
    }
    if let Some(u) = key.key_use.as_deref()
        && u != "sig"
    {
        return false;
    }
    if let Some(a) = key.alg.as_deref()
        && a != "ES256"
    {
        return false;
    }
    let (Some(x_b64), Some(y_b64)) = (key.x.as_deref(), key.y.as_deref()) else {
        return false;
    };
    let (Ok(x), Ok(y)) = (URL_SAFE_NO_PAD.decode(x_b64), URL_SAFE_NO_PAD.decode(y_b64)) else {
        return false;
    };
    if x.len() > 32 || y.len() > 32 {
        return false;
    }
    let mut sec1 = [0u8; 65];
    sec1[0] = 0x04;
    sec1[1 + (32 - x.len())..33].copy_from_slice(&x);
    sec1[33 + (32 - y.len())..65].copy_from_slice(&y);
    let pub_key = signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, &sec1);
    pub_key.verify(signing_input, sig_bytes).is_ok()
}

fn verify_jwks_signature(alg: &str, kid: Option<&str>, signing_input: &[u8], sig_bytes: &[u8]) -> Result<bool> {
    let keys = active_jwks_keys();
    if keys.is_empty() {
        return Ok(false);
    }
    let candidates: Vec<&JwkKey> = if let Some(target_kid) = kid {
        keys.iter().filter(|k| k.kid.as_deref() == Some(target_kid)).collect()
    } else {
        keys.iter().take(8).collect()
    };
    if candidates.is_empty() {
        return Err(Error::new(401, "Unknown JWT signing key id (kid)."));
    }
    let verified = candidates.into_iter().any(|k| match alg {
        "RS256" => verify_rs256_with_jwk(k, signing_input, sig_bytes),
        "ES256" => verify_es256_with_jwk(k, signing_input, sig_bytes),
        _ => false,
    });
    require(verified, 401, "Invalid OIDC JWT signature.")?;
    Ok(true)
}

/// Verifies a signed JWT (`HS256`, `RS256`, or `ES256`) against `MERCURY_JWT_HS256_SECRET`
/// or OIDC JWKS (`MERCURY_OIDC_JWKS_JSON` / `MERCURY_OIDC_JWKS_URL`), validates `exp`/`nbf`/`iss`/`aud`,
/// and checks active membership in `tenant_memberships`.
pub fn verify_jwt(
    store: &Store,
    raw_token: &str,
    header_tenant: Option<&str>,
    mode: DeploymentMode,
    trace_id: &str,
) -> Result<Option<AuthenticatedPrincipal>> {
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
    let sig_bytes = URL_SAFE_NO_PAD
        .decode(parts[2])
        .map_err(|_| Error::new(401, "Invalid JWT signature encoding."))?;
    let signing_input = format!("{}.{}", parts[0], parts[1]);

    let auth_method: String = match hdr.alg.as_str() {
        "HS256" => {
            let Some(secret) = active_jwt_secret() else {
                return Ok(None);
            };
            let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
            hmac::verify(&key, signing_input.as_bytes(), &sig_bytes)
                .map_err(|_| Error::new(401, "Invalid JWT signature."))?;
            "jwt_hs256".into()
        }
        "RS256" => {
            if !verify_jwks_signature("RS256", hdr.kid.as_deref(), signing_input.as_bytes(), &sig_bytes)? {
                return Ok(None);
            }
            "oidc_rs256".into()
        }
        "ES256" => {
            if !verify_jwks_signature("ES256", hdr.kid.as_deref(), signing_input.as_bytes(), &sig_bytes)? {
                return Ok(None);
            }
            "oidc_es256".into()
        }
        _ => return Err(Error::new(401, "Unsupported JWT signature algorithm.")),
    };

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

    // Enforce per-tenant configured oidcIssuer if set on the tenant record.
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
        auth_method,
        is_launch_token: false,
        trace_id: trace_id.to_string(),
    }))
}

/// Resolves a verified `AuthenticatedPrincipal` for any incoming token (launch token, `merc_pat_...`, or HS256/RS256/ES256 JWT).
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
        let tid = match header_tenant {
            Some(raw) => TenantId::parse(raw).map_err(|e| Error::new(400, e))?.as_str().to_string(),
            None => LOCAL_TENANT_ID.to_string(),
        };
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
        let tid = match header_tenant {
            Some(raw) => TenantId::parse(raw).map_err(|e| Error::new(400, e))?.as_str().to_string(),
            None => LOCAL_TENANT_ID.to_string(),
        };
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

    // 3. Signed JWT bearer token (HS256, RS256, or ES256 via OIDC JWKS)
    if token.contains('.') {
        return verify_jwt(store, token, header_tenant, mode, trace_id);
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

/// Signs an ES256 (ECDSA P-256) JWT using a `ring` keypair and returns `(jwt, jwk_json)`.
pub fn generate_es256_jwk_and_sign_for_test(
    claims: &serde_json::Value,
    kid: &str,
) -> (String, serde_json::Value) {
    use ring::signature::KeyPair;
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = signature::EcdsaKeyPair::generate_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
        .expect("generate P-256 keypair");
    let kp = signature::EcdsaKeyPair::from_pkcs8(
        &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
        pkcs8.as_ref(),
        &rng,
    )
    .expect("load P-256 keypair");
    let pub_bytes = kp.public_key().as_ref();
    assert_eq!(pub_bytes.len(), 65);
    assert_eq!(pub_bytes[0], 0x04);
    let jwk = serde_json::json!({
        "kty": "EC",
        "crv": "P-256",
        "use": "sig",
        "alg": "ES256",
        "kid": kid,
        "x": URL_SAFE_NO_PAD.encode(&pub_bytes[1..33]),
        "y": URL_SAFE_NO_PAD.encode(&pub_bytes[33..65]),
    });
    let header_b64 = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&serde_json::json!({ "alg": "ES256", "typ": "JWT", "kid": kid })).unwrap(),
    );
    let payload_b64 = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap());
    let signing_input = format!("{header_b64}.{payload_b64}");
    let sig = kp.sign(&rng, signing_input.as_bytes()).expect("sign ES256");
    let jwt = format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref()));
    (jwt, jwk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn es256_and_rs256_jwks_verify_and_reject_tampering_or_alg_none() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("jwks.sqlite"), std::sync::Arc::new(crew_core::Config::default())).unwrap();
        let now_secs = now() / 1000;
        let claims = serde_json::json!({
            "sub": "trader@zurich.example",
            "email": "trader@zurich.example",
            "tid": "tnt_zurich_jwks",
            "iss": "https://sso.zurich.example",
            "exp": now_secs + 3600,
        });
        tenancy::onboard_tenant(
            &store,
            tenancy::OnboardTenantInput {
                id: Some("tnt_zurich_jwks".into()),
                slug: "zurich-jwks".into(),
                name: "Zurich JWKS Bank".into(),
                owner_address: "trader@zurich.example".into(),
                owner_name: Some("Trader".into()),
                isolation_mode: Some(workspace_core::tenant::IsolationModel::Pooled),
                data_residency: Some("ch-zurich".into()),
                initial_workspace_name: Some("FX".into()),
                onboarding_key: None,
                config: Some(workspace_core::tenant::TenantConfig {
                    oidc_issuer: Some("https://sso.zurich.example".into()),
                    ..Default::default()
                }),
                quotas: None,
            },
            "jwks-test",
        )
        .unwrap();

        // 1. Real ES256 P-256 JWK signature succeeds
        let (es_jwt, es_jwk) = generate_es256_jwk_and_sign_for_test(&claims, "ec-key-2026");
        set_jwks_json_override(Some(serde_json::json!({ "keys": [es_jwk] }).to_string()));
        let verified = verify_jwt(&store, &es_jwt, None, DeploymentMode::SaasMultiTenant, "t1")
            .unwrap()
            .expect("ES256 JWT must verify");
        assert_eq!(verified.actor, "trader@zurich.example");
        assert_eq!(verified.tenant_id, "tnt_zurich_jwks");
        assert_eq!(verified.auth_method, "oidc_es256");

        // 2. Tampered signature fails with 401
        let mut tampered_parts: Vec<&str> = es_jwt.split('.').collect();
        let bad_sig = URL_SAFE_NO_PAD.encode([0u8; 64]);
        tampered_parts[2] = &bad_sig;
        let tampered = tampered_parts.join(".");
        assert_eq!(
            verify_jwt(&store, &tampered, None, DeploymentMode::SaasMultiTenant, "t2").unwrap_err().status,
            401
        );

        // 3. alg:"none" attack fails closed with 401
        let alg_none = format!(
            "{}.{}.",
            URL_SAFE_NO_PAD.encode(r#"{"alg":"none","typ":"JWT"}"#),
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).unwrap())
        );
        assert_eq!(
            verify_jwt(&store, &alg_none, None, DeploymentMode::SaasMultiTenant, "t3").unwrap_err().status,
            401
        );

        // 4. Unknown kid fails closed with 401
        let (unknown_kid_jwt, _) = generate_es256_jwk_and_sign_for_test(&claims, "rotated-out-kid");
        assert_eq!(
            verify_jwt(&store, &unknown_kid_jwt, None, DeploymentMode::SaasMultiTenant, "t4").unwrap_err().status,
            401
        );

        // 5. Real RS256 (RSA-2048) JWK signature succeeds (ephemeral keypair via openssl + ring::rsa::KeyPair)
        fn der_read_tlv(buf: &[u8], expected_tag: u8) -> Option<(&[u8], &[u8])> {
            if *buf.first()? != expected_tag {
                return None;
            }
            let b1 = *buf.get(1)?;
            let (len, hdr_len) = if b1 < 0x80 {
                (b1 as usize, 2usize)
            } else {
                let count = (b1 & 0x7f) as usize;
                if count == 0 || count > 4 || buf.len() < 2 + count {
                    return None;
                }
                let mut len = 0usize;
                for &b in &buf[2..2 + count] {
                    len = (len << 8) | (b as usize);
                }
                (len, 2 + count)
            };
            let end = hdr_len.checked_add(len)?;
            if end > buf.len() {
                return None;
            }
            Some((&buf[hdr_len..end], &buf[end..]))
        }

        if let Ok(out) = std::process::Command::new("openssl")
            .args(["genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048", "-outform", "DER"])
            .output()
            && out.status.success()
            && !out.stdout.is_empty()
        {
            use ring::signature::KeyPair;
            let rsa_kp = ring::rsa::KeyPair::from_der(&out.stdout).expect("load ephemeral RSA-2048 DER");
            let (seq, _) = der_read_tlv(rsa_kp.public_key().as_ref(), 0x30).expect("RSA DER SEQUENCE");
            let (n_raw, rest) = der_read_tlv(seq, 0x02).expect("RSA DER modulus");
            let (e_raw, _) = der_read_tlv(rest, 0x02).expect("RSA DER exponent");
            let n = n_raw.strip_prefix(&[0]).unwrap_or(n_raw);
            let e = e_raw.strip_prefix(&[0]).unwrap_or(e_raw);
            let rsa_jwk = serde_json::json!({
                "kty": "RSA",
                "use": "sig",
                "alg": "RS256",
                "kid": "rsa-key-2026",
                "n": URL_SAFE_NO_PAD.encode(n),
                "e": URL_SAFE_NO_PAD.encode(e),
            });
            set_jwks_json_override(Some(serde_json::json!({ "keys": [es_jwk, rsa_jwk] }).to_string()));
            let hdr_b64 = URL_SAFE_NO_PAD.encode(
                serde_json::to_vec(&serde_json::json!({ "alg": "RS256", "typ": "JWT", "kid": "rsa-key-2026" })).unwrap(),
            );
            let pay_b64 = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).unwrap());
            let signing_input = format!("{hdr_b64}.{pay_b64}");
            let mut sig = vec![0u8; rsa_kp.public().modulus_len()];
            let rng = ring::rand::SystemRandom::new();
            rsa_kp
                .sign(&signature::RSA_PKCS1_SHA256, &rng, signing_input.as_bytes(), &mut sig)
                .expect("sign RS256");
            let rs_jwt = format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(&sig));

            let verified_rs = verify_jwt(&store, &rs_jwt, None, DeploymentMode::SaasMultiTenant, "t5")
                .unwrap()
                .expect("RS256 JWT must verify");
            assert_eq!(verified_rs.actor, "trader@zurich.example");
            assert_eq!(verified_rs.tenant_id, "tnt_zurich_jwks");
            assert_eq!(verified_rs.auth_method, "oidc_rs256");

            // Tampered RS256 payload fails closed with 401
            let tampered_rs = format!(
                "{hdr_b64}.{}.{}",
                URL_SAFE_NO_PAD.encode(b"{\"sub\":\"evil\"}"),
                URL_SAFE_NO_PAD.encode(&sig)
            );
            assert_eq!(
                verify_jwt(&store, &tampered_rs, None, DeploymentMode::SaasMultiTenant, "t6").unwrap_err().status,
                401
            );
        }

        set_jwks_json_override(None);
    }
}
