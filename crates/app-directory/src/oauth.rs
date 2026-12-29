//! OAuth 2.1 for a native client: discovery, registration, PKCE, loopback redirect, refresh and revocation.

use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures::StreamExt;
use futures::stream::FuturesUnordered;
use reqwest::Method;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap};
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

use crate::directory::{Endpoints, Values, basic, fill, parse};
use crate::error::{Error, Result, refuse};
use crate::http::{Body, Http, SMALL, answer, check, is_loopback};

/// Used when a vendor compares the redirect address exactly and the person has to register it.
pub const OWN_CLIENT_REDIRECT: &str = "http://127.0.0.1:47219/callback";
/// Refresh this long before the token ends.
const EARLY: i64 = 60_000;

/// An authorization server, from its metadata or from the vendor's documentation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    /// Empty when the vendor documents no issuer.
    pub issuer: String,
    pub authorize: String,
    pub token: String,
    pub register: Option<String>,
    pub revoke: Option<String>,
    pub scopes: Vec<String>,
    /// `token_endpoint_auth_methods_supported`.
    pub auth: Vec<String>,
    /// The server always sends `iss` on the redirect.
    pub names_itself: bool,
    /// Runs on this computer.
    pub local: bool,
}

/// What to ask for, and from whom.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    pub server: Server,
    /// RFC 8707 resource indicator.
    pub resource: Option<String>,
    pub scopes: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Client {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
    /// Send the secret in the Basic header. Otherwise it goes in the form.
    #[serde(default)]
    pub basic: bool,
}

/// Everything needed to use and renew access. Only ever stored sealed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Grant {
    pub access: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<String>,
    /// Milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<i64>,
    pub token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoke: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
    pub client: Client,
    #[serde(default)]
    pub scopes: Vec<String>,
}

impl Grant {
    pub fn stale(&self) -> bool {
        self.expires.is_some_and(|at| at - EARLY <= now())
    }
}

pub(crate) fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn random() -> Result<String> {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| Error::Storage("no secure random numbers are available.".into()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// PKCE verifier and its S256 challenge.
pub fn pkce() -> Result<(String, String)> {
    let verifier = random()?;
    let challenge = URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_bytes()));
    Ok((verifier, challenge))
}

pub fn state() -> Result<String> {
    random()
}

/// Reads one parameter of a `WWW-Authenticate: Bearer` header.
pub fn parameter(challenge: &str, name: &str) -> Option<String> {
    let mut rest = challenge.trim_start();
    if let Some((scheme, after)) = rest.split_once(' ')
        && !scheme.contains('=')
    {
        rest = after;
    }
    while let Some((key, after)) = rest.split_once('=') {
        let (value, tail) = match after.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"')?,
            None => after.split_once(',').unwrap_or((after, "")),
        };
        if key.trim_matches([' ', ',']).eq_ignore_ascii_case(name) {
            return Some(value.trim().into());
        }
        rest = tail;
    }
    None
}

fn words(value: &str) -> Vec<String> {
    value.split_whitespace().map(String::from).collect()
}

fn list(value: &Value, key: &str) -> Vec<String> {
    value[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect()
}

fn known(value: &Value, key: &str) -> Option<String> {
    value[key]
        .as_str()
        .filter(|v| !v.is_empty())
        .map(String::from)
}

fn beside(url: &Url, name: &str) -> Vec<Url> {
    let path = url.path().trim_matches('/');
    let mut found = Vec::new();
    for path in if path.is_empty() {
        vec![String::new()]
    } else {
        vec![format!("/{path}"), String::new()]
    } {
        let mut at = url.clone();
        at.set_query(None);
        at.set_path(&format!("/.well-known/{name}{path}"));
        found.push(at);
    }
    found
}

/// Finds out how a server wants people to sign in. `None` means it published nothing.
pub async fn discover(http: &Http, server: &Url, challenge: &str) -> Result<Option<Target>> {
    let local = is_loopback(server);
    let mut places = beside(server, "oauth-protected-resource");
    if let Some(named) = parameter(challenge, "resource_metadata") {
        places.insert(0, parse(&named)?);
    }
    let mut resource = None;
    for place in places {
        if let Some(found) = http.document(&place, local).await?
            && !list(&found, "authorization_servers").is_empty()
        {
            resource = Some(found);
            break;
        }
    }
    let Some(resource) = resource else {
        // Servers from before 2025-06-18 publish only their own authorization metadata.
        let mut root = server.clone();
        root.set_path("");
        root.set_query(None);
        let origin = root.as_str().trim_end_matches('/').to_string();
        let found = metadata(http, &origin, local).await?;
        let scopes = parameter(challenge, "scope")
            .map(|s| words(&s))
            .unwrap_or_default();
        return Ok(found.map(|server| Target {
            server,
            resource: None,
            scopes,
        }));
    };
    let named = known(&resource, "resource").unwrap_or_else(|| server.to_string());
    if !covers(&parse(&named)?, server) {
        return refuse(format!(
            "{} describes a sign-in for another address, so Mercury stopped.",
            server.host_str().unwrap_or("This server")
        ));
    }
    let issuer = list(&resource, "authorization_servers").swap_remove(0);
    let Some(auth) = metadata(http, &issuer, local).await? else {
        return refuse(format!(
            "The sign-in service {issuer} publishes no usable metadata."
        ));
    };
    let mut scopes = parameter(challenge, "scope")
        .map(|s| words(&s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| list(&resource, "scopes_supported"));
    // Without it many servers give no refresh token, and the person would have to sign in every hour.
    if auth.scopes.iter().any(|s| s == "offline_access")
        && !scopes.iter().any(|s| s == "offline_access")
    {
        scopes.push("offline_access".into());
    }
    Ok(Some(Target {
        server: auth,
        resource: Some(named),
        scopes,
    }))
}

/// RFC 9728: metadata counts only for the address it names. Many servers name a path above theirs.
fn covers(resource: &Url, server: &Url) -> bool {
    let below = server
        .path()
        .strip_prefix(resource.path().trim_end_matches('/'));
    resource.origin() == server.origin()
        && below.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

async fn metadata(http: &Http, issuer: &str, local: bool) -> Result<Option<Server>> {
    let at = parse(issuer)?;
    let mut places = beside(&at, "oauth-authorization-server");
    let path = at.path().trim_matches('/').to_string();
    places.truncate(1);
    places.push(beside(&at, "openid-configuration").swap_remove(0));
    if !path.is_empty() {
        let mut appended = at.clone();
        appended.set_path(&format!("/{path}/.well-known/openid-configuration"));
        places.push(appended);
    }
    for place in places {
        let Some(found) = http.document(&place, local).await? else {
            continue;
        };
        let (Some(authorize), Some(token)) = (
            known(&found, "authorization_endpoint"),
            known(&found, "token_endpoint"),
        ) else {
            continue;
        };
        if found["issuer"].as_str() != Some(issuer) {
            return refuse(format!(
                "The metadata of {issuer} names a different sign-in service, so Mercury stopped."
            ));
        }
        if !list(&found, "code_challenge_methods_supported")
            .iter()
            .any(|m| m == "S256")
        {
            return refuse(format!(
                "{issuer} does not support PKCE with S256, which Mercury requires."
            ));
        }
        return Ok(Some(Server {
            issuer: issuer.into(),
            authorize,
            token,
            register: known(&found, "registration_endpoint"),
            revoke: known(&found, "revocation_endpoint"),
            scopes: list(&found, "scopes_supported"),
            auth: list(&found, "token_endpoint_auth_methods_supported"),
            names_itself: found["authorization_response_iss_parameter_supported"] == true,
            local,
        }));
    }
    Ok(None)
}

impl Server {
    /// Mercury prefers no secret, because it could not keep one private.
    fn style(&self) -> &str {
        let offers = |m: &&str| self.auth.iter().any(|a| a == m);
        ["none", "client_secret_basic", "client_secret_post"]
            .into_iter()
            .find(offers)
            .unwrap_or("none")
    }

    /// A client the person created in the vendor's settings.
    pub fn own_client(&self, id: &str, secret: Option<&str>) -> Client {
        let post = self.auth.iter().any(|a| a == "client_secret_post");
        let basic = self.auth.iter().any(|a| a == "client_secret_basic");
        Client {
            id: id.into(),
            secret: secret.map(String::from),
            basic: basic && !post,
        }
    }
}

/// Dynamic client registration for this one sign-in. Returns the client and the redirect it was given.
pub async fn register(http: &Http, target: &Target, redirect: &str) -> Result<(Client, String)> {
    let Some(endpoint) = &target.server.register else {
        return refuse(format!(
            "{} does not let apps register themselves. Use another way to connect.",
            target.server.issuer
        ));
    };
    let url = parse(endpoint)?;
    // RFC 8252 names 127.0.0.1. Some servers only know the word localhost.
    let other = redirect.replacen("//127.0.0.1:", "//localhost:", 1);
    let mut last = Error::Missing;
    for redirect in [redirect, &other] {
        // A server's return address is a page on the web, not one of this computer.
        let here = ["http://127.0.0.1", "http://localhost"].iter().any(|start| redirect.starts_with(start));
        let mut wish = json!({
            "client_name": http.name,
            "redirect_uris": [redirect],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": target.server.style(),
            "application_type": if here { "native" } else { "web" },
        });
        if !target.scopes.is_empty() {
            wish["scope"] = target.scopes.join(" ").into();
        }
        let reply = http
            .send(
                Method::POST,
                &url,
                HeaderMap::new(),
                Body::Json(wish),
                target.server.local,
                SMALL,
            )
            .await?;
        let given = reply.json().unwrap_or_default();
        if let (200 | 201, Some(id)) = (reply.status, known(&given, "client_id")) {
            let style = known(&given, "token_endpoint_auth_method")
                .unwrap_or_else(|| target.server.style().into());
            let secret = known(&given, "client_secret").filter(|_| style != "none");
            return Ok((
                Client {
                    id,
                    secret,
                    basic: style != "client_secret_post",
                },
                redirect.into(),
            ));
        }
        last = answer(url.host_str().unwrap_or_default(), &reply);
        if reply.status != 400 || !String::from_utf8_lossy(&reply.body).contains("redirect") {
            break;
        }
    }
    Err(last)
}

pub struct Request<'a> {
    pub target: &'a Target,
    pub client: &'a Client,
    pub redirect: &'a str,
    pub state: &'a str,
    pub challenge: &'a str,
    pub extra: &'a BTreeMap<String, String>,
}

/// The page the person opens in their browser.
pub async fn authorize_url(request: &Request<'_>) -> Result<Url> {
    let mut url = parse(&request.target.server.authorize)?;
    check(&url, request.target.server.local).await?;
    let mut query = url.query_pairs_mut();
    query
        .append_pair("response_type", "code")
        .append_pair("client_id", &request.client.id)
        .append_pair("redirect_uri", request.redirect)
        .append_pair("state", request.state)
        .append_pair("code_challenge", request.challenge)
        .append_pair("code_challenge_method", "S256");
    if !request.target.scopes.is_empty() {
        query.append_pair("scope", &request.target.scopes.join(" "));
    }
    if let Some(resource) = &request.target.resource {
        query.append_pair("resource", resource);
    }
    for (name, value) in request.extra {
        query.append_pair(name, value);
    }
    drop(query);
    Ok(url)
}

/// Waits on this computer for the browser to come back.
pub struct Listener {
    tcp: TcpListener,
    pub redirect: String,
    path: String,
}

impl Listener {
    /// A free port, or the exact address a vendor has on file.
    pub async fn open(fixed: Option<&str>) -> Result<Self> {
        let mut url = parse(fixed.unwrap_or("http://127.0.0.1:0/callback"))?;
        let port = url.port().unwrap_or(0);
        let tcp = TcpListener::bind(("127.0.0.1", port)).await.map_err(|_| {
            Error::Refused(format!(
                "Port {port} is in use by another program. Close it and connect again."
            ))
        })?;
        let port = tcp
            .local_addr()
            .map_err(|e| Error::Storage(e.to_string()))?
            .port();
        url.set_port(Some(port))
            .map_err(|()| Error::Invalid("This redirect address can’t be used.".into()))?;
        Ok(Self {
            tcp,
            path: url.path().into(),
            redirect: url.into(),
        })
    }

    /// Returns the authorization code. Requests with a wrong state are turned away and the wait goes on.
    pub async fn code(&self, state: &str, server: &Server) -> Result<String> {
        // Browsers open idle connections ahead of time, so one that stays silent must not block the next.
        let mut reading = FuturesUnordered::new();
        loop {
            let (mut stream, target) = tokio::select! {
                Ok((stream, _)) = self.tcp.accept() => {
                    reading.push(tokio::time::timeout(Duration::from_secs(10), request_target(stream)));
                    continue;
                }
                // One that closed or said nothing is dropped, and the others are still read.
                Some(done) = reading.next() => match done {
                    Ok(Some(found)) => found,
                    _ => continue,
                },
                else => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            };
            let Ok(url) = Url::parse(&format!("http://127.0.0.1{target}")) else {
                continue;
            };
            let query: BTreeMap<String, String> = url.query_pairs().into_owned().collect();
            let own = url.path() == self.path && query.get("state").is_some_and(|s| s == state);
            if !own {
                page(
                    &mut stream,
                    "400 Bad Request",
                    "This page does not belong to a sign-in Mercury started.",
                )
                .await;
                continue;
            }
            let result = outcome(&query, server);
            let words = match &result {
                Ok(_) => "Mercury received your sign-in. You can close this tab.",
                Err(_) => "The sign-in did not go through. Return to Mercury to see why.",
            };
            page(&mut stream, "200 OK", words).await;
            return result;
        }
    }
}

pub(crate) fn outcome(query: &BTreeMap<String, String>, server: &Server) -> Result<String> {
    // RFC 9207. A code from another sign-in service must not be sent to this one.
    let honest = match query.get("iss") {
        Some(named) => server.issuer.is_empty() || *named == server.issuer,
        None => !server.names_itself,
    };
    if !honest {
        return refuse("The answer came from a different sign-in service, so Mercury stopped.");
    }
    if let Some(error) = query.get("error") {
        let why: String = query
            .get("error_description")
            .unwrap_or(error)
            .chars()
            .take(300)
            .collect();
        return refuse(format!("The sign-in was not completed: {why}"));
    }
    query
        .get("code")
        .filter(|c| !c.is_empty())
        .cloned()
        .ok_or_else(|| Error::Refused("The sign-in service sent no code.".into()))
}

async fn request_target(mut stream: TcpStream) -> Option<(TcpStream, String)> {
    let mut head = Vec::new();
    let mut part = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut part).await.ok().filter(|n| *n > 0)?;
        head.extend_from_slice(&part[..n]);
        if head.len() > 16 * 1024 {
            return None;
        }
    }
    let line = String::from_utf8(head).ok()?.lines().next()?.to_string();
    let mut words = line.split(' ');
    let target = (words.next()? == "GET")
        .then(|| words.next())
        .flatten()
        .filter(|t| t.starts_with('/'))?;
    Some((stream, target.into()))
}

async fn page(stream: &mut TcpStream, status: &str, words: &str) {
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Mercury</title><body style=\"font:16px system-ui;margin:20vh auto;max-width:28em;text-align:center\"><p>{words}</p>"
    );
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(format!("{head}{body}").as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// How the client proves itself: in the Basic header or in the form.
fn sign(client: &Client, form: &mut Vec<(String, String)>) -> Result<HeaderMap> {
    let mut headers = HeaderMap::from_iter([(ACCEPT, "application/json".parse().expect("static"))]);
    match &client.secret {
        Some(secret) if client.basic => {
            headers.insert(AUTHORIZATION, basic(&encode(&client.id), &encode(secret))?);
        }
        secret => {
            form.push(pair("client_id", &client.id));
            form.extend(secret.iter().map(|s| pair("client_secret", s)));
        }
    }
    Ok(headers)
}

async fn ask(
    http: &Http,
    endpoint: &str,
    client: &Client,
    mut form: Vec<(String, String)>,
    local: bool,
) -> Result<Value> {
    let url = parse(endpoint)?;
    let headers = sign(client, &mut form)?;
    let reply = http
        .send(Method::POST, &url, headers, Body::Form(form), local, SMALL)
        .await?;
    let host = url.host_str().unwrap_or_default();
    let value = reply.json().unwrap_or_default();
    if matches!(
        value["error"].as_str(),
        Some("invalid_grant" | "invalid_client" | "unauthorized_client")
    ) || reply.status == 401
    {
        return Err(Error::SignIn(host.into()));
    }
    if !(200..300).contains(&reply.status) || value["error"].is_string() {
        return Err(answer(host, &reply));
    }
    Ok(value)
}

/// RFC 6749 section 2.3.1 form-encodes both halves of the Basic header.
fn encode(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

fn pair(name: &str, value: &str) -> (String, String) {
    (name.into(), value.into())
}

fn grant(answer: &Value, before: Grant) -> Result<Grant> {
    let Some(access) = known(answer, "access_token") else {
        return refuse("The sign-in service sent no access token.");
    };
    if answer["token_type"]
        .as_str()
        .is_some_and(|t| !t.eq_ignore_ascii_case("bearer"))
    {
        return refuse("The sign-in service uses a token type Mercury does not support.");
    }
    let seconds = answer["expires_in"]
        .as_i64()
        .or_else(|| answer["expires_in"].as_str()?.parse().ok());
    Ok(Grant {
        access,
        refresh: known(answer, "refresh_token").or(before.refresh),
        expires: seconds.map(|s| now() + s.saturating_mul(1000)),
        scopes: answer["scope"]
            .as_str()
            .map(|s| {
                s.split([' ', ','])
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect()
            })
            .unwrap_or(before.scopes),
        ..before
    })
}

pub async fn exchange(
    http: &Http,
    request: &Request<'_>,
    code: &str,
    verifier: &str,
) -> Result<Grant> {
    let server = &request.target.server;
    let mut form = vec![
        pair("grant_type", "authorization_code"),
        pair("code", code),
        pair("redirect_uri", request.redirect),
        pair("code_verifier", verifier),
    ];
    form.extend(request.target.resource.iter().map(|r| pair("resource", r)));
    let answer = ask(http, &server.token, request.client, form, server.local).await?;
    let before = Grant {
        token: server.token.clone(),
        revoke: server.revoke.clone(),
        resource: request.target.resource.clone(),
        client: request.client.clone(),
        scopes: request.target.scopes.clone(),
        ..Grant::default()
    };
    grant(&answer, before)
}

/// `local` is whether the connection itself lives on this computer.
pub async fn refresh(http: &Http, old: &Grant, local: bool) -> Result<Grant> {
    let Some(token) = &old.refresh else {
        return Err(Error::SignIn(
            parse(&old.token)?.host_str().unwrap_or_default().into(),
        ));
    };
    let mut form = vec![
        pair("grant_type", "refresh_token"),
        pair("refresh_token", token),
    ];
    form.extend(old.resource.iter().map(|r| pair("resource", r)));
    grant(
        &ask(http, &old.token, &old.client, form, local).await?,
        old.clone(),
    )
}

pub async fn client_credentials(
    http: &Http,
    token: &str,
    values: &Values,
    post: bool,
    local: bool,
) -> Result<Grant> {
    let token = fill(token, values)?;
    let client = Client {
        id: fill("{client_id}", values)?,
        secret: Some(fill("{client_secret}", values)?),
        basic: !post,
    };
    let answer = ask(
        http,
        &token,
        &client,
        vec![pair("grant_type", "client_credentials")],
        local,
    )
    .await?;
    grant(
        &answer,
        Grant {
            token,
            client,
            ..Grant::default()
        },
    )
}

/// RFC 7009. True when the vendor confirmed it.
pub async fn revoke(http: &Http, grant: &Grant, local: bool) -> Result<bool> {
    let Some(endpoint) = &grant.revoke else {
        return Ok(false);
    };
    let tokens = [
        ("refresh_token", grant.refresh.as_deref()),
        ("access_token", Some(grant.access.as_str())),
    ];
    for (hint, token) in tokens {
        let Some(token) = token else { continue };
        let mut form = vec![pair("token", token), pair("token_type_hint", hint)];
        let headers = sign(&grant.client, &mut form)?;
        let url = parse(endpoint)?;
        let reply = http
            .send(Method::POST, &url, headers, Body::Form(form), local, SMALL)
            .await?;
        if !(200..300).contains(&reply.status) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Endpoints written in the vendor's documentation, for vendors without metadata.
pub fn documented(endpoints: &Endpoints, values: &Values) -> Result<Server> {
    let token = fill(&endpoints.token, values)?;
    Ok(Server {
        issuer: endpoints.issuer.clone().unwrap_or_default(),
        authorize: fill(&endpoints.authorize, values)?,
        local: is_loopback(&parse(&token)?),
        token,
        revoke: endpoints.revoke.clone(),
        auth: vec!["client_secret_post".into()],
        ..Server::default()
    })
}

#[cfg(test)]
mod listener_tests {
    use super::*;

    #[tokio::test]
    async fn a_connection_that_says_nothing_does_not_lose_the_callback() {
        let listener = Listener::open(None).await.unwrap();
        let url = Url::parse(&listener.redirect).unwrap();
        let address = ("127.0.0.1", url.port().unwrap());
        let browser = async {
            let pause = || tokio::time::sleep(Duration::from_millis(100));
            let mut real = TcpStream::connect(address).await.unwrap();
            pause().await;
            // Opened ahead of time by the browser and closed unused.
            drop(TcpStream::connect(address).await.unwrap());
            pause().await;
            let request = format!("GET {}?state=s&code=abc HTTP/1.1\r\nHost: x\r\n\r\n", url.path());
            real.write_all(request.as_bytes()).await.unwrap();
            real
        };
        let server = Server::default();
        let waiting = tokio::time::timeout(Duration::from_secs(3), listener.code("s", &server));
        let (code, _open) = tokio::join!(waiting, browser);
        assert_eq!(code.expect("the callback was never read").unwrap(), "abc");
    }
}
