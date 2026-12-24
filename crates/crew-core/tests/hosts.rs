//! A server two people share: neither may touch the machine, and each agent works with the notes
//! and the folders of the person who asked.

mod jobs_base;
#[path = "../../app-directory/tests/common/mod.rs"]
mod vendor;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use app_directory::Settings;
use app_directory::http::Limits;
use crew_core::apps::Hub;
use agent_engine::{Block, EngineError, Provider, Role, Stop, Turn, Usage};
use crew_core::browser_tools::{Answer, Browser, Pages};
use crew_core::fields;
use crew_core::local_tools::{self, Listing};
use crew_core::module;
use crew_core::{Config, Entry, Homes, Host, Models, Worker, folder_sync, now, vault_id};
use jobs_base::{Crew, FIXTURE, OTHER, OWNER, Reply, Scripted, status};
use serde_json::{Value, json};
use workspace_core::privacy::{PrivacySettings, load_privacy_settings, remember_cloud_yes, save_privacy_settings};
use workspace_core::{NoteEdit, WorkspaceVault};

const TOOL_SERVICE: &str = "http://127.0.0.1:4009/tools";

#[derive(Debug)]
struct Two {
    company: PathBuf,
    notes: HashMap<String, WorkspaceVault>,
}

impl Homes for Two {
    fn company(&self) -> PathBuf {
        self.company.clone()
    }

    fn notes(&self, person: &str) -> Option<WorkspaceVault> {
        self.notes.get(person).cloned()
    }
}

struct NoWindows;

impl Pages for NoWindows {
    fn fence(&self, _: &str, _: Option<Vec<String>>) {}
    fn reachable(&self, _: &str) -> Answer<()> {
        Box::pin(async { Ok(()) })
    }
    fn open(&self, _: &str, _: &str) -> Answer<()> {
        Box::pin(async { Ok(()) })
    }
    fn run(&self, _: &str, _: String) -> Answer<String> {
        Box::pin(async { Ok("{}".into()) })
    }
}

fn vault(folder: &Path, name: &str, body: &str) -> WorkspaceVault {
    let vault = WorkspaceVault::open_or_init(folder.join(name), name).unwrap();
    let note = NoteEdit { title: Some(format!("{name} garden")), body: Some(body.into()), ..NoteEdit::default() };
    vault.save_note(note).unwrap();
    vault
}

struct Server {
    c: Crew,
    homes: tempfile::TempDir,
    company: PathBuf,
    mine: WorkspaceVault,
    theirs: WorkspaceVault,
    /// The other person's own private chat.
    chat: Entry,
}

/// `host` is `Shared`, but the fields of a desk are filled in too, the owner's name among them.
/// None of them may count on a server.
fn server() -> Server {
    server_with(None)
}

fn server_with(apps: Option<Arc<Hub>>) -> Server {
    let homes = tempfile::tempdir().unwrap();
    let mine = vault(homes.path(), "Mine", "The magnolia goes by the gate.");
    let theirs = vault(homes.path(), "Theirs", "The magnolia goes by the pond.");
    let desk = vault(homes.path(), "Desk", "The magnolia goes on the desk.");
    // The company allows cloud models, so that nothing below is missing only because it is strict.
    let company = vault(homes.path(), "Company", "Company").root().to_path_buf();
    let cloud = PrivacySettings { model_mode: "cloud_enabled".into(), ..load_privacy_settings(&company) };
    save_privacy_settings(&company, cloud).unwrap();
    remember_cloud_yes(&company, true).unwrap();
    let two = Two {
        company: company.clone(),
        notes: [(OWNER.to_string(), mine.clone()), (OTHER.to_string(), theirs.clone())].into(),
    };
    let config = Config {
        user: OWNER.into(),
        host: Host::Shared { homes: Arc::new(two) },
        notebook: Some(Arc::new(RwLock::new(desk))),
        tool_urls: vec![TOOL_SERVICE.into()],
        folders: BTreeMap::from([("Work".to_string(), homes.path().to_path_buf())]),
        commands: true,
        ..Config::default()
    };
    assert!(config.browser.set(Browser::new(Arc::new(NoWindows))).is_ok());
    if let Some(apps) = apps {
        config.apps.set(apps).unwrap();
    }
    let c = Crew::with(config);
    let chat = c.join();
    let fields = json!({"model": FIXTURE, "permission": "Just do it", "tools": ["Computer", "Browser", "Brain"]});
    c.change(&c.lead, fields.clone());
    c.change(&their_agent(&c), fields);
    Server { c, homes, company, mine, theirs, chat }
}

fn their_agent(c: &Crew) -> Entry {
    let agents = c.store.view(&c.wid, OTHER, |ctx| ctx.all("agent")).unwrap();
    agents.into_iter().find(|agent| agent.owner == OTHER).unwrap()
}

fn uses(name: &str, input: Value) -> Reply {
    let block = Block::ToolUse { id: format!("call-{name}"), name: name.into(), input };
    Reply::Turn(Turn { blocks: vec![block], stop: Stop::ToolUse, usage: Usage { input: 1, output: 1, cached: 0 } })
}

impl Server {
    fn send(&self, actor: &str) -> Entry {
        let chat = if actor == OWNER { &self.c.main } else { &self.chat };
        let sent = self.c.act_as(actor, "job.send", json!({"prompt": "Where does it go?", "thread": chat.id}));
        let id = sent.unwrap()["id"].as_str().unwrap().to_string();
        self.c.store.view(&self.c.wid, actor, |ctx| ctx.find(&id)).unwrap()
    }

    /// The names offered to the model, and what its note search found.
    fn run(&self, actor: &str) -> (Entry, Vec<String>, String) {
        let search = uses("search_notes", json!({"query": "magnolia"}));
        self.c.script.replies.lock().unwrap().extend([search, Reply::Text("Done.")]);
        let before = self.c.script.requests.lock().unwrap().len();
        let job = self.c.settle(&self.send(actor));
        let requests = self.c.script.requests.lock().unwrap().clone();
        let offered = requests[before].tools.iter().map(|tool| tool.name.clone()).collect();
        let answer = requests.last().unwrap().messages.last().unwrap();
        assert_eq!(answer.role, Role::User, "{} {}", job.text("status"), job.text("result"));
        let found = answer.blocks.iter().filter_map(|block| match block {
            Block::ToolResult { content, .. } => Some(content.clone()),
            _ => None,
        });
        (job, offered, found.collect())
    }
}

#[test]
fn on_a_server_nobody_gets_a_tool_that_touches_the_machine() {
    let server = server();
    for who in [OWNER, OTHER] {
        let (job, offered, _) = server.run(who);
        assert_eq!(job.text("status"), "completed", "{}", job.text("result"));
        for tool in &offered {
            let touches = ["run_command", "change_file", "keep_file"].contains(&tool.as_str()) || tool.starts_with("web_");
            assert!(!touches, "{who} was offered {tool}");
        }
        assert!(offered.iter().any(|tool| tool == "search_notes"), "{offered:?}");
    }
}

#[test]
fn on_a_server_each_finds_only_their_own_notes_and_a_run_stays_with_them() {
    let server = server();
    for (who, vault, own) in [(OWNER, &server.mine, "gate"), (OTHER, &server.theirs, "pond")] {
        let (job, _, found) = server.run(who);
        assert_eq!(job.text("status"), "completed", "{}", job.text("result"));
        assert_eq!(job.text("vault"), vault_id(vault.root()));
        assert!(found.contains(own), "{who}: {found}");
        for other in ["gate", "pond", "desk"].into_iter().filter(|word| *word != own) {
            assert!(!found.contains(other), "{who} saw the {other} note: {found}");
        }
    }
}

/// What the model was asked for, with the notes folder its providers had to belong to.
struct Asked(Scripted, Mutex<Vec<Option<String>>>);

impl Models for Asked {
    fn provider(&self, label: &str) -> Result<Arc<dyn Provider>, EngineError> {
        self.0.provider(label)
    }

    fn provider_in(&self, label: &str, vault: Option<&str>) -> Result<Arc<dyn Provider>, EngineError> {
        self.1.lock().unwrap().push(vault.map(str::to_string));
        self.0.provider(label)
    }
}

#[test]
fn on_a_server_the_models_are_the_companys_whoever_asked() {
    let mut server = server();
    let asked = Arc::new(Asked(Scripted(server.c.script.clone()), Mutex::default()));
    server.c.worker.stop();
    server.c.worker = Worker::new(server.c.store.clone(), asked.clone());
    assert_eq!(server.c.settle(&server.send(OTHER)).text("status"), "completed");
    let folders = asked.1.lock().unwrap().clone();
    assert!(!folders.is_empty() && folders.iter().all(Option::is_none), "{folders:?}");
}

#[test]
fn on_a_server_a_locked_note_is_taken_out_of_the_runs_of_whoever_read_it() {
    let server = server();
    let c = &server.c;
    let run = |who: &str, replies: Vec<Reply>| {
        c.script.replies.lock().unwrap().extend(replies);
        c.settle(&server.send(who))
    };
    let shown = |who: &str, job: &Entry| {
        let view = c.store.view(&c.wid, who, |ctx| {
            let mut items = vec![ctx.find(&job.id)?.view()];
            for hook in module::all().filter_map(|module| module.present) {
                hook(ctx, &mut items)?;
            }
            Ok(items.remove(0).to_string())
        });
        view.unwrap()
    };
    let search = || uses("search_notes", json!({"query": "magnolia"}));
    let mine = run(OWNER, vec![search(), Reply::Text("QUOTE by the gate.")]);
    let done = run(OTHER, vec![search(), Reply::Text("QUOTE by the pond.")]);
    c.change(&their_agent(c), json!({"permission": "Ask me first", "tools": ["Brain", "Artifacts"]}));
    let waiting = run(OTHER, vec![search(), uses("add_task", json!({"title": "QUOTE task"}))]);
    assert_eq!(waiting.text("status"), "waiting", "{}", waiting.text("result"));

    let note = server.theirs.load_notes().remove(0);
    server.theirs.lock_note(&note.id, "a long passphrase").unwrap();
    // Hidden where it is read, even before anything is told about the lock.
    assert!(!shown(OTHER, &done).contains("QUOTE"), "{}", shown(OTHER, &done));
    crew_core::note_locks_changed(&c.store).unwrap();
    let ended = c.store.view(&c.wid, OTHER, |ctx| ctx.find(&waiting.id)).unwrap();
    assert_eq!(ended.text("status"), "failed", "{}", ended.text("result"));
    let sql = "SELECT data FROM entries WHERE id=?";
    let kept: String = c.store.read(|db| Ok(db.query_row(sql, [&waiting.id], |r| r.get(0))?)).unwrap();
    assert!(!kept.contains("by the pond") && !kept.contains("\"run\""), "{kept}");
    for job in [&done, &ended] {
        assert!(!shown(OTHER, job).contains("QUOTE"), "{}", shown(OTHER, job));
    }
    // The other person's run read other notes.
    assert!(shown(OWNER, &mine).contains("QUOTE by the gate."), "{}", shown(OWNER, &mine));

    server.theirs.unlock_note(&note.id, "a long passphrase", true).unwrap();
    crew_core::note_locks_changed(&c.store).unwrap();
    assert!(shown(OTHER, &done).contains("QUOTE by the pond."), "{}", shown(OTHER, &done));
}

#[test]
fn on_a_server_every_way_to_the_machine_is_refused() {
    let server = server();
    let c = &server.c;
    for (who, agent) in [(OWNER, c.lead.clone()), (OTHER, their_agent(c))] {
        for op in ["command.stop", "change.undo", "change.keep"] {
            assert_eq!(status(c.act_as(who, op, json!({"id": "none"}))), 403, "{who} {op}");
        }
        assert_eq!(status(c.act_as(who, "browser.state", json!({"agent": agent.id}))), 403, "{who} browser");
        let connect = Listing::Connect(local_tools::Connect {
            name: fields::Text::new("Service"),
            url: fields::Text::new(TOOL_SERVICE),
        });
        let planned = c.store.view(&c.wid, who, |ctx| local_tools::plan(ctx, &connect));
        assert_eq!(status(planned), 403, "{who} local service");
        let folder = c.store.view(&c.wid, who, |ctx| crew_core::folder_io::location(ctx, "Work"));
        assert_eq!(status(folder), 403, "{who} folder");
    }
}

#[test]
fn folders_are_checked_on_a_desk_and_never_on_a_server() {
    let folder = tempfile::tempdir().unwrap();
    let due = |host: Host| {
        let folders = BTreeMap::from([("Work".to_string(), folder.path().to_path_buf())]);
        let c = Crew::with(Config { user: OWNER.into(), host, folders, ..Config::default() });
        c.create("folder", json!({"name": "Work", "next": 0, "manifest": {}}));
        folder_sync::prepare(&c.store, now()).unwrap().is_some()
    };
    let two = Two { company: folder.path().into(), notes: HashMap::new() };
    assert!(due(Host::Desk));
    assert!(!due(Host::Shared { homes: Arc::new(two) }));
}

#[test]
fn settings_live_with_the_company_on_a_server_and_with_the_notes_on_a_desk() {
    let server = server();
    let config = &server.c.store.config;
    assert_eq!(config.settings_root(), Some(server.company.clone()));
    assert!(!config.at_desk(OWNER) && config.desk_person().is_none());
    let desk = Config { user: OWNER.into(), vault: Some(server.homes.path().into()), ..Config::default() };
    assert_eq!(desk.settings_root().as_deref(), Some(server.homes.path()));
    assert!(desk.at_desk(OWNER) && !desk.at_desk(OTHER));
    assert!(desk.notes_of(OWNER).is_none());
}

fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            found.push(path);
        }
    }
}

/// `user` is the owner of a desk. Code asks `at_desk`, `notes_of` or `desk_person` instead.
#[test]
fn only_the_store_reads_the_name_of_the_desks_owner() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    for folder in ["src", "../local-brain-server/src"] {
        sources(&here.join(folder), &mut found);
    }
    assert!(found.len() > 100);
    let reads = |path: &&PathBuf| {
        let text = std::fs::read_to_string(path).unwrap();
        !path.ends_with("src/store.rs") && (text.contains("config.user") || text.contains("config().user"))
    };
    let readers: Vec<_> = found.iter().filter(reads).collect();
    assert!(readers.is_empty(), "{readers:?}");
}

/// Connections are each person's own, and using one touches nothing of the server's machine.
#[test]
fn on_a_server_an_agent_uses_the_apps_of_the_person_who_asked_and_nobody_elses() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let vendor = runtime.block_on(vendor::Vendor::start(vendor::Era::Modern));
    let root = tempfile::tempdir().unwrap();
    let mut settings = Settings::new(root.path(), || false);
    settings.catalog = vendor.catalog();
    settings.limits = Limits::new(3, 200_000);
    let hub = Hub::open(settings).unwrap();
    let server = server_with(Some(hub.clone()));
    let agent = their_agent(&server.c);
    let id = runtime.block_on(async {
        let started = hub.connect(OTHER, "Acme Desk", "mcp", &Default::default()).await.unwrap();
        vendor::browse(started["signIn"]["url"].as_str().unwrap()).await;
        let done = hub.finish(OTHER, started["signIn"]["id"].as_str().unwrap()).await.unwrap();
        done["connection"]["id"].as_str().unwrap().to_string()
    });
    hub.set_agent(OTHER, &id, &agent, true).unwrap();
    let theirs = |offered: &[String]| offered.iter().any(|tool| tool == "acme_desk__look");
    let (job, offered, _) = server.run(OTHER);
    assert!(theirs(&offered), "{} {offered:?}", job.text("status"));
    let (_, offered, _) = server.run(OWNER);
    assert!(!theirs(&offered), "{offered:?}");
}
