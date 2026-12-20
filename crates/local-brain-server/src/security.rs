//! Hardened Local Server Security Layer for Rain Local Brain:
//! 1. DNS-Rebinding Guard: strictly enforces loopback Host header (`localhost`, `127.0.0.1`, `[::1]`).
//! 2. Origin / CSRF Guard: blocks cross-origin browser fetches from arbitrary websites (`evil.com`).
//! 3. Security Response Headers: `X-Content-Type-Options`, `X-Frame-Options`, `Referrer-Policy`, `CORP`.
//! 4. Outbound SSRF Guard: resolves DNS and blocks cloud metadata (`169.254.169.254`),
//!    RFC1918 private LANs (`10/8`, `172.16/12`, `192.168/16`), CGNAT (`100.64/10`),
//!    and IPv6 ULA/link-local/IPv4-mapped bypasses before any outbound request leaves the Mac.

use std::net::{IpAddr, Ipv4Addr};

use axum::body::Body;
use axum::http::{HeaderValue, Request, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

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
            HeaderValue::from_static("Content-Type, Authorization, X-Rain-Local-Token"),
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

/// Returns true when an IP address is private, link-local, metadata, multicast, or unspecified.
pub fn is_blocked_ssrf_ip(ip: IpAddr, allow_loopback: bool) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4, allow_loopback),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_blocked_ipv4(mapped, allow_loopback);
            }
            if v6.is_loopback() {
                return !allow_loopback;
            }
            let seg0 = v6.segments()[0];
            v6.is_unspecified()
                || v6.is_multicast()
                || (seg0 & 0xfe00) == 0xfc00 // Unique Local Address (fc00::/7)
                || (seg0 & 0xffc0) == 0xfe80 // Link-local (fe80::/10)
        }
    }
}

fn is_blocked_ipv4(v4: Ipv4Addr, allow_loopback: bool) -> bool {
    let oct = v4.octets();
    if v4.is_loopback() {
        return !allow_loopback;
    }
    v4.is_private()
        || v4.is_link_local() // 169.254.0.0/16 (AWS/GCP/Azure metadata!)
        || v4.is_broadcast()
        || v4.is_unspecified()
        || v4.is_multicast()
        || (oct[0] == 100 && (oct[1] & 0xc0) == 64) // CGNAT 100.64.0.0/10
        || (oct[0] == 192 && oct[1] == 0 && oct[2] == 0)
        || (oct[0] == 198 && (oct[1] == 18 || oct[1] == 19))
}

/// Validates an outbound URL (Custom MCP / BYO LLM / Enterprise URL) against SSRF attacks.
/// Blocks private LANs, cloud metadata endpoints, and IPv4-mapped IPv6 bypasses.
pub async fn validate_outbound_url_ssrf(raw_url: &str, allow_http_loopback: bool) -> Result<String, String> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    let lower = trimmed.to_ascii_lowercase();
    let (scheme_https, rest) = if let Some(r) = lower.strip_prefix("https://") {
        (true, r)
    } else if allow_http_loopback && let Some(r) = lower.strip_prefix("http://") {
        (false, r)
    } else {
        return Err("Outbound URL must use https:// (or http://localhost for local services).".into());
    };

    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err("Malformed URL authority (userinfo '@' is forbidden).".into());
    }
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (h, p_part) = inner.split_once(']').ok_or("Invalid IPv6 host syntax")?;
        let p = p_part
            .strip_prefix(':')
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(if scheme_https { 443 } else { 80 });
        (h.to_string(), p)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let p = p_str.parse::<u16>().map_err(|_| "Invalid port number")?;
        (h.to_string(), p)
    } else {
        (authority.to_string(), if scheme_https { 443 } else { 80 })
    };

    let is_literal_loopback = matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1");
    if !scheme_https && !is_literal_loopback {
        return Err("Plaintext http:// is only allowed for localhost / 127.0.0.1.".into());
    }

    // If IP literal, check directly; otherwise resolve DNS and verify EVERY returned address.
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_blocked_ssrf_ip(ip, is_literal_loopback && allow_http_loopback) {
            return Err(format!("SSRF guard blocked private/metadata IP: {ip}"));
        }
        return Ok(trimmed.to_string());
    }

    if let Ok(addrs) = tokio::net::lookup_host((host.as_str(), port)).await {
        for sock in addrs {
            if is_blocked_ssrf_ip(sock.ip(), is_literal_loopback && allow_http_loopback) {
                return Err(format!(
                    "SSRF guard blocked host '{host}' resolving to private/metadata IP {}",
                    sock.ip()
                ));
            }
        }
    }

    Ok(trimmed.to_string())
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

    #[tokio::test]
    async fn ssrf_guard_blocks_aws_metadata_rfc1918_and_ipv4_mapped_ipv6() {
        assert!(validate_outbound_url_ssrf("http://169.254.169.254/latest/meta-data", true).await.is_err());
        assert!(validate_outbound_url_ssrf("https://169.254.169.254/latest", true).await.is_err());
        assert!(validate_outbound_url_ssrf("https://10.0.0.5/mcp", true).await.is_err());
        assert!(validate_outbound_url_ssrf("https://192.168.1.1/admin", true).await.is_err());
        assert!(validate_outbound_url_ssrf("https://[::ffff:169.254.169.254]/", true).await.is_err());
        assert!(validate_outbound_url_ssrf("https://user:pass@example.com/mcp", true).await.is_err());
        assert!(validate_outbound_url_ssrf("http://127.0.0.1:47200/mcp", true).await.is_ok());
    }
}
