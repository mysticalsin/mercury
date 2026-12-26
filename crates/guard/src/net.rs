//! Outbound request guard: DNS resolution plus private, metadata and mapped address blocking.

use std::future::Future;
use std::time::Duration;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// Returns true when an IP address is private, link-local, metadata, multicast, or unspecified.
pub fn is_blocked_ssrf_ip(ip: IpAddr, allow_loopback: bool) -> bool {
    // On a server its own machine is inside the network, whatever the caller expects.
    let allow_loopback = allow_loopback && !crate::policy::on_server();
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

/// Where clouds hand out keys to their own machines. Nothing opens these.
pub fn hands_out_keys(ip: IpAddr) -> bool {
    let v4 = |ip: Ipv4Addr| ip.is_link_local() || ip == Ipv4Addr::new(100, 100, 100, 200);
    match ip {
        IpAddr::V4(ip) => v4(ip),
        IpAddr::V6(ip) => {
            inner_ipv4(ip).is_some_and(v4) || ip.is_unicast_link_local() || ip.segments()[..2] == [0xfd00, 0xec2]
        }
    }
}

/// Whether a client may not connect to what `host` was looked up as.
pub fn refused_answer(host: &str, ip: IpAddr) -> bool {
    is_blocked_ssrf_ip(ip, host == "localhost")
}

/// The same for the client of a model, which may also reach what the start of a server named.
pub fn refused_model_answer(host: &str, ip: IpAddr) -> bool {
    refused_answer(host, ip) && (hands_out_keys(ip) || !crate::policy::host_named_inside(host))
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
struct GuardedDns(fn(&str, IpAddr) -> bool);

impl Resolve for GuardedDns {
    fn resolve(&self, name: Name) -> Resolving {
        let refused = self.0;
        Box::pin(async move {
            let host = name.as_str();
            let lookup = tokio::time::timeout(LOOKUP_LIMIT, tokio::net::lookup_host((host, 0)));
            let found: Vec<SocketAddr> = lookup.await??.collect();
            if found.iter().any(|addr| refused(host, addr.ip())) {
                return Err(format!("SSRF guard blocked host '{host}'").into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// Starting point for every outbound client: no redirects and guarded name resolution.
pub fn client_builder() -> reqwest::ClientBuilder {
    guarded(refused_answer)
}

/// The same for the client of a model.
pub fn model_client_builder() -> reqwest::ClientBuilder {
    guarded(refused_model_answer)
}

fn guarded(refused: fn(&str, IpAddr) -> bool) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(Arc::new(GuardedDns(refused)))
}

const LOOKUP_LIMIT: Duration = Duration::from_secs(8);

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
    // Only a test puts one of its own servers where a public one would stand.
    if allow_http_loopback && crate::policy::stands_in(&url) {
        return Ok(trimmed.to_string());
    }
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
    let allowed = is_literal_loopback && allow_http_loopback;
    check_name(name, allowed, tokio::net::lookup_host((name, 0)), LOOKUP_LIMIT).await?;
    Ok(trimmed.to_string())
}

/// [`validate_outbound_url_ssrf`] for the address of a model: a local one, or one that whoever
/// runs this server named.
pub async fn validate_model_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    let named = url::Url::parse(trimmed).is_ok_and(|url| {
        url.username().is_empty() && url.password().is_none() && crate::policy::named_inside(&url)
    });
    if named {
        return Ok(trimmed.to_string());
    }
    validate_outbound_url_ssrf(raw_url, true).await
}

/// Refuses a name that resolves to a blocked address, or whose lookup does not end. A name that
/// cannot be resolved is left to the client, which asks [`GuardedDns`] again.
async fn check_name<I: Iterator<Item = SocketAddr>>(
    name: &str,
    allow_loopback: bool,
    lookup: impl Future<Output = std::io::Result<I>>,
    limit: Duration,
) -> Result<(), String> {
    let slow = || format!("The address of '{name}' could not be looked up in time.");
    let found = tokio::time::timeout(limit, lookup).await.map_err(|_| slow())?;
    for sock in found.into_iter().flatten() {
        if is_blocked_ssrf_ip(sock.ip(), allow_loopback) {
            return Err(format!("SSRF guard blocked host '{name}' resolving to private/metadata IP {}", sock.ip()));
        }
    }
    Ok(())
}

fn literal(ip: IpAddr, allow_loopback: bool, url: &str) -> Result<String, String> {
    if is_blocked_ssrf_ip(ip, allow_loopback) {
        return Err(format!("SSRF guard blocked private/metadata IP: {ip}"));
    }
    Ok(url.to_string())
}

/// Unconditionally blocked cloud metadata & link-local addresses (IMDSv1/v2, AWS/GCP/Azure/Alibaba).
pub fn is_metadata_or_link_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let oct = v4.octets();
            v4.is_link_local() || v4.is_broadcast() || oct[0] == 0 || oct == [100, 100, 100, 200]
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return false;
            }
            if let Some(inner) = inner_ipv4(v6)
                && is_metadata_or_link_local(IpAddr::V4(inner))
            {
                return true;
            }
            let seg = v6.segments();
            (seg[0] & 0xffc0) == 0xfe80 || seg == [0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254]
        }
    }
}

fn ip_in_cidr(ip: IpAddr, cidr: &str) -> bool {
    let Some((net_str, prefix_str)) = cidr.trim().split_once('/') else {
        return false;
    };
    let Ok(prefix) = prefix_str.parse::<u32>() else {
        return false;
    };
    match (ip, net_str.parse::<IpAddr>()) {
        (IpAddr::V4(addr), Ok(IpAddr::V4(net))) if prefix <= 32 => {
            if prefix == 0 {
                return true;
            }
            let mask = !0u32 << (32 - prefix);
            (u32::from(addr) & mask) == (u32::from(net) & mask)
        }
        (IpAddr::V6(addr), Ok(IpAddr::V6(net))) if prefix <= 128 => {
            if prefix == 0 {
                return true;
            }
            let mask = !0u128 << (128 - prefix);
            (u128::from(addr) & mask) == (u128::from(net) & mask)
        }
        _ => false,
    }
}

/// Evaluates whether a resolved IP is permitted under an enterprise `EgressPolicy`.
pub fn is_ip_allowed_by_policy(ip: IpAddr, host: &str, policy: &workspace_core::tenant::EgressPolicy) -> bool {
    use workspace_core::tenant::EgressPolicy;
    if is_metadata_or_link_local(ip) {
        return false;
    }
    match policy {
        EgressPolicy::AirGapped => false,
        EgressPolicy::SaasStrict => !is_blocked_ssrf_ip(ip, false),
        EgressPolicy::LocalLoopback => {
            let allow_loopback = host.eq_ignore_ascii_case("localhost")
                || host == "127.0.0.1"
                || host == "::1"
                || host == "[::1]";
            !is_blocked_ssrf_ip(ip, allow_loopback)
        }
        EgressPolicy::OnPremAllowlist { allowed_cidrs, allowed_hosts } => {
            if ip.is_multicast() || ip.is_unspecified() {
                return false;
            }
            if allowed_cidrs.iter().any(|c| ip_in_cidr(ip, c)) {
                return true;
            }
            allowed_hosts.iter().any(|h| h.eq_ignore_ascii_case(host)) && !is_blocked_ssrf_ip(ip, false)
        }
    }
}

static DEFAULT_EGRESS_POLICY: std::sync::LazyLock<std::sync::RwLock<workspace_core::tenant::EgressPolicy>> =
    std::sync::LazyLock::new(|| std::sync::RwLock::new(workspace_core::tenant::EgressPolicy::LocalLoopback));

static TENANT_EGRESS_POLICIES: std::sync::LazyLock<
    std::sync::RwLock<std::collections::HashMap<String, workspace_core::tenant::EgressPolicy>>,
> = std::sync::LazyLock::new(|| std::sync::RwLock::new(std::collections::HashMap::new()));

pub fn egress_policy_for(
    mode: workspace_core::tenant::DeploymentMode,
    air_gapped: bool,
) -> workspace_core::tenant::EgressPolicy {
    use workspace_core::tenant::{DeploymentMode, EgressPolicy};
    if air_gapped {
        return EgressPolicy::AirGapped;
    }
    match mode {
        DeploymentMode::LocalDesktop => EgressPolicy::LocalLoopback,
        DeploymentMode::SaasMultiTenant => EgressPolicy::SaasStrict,
        DeploymentMode::OnPremSilo => {
            let cidrs: Vec<String> = std::env::var("MERCURY_EGRESS_ALLOW_CIDRS")
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
            let hosts: Vec<String> = std::env::var("MERCURY_EGRESS_ALLOW_HOSTS")
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
            if cidrs.is_empty() && hosts.is_empty() {
                EgressPolicy::SaasStrict
            } else {
                EgressPolicy::OnPremAllowlist { allowed_cidrs: cidrs, allowed_hosts: hosts }
            }
        }
    }
}

pub fn set_default_egress_policy(policy: workspace_core::tenant::EgressPolicy) {
    *DEFAULT_EGRESS_POLICY.write().unwrap_or_else(|e| e.into_inner()) = policy;
}

pub fn active_default_egress_policy() -> workspace_core::tenant::EgressPolicy {
    DEFAULT_EGRESS_POLICY.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn set_tenant_egress_policy(tenant_id: &str, policy: workspace_core::tenant::EgressPolicy) {
    TENANT_EGRESS_POLICIES
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .insert(tenant_id.to_string(), policy);
}

pub fn active_egress_policy_for_tenant(tenant_id: &str) -> workspace_core::tenant::EgressPolicy {
    TENANT_EGRESS_POLICIES
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(tenant_id)
        .cloned()
        .unwrap_or_else(active_default_egress_policy)
}

struct PolicyGuardedDns {
    policy: workspace_core::tenant::EgressPolicy,
}

impl Resolve for PolicyGuardedDns {
    fn resolve(&self, name: Name) -> Resolving {
        let policy = self.policy.clone();
        Box::pin(async move {
            let host = name.as_str();
            if matches!(policy, workspace_core::tenant::EgressPolicy::AirGapped) {
                return Err(format!("Air-gapped egress policy blocked outbound host '{host}'").into());
            }
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host, 0)).await?.collect();
            if found.is_empty() || found.iter().any(|addr| !is_ip_allowed_by_policy(addr.ip(), host, &policy)) {
                return Err(format!("SSRF guard blocked host '{host}'").into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

pub fn client_builder_with_policy(policy: workspace_core::tenant::EgressPolicy) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(Arc::new(PolicyGuardedDns { policy }))
}

pub fn client_builder_for_tenant(tenant_id: &str) -> reqwest::ClientBuilder {
    client_builder_with_policy(active_egress_policy_for_tenant(tenant_id))
}

pub async fn validate_outbound_url_for_tenant(raw_url: &str, tenant_id: &str) -> Result<String, String> {
    validate_outbound_url_with_policy(raw_url, &active_egress_policy_for_tenant(tenant_id)).await
}

pub async fn validate_outbound_url_with_policy(
    raw_url: &str,
    policy: &workspace_core::tenant::EgressPolicy,
) -> Result<String, String> {
    use workspace_core::tenant::EgressPolicy;
    if matches!(policy, EgressPolicy::AirGapped) {
        return Err("Air-gapped deployment policy blocks all outbound network requests.".into());
    }
    let trimmed = raw_url.trim().trim_end_matches('/');
    let allow_http_loopback = matches!(policy, EgressPolicy::LocalLoopback);
    let url = url::Url::parse(trimmed)
        .map_err(|_| "Outbound URL must use https:// (or http://localhost in local desktop mode).".to_string())?;
    if url.scheme() != "https" && !(allow_http_loopback && url.scheme() == "http") {
        return Err("Outbound URL must use https://.".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Malformed URL authority (userinfo '@' is forbidden).".into());
    }
    let host = url.host().ok_or("Malformed URL authority (no host).")?;
    let host_str = url.host_str().unwrap_or("");
    if url.scheme() == "http" {
        let is_loopback = match host {
            url::Host::Domain(name) => name.eq_ignore_ascii_case("localhost"),
            url::Host::Ipv4(ip) => ip == Ipv4Addr::LOCALHOST,
            url::Host::Ipv6(ip) => ip == Ipv6Addr::LOCALHOST,
        };
        if !is_loopback {
            return Err("Plaintext http:// is only allowed for localhost / 127.0.0.1.".into());
        }
    }
    match host {
        url::Host::Ipv4(ip) => {
            if !is_ip_allowed_by_policy(IpAddr::V4(ip), host_str, policy) {
                return Err(format!("Egress policy blocked IP: {ip}"));
            }
        }
        url::Host::Ipv6(ip) => {
            if !is_ip_allowed_by_policy(IpAddr::V6(ip), host_str, policy) {
                return Err(format!("Egress policy blocked IP: {ip}"));
            }
        }
        url::Host::Domain(name) => {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((name, 0))
                .await
                .map_err(|_| format!("DNS resolution failed for host '{name}' (fail-closed)."))?
                .collect();
            if addrs.is_empty() {
                return Err(format!("DNS returned no addresses for host '{name}' (fail-closed)."));
            }
            for sock in addrs {
                if !is_ip_allowed_by_policy(sock.ip(), name, policy) {
                    return Err(format!("Egress policy blocked host '{name}' resolving to {}", sock.ip()));
                }
            }
        }
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn egress_policy_enforces_airgap_onprem_allowlist_and_imds_hard_deny() {
        use workspace_core::tenant::EgressPolicy;
        assert!(!is_ip_allowed_by_policy("1.1.1.1".parse().unwrap(), "one.one.one.one", &EgressPolicy::AirGapped));
        let onprem = EgressPolicy::OnPremAllowlist {
            allowed_cidrs: vec!["10.20.0.0/16".into()],
            allowed_hosts: vec!["llm.internal".into()],
        };
        assert!(is_ip_allowed_by_policy("10.20.4.5".parse().unwrap(), "llm.internal", &onprem));
        assert!(!is_ip_allowed_by_policy("169.254.169.254".parse().unwrap(), "llm.internal", &onprem));
        assert!(!is_ip_allowed_by_policy("10.99.1.1".parse().unwrap(), "other.internal", &onprem));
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
    async fn a_name_lookup_that_never_ends_is_given_up() {
        let never = std::future::pending::<std::io::Result<std::vec::IntoIter<SocketAddr>>>();
        let checked = check_name("slow.invalid", false, never, Duration::from_millis(20));
        let ended = tokio::time::timeout(Duration::from_secs(5), checked).await.expect("the lookup has no limit");
        assert!(ended.unwrap_err().contains("slow.invalid"));
    }

    #[tokio::test]
    async fn guarded_dns_refuses_private_answers_but_allows_localhost() {
        let own_name = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
        for name in ["ip6-localhost", own_name.trim()].into_iter().filter(|name| !name.is_empty()) {
            // Machines differ in which of these names exist. Any that resolves privately must be refused.
            let Ok(found) = tokio::net::lookup_host((name, 0)).await else { continue };
            if found.into_iter().any(|addr| is_blocked_ssrf_ip(addr.ip(), false)) {
                assert!(GuardedDns(refused_answer).resolve(name.parse().unwrap()).await.is_err(), "{name}");
            }
        }
        assert!(GuardedDns(refused_answer).resolve("localhost".parse().unwrap()).await.is_ok());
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
}
