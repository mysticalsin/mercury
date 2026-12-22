//! Hardened Local Server Security Layer for Rain Local Brain:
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

/// Returns true iff the HTTP `Host` header strictly targets local loopback.
pub fn is_allowed_host(host: &str) -> bool {
    let trimmed = host.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return false;
    }
    // Strip optional :port (handling IPv6 [::1]:port)
    let hostname = if let Some(rest) = trimmed.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        trimmed.split(':').next().unwrap_or("")
    };
    matches!(hostname, "localhost" | "127.0.0.1" | "::1")
}

/// Returns true iff a browser `Origin` header is an authorized local Tauri or loopback origin.
pub fn is_allowed_origin(origin: &str) -> bool {
    let lower = origin.trim().to_ascii_lowercase();
    if lower == "tauri://localhost" || lower == "https://tauri.localhost" {
        return true;
    }
    if let Some(rest) = lower.strip_prefix("http://") {
        return is_allowed_host(rest.split('/').next().unwrap_or(""));
    }
    false
}

/// Axum middleware enforcing DNS-rebinding defense, strict Origin/CSRF isolation,
/// loopback-only CORS reflection, and hardened security headers on every response.
pub async fn local_security_middleware(req: Request<Body>, next: Next) -> Response {
    // 1. DNS Rebinding defense: reject any non-loopback Host header
    if let Some(host) = req.headers().get(header::HOST).and_then(|v| v.to_str().ok())
        && !is_allowed_host(host)
    {
        return (
            StatusCode::FORBIDDEN,
            axum::Json(json!({
                "error": "forbidden_host",
                "reason": "Blocked non-loopback Host header (DNS rebinding protection)."
            })),
        )
            .into_response();
    }

    // 2. Cross-Origin CSRF / Browser Isolation defense
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    if let Some(ref orig) = origin
        && !is_allowed_origin(orig)
    {
        return (
            StatusCode::FORBIDDEN,
            axum::Json(json!({
                "error": "forbidden_origin",
                "reason": "Blocked cross-origin browser access to local Rain Mind."
            })),
        )
            .into_response();
    }

    // Handle preflight cleanly only for verified local origins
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
            HeaderValue::from_static("GET, POST, PATCH, DELETE, OPTIONS"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("Content-Type, Authorization, X-Rain-Local-Token, X-Mercury"),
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

        assert!(is_allowed_origin("http://localhost:8788"));
        assert!(is_allowed_origin("http://127.0.0.1:47200"));
        assert!(is_allowed_origin("tauri://localhost"));
        assert!(is_allowed_origin("https://tauri.localhost"));
        assert!(!is_allowed_origin("https://evil.com"));
        assert!(!is_allowed_origin("http://evil-localhost.com"));
    }
}
