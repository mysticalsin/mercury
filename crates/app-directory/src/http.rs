//! The only way out of this crate: guarded addresses, no redirects, bounded time and size.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use guard::net::{refused_answer, validate_outbound_url_ssrf};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{ACCEPT, HeaderMap, RETRY_AFTER, WWW_AUTHENTICATE};
use reqwest::{Client, Method, Response};
use serde_json::Value;
use url::{Host, Url};

use crate::error::{Error, Result, refuse};

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub time: Duration,
    pub size: usize,
}

impl Limits {
    pub const fn new(seconds: u64, size: usize) -> Self {
        Self {
            time: Duration::from_secs(seconds),
            size,
        }
    }
}

/// Sign-in metadata and token answers are small and quick.
pub const SMALL: Limits = Limits::new(15, 512 * 1024);
/// App requests and tool calls.
pub const WORK: Limits = Limits::new(60, 4 * 1024 * 1024);

pub enum Body {
    Empty,
    Json(Value),
    Form(Vec<(String, String)>),
}

pub struct Reply {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }

    pub fn header(&self, name: impl reqwest::header::AsHeaderName) -> &str {
        text(&self.headers, name)
    }
}

pub(crate) fn text(headers: &HeaderMap, name: impl reqwest::header::AsHeaderName) -> &str {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
}

/// Checks the address again at connect time, so a name cannot change its answer after the first check.
struct Resolver;

impl Resolve for Resolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if found.iter().any(|a| refused_answer(name.as_str(), a.ip())) {
                return Err("private address".into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

pub struct Http {
    client: Client,
    /// Ignores proxy settings, which could carry a request to this computer elsewhere.
    home: Client,
    /// How this app introduces itself: user agent, MCP client name and OAuth client name.
    pub name: String,
    /// For app requests and tool calls.
    pub work: Limits,
    /// Read before every request. While true, nothing leaves this computer.
    pub on_device_only: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl Http {
    pub fn new(name: &str, work: Limits) -> Result<Self> {
        let builder = || {
            Client::builder()
                .user_agent(format!("{name}/{}", env!("CARGO_PKG_VERSION")))
                .redirect(reqwest::redirect::Policy::none())
                .dns_resolver(Arc::new(Resolver))
                .connect_timeout(Duration::from_secs(10))
                .referer(false)
        };
        let built = |e: reqwest::Error| Error::Storage(e.to_string());
        Ok(Self {
            client: builder().build().map_err(built)?,
            home: builder().no_proxy().build().map_err(built)?,
            name: name.into(),
            work,
            on_device_only: Arc::new(|| false),
        })
    }

    /// Sends one request and returns once the headers arrive. `local` permits this computer's own address.
    pub async fn open(
        &self,
        method: Method,
        url: &Url,
        headers: HeaderMap,
        body: Body,
        local: bool,
        time: Duration,
    ) -> Result<Response> {
        let host = url.host_str().unwrap_or("This address").to_string();
        let client = if is_loopback(url) {
            &self.home
        } else if (self.on_device_only)() {
            return Err(Error::OnDeviceOnly(host));
        } else {
            &self.client
        };
        check(url, local).await?;
        let mut request = client.request(method, url.clone()).timeout(time);
        request = match body {
            Body::Empty => request,
            Body::Json(value) => request.json(&value),
            Body::Form(pairs) => request.form(&pairs),
        };
        // Set last, so nothing above can replace a credential.
        let response = request
            .headers(headers)
            .send()
            .await
            .map_err(|e| failure(&host, &e))?;
        if response.status().is_redirection() {
            return Err(Error::Redirected(host));
        }
        Ok(response)
    }

    pub async fn send(
        &self,
        method: Method,
        url: &Url,
        headers: HeaderMap,
        body: Body,
        local: bool,
        limits: Limits,
    ) -> Result<Reply> {
        let host = url.host_str().unwrap_or("This address").to_string();
        let answer = async {
            let response = self
                .open(method, url, headers, body, local, limits.time)
                .await?;
            let (status, headers) = (response.status().as_u16(), response.headers().clone());
            Ok(Reply {
                status,
                headers,
                body: read(response, limits.size).await?,
            })
        };
        tokio::time::timeout(limits.time, answer)
            .await
            .unwrap_or(Err(Error::Timeout(host)))
    }

    /// `None` when the address holds no JSON document.
    pub async fn document(&self, url: &Url, local: bool) -> Result<Option<Value>> {
        let headers = HeaderMap::from_iter([(ACCEPT, "application/json".parse().expect("static"))]);
        let reply = match self
            .send(Method::GET, url, headers, Body::Empty, local, SMALL)
            .await
        {
            Err(Error::Redirected(_)) => return Ok(None),
            other => other?,
        };
        Ok(reply
            .json()
            .filter(|v| reply.status == 200 && v.is_object()))
    }
}

pub(crate) fn failure(host: &str, error: &reqwest::Error) -> Error {
    if error.is_timeout() {
        Error::Timeout(host.into())
    } else {
        Error::Unreachable(host.into())
    }
}

pub(crate) async fn read(response: Response, limit: usize) -> Result<Vec<u8>> {
    let host = response
        .url()
        .host_str()
        .unwrap_or("This address")
        .to_string();
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| failure(&host, &e))?;
        if body.len() + chunk.len() > limit {
            return Err(Error::TooLarge(host));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// This computer, or a service that whoever runs this server named.
pub fn is_loopback(url: &Url) -> bool {
    match url.host() {
        _ if guard::policy::named_inside(url) => true,
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// https to a public address, or this computer when `local`.
pub async fn check(url: &Url, local: bool) -> Result<()> {
    if !url.username().is_empty() || url.password().is_some() {
        return refuse("An address may not contain a user name or password.");
    }
    if is_loopback(url) {
        let allowed = !guard::policy::on_server() || guard::policy::named_inside(url);
        return if local && allowed && matches!(url.scheme(), "http" | "https") {
            Ok(())
        } else {
            refuse("A remote service may not send Mercury to an address on this computer.")
        };
    }
    if url.scheme() != "https" {
        return refuse("Use an https address. Plain http is only for services on this computer.");
    }
    match validate_outbound_url_ssrf(url.as_str(), false).await {
        Ok(_) => Ok(()),
        Err(reason) => {
            tracing::warn!("outbound address refused: {reason}");
            refuse(format!(
                "{} is a private or reserved address. Mercury only connects to public addresses and to this computer.",
                url.host_str().unwrap_or("This")
            ))
        }
    }
}

/// Turns a non-2xx answer into something readable without echoing a whole page.
pub(crate) fn answer(host: &str, reply: &Reply) -> Error {
    if reply.status == 401 {
        return Error::Unauthorized(reply.header(WWW_AUTHENTICATE).into());
    }
    let mut message = reply
        .json()
        .as_ref()
        .and_then(reason)
        .unwrap_or_else(|| "no explanation was given.".into());
    if reply.status == 429 {
        let wait = reply.header(RETRY_AFTER);
        message = if wait.is_empty() {
            "too many requests. Try again later.".into()
        } else {
            format!("too many requests. Try again in {wait} seconds.")
        };
    }
    Error::Answer {
        from: host.into(),
        code: reply.status.into(),
        message,
    }
}

fn reason(value: &Value) -> Option<String> {
    let found = [
        "/error_description",
        "/error/message",
        "/message",
        "/errors/0/message",
        "/errors/0/detail",
        "/detail",
        "/title",
        "/error",
    ]
    .iter()
    .find_map(|at| value.pointer(at).and_then(Value::as_str))?;
    Some(found.chars().take(300).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn refused(url: &str, local: bool) -> bool {
        check(&Url::parse(url).unwrap(), local).await.is_err()
    }

    #[tokio::test]
    async fn only_public_https_and_this_computer() {
        for url in [
            "http://example.com/",
            "https://10.0.0.5/",
            "https://169.254.169.254/",
            "https://[::ffff:10.0.0.1]/",
            "https://[fd00::1]/",
            "https://me@example.com/",
            "ftp://example.com/",
        ] {
            assert!(refused(url, true).await, "{url}");
        }
        assert!(!refused("http://127.0.0.1:9/", true).await);
        assert!(!refused("http://localhost:9/", true).await);
        assert!(refused("http://127.0.0.1:9/", false).await);
        assert!(refused("https://localhost/", false).await);
    }

    #[tokio::test]
    async fn the_resolver_refuses_names_that_point_inside() {
        let ask = |name: &str| Resolver.resolve(name.parse().unwrap());
        assert!(ask("localhost").await.is_ok());
        assert!(ask("93.184.215.14").await.is_ok());
        // Any other name that leads here or into a private network is refused.
        for inside in ["127.0.0.1", "10.0.0.5", "169.254.169.254"] {
            assert!(ask(inside).await.is_err(), "{inside}");
        }
    }
}
