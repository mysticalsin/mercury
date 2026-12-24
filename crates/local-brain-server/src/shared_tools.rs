//! The company Brain, and the rooms, for keys that cover them: the same tools for the server in the app and for the
//! program on standard streams. The second only reads, from a connection that cannot write.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

use crew_core::brain_tools::{self, Level};
use crew_core::retrieval::{Source, Weights};
use crew_core::{Config, Ctx, Result, Store, brain_mcp, room_keys, shared_brain, workspaces};
use mcp_server::clients::{Access, Client};
use mcp_server::{Company, TOKEN_VARIABLE};
use serde_json::{Value, json};
use workspace_core::WorkspaceVault;

/// Sets the Brain's own tools apart from those of the notes, some of which have the same names.
const PREFIX: &str = "company_";

#[derive(Clone)]
pub(crate) enum Shared {
    /// The app's own workspace, for the person it serves.
    App(Arc<Store>, String),
    File(PathBuf),
}

fn inner(name: &str) -> Option<&str> {
    if brain_tools::ADDING.contains(&name) || room_keys::TOOLS.contains(&name) {
        return Some(name);
    }
    let plain = name.strip_prefix(PREFIX)?;
    (shared_brain::TOOLS.contains(&plain) || brain_tools::CHANGING.contains(&plain)).then_some(plain)
}

fn level(access: Access) -> Level {
    match access {
        Access::Read => Level::Read,
        Access::Append => Level::Add,
        Access::Full => Level::Change,
    }
}

impl Shared {
    /// Runs `work` in one workspace as `person`, who must still be a member.
    fn at<T>(&self, workspace: &str, person: &str, writes: bool, work: impl FnOnce(&Ctx) -> Result<T>) -> Option<Result<T>> {
        match self {
            Self::App(store, actor) if actor == person => {
                Some(if writes { store.edit(workspace, actor, work) } else { store.view(workspace, actor, work) })
            }
            Self::App(..) => None,
            Self::File(path) => Some((|| {
                let db = brain_mcp::open_read_only(path)?;
                let config = Arc::new(Config::default());
                work(&Ctx::new(&db, workspace, person, &config)?)
            })()),
        }
    }

    /// Runs `work` on the company Brain the key covers, as the person who made the key.
    fn with<T>(&self, client: &Client, writes: bool, work: impl FnOnce(&Ctx, Level) -> Result<T>) -> Option<Result<T>> {
        let reach = client.brain.as_ref()?;
        let level = if matches!(self, Self::File(_)) { Level::Read } else { level(client.access) };
        self.at(&reach.workspace, &reach.person, writes, |ctx| work(ctx, level))
    }

    /// The rooms the person is in, for the screen where keys are made.
    pub(crate) fn rooms(&self) -> Result<Vec<Value>> {
        let Self::App(store, actor) = self else { return Ok(Vec::new()) };
        let mut rooms = Vec::new();
        for workspace in self.workspaces()? {
            let id = workspace["id"].as_str().unwrap_or_default();
            rooms.extend(store.view(id, actor, |ctx| {
                let view = |room: &crew_core::Entry| json!({ "id": room.id, "name": room.text("name"), "workspace": id });
                Ok(ctx.all("room")?.iter().map(view).collect::<Vec<_>>())
            })?);
        }
        Ok(rooms)
    }

    /// A call of a room tool. `None` when the key was made for another account.
    fn in_rooms(&self, client: &Client, name: &str, arguments: Value) -> Option<Result<Value>> {
        let not_given = || Some(Err(crew_core::Error::new(403, "This key was not given that room.")));
        if name == "room_list" {
            // A room that was deleted, or that the person left, is not named any more.
            let listed = client.rooms.iter().filter_map(|seat| {
                self.at(&seat.workspace, &seat.person, false, |ctx| room_keys::summary(ctx, &seat.room))?.ok()
            });
            return Some(Ok(json!({ "rooms": listed.collect::<Vec<_>>() })));
        }
        let Some(seat) = client.rooms.iter().find(|seat| seat.room == room_keys::named(&arguments)) else { return not_given() };
        if name == "room_read" {
            return self.at(&seat.workspace, &seat.person, false, |ctx| room_keys::read(ctx, &seat.room, seat.since));
        }
        if client.access < Access::Append {
            return Some(Err(crew_core::Error::new(403, "This key may only read. A person can change that in Mercury under Settings > Connections.")));
        }
        self.at(&seat.workspace, &seat.person, true, |ctx| {
            room_keys::write(ctx, &client.id, &room_keys::shown(ctx, &client.name)?, arguments)
        })
    }

    /// The person's workspaces, for the screen where keys are made.
    pub(crate) fn workspaces(&self) -> Result<Vec<Value>> {
        let Self::App(store, actor) = self else { return Ok(Vec::new()) };
        let session = store.read(|db| workspaces::session(db, actor))?;
        Ok(session["workspaces"].as_array().cloned().unwrap_or_default())
    }

    pub(crate) fn person(&self) -> Option<&str> {
        match self {
            Self::App(_, actor) => Some(actor),
            Self::File(_) => None,
        }
    }
}

impl Company for Shared {
    fn known(&self, client: &Client) -> (Vec<Source>, Weights) {
        let found = self.with(client, false, |ctx, _| Ok((shared_brain::sources(ctx)?, Weights::mine(ctx))));
        // A key without a company Brain still searches the way the person of this app chose.
        found.and_then(Result::ok).unwrap_or_else(|| {
            let weights = match self {
                Self::App(store, actor) => store.read(|db| Ok(Weights::stored(db, actor))).unwrap_or_default(),
                Self::File(_) => Weights::default(),
            };
            (Vec::new(), weights)
        })
    }

    fn definitions(&self, client: &Client) -> Vec<Value> {
        let listed = self.with(client, false, |ctx, level| Ok(brain_tools::definitions(ctx, level)));
        let mut tools = listed.and_then(Result::ok).unwrap_or_default();
        for tool in &mut tools {
            let name = tool["name"].as_str().unwrap_or_default();
            if !brain_tools::ADDING.contains(&name) {
                tool["name"] = format!("{PREFIX}{name}").into();
            }
        }
        if client.rooms.iter().any(|seat| self.at(&seat.workspace, &seat.person, false, |_| Ok(())).is_some()) {
            tools.extend(room_keys::definitions(client.access >= Access::Append && matches!(self, Self::App(..))));
        }
        tools
    }

    fn call(&self, client: &Client, name: &str, arguments: &Value) -> Option<std::result::Result<Value, String>> {
        let name = inner(name)?;
        let room = room_keys::TOOLS.contains(&name);
        let writes = if room { name == "room_write" } else { !shared_brain::TOOLS.contains(&name) };
        if writes && matches!(self, Self::File(_)) {
            return Some(Err("Through this connection the company Brain can only be read, whatever access the key has. A program that connects to Mercury's address can add to it.".into()));
        }
        let arguments = if arguments.is_null() { json!({}) } else { arguments.clone() };
        let done = if room {
            self.in_rooms(client, name, arguments)
        } else {
            self.with(client, writes, |ctx, level| {
                brain_tools::run(ctx, level, &room_keys::shown(ctx, &client.name)?, name, arguments)
            })
        };
        Some(match done {
            Some(Ok(value)) => Ok(value),
            Some(Err(error)) if error.status < 500 => Err(error.message),
            Some(Err(error)) => {
                tracing::error!("a tool of the company Brain: {}", error.message);
                Err("Mercury could not reach the workspace. Try again.".into())
            }
            None => Err("This key was made for another account.".into()),
        })
    }

    fn counts_as(&self, name: &str) -> Option<&'static str> {
        Some(match inner(name)? {
            "search" => "Brain searches",
            "room_list" => "room lists",
            "room_read" => "room reads",
            "read_item" | "read_memory" | "get_skill" => "Brain items",
            "people" => "people lists",
            "newest" | "related" | "list_memories" | "list_skills" => "Brain lists",
            _ => "",
        })
    }
}

/// The program a client starts itself (`mcp --vault FOLDER`). Its key is checked on every line.
pub fn run_stdio(vault: &WorkspaceVault) -> io::Result<()> {
    let token = std::env::var(TOKEN_VARIABLE).unwrap_or_default();
    // So that this program reads office files that are new to the index, as the app does.
    crew_core::capture::register();
    let file = crate::crew::launch::workspace_file(vault.root()).ok();
    serve_reading(vault, file, &token, io::stdin().lock(), io::stdout())
}

/// [`run_stdio`] over any streams. `file` is the workspace database, which is only read.
pub fn serve_reading(vault: &WorkspaceVault, file: Option<PathBuf>, token: &str, input: impl BufRead, output: impl Write) -> io::Result<()> {
    let company = file.filter(|file| file.is_file()).map(Shared::File);
    let company = company.as_ref().map(|c| c as &dyn Company);
    mcp_server::serve_lines_with(vault, company, token, input, output)
}
