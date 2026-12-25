//! A person's connected apps: signing in, proving a credential, calling, and disconnecting.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use agent_engine::{Risk, ToolReply, ToolSpec};
use futures::FutureExt;
use futures::future::{BoxFuture, Shared};
use reqwest::Method as Verb;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderMap};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::task::AbortHandle;
use url::Url;

use crate::directory::{Auth, Catalog, Field, FieldKind, Kind, Method, Values, bearer, one, parse};
use crate::error::{Error, Result, invalid, refuse};
use crate::http::{Body, Http, Limits, Reply, WORK, answer, is_loopback};
use crate::mcp::{self, Resource, Tool};
use crate::oauth::{self, Grant, Listener, OWN_CLIENT_REDIRECT, Request, Target, now};
use crate::request::{locate, request_tools, risk, verb_of};

/// How long a sign-in page may stay open.
const PATIENCE: Duration = Duration::from_secs(600);
/// How long a list of tools is trusted before it is read again.
const FRESH: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Connected,
    /// The vendor turned the credential down, or wants more permissions.
    NeedsSignIn,
    /// The last check could not reach it.
    Unreachable,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Place {
    App {
        app: String,
        method: String,
    },
    /// A server the person added by address.
    Server {
        url: String,
        auth: Auth,
        /// The address carries a key, so all of it is sealed and `url` shows the rest.
        #[serde(default)]
        sealed: bool,
    },
    /// A program on this computer. Never passed through a shell.
    Command {
        program: String,
        args: Vec<String>,
        /// An argument carries a key, so all of them are sealed and `args` shows the rest.
        #[serde(default)]
        sealed: bool,
    },
}

/// What the interface may show. It holds no credential.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Connection {
    pub id: String,
    /// Opaque to this crate. Every call must name the same owner.
    pub owner: String,
    pub name: String,
    /// Prefix of its tool names, unique for the owner.
    pub handle: String,
    pub place: Place,
    pub account: Option<String>,
    pub status: Status,
    pub scopes: Vec<String>,
    pub connected: i64,
    pub checked: Option<i64>,
    pub error: Option<String>,
    /// Grows with every sign-in and every new credential, not with a renewed token.
    #[serde(default)]
    pub generation: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct Record {
    connection: Connection,
    /// What the person typed, without secrets.
    values: Values,
    /// Reference returned by `guard::secrets`.
    secret: Option<String>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Secrets {
    #[serde(default)]
    values: Values,
    /// Arguments of a program, when one of them is a key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    args: Vec<String>,
    #[serde(default)]
    grant: Option<Grant>,
    /// Where these may go: the place and typed values of the record when they were sealed. The
    /// record is a plain file, so an edit to it must not send them elsewhere.
    #[serde(default)]
    bound: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SignIn {
    pub id: String,
    /// Open this in the person's browser.
    pub url: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Started {
    Connected(Box<Connection>),
    SignIn(SignIn),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub status: u16,
    pub content_type: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Disconnected {
    /// The vendor confirmed that the access is gone.
    pub revoked: bool,
    /// Where the person can remove the access themselves.
    pub manage: Option<String>,
}

/// A connection that is not stored yet.
struct Draft {
    /// Set when an existing connection signs in again.
    id: Option<String>,
    owner: String,
    name: String,
    place: Place,
    method: Method,
    values: Values,
    args: Vec<String>,
}

/// What one request needs, with the credential applied.
struct Access {
    base: Url,
    headers: HeaderMap,
    values: Values,
    token: Option<String>,
}

/// Tools by the name an agent sees.
type Listing = Vec<(String, Tool)>;

#[derive(Default)]
struct Live {
    /// One refresh at a time, because a rotated token works once.
    gate: tokio::sync::Mutex<()>,
    /// Set once a disconnect begins. Nothing starts after that.
    closed: AtomicBool,
    client: Mutex<Option<Arc<mcp::Client>>>,
    tools: Mutex<Option<(Instant, Listing)>>,
}

/// A sign-in that is open in the browser. It stays listed while someone waits for it.
#[derive(Clone)]
struct Flow {
    owner: String,
    name: String,
    port: Option<u16>,
    stop: AbortHandle,
    done: Shared<BoxFuture<'static, Result<Connection>>>,
    /// The one-time value of this attempt, and where its answer is handed in on a server.
    state: String,
    hand_in: HandIn,
}

type HandIn = Arc<Mutex<Option<oneshot::Sender<BTreeMap<String, String>>>>>;

/// Where the vendor's answer is waited for.
enum Waiting {
    /// On this computer, by a listener of its own.
    Here(Listener),
    /// At the server's one return address, handed in by [`Apps::answer`].
    Returned(oneshot::Receiver<BTreeMap<String, String>>),
}

impl Flow {
    async fn end(self) {
        self.stop.abort();
        let _ = self.done.await;
    }
}

pub struct Settings {
    /// The folder `guard::secrets` keeps its key in.
    pub root: PathBuf,
    pub catalog: Catalog,
    /// How Mercury introduces itself to vendors.
    pub name: String,
    /// Read before every request, so the setting takes effect at once.
    pub on_device_only: Arc<dyn Fn() -> bool + Send + Sync>,
    pub limits: Limits,
}

impl Settings {
    pub fn new(
        root: impl Into<PathBuf>,
        on_device_only: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            root: root.into(),
            catalog: Catalog::built_in().clone(),
            name: "Mercury".into(),
            on_device_only: Arc::new(on_device_only),
            limits: WORK,
        }
    }
}

pub struct Apps {
    me: Weak<Self>,
    settings: Settings,
    http: Arc<Http>,
    files: Mutex<()>,
    live: Mutex<HashMap<String, Arc<Live>>>,
    flows: Mutex<HashMap<String, Flow>>,
    /// On a server: the one address every browser sign-in comes back to.
    returns_to: OnceLock<String>,
}

impl Apps {
    pub fn open(settings: Settings) -> Result<Arc<Self>> {
        let mut http = Http::new(&settings.name, settings.limits)?;
        http.on_device_only = settings.on_device_only.clone();
        Ok(Arc::new_cyclic(|me| Self {
            me: me.clone(),
            settings,
            http: Arc::new(http),
            files: Mutex::default(),
            live: Mutex::default(),
            flows: Mutex::default(),
            returns_to: OnceLock::new(),
        }))
    }

    pub fn catalog(&self) -> &Catalog {
        &self.settings.catalog
    }

    pub fn list(&self, owner: &str) -> Vec<Connection> {
        let mut found: Vec<_> = self
            .records()
            .into_iter()
            .map(|r| r.connection)
            .filter(|c| c.owner == owner)
            .collect();
        found.sort_by_key(|c| c.connected);
        found
    }

    pub fn get(&self, owner: &str, id: &str) -> Result<Connection> {
        Ok(self.record(owner, id)?.connection)
    }

    /// Whether there is no record with this id any more. One that cannot be read is still there.
    pub fn removed(&self, id: &str) -> bool {
        matches!(self.file(id).try_exists(), Ok(false))
    }

    /// The vendor allowed sending and nothing that reads, although Mercury asks for both.
    pub fn send_only(&self, connection: &Connection) -> bool {
        let Ok(Method { auth: Auth::Oauth { scopes, .. }, .. }) = self.method(connection) else {
            return false;
        };
        // These say who the person is, and read none of their things.
        const WHO: [&str; 5] = ["openid", "profile", "email", "offline_access", "User.Read"];
        let reads = |scope: &&String| !WHO.contains(&scope.as_str()) && !scope.to_ascii_lowercase().contains("send");
        let granted = &connection.scopes;
        granted.iter().any(|s| s.to_ascii_lowercase().contains("send"))
            && !granted.iter().any(|s| reads(&s))
            && scopes.iter().any(|s| reads(&s))
    }

    /// Connects an app from the directory. A key is proven before it is stored.
    pub async fn connect(
        self: &Arc<Self>,
        owner: &str,
        app: &str,
        method: &str,
        given: &Values,
    ) -> Result<Started> {
        let method = self.settings.catalog.method(app, method)?.clone();
        let values = method.accept(given)?;
        let place = Place::App {
            app: app.into(),
            method: method.id.clone(),
        };
        self.start(Draft {
            id: None,
            owner: owner.into(),
            name: app.into(),
            place,
            method,
            values,
            args: Vec::new(),
        })
        .await
    }

    /// Connects an MCP server by address, with a token or by signing in when it asks for that.
    pub async fn add_server(
        self: &Arc<Self>,
        owner: &str,
        name: &str,
        address: &str,
        token: Option<&str>,
    ) -> Result<Started> {
        self.add_server_with(owner, name, address, token, None, None).await
    }

    /// [`Apps::add_server`] for a server that takes its key under `header`, or that signs in with
    /// a client ID its team issued.
    pub async fn add_server_with(
        self: &Arc<Self>,
        owner: &str,
        name: &str,
        address: &str,
        token: Option<&str>,
        header: Option<&str>,
        client_id: Option<&str>,
    ) -> Result<Started> {
        let name = named(name)?;
        let header = header.map(str::trim).filter(|h| !h.is_empty()).map(key_header).transpose()?;
        let client_id = client_id.map(str::trim).filter(|c| !c.is_empty());
        let token = token.map(str::trim).filter(|t| !t.is_empty());
        if token.is_some() && client_id.is_some() {
            return invalid("Give a key or a client ID, not both.");
        }
        if header.is_some() && token.is_none() {
            return invalid("Enter the key that goes under this header.");
        }
        let url = parse(address.trim())?;
        let shown = shown(&url);
        let sealed = shown != url.as_str();
        let whole = sealed.then(|| ("address".to_string(), url.to_string()));
        let mut values = Values::from_iter(whole.clone());
        let auth = match token {
            Some(token) => {
                values.insert("token".into(), token.into());
                // A header the person named carries the key as it is.
                let (name, template) = match header {
                    Some(name) => (name, "{token}"),
                    None => ("Authorization".to_string(), "Bearer {token}"),
                };
                Auth::Key {
                    headers: BTreeMap::from([(name, template.to_string())]),
                }
            }
            None => match client_id {
                Some(id) => {
                    values.insert("client_id".into(), id.into());
                    own_client()
                }
                None => Auth::None,
            },
        };
        let draft = |auth: Auth, values: Values| Draft {
            id: None,
            owner: owner.into(),
            name: name.clone(),
            method: custom(&shown, auth.clone(), sealed),
            place: Place::Server {
                url: shown.clone(),
                auth,
                sealed,
            },
            values,
            args: Vec::new(),
        };
        let open = matches!(auth, Auth::None);
        match self.start(draft(auth, values)).await {
            Err(Error::SignIn(_)) if open => {
                self.start(draft(browser(), Values::from_iter(whole))).await
            }
            other => other,
        }
    }

    /// Connects an MCP server that runs as a program. `env` values are stored as secrets.
    pub async fn add_command(
        &self,
        owner: &str,
        name: &str,
        program: &str,
        args: &[String],
        env: &Values,
    ) -> Result<Connection> {
        let name = named(name)?;
        let program = program.trim();
        if program.is_empty() || program.contains('\0') || args.iter().any(|a| a.contains('\0')) {
            return invalid("Enter the program to run, such as npx.");
        }
        if env
            .iter()
            .any(|(k, v)| k.is_empty() || k.contains(['=', '\0']) || v.contains('\0'))
        {
            return invalid("Environment settings need a name without an equals sign.");
        }
        let client = mcp::Client::command(
            &self.http.name,
            mcp::Command {
                program: program.into(),
                args: args.into(),
                env: env.clone(),
            },
            self.http.work,
        );
        let shown = readable(args);
        let sealed = shown != args;
        let secrets = Secrets {
            values: env.clone(),
            args: if sealed { args.into() } else { Vec::new() },
            grant: None,
            bound: Value::Null,
        };
        let tools = client.tools().await.map_err(|e| quiet(e, &secrets))?;
        let place = Place::Command {
            program: program.into(),
            args: shown,
            sealed,
        };
        let draft = Draft {
            id: None,
            owner: owner.into(),
            name,
            method: custom("", Auth::None, false),
            place,
            values: secrets.values,
            args: secrets.args,
        };
        let connection = self.store(draft, None, None).await?;
        let live = self.live(&connection.id);
        *live.client.lock().expect("client") = Some(Arc::new(client));
        remember(&live, &connection, tools);
        Ok(connection)
    }

    /// Signs in again, or replaces a key. Values left out keep what is stored.
    pub async fn reconnect(
        self: &Arc<Self>,
        owner: &str,
        id: &str,
        given: &Values,
    ) -> Result<Started> {
        let record = self.record(owner, id)?;
        if matches!(record.connection.place, Place::Command { .. }) {
            return Ok(Started::Connected(Box::new(self.check(owner, id).await?)));
        }
        let mut method = self.method(&record.connection)?;
        let mut values = record.values.clone();
        values.extend(self.secrets(&record).await?.values);
        values.extend(given.iter().map(|(k, v)| (k.clone(), v.clone())));
        let values = method.accept(&values)?;
        if let Auth::Oauth { scopes, .. } = &mut method.auth
            && record.connection.status == Status::NeedsSignIn
        {
            *scopes = record.connection.scopes.clone();
        }
        let Connection {
            owner, name, place, ..
        } = record.connection;
        let draft = |method: Method, place: Place| Draft {
            id: Some(id.into()),
            owner: owner.clone(),
            name: name.clone(),
            place,
            method,
            values: values.clone(),
            args: Vec::new(),
        };
        // It lists its tools to anyone, but asked for a sign-in when one ran.
        if let Place::Server {
            url,
            auth: Auth::None,
            sealed,
        } = &place
            && record.connection.status == Status::NeedsSignIn
        {
            let place = Place::Server {
                url: url.clone(),
                auth: browser(),
                sealed: *sealed,
            };
            match self
                .start(draft(custom(url, browser(), *sealed), place))
                .await
            {
                Err(Error::Refused(_)) => {}
                other => return other,
            }
        }
        self.start(draft(method, place)).await
    }

    async fn start(self: &Arc<Self>, draft: Draft) -> Result<Started> {
        let base = draft.method.address(&draft.values)?;
        self.allow(&draft.name, &base)?;
        match &draft.method.auth {
            Auth::Oauth { .. } => Ok(Started::SignIn(self.sign_in(draft, &base).await?)),
            Auth::ClientCredentials { token, post, .. } => {
                let grant = oauth::client_credentials(
                    &self.http,
                    token,
                    &draft.values,
                    *post,
                    is_loopback(&base),
                )
                .await
                .map_err(|e| draft.explain(e))?;
                Ok(Started::Connected(Box::new(
                    self.settle(draft, Some(grant)).await?,
                )))
            }
            _ => Ok(Started::Connected(Box::new(
                self.settle(draft, None).await?,
            ))),
        }
    }

    async fn sign_in(self: &Arc<Self>, draft: Draft, base: &Url) -> Result<SignIn> {
        let Auth::Oauth {
            own_client,
            endpoints,
            scopes,
            extra,
            redirect,
        } = draft.method.auth.clone()
        else {
            return invalid(format!("{} does not use a browser sign-in.", draft.name));
        };
        let mut target = match &endpoints {
            Some(endpoints) => Target {
                server: oauth::documented(endpoints, &draft.values)?,
                ..Target::default()
            },
            None => {
                // The refusal names where to sign in and which permissions are needed.
                let challenge = match mcp::Client::remote(self.http.clone(), base.clone())
                    .tools()
                    .await
                {
                    Err(Error::Unauthorized(challenge)) => challenge,
                    Err(error @ Error::Unreachable(_)) => return Err(error),
                    _ => String::new(),
                };
                match oauth::discover(&self.http, base, &challenge).await? {
                    Some(target) => target,
                    None => {
                        return refuse(format!(
                            "{} does not say how to sign in. Add it with a token instead.",
                            draft.name
                        ));
                    }
                }
            }
        };
        if !scopes.is_empty() {
            target.scopes = scopes;
        }
        let returns_to = self.returns_to.get().cloned();
        if returns_to.is_some() && redirect.is_some() {
            return refuse(format!(
                "{} can only be connected from Mercury on a Mac: it sends the sign-in back to an address of the person's own computer.",
                draft.name
            ));
        }
        let hand_in = HandIn::default();
        let (waiting, came_back) = match &returns_to {
            Some(address) => {
                self.make_room(&draft, None).await;
                let (sender, handed) = oneshot::channel();
                *hand_in.lock().expect("hand in") = Some(sender);
                (Waiting::Returned(handed), address.clone())
            }
            None => {
                let fixed = own_client.then(|| redirect.unwrap_or_else(|| OWN_CLIENT_REDIRECT.into()));
                self.make_room(&draft, fixed.as_deref()).await;
                let listener = Listener::open(fixed.as_deref()).await?;
                let redirect = listener.redirect.clone();
                (Waiting::Here(listener), redirect)
            }
        };
        let (client, redirect) = if own_client {
            let id = draft.values.get("client_id").cloned().unwrap_or_default();
            (
                target
                    .server
                    .own_client(&id, draft.values.get("client_secret").map(String::as_str)),
                came_back,
            )
        } else {
            oauth::register(&self.http, &target, &came_back).await?
        };
        let (verifier, challenge) = oauth::pkce()?;
        let state = oauth::state()?;
        let request = Request {
            target: &target,
            client: &client,
            redirect: &redirect,
            state: &state,
            challenge: &challenge,
            extra: &extra,
        };
        let url = oauth::authorize_url(&request).await?;
        self.allow(&draft.name, &url)?;
        let id = uid();
        let (owner, name) = (draft.owner.clone(), draft.name.clone());
        // A server has one port for everybody's sign-ins, so none of them makes room by it.
        let port = returns_to.is_none().then(|| port(&redirect)).flatten();
        let one_time = state.clone();
        let (apps, base) = (self.clone(), base.clone());
        let work = tokio::spawn(async move {
            let request = Request {
                target: &target,
                client: &client,
                redirect: &redirect,
                state: &state,
                challenge: &challenge,
                extra: &extra,
            };
            let server = &target.server;
            let waited = async {
                match waiting {
                    Waiting::Here(listener) => listener.code(&state, server).await,
                    Waiting::Returned(handed) => match handed.await {
                        Ok(query) => oauth::outcome(&query, server),
                        Err(_) => refuse("This sign-in was cancelled."),
                    },
                }
            };
            let Ok(code) = tokio::time::timeout(PATIENCE, waited).await else {
                return refuse(format!(
                    "The {} sign-in was not finished in time. Connect again.",
                    draft.name
                ));
            };
            let code = code?;
            apps.allow(&draft.name, &base)?;
            let grant = oauth::exchange(&apps.http, &request, &code, &verifier)
                .await
                .map_err(|e| draft.explain(e))?;
            let done = apps.settle(draft, Some(grant.clone())).await;
            if done.is_err() {
                // Nobody would hold this access any more.
                let _ = oauth::revoke(&apps.http, &grant, target.server.local).await;
            }
            done
        });
        let flow = Flow {
            owner,
            name,
            port,
            stop: work.abort_handle(),
            done: work
                .map(|w| w.unwrap_or_else(|_| refuse("This sign-in was cancelled.")))
                .boxed()
                .shared(),
            state: one_time,
            hand_in,
        };
        self.flows.lock().expect("flows").insert(id.clone(), flow);
        Ok(SignIn {
            id,
            url: url.into(),
        })
    }

    /// A person who closed the page and starts over must not find the port taken.
    async fn make_room(&self, draft: &Draft, redirect: Option<&str>) {
        let taken = redirect.and_then(port);
        let old: Vec<Flow> = {
            let mut flows = self.flows.lock().expect("flows");
            let ids: Vec<String> = flows
                .iter()
                .filter(|(_, f)| {
                    (f.owner == draft.owner && f.name == draft.name)
                        || (taken.is_some() && taken == f.port)
                })
                .map(|(id, _)| id.clone())
                .collect();
            ids.iter().filter_map(|id| flows.remove(id)).collect()
        };
        for flow in old {
            flow.end().await;
        }
    }

    fn flow(&self, owner: &str, sign_in: &str) -> Result<Flow> {
        let flows = self.flows.lock().expect("flows");
        flows
            .get(sign_in)
            .filter(|f| f.owner == owner)
            .cloned()
            .ok_or(Error::Missing)
    }

    /// Waits until the person is done in the browser. The connection is stored even if nobody waits.
    pub async fn finish(&self, owner: &str, sign_in: &str) -> Result<Connection> {
        let done = self.flow(owner, sign_in)?.done.await;
        self.flows.lock().expect("flows").remove(sign_in);
        done
    }

    /// From now on every browser sign-in comes back to `address`, and its answer is handed in with
    /// [`Apps::answer`]. For a server, whose people are somewhere else.
    pub fn return_to(&self, address: String) {
        let _ = self.returns_to.set(address);
    }

    pub fn returns_to(&self) -> Option<&str> {
        self.returns_to.get().map(String::as_str)
    }

    /// Takes what the vendor sent back for one of `owner`'s sign-ins and finishes it. Once only.
    pub async fn answer(&self, owner: &str, sign_in: &str, query: BTreeMap<String, String>) -> Result<Connection> {
        let flow = self.flow(owner, sign_in)?;
        if query.get("state") != Some(&flow.state) {
            return Err(Error::Missing);
        }
        let sender = flow.hand_in.lock().expect("hand in").take().ok_or(Error::Missing)?;
        let _ = sender.send(query);
        flow.done.await
    }

    pub async fn cancel(&self, owner: &str, sign_in: &str) -> Result<()> {
        let flow = self.flow(owner, sign_in)?;
        self.flows.lock().expect("flows").remove(sign_in);
        flow.end().await;
        Ok(())
    }

    /// Proves the credential with a real read, then stores the connection.
    async fn settle(&self, draft: Draft, grant: Option<Grant>) -> Result<Connection> {
        let secrets = Secrets {
            values: draft.values.clone(),
            grant: grant.clone(),
            ..Secrets::default()
        };
        let access = access(&draft.method, &Values::new(), &secrets)?;
        let (account, client, tools) = match draft.method.kind {
            Kind::Api => (
                self.probe(&draft.name, &draft.method, &access).await?,
                None,
                Vec::new(),
            ),
            Kind::Mcp => {
                let client = mcp::Client::remote(self.http.clone(), access.base.clone());
                client.authorize(access.headers.clone());
                let tools = prove(&client, &draft.method)
                    .await
                    .map_err(|e| quiet(not_accepted(&draft.name, e), &secrets))?;
                (None, Some(client), tools)
            }
        };
        let connection = self.store(draft, grant, account).await?;
        if let Some(client) = client {
            let live = self.live(&connection.id);
            *live.client.lock().expect("client") = Some(Arc::new(client));
            remember(&live, &connection, tools);
        }
        Ok(connection)
    }

    async fn store(
        &self,
        draft: Draft,
        grant: Option<Grant>,
        account: Option<String>,
    ) -> Result<Connection> {
        let id = draft.id.clone().unwrap_or_else(uid);
        let live = self.live(&id);
        // A renewal of the old sign-in must not overwrite the new one.
        let _gate = live.gate.lock().await;
        let old = match &draft.id {
            Some(id) => Some(self.record(&draft.owner, id)?),
            None => None,
        };
        let command = matches!(draft.place, Place::Command { .. });
        let secret = |id: &str| {
            command
                || draft
                    .method
                    .fields
                    .iter()
                    .any(|f| f.id == id && f.kind == FieldKind::Secret)
        };
        let (hidden, values): (Values, Values) =
            draft.values.into_iter().partition(|(k, _)| secret(k));
        let scopes = grant.as_ref().map(|g| g.scopes.clone()).unwrap_or_default();
        let sealed = self
            .seal(
                &id,
                Secrets {
                    values: hidden,
                    args: draft.args,
                    grant,
                    bound: json!([draft.place, values]),
                },
            )
            .await?;
        let connection = {
            let _files = self.files.lock().expect("files");
            let connection = Connection {
                id,
                handle: old.as_ref().map_or_else(
                    || self.handle(&draft.owner, &draft.name),
                    |r| r.connection.handle.clone(),
                ),
                owner: draft.owner,
                name: draft.name,
                place: draft.place,
                account,
                status: Status::Connected,
                scopes,
                generation: old.as_ref().map_or(0, |r| r.connection.generation + 1),
                connected: old.map_or_else(now, |r| r.connection.connected),
                checked: Some(now()),
                error: None,
            };
            self.write(&Record {
                connection: connection.clone(),
                values,
                secret: Some(sealed),
            })?;
            connection
        };
        self.forget(&connection.id).await;
        Ok(connection)
    }

    /// Reads something harmless and records whether the connection still works.
    pub async fn check(&self, owner: &str, id: &str) -> Result<Connection> {
        let record = self.record(owner, id)?;
        let live = self.live(id);
        *live.tools.lock().expect("tools") = None;
        let result = self.verify(&record).await;
        self.update(id, |c| {
            c.checked = Some(now());
            c.error = result.as_ref().err().map(ToString::to_string);
            c.status = match &result {
                Ok(account) => {
                    c.account = account.clone().or(c.account.take());
                    Status::Connected
                }
                Err(Error::Unreachable(_) | Error::Timeout(_) | Error::OnDeviceOnly(_))
                    if c.status != Status::NeedsSignIn =>
                {
                    Status::Unreachable
                }
                Err(Error::Answer {
                    code: 429 | 500..=599,
                    ..
                }) if c.status != Status::NeedsSignIn => Status::Unreachable,
                Err(_) if matches!(c.place, Place::Command { .. }) => Status::Unreachable,
                Err(_) => Status::NeedsSignIn,
            };
        })
    }

    async fn verify(&self, record: &Record) -> Result<Option<String>> {
        let method = self.method(&record.connection)?;
        if method.kind == Kind::Mcp {
            let tools = self
                .with_client(record, |client| {
                    let method = method.clone();
                    Box::pin(async move { prove(&client, &method).await })
                })
                .await?;
            remember(&self.live(&record.connection.id), &record.connection, tools);
            return Ok(None);
        }
        let first = self.access(record, None).await?;
        match self.probe(&record.connection.name, &method, &first).await {
            Err(Error::SignIn(_)) if first.token.is_some() => {
                let next = self.access(record, first.token.as_deref()).await?;
                self.probe(&record.connection.name, &method, &next).await
            }
            other => other,
        }
    }

    async fn probe(&self, name: &str, method: &Method, access: &Access) -> Result<Option<String>> {
        let Some(probe) = &method.probe else {
            return Ok(None);
        };
        let path = probe.path.as_deref().unwrap_or_default();
        let verb = if probe.body.is_some() {
            Verb::POST
        } else {
            Verb::GET
        };
        let reply = self
            .fetch(method, access, verb, path, &probe.query, probe.body.clone())
            .await?;
        if reply.status == 401 {
            return Err(Error::SignIn(name.into()));
        }
        let host = access.base.host_str().unwrap_or(name);
        if !(200..300).contains(&reply.status) {
            return Err(quiet(answer(host, &reply), &access.secrets()));
        }
        let value = reply.json().unwrap_or_default();
        if probe
            .expect
            .iter()
            .any(|(at, wanted)| value.pointer(at) != Some(wanted))
        {
            return Err(Error::SignIn(name.into()));
        }
        let account = probe.account.as_ref().and_then(|at| value.pointer(at));
        Ok(account
            .and_then(|v| {
                v.as_str()
                    .map(String::from)
                    .or_else(|| v.is_number().then(|| v.to_string()))
            })
            .map(|a| a.chars().take(120).collect()))
    }

    /// One request to an app's API. Other hosts, redirects and method overrides are refused.
    pub async fn request(
        &self,
        owner: &str,
        id: &str,
        verb: &str,
        path: &str,
        query: &Values,
        body: Option<Value>,
    ) -> Result<Answer> {
        let record = self.record(owner, id)?;
        let method = self.method(&record.connection)?;
        if method.kind != Kind::Api {
            return invalid(format!(
                "{} works through its tools, not through requests.",
                record.connection.name
            ));
        }
        let verb = verb_of(verb)?;
        let mut access = self.access(&record, None).await?;
        let mut reply = self
            .fetch(&method, &access, verb.clone(), path, query, body.clone())
            .await?;
        if reply.status == 401 && access.token.is_some() {
            access = match self.access(&record, access.token.as_deref()).await {
                Err(Error::SignIn(_)) => return self.lost(&record, ""),
                other => other?,
            };
            reply = self
                .fetch(&method, &access, verb, path, query, body)
                .await?;
        }
        // One path may be closed to a key that works elsewhere, so the probe decides.
        if reply.status == 401
            && self
                .probe(&record.connection.name, &method, &access)
                .await
                .is_err()
        {
            return self.lost(&record, "");
        }
        let content_type = reply.header(CONTENT_TYPE).to_string();
        let Ok(text) = String::from_utf8(reply.body) else {
            return Err(Error::Unread(format!(
                "{} answered with a file, which can’t be read as text.",
                record.connection.name
            )));
        };
        Ok(Answer {
            status: reply.status,
            content_type,
            body: access.hide(text),
        })
    }

    async fn fetch(
        &self,
        method: &Method,
        access: &Access,
        verb: Verb,
        path: &str,
        query: &Values,
        body: Option<Value>,
    ) -> Result<Reply> {
        let url = locate(
            &access.base,
            &method.allowed_hosts(&access.base),
            path,
            query,
        )?;
        let reads = verb == Verb::GET || verb == Verb::HEAD;
        let body = match (&method.auth, body) {
            (Auth::Form { field, credentials }, Some(Value::Object(mut document)))
                if verb == Verb::POST =>
            {
                let filled: Result<serde_json::Map<String, Value>> = credentials
                    .iter()
                    .map(|(k, t)| {
                        Ok((k.clone(), crate::directory::fill(t, &access.values)?.into()))
                    })
                    .collect();
                document.insert("credentials".into(), filled?.into());
                Body::Form(vec![(field.clone(), Value::Object(document).to_string())])
            }
            (Auth::Form { .. }, _) => {
                return invalid("This app only takes POST with a JSON object.");
            }
            (_, Some(_)) if reads => return invalid("A request that reads can’t carry a body."),
            (_, Some(body)) => Body::Json(body),
            (_, None) => Body::Empty,
        };
        let mut headers =
            HeaderMap::from_iter([(ACCEPT, "application/json".parse().expect("static"))]);
        // Last, so the credential always wins.
        headers.extend(access.headers.clone());
        self.http
            .send(
                verb,
                &url,
                headers,
                body,
                is_loopback(&access.base),
                self.http.work,
            )
            .await
    }

    pub fn risk(&self, owner: &str, id: &str, verb: &str, path: &str) -> Result<Risk> {
        Ok(risk(
            &self.method(&self.record(owner, id)?.connection)?,
            verb,
            path,
            &Values::new(),
            None,
        ))
    }

    /// What an agent may use. Names start with the connection's handle.
    pub async fn tools(&self, owner: &str, id: &str) -> Result<Vec<ToolSpec>> {
        let record = self.record(owner, id)?;
        let method = self.method(&record.connection)?;
        if method.kind == Kind::Api {
            let base = access(&method, &record.values, &self.secrets(&record).await?)?.base;
            return Ok(request_tools(&record.connection, &method, &base));
        }
        let tools = self.listing(&record).await?;
        Ok(tools
            .into_iter()
            .map(|(name, tool)| ToolSpec {
                name,
                description: tool.description,
                input_schema: tool.input_schema,
                risk: tool.risk,
            })
            .collect())
    }

    /// [`Apps::tools`] as the server lists them now, for the check right before a call.
    pub async fn fresh_tools(&self, owner: &str, id: &str) -> Result<Vec<ToolSpec>> {
        self.record(owner, id)?;
        *self.live(id).tools.lock().expect("tools") = None;
        self.tools(owner, id).await
    }

    /// The address a call with `input` goes to. `None` for a program on this computer.
    pub async fn destination(&self, owner: &str, id: &str, input: &Value) -> Result<Option<String>> {
        let record = self.record(owner, id)?;
        if matches!(record.connection.place, Place::Command { .. }) {
            return Ok(None);
        }
        let method = self.method(&record.connection)?;
        let base = access(&method, &record.values, &self.secrets(&record).await?)?.base;
        if method.kind != Kind::Api {
            return Ok(Some(base.into()));
        }
        let path = input["path"].as_str().unwrap_or_default();
        let url = locate(&base, &method.allowed_hosts(&base), path, &Values::new())?;
        Ok(Some(url.into()))
    }

    /// Runs one of [`Apps::tools`]. The reply is text from outside and must be treated as data.
    pub async fn call(
        &self,
        owner: &str,
        id: &str,
        tool: &str,
        input: &Value,
    ) -> Result<ToolReply> {
        let record = self.record(owner, id)?;
        let method = self.method(&record.connection)?;
        if method.kind == Kind::Api {
            return self
                .call_request(&record.connection, &method, tool, input)
                .await;
        }
        let Some((_, found)) = self
            .listing(&record)
            .await?
            .into_iter()
            .find(|(name, _)| name == tool)
        else {
            return invalid(format!(
                "{} has no tool named {tool}.",
                record.connection.name
            ));
        };
        let reply = self
            .with_client(&record, |client| {
                let (found, input) = (found.clone(), input.clone());
                Box::pin(async move { client.call(&found, &input).await })
            })
            .await?;
        let secrets = self.secrets(&record).await?;
        Ok(ToolReply {
            content: hide(reply.content, &secrets),
            is_error: reply.is_error,
        })
    }

    async fn call_request(
        &self,
        connection: &Connection,
        method: &Method,
        tool: &str,
        input: &Value,
    ) -> Result<ToolReply> {
        let path = input["path"].as_str().unwrap_or_default();
        let form = matches!(method.auth, Auth::Form { .. });
        let given = input["method"].as_str().unwrap_or(if form { "POST" } else { "GET" });
        let granted = match tool.strip_prefix(&connection.handle) {
            Some("_read") => Risk::Read,
            Some("_write") => Risk::Write,
            Some("_change") => Risk::High,
            _ => return invalid(format!("{} has no tool named {tool}.", connection.name)),
        };
        let query: Values = input["query"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| {
                (
                    k.clone(),
                    v.as_str().map_or_else(|| v.to_string(), String::from),
                )
            })
            .collect();
        let body = input.get("body").filter(|b| !b.is_null()).cloned();
        // The approval was given for this class of call, so nothing stronger may pass.
        if risk(method, given, path, &query, body.as_ref()) > granted {
            return refuse(format!(
                "{given} {path} changes something in {}. Use {}_change for it.",
                connection.name, connection.handle
            ));
        }
        let answer = self
            .request(&connection.owner, &connection.id, given, path, &query, body)
            .await?;
        let failed = answer.status >= 400;
        Ok(ToolReply {
            content: if failed || answer.body.is_empty() {
                format!("HTTP {}\n{}", answer.status, answer.body)
            } else {
                answer.body
            },
            is_error: failed,
        })
    }

    pub async fn resources(&self, owner: &str, id: &str) -> Result<Vec<Resource>> {
        let record = self.mcp_record(owner, id)?;
        self.with_client(&record, |client| {
            Box::pin(async move { client.resources().await })
        })
        .await
    }

    pub async fn read_resource(&self, owner: &str, id: &str, uri: &str) -> Result<String> {
        let record = self.mcp_record(owner, id)?;
        let text = self
            .with_client(&record, |client| {
                let uri = uri.to_string();
                Box::pin(async move { client.read(&uri).await })
            })
            .await?;
        Ok(hide(text, &self.secrets(&record).await?))
    }

    fn mcp_record(&self, owner: &str, id: &str) -> Result<Record> {
        let record = self.record(owner, id)?;
        if self.method(&record.connection)?.kind != Kind::Mcp {
            return invalid(format!("{} offers no resources.", record.connection.name));
        }
        Ok(record)
    }

    /// Asks the vendor to end the access where it can, then deletes everything stored here.
    pub async fn disconnect(&self, owner: &str, id: &str) -> Result<Disconnected> {
        let live = self.live(id);
        let record = match self.record(owner, id) {
            Ok(record) => record,
            Err(_) if self.unreadable(owner).iter().any(|found| found == id) => {
                fs::remove_file(self.file(id)).map_err(|e| Error::Storage(e.to_string()))?;
                self.forget(id).await;
                guard::secrets::delete_secret(&account(id));
                return Ok(Disconnected { revoked: false, manage: None });
            }
            Err(error) => return Err(error),
        };
        live.closed.store(true, Ordering::Release);
        // A program ends first, so that a call in progress cannot carry on.
        if matches!(record.connection.place, Place::Command { .. }) {
            self.forget(id).await;
        }
        // A renewal in flight finishes first, so its new token is revoked too.
        let _gate = live.gate.lock().await;
        let record = self.record(owner, id)?;
        let method = self.method(&record.connection).ok();
        let mut revoked = false;
        if let Ok(Secrets {
            grant: Some(grant), ..
        }) = self.secrets(&record).await
            && let Ok(token) = parse(&grant.token)
            && self.allow(&record.connection.name, &token).is_ok()
        {
            revoked = oauth::revoke(&self.http, &grant, is_loopback(&token))
                .await
                .unwrap_or(false);
        }
        {
            let _files = self.files.lock().expect("files");
            fs::remove_file(self.file(id)).map_err(|e| {
                live.closed.store(false, Ordering::Release);
                Error::Storage(e.to_string())
            })?;
        }
        self.forget(id).await;
        guard::secrets::delete_secret(&account(id));
        Ok(Disconnected {
            revoked,
            manage: method.and_then(|m| m.get),
        })
    }

    async fn listing(&self, record: &Record) -> Result<Listing> {
        let live = self.live(&record.connection.id);
        if let Some((at, tools)) = &*live.tools.lock().expect("tools")
            && at.elapsed() < FRESH
        {
            return Ok(tools.clone());
        }
        let tools = self
            .with_client(record, |client| {
                Box::pin(async move { client.tools().await })
            })
            .await?;
        Ok(remember(&live, &record.connection, tools))
    }

    /// Runs MCP work with a valid credential, renewing it once when the server turns it down.
    async fn with_client<T>(
        &self,
        record: &Record,
        work: impl Fn(Arc<mcp::Client>) -> BoxFuture<'static, Result<T>>,
    ) -> Result<T> {
        if let Place::Command {
            program,
            args,
            sealed,
        } = &record.connection.place
        {
            let live = self.live(&record.connection.id);
            if live.closed.load(Ordering::Acquire) {
                return Err(Error::Missing);
            }
            let known = live.client.lock().expect("client").clone();
            let client = match known {
                Some(client) => client,
                None => {
                    let secrets = self.secrets(record).await?;
                    let command = mcp::Command {
                        program: program.clone(),
                        args: if *sealed { secrets.args } else { args.clone() },
                        env: secrets.values,
                    };
                    let mut slot = live.client.lock().expect("client");
                    // Looked at under the lock that a disconnect takes the client with.
                    if live.closed.load(Ordering::Acquire) {
                        return Err(Error::Missing);
                    }
                    slot
                        .get_or_insert_with(|| {
                            Arc::new(mcp::Client::command(
                                &self.http.name,
                                command,
                                self.http.work,
                            ))
                        })
                        .clone()
                }
            };
            return match work(client).await {
                Err(error) => Err(quiet(error, &self.secrets(record).await?)),
                done => done,
            };
        }
        let mut stale = None;
        loop {
            let access = match self.access(record, stale.as_deref()).await {
                Err(Error::SignIn(_)) => return self.lost(record, ""),
                other => other?,
            };
            let live = self.live(&record.connection.id);
            if live.closed.load(Ordering::Acquire) {
                return Err(Error::Missing);
            }
            let client = live
                .client
                .lock()
                .expect("client")
                .get_or_insert_with(|| {
                    Arc::new(mcp::Client::remote(self.http.clone(), access.base.clone()))
                })
                .clone();
            client.authorize(access.headers.clone());
            match work(client).await {
                Err(Error::Unauthorized(challenge)) => {
                    if stale.is_some()
                        || access.token.is_none()
                        || challenge.contains("insufficient_scope")
                    {
                        return self.lost(record, &challenge);
                    }
                    stale = access.token.clone();
                }
                other => return other.map_err(|e| quiet(e, &access.secrets())),
            }
        }
    }

    /// Records that the person has to sign in again, with the permissions that were missing.
    fn lost<T>(&self, record: &Record, challenge: &str) -> Result<T> {
        let error = Error::SignIn(record.connection.name.clone());
        self.update(&record.connection.id, |c| {
            c.status = Status::NeedsSignIn;
            c.checked = Some(now());
            c.error = Some(error.to_string());
            for scope in oauth::parameter(challenge, "scope")
                .unwrap_or_default()
                .split_whitespace()
            {
                if !c.scopes.iter().any(|s| s == scope) {
                    c.scopes.push(scope.into());
                }
            }
        })?;
        Err(error)
    }

    /// The credential, renewed when it is about to end or when it equals `stale`.
    /// Runs on its own, because a renewed token that is not stored is lost when the caller gives up.
    async fn access(&self, record: &Record, stale: Option<&str>) -> Result<Access> {
        let me = self.me.upgrade().ok_or(Error::Missing)?;
        let (record, stale) = (record.clone(), stale.map(String::from));
        tokio::spawn(async move { me.current(&record, stale.as_deref()).await })
            .await
            .map_err(|e| Error::Storage(e.to_string()))?
    }

    async fn current(&self, record: &Record, stale: Option<&str>) -> Result<Access> {
        let method = self.method(&record.connection)?;
        let id = &record.connection.id;
        let live = self.live(id);
        let _gate = live.gate.lock().await;
        // Another request may have renewed it while this one waited.
        let record = self.record(&record.connection.owner, id)?;
        let mut secrets = self.secrets(&record).await?;
        let base = access(&method, &record.values, &secrets)?.base;
        self.allow(&record.connection.name, &base)?;
        if let Some(grant) = &secrets.grant
            && (grant.stale() || stale == Some(grant.access.as_str()))
        {
            let local = is_loopback(&base);
            let fresh = match &method.auth {
                Auth::ClientCredentials { token, post, .. } => {
                    let mut values = record.values.clone();
                    values.extend(secrets.values.clone());
                    oauth::client_credentials(&self.http, token, &values, *post, local).await
                }
                _ => oauth::refresh(&self.http, grant, local).await,
            };
            let fresh = fresh.map_err(|e| match e {
                Error::SignIn(_) | Error::Unauthorized(_) => {
                    Error::SignIn(record.connection.name.clone())
                }
                other => quiet(other, &secrets),
            })?;
            let scopes = fresh.scopes.clone();
            secrets.grant = Some(fresh);
            let sealed = self.seal(id, secrets.clone()).await?;
            let _files = self.files.lock().expect("files");
            let mut record = self.read(id)?;
            record.secret = Some(sealed);
            record.connection.scopes = scopes;
            record.connection.status = Status::Connected;
            record.connection.error = None;
            self.write(&record)?;
        }
        access(&method, &record.values, &secrets)
    }

    fn allow(&self, name: &str, url: &Url) -> Result<()> {
        if !is_loopback(url) && (self.http.on_device_only)() {
            Err(Error::OnDeviceOnly(name.into()))
        } else {
            Ok(())
        }
    }

    fn method(&self, connection: &Connection) -> Result<Method> {
        match &connection.place {
            Place::App { app, method } => self.settings.catalog.method(app, method).cloned(),
            Place::Server { url, auth, sealed } => Ok(custom(url, auth.clone(), *sealed)),
            Place::Command { .. } => Ok(custom("", Auth::None, false)),
        }
    }

    fn live(&self, id: &str) -> Arc<Live> {
        self.live
            .lock()
            .expect("live")
            .entry(id.into())
            .or_default()
            .clone()
    }

    /// Drops the client and the tool list. The lock that renews the token stays.
    async fn forget(&self, id: &str) {
        let live = self.live(id);
        *live.tools.lock().expect("tools") = None;
        let client = live.client.lock().expect("client").take();
        if let Some(client) = client {
            client.close().await;
        }
    }

    /// Whether this connection's program is running now.
    pub fn running(&self, id: &str) -> bool {
        self.live(id).client.lock().expect("client").is_some()
    }

    /// Ends one running program. The connection stays.
    pub async fn stop_program(&self, owner: &str, id: &str) -> Result<()> {
        self.record(owner, id)?;
        let live = self.live(id);
        *live.tools.lock().expect("tools") = None;
        let client = live.client.lock().expect("client").take();
        if let Some(client) = client {
            client.kill().await;
        }
        Ok(())
    }

    /// Ends every running program. The connections stay.
    pub async fn stop_programs(&self) {
        for record in self.records() {
            if !matches!(record.connection.place, Place::Command { .. }) {
                continue;
            }
            let client = self.live(&record.connection.id).client.lock().expect("client").take();
            if let Some(client) = client {
                client.kill().await;
            }
        }
    }

    /// Connections whose record is damaged. They can only be removed. One that still names another
    /// owner is left alone.
    pub fn unreadable(&self, owner: &str) -> Vec<String> {
        let Ok(files) = fs::read_dir(self.folder()) else {
            return Vec::new();
        };
        let mut found: Vec<String> = files
            .flatten()
            .filter_map(|f| f.file_name().to_str()?.strip_suffix(".json").map(String::from))
            .filter(|id| matches!(self.read(id), Err(Error::Storage(_))))
            .filter(|id| {
                let text = fs::read(self.file(id)).unwrap_or_default();
                let value: Value = serde_json::from_slice(&text).unwrap_or_default();
                value["connection"]["owner"].as_str().is_none_or(|o| o == owner)
            })
            .collect();
        found.sort();
        found
    }

    fn handle(&self, owner: &str, name: &str) -> String {
        let words: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    ' '
                }
            })
            .collect();
        let base: String = words
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("_")
            .chars()
            .take(24)
            .collect();
        let base = if base.is_empty() { "app".into() } else { base };
        let taken: Vec<String> = self.list(owner).into_iter().map(|c| c.handle).collect();
        (1..)
            .map(|n| {
                if n == 1 {
                    base.clone()
                } else {
                    format!("{base}_{n}")
                }
            })
            .find(|h| !taken.contains(h))
            .expect("numbers do not end")
    }

    async fn seal(&self, id: &str, secrets: Secrets) -> Result<String> {
        let (root, account) = (self.settings.root.clone(), account(id));
        let text = serde_json::to_string(&secrets).map_err(|e| Error::Storage(e.to_string()))?;
        let sealed = tokio::task::spawn_blocking(move || {
            guard::secrets::seal_secret(&root, &account, &text)
        })
        .await;
        sealed
            .map_err(|e| Error::Storage(e.to_string()))?
            .map_err(Error::Storage)
    }

    async fn secrets(&self, record: &Record) -> Result<Secrets> {
        let changed = || {
            Error::Storage("its settings were changed outside Mercury. Remove it and connect it again.".into())
        };
        let sealed = record.secret.clone();
        let sealed = sealed.filter(|s| guard::secrets::is_sealed(s)).ok_or_else(changed)?;
        let (root, field) = (self.settings.root.clone(), account(&record.connection.id));
        let text = tokio::task::spawn_blocking(move || guard::secrets::open_secret(&root, &field, &sealed)).await;
        let text = text
            .map_err(|e| Error::Storage(e.to_string()))?
            .map_err(Error::Storage)?;
        let secrets: Secrets = serde_json::from_str(&text).map_err(|_| {
            Error::Storage("its credential could not be read. Connect it again.".into())
        })?;
        // With nothing sealed, an edited address carries nothing away. A program still runs.
        let guarded = matches!(record.connection.place, Place::Command { .. })
            || !secrets.values.is_empty()
            || secrets.grant.is_some();
        if guarded && secrets.bound != json!([record.connection.place, record.values]) {
            return Err(changed());
        }
        Ok(secrets)
    }

    fn folder(&self) -> PathBuf {
        self.settings.root.join(".rain/connections")
    }

    fn file(&self, id: &str) -> PathBuf {
        self.folder().join(format!("{id}.json"))
    }

    fn records(&self) -> Vec<Record> {
        let Ok(files) = fs::read_dir(self.folder()) else {
            return Vec::new();
        };
        let ids = files.flatten().filter_map(|f| {
            f.file_name()
                .to_str()?
                .strip_suffix(".json")
                .map(String::from)
        });
        ids.filter_map(|id| {
            self.read(&id)
                .inspect_err(|e| tracing::warn!("connection {id} skipped: {e}"))
                .ok()
        })
        .collect()
    }

    fn record(&self, owner: &str, id: &str) -> Result<Record> {
        self.read(id)
            .ok()
            .filter(|r| r.connection.owner == owner)
            .ok_or(Error::Missing)
    }

    fn read(&self, id: &str) -> Result<Record> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(Error::Missing);
        }
        let text = fs::read(self.file(id)).map_err(|_| Error::Missing)?;
        serde_json::from_slice(&text).map_err(|e| Error::Storage(e.to_string()))
    }

    fn write(&self, record: &Record) -> Result<()> {
        let text = serde_json::to_vec_pretty(record).map_err(|e| Error::Storage(e.to_string()))?;
        save(&self.folder(), &self.file(&record.connection.id), &text)
            .map_err(|e| Error::Storage(e.to_string()))
    }

    fn update(&self, id: &str, change: impl FnOnce(&mut Connection)) -> Result<Connection> {
        let _files = self.files.lock().expect("files");
        let mut record = self.read(id)?;
        change(&mut record.connection);
        self.write(&record)?;
        Ok(record.connection)
    }
}

impl Draft {
    fn explain(&self, error: Error) -> Error {
        let secrets = Secrets {
            values: self.values.clone(),
            ..Secrets::default()
        };
        quiet(not_accepted(&self.name, error), &secrets)
    }
}

impl Access {
    fn secrets(&self) -> Secrets {
        let mut values = self.values.clone();
        // The same secret in the form it travels in.
        let sent = self
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok());
        if let Some(pair) = sent.and_then(|v| v.strip_prefix("Basic ")) {
            values.insert("basic".into(), pair.into());
        }
        Secrets {
            values,
            args: Vec::new(),
            grant: self.token.clone().map(|access| Grant {
                access,
                ..Grant::default()
            }),
            bound: Value::Null,
        }
    }

    /// Some services repeat a credential in their answer.
    fn hide(&self, text: String) -> String {
        hide(text, &self.secrets())
    }
}

/// Explanations are stored and shown, so they may not repeat a credential.
fn quiet(error: Error, secrets: &Secrets) -> Error {
    match error {
        Error::Answer {
            from,
            code,
            message,
        } => Error::Answer {
            from,
            code,
            message: hide(message, secrets),
        },
        Error::Refused(message) => Error::Refused(hide(message, secrets)),
        Error::Unread(message) => Error::Unread(hide(message, secrets)),
        other => other,
    }
}

/// The parts of an address that can be a key: query values and long steps in the path.
fn keys(url: &Url) -> Vec<String> {
    let steps = url.path().split('/').filter(|s| s.len() >= 20);
    url.query_pairs()
        .map(|(_, v)| v.into_owned())
        .chain(steps.map(String::from))
        .collect()
}

/// An address without anything that can be a key.
fn shown(url: &Url) -> String {
    let mut plain = url.clone();
    plain.set_query(None);
    plain.set_fragment(None);
    keys(url)
        .iter()
        .filter(|k| k.len() >= 20)
        .fold(plain.to_string(), |text, key| text.replace(key, "…"))
}

/// The parts of a program's argument that can be a key. `before` is the argument in front of it.
fn private(before: &str, arg: &str) -> Vec<String> {
    let named = |name: &str| {
        let name = name.to_ascii_lowercase();
        ["token", "key", "secret", "pass", "auth", "credential"]
            .iter()
            .any(|word| name.contains(word))
    };
    // "Bearer" in front of a token is no secret, and an answer may repeat the token without it.
    let bare = |value: &str| {
        let value = value.trim();
        let schemes = ["Bearer ", "Basic ", "Token "];
        let found = schemes.iter().find_map(|s| value.strip_prefix(s));
        found.unwrap_or(value).to_string()
    };
    if before.starts_with('-') && !before.contains('=') && !arg.starts_with('-') {
        if before == "-H" || before.ends_with("header") {
            return vec![bare(arg.split_once(':').map_or(arg, |(_, value)| value))];
        }
        if named(before) {
            return vec![bare(arg)];
        }
    }
    if let Some((_, rest)) = arg.split_once("://") {
        let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
        let mut steps = place.split('/');
        let user = steps.next().and_then(|a| a.rsplit_once('@'));
        let (user, password) = user.map_or(("", ""), |(u, _)| u.split_once(':').unwrap_or((u, "")));
        return query
            .split(['&', '#'])
            .filter_map(|pair| pair.split_once('='))
            .map(|(_, value)| value)
            .chain(steps.chain([user]).filter(|step| step.len() >= 20))
            .chain([password])
            .map(String::from)
            .collect();
    }
    for mark in [": ", "="] {
        if let Some((name, value)) = arg.split_once(mark)
            && named(name)
        {
            return vec![bare(value)];
        }
    }
    // Keys that say what they are.
    const MARKS: [&str; 17] = [
        "sk-", "sk_", "rk_", "ghp_", "gho_", "ghu_", "ghs_", "github_pat_", "glpat-", "xoxb-", "xoxp-",
        "AIza", "AKIA", "ya29.", "eyJ", "shpat_", "lin_api_",
    ];
    if arg.len() >= 16 && !arg.contains([' ', '/']) && MARKS.iter().any(|mark| arg.starts_with(mark)) {
        return vec![arg.into()];
    }
    // Long, mixed and without the marks of a path or a package: nothing a person would type.
    arg.split(['=', ':', ',', ' '])
        .filter(|word| {
            let has = |test: fn(&char) -> bool| word.chars().any(|c| test(&c));
            let plain = word
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            let hex = word.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
            let mixed = has(char::is_ascii_uppercase) && has(char::is_ascii_lowercase);
            // Or one unbroken run of letters and digits.
            let solid = word.chars().all(|c| c.is_ascii_alphanumeric());
            plain && word.len() >= 20 && has(char::is_ascii_digit) && (hex || mixed || solid)
        })
        .map(String::from)
        .collect()
}

/// The parts that can be a key in all arguments, one list per argument.
fn typed(args: &[String]) -> impl Iterator<Item = Vec<String>> {
    let before = std::iter::once("").chain(args.iter().map(String::as_str));
    args.iter()
        .zip(before)
        .map(|(arg, before)| private(before, arg))
}

/// Arguments without anything that can be a key.
fn readable(args: &[String]) -> Vec<String> {
    args.iter()
        .zip(typed(args))
        .map(|(arg, keys)| {
            keys.iter()
                .filter(|key| !key.is_empty())
                .fold(arg.clone(), |text, key| text.replace(key, "…"))
        })
        .collect()
}

fn hide(mut text: String, secrets: &Secrets) -> String {
    let grant = secrets
        .grant
        .iter()
        .flat_map(|g| {
            [
                Some(&g.access),
                g.refresh.as_ref(),
                g.client.secret.as_ref(),
            ]
        })
        .flatten();
    let inside: Vec<String> = secrets
        .values
        .get("address")
        .and_then(|a| Url::parse(a).ok())
        .map(|a| keys(&a))
        .unwrap_or_default();
    let typed: Vec<String> = typed(&secrets.args).flatten().collect();
    for secret in secrets
        .values
        .values()
        .chain(grant)
        .chain(&inside)
        .chain(&typed)
        .filter(|s| s.len() >= 8)
    {
        if text.contains(secret.as_str()) {
            text = text.replace(secret.as_str(), "[hidden]");
        }
    }
    text
}

fn access(method: &Method, plain: &Values, secrets: &Secrets) -> Result<Access> {
    let mut values = plain.clone();
    values.extend(secrets.values.clone());
    let base = method.address(&values)?;
    let headers = match (&secrets.grant, &method.auth) {
        (
            Some(grant),
            Auth::ClientCredentials {
                header: Some(name), ..
            },
        ) => one(name, &grant.access)?,
        (Some(grant), _) => bearer(&grant.access)?,
        (None, _) => method.headers(&values)?,
    };
    Ok(Access {
        base,
        headers,
        values: secrets.values.clone(),
        token: secrets.grant.as_ref().map(|g| g.access.clone()),
    })
}

async fn prove(client: &mcp::Client, method: &Method) -> Result<Vec<Tool>> {
    let tools = client.tools().await?;
    if let Some(wanted) = method.probe.as_ref().and_then(|p| p.tool.as_ref()) {
        let Some(tool) = tools.iter().find(|t| &t.name == wanted) else {
            // The vendor itself issued the token, so a renamed tool must not block it.
            if matches!(method.auth, Auth::Oauth { .. }) {
                return Ok(tools);
            }
            return refuse(format!(
                "The server no longer offers {wanted}, so the credential could not be checked."
            ));
        };
        let reply = client.call(tool, &json!({})).await?;
        if reply.is_error {
            return Err(Error::Unauthorized(String::new()));
        }
    }
    Ok(tools)
}

fn not_accepted(name: &str, error: Error) -> Error {
    match error {
        Error::Unauthorized(_) | Error::SignIn(_) => Error::SignIn(name.into()),
        other => other,
    }
}

/// The usual sign-in in the browser, where Mercury registers itself.
fn browser() -> Auth {
    Auth::Oauth {
        own_client: false,
        endpoints: None,
        scopes: Vec::new(),
        extra: BTreeMap::new(),
        redirect: None,
    }
}

/// The same, with a client the server's team issued.
fn own_client() -> Auth {
    let mut auth = browser();
    if let Auth::Oauth { own_client, .. } = &mut auth {
        *own_client = true;
    }
    auth
}

/// A header a key may travel in. The ones the protocol sets itself are not for a key.
fn key_header(name: &str) -> Result<String> {
    const OURS: [&str; 6] = ["host", "content-length", "content-type", "accept", "connection", "transfer-encoding"];
    match reqwest::header::HeaderName::try_from(name) {
        Ok(found) if !OURS.contains(&found.as_str()) && !found.as_str().starts_with("mcp-") => Ok(name.to_string()),
        _ => invalid(format!("{name} can’t carry a key. Enter a header such as X-API-Key.")),
    }
}

/// Entry for a server the person added.
pub(crate) fn custom(url: &str, auth: Auth, sealed: bool) -> Method {
    let secret = |id: &str, label: &str| Field {
        id: id.into(),
        label: label.into(),
        kind: FieldKind::Secret,
        optional: false,
        hint: None,
        options: Vec::new(),
    };
    let mut fields = Vec::new();
    if matches!(auth, Auth::Key { .. }) {
        fields.push(secret("token", "Token"));
    }
    if matches!(auth, Auth::Oauth { own_client: true, .. }) {
        fields.push(secret("client_id", "Client ID"));
    }
    if sealed {
        fields.push(secret("address", "Address"));
    }
    Method {
        id: "custom".into(),
        label: "Custom server".into(),
        kind: Kind::Mcp,
        url: if sealed {
            "{address}".into()
        } else {
            url.replace(['{', '}'], "")
        },
        hosts: Vec::new(),
        auth,
        fields,
        probe: None,
        writes: Vec::new(),
        reads: None,
        get: None,
        docs: String::new(),
        note: None,
    }
}

fn named(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        invalid("Enter a name of up to 60 characters.")
    } else {
        Ok(name.into())
    }
}

/// Gives every tool a name models accept, and keeps the list for the next call.
fn remember(live: &Live, connection: &Connection, tools: Vec<Tool>) -> Listing {
    let mut found: Listing = Vec::new();
    for tool in tools {
        let clean: String = tool
            .name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let mut name = format!("{}__{clean}", connection.handle);
        if name.len() > 64 || found.iter().any(|(n, _)| *n == name) {
            let hash = ring::digest::digest(&ring::digest::SHA256, tool.name.as_bytes());
            let tail: String = hash.as_ref()[..4]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            name = format!("{}_{tail}", &name[..name.len().min(55)]);
        }
        if !found.iter().any(|(n, _)| *n == name) {
            found.push((name, tool));
        }
    }
    *live.tools.lock().expect("tools") = Some((Instant::now(), found.clone()));
    found
}

/// The fixed port of a redirect address. Zero means any free one.
fn port(redirect: &str) -> Option<u16> {
    parse(redirect).ok()?.port().filter(|p| *p != 0)
}

fn uid() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// Name of the credential in `guard::secrets`.
fn account(id: &str) -> String {
    format!("app-connection:{id}")
}

fn save(folder: &Path, file: &Path, text: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    let draft = file.with_extension("new");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
        options.mode(0o600);
    }
    let mut out = options.open(&draft)?;
    out.write_all(text)?;
    out.sync_all()?;
    fs::rename(draft, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn forgetting_a_connection_keeps_the_lock_that_renews_its_token() {
        let dir = tempfile::tempdir().unwrap();
        let apps = Apps::open(Settings::new(dir.path(), || false)).unwrap();
        let before = apps.live("a");
        apps.forget("a").await;
        assert!(Arc::ptr_eq(&before, &apps.live("a")), "two renewals could spend one token");
    }

    #[test]
    fn keys_given_without_a_name_are_not_shown() {
        let secret = [
            "sk-proj-4f9a8b7c6d5e4f3a2b1c",
            "ghp_abcdefghij0123456789abcdefghij",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2ln",
            "a1b2c3d4e5f6g7h8i9j0k1l2",
        ];
        for key in secret {
            assert_eq!(readable(&[key.to_string()]), ["…"], "{key}");
        }
        let plain = ["@modelcontextprotocol/server-filesystem", "/Users/ada/Documents/2026 notes", "mcp-server-sqlite", "--read-only"];
        for word in plain {
            assert_eq!(readable(&[word.to_string()]), [word]);
        }
    }

    #[test]
    fn tool_names_fit_every_model() {
        let connection = Connection {
            id: "1".into(),
            owner: "o".into(),
            name: "A".into(),
            handle: "a".into(),
            place: Place::Command {
                program: "x".into(),
                args: vec![],
                sealed: false,
            },
            account: None,
            status: Status::Connected,
            scopes: vec![],
            connected: 0,
            checked: None,
            error: None,
            generation: 0,
        };
        let tool = |name: &str| {
            serde_json::from_value::<Tool>(
                json!({ "name": name, "description": "", "input_schema": {}, "risk": "read" }),
            )
            .unwrap()
        };
        let long = "x".repeat(90);
        let names: Vec<String> = remember(
            &Live::default(),
            &connection,
            vec![
                tool("a.b"),
                tool("a/b"),
                tool(&long),
                tool(&format!("{long}y")),
            ],
        )
        .into_iter()
        .map(|(n, _)| n)
        .collect();
        assert_eq!(names.len(), 4);
        assert_eq!(names[0], "a__a_b");
        assert!(names.iter().all(|n| {
            n.len() <= 64
                && n.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        }));
    }
}
