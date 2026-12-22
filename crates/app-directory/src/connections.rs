//! A person's connected apps: signing in, proving a credential, calling, and disconnecting.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent_engine::{Risk, ToolReply, ToolSpec};
use futures::future::BoxFuture;
use reqwest::Method as Verb;
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use url::Url;

use crate::directory::{
    Auth, Catalog, Field, FieldKind, Kind, Method, Probe, Values, bearer, matches, one, parse,
};
use crate::error::{Error, Result, invalid, refuse};
use crate::http::{Body, Http, Limits, Reply, WORK, answer, is_loopback};
use crate::mcp::{self, Resource, Tool};
use crate::oauth::{self, Grant, Listener, OWN_CLIENT_REDIRECT, Request, Target, now};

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
    },
    /// A program on this computer. Never passed through a shell.
    Command {
        program: String,
        args: Vec<String>,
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
    #[serde(default)]
    grant: Option<Grant>,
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
    client: Mutex<Option<Arc<mcp::Client>>>,
    tools: Mutex<Option<(Instant, Listing)>>,
}

struct Flow {
    owner: String,
    name: String,
    redirect: String,
    work: JoinHandle<Result<Connection>>,
}

pub struct Settings {
    /// The folder `guard::secrets` keeps its key in.
    pub root: PathBuf,
    pub catalog: Catalog,
    /// How Mercury introduces itself to vendors.
    pub name: String,
    /// Read before every request, so the setting takes effect at once.
    pub on_device_only: Box<dyn Fn() -> bool + Send + Sync>,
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
            on_device_only: Box::new(on_device_only),
            limits: WORK,
        }
    }
}

pub struct Apps {
    settings: Settings,
    http: Arc<Http>,
    files: Mutex<()>,
    live: Mutex<HashMap<String, Arc<Live>>>,
    flows: Mutex<HashMap<String, Flow>>,
}

impl Apps {
    pub fn open(settings: Settings) -> Result<Arc<Self>> {
        let http = Arc::new(Http::new(&settings.name, settings.limits)?);
        Ok(Arc::new(Self {
            settings,
            http,
            files: Mutex::default(),
            live: Mutex::default(),
            flows: Mutex::default(),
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
        let name = named(name)?;
        let url = parse(address.trim())?;
        let mut values = Values::new();
        let auth = match token.map(str::trim).filter(|t| !t.is_empty()) {
            Some(token) => {
                values.insert("token".into(), token.into());
                Auth::Key {
                    headers: BTreeMap::from([(
                        "Authorization".to_string(),
                        "Bearer {token}".to_string(),
                    )]),
                }
            }
            None => Auth::None,
        };
        let draft = |auth: Auth, values: Values| Draft {
            id: None,
            owner: owner.into(),
            name: name.clone(),
            method: custom(url.as_str(), auth.clone()),
            place: Place::Server {
                url: url.to_string(),
                auth,
            },
            values,
        };
        let open = matches!(auth, Auth::None);
        match self.start(draft(auth, values)).await {
            Err(Error::SignIn(_)) if open => {
                let auth = Auth::Oauth {
                    own_client: false,
                    endpoints: None,
                    scopes: Vec::new(),
                    extra: BTreeMap::new(),
                    redirect: None,
                };
                self.start(draft(auth, Values::new())).await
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
        let tools = client.tools().await?;
        let place = Place::Command {
            program: program.into(),
            args: args.into(),
        };
        let draft = Draft {
            id: None,
            owner: owner.into(),
            name,
            method: custom("", Auth::None),
            place,
            values: env.clone(),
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
        self.start(Draft {
            id: Some(id.into()),
            owner,
            name,
            place,
            method,
            values,
        })
        .await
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
                .map_err(|e| not_accepted(&draft.name, e))?;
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
        let fixed = own_client.then(|| redirect.unwrap_or_else(|| OWN_CLIENT_REDIRECT.into()));
        self.make_room(&draft, fixed.as_deref()).await;
        let listener = Listener::open(fixed.as_deref()).await?;
        let (client, redirect) = if own_client {
            let id = draft.values.get("client_id").cloned().unwrap_or_default();
            (
                target
                    .server
                    .own_client(&id, draft.values.get("client_secret").map(String::as_str)),
                listener.redirect.clone(),
            )
        } else {
            oauth::register(&self.http, &target, &listener.redirect).await?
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
        let url = oauth::authorize_url(&request).await?.into();
        let id = uid();
        let flow = (draft.owner.clone(), draft.name.clone(), redirect.clone());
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
            let Ok(code) =
                tokio::time::timeout(PATIENCE, listener.code(&state, &target.server)).await
            else {
                return refuse(format!(
                    "The {} sign-in was not finished in time. Connect again.",
                    draft.name
                ));
            };
            let code = code?;
            drop(listener);
            apps.allow(&draft.name, &base)?;
            let grant = oauth::exchange(&apps.http, &request, &code, &verifier)
                .await
                .map_err(|e| not_accepted(&draft.name, e))?;
            let done = apps.settle(draft, Some(grant.clone())).await;
            if done.is_err() {
                // Nobody would hold this access any more.
                let _ = oauth::revoke(&apps.http, &grant, target.server.local).await;
            }
            done
        });
        self.flows.lock().expect("flows").insert(
            id.clone(),
            Flow {
                owner: flow.0,
                name: flow.1,
                redirect: flow.2,
                work,
            },
        );
        Ok(SignIn { id, url })
    }

    /// A person who closed the page and starts over must not find the port taken.
    async fn make_room(&self, draft: &Draft, redirect: Option<&str>) {
        let old: Vec<Flow> = {
            let mut flows = self.flows.lock().expect("flows");
            let ids: Vec<String> = flows
                .iter()
                .filter(|(_, f)| {
                    (f.owner == draft.owner && f.name == draft.name)
                        || redirect == Some(f.redirect.as_str())
                })
                .map(|(id, _)| id.clone())
                .collect();
            ids.iter().filter_map(|id| flows.remove(id)).collect()
        };
        for flow in old {
            flow.work.abort();
            let _ = flow.work.await;
        }
    }

    /// Waits until the person is done in the browser. The connection is stored even if nobody waits.
    pub async fn finish(&self, owner: &str, sign_in: &str) -> Result<Connection> {
        let flow = {
            let mut flows = self.flows.lock().expect("flows");
            flows
                .get(sign_in)
                .filter(|f| f.owner == owner)
                .ok_or(Error::Missing)?;
            flows.remove(sign_in).ok_or(Error::Missing)?
        };
        flow.work
            .await
            .unwrap_or_else(|_| refuse("This sign-in was cancelled."))
    }

    pub async fn cancel(&self, owner: &str, sign_in: &str) -> Result<()> {
        let flow = {
            let mut flows = self.flows.lock().expect("flows");
            flows
                .get(sign_in)
                .filter(|f| f.owner == owner)
                .ok_or(Error::Missing)?;
            flows.remove(sign_in).ok_or(Error::Missing)?
        };
        flow.work.abort();
        let _ = flow.work.await;
        Ok(())
    }

    /// Proves the credential with a real read, then stores the connection.
    async fn settle(&self, draft: Draft, grant: Option<Grant>) -> Result<Connection> {
        let secrets = Secrets {
            values: draft.values.clone(),
            grant: grant.clone(),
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
                let tools = prove(&client, draft.method.probe.as_ref())
                    .await
                    .map_err(|e| not_accepted(&draft.name, e))?;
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
                    grant,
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
            let probe = method.probe.clone();
            let tools = self
                .with_client(record, |client| {
                    let probe = probe.clone();
                    Box::pin(async move { prove(&client, probe.as_ref()).await })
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
            return Err(answer(host, &reply));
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
            return refuse(format!(
                "{} answered with a file, which can’t be read as text.",
                record.connection.name
            ));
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
        let given = input["method"].as_str().unwrap_or("GET");
        let granted = match tool.strip_prefix(&connection.handle) {
            Some("_read") => Risk::Read,
            Some("_write") => Risk::Write,
            Some("_change") => Risk::High,
            _ => return invalid(format!("{} has no tool named {tool}.", connection.name)),
        };
        // The approval was given for this class of call, so nothing stronger may pass.
        if risk(method, given, path) > granted {
            return refuse(format!(
                "{given} {path} changes something in {}. Use {}_change for it.",
                connection.name, connection.handle
            ));
        }
        let query = input["query"]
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
        self.record(owner, id)?;
        let live = self.live(id);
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
            fs::remove_file(self.file(id)).map_err(|e| Error::Storage(e.to_string()))?;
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
        if let Place::Command { program, args } = &record.connection.place {
            let live = self.live(&record.connection.id);
            let known = live.client.lock().expect("client").clone();
            let client = match known {
                Some(client) => client,
                None => {
                    let env = self.secrets(record).await?.values;
                    let command = mcp::Command {
                        program: program.clone(),
                        args: args.clone(),
                        env,
                    };
                    live.client
                        .lock()
                        .expect("client")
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
            return work(client).await;
        }
        let mut stale = None;
        loop {
            let access = match self.access(record, stale.as_deref()).await {
                Err(Error::SignIn(_)) => return self.lost(record, ""),
                other => other?,
            };
            let live = self.live(&record.connection.id);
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
                    stale = access.token;
                }
                other => return other,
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
    async fn access(&self, record: &Record, stale: Option<&str>) -> Result<Access> {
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
                other => other,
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
        if !is_loopback(url) && (self.settings.on_device_only)() {
            Err(Error::OnDeviceOnly(name.into()))
        } else {
            Ok(())
        }
    }

    fn method(&self, connection: &Connection) -> Result<Method> {
        match &connection.place {
            Place::App { app, method } => self.settings.catalog.method(app, method).cloned(),
            Place::Server { url, auth } => Ok(custom(url, auth.clone())),
            Place::Command { .. } => Ok(custom("", Auth::None)),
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

    async fn forget(&self, id: &str) {
        let live = self.live.lock().expect("live").remove(id);
        let client = live.and_then(|l| l.client.lock().expect("client").take());
        if let Some(client) = client {
            client.close().await;
        }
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
        let Some(sealed) = record.secret.clone() else {
            return Ok(Secrets::default());
        };
        let root = self.settings.root.clone();
        let text =
            tokio::task::spawn_blocking(move || guard::secrets::open_secret(&root, &sealed)).await;
        let text = text
            .map_err(|e| Error::Storage(e.to_string()))?
            .map_err(Error::Storage)?;
        serde_json::from_str(&text).map_err(|_| {
            Error::Storage("its credential could not be read. Connect it again.".into())
        })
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

impl Access {
    /// Some services repeat a credential in their answer.
    fn hide(&self, text: String) -> String {
        let secrets = Secrets {
            values: self.values.clone(),
            grant: self.token.clone().map(|access| Grant {
                access,
                ..Grant::default()
            }),
        };
        hide(text, &secrets)
    }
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
    for secret in secrets
        .values
        .values()
        .chain(grant)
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

async fn prove(client: &mcp::Client, probe: Option<&Probe>) -> Result<Vec<Tool>> {
    let tools = client.tools().await?;
    if let Some(wanted) = probe.and_then(|p| p.tool.as_ref()) {
        let Some(tool) = tools.iter().find(|t| &t.name == wanted) else {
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

/// Entry for a server the person added.
fn custom(url: &str, auth: Auth) -> Method {
    let fields = match &auth {
        Auth::Key { .. } => vec![Field {
            id: "token".into(),
            label: "Token".into(),
            kind: FieldKind::Secret,
            optional: false,
            hint: None,
            options: Vec::new(),
        }],
        _ => Vec::new(),
    };
    Method {
        id: "custom".into(),
        label: "Custom server".into(),
        kind: Kind::Mcp,
        url: url.replace(['{', '}'], ""),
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

fn verb_of(verb: &str) -> Result<Verb> {
    match verb {
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" => {
            Ok(Verb::from_bytes(verb.as_bytes()).expect("known method"))
        }
        _ => invalid("Use GET, HEAD, POST, PUT, PATCH or DELETE."),
    }
}

fn risk(method: &Method, verb: &str, path: &str) -> Risk {
    let path = match path.strip_prefix("https://") {
        Some(rest) => rest.find('/').map_or("/", |at| &rest[at..]),
        None => path,
    };
    let listed = |patterns: &[String]| patterns.iter().any(|p| matches(p, verb, path));
    match verb {
        "GET" | "HEAD" => match &method.reads {
            Some(reads) if !listed(reads) => Risk::High,
            _ => Risk::Read,
        },
        _ if listed(&method.writes) => Risk::Write,
        _ => Risk::High,
    }
}

/// Query names that some frameworks accept as the real method or as extra headers.
const OVERRIDES: [&str; 7] = [
    "_method",
    "$method",
    "http_method",
    "_httpmethod",
    "x-http-method-override",
    "x-http-method",
    "$httpheaders",
];

/// Builds the address of one request and proves it stays on the app's own hosts.
fn locate(base: &Url, hosts: &[String], path: &str, query: &Values) -> Result<Url> {
    let (root, path) = match path.strip_prefix("https://") {
        Some(rest) => {
            let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            if !hosts.iter().any(|h| h == host) {
                return refuse(format!(
                    "This connection may only reach {}.",
                    hosts.join(", ")
                ));
            }
            (parse(&format!("https://{host}"))?, path)
        }
        None => (base.clone(), path),
    };
    if !(path.is_empty() || path.starts_with('/')) || path.starts_with("//") {
        return refuse("Start the path with one slash, such as /v1/items.");
    }
    if path.contains(['?', '#', '\\']) || path.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return refuse(
            "Write the path without spaces, backslashes, ? or #. Send search values as the query.",
        );
    }
    // Servers may decode more than once, so every layer has to be clean.
    let mut layer = path.to_string();
    loop {
        if layer
            .split(['/', '\\'])
            .any(|s| s == "." || s == ".." || s.starts_with("..;"))
            || layer.chars().any(char::is_control)
        {
            return refuse("The path may not contain . or .. steps.");
        }
        let next = decoded(&layer);
        if next == layer {
            break;
        }
        layer = next;
    }
    if query
        .keys()
        .any(|k| OVERRIDES.contains(&k.to_ascii_lowercase().as_str()))
    {
        return refuse("The query may not change the request method or headers.");
    }
    let prefix = root.path().trim_end_matches('/').to_string();
    let mut url = root.clone();
    url.set_path(&format!("{prefix}{path}"));
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    if url.origin() != root.origin() || !url.path().starts_with(&prefix) {
        return refuse(format!(
            "This connection may only reach {}.",
            hosts.join(", ")
        ));
    }
    Ok(url)
}

fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let hex = |at: usize| bytes.get(at).and_then(|b| (*b as char).to_digit(16));
    let (mut out, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        match (bytes[at], hex(at + 1), hex(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, ..) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn request_tools(connection: &Connection, method: &Method, base: &Url) -> Vec<ToolSpec> {
    let name = &connection.name;
    let reference = format!(
        "The host is {}. The API reference is at {}.",
        method.allowed_hosts(base).join(" or "),
        method.docs
    );
    let path = json!({ "type": "string", "description": "Path that starts with a slash, without the query. A full https address on an allowed host also works." });
    let query = json!({ "type": "object", "additionalProperties": { "type": "string" }, "description": "Query values." });
    let spec = |kind: &str, risk: Risk, description: String, verbs: Vec<&str>| {
        let mut properties = json!({ "path": path });
        let mut required = vec!["path"];
        if risk != Risk::Read {
            properties["method"] = json!({ "type": "string", "enum": verbs });
            properties["body"] = json!({ "description": "JSON body." });
            required.push("method");
        }
        properties["query"] = query.clone();
        ToolSpec {
            name: format!("{}_{kind}", connection.handle),
            description,
            input_schema: json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false }),
            risk,
        }
    };
    let mut specs = Vec::new();
    if !matches!(method.auth, Auth::Form { .. }) {
        let only = method
            .reads
            .as_ref()
            .map(|r| format!(" Only these are available: {}.", r.join(", ")))
            .unwrap_or_default();
        specs.push(spec(
            "read",
            Risk::Read,
            format!("Read from {name}.{only} {reference}"),
            Vec::new(),
        ));
    }
    if !method.writes.is_empty() {
        specs.push(spec(
            "write",
            Risk::Write,
            format!(
                "Send a low-risk request to {name}. Only these are available: {}. {reference}",
                method.writes.join(", ")
            ),
            vec!["POST", "PUT", "PATCH"],
        ));
    }
    let verbs = match method.reads {
        Some(_) => vec!["GET", "POST"],
        None => vec!["POST", "PUT", "PATCH", "DELETE"],
    };
    specs.push(spec(
        "change",
        Risk::High,
        format!("Send, change or delete something in {name}. {reference}"),
        verbs,
    ));
    specs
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

    fn at(path: &str) -> Result<String> {
        let base = Url::parse("https://api.example.com/v1").unwrap();
        locate(
            &base,
            &["api.example.com".into(), "files.example.com".into()],
            path,
            &Values::new(),
        )
        .map(String::from)
    }

    #[test]
    fn a_path_cannot_leave_the_apps_hosts() {
        assert_eq!(
            at("/items/1").unwrap(),
            "https://api.example.com/v1/items/1"
        );
        assert_eq!(
            at("/projects/group%2Fname").unwrap(),
            "https://api.example.com/v1/projects/group%2Fname"
        );
        assert_eq!(
            at("https://files.example.com/a").unwrap(),
            "https://files.example.com/a"
        );
        for bad in [
            "//evil.com/x",
            "/\\evil.com",
            "https://evil.com/",
            "https://api.example.com@evil.com/",
            "https://api.example.com.evil.com/",
            "https://api.example.com:8443/",
            "http://api.example.com/",
            "/../admin",
            "/a/%2e%2e/admin",
            "/a/..%2fadmin",
            "/a/%252e%252e/admin",
            "/a/..;/admin",
            "/a?x=1",
            "/a#x",
            "@evil.com",
            ".evil.com",
            "/a\r\nHost: evil.com",
            "/a%0d%0aHost:evil.com",
            "/a%00",
        ] {
            assert!(at(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_query_cannot_change_the_method() {
        let base = Url::parse("https://api.example.com").unwrap();
        let ask = |k: &str| {
            locate(
                &base,
                &["api.example.com".into()],
                "/x",
                &Values::from([(k.to_string(), "DELETE".to_string())]),
            )
        };
        assert!(ask("_method").is_err());
        assert!(ask("X-HTTP-Method-Override").is_err());
        assert_eq!(
            ask("q&r").unwrap().as_str(),
            "https://api.example.com/x?q%26r=DELETE"
        );
    }

    #[test]
    fn only_reading_is_low_risk() {
        let mut method = custom("https://api.example.com", Auth::None);
        assert_eq!(risk(&method, "GET", "/a"), Risk::Read);
        assert_eq!(risk(&method, "HEAD", "/a"), Risk::Read);
        assert_eq!(risk(&method, "get", "/a"), Risk::High);
        assert_eq!(risk(&method, "POST", "/drafts"), Risk::High);
        method.writes = vec!["POST /drafts".into()];
        assert_eq!(risk(&method, "POST", "/drafts"), Risk::Write);
        assert_eq!(
            risk(&method, "POST", "https://api.example.com/drafts"),
            Risk::Write
        );
        assert_eq!(risk(&method, "DELETE", "/drafts"), Risk::High);
        // GET sends messages in some APIs.
        method.reads = Some(vec!["GET /getMe".into()]);
        assert_eq!(risk(&method, "GET", "/getMe"), Risk::Read);
        assert_eq!(risk(&method, "GET", "/sendMessage"), Risk::High);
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
            },
            account: None,
            status: Status::Connected,
            scopes: vec![],
            connected: 0,
            checked: None,
            error: None,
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
