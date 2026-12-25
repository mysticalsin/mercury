//! A server on a port the system chooses, with a table of its own, and the browsers that use it.

use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Duration;

use crew_core::apps::Hub;
use crew_core::headroom::Disk;

use crew_core::{Config, Store, now};
use local_brain_server::crew::models::Providers;
use local_brain_server::door::rules::{FRESH_ACTIONS, RULES, Rule, Who};
use local_brain_server::door::{Door, Options};
use reqwest::{Client, Method, RequestBuilder, Response};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;

pub const OWNER: &str = "owner@example.invalid";
pub const MEMBER: &str = "member@example.invalid";
pub const PASSWORD: &str = "correct horse battery";

const fn rule(path: &'static str, read: Who, write: Who) -> Rule {
    Rule { path, read, write, fresh: false, fresh_read: false }
}

pub const TABLE: &[Rule] = &[
    rule("/api/session", Who::Member, Who::Never),
    rule("/api/events", Who::Member, Who::Never),
    rule("/api/workspaces", Who::Never, Who::Member),
    rule("/api/invitations/{wid}", Who::Never, Who::Member),
    rule("/api/w/{wid}", Who::Member, Who::Never),
    rule("/api/w/{wid}/revision", Who::Member, Who::Never),
    rule("/api/w/{wid}/action/{op}", Who::Never, Who::Member),
    rule("/api/w/{wid}/item/{key}", Who::Member, Who::Never),
    rule("/api/w/{wid}/export", Who::Member, Who::Never),
    rule("/api/account/removal", Who::Member, Who::Member),
    rule("/api/actions", Who::Member, Who::Never),
    rule("/api/search", Who::Member, Who::Never),
    rule("/api/notes", Who::Never, Who::Member),
    rule("/api/notes/{id}", Who::Member, Who::Member),
    rule("/api/notes/{id}/related", Who::Member, Who::Never),
    rule("/api/computer", Who::Never, Who::Never),
    // Open to everybody here: the door and the route have to hold by themselves.
    rule("/api/privacy", Who::Member, Who::Member),
    rule("/api/onboarding/complete", Who::Never, Who::Member),
    rule("/api/model-setup", Who::Owner, Who::Owner),
    Rule { path: "/api/orbs", read: Who::Member, write: Who::Member, fresh: true, fresh_read: false },
    rule("/api/models", Who::Member, Who::Never),
    // Open to members too, so that the route has to hold by itself.
    rule("/api/limits", Who::Member, Who::Member),
    // The door's own paths stay its own, whatever a table says.
    rule("/api/server", Who::Never, Who::Never),
    rule("/api/{*rest}", Who::Never, Who::Never),
];

pub const FRESH: &[&str] = &["people.invite"];

pub struct Case {
    dir: TempDir,
    /// The address people use.
    pub public: String,
    /// Where the test connects.
    pub base: String,
    pub door: Door,
    later: Arc<AtomicI64>,
    http: Client,
    serving: tokio::task::JoinHandle<()>,
}

#[derive(Default)]
pub struct Start {
    /// An `https` address in front of the listener, as behind a proxy.
    pub https: bool,
    pub visitor_header: bool,
    pub open_apps: Option<usize>,
    /// The table that ships, in place of the test's own.
    pub real_rules: bool,
    /// Connected apps with a vendor of the test's own.
    pub apps: Option<Arc<Hub>>,
    /// The company's models. Without them there are none.
    pub providers: Option<Arc<Providers>>,
    /// The server's secret key. Only with one does it make backups.
    pub secret: Option<&'static str>,
    /// The free bytes of the disk, as the test sets them. `None` is the real disk.
    pub free: Option<Arc<AtomicU64>>,
    pub turn_wait: Option<Duration>,
    pub stall: Option<Duration>,
    pub alert: Option<String>,
}

impl Case {
    pub async fn new() -> Self {
        Self::with(Start::default()).await
    }

    pub async fn with(start: Start) -> Self {
        // As `local-brain server` does: nothing of a test lands in this computer's own state folder.
        static STATE: LazyLock<TempDir> = LazyLock::new(|| tempfile::tempdir().unwrap());
        workspace_core::state::use_dir(STATE.path().to_path_buf());
        let dir = tempfile::tempdir().unwrap();
        let ui = dir.path().join("ui");
        std::fs::create_dir_all(&ui).unwrap();
        for page in ["index.html", "sign-in.html", "join.html"] {
            std::fs::write(ui.join(page), format!("<!doctype html><title>{page}</title>")).unwrap();
        }
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");
        let public = if start.https { "https://mercury.example.invalid".to_string() } else { base.clone() };
        let later = Arc::new(AtomicI64::new(0));
        Self::open(dir, listener, public, base, later, start)
    }

    /// The server stops and starts again on the same data and address, as after a restart. Browsers
    /// made before it are of no more use.
    pub async fn restart(self, start: Start) -> Self {
        let Self { dir, public, base, door, later, serving, .. } = self;
        serving.abort();
        let _ = serving.await;
        door.close().await;
        let at = base.strip_prefix("http://").unwrap().to_string();
        let listener = TcpListener::bind(at).await.unwrap();
        Self::open(dir, listener, public, base, later, start)
    }

    fn open(dir: TempDir, listener: TcpListener, public: String, base: String, later: Arc<AtomicI64>, start: Start) -> Self {
        let port = listener.local_addr().unwrap().port();
        let ui = dir.path().join("ui");
        let clock = later.clone();
        let mut options = Options {
            rules: TABLE,
            fresh_actions: FRESH,
            rounds: NonZeroU32::new(10).unwrap(),
            visitor_header: start.visitor_header.then(|| "x-forwarded-for".parse().unwrap()),
            ui_dir: Some(ui),
            clock: Arc::new(move || now() + clock.load(Ordering::Relaxed)),
            providers: start.providers.or_else(|| Some(Providers::new(|| Err("No models in this test.".into())))),
            apps: start.apps.clone(),
            tick: Duration::from_millis(200),
            secret: start.secret.map(str::to_string),
            ..Options::default()
        };
        options.open_apps = start.open_apps.unwrap_or(options.open_apps);
        options.disk = start.free.clone().map(|free| Disk(Arc::new(move |_: &Path| Some(free.load(Ordering::Relaxed)))));
        options.turn_wait = start.turn_wait.unwrap_or(options.turn_wait);
        options.stall = start.stall.unwrap_or(options.stall);
        options.alert = start.alert.clone();
        if start.real_rules {
            (options.rules, options.fresh_actions) = (RULES, FRESH_ACTIONS);
        }
        let data = dir.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        let door = Door::start(&data, &public, port, options).unwrap();
        let app = door.router().into_make_service_with_connect_info::<SocketAddr>();
        let serving = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        // With a limit, so that a server that stops answering fails the test instead of hanging it.
        let http = Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none());
        let http = http.timeout(Duration::from_secs(30)).build().unwrap();
        Self { dir, public, base, door, later, http, serving }
    }

    /// The server is gone, as when the network is.
    pub async fn unplug(&self) {
        self.serving.abort();
        while !self.serving.is_finished() {
            tokio::task::yield_now().await;
        }
    }

    pub fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    /// The same database, seen from the side, as the server's console sees it.
    pub fn store(&self) -> Arc<Store> {
        Store::open(self.data().join("workspace.sqlite"), Arc::new(Config::default())).unwrap()
    }

    /// The id of a person's account, which names their folder.
    pub fn account(&self, address: &str) -> String {
        let db = rusqlite::Connection::open(self.data().join("workspace.sqlite")).unwrap();
        db.query_row("SELECT instance FROM accounts WHERE address=?", [address], |r| r.get(0)).unwrap()
    }

    pub fn let_pass(&self, milliseconds: i64) {
        self.later.fetch_add(milliseconds, Ordering::Relaxed);
    }

    pub fn browser(&self) -> Browser {
        let host = self.public.split_once("://").unwrap().1.to_string();
        Browser { http: self.http.clone(), base: self.base.clone(), origin: self.public.clone(), host, cookie: None }
    }

    /// A browser that used the first owner's link.
    pub async fn owner(&self) -> Browser {
        let link = self.door.owner_link().unwrap().expect("no owner yet");
        let mut browser = self.browser();
        browser.join(code(&link), OWNER, "Robin").await;
        browser
    }

    /// Somebody the owner invited to `workspace` and who used their link.
    pub async fn invited(&self, owner: &Browser, workspace: &str, address: &str) -> Browser {
        owner.act(workspace, "people.invite", json!({"address": address})).await;
        let made = owner.post("/api/door/people/link", json!({"address": address, "workspace": workspace})).await;
        let mut browser = self.browser();
        browser.join(code(made["link"].as_str().unwrap()), "", "Sam").await;
        browser
    }

    /// An owner, a workspace of theirs and a second person in it.
    pub async fn two(&self) -> (Browser, Browser, String) {
        let owner = self.owner().await;
        let made = owner.post("/api/workspaces", json!({"name": "Studio"})).await;
        let workspace = made["id"].as_str().unwrap().to_string();
        let member = self.invited(&owner, &workspace, MEMBER).await;
        (owner, member, workspace)
    }
}

pub fn code(link: &str) -> &str {
    link.split_once("/join#").expect("a link").1
}

#[derive(Clone)]
pub struct Browser {
    http: Client,
    base: String,
    pub origin: String,
    pub host: String,
    pub cookie: Option<String>,
}

impl Browser {
    /// As the app sends it from a page of this server.
    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let writes = method != Method::GET;
        let mut request = self.bare(method, path).header("x-mercury", "local");
        if writes {
            request = request.header("origin", &self.origin);
        }
        request
    }

    /// With the cookie and the host name, and nothing else.
    pub fn bare(&self, method: Method, path: &str) -> RequestBuilder {
        let request = self.http.request(method, format!("{}{path}", self.base)).header("host", &self.host);
        match &self.cookie {
            Some(cookie) => request.header("cookie", cookie),
            None => request,
        }
    }

    pub async fn try_get(&self, path: &str) -> Response {
        self.request(Method::GET, path).send().await.unwrap()
    }

    pub async fn try_post(&self, path: &str, body: Value) -> Response {
        self.request(Method::POST, path).json(&body).send().await.unwrap()
    }

    pub async fn get(&self, path: &str) -> Value {
        answer(self.try_get(path).await).await
    }

    pub async fn post(&self, path: &str, body: Value) -> Value {
        answer(self.try_post(path, body).await).await
    }

    /// Adds something that everybody in the workspace may see.
    pub async fn tell_all(&self, workspace: &str) {
        self.act(workspace, "brain.add", json!({"title": "News", "text": "For everybody", "scope": "workspace"})).await;
    }

    pub async fn act(&self, workspace: &str, op: &str, body: Value) -> Value {
        self.post(&format!("/api/w/{workspace}/action/{op}"), body).await
    }

    /// Keeps the cookie of an answer, as a browser does.
    pub async fn keep(&mut self, response: Response) -> Value {
        let cookie = response.headers().get("set-cookie").map(|value| value.to_str().unwrap().to_string());
        let value = answer(response).await;
        if let Some(cookie) = cookie {
            self.cookie = cookie.split(';').next().map(String::from);
        }
        value
    }

    pub async fn join(&mut self, code: &str, address: &str, name: &str) -> Value {
        let body = json!({"code": code, "address": address, "name": name, "password": PASSWORD, "device": "Laptop"});
        let response = self.try_post("/api/door/join", body).await;
        self.keep(response).await
    }

    pub async fn sign_in(&mut self, address: &str, device: &str) {
        let body = json!({"address": address, "password": PASSWORD, "device": device});
        let response = self.try_post("/api/door/sign-in", body).await;
        self.keep(response).await;
    }
}

async fn answer(response: Response) -> Value {
    let (status, url) = (response.status(), response.url().clone());
    let text = response.text().await.unwrap();
    assert!(status.is_success(), "{url} {status} {text}");
    serde_json::from_str(&text).unwrap()
}

/// The refusal's status and body.
pub async fn refused(response: Response, status: u16) -> Value {
    let url = response.url().clone();
    let got = response.status();
    let text = response.text().await.unwrap();
    assert_eq!(got, status, "{url} {text}");
    let body: Value = serde_json::from_str(&text).unwrap_or_else(|_| panic!("{url} {text}"));
    assert!(body["detail"].is_string(), "{body}");
    body
}

/// The open stream of a window.
pub struct Feed {
    response: Response,
    read: String,
}

impl Feed {
    pub async fn open(browser: &Browser) -> Self {
        // A stream stays open for as long as the test runs, so only its silence has a limit.
        let asked = browser.request(Method::GET, "/api/events").timeout(Duration::from_secs(600));
        let response = asked.send().await.unwrap();
        assert_eq!(response.status(), 200);
        let mut feed = Self { response, read: String::new() };
        // The first frame says that the stream is listening.
        assert_eq!(feed.next().await.as_deref(), Some("revision"));
        feed
    }

    /// The name of the next event. `None` once the server has ended the stream.
    pub async fn next(&mut self) -> Option<String> {
        loop {
            if let Some((frame, rest)) = self.read.split_once("\n\n") {
                let name = frame.lines().find_map(|line| line.strip_prefix("event: ")).map(String::from);
                self.read = rest.to_string();
                match name {
                    Some(name) => return Some(name),
                    None => continue,
                }
            }
            let chunk = tokio::time::timeout(Duration::from_secs(10), self.response.chunk()).await;
            let chunk = chunk.expect("the stream is quiet");
            self.read += &String::from_utf8_lossy(&chunk.ok().flatten()?);
        }
    }

    /// The workspace of the next change.
    pub async fn woken(&mut self) -> String {
        loop {
            if let Some((frame, rest)) = self.read.split_once("\n\n") {
                let data = frame.lines().find_map(|line| line.strip_prefix("data: ")).map(String::from);
                let revision = frame.lines().any(|line| line == "event: revision");
                self.read = rest.to_string();
                if let Some(data) = data.filter(|_| revision) {
                    let data: Value = serde_json::from_str(&data).unwrap();
                    return data["workspace"].as_str().unwrap().to_string();
                }
                continue;
            }
            let chunk = tokio::time::timeout(Duration::from_secs(10), self.response.chunk()).await;
            self.read += &String::from_utf8_lossy(&chunk.expect("the stream is quiet").unwrap().unwrap());
        }
    }

    /// Reads whatever was on its way and reports whether the stream ended within a few seconds.
    pub async fn ends(&mut self) -> bool {
        tokio::time::timeout(Duration::from_secs(5), async { while self.next().await.is_some() {} }).await.is_ok()
    }
}
