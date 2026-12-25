//! The door of a server: who may ask what, before a request reaches a person's own app.
//! The contract is `_relay/plans/brain-and-backend/DOOR-CONTRACT.md`.
//!
//! One program, one database, one worker. Each person who is signed in gets an inner app of their
//! own, built from the same two routers the Mac serves, without the Mac's checks: the door has made
//! them.

mod accounts;
mod alert;
mod backup;
mod checks;
mod clock;
mod held;
mod layout;
mod members;
mod keys;
mod returns;
pub mod rules;
pub(crate) mod start;
pub(crate) use start::secret;
mod streams;

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use axum::Router;
use axum::http::HeaderName;
use clap::{Args, Parser};
use crew_core::headroom::Disk;
use crew_core::sign_in::{Accounts, ROUNDS, link_address, server_address};
use crew_core::apps::Hub;
use crew_core::{Config, Error, Host, Result, Store, now, valid};
use serde_json::json;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use url::Url;

use self::layout::Layout;
use self::members::Members;
use self::rules::{FRESH_ACTIONS, RULES, Rule};
use self::streams::Streams;
use crate::crew::launch::{self, Outcome};
use crate::crew::models::Providers;
use crate::crew::{self, Background, Opened};
use crate::llm::open_registry;

pub(crate) use self::checks::{Visit, peer, refused};
pub(crate) use self::returns::{Attempt, PATH as RETURN_PATH};

/// The port when neither `--port` nor the address names one.
const PORT: u16 = 47_300;
/// How many people's inner apps are kept open.
const OPEN_APPS: usize = 64;
/// How soon an open stream notices a session that was ended on the server's console.
const SWEEP: Duration = Duration::from_secs(1);

#[derive(Args, Debug)]
pub struct Flags {
    /// The server's data folder
    #[arg(long, value_name = "DIR")]
    pub data: PathBuf,
    /// The address people reach the server at. Needed once
    #[arg(long, value_name = "URL", env = "MERCURY_PUBLIC_URL")]
    pub public_url: Option<String>,
    /// Port to listen on [default: the port of the address, else 47300]
    #[arg(long, env = "PORT")]
    pub port: Option<u16>,
    /// Address to listen on. A container uses 0.0.0.0
    #[arg(long, default_value_t = IpAddr::V4(Ipv4Addr::LOCALHOST))]
    pub host: IpAddr,
    /// Folder with the built interface
    #[arg(long, value_name = "DIR")]
    pub ui_dir: Option<PathBuf>,
    /// The header in which your https proxy says who the visitor is, such as X-Forwarded-For. Name
    /// only one that the proxy sets or adds to itself. Without it, wrong sign-ins are counted for each
    /// account only, so anybody who knows an address can make that person wait
    #[arg(long, value_name = "NAME", env = "MERCURY_VISITOR_HEADER")]
    pub visitor_header: Option<String>,
    /// Where your own model runs inside the server's network, such as http://10.0.0.5:11434. Only the
    /// models are reached there. Everything else in there stays out of reach. Can be given more than once
    #[arg(long, value_name = "URL", env = "MERCURY_INSIDE", value_delimiter = ',')]
    pub inside: Vec<String>,
    /// Stop when standard input closes, so that whoever started this never leaves it behind
    #[arg(long)]
    pub with_parent: bool,
}

/// What a door is built with, apart from its folder and address.
pub struct Options {
    /// Which paths exist and who may ask. [`rules::RULES`] unless a test says otherwise.
    pub rules: &'static [Rule],
    pub fresh_actions: &'static [&'static str],
    /// How often a new password is hashed. Fewer only in tests.
    pub rounds: NonZeroU32,
    pub open_apps: usize,
    /// The header in which a proxy of ours says who the visitor is. Without one, the address the
    /// request came from is believed on `http` only: on `https` it is the proxy's.
    pub visitor_header: Option<HeaderName>,
    pub ui_dir: Option<PathBuf>,
    pub clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    /// The company's models. `None` reads them from the data folder.
    pub providers: Option<Arc<Providers>>,
    /// Everybody's connected apps. `None` keeps them beside the database.
    pub apps: Option<Arc<Hub>>,
    /// How often the automations in people's notes are looked at. Shorter only in tests.
    pub tick: Duration,
    /// The server's secret key, `MERCURY_SECRET_KEY`. Backups need it.
    pub secret: Option<String>,
    /// The free room of the disk as a test says it is. `None` asks the disk.
    pub disk: Option<Disk>,
    /// How long a large upload waits for its turn.
    pub turn_wait: Duration,
    /// A body that stands still this long is dropped.
    pub stall: Duration,
    /// Where one line goes when a backup fails or room runs short: `MERCURY_ALERT_URL`.
    pub alert: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            rules: RULES,
            fresh_actions: FRESH_ACTIONS,
            rounds: NonZeroU32::new(ROUNDS).expect("rounds"),
            open_apps: OPEN_APPS,
            visitor_header: None,
            ui_dir: None,
            clock: Arc::new(now),
            providers: None,
            apps: None,
            tick: Duration::from_secs(20),
            secret: None,
            disk: None,
            turn_wait: Duration::from_secs(30),
            stall: Duration::from_secs(30),
            alert: None,
        }
    }
}

pub(crate) struct Inner {
    opened: Opened,
    store: Arc<Store>,
    accounts: Accounts,
    /// The public address, such as `https://mercury.example.com`.
    address: String,
    /// The same as a `Host` header names it.
    host: String,
    secure: bool,
    options: Options,
    providers: Arc<Providers>,
    members: Members,
    returns: returns::Returns,
    homes: Arc<Layout>,
    streams: Streams,
    /// Requests to the addresses that need no sign-in.
    pub(crate) public: crate::public::Counts,
    data: PathBuf,
    /// One restore at a time.
    restoring: tokio::sync::Mutex<()>,
    /// Set when the server has to be opened again, after a restore.
    again: CancellationToken,
    /// The large uploads under way, two at most.
    turns: tokio::sync::Semaphore,
    /// Room runs short, as the clock last saw it.
    low: AtomicBool,
    alerts: alert::Alerts,
}

impl Inner {
    pub(crate) fn store(&self) -> &Arc<Store> {
        &self.store
    }

    pub(crate) fn now(&self) -> i64 {
        (self.options.clock)()
    }

    /// Database work never runs on the threads that serve requests.
    pub(crate) async fn run<T: Send + 'static>(self: &Arc<Self>, f: impl FnOnce(&Inner) -> Result<T> + Send + 'static) -> Result<T> {
        let door = self.clone();
        let done = tokio::task::spawn_blocking(move || f(&door)).await;
        done.unwrap_or_else(|error| {
            tracing::error!("request: {error}");
            Err(Error::new(500, "Something went wrong. Try again."))
        })
    }

    /// Ends the open streams of sessions that no longer count.
    async fn sweep(self: &Arc<Self>) {
        let open = self.streams.open();
        if open.is_empty() {
            return;
        }
        let dead = self.run(move |door| {
            let now = door.now();
            // A database that cannot be read ends nobody's window.
            Ok(open.into_iter().filter(|id| !door.accounts.alive(id, now).unwrap_or(true)).collect::<Vec<_>>())
        });
        if let Ok(dead) = dead.await {
            self.streams.end(&dead);
        }
    }
}

impl Inner {
    /// Somebody who was switched off, here or on the server's console, has their sign-ins at other
    /// companies ended too. `done` holds those already seen to.
    async fn end_apps(self: &Arc<Self>, done: &mut HashSet<String>) {
        let Some(hub) = self.store.config.apps.get().cloned() else { return };
        let Ok(off) = self.run(|door| door.accounts.switched_off()).await else { return };
        let off: HashSet<String> = off.into_iter().collect();
        for person in off.difference(done) {
            let (hub, person) = (hub.clone(), person.clone());
            // A vendor that does not answer holds up nothing else.
            tokio::spawn(async move { hub.disconnect_all(&person).await });
        }
        *done = off;
    }
}

/// An open server: its routes and its one worker.
pub struct Door {
    inner: Arc<Inner>,
    background: Option<Background>,
}

impl Door {
    /// Opens the data folder for the server at `public_url`, listening on `port`. Starts what happens
    /// once for a server: interrupted work is cleared and one worker runs. Needs a Tokio runtime.
    pub fn start(data: &Path, public_url: &str, port: u16, options: Options) -> Result<Self> {
        let address = server_address(public_url)?;
        let url = Url::parse(&address).map_err(|_| Error::new(422, "Check the address of the server."))?;
        let host = url[url::Position::BeforeHost..url::Position::AfterPort].to_string();
        let company = data.join("company");
        for folder in [company.clone(), data.join("people"), data.join("state")] {
            private_folder(&folder)?;
        }
        // What a restore made ready takes its place before anything is opened.
        crew_core::keep::server::apply(data)?;
        // What a backup that was cut off left unsealed. Not a reason to stay closed.
        if let Err(error) = crew_core::keep::server::tidy(data) {
            tracing::error!("what a cut-off backup left: {}", error.message);
        }
        // Before anything is opened: no programs, folders, speech or addresses inside a network,
        // for as long as this process runs.
        guard::policy::server_floor();
        // Agents' commands are kept from reaching this server.
        crew_core::computer::guard_port(port);
        let database = data.join("workspace.sqlite");
        let homes = Arc::new(Layout::new(data, &database));
        let notes = homes.clone();
        let config = Config {
            models: RwLock::new(launch::models()),
            host: Host::Shared { homes },
            ..Config::default()
        };
        if let Some(apps) = &options.apps {
            let _ = config.apps.set(apps.clone());
        }
        if let Some(disk) = &options.disk {
            let _ = config.disk.set(disk.clone());
        }
        // An update makes a backup first.
        if let Some(secret) = &options.secret
            && crew_core::store::needs_update(&database)?
        {
            crew_core::keep::server::make(data, secret, (options.clock)())?;
        }
        let opened = crew::open_database(database, config)?;
        let store = opened.store.clone();
        // A start that fails from here on leaves the database as the older version knows it.
        let undo = Undo(Some(store.clone()));
        // A stop between an account deletion and the removal of its folder leaves the folder.
        if let Err(error) = crew_core::keep::server::drop_deleted(data) {
            tracing::error!("folders of deleted accounts: {}", error.message);
        }
        // People's browsers are somewhere else, so every sign-in to an app comes back to one address.
        if let Some(hub) = store.config.apps.get() {
            hub.return_to(format!("{address}{RETURN_PATH}"));
        }
        // Once, before anybody is let in. Signing somebody in clears nothing.
        store.write(crew_core::company::interrupted)?;
        let providers = match &options.providers {
            Some(providers) => providers.clone(),
            None => {
                let registry = Arc::new(open_registry(&company).map_err(|why| Error::new(500, why))?);
                Providers::new(move || Ok((None, registry.clone())))
            }
        };
        // Every request to the company's models is counted, and refused over a limit.
        if let Ok(registry) = providers.registry() {
            registry.set_meter(Arc::new(crew_core::company_limits::Meter::new(store.clone())));
        }
        let accounts = Accounts::with_rounds(store.clone(), options.rounds);
        accounts.set_address(&address)?;
        let inner = Arc::new(Inner {
            members: Members::new(options.open_apps),
            returns: Default::default(),
            homes: notes.clone(),
            streams: Streams::default(),
            public: Default::default(),
            data: data.into(),
            restoring: Default::default(),
            again: CancellationToken::new(),
            turns: tokio::sync::Semaphore::new(2),
            low: AtomicBool::new(false),
            alerts: alert::Alerts::new(options.alert.clone(), data),
            secure: url.scheme() == "https",
            opened,
            store: store.clone(),
            accounts,
            address,
            host,
            providers: providers.clone(),
            options,
        });
        providers.first_look(&store);
        let background = Some(crew::work_on(&store, providers));
        let closed = inner.streams.closed();
        let weak = Arc::downgrade(&inner);
        tokio::spawn(async move {
            let mut off = HashSet::new();
            loop {
                tokio::select! {
                    () = closed.cancelled() => return,
                    () = tokio::time::sleep(SWEEP) => {}
                }
                let Some(door) = weak.upgrade() else { return };
                door.sweep().await;
                door.end_apps(&mut off).await;
            }
        });
        tokio::spawn(clock::run(Arc::downgrade(&inner), notes));
        undo.keep();
        Ok(Self { inner, background })
    }

    /// Everything this server answers. Serve it with the peer's address as connect info.
    pub fn router(&self) -> Router {
        checks::router(self.inner.clone())
    }

    /// The first owner's link, as long as there is no owner. It takes the place of the earlier one.
    pub fn owner_link(&self) -> Result<Option<String>> {
        let inner = &self.inner;
        if inner.accounts.has_owner()? {
            return Ok(None);
        }
        link_address(&inner.address, &inner.accounts.owner_code(inner.now())?).map(Some)
    }

    /// Ends every open stream, so that the server does not wait for them.
    pub fn hang_up(&self) -> impl Fn() + Send + 'static {
        let closing = self.inner.streams.closed();
        move || closing.cancel()
    }

    /// Asked for after a restore: the server is to be closed and opened again.
    pub fn again(&self) -> CancellationToken {
        self.inner.again.clone()
    }

    /// Lets the background work end.
    pub async fn close(mut self) {
        self.inner.streams.closed().cancel();
        if let Some(background) = self.background.take()
            && let Err(error) = tokio::task::spawn_blocking(move || background.stop()).await
        {
            tracing::error!("stopping: {error}");
        }
    }
}

/// Takes a database update back unless the start got to its end.
struct Undo(Option<Arc<Store>>);

impl Undo {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for Undo {
    fn drop(&mut self) {
        if let Some(store) = self.0.take()
            && let Err(error) = store.take_back_update()
        {
            tracing::error!("{}", error.message);
        }
    }
}

fn private_folder(folder: &Path) -> Result<()> {
    let mut made = fs::DirBuilder::new();
    made.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o700);
    made.create(folder).map_err(|_| Error::new(500, "The data folder can’t be written to."))
}

/// The flags as they stand on a command line, for a program that has a `main` of its own.
pub fn flags(arguments: impl IntoIterator<Item = OsString>) -> std::result::Result<Flags, String> {
    #[derive(Parser)]
    struct Line {
        #[command(flatten)]
        flags: Flags,
    }
    let line = std::iter::once(OsString::from("server")).chain(arguments);
    let why = |error: clap::Error| error.to_string().lines().next().unwrap_or_default().to_string();
    Line::try_parse_from(line).map(|line| line.flags).map_err(why)
}

/// Takes the data folder for this process. The lock ends with the returned file.
pub(crate) fn hold(data: &Path) -> Result<fs::File> {
    valid(data.is_dir(), "The data folder does not exist. Make it first, or check --data.")?;
    let file = OpenOptions::new().create(true).append(true).open(data.join("server.lock"));
    let file = file.map_err(|_| Error::new(500, "The data folder can’t be written to."))?;
    file.try_lock().map_err(|_| Error::new(409, "Another copy of Mercury is already using this data folder."))?;
    Ok(file)
}

/// The address given now, or else the one remembered in the data folder.
fn public_address(data: &Path, given: Option<&str>) -> Result<String> {
    let named = given.map(str::to_string).filter(|given| !given.is_empty());
    let named = named.or_else(|| start::host_address(|name| std::env::var(name).ok()));
    if let Some(given) = named {
        return server_address(&given);
    }
    let missing = "Say the server’s address with --public-url https://mercury.example.com.";
    valid(data.join("workspace.sqlite").is_file(), missing)?;
    let store = Store::open(data.join("workspace.sqlite"), Arc::new(Config::default()))?;
    Accounts::new(store).address()?.ok_or_else(|| Error::new(422, missing))
}

/// Everything that can refuse a start, before a word is printed.
async fn open(flags: &Flags) -> Result<(Door, TcpListener, fs::File)> {
    // A host file leaves an unused setting empty.
    for address in flags.inside.iter().filter(|address| !address.is_empty()) {
        guard::policy::allow_inside(address).map_err(|why| Error::new(422, why))?;
    }
    let secret = start::secret(std::env::var("MERCURY_SECRET_KEY").ok())?;
    start::writable(&flags.data)?;
    let data = flags.data.canonicalize().map_err(|_| Error::new(500, "The data folder can’t be read."))?;
    start::Surroundings::here().check(&data)?;
    let lock = hold(&flags.data)?;
    // From here on every saved key is sealed with the server's own.
    guard::secrets::use_master_key(&secret);
    // Search indexes and logs stay in the data folder.
    workspace_core::state::use_dir(flags.data.join("state"));
    if !tracing::dispatcher::has_been_set() {
        crate::diagnostics::start(std::io::stderr);
    }
    let address = public_address(&flags.data, flags.public_url.as_deref())?;
    let named = Url::parse(&address).ok().and_then(|url| url.port());
    let at = SocketAddr::new(flags.host, flags.port.or(named).unwrap_or(PORT));
    let listener = TcpListener::bind(at).await;
    let listener = listener.map_err(|_| Error::new(409, format!("Port {} is already in use.", at.port())))?;
    let port = listener.local_addr().map_err(|_| Error::new(500, "The port can’t be read."))?.port();
    let header = flags.visitor_header.as_deref().filter(|name| !name.is_empty());
    let header = header
        .map(|name| name.parse::<HeaderName>().map_err(|_| Error::new(422, "--visitor-header is not a header name.")))
        .transpose()?;
    if header.is_none() && address.starts_with("https:") {
        tracing::warn!("Set --visitor-header to the header your proxy puts the visitor's address in.");
    }
    let secret = Some(secret);
    let alert = std::env::var("MERCURY_ALERT_URL").ok().filter(|url| !url.is_empty());
    let options = Options {
        ui_dir: flags.ui_dir.clone(),
        visitor_header: header,
        secret,
        alert: alert.clone(),
        ..Options::default()
    };
    let door = match Door::start(&flags.data, &address, port, options) {
        Ok(door) => door,
        Err(error) => {
            // No room, also for the backup an update makes first.
            if let Some(url) = alert.filter(|_| error.status == 507) {
                alert::refused_start(&url, &flags.data).await;
            }
            return Err(error);
        }
    };
    Ok((door, listener, lock))
}

/// `local-brain server`. Prints one line with the address and, while there is no owner, the link that
/// makes one. A refusal is printed as one line too and ends the program with status 2.
pub async fn run(mut flags: Flags) -> Outcome {
    let parent = CancellationToken::new();
    if flags.with_parent {
        let gone = parent.clone();
        std::thread::spawn(move || {
            let mut input = std::io::stdin().lock();
            let mut read = [0; 256];
            while matches!(input.read(&mut read), Ok(1..)) {}
            gone.cancel();
        });
    }
    // Once more for every restore from the first page.
    while let Some(port) = serve(&flags, &parent).await? {
        flags.port = Some(port);
    }
    Ok(())
}

/// Opens the data folder and serves it until the server is stopped. A port: open it again there.
async fn serve(
    flags: &Flags,
    parent: &CancellationToken,
) -> std::result::Result<Option<u16>, Box<dyn std::error::Error + Send + Sync>> {
    let opened = open(flags).await.and_then(|(door, listener, lock)| {
        let link = door.owner_link()?;
        Ok((door, listener, lock, link))
    });
    let (door, listener, _lock, link) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            println!("{}", json!({"refused": error.message}));
            std::process::exit(2);
        }
    };
    let address = door.inner.address.clone();
    let port = listener.local_addr()?.port();
    println!("{}", json!({"address": address, "link": link}));
    // On a real server the log is the only place where whoever runs it can read the link.
    // In words too, on lines of their own. Whoever started the server may have stopped listening.
    if let Some(link) = link {
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), "Open this link within one hour to become the owner of this server:\n{link}");
    }
    let (app, hang_up, again) = (door.router(), door.hang_up(), door.again());
    let (gone, asked) = (parent.clone(), again.clone());
    let stop = async move {
        tokio::select! { () = launch::stopped() => {}, () = gone.cancelled() => {}, () = asked.cancelled() => {} }
        hang_up();
    };
    let app = crate::heard_out(app).into_make_service_with_connect_info::<SocketAddr>();
    let served = axum::serve(listener, app).with_graceful_shutdown(stop).await;
    door.close().await;
    served?;
    Ok((again.is_cancelled() && !parent.is_cancelled()).then_some(port))
}
