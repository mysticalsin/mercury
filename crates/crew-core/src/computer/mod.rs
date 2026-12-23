//! An agent's own hands on this computer: running a command (a script, git, anything) and changing
//! a file. Off unless the person ticks "Computer" for the agent. Every call is looked at first, so
//! that the person sees what, where and why, and a yes holds for exactly that.

mod allow;
mod keep;
mod look;
mod place;
mod process;

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_engine::Risk;
use guard::policy::Policy;
use rusqlite::Connection;
use serde_json::{Value, json};
use tokio::sync::oneshot;

pub use allow::{covers, grant, may, may_grant, outside};
pub use process::guard_port;

use crate::actions::{self, Act};
use crate::fields::parse;
use crate::jobs::Target;
use crate::module::{Action, Module, Tool, ToolContext, ToolOutput};
use crate::store::{Config, now};
use crate::{Ctx, Entry, Error, Result, Store, require, uid, valid};

pub static MODULE: Module = Module {
    name: "computer",
    tools: Some(tools),
    tick: Some(tick),
    actions: &[
        Action { name: "command.stop", run: stop },
        Action { name: "command.leave", run: leave },
        Action { name: "change.undo", run: undo_change },
        Action { name: "change.keep", run: keep::keep },
        Action { name: "allowance.remove", run: allow::remove },
    ],
    ..Module::NONE
};

/// How long a call waits for a command before the agent goes on and the command stays.
const SOON: Duration = Duration::from_secs(10);
const CHANGED: &str = "Something this call depends on changed after it was allowed. Nothing was done. Ask again.";
pub(crate) const NO_COMMANDS: &str = "This version of Mercury does not run commands. Nothing was run.";

/// Refused for `run_command` while [`Config::commands`] is off, whatever was said yes to before.
pub(crate) fn usable(ctx: &Ctx, tool: &str) -> Result<()> {
    require(tool != "run_command" || ctx.config.commands, 403, NO_COMMANDS)
}

/// Only the person's own private agent, working for the person at this computer.
fn tools(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<Vec<Tool>> {
    let own = agent.owner == ctx.actor
        && job.owner == ctx.actor
        && ctx.actor == ctx.config.user
        && !job.has("room")
        && !job.has("pageTarget")
        && job.scope == "private";
    if !own || !agent.contains("tools", "Computer") {
        return Ok(vec![]);
    }
    let text = |about: &str| json!({"type": "string", "description": about});
    let command = json!({"type": "object", "required": ["command", "why"], "properties": {
        "command": {"type": "array", "items": {"type": "string"},
            "description": "The program and each argument on its own. No shell reads them."},
        "folder": text("Absolute path of the folder to run in. Your own folder when left out."),
        "why": text("Why, in one sentence for the person."),
    }});
    let change = json!({"type": "object", "required": ["path", "text", "why"], "properties": {
        "path": text("Absolute path of the file."),
        "text": text("The whole new contents."),
        "why": text("Why, in one sentence for the person."),
    }});
    let mut run = Tool::new(
        "run_command",
        "Run a command",
        Risk::High,
        "Run a program, a script or git on the person's computer. A command that takes long goes on \
         while you reply, and the person can stop it.",
        command,
        run_command,
    );
    run.exact = Some(Arc::new(look::command));
    run.to = HERE.into();
    run.outward = true;
    let mut write = Tool::new(
        "change_file",
        "Change a file",
        Risk::High,
        "Create or replace one text file on the person's computer.",
        change,
        change_file,
    );
    write.exact = Some(Arc::new(look::file));
    write.to = HERE.into();
    write.outward = true;
    // Only Mercury's own words come back.
    write.outside = false;
    let path = json!({"type": "object", "required": ["path"], "properties": {
        "path": text("Absolute path of a file you wrote in this chat."),
    }});
    let mut kept = Tool::new(
        "keep_file",
        "Keep a file",
        Risk::Write,
        "Copy a finished document you wrote with change_file into the person's Files.",
        path,
        keep::keep_file,
    );
    // Only Mercury's own words come back.
    kept.outside = false;
    let commands = ctx.config.commands && Policy::current(ctx.config.root().as_deref()).command().is_ok();
    Ok(if commands { vec![run, write, kept] } else { vec![write, kept] })
}

/// The organisation's rules for what an agent's hands may touch, read again right before the act.
/// The agent's own folder is Mercury's and always open to it.
fn permitted(ctx: &Ctx, command: bool, place: &Path) -> Result<()> {
    let policy = Policy::current(ctx.config.root().as_deref());
    let refuse = |why: guard::policy::Refused| Error::new(403, why.message);
    if command {
        policy.command().map_err(refuse)?;
    }
    let data = database(ctx)?;
    let agents = Path::new(&data).parent().unwrap_or(Path::new(".")).join("agent-folders");
    if agents.canonicalize().is_ok_and(|agents| place.starts_with(agents)) {
        return Ok(());
    }
    policy.folder(place).map_err(refuse)
}

const HERE: &str = "This Mac";

/// The row written before a command or a change. Without it nothing is done.
fn note(ctx: &Ctx, job: &Entry, kind: &str, approved: bool, input: &Value) -> Result<()> {
    let act = Act {
        kind,
        agent: job.text("agentName"),
        model: job.text("model"),
        destination: HERE,
        arguments: Some(input),
        decision: if approved { "approved" } else { "allowed without asking" },
        outcome: "started",
        ..Act::default()
    };
    actions::add(ctx, &act)
}

async fn change_file(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let allowed = ctx.pin.clone();
    let approved = ctx.approved;
    // What was written, until its row is saved.
    let written = Arc::new(Mutex::new(None));
    let kept = written.clone();
    let done = ctx
        .edit(move |ctx, job, _| {
            // Looked at again here, right before the write.
            let change = look::Change::of(ctx, job, &input)?;
            require(allowed.as_deref() == Some(change.pin.as_str()), 409, CHANGED)?;
            permitted(ctx, false, &change.target)?;
            note(ctx, job, "file change", approved, &input)?;
            let copy = keep(&database(ctx)?, change.old.as_deref())?;
            change.write()?;
            *kept.lock().unwrap_or_else(|held| held.into_inner()) =
                Some((change.target.clone(), copy.clone(), change.after.clone()));
            allow::changed(ctx, &change.target)?;
            let fields = json!({
                "job": job.id, "thread": job.text("thread"), "target": change.target, "copy": copy,
                "after": change.after, "status": "done", "at": now(),
            });
            ctx.create("change", fields, "private")?;
            Ok(ToolOutput { text: format!("Saved {}.", change.target.display()), ..ToolOutput::default() })
        })
        .await;
    let unsaved = written.lock().unwrap_or_else(|held| held.into_inner()).take();
    if done.is_err()
        && let Some((target, copy, after)) = unsaved
    {
        look::undo(&target, &copy, &after).map_err(|why| {
            let kept = if copy.is_empty() { String::new() } else { format!(" The old words are in {copy}.") };
            Error::new(500, format!("{} was changed but could not be recorded or put back. {why}{kept}", target.display()))
        })?;
        let _ = std::fs::remove_file(copy);
    }
    done
}

/// Puts the old words aside, out of any command's reach, so that the change can be undone.
fn keep(database: &str, old: Option<&[u8]>) -> Result<String> {
    let Some(old) = old else { return Ok(String::new()) };
    let folder = Path::new(database).parent().unwrap_or(Path::new(".")).join("replaced");
    let file = folder.join(uid());
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&file, old))
        .map_err(|_| Error::new(500, "The old file could not be kept, so nothing was changed."))?;
    Ok(file.display().to_string())
}

/// Puts back what a change replaced, unless the file was changed again since.
fn undo_change(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Target = parse(data)?;
    require(ctx.actor == ctx.config.user, 403, "Files are changed for the person at this computer only.")?;
    let mut change = ctx.own(&p.id, "change")?;
    valid(change.text("status") == "done", "This change was already undone.")?;
    let target = Path::new(change.text("target"));
    let which = json!(change.text("target"));
    let act = Act { kind: "file change", destination: HERE, arguments: Some(&which), decision: "undone", ..Act::default() };
    actions::add(ctx, &act)?;
    let replaced = look::undo(target, change.text("copy"), change.text("after"))?;
    let (path, copy) = (target.to_path_buf(), change.text("copy").to_string());
    change.set("status", "undone");
    if let Err(error) = allow::changed(ctx, &path).and_then(|()| ctx.save(&mut change)) {
        // Not recorded, so the change stays as the record has it.
        look::redo(&path, &replaced, &copy)?;
        return Err(error);
    }
    let _ = std::fs::remove_file(copy);
    Ok(change.view())
}

async fn run_command(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let allowed = ctx.pin.clone();
    let asked = input.clone();
    let approved = ctx.approved;
    let (entry, spec, slot) = ctx
        .edit(move |ctx, job, _| {
            // The last word before a process exists.
            usable(ctx, "run_command")?;
            // Looked at again here, right before the start.
            let command = look::Command::of(ctx, job, &input)?;
            require(allowed.as_deref() == Some(command.pin.as_str()), 409, CHANGED)?;
            permitted(ctx, true, &command.spec.folder)?;
            let slot = process::reserve(&database(ctx)?)?;
            note(ctx, job, "command", approved, &input)?;
            let started = now();
            let fields = json!({
                "job": job.id, "thread": job.text("thread"), "agent": job.text("agent"), "process": slot.key,
                "command": command.shown, "folder": command.spec.folder, "why": command.why, "status": "running",
                "left": false, "started": started, "ends": started + process::LIMIT.as_millis() as i64,
                "exit": null, "output": "",
            });
            let entry = ctx.create("command", fields, "private")?;
            Ok((entry.id, command.spec, slot))
        })
        .await?;
    let (store, workspace, actor) = (ctx.store.clone(), ctx.workspace.clone(), ctx.actor.clone());
    let mut started = match process::start(&spec) {
        Ok(started) => started,
        Err(error) => {
            record(&store, &workspace, &actor, &entry, "failed", None, String::new()).await;
            return Err(error);
        }
    };
    // Stopping the reply before it was told the command goes on stops the command too.
    let guard = slot.stop.clone().drop_guard();
    // What the person chose beyond "once" counts from now, when the command has really started.
    ctx.edit(move |ctx, job, _| {
        let chosen = job.remove("grant");
        // A command that already changed what it was allowed for leaves nothing behind.
        if let Ok(command) = look::command(ctx, job, &asked)
            && chosen["pin"] == command.pin.as_str()
        {
            allow::grant(ctx, job, &command, chosen["lasts"].as_str().unwrap_or(""))?;
        }
        ctx.save(job)
    })
    .await?;
    let (done, ended) = oneshot::channel();
    let id = entry.clone();
    tokio::spawn(async move {
        let end = process::watch(&mut started, &slot, process::LIMIT).await;
        let output = process::tail(&started.output);
        record(&store, &workspace, &actor, &id, end.status(), end.code(), output.clone()).await;
        let _ = done.send((end, output));
    });
    let ended = tokio::time::timeout(SOON, ended).await;
    guard.disarm();
    let text = match ended {
        Ok(Ok((end, output))) => format!("{}\n{output}", end.told()),
        Ok(Err(_)) => return Err(Error::new(500, "The command could not be followed.")),
        Err(_) => "The command is still running. The person can stop it or leave it running. Do not start it \
                   again."
            .into(),
    };
    Ok(ToolOutput { text, ..ToolOutput::default() })
}

async fn record(
    store: &Arc<Store>,
    workspace: &str,
    actor: &str,
    id: &str,
    status: &'static str,
    exit: Option<i32>,
    output: String,
) {
    let (store, workspace, actor, id) = (store.clone(), workspace.to_string(), actor.to_string(), id.to_string());
    let saved = tokio::task::spawn_blocking(move || {
        store.edit(&workspace, &actor, |ctx| {
            let mut command = ctx.own(&id, "command")?;
            command.set("status", status).set("exit", json!(exit)).set("output", output).set("ended", now());
            let end = Act { kind: "command", destination: HERE, outcome: status, ..Act::default() };
            if let Err(error) = actions::add(ctx, &end) {
                tracing::warn!("{error}");
            }
            ctx.save(&mut command)
        })
    })
    .await;
    if !matches!(saved, Ok(Ok(()))) {
        tracing::warn!("how a command ended was not saved");
    }
}

fn database(ctx: &Ctx) -> Result<String> {
    let path = ctx.db.path().filter(|path| !path.is_empty());
    path.map(str::to_owned).ok_or_else(|| Error::new(500, "The workspace has no folder for commands."))
}

/// The folder an agent's commands start in unless it names another.
fn agent_folder(data: &Path, agent: &str) -> std::path::PathBuf {
    data.join("agent-folders").join(agent)
}

fn mine(ctx: &Ctx, data: Value) -> Result<Entry> {
    let p: Target = parse(data)?;
    require(ctx.actor == ctx.config.user, 403, "Commands run for the person at this computer only.")?;
    let command = ctx.own(&p.id, "command")?;
    valid(command.text("status") == "running", "This command has already ended.")?;
    Ok(command)
}

fn stop(ctx: &Ctx, data: Value) -> Result<Value> {
    let mut command = mine(ctx, data)?;
    if !process::stop(command.text("process")) {
        // Nothing here can reach it any more.
        command.set("status", "lost").set("ended", now());
        ctx.save(&mut command)?;
    }
    Ok(command.view())
}

fn leave(ctx: &Ctx, data: Value) -> Result<Value> {
    let mut command = mine(ctx, data)?;
    require(process::leave(command.text("process")), 409, "Mercury can no longer reach this command.")?;
    command.set("left", true).set("ends", Value::Null);
    ctx.save(&mut command)?;
    Ok(command.view())
}

/// Ends what still runs for a person whose account is being removed, and drops the old files kept
/// for them.
pub(crate) fn end_all(db: &Connection, owner: &str) -> Result<()> {
    let column = |sql: &str| -> Result<Vec<String>> {
        let mut statement = db.prepare(sql)?;
        let found = statement.query_map([owner], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(found)
    };
    let running = "SELECT json_extract(data,'$.process') FROM entries WHERE kind='command' AND owner=?1 \
        AND json_extract(data,'$.status')='running'";
    for key in column(running)? {
        process::stop(&key);
    }
    for copy in column("SELECT json_extract(data,'$.copy') FROM entries WHERE kind='change' AND owner=?1")? {
        let _ = std::fs::remove_file(copy);
    }
    Ok(())
}

/// A restored backup may hold rules the person has removed since, and commands that are long gone.
pub(crate) fn forget_restored(db: &Connection) -> Result<()> {
    db.execute_batch(
        "DELETE FROM entries WHERE kind IN ('allowance','change');
         UPDATE entries SET data=json_set(data,'$.status',CASE WHEN json_extract(data,'$.left') THEN 'lost' ELSE 'stopped' END),
           version=version+1
           WHERE kind='command' AND json_extract(data,'$.status')='running';",
    )?;
    Ok(())
}

/// Says what became of commands this process is no longer watching, after a quit for example, and
/// ends those whose record is gone, with its workspace for example.
fn tick(db: &Connection, config: &Arc<Config>, at: i64) -> Result<()> {
    let sql = "SELECT id,workspace,owner FROM entries WHERE kind='command' AND json_extract(data,'$.status')='running'";
    let rows = db
        .prepare_cached(sql)?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut recorded = HashSet::new();
    for (id, workspace, owner) in rows {
        let ctx = Ctx::new(db, &workspace, &owner, config)?;
        let Some(mut command) = ctx.load(&id)? else { continue };
        recorded.insert(command.text("process").to_string());
        if !process::alive(command.text("process")) {
            let status = if command.has("left") { "lost" } else { "stopped" };
            command.set("status", status).set("ended", at);
            ctx.save(&mut command)?;
        }
    }
    let database = db.path().unwrap_or_default();
    for key in process::keys(database).iter().filter(|key| !recorded.contains(*key)) {
        process::stop(key);
    }
    Ok(())
}

fn key() -> String {
    uid()
}
