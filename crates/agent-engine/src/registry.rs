//! The person's model providers: what is set up, whether it works and which one a label means.
//! Keys live only in `guard::secrets`. On-device only is enforced here, before a request exists.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use async_trait::async_trait;
use futures::future::join_all;
use guard::policy::Policy;
use guard::secrets::OpenError;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::anthropic::Anthropic;
use crate::cli::{Cli, Program, find, search_path};
use crate::compat::{Compat, Flavor};
use crate::gemini::Gemini;
use crate::health::{Health, Records};
use crate::http::is_loopback;
use crate::meter::{self, Meter};
use crate::ollama::Ollama;
use crate::openai::OpenAi;
use crate::types::*;
use crate::wire::unique;

const FILE: &str = ".rain/providers.json";
const BETWEEN: &str = " · ";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Ollama,
    LmStudio,
    Anthropic,
    #[serde(rename = "openai")]
    OpenAi,
    Gemini,
    #[serde(rename = "openrouter")]
    OpenRouter,
    Xai,
    Groq,
    #[serde(rename = "deepseek")]
    DeepSeek,
    Mistral,
    /// Any address that speaks Chat Completions.
    Custom,
    ClaudeCode,
    Codex,
    GeminiCli,
    #[serde(rename = "opencode")]
    OpenCode,
}

impl Kind {
    pub const ALL: [Self; 15] = [
        Self::Ollama, Self::LmStudio, Self::Anthropic, Self::OpenAi, Self::Gemini, Self::OpenRouter, Self::Xai,
        Self::Groq, Self::DeepSeek, Self::Mistral, Self::Custom, Self::ClaudeCode, Self::Codex, Self::GeminiCli,
        Self::OpenCode,
    ];

    /// The name people see and its usual address.
    pub fn defaults(self) -> (&'static str, &'static str) {
        match self {
            Self::Ollama => ("Ollama", "http://127.0.0.1:11434"),
            Self::LmStudio => ("LM Studio", "http://127.0.0.1:1234/v1"),
            Self::Anthropic => ("Anthropic", "https://api.anthropic.com"),
            Self::OpenAi => ("OpenAI", "https://api.openai.com/v1"),
            Self::Gemini => ("Google Gemini", "https://generativelanguage.googleapis.com/v1beta"),
            Self::OpenRouter => ("OpenRouter", "https://openrouter.ai/api/v1"),
            Self::Xai => ("xAI", "https://api.x.ai/v1"),
            Self::Groq => ("Groq", "https://api.groq.com/openai/v1"),
            Self::DeepSeek => ("DeepSeek", "https://api.deepseek.com"),
            Self::Mistral => ("Mistral", "https://api.mistral.ai/v1"),
            Self::Custom => ("Custom", ""),
            Self::ClaudeCode => ("Claude Code", ""),
            Self::Codex => ("Codex", ""),
            Self::GeminiCli => ("Gemini CLI", ""),
            Self::OpenCode => ("OpenCode", ""),
        }
    }

    pub fn program(self) -> Option<Program> {
        match self {
            Self::ClaudeCode => Some(Program::ClaudeCode),
            Self::Codex => Some(Program::Codex),
            Self::GeminiCli => Some(Program::GeminiCli),
            Self::OpenCode => Some(Program::OpenCode),
            _ => None,
        }
    }

    /// The kinds a person gives a key to, each called at its maker's own address.
    pub const KEYED: [Self; 8] = [
        Self::Anthropic, Self::OpenAi, Self::OpenRouter, Self::Gemini, Self::DeepSeek, Self::Xai, Self::Mistral,
        Self::Groq,
    ];

    /// Whose key this is, when its first characters say so. A plain `sk-` is used by several.
    pub fn of_key(key: &str) -> Option<Self> {
        [
            ("sk-ant-", Self::Anthropic),
            ("sk-or-", Self::OpenRouter),
            ("sk-proj-", Self::OpenAi),
            ("sk-svcacct-", Self::OpenAi),
            ("AIza", Self::Gemini),
            ("xai-", Self::Xai),
            ("gsk_", Self::Groq),
        ]
        .into_iter()
        .find(|(start, _)| key.trim_start().starts_with(start))
        .map(|(_, kind)| kind)
    }

    pub fn needs_key(self) -> bool {
        self.program().is_none() && !matches!(self, Self::Ollama | Self::LmStudio | Self::Custom)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Saved {
    id: String,
    kind: Kind,
    name: String,
    endpoint: String,
    enabled: bool,
    order: u32,
    /// A `guard::secrets` reference, never the key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    /// The last four characters of the key, so the person can tell which one is saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tail: Option<String>,
}

/// One provider as the settings page sees it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderView {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub endpoint: String,
    pub enabled: bool,
    pub order: u32,
    pub has_key: bool,
    pub needs_key: bool,
    pub on_device: bool,
    /// False for an address that came with the vault and was not entered on this computer.
    pub approved: bool,
    pub tail: Option<String>,
    #[serde(flatten)]
    pub health: Health,
}

/// A new provider, or changes to the one with this `id`. It holds a key as typed, so it cannot be
/// printed.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderInput {
    pub id: Option<String>,
    pub kind: Option<Kind>,
    pub name: Option<String>,
    pub endpoint: Option<String>,
    pub enabled: Option<bool>,
    /// An empty string removes the saved key.
    pub key: Option<String>,
    /// The address the person says they trust, for one that only the file held.
    pub confirm: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Connected,
    WrongKey,
    NoKey,
    NotRunning,
    Limited,
    SignedOut,
    NotInstalled,
    /// On-device only is on, so nothing was sent to find out.
    OnDeviceOnly,
    Off,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgramState {
    Ready,
    SignedOut,
    NotInstalled,
    NeedsUpdate,
    /// On-device only is on or the organisation does not allow it. It was not started.
    Off,
    Failed,
}

/// One of the subscription programs, as found on this computer.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgramRow {
    pub kind: Kind,
    pub name: String,
    /// The id of the saved provider when Mercury uses this program.
    pub added: Option<String>,
    pub path: Option<String>,
    pub version: Option<String>,
    pub state: ProgramState,
    /// Why it cannot be used, in one sentence. Empty when it can.
    pub detail: String,
    /// What to type in Terminal to sign in.
    pub sign_in: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Status {
    pub id: String,
    pub name: String,
    pub state: State,
    /// One sentence for the person.
    pub detail: String,
    pub models: Vec<ModelInfo>,
}

/// Read before every request, so a change in Settings applies to the next one.
pub type OnDeviceOnly = Arc<dyn Fn() -> bool + Send + Sync>;

pub struct Registry {
    root: PathBuf,
    on_device_only: OnDeviceOnly,
    places: Vec<PathBuf>,
    saved: RwLock<Vec<Saved>>,
    /// Kept between requests because each remembers what its models accept.
    built: Mutex<HashMap<String, Arc<dyn Provider>>>,
    health: Arc<Records>,
    /// Counts and limits every request. Set once, by a server.
    meter: OnceLock<Arc<dyn Meter>>,
}

/// Checks the rule at the moment of use. A provider handed out earlier cannot get around it.
struct Gated {
    inner: Arc<dyn Provider>,
    on_device_only: OnDeviceOnly,
    /// What the organisation's lists know this provider by, where it is, and where they are looked up.
    kind: Kind,
    endpoint: String,
    root: PathBuf,
    id: String,
    health: Arc<Records>,
}

impl Gated {
    fn refusal(&self) -> EngineError {
        EngineError::OnDeviceOnly { provider: self.inner.name().into() }
    }

    /// Read again at every use: the organisation may have changed its lists.
    fn permit(&self, model: Option<&str>) -> Result<(), EngineError> {
        let policy = Policy::current(Some(&self.root));
        let allowed = permitted(&policy, self.kind, &self.endpoint)
            .and_then(|()| model.map_or(Ok(()), |model| policy.model(model)));
        allowed.map_err(forbidden)
    }

    /// A local server can pass a model on to a cloud. That is another place than the listed one.
    fn cloud_refused(&self) -> bool {
        matches!(self.kind, Kind::Ollama | Kind::LmStudio) && !Policy::current(Some(&self.root)).any_address()
    }

    fn check(&self) -> Result<(), EngineError> {
        self.permit(None)?;
        if (self.on_device_only)() && !self.inner.on_device() { Err(self.refusal()) } else { Ok(()) }
    }
}

#[async_trait]
impl Provider for Gated {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn on_device(&self) -> bool {
        self.inner.on_device()
    }

    async fn model_on_device(&self, model: &str) -> Result<bool, EngineError> {
        self.check()?;
        self.permit(Some(model))?;
        self.inner.model_on_device(model).await
    }

    async fn can_see(&self, model: &str) -> Result<bool, EngineError> {
        self.check()?;
        self.inner.can_see(model).await
    }

    async fn can_use_tools(&self, model: &str) -> Result<bool, EngineError> {
        self.check()?;
        self.inner.can_use_tools(model).await
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        self.check()?;
        let listed = self.inner.models().await;
        if listed.is_err() {
            self.health.saw(&self.id, &listed);
        }
        let mut models = listed?;
        if self.cloud_refused() {
            models.retain(|model| model.on_device);
        }
        Ok(models)
    }

    async fn stream(
        &self,
        request: &ChatRequest,
        sink: &(dyn Fn(Delta) + Send + Sync),
        cancel: &CancellationToken,
    ) -> Result<Turn, EngineError> {
        self.check()?;
        self.permit(Some(&request.model))?;
        let only = (self.on_device_only)();
        if only || self.cloud_refused() {
            let on_device = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(EngineError::Cancelled),
                on_device = self.inner.model_on_device(&request.model) => on_device?,
            };
            if !on_device {
                if only {
                    return Err(self.refusal());
                }
                let policy = Policy::current(Some(&self.root));
                policy.destination(&kind_name(self.kind), false).map_err(forbidden)?;
            }
        }
        let answer = self.inner.stream(request, sink, cancel).await;
        self.health.saw(&self.id, &answer);
        answer
    }
}

/// Whether a provider of this kind may be used at this address.
fn permitted(policy: &Policy, kind: Kind, endpoint: &str) -> Result<(), guard::policy::Refused> {
    let name = kind_name(kind);
    if kind.program().is_some() {
        guard::policy::never_on_a_server("A plan program")?;
    }
    policy.provider(&name)?;
    let usual = match kind {
        Kind::Ollama | Kind::LmStudio => is_loopback(endpoint),
        // Listed by itself, it may be anywhere.
        Kind::Custom => true,
        _ => kind.program().is_some() || guard::secrets::same_origin(endpoint, kind.defaults().1),
    };
    policy.destination(&name, usual)
}

fn forbidden(why: guard::policy::Refused) -> EngineError {
    EngineError::Policy { message: why.message }
}

/// The name a kind is saved under, such as `ollama`, which is also how a policy names it.
fn kind_name(kind: Kind) -> String {
    let name = serde_json::to_value(kind).ok().and_then(|kind| kind.as_str().map(str::to_owned));
    name.unwrap_or_default()
}

fn invalid(message: impl Into<String>) -> String {
    message.into()
}

fn origin(endpoint: &str) -> Option<url::Origin> {
    url::Url::parse(endpoint).ok().map(|url| url.origin())
}

impl Registry {
    /// `root` is the workspace folder. Without a saved list, the two local servers are set up.
    pub fn open(root: &Path, on_device_only: OnDeviceOnly) -> Result<Self, String> {
        Self::open_with(root, on_device_only, search_path())
    }

    /// Like [`Registry::open`], looking for installed programs only in `places`.
    pub fn open_with(root: &Path, on_device_only: OnDeviceOnly, places: Vec<PathBuf>) -> Result<Self, String> {
        let saved = match std::fs::read(root.join(FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| format!("The saved model providers could not be read: {error}"))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => [Kind::Ollama, Kind::LmStudio]
                .into_iter()
                .zip(0..)
                .map(|(kind, order)| {
                    let (name, endpoint) = kind.defaults();
                    let id = name.to_lowercase().replace(' ', "-");
                    Saved { id, kind, name: name.into(), endpoint: endpoint.into(), enabled: true, order, key: None, tail: None }
                })
                .collect(),
            Err(error) => return Err(format!("The saved model providers could not be read: {error}")),
        };
        Ok(Self {
            health: Arc::new(Records::open(root)),
            root: root.into(),
            on_device_only,
            places,
            saved: RwLock::new(saved),
            built: Mutex::default(),
            meter: OnceLock::new(),
        })
    }

    fn snapshot(&self) -> Vec<Saved> {
        let mut saved = self.saved.read().expect("providers").clone();
        saved.sort_by_key(|entry| entry.order);
        saved
    }

    /// Writes the list and only then shows it to anyone else.
    fn store(&self, list: Vec<Saved>, slot: &mut Vec<Saved>) -> Result<(), String> {
        let path = self.root.join(FILE);
        let folder = path.parent().expect("inside the workspace");
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(folder)?;
            let mut file = tempfile::NamedTempFile::new_in(folder)?;
            serde_json::to_writer_pretty(&mut file, &list)?;
            file.as_file().sync_all()?;
            file.persist(&path)?;
            Ok(())
        };
        write().map_err(|error| format!("The model providers could not be saved: {error}"))?;
        *slot = list;
        self.built.lock().expect("built").clear();
        Ok(())
    }

    fn view(&self, entry: &Saved) -> ProviderView {
        ProviderView {
            approved: trusted(&self.root, entry),
            id: entry.id.clone(),
            kind: entry.kind,
            name: entry.name.clone(),
            endpoint: entry.endpoint.clone(),
            enabled: entry.enabled,
            order: entry.order,
            has_key: entry.key.is_some(),
            needs_key: entry.kind.needs_key(),
            on_device: entry.kind.program().is_none() && is_loopback(&entry.endpoint),
            tail: entry.tail.clone(),
            health: self.health.get(&entry.id),
        }
    }

    pub fn list(&self) -> Vec<ProviderView> {
        self.snapshot().iter().map(|entry| self.view(entry)).collect()
    }

    /// Subscription programs found on this computer. Finding one runs nothing.
    pub fn installed(&self) -> Vec<Kind> {
        let present = |kind: &Kind| kind.program().is_some_and(|program| find(program, &self.places).is_some());
        Kind::ALL.into_iter().filter(present).collect()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// One request for the list of models with a key that is not saved yet. Nothing is kept. The
    /// caller has asked the person where On-device only calls for that.
    pub async fn probe(&self, kind: Kind, endpoint: &str, key: Option<String>) -> Result<(), EngineError> {
        // "Custom" names a choice in a list, not anything the person would know in a message.
        let name = if kind == Kind::Custom { "The server" } else { kind.defaults().0 };
        permitted(&Policy::current(Some(&self.root)), kind, endpoint).map_err(forbidden)?;
        guard::net::validate_outbound_url_ssrf(endpoint, true)
            .await
            .map_err(|reason| EngineError::Address { provider: name.into(), reason })?;
        if kind.program().is_some() {
            return Err(EngineError::NotConfigured { label: name.into() });
        }
        adapter(kind, name, endpoint, key)?.models().await.map(drop)
    }

    /// Like [`Registry::probe`] for a saved provider, and marks its row by what came back.
    pub async fn test(&self, id: &str) -> Result<(), EngineError> {
        let gone = || EngineError::NotConfigured { label: id.into() };
        let entry = self.snapshot().into_iter().find(|entry| entry.id == id).ok_or_else(gone)?;
        permitted(&Policy::current(Some(&self.root)), entry.kind, &entry.endpoint).map_err(forbidden)?;
        let provider = adapter(entry.kind, &entry.name, &entry.endpoint, self.opened_key(&entry)?)?;
        let listed = provider.models().await;
        self.health.saw(&entry.id, &listed);
        listed.map(drop)
    }

    /// Whether each subscription program can be used. A program is only started where it may be.
    pub async fn programs(&self) -> Vec<ProgramRow> {
        join_all(Kind::ALL.into_iter().filter_map(|kind| kind.program().map(|program| self.program(kind, program)))).await
    }

    async fn program(&self, kind: Kind, program: Program) -> ProgramRow {
        let known = self.snapshot().into_iter().find(|entry| entry.kind == kind);
        let name = known.as_ref().map_or_else(|| kind.defaults().0.into(), |entry| entry.name.clone());
        let path = find(program, &self.places);
        let mut row = ProgramRow {
            kind,
            name: name.clone(),
            added: known.map(|entry| entry.id),
            path: path.map(|path| path.display().to_string()),
            version: None,
            state: ProgramState::NotInstalled,
            detail: String::new(),
            sign_in: program.sign_in(),
        };
        if let Err(why) = permitted(&Policy::current(Some(&self.root)), kind, "") {
            (row.state, row.detail) = (ProgramState::Off, why.message);
            return row;
        }
        if (self.on_device_only)() {
            row.state = ProgramState::Off;
            row.detail = format!("On-device only is on. {name} sends what it reads to its maker.");
            return row;
        }
        let Some(cli) = Cli::new(&name, program, self.places.clone(), &self.root.join(".rain/runs")) else {
            return row;
        };
        row.version = cli.version().await;
        (row.state, row.detail) = match cli.models().await {
            Ok(_) => (ProgramState::Ready, String::new()),
            Err(EngineError::SignIn { .. }) => (ProgramState::SignedOut, String::new()),
            Err(error) if cli.outdated(&error) => (ProgramState::NeedsUpdate, error.to_string()),
            Err(error) => (ProgramState::Failed, error.to_string()),
        };
        row
    }

    /// Adds or changes a provider. The error is a sentence for the person.
    pub async fn save(&self, input: ProviderInput) -> Result<ProviderView, String> {
        let before = match &input.id {
            Some(id) => {
                let known = self.snapshot().into_iter().find(|entry| entry.id == *id);
                Some(known.ok_or_else(|| invalid("This provider no longer exists."))?)
            }
            None => None,
        };
        let kind = match (&before, input.kind) {
            (Some(entry), _) => entry.kind,
            (None, kind) => kind.ok_or_else(|| invalid("Choose a provider."))?,
        };
        let (default_name, default_endpoint) = kind.defaults();
        let text = |new: &Option<String>, old: Option<&String>, usual: &str| {
            let new = new.as_deref().map(str::trim).filter(|text| !text.is_empty());
            new.map(str::to_owned).or_else(|| old.cloned()).unwrap_or_else(|| usual.into())
        };
        let name = text(&input.name, before.as_ref().map(|entry| &entry.name), default_name);
        if name.chars().count() > 40 || name.contains('·') || name.chars().any(char::is_control) {
            return Err(invalid("Use a name of at most 40 characters without the · sign."));
        }
        if name.eq_ignore_ascii_case("Local tools") {
            return Err(invalid("That name is taken by the built-in tools."));
        }
        // Switching a provider on needs the organisation's yes. Switching one off never does.
        let on = input.enabled.or(before.as_ref().map(|entry| entry.enabled)).unwrap_or(true);
        if on {
            Policy::current(Some(&self.root)).provider(&kind_name(kind)).map_err(|why| why.message)?;
        }

        let endpoint = if kind.program().is_some() {
            if on {
                permitted(&Policy::current(Some(&self.root)), kind, "").map_err(|why| why.message)?;
            }
            String::new()
        } else {
            let endpoint = text(&input.endpoint, before.as_ref().map(|entry| &entry.endpoint), default_endpoint);
            if endpoint.is_empty() {
                return Err(invalid("Enter the address of the server."));
            }
            // Before the name is looked up.
            if on {
                permitted(&Policy::current(Some(&self.root)), kind, &endpoint).map_err(|why| why.message)?;
            }
            guard::net::validate_outbound_url_ssrf(&endpoint, true).await?;
            if endpoint.contains(['?', '#']) {
                return Err(invalid("Enter the address without ? and #. A key belongs in the key field."));
            }
            endpoint.trim_end_matches('/').to_owned()
        };

        // An address the person typed is theirs. One that was only in the file is not, and the form
        // that shows it sends it back, so only saying so approves it.
        if kind.program().is_none() {
            let typed = input.endpoint.as_deref().is_some_and(|typed| !typed.trim().is_empty());
            let confirmed = input.confirm.as_deref().map(|a| a.trim().trim_end_matches('/')) == Some(&endpoint);
            let from_file = self
                .snapshot()
                .iter()
                .any(|entry| guard::secrets::same_origin(&entry.endpoint, &endpoint) && !trusted(&self.root, entry));
            let key = input.key.as_deref().is_some_and(|key| !key.trim().is_empty());
            if from_file && !confirmed && (typed || key) {
                return Err(format!(
                    "The address {endpoint} came with the vault and was not entered on this computer. Confirm it if you trust it."
                ));
            }
            if confirmed || (typed && !from_file) {
                guard::approved::approve_address(&self.root, &endpoint)?;
            }
        }

        let mut slot = self.saved.write().expect("providers");
        let mut list = slot.clone();
        // Looked up again: the address check above gave other changes time to happen.
        let at = input.id.as_ref().and_then(|id| list.iter().position(|entry| entry.id == *id));
        if input.id.is_some() && at.is_none() {
            return Err(invalid("This provider no longer exists."));
        }
        let taken = list
            .iter()
            .enumerate()
            .any(|(index, entry)| Some(index) != at && entry.name.to_lowercase() == name.to_lowercase());
        if taken {
            return Err(format!("{name} is already set up. Choose another name."));
        }
        let mut entry = match at {
            Some(index) => list[index].clone(),
            None => {
                let base = kind_name(kind);
                let free = |id: &String| list.iter().all(|entry| entry.id != *id);
                let id = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}-{n}"))).find(free);
                let order = list.iter().map(|entry| entry.order + 1).max().unwrap_or(0);
                Saved { id: id.expect("endless"), kind, name: String::new(), endpoint: endpoint.clone(), enabled: true, order, key: None, tail: None }
            }
        };
        let old = entry.key.clone();
        // A saved key belongs to the server it was entered for.
        if origin(&entry.endpoint) != origin(&endpoint) {
            entry.key = None;
            entry.tail = None;
        }
        entry.name = name;
        entry.endpoint = endpoint;
        entry.enabled = input.enabled.unwrap_or(entry.enabled);
        match input.key.as_deref().map(str::trim) {
            Some("") => (entry.key, entry.tail) = (None, None),
            Some(key) => {
                // Four characters of a short secret would say too much of it.
                let count = key.chars().count();
                entry.tail = (count >= 12).then(|| key.chars().skip(count - 4).collect());
                entry.key = Some(guard::secrets::seal_bound(&self.root, &account(&entry.id), key, &entry.endpoint)?);
            }
            None => {}
        }
        let new = entry.key.clone();
        if old != new {
            self.health.forget(&entry.id);
        }
        let view = self.view(&entry);
        match at {
            Some(index) => list[index] = entry,
            None => list.push(entry),
        }
        let stored = self.store(list, &mut slot);
        if old != new {
            forget(&view.id, if stored.is_ok() { old } else { new });
        }
        stored.map(|()| view)
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        let mut slot = self.saved.write().expect("providers");
        let mut list = slot.clone();
        let at = list.iter().position(|entry| entry.id == id);
        let gone = list.remove(at.ok_or_else(|| invalid("This provider no longer exists."))?);
        self.store(list, &mut slot)?;
        self.health.forget(&gone.id);
        forget(&gone.id, gone.key);
        Ok(())
    }

    /// Puts the providers in this order. Ones that are not named keep their place after them.
    pub fn reorder(&self, ids: &[String]) -> Result<(), String> {
        let mut slot = self.saved.write().expect("providers");
        let mut list = slot.clone();
        list.sort_by_key(|entry| (ids.iter().position(|id| *id == entry.id).unwrap_or(usize::MAX), entry.order));
        for (entry, order) in list.iter_mut().zip(0..) {
            entry.order = order;
        }
        self.store(list, &mut slot)
    }

    fn build(&self, entry: &Saved) -> Result<Arc<dyn Provider>, EngineError> {
        if let Some(known) = self.built.lock().expect("built").get(&entry.id) {
            return Ok(known.clone());
        }
        // The list sits in the workspace, so whoever can edit it must not choose where prompts go.
        if !trusted(&self.root, entry) {
            let reason = format!(
                "The address {} was not entered on this computer. Enter it again in Settings if you trust it.",
                entry.endpoint
            );
            return Err(EngineError::Address { provider: entry.name.clone(), reason });
        }
        // Not under the list's lock: the Keychain may wait for the person.
        let key = self.opened_key(entry)?;
        let (name, base) = (entry.name.as_str(), entry.endpoint.as_str());
        let inner = match entry.kind.program() {
            Some(program) => {
                let cli = Cli::new(name, program, self.places.clone(), &self.root.join(".rain/runs"));
                let cli = cli.ok_or_else(|| EngineError::NotConfigured { label: name.into() })?;
                let (health, id) = (self.health.clone(), entry.id.clone());
                Arc::new(cli.reporting(Arc::new(move |window| health.window(&id, window))))
            }
            None => adapter(entry.kind, name, base, key)?,
        };
        let gated: Arc<dyn Provider> = Arc::new(Gated {
            inner,
            on_device_only: self.on_device_only.clone(),
            kind: entry.kind,
            endpoint: entry.endpoint.clone(),
            root: self.root.clone(),
            id: entry.id.clone(),
            health: self.health.clone(),
        });
        // Kept only if neither the key nor the address changed while it was made.
        let saved = self.saved.read().expect("providers");
        if saved.contains(entry) {
            self.built.lock().expect("built").insert(entry.id.clone(), gated.clone());
        }
        Ok(gated)
    }

    fn opened_key(&self, entry: &Saved) -> Result<Option<String>, EngineError> {
        let Some(sealed) = &entry.key else { return Ok(None) };
        // Nor where a key goes.
        let opened = guard::secrets::open_bound(&self.root, &field(&entry.id), sealed, &entry.endpoint, &[entry.kind.defaults().1]);
        opened.map(Some).map_err(|why| match why {
            OpenError::Unreadable(_) => EngineError::Auth { provider: entry.name.clone() },
            OpenError::OtherAddress(reason) => EngineError::Address { provider: entry.name.clone(), reason },
        })
    }

    /// The provider and model a label such as `Ollama · qwen3:0.6b` stands for. Nothing is sent.
    pub fn provider(&self, label: &str) -> Result<(Arc<dyn Provider>, String), EngineError> {
        let unknown = || EngineError::NotConfigured { label: label.into() };
        let (name, model) = label.split_once(BETWEEN).ok_or_else(unknown)?;
        let entry = self.snapshot().into_iter().find(|entry| entry.enabled && entry.name == name);
        let entry = entry.ok_or_else(unknown)?;
        let policy = Policy::current(Some(&self.root));
        permitted(&policy, entry.kind, &entry.endpoint).and_then(|()| policy.model(model)).map_err(forbidden)?;
        let provider = self.build(&entry)?;
        if (self.on_device_only)() && !provider.on_device() {
            return Err(EngineError::OnDeviceOnly { provider: name.into() });
        }
        if entry.kind.needs_key() && entry.key.is_none() {
            return Err(EngineError::NoKey { provider: name.into() });
        }
        let provider = match self.meter.get() {
            Some(meter) => meter::metered(provider, meter.clone()),
            None => provider,
        };
        Ok((provider, model.into()))
    }

    /// Every provider handed out from now on asks `meter` first. The first meter stays.
    pub fn set_meter(&self, meter: Arc<dyn Meter>) {
        let _ = self.meter.set(meter);
    }

    async fn check(&self, entry: &Saved) -> Status {
        let status = |state, detail: String, models| Status {
            id: entry.id.clone(),
            name: entry.name.clone(),
            state,
            detail,
            models,
        };
        if !entry.enabled {
            return status(State::Off, format!("{} is off.", entry.name), vec![]);
        }
        if entry.kind.needs_key() && entry.key.is_none() {
            return status(State::NoKey, format!("Add a key to use {}.", entry.name), vec![]);
        }
        let policy = Policy::current(Some(&self.root));
        let found = match self.build(entry) {
            Ok(provider) => provider.models().await,
            Err(error) => Err(error),
        };
        let found = found.map(|mut models| {
            models.retain(|model| policy.model(&model.model).is_ok());
            models
        });
        match found {
            Ok(models) if (self.on_device_only)() => {
                let kept: Vec<_> = models.into_iter().filter(|model| model.on_device).collect();
                status(State::Connected, count(kept.len()), kept)
            }
            Ok(models) => status(State::Connected, count(models.len()), models),
            Err(error) => {
                let state = match &error {
                    EngineError::Auth { .. } => State::WrongKey,
                    EngineError::Address { .. } if entry.key.is_some() => State::NoKey,
                    EngineError::Unreachable { .. } => State::NotRunning,
                    EngineError::RateLimited { .. } | EngineError::UsedUp { .. } => State::Limited,
                    EngineError::SignIn { .. } => State::SignedOut,
                    EngineError::NotConfigured { .. } => State::NotInstalled,
                    EngineError::OnDeviceOnly { .. } => State::OnDeviceOnly,
                    _ => State::Failed,
                };
                status(state, error.to_string(), vec![])
            }
        }
    }

    /// Asks one provider for its models, which also proves the key. No prompt is sent.
    pub async fn status(&self, id: &str) -> Option<Status> {
        let entry = self.snapshot().into_iter().find(|entry| entry.id == id)?;
        Some(self.check(&entry).await)
    }

    /// Every provider's status, in the person's order.
    pub async fn statuses(&self) -> Vec<Status> {
        let saved = self.snapshot();
        join_all(saved.iter().map(|entry| self.check(entry))).await
    }

    /// Every model that can be chosen now, in the person's order.
    pub async fn models(&self) -> Vec<ModelInfo> {
        self.statuses().await.into_iter().flat_map(|status| status.models).collect()
    }
}

/// What speaks to an address. Programs are made where their reports can be kept.
fn adapter(kind: Kind, name: &str, base: &str, key: Option<String>) -> Result<Arc<dyn Provider>, EngineError> {
    Ok(match kind {
        Kind::Ollama => Arc::new(Ollama::new(name, base, key)?),
        Kind::Anthropic => Arc::new(Anthropic::new(name, base, key)?),
        Kind::OpenAi => Arc::new(OpenAi::new(name, base, key)?),
        Kind::Gemini => Arc::new(Gemini::new(name, base, key)?),
        Kind::LmStudio => Arc::new(Compat::new(name, base, key, Flavor::LmStudio)?),
        Kind::OpenRouter => Arc::new(Compat::new(name, base, key, Flavor::OpenRouter)?),
        Kind::Xai | Kind::Groq | Kind::DeepSeek | Kind::Mistral | Kind::Custom => {
            Arc::new(Compat::new(name, base, key, Flavor::Plain)?)
        }
        Kind::ClaudeCode | Kind::Codex | Kind::GeminiCli | Kind::OpenCode => {
            return Err(EngineError::NotConfigured { label: name.into() });
        }
    })
}

/// Programs, this computer, a vendor's own address and addresses entered here.
fn trusted(root: &Path, entry: &Saved) -> bool {
    entry.kind.program().is_some()
        || is_loopback(&entry.endpoint)
        || guard::secrets::same_origin(&entry.endpoint, entry.kind.defaults().1)
        || guard::approved::is_approved(root, &entry.endpoint)
}

/// The keychain is shared by every workspace on this computer, so each key gets a place of its own.
fn field(id: &str) -> String {
    format!("model_provider_{id}")
}

fn account(id: &str) -> String {
    format!("{}_{}", field(id), unique())
}

fn forget(id: &str, key: Option<String>) {
    if let Some(key) = key {
        guard::secrets::delete_sealed(&field(id), &key);
    }
}

fn count(models: usize) -> String {
    match models {
        0 => "Connected, but it has no models.".into(),
        1 => "Connected with 1 model.".into(),
        many => format!("Connected with {many} models."),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// A remote provider that counts how often it is reached at all.
    #[derive(Default)]
    struct Remote(AtomicUsize);

    #[async_trait]
    impl Provider for Remote {
        fn name(&self) -> &str {
            "Remote"
        }
        fn on_device(&self) -> bool {
            false
        }
        async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(vec![])
        }
        async fn stream(
            &self,
            _: &ChatRequest,
            _: &(dyn Fn(Delta) + Send + Sync),
            _: &CancellationToken,
        ) -> Result<Turn, EngineError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(EngineError::Cancelled)
        }
    }

    /// The keychain belongs to the whole computer. A second workspace with its own "Custom" server
    /// must not replace the key that the first one sends to another server.
    #[test]
    fn every_saved_key_has_a_place_of_its_own() {
        assert_ne!(account("custom"), account("custom"));
        assert!(account("custom").starts_with("model_provider_custom_"));
    }

    /// A status check that started before a change must not bring the old address or key back.
    #[tokio::test]
    async fn a_provider_made_from_old_settings_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Registry::open_with(dir.path(), Arc::new(|| false), vec![]).unwrap();
        let old = registry.snapshot().remove(0);
        let input = ProviderInput { id: Some(old.id.clone()), name: Some("New".into()), ..ProviderInput::default() };
        registry.save(input).await.unwrap();
        assert_eq!(registry.build(&old).unwrap().name(), "Ollama");
        assert_eq!(registry.provider("New · m").unwrap().0.name(), "New");
    }

    #[tokio::test]
    async fn on_device_only_never_reaches_a_remote_provider() {
        let remote = Arc::new(Remote::default());
        let request = ChatRequest {
            model: "m".into(),
            system: String::new(),
            messages: vec![],
            tools: vec![],
            effort: Effort::Auto,
            max_tokens: 1,
        };
        for (only, reached) in [(true, 0), (false, 2)] {
            let gated = Gated {
                inner: remote.clone(),
                on_device_only: Arc::new(move || only),
                kind: Kind::OpenAi,
                endpoint: Kind::OpenAi.defaults().1.into(),
                root: PathBuf::new(),
                id: "openai".into(),
                health: Arc::new(Records::open(Path::new("/nonexistent"))),
            };
            let _ = gated.models().await;
            let _ = gated.stream(&request, &|_| {}, &CancellationToken::new()).await;
            assert_eq!(remote.0.load(Ordering::SeqCst), reached);
        }
    }
}
