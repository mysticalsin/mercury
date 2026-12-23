//! Outbound request guard: DNS resolution plus private, metadata and mapped address blocking.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// Returns true when an IP address is private, link-local, metadata, multicast, or unspecified.
pub fn is_blocked_ssrf_ip(ip: IpAddr, allow_loopback: bool) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4, allow_loopback),
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return !allow_loopback;
            }
            if let Some(inner) = inner_ipv4(v6) {
                return is_blocked_ipv4(inner, allow_loopback);
            }
            let seg = v6.segments();
            v6.is_multicast()
                || (seg[0] & 0xfe00) == 0xfc00 // Unique Local Address (fc00::/7)
                || (seg[0] & 0xffc0) == 0xfe80 // Link-local (fe80::/10)
                || (seg[0] & 0xffc0) == 0xfec0 // Old site-local (fec0::/10)
                || seg[..3] == [0x64, 0xff9b, 1] // NAT64 inside one network (64:ff9b:1::/48)
        }
    }
}

/// The IPv4 address a mapped, compatible, NAT64 or 6to4 address leads to.
fn inner_ipv4(v6: Ipv6Addr) -> Option<Ipv4Addr> {
    let (high, low) = match v6.segments() {
        [0, 0, 0, 0, 0, 0 | 0xffff, high, low]
        | [0x64, 0xff9b, 0, 0, 0, 0, high, low]
        | [0x2002, high, low, ..] => (high, low),
        _ => return None,
    };
    Some(Ipv4Addr::from(u32::from(high) << 16 | u32::from(low)))
}

fn is_blocked_ipv4(v4: Ipv4Addr, allow_loopback: bool) -> bool {
    let oct = v4.octets();
    if v4.is_loopback() {
        return !allow_loopback;
    }
    v4.is_private()
        || v4.is_link_local() // 169.254.0.0/16 (AWS/GCP/Azure metadata!)
        || v4.is_broadcast()
        || oct[0] == 0 // This network (0.0.0.0/8)
        || oct[0] >= 240 // Reserved (240.0.0.0/4)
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

/// Starting point for every outbound client: no system proxy, no redirects, and guarded name resolution.
pub fn client_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(Arc::new(GuardedDns))
}

/// Validates an outbound URL (Custom MCP / BYO LLM / Enterprise URL) against SSRF attacks.
/// Blocks private LANs, cloud metadata endpoints, and IPv4-mapped IPv6 bypasses.
pub async fn validate_outbound_url_ssrf(raw_url: &str, allow_http_loopback: bool) -> Result<String, String> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    let scheme = "Outbound URL must use https:// (or http://localhost for local services).";
    // The client's own parser, so both agree on which address a request goes to.
    let url = url::Url::parse(trimmed).map_err(|_| scheme)?;
    if url.scheme() != "https" && !(allow_http_loopback && url.scheme() == "http") {
        return Err(scheme.into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Malformed URL authority (userinfo '@' is forbidden).".into());
    }
    let host = url.host().ok_or("Malformed URL authority (no host).")?;
    let is_literal_loopback = match host {
        url::Host::Domain(name) => name == "localhost",
        url::Host::Ipv4(ip) => ip == Ipv4Addr::LOCALHOST,
        url::Host::Ipv6(ip) => ip == Ipv6Addr::LOCALHOST,
    };
    if url.scheme() == "http" && !is_literal_loopback {
        return Err("Plaintext http:// is only allowed for localhost / 127.0.0.1.".into());
    }

    // An address is checked as it is. A name is resolved and EVERY returned address is checked.
    let name = match host {
        url::Host::Ipv4(ip) => return literal(ip.into(), is_literal_loopback && allow_http_loopback, trimmed),
        url::Host::Ipv6(ip) => return literal(ip.into(), is_literal_loopback && allow_http_loopback, trimmed),
        url::Host::Domain(name) => name,
    };
    if let Ok(addrs) = tokio::net::lookup_host((name, 0)).await {
        for sock in addrs {
            if is_blocked_ssrf_ip(sock.ip(), is_literal_loopback && allow_http_loopback) {
                return Err(format!(
                    "SSRF guard blocked host '{name}' resolving to private/metadata IP {}",
                    sock.ip()
                ));
            }
        }
    }

    Ok(trimmed.to_string())
}

fn literal(ip: IpAddr, allow_loopback: bool, url: &str) -> Result<String, String> {
    if is_blocked_ssrf_ip(ip, allow_loopback) {
        return Err(format!("SSRF guard blocked private/metadata IP: {ip}"));
    }
    Ok(url.to_string())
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

    /// The client connects to a literal address without asking the resolver, so the check has to
    /// read the address the way the client does.
    #[tokio::test]
    async fn ssrf_guard_reads_the_address_like_the_client_does() {
        for hidden in [
            "https://10.0.0.5?x",
            "https://10.0.0.5#x",
            "https://10.0.0.5\\@example.com",
            "https://169.254.169.254\\latest",
            "https://10.0.0\t.5/",
            "https://10.0.0.%35/",
            "https:10.0.0.5/",
            "https:/10.0.0.5/",
            "https://0xa9fea9fe/",
            "https://2852039166/",
            "https://012.0.0.5/",
            "https://[::ffff:a00:5]?x",
        ] {
            let address = reqwest::Url::parse(hidden).unwrap();
            assert!(matches!(address.host(), Some(url::Host::Ipv4(_) | url::Host::Ipv6(_))), "{hidden}");
            assert!(validate_outbound_url_ssrf(hidden, true).await.is_err(), "{hidden}");
        }
        assert!(validate_outbound_url_ssrf("https://example.com@10.0.0.5", true).await.is_err());
        for fine in ["https://93.184.216.34/v1?x=1", "HTTP://LOCALHOST:1234/v1/", "http://[::1]:1234"] {
            assert!(validate_outbound_url_ssrf(fine, true).await.is_ok(), "{fine}");
        }
        assert!(validate_outbound_url_ssrf("http://localhost:1", false).await.is_err());
        assert!(validate_outbound_url_ssrf("https://127.0.0.1", false).await.is_err());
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

    #[test]
    fn private_addresses_are_found_in_every_form_that_carries_them() {
        for inside in [
            "0.1.2.3",
            "240.0.0.1",
            "::10.0.0.1",
            "64:ff9b::a9fe:a9fe", // 169.254.169.254 through NAT64
            "64:ff9b:1::1",
            "2002:a00:1::1", // 10.0.0.1 through 6to4
            "fec0::1",
        ] {
            assert!(is_blocked_ssrf_ip(inside.parse().unwrap(), true), "{inside}");
        }
        for outside in ["1.1.1.1", "64:ff9b::101:101", "2606:4700:4700::1111"] {
            assert!(!is_blocked_ssrf_ip(outside.parse().unwrap(), false), "{outside}");
        }
        assert!(!is_blocked_ssrf_ip("::1".parse().unwrap(), true));
        assert!(is_blocked_ssrf_ip("::1".parse().unwrap(), false));
    }

    #[tokio::test]
    async fn client_builder_ignores_system_proxy_env_vars() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        if let Ok(port) = std::env::var("GUARD_PROXY_CHILD_PORT") {
            let client = client_builder().build().unwrap();
            let resp = client.get(format!("http://localhost:{port}/direct")).send().await.unwrap();
            assert_eq!(resp.status(), reqwest::StatusCode::OK);
            assert_eq!(resp.text().await.unwrap(), "direct-ok");
            return;
        }

        let target = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target_port = target.local_addr().unwrap().port();
        let trap = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let trap_port = trap.local_addr().unwrap().port();
        let trap_hits = Arc::new(AtomicUsize::new(0));
        let trap_hits_bg = Arc::clone(&trap_hits);

        let target_task = tokio::spawn(async move {
            if let Ok((mut sock, _)) = target.accept().await {
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\ndirect-ok")
                    .await;
            }
        });
        let trap_task = tokio::spawn(async move {
            if let Ok((mut sock, _)) = trap.accept().await {
                trap_hits_bg.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 418 I'm a teapot\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntrap")
                    .await;
            }
        });

        let exe = std::env::current_exe().unwrap();
        let proxy_url = format!("http://127.0.0.1:{trap_port}");
        let out = tokio::task::spawn_blocking(move || {
            std::process::Command::new(exe)
                .args(["--exact", "net::tests::client_builder_ignores_system_proxy_env_vars", "--nocapture"])
                .env("GUARD_PROXY_CHILD_PORT", target_port.to_string())
                .env("HTTP_PROXY", &proxy_url)
                .env("http_proxy", &proxy_url)
                .env("ALL_PROXY", &proxy_url)
                .env("NO_PROXY", "")
                .output()
                .unwrap()
        })
        .await
        .unwrap();

        trap_task.abort();
        let _ = target_task.await;
        assert!(
            out.status.success(),
            "child failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(trap_hits.load(Ordering::SeqCst), 0, "proxy must never receive traffic from client_builder()");
    }
}
