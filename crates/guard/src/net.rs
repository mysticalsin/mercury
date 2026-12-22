//! Outbound request guard: DNS resolution plus private, metadata and mapped address blocking.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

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

/// Checks each address again at the moment of connecting, so a name cannot pass the URL check and
/// then resolve somewhere private.
struct GuardedDns;

impl Resolve for GuardedDns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let host = name.as_str();
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host, 0)).await?.collect();
            if found.iter().any(|addr| is_blocked_ssrf_ip(addr.ip(), host == "localhost")) {
                return Err(format!("SSRF guard blocked host '{host}'").into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// Starting point for every outbound client: no redirects and guarded name resolution.
pub fn client_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(Arc::new(GuardedDns))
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
    #[tokio::test]
    async fn guarded_dns_refuses_private_answers_but_allows_localhost() {
        let own_name = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
        for name in ["ip6-localhost", own_name.trim()].into_iter().filter(|name| !name.is_empty()) {
            // Machines differ in which of these names exist. Any that resolves privately must be refused.
            let Ok(found) = tokio::net::lookup_host((name, 0)).await else { continue };
            if found.into_iter().any(|addr| is_blocked_ssrf_ip(addr.ip(), false)) {
                assert!(GuardedDns.resolve(name.parse().unwrap()).await.is_err(), "{name}");
            }
        }
        assert!(GuardedDns.resolve("localhost".parse().unwrap()).await.is_ok());
    }
}
