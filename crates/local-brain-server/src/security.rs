//! What every request to the local server has to pass:
//! 1. DNS-Rebinding Guard: strictly enforces loopback Host header (`localhost`, `127.0.0.1`, `[::1]`).
//! 2. Origin / CSRF Guard: blocks cross-origin browser fetches from arbitrary websites (`evil.com`).
//! 3. Security Response Headers: `X-Content-Type-Options`, `X-Frame-Options`, `Referrer-Policy`, `CORP`.
//! 4. Outbound SSRF Guard: resolves DNS and blocks cloud metadata (`169.254.169.254`),
//!    RFC1918 private LANs (`10/8`, `172.16/12`, `192.168/16`), CGNAT (`100.64/10`),
//!    and IPv6 ULA/link-local/IPv4-mapped bypasses before any outbound request leaves the Mac.

use axum::body::Body;
use axum::http::{HeaderValue, Request, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

pub use guard::net::validate_outbound_url_ssrf;

fn extra_allowed_hosts() -> Vec<String> {
    std::env::var("MERCURY_ALLOWED_HOSTS")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn extra_allowed_origins() -> Vec<String> {
    std::env::var("MERCURY_ALLOWED_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().trim_end_matches('/').to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_host_header(raw: &str) -> Option<(String, Option<u16>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.bytes().any(|b| {
            b.is_ascii_control()
                || b.is_ascii_whitespace()
                || matches!(b, b'@' | b'/' | b'\\' | b'?' | b'#' | b',')
        })
    {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix('[') {
        let (addr, after) = rest.split_once(']')?;
        if addr.is_empty() {
            return None;
        }
        let port = if after.is_empty() {
            None
        } else if let Some(p) = after.strip_prefix(':') {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let parsed = p.parse::<u16>().ok()?;
            if parsed == 0 {
                return None;
            }
            Some(parsed)
        } else {
            return None;
        };
        return Some((addr.to_string(), port));
    }

    let mut parts = lower.split(':');
    let hostname = parts.next()?;
    let port_part = parts.next();
    if parts.next().is_some() || hostname.is_empty() {
        return None;
    }
    let port = match port_part {
        None => None,
        Some(p) => {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let parsed = p.parse::<u16>().ok()?;
            if parsed == 0 {
                return None;
            }
            Some(parsed)
        }
    };
    Some((hostname.to_string(), port))
}

/// Returns true iff the HTTP `Host` header strictly targets local loopback
/// (or an operator-pinned host in `MERCURY_ALLOWED_HOSTS` for On-Prem/SaaS).
/// Rejects userinfo (`localhost:80@evil.com`), paths, multiple colons, and invalid ports.
pub fn is_allowed_host(host: &str) -> bool {
    let Some((hostname, _port)) = parse_host_header(host) else {
        return false;
    };
    if matches!(hostname.as_str(), "localhost" | "127.0.0.1" | "::1") {
        return true;
    }
    extra_allowed_hosts().iter().any(|allowed| allowed == &hostname)
}

/// Returns true iff a browser `Origin` header is an authorized local Tauri, loopback,
/// or operator-pinned origin (`MERCURY_ALLOWED_ORIGINS`).
pub fn is_allowed_origin(origin: &str) -> bool {
    let trimmed = origin.trim();
    if trimmed.is_empty()
        || trimmed.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace() || b == b'@')
    {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "tauri://localhost" || lower == "https://tauri.localhost" {
        return true;
    }
    if let Some(rest) = lower.strip_prefix("http://") {
        // An Origin header MUST NOT contain a path, query, fragment, or userinfo.
        if rest.contains(['/', '?', '#', '\\', '@']) {
            return false;
        }
        return is_allowed_host(rest);
    }
    extra_allowed_origins().iter().any(|allowed| allowed == &lower)
}

/// Axum middleware enforcing DNS-rebinding defense, strict Origin/CSRF isolation,
/// loopback-only CORS reflection, and hardened security headers on every response.
pub async fn local_security_middleware(req: Request<Body>, next: Next) -> Response {
    // 1. DNS Rebinding defense: fail closed on non-UTF-8 or non-allowlisted Host header
    if let Some(raw_host) = req.headers().get(header::HOST) {
        let host_ok = raw_host.to_str().ok().is_some_and(is_allowed_host);
        if !host_ok {
            return (
                StatusCode::FORBIDDEN,
                axum::Json(json!({
                    "error": "forbidden_host",
                    "reason": "Blocked non-allowlisted Host header (DNS rebinding protection)."
                })),
            )
                .into_response();
        }
    }

    // 2. Cross-Origin CSRF / Browser Isolation defense (fail closed on non-UTF-8 Origin)
    let origin = match req.headers().get(header::ORIGIN) {
        None => None,
        Some(raw) => match raw.to_str() {
            Ok(orig) if is_allowed_origin(orig) => Some(orig.to_string()),
            _ => {
                return (
                    StatusCode::FORBIDDEN,
                    axum::Json(json!({
                        "error": "forbidden_origin",
                        "reason": "Blocked cross-origin browser access to Mercury."
                    })),
                )
                    .into_response();
            }
        },
    };

    // Handle preflight cleanly only for verified origins
    if req.method() == axum::http::Method::OPTIONS {
        let mut resp = StatusCode::NO_CONTENT.into_response();
        apply_cors_and_headers(resp.headers_mut(), origin.as_deref());
        return resp;
    }

    let mut resp = next.run(req).await;
    apply_cors_and_headers(resp.headers_mut(), origin.as_deref());
    resp
}

fn apply_cors_and_headers(headers: &mut axum::http::HeaderMap, origin: Option<&str>) {
    if let Some(orig) = origin
        && is_allowed_origin(orig)
        && let Ok(hv) = HeaderValue::from_str(orig)
    {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, hv);
        headers.insert(header::VARY, HeaderValue::from_static("Origin"));
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE, OPTIONS"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static(
                "Content-Type, Authorization, X-Rain-Local-Token, X-Mercury, X-Request-Id, X-Tenant-Id",
            ),
        );
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("same-origin"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_and_origin_guards_block_dns_rebinding_and_cross_origin_csrf() {
        assert!(is_allowed_host("localhost:47200"));
        assert!(is_allowed_host("127.0.0.1:8788"));
        assert!(is_allowed_host("[::1]:47200"));
        assert!(!is_allowed_host("evil.attacker.com"));
        assert!(!is_allowed_host("localhost.evil.com"));
        // B3 regression: userinfo and malformed port attacks MUST be rejected
        assert!(!is_allowed_host("localhost:80@evil.com"));
        assert!(!is_allowed_host("127.0.0.1:47200@evil.com"));
        assert!(!is_allowed_host("[::1]@evil.com"));
        assert!(!is_allowed_host("localhost:0"));
        assert!(!is_allowed_host("localhost:99999"));
        assert!(!is_allowed_host("localhost:80:80"));
        assert!(!is_allowed_host("localhost/path"));

        assert!(is_allowed_origin("http://localhost:8788"));
        assert!(is_allowed_origin("http://127.0.0.1:47200"));
        assert!(is_allowed_origin("tauri://localhost"));
        assert!(is_allowed_origin("https://tauri.localhost"));
        assert!(!is_allowed_origin("https://evil.com"));
        assert!(!is_allowed_origin("http://evil-localhost.com"));
        assert!(!is_allowed_origin("http://localhost:80@evil.com"));
        assert!(!is_allowed_origin("http://localhost:8788/path"));
    }
}
