//! Local servers sharing one disposable database. All identities are synthetic.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use crew_core::{Config, Ctx, Entry, Result, Store};
use local_brain_server::crew::{CrewState, router};
use reqwest::{Client, Method, RequestBuilder, Response};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;

pub const OWNER: &str = "owner@example.invalid";
pub const OTHER: &str = "member@example.invalid";
pub const TOKEN: &str = "test-launch-token";
const REQUEST_LIMIT: Duration = Duration::from_secs(30);

pub struct Case {
    dir: TempDir,
    /// Not bound to any session, so it can always look inside.
    pub store: Arc<Store>,
}

pub fn config(actor: &str) -> Config {
    Config { models: RwLock::new(vec!["Local tools".into()]), user: actor.into(), ..Config::default() }
}

/// One running server and what its window knows.
pub struct Server {
    pub base: String,
    pub port: u16,
    pub state: CrewState,
    pub local: Value,
    pub http: Client,
}

impl Case {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("workspace.sqlite"), Arc::new(config(OWNER))).unwrap();
        Self { dir, store }
    }

    pub fn path(&self) -> PathBuf {
        self.dir.path().join("workspace.sqlite")
    }

    pub fn folder(&self) -> PathBuf {
        self.dir.path().to_path_buf()
    }

    pub async fn serve(&self, actor: &str) -> Server {
        self.serve_with(config(actor), 0, None).await
    }

    pub async fn serve_with(&self, config: Config, port: u16, ui: Option<PathBuf>) -> Server {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let bound = listener.local_addr().unwrap().port();
        let state = CrewState::open(self.path(), config, if port == 0 { bound } else { port }, TOKEN).unwrap();
        let app = router(state.clone(), ui);
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        // With a limit, so that a server that stops answering fails the test instead of hanging it.
        let http = Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(REQUEST_LIMIT).build();
        let http = http.unwrap();
        let base = format!("http://127.0.0.1:{bound}");
        let mut server = Server { base, port: bound, state, local: Value::Null, http };
        server.local = server.get("/api/session").await["local"].clone();
        server
    }

    /// A server for the owner of a new workspace.
    pub async fn studio(&self) -> (Server, String) {
        let me = self.serve(OWNER).await;
        let made = me.post("/api/workspaces", json!({"name": "Studio"})).await;
        (me, made["id"].as_str().unwrap().to_string())
    }

    pub fn open<T>(&self, wid: &str, actor: &str, f: impl FnOnce(&Ctx) -> Result<T>) -> T {
        self.store.edit(wid, actor, f).unwrap()
    }

    pub fn seed(&self, wid: &str, actor: &str, kind: &str, data: Value, scope: &str) -> Entry {
        self.open(wid, actor, |ctx| ctx.create(kind, data, scope))
    }
}

impl Server {
    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http.request(method, format!("{}{path}", self.base)).bearer_auth(TOKEN).header("x-mercury", "local")
    }

    pub fn try_get(&self, path: &str) -> impl Future<Output = Response> + use<> {
        let request = self.request(Method::GET, path).send();
        async { request.await.unwrap() }
    }

    pub fn try_post(&self, path: &str, body: Value) -> impl Future<Output = Response> + use<> {
        let request = self.request(Method::POST, path).json(&body).send();
        async { request.await.unwrap() }
    }

    pub fn get(&self, path: &str) -> impl Future<Output = Value> + use<> {
        let reply = self.try_get(path);
        async { answer(reply.await).await }
    }

    pub fn post(&self, path: &str, body: Value) -> impl Future<Output = Value> + use<> {
        let reply = self.try_post(path, body);
        async { answer(reply.await).await }
    }

    pub async fn act(&self, wid: &str, op: &str, body: Value) -> Value {
        self.post(&format!("/api/w/{wid}/action/{op}"), body).await
    }

    /// Invite `other` and accept for them.
    pub async fn join(&self, wid: &str, other: &Server, role: &str) {
        self.act(wid, "people.invite", json!({"address": other.state.actor, "role": role})).await;
        other.post(&format!("/api/invitations/{wid}"), json!({"accept": true})).await;
    }
}

async fn answer(response: Response) -> Value {
    let (status, url) = (response.status(), response.url().clone());
    let text = response.text().await.unwrap();
    assert_eq!(status, 200, "{url} {text}");
    serde_json::from_str(&text).unwrap()
}

/// The refusal's status, and its message in the only field the interface reads.
pub async fn refused(response: Response, status: u16) -> String {
    assert_eq!(response.status(), status, "{}", response.url());
    let body: Value = response.json().await.unwrap();
    assert_eq!(body.as_object().unwrap().len(), 1);
    body["detail"].as_str().unwrap().to_string()
}
