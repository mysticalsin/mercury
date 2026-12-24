//! A company's server, connected to this Mac with a short code. The Mac keeps the address, who is
//! signed in there and a key that is sealed for that address and no other. The company's own window
//! is opened by the Mac app, which takes the key from here once for each time it opens.

pub mod moving;
pub mod sending;
pub mod step;

use std::collections::HashMap;
use std::error::Error as _;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::extract::{Path as Part, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use crew_core::actions::{self, Act};
use reqwest::{Method, RequestBuilder, Response, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;
use crate::keychain::{delete_sealed, open_bound, same_origin, seal_bound};
use crate::reply::{Answer, Fault};
use crate::security::validate_outbound_url_ssrf;

mod copies;
pub use copies::due as copy_backups;
pub use copies::BackupCopy;

/// The handshake between the Mac app and a server: short code, key, window. It goes up when one side
/// could no longer use the other. A server says its own at `/api/server`.
pub const CONNECT: u64 = 1;

const FILE: &str = "companies.json";
/// What a key is sealed under, followed by the connection.
const KEY: &str = "company_key";

type Result<T> = std::result::Result<T, Fault>;

fn refuse(why: impl Into<String>) -> Fault {
    Fault::new(StatusCode::UNPROCESSABLE_ENTITY, why)
}

fn no(why: impl Into<String>) -> Fault {
    Fault::new(StatusCode::FORBIDDEN, why)
}

fn bad(why: impl Into<String>) -> Fault {
    Fault::new(StatusCode::BAD_GATEWAY, why)
}

/// The server at an address the person typed: scheme, host and port. Only `https`, except on this
/// computer itself.
pub fn address(typed: &str) -> std::result::Result<String, &'static str> {
    let wrong = "Type your company’s address, such as https://mercury.example.com.";
    let typed = typed.trim();
    let with = |scheme: &str| if typed.contains("://") { typed.to_string() } else { format!("{scheme}://{typed}") };
    let mut url = Url::parse(&with("https")).map_err(|_| wrong)?;
    // A server tried on this computer has no certificate.
    if url.host_str().is_some_and(here) {
        url = Url::parse(&with("http")).map_err(|_| wrong)?;
    }
    let host = url.host_str().unwrap_or_default();
    // Nothing that a window's permissions would read as a pattern.
    let plain = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    if !plain || !url.username().is_empty() || url.password().is_some() {
        return Err(wrong);
    }
    match url.scheme() {
        "https" => Ok(url.origin().ascii_serialization()),
        "http" if here(host) => Ok(url.origin().ascii_serialization()),
        "http" => Err("The address has to start with https://, so that nobody on the way can read what you send."),
        _ => Err(wrong),
    }
}

fn here(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost")
}

/// Which side has to be updated, when the two do not speak the same handshake.
pub fn behind(server: Option<u64>) -> Option<&'static str> {
    match server.unwrap_or(0).cmp(&CONNECT) {
        std::cmp::Ordering::Less => Some("Your company’s server is older than this Mercury. Ask whoever runs it to update the server."),
        std::cmp::Ordering::Greater => Some("This Mercury is older than your company’s server. Update Mercury on this Mac."),
        std::cmp::Ordering::Equal => None,
    }
}

/// A short code as the server's page shows it, or nothing when it is not one.
fn short_code(typed: &str) -> Option<String> {
    let code: String = typed.chars().filter(char::is_ascii_alphanumeric).collect();
    (code.len() == 8).then(|| code.to_ascii_uppercase())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Stored {
    id: String,
    address: String,
    /// Who is signed in there, as the server said it.
    person: String,
    /// Sealed for `address`, never the key itself.
    key: String,
}

/// A connection as the interface reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Company {
    pub id: String,
    pub address: String,
    /// The host of the address, with its port when it has one of its own.
    pub name: String,
    pub person: String,
}

fn name(address: &str) -> String {
    address.split_once("://").map_or(address, |(_, host)| host).to_string()
}

impl Stored {
    fn shown(&self) -> Company {
        Company { id: self.id.clone(), address: self.address.clone(), name: name(&self.address), person: self.person.clone() }
    }

    fn account(&self) -> String {
        format!("{KEY}_{}", self.id)
    }
}

/// What the Mac app opens a company's window with. Never sent to the interface.
pub struct Opening {
    pub id: String,
    pub address: Url,
    pub name: String,
    pub key: String,
}

/// Connections that passed their checks and wait for the window.
static READY: LazyLock<Mutex<HashMap<String, Opening>>> = LazyLock::new(Mutex::default);
/// The list is read, changed and written as one step.
static LIST: Mutex<()> = Mutex::new(());

fn ready() -> MutexGuard<'static, HashMap<String, Opening>> {
    READY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The connection that was just checked, once.
pub fn take(id: &str) -> Option<Opening> {
    ready().remove(id)
}

/// The organisation may name the one server there is.
fn permitted(root: &Path, address: &str) -> Result<()> {
    let policy = guard::policy::Policy::current(Some(root));
    let other = policy.enterprise_server.as_deref().is_some_and(|named| !same_origin(named, address));
    if policy.damaged || other {
        return Err(no("Your organisation does not allow this company server."));
    }
    Ok(())
}

/// With on-device only on, asks for a yes to exactly this address.
fn may_contact(root: &Path, address: &str) -> Result<()> {
    permitted(root, address)?;
    let question = format!("On-device only is on. Contact {address} anyway, this once? What you do in its window goes to that server.");
    guard::policy::outbound_by_hand(Some(root), address, &question).map_err(|refused| no(refused.message))
}

fn record(root: &Path, kind: &str, address: &str, outcome: &str) -> Result<()> {
    let act = Act { kind, destination: address, outcome, ..Act::default() };
    actions::outside(root, &act).map_err(|error| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, error.message))
}

/// Why a request did not get there.
fn unreached(address: &str, error: &reqwest::Error) -> Fault {
    let mut said = String::new();
    let mut cause = error.source();
    while let Some(next) = cause {
        said += &next.to_string();
        cause = next.source();
    }
    let host = name(address);
    bad(if said.contains("certificate") {
        format!("{host} showed a certificate this Mac does not trust, so nothing was sent.")
    } else if said.contains("SSRF guard") {
        format!("{host} leads into a private network. Mercury does not connect there.")
    } else {
        format!("Offline: {host} can’t be reached. Check the address and your network.")
    })
}

fn request(address: &str, method: Method, path: &str) -> Result<RequestBuilder> {
    let builder = guard::net::client_builder().user_agent("Mercury").timeout(Duration::from_secs(20));
    let on_this_computer = Url::parse(address).ok().is_some_and(|url| url.host_str().is_some_and(here));
    let builder = if on_this_computer { builder.no_proxy() } else { builder };
    let client = builder.build().map_err(|error| bad(error.to_string()))?;
    Ok(client.request(method, format!("{address}{path}")).header("x-mercury", "local"))
}

async fn send(address: &str, request: RequestBuilder) -> Result<Response> {
    validate_outbound_url_ssrf(address, true).await.map_err(no)?;
    let response = request.send().await.map_err(|error| unreached(address, &error))?;
    if response.status().is_redirection() {
        return Err(bad("This address sends visitors somewhere else, so Mercury did not follow. Type the address it leads to."));
    }
    Ok(response)
}

/// The server's own words for a refusal, cut to a sentence's length.
async fn said(response: Response) -> Fault {
    let status = response.status();
    let detail = crate::body::json(response).await.and_then(|body| body["detail"].as_str().map(|d| d.chars().take(200).collect::<String>()));
    bad(detail.unwrap_or_else(|| format!("The server refused this ({status}).")))
}

/// Whether there is a Mercury server at the address that this app can work with.
async fn look(address: &str) -> Result<()> {
    let response = send(address, request(address, Method::GET, "/api/server")?).await?;
    let found = if response.status().is_success() { crate::body::json(response).await } else { None };
    let found = found.filter(|server| server["name"].is_string() && server["version"].is_string());
    let Some(server) = found else { return Err(bad("There is no Mercury server at this address.")) };
    match behind(server["connect"].as_u64()) {
        Some(why) => Err(Fault::new(StatusCode::CONFLICT, why)),
        None => Ok(()),
    }
}

async fn sign_out(address: &str, key: &str) -> Result<()> {
    let request = request(address, Method::POST, "/api/door/sign-out")?.bearer_auth(key).json(&json!({}));
    let response = send(address, request).await?;
    // 401: the key had ended already.
    match response.status() {
        status if status.is_success() || status == StatusCode::UNAUTHORIZED => Ok(()),
        _ => Err(said(response).await),
    }
}

/// The connections of this Mac, kept in `home`.
pub struct Companies {
    home: PathBuf,
    /// The free room of a folder's disk. Tests name their own.
    free: fn(&Path) -> Option<u64>,
}

impl Companies {
    pub fn here() -> Self {
        Self::at(workspace_core::state::base_dir())
    }

    pub fn at(home: PathBuf) -> Self {
        Self { home, free: crew_core::storage::free_space }
    }

    pub fn with_free(self, free: fn(&Path) -> Option<u64>) -> Self {
        Self { free, ..self }
    }

    fn load(&self) -> Result<Vec<Stored>> {
        Ok(workspace_core::files::settings(&self.home.join(FILE))?.unwrap_or_default())
    }

    fn change<T>(&self, step: impl FnOnce(&mut Vec<Stored>) -> T) -> Result<T> {
        let _held = LIST.lock().unwrap_or_else(PoisonError::into_inner);
        let mut list = self.load()?;
        let done = step(&mut list);
        let content = serde_json::to_vec_pretty(&list).map_err(|error| error.to_string())?;
        workspace_core::write_private(&self.home.join(FILE), &content)?;
        Ok(done)
    }

    fn find(&self, id: &str) -> Result<Stored> {
        self.load()?.into_iter().find(|company| company.id == id).ok_or_else(|| Fault::missing("connection"))
    }

    fn key(&self, company: &Stored) -> Result<String> {
        open_bound(&self.home, &company.account(), &company.key, &company.address, &[]).map_err(|why| refuse(why.to_string()))
    }

    /// Removes the key and the entry. The server is told by whoever calls this.
    fn drop_here(&self, company: &Stored) -> Result<()> {
        ready().remove(&company.id);
        delete_sealed(&company.account(), &company.key);
        self.change(|list| list.retain(|known| known.id != company.id))
    }

    pub fn list(&self) -> Result<Vec<Company>> {
        Ok(self.load()?.iter().map(Stored::shown).collect())
    }

    /// Uses the short code once and keeps the key. The second value is an earlier connection to the
    /// same address, which this one replaces.
    pub async fn connect(&self, root: &Path, typed: &str, code: &str, device: &str) -> Result<(Company, Option<String>)> {
        let address = address(typed).map_err(refuse)?;
        let code = short_code(code).ok_or_else(|| refuse("The code has 8 letters and numbers, such as K7QM-2HXP."))?;
        let earlier = self.load()?.into_iter().find(|known| known.address == address);
        may_contact(root, &address)?;
        look(&address).await?;
        record(root, "sign-in", &address, "Connecting this Mac")?;
        let device: String = device.trim().chars().take(80).collect();
        let device = if device.is_empty() { "Mercury on a Mac".to_string() } else { device };
        let body = json!({"code": code, "device": device, "program": true});
        let response = send(&address, request(&address, Method::POST, "/api/door/device")?.json(&body)).await?;
        if !response.status().is_success() {
            return Err(said(response).await);
        }
        let signed = crate::body::json(response).await.unwrap_or_default();
        let unread = || bad("The server sent an answer Mercury can’t read.");
        let token = signed["token"].as_str().ok_or_else(unread)?;
        let person = signed["person"]["address"].as_str().ok_or_else(unread)?.chars().take(200).collect();
        let id = uuid::Uuid::new_v4().simple().to_string();
        let mut company = Stored { id, address: address.clone(), person, key: String::new() };
        let kept = seal_bound(&self.home, &company.account(), token, &address).map_err(Fault::from).and_then(|sealed| {
            company.key = sealed;
            self.change(|list| {
                list.retain(|known| known.address != company.address);
                list.push(company.clone());
            })
        });
        if let Err(why) = kept {
            // Nothing may stay signed in that this Mac has no key for.
            let _ = sign_out(&address, token).await;
            return Err(why);
        }
        if let Some(earlier) = &earlier {
            if let Ok(key) = self.key(earlier) {
                let _ = sign_out(&address, &key).await;
            }
            ready().remove(&earlier.id);
            delete_sealed(&earlier.account(), &earlier.key);
        }
        Ok((company.shown(), earlier.map(|earlier| earlier.id)))
    }

    /// Checks a connection and puts it where the Mac app takes it from. A key the server no longer
    /// takes is removed here.
    pub async fn open(&self, root: &Path, id: &str) -> Result<Company> {
        let company = self.find(id)?;
        let key = self.key(&company)?;
        may_contact(root, &company.address)?;
        look(&company.address).await?;
        record(root, "sign-in", &company.address, "Opening the company’s window")?;
        let request = request(&company.address, Method::GET, "/api/session")?.bearer_auth(&key);
        let response = send(&company.address, request).await?;
        if response.status() == StatusCode::UNAUTHORIZED {
            self.drop_here(&company)?;
            let why = format!("This Mac was signed out of {}. Connect it again with a new code.", name(&company.address));
            return Err(Fault::new(StatusCode::CONFLICT, why));
        }
        if !response.status().is_success() {
            return Err(said(response).await);
        }
        let address = Url::parse(&company.address).map_err(|_| refuse("This connection is damaged."))?;
        let opening = Opening { id: company.id.clone(), address, name: name(&company.address), key };
        ready().insert(company.id.clone(), opening);
        Ok(company.shown())
    }

    /// Signs this Mac out and removes the key. False when the server could not be told, so it still
    /// lists this Mac.
    pub async fn disconnect(&self, root: &Path, id: &str) -> Result<bool> {
        let company = self.find(id)?;
        actions::noted(root, &Act { kind: "disconnect", destination: &company.address, outcome: "Disconnected this Mac", ..Act::default() });
        // The person's yes to Disconnect covers telling that server. An organisation's rule has no exception.
        let told = match self.key(&company) {
            Ok(key) if !guard::policy::Policy::current(Some(root)).on_device_only => sign_out(&company.address, &key).await.is_ok(),
            _ => false,
        };
        self.drop_here(&company)?;
        // The copies of its backups stay in their folder. Nothing more is fetched.
        self.forget_copies(&company.address)?;
        Ok(told)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Connect {
    address: String,
    code: String,
    #[serde(default)]
    device: String,
}

fn root(app: &AppState) -> PathBuf {
    app.settings_root(&app.current_vault())
}

async fn list() -> Answer {
    let companies = Companies::here();
    Ok(Json(json!({"companies": companies.list()?, "copies": companies.copies(crew_core::now())?})))
}

async fn connect(State(app): State<AppState>, Json(asked): Json<Connect>) -> Answer {
    let (company, replaced) = Companies::here().connect(&root(&app), &asked.address, &asked.code, &asked.device).await?;
    Ok(Json(json!({"company": company, "replaced": replaced})))
}

async fn open(State(app): State<AppState>, Part(id): Part<String>) -> Answer {
    Ok(Json(json!({"company": Companies::here().open(&root(&app), &id).await?})))
}

async fn disconnect(State(app): State<AppState>, Part(id): Part<String>) -> Result<Json<Value>> {
    let told = Companies::here().disconnect(&root(&app), &id).await?;
    Companies::here().forget_in_step(&app.current_vault(), &id)?;
    Ok(Json(json!({"told": told})))
}

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/company", get(list))
        .route("/api/company/connect", post(connect))
        .route("/api/company/{id}/open", post(open))
        .route("/api/company/{id}/disconnect", post(disconnect))
        .route("/api/company/{id}/copy", get(copies::show).post(copies::on))
        .route("/api/company/{id}/copy/now", post(copies::now))
        .route("/api/company/{id}/copy/off", post(copies::off))
        .merge(sending::router())
        .merge(moving::router())
        .merge(step::router())
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::process::{Child, Command, Stdio};
    use std::sync::Arc;

    use axum::http::{HeaderMap, header};
    use axum::response::IntoResponse;
    use tempfile::{TempDir, tempdir};

    use super::*;

    /// What the stand-in server was sent: the path, then the key or the body.
    type Asked = Arc<Mutex<Vec<(String, String)>>>;

    struct Fake {
        address: String,
        asked: Asked,
    }

    /// A server that answers as a company's does. `connect` is what it says about its handshake, and
    /// a key is taken while `signed_in`.
    async fn fake(connect: Value, signed_in: bool) -> Fake {
        let asked = Asked::default();
        let noted = asked.clone();
        let note = move |path: &str, what: String| noted.lock().unwrap().push((path.to_string(), what));
        let bearer = |headers: &HeaderMap| headers.get(header::AUTHORIZATION).map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
        let (n1, n2, n3, n4) = (note.clone(), note.clone(), note.clone(), note);
        let router = Router::new()
            .route("/api/server", get(move || async move {
                n1("server", String::new());
                Json(json!({"name": "acme", "version": "9.9.9", "connect": connect}))
            }))
            .route("/api/door/device", post(move |body: String| async move {
                n2("device", body);
                Json(json!({"person": {"address": "robin@example.invalid", "name": "Robin"}, "token": "session.secret"}))
            }))
            .route("/api/session", get(move |headers: HeaderMap| async move {
                n3("session", bearer(&headers));
                if signed_in { Json(json!({})).into_response() } else { StatusCode::UNAUTHORIZED.into_response() }
            }))
            .route("/api/door/sign-out", post(move |headers: HeaderMap| async move {
                n4("sign-out", bearer(&headers));
                Json(json!({}))
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Fake { address, asked }
    }

    fn folders() -> (TempDir, Companies, TempDir) {
        let (home, root) = (tempdir().unwrap(), tempdir().unwrap());
        let companies = Companies::at(home.path().into());
        (home, companies, root)
    }

    fn on_disk(home: &TempDir) -> String {
        std::fs::read_to_string(home.path().join(FILE)).unwrap_or_default()
    }

    #[test]
    fn only_https_is_an_address_except_on_this_computer() {
        for (typed, meant) in [
            ("mercury.example.com", "https://mercury.example.com"),
            (" https://Mercury.Example.com/#agents ", "https://mercury.example.com"),
            ("https://example.com:8443/sign-in", "https://example.com:8443"),
            ("http://127.0.0.1:47300", "http://127.0.0.1:47300"),
            ("http://localhost:47300/", "http://localhost:47300"),
            ("localhost:47300", "http://localhost:47300"),
            ("https://localhost:47300", "https://localhost:47300"),
        ] {
            assert_eq!(address(typed).as_deref(), Ok(meant), "{typed}");
        }
        for typed in [
            "",
            "http://example.com",
            "http://127.0.0.1.example.com",
            "http://192.168.1.2",
            "ftp://example.com",
            "file:///etc/passwd",
            "https://someone@example.com",
            "https://someone:word@example.com",
            "https://*.example.com",
            "https://[::1]",
        ] {
            assert!(address(typed).is_err(), "{typed}");
        }
    }

    #[test]
    fn the_side_that_is_behind_is_named() {
        assert_eq!(behind(Some(CONNECT)), None);
        for older in [None, Some(0)] {
            assert!(behind(older).unwrap().contains("Ask whoever runs it"), "{older:?}");
        }
        assert!(behind(Some(CONNECT + 1)).unwrap().contains("Update Mercury on this Mac"));
    }

    #[tokio::test]
    async fn a_code_gives_a_key_that_is_kept_sealed_for_that_address_alone() {
        let server = fake(json!(CONNECT), true).await;
        let (home, companies, root) = folders();
        let (company, replaced) = companies.connect(root.path(), &server.address, "k7qm-2hxp", "My Mac").await.unwrap();
        assert_eq!((company.address.as_str(), company.person.as_str(), replaced), (server.address.as_str(), "robin@example.invalid", None));
        let sent = server.asked.lock().unwrap()[1].1.clone();
        let sent: Value = serde_json::from_str(&sent).unwrap();
        assert_eq!(sent, json!({"code": "K7QM2HXP", "device": "My Mac", "program": true}));
        assert!(!on_disk(&home).contains("session.secret"), "{}", on_disk(&home));
        assert_eq!(companies.list().unwrap(), vec![company.clone()]);
        // Opening gives the Mac app the key, once.
        companies.open(root.path(), &company.id).await.unwrap();
        let opening = take(&company.id).unwrap();
        assert_eq!((opening.key.as_str(), opening.address.as_str()), ("session.secret", &*format!("{}/", server.address)));
        assert!(take(&company.id).is_none());

        // Somebody edits the address in the file: the key is not sent there.
        let other = fake(json!(CONNECT), true).await;
        std::fs::write(home.path().join(FILE), on_disk(&home).replace(&server.address, &other.address)).unwrap();
        assert!(companies.open(root.path(), &company.id).await.is_err());
        assert!(other.asked.lock().unwrap().is_empty(), "{:?}", other.asked.lock().unwrap());
        assert!(take(&company.id).is_none());
    }

    #[tokio::test]
    async fn connecting_again_replaces_the_earlier_key_and_signs_it_out() {
        let server = fake(json!(CONNECT), true).await;
        let (_home, companies, root) = folders();
        let (first, _) = companies.connect(root.path(), &server.address, "K7QM2HXP", "").await.unwrap();
        let (second, replaced) = companies.connect(root.path(), &server.address, "K7QM2HXP", "").await.unwrap();
        assert_eq!(replaced, Some(first.id));
        assert_eq!(companies.list().unwrap(), vec![second]);
        let asked = server.asked.lock().unwrap();
        assert!(asked.iter().any(|(path, key)| path == "sign-out" && key == "Bearer session.secret"), "{asked:?}");
    }

    #[tokio::test]
    async fn disconnecting_signs_the_mac_out_and_removes_the_key() {
        let server = fake(json!(CONNECT), true).await;
        let (home, companies, root) = folders();
        let (company, _) = companies.connect(root.path(), &server.address, "K7QM2HXP", "").await.unwrap();
        companies.open(root.path(), &company.id).await.unwrap();
        // The person's own on-device only holds nothing back here: the server is on this computer.
        assert!(companies.disconnect(root.path(), &company.id).await.unwrap());
        assert!(companies.list().unwrap().is_empty());
        assert!(!on_disk(&home).contains(&company.id));
        assert!(take(&company.id).is_none(), "a window that was about to open gets nothing");
        assert!(server.asked.lock().unwrap().iter().any(|(path, key)| path == "sign-out" && key == "Bearer session.secret"));
    }

    #[tokio::test]
    async fn a_key_the_server_no_longer_takes_is_removed_and_says_so() {
        let server = fake(json!(CONNECT), false).await;
        let (_home, companies, root) = folders();
        let (company, _) = companies.connect(root.path(), &server.address, "K7QM2HXP", "").await.unwrap();
        let why = companies.open(root.path(), &company.id).await.unwrap_err();
        assert!(why.message.contains("was signed out"), "{}", why.message);
        assert!(companies.list().unwrap().is_empty());
        assert!(take(&company.id).is_none());
    }

    #[tokio::test]
    async fn a_server_that_is_too_old_or_too_new_gets_no_code() {
        for (connect, said) in [(Value::Null, "Ask whoever runs it"), (json!(CONNECT + 1), "Update Mercury on this Mac")] {
            let server = fake(connect, true).await;
            let (_home, companies, root) = folders();
            let why = companies.connect(root.path(), &server.address, "K7QM2HXP", "").await.unwrap_err();
            assert!(why.message.contains(said), "{}", why.message);
            let asked: Vec<_> = server.asked.lock().unwrap().iter().map(|(path, _)| path.clone()).collect();
            assert_eq!(asked, ["server"]);
        }
    }

    #[tokio::test]
    async fn a_redirect_to_another_address_is_not_followed() {
        let other = fake(json!(CONNECT), true).await;
        let target = format!("{}/api/server", other.address);
        let router = Router::new().route("/api/server", get(move || async move { axum::response::Redirect::temporary(&target) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let (_home, companies, root) = folders();
        let why = companies.connect(root.path(), &address, "K7QM2HXP", "").await.unwrap_err();
        assert!(why.message.contains("did not follow"), "{}", why.message);
        assert!(other.asked.lock().unwrap().is_empty());
    }

    /// A TLS server with a certificate it signed itself, made by the `openssl` of the computer.
    fn untrusted() -> (TempDir, Child, u16) {
        let folder = tempdir().unwrap();
        let (key, cert) = (folder.path().join("key.pem"), folder.path().join("cert.pem"));
        let made = Command::new("openssl")
            .args(["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", "/CN=127.0.0.1", "-keyout"])
            .arg(&key)
            .arg("-out")
            .arg(&cert)
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(made.success());
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
        let mut child = Command::new("openssl")
            .args(["s_server", "-quiet", "-www", "-accept", &port.to_string(), "-key"])
            .arg(&key)
            .arg("-cert")
            .arg(&cert)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        for _ in 0..200 {
            if TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok() {
                return (folder, child, port);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
        panic!("openssl did not listen");
    }

    #[tokio::test]
    async fn a_certificate_this_mac_does_not_trust_is_refused() {
        let (_folder, mut server, port) = untrusted();
        let (_home, companies, root) = folders();
        // The setting that lets this computer's own programs out without a question.
        let why = companies.connect(root.path(), &format!("https://127.0.0.1:{port}"), "K7QM2HXP", "").await;
        let _ = server.kill();
        let _ = server.wait();
        let why = why.unwrap_err();
        assert!(why.message.contains("certificate"), "{}", why.message);
        assert!(companies.list().unwrap().is_empty());
    }

    #[tokio::test]
    async fn nothing_is_contacted_without_the_yes_or_against_the_organisation() {
        let (_home, companies, root) = folders();
        // A new folder is on-device only.
        let why = companies.connect(root.path(), "https://company.invalid", "K7QM2HXP", "").await.unwrap_err();
        assert!(why.message.contains("On-device only is on"), "{}", why.message);
        let named = guard::policy::Policy { enterprise_server: Some("https://ours.invalid".into()), ..Default::default() };
        guard::policy::set_for_test(root.path(), named);
        let why = companies.connect(root.path(), "https://company.invalid", "K7QM2HXP", "").await.unwrap_err();
        assert!(why.message.contains("organisation"), "{}", why.message);
    }

    #[tokio::test]
    async fn a_server_the_organisation_left_out_is_not_asked_who_owns_it() {
        let server = fake(json!(CONNECT), true).await;
        let (_home, companies, root) = folders();
        let (company, _) = companies.connect(root.path(), &server.address, "K7QM2HXP", "").await.unwrap();
        let named = guard::policy::Policy { enterprise_server: Some("https://ours.invalid".into()), ..Default::default() };
        guard::policy::set_for_test(root.path(), named);
        assert_eq!(companies.owns(root.path(), &companies.find(&company.id).unwrap()).await, None);
        assert!(server.asked.lock().unwrap().iter().all(|(path, _)| path != "session"));
    }

    #[tokio::test]
    async fn nothing_is_sent_when_the_record_can_not_be_written() {
        let server = fake(json!(CONNECT), true).await;
        let (home, companies, root) = folders();
        let database = home.path().join("damaged.sqlite");
        std::fs::write(&database, "not a database").unwrap();
        actions::follow(root.path(), &database, "robin@example.invalid");
        assert!(companies.connect(root.path(), &server.address, "K7QM2HXP", "").await.is_err());
        let asked: Vec<_> = server.asked.lock().unwrap().iter().map(|(path, _)| path.clone()).collect();
        assert_eq!(asked, ["server"], "the code never left");
    }
}
