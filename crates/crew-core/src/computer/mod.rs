//! An agent's own hands on this computer: running a command (a script, git, anything) and changing
//! a file. Off unless the person ticks "Computer" for the agent. Every call is looked at first, so
//! that the person sees what, where and why, and a yes holds for exactly that.

mod allow;
mod folder;
mod keep;
mod look;
mod place;
mod process;

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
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
        Action { name: "agent.folder", run: folder_files },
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
        && ctx.config.at_desk(&ctx.actor)
        && !job.has("room")
        && !job.has("pageTarget")
        && job.scope == "private";
    let mut offered: Vec<Tool> = folder::tool(ctx, agent, job)?.into_iter().collect();
    if !own || !agent.contains("tools", "Computer") {
        return Ok(offered);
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
    if commands {
        offered.push(run);
    }
    offered.push(write);
    offered.push(kept);
    Ok(offered)
}

/// The organization's rules for what an agent's hands may touch, read again right before the act.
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

/// Changes this process is writing right now. Any other row left as "writing" is settled.
static WRITING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

fn writing() -> std::sync::MutexGuard<'static, HashSet<String>> {
    WRITING.lock().unwrap_or_else(|held| held.into_inner())
}

struct Writing(String);

impl Drop for Writing {
    fn drop(&mut self) {
        writing().remove(&self.0);
    }
}

/// The row about the change is saved before the file is touched, so that a changed file is never
/// without one, and marked done once the file is written.
async fn change_file(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let allowed = ctx.pin.clone();
    let approved = ctx.approved;
    let (pin, asked) = (allowed.clone(), input.clone());
    let row = ctx
        .announce(move |ctx, job, _| {
            let change = look::Change::of(ctx, job, &asked)?;
            require(pin.as_deref() == Some(change.pin.as_str()), 409, CHANGED)?;
            permitted(ctx, false, &change.target)?;
            note(ctx, job, "file change", approved, &asked)?;
            let copy = keep(&database(ctx)?, change.old.as_deref())?;
            allow::changed(ctx, &change.target)?;
            let fields = json!({
                "job": job.id, "thread": job.text("thread"), "target": change.target, "copy": copy,
                "after": change.after, "status": "writing", "at": now(),
            });
            let row = ctx.create("change", fields, "private")?;
            writing().insert(row.id.clone());
            Ok(Writing(row.id))
        })
        .await?;
    // What was written, until its row says so.
    let written = Arc::new(Mutex::new(None));
    let kept = written.clone();
    let id = row.0.clone();
    let done = ctx
        .edit(move |ctx, job, _| {
            // Looked at again here, right before the write.
            let change = look::Change::of(ctx, job, &input)?;
            require(allowed.as_deref() == Some(change.pin.as_str()), 409, CHANGED)?;
            permitted(ctx, false, &change.target)?;
            let mut row = ctx.own(&id, "change")?;
            change.write()?;
            *kept.lock().unwrap_or_else(|held| held.into_inner()) =
                Some((change.target.clone(), row.text("copy").to_string(), change.after.clone()));
            row.set("status", "done");
            ctx.save(&mut row)?;
            Ok(ToolOutput { text: format!("Saved {}.", change.target.display()), ..ToolOutput::default() })
        })
        .await;
    if done.is_ok() {
        return done;
    }
    let unsaved = written.lock().unwrap_or_else(|held| held.into_inner()).take();
    let stuck = unsaved.and_then(|(target, copy, after)| {
        let why = look::undo(&target, &copy, &after).err()?;
        let kept = if copy.is_empty() { String::new() } else { format!(" The old words are in {copy}.") };
        let told = format!("{} was changed but could not be recorded or put back. {why}{kept}", target.display());
        Some(Error::new(500, told))
    });
    let (store, workspace, actor) = (ctx.store.clone(), ctx.workspace.clone(), ctx.actor.clone());
    let (id, changed) = (row.0.clone(), stuck.is_some());
    let dropped = tokio::task::spawn_blocking(move || {
        store.edit(&workspace, &actor, |ctx| {
            let row = ctx.own(&id, "change")?;
            if changed {
                return settle(ctx, row);
            }
            ctx.delete(&row)?;
            actions::add(ctx, &Act { kind: "file change", destination: HERE, outcome: "not made", ..Act::default() })
        })
    })
    .await;
    if !matches!(dropped, Ok(Ok(()))) {
        // The next tick settles it.
        tracing::warn!("a file change that was not made is still on record");
    }
    stuck.map_or(done, Err)
}

/// Says what became of a change that was cut off. A file that still holds what it held before was
/// not changed. Anything else keeps its row, and with it the old words.
fn settle(ctx: &Ctx, mut row: Entry) -> Result<()> {
    if look::untouched(Path::new(row.text("target")), row.text("copy")) {
        return ctx.delete(&row);
    }
    row.set("status", "done");
    ctx.save(&mut row)?;
    // The run did change something, whatever became of it.
    if let Some(mut job) = ctx.load(row.text("job"))?.filter(|job| !job.has("acted")) {
        job.set("acted", true);
        ctx.save(&mut job)?;
    }
    Ok(())
}

/// Puts the old words aside, out of any command's reach, so that the change can be undone. Only the
/// person can read them.
fn keep(database: &str, old: Option<&[u8]>) -> Result<String> {
    let Some(old) = old else { return Ok(String::new()) };
    let folder = replaced(database);
    let file = folder.join(uid());
    let mut new = std::fs::OpenOptions::new();
    new.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
    std::fs::create_dir_all(&folder)
        .and_then(|()| new.open(&file)?.write_all(old))
        .map_err(|_| Error::new(500, "The old file could not be kept, so nothing was changed."))?;
    Ok(file.display().to_string())
}

fn replaced(database: &str) -> std::path::PathBuf {
    Path::new(database).parent().unwrap_or(Path::new(".")).join("replaced")
}

/// Puts back what a change replaced, unless the file was changed again since. Asking twice is safe:
/// a file that is already as it was is only recorded as put back.
fn undo_change(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Target = parse(data)?;
    require(ctx.config.at_desk(&ctx.actor), 403, "Files are changed for the person at this computer only.")?;
    let mut change = ctx.own(&p.id, "change")?;
    valid(change.text("status") == "done", "This change was already undone.")?;
    let target = Path::new(change.text("target"));
    let which = json!(change.text("target"));
    let act = Act { kind: "file change", destination: HERE, arguments: Some(&which), decision: "undone", ..Act::default() };
    actions::add(ctx, &act)?;
    let replaced = look::undo(target, change.text("copy"), change.text("after"))?;
    let (path, copy) = (target.to_path_buf(), change.text("copy").to_string());
    // The old copy stays until a sweep sees this row saved as undone.
    change.set("status", "undone");
    if let Err(error) = allow::changed(ctx, &path).and_then(|()| ctx.save(&mut change)) {
        // Not recorded, so the change stays as the record has it.
        if let Some(replaced) = replaced {
            look::redo(&path, &replaced, &copy)?;
        }
        return Err(error);
    }
    Ok(change.view())
}

/// Ids, workspaces and owners of the rows a query finds.
fn rows(db: &Connection, sql: &str) -> Result<Vec<(String, String, String)>> {
    let mut statement = db.prepare_cached(sql)?;
    let found = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

/// How often old copies are looked over, after the first tick of a start.
const SWEEP: i64 = 60 * 60 * 1000;
static SWEPT: LazyLock<Mutex<HashMap<String, i64>>> = LazyLock::new(Mutex::default);

/// Removes changes older than the person keeps their record, and every old copy that no change
/// still needs.
fn sweep(db: &Connection, config: &Arc<Config>, at: i64) -> Result<()> {
    let database = db.path().unwrap_or_default();
    if database.is_empty() {
        return Ok(());
    }
    {
        let mut swept = SWEPT.lock().unwrap_or_else(|held| held.into_inner());
        if swept.get(database).is_some_and(|last| at - last < SWEEP) {
            return Ok(());
        }
        swept.insert(database.into(), at);
    }
    for (id, workspace, owner) in rows(db, "SELECT id,workspace,owner FROM entries WHERE kind='change'")? {
        let days = actions::days(db, &owner)?;
        let Ok(ctx) = Ctx::new(db, &workspace, &owner, config) else { continue };
        let Some(change) = ctx.load(&id)? else { continue };
        if days > 0 && change.int("at") < at - days * actions::DAY && !writing().contains(&id) {
            ctx.delete(&change)?;
        }
    }
    let needed: HashSet<String> = db
        .prepare_cached(
            "SELECT json_extract(data,'$.copy') FROM entries WHERE kind='change' \
             AND json_extract(data,'$.status')!='undone'",
        )?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<_>>()?;
    let names: HashSet<_> = needed.iter().filter_map(|copy| Path::new(copy).file_name()).collect();
    for file in std::fs::read_dir(replaced(database)).into_iter().flatten().flatten() {
        if !names.contains(file.file_name().as_os_str()) {
            let _ = std::fs::remove_file(file.path());
            continue;
        }
        // Copies kept by an earlier version were readable by others.
        #[cfg(unix)]
        let _ = std::fs::set_permissions(file.path(), std::os::unix::fs::PermissionsExt::from_mode(0o600));
    }
    Ok(())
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
    // What the person chose beyond "once" counts only once the command is known to have worked.
    let chosen = ctx.edit(move |ctx, job, _| {
        let chosen = job.remove("grant");
        ctx.save(job)?;
        Ok(chosen)
    })
    .await?;
    let (done, ended) = oneshot::channel();
    let (id, job) = (entry.clone(), ctx.job.clone());
    tokio::spawn(async move {
        let end = process::watch(&mut started, &slot, process::LIMIT).await;
        let output = process::tail(&started.output);
        record(&store, &workspace, &actor, &id, end.status(), end.code(), output.clone()).await;
        // A command that failed, or whose end was not seen, leaves no standing yes behind.
        if matches!(end, process::End::Exit(Some(0))) && !chosen.is_null() {
            keep_yes(&store, &workspace, &actor, job, asked, chosen).await;
        }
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

/// Keeps the standing yes for a command that worked, unless it changed what it was allowed for.
async fn keep_yes(store: &Arc<Store>, workspace: &str, actor: &str, job: String, asked: Value, chosen: Value) {
    let (store, workspace, actor) = (store.clone(), workspace.to_string(), actor.to_string());
    let kept = tokio::task::spawn_blocking(move || {
        store.edit(&workspace, &actor, |ctx| {
            let job = ctx.own(&job, "job")?;
            if let Ok(command) = look::command(ctx, &job, &asked)
                && chosen["pin"] == command.pin.as_str()
            {
                allow::grant(ctx, &job, &command, chosen["lasts"].as_str().unwrap_or(""))?;
            }
            Ok(())
        })
    })
    .await;
    if !matches!(kept, Ok(Ok(()))) {
        tracing::warn!("a standing yes was not kept");
    }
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

/// The files an agent saved in its own folder, for the person at this computer.
fn folder_files(ctx: &Ctx, data: Value) -> Result<Value> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Asked {
        agent: String,
    }
    let p: Asked = parse(data)?;
    require(ctx.config.at_desk(&ctx.actor), 403, "This folder is on another person’s computer.")?;
    let agent = ctx.get(&p.agent, "agent")?;
    require(agent.owner == ctx.actor, 403, "Only the owner of this agent can see its folder.")?;
    let folder = agent_folder(Path::new(&database(ctx)?).parent().unwrap_or(Path::new(".")), &agent.id);
    let (mut files, mut waiting, mut seen, mut more) = (Vec::new(), vec![folder.clone()], 0, false);
    while let Some(next) = waiting.pop() {
        for entry in std::fs::read_dir(next).into_iter().flatten().flatten() {
            seen += 1;
            if seen > 1000 || files.len() >= 200 {
                (more, waiting) = (true, vec![]);
                break;
            }
            // A link is neither followed nor listed.
            let Ok(kind) = entry.file_type() else { continue };
            if crate::folder_io::hidden(&entry.file_name().to_string_lossy()) {
                continue;
            }
            if kind.is_dir() {
                waiting.push(entry.path());
            } else if kind.is_file() {
                let path = entry.path();
                let name = path.strip_prefix(&folder).unwrap_or(&path).to_string_lossy().into_owned();
                let meta = entry.metadata().ok();
                let modified = meta.as_ref().and_then(|m| m.modified().ok());
                let modified = modified.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
                files.push(json!({"name": name, "path": path, "size": meta.map_or(0, |m| m.len()),
                    "updated": modified.map_or(0, |t| t.as_millis() as i64)}));
            }
        }
    }
    files.sort_by_key(|file| std::cmp::Reverse(file["updated"].as_i64()));
    Ok(json!({"files": files, "more": more}))
}

fn mine(ctx: &Ctx, data: Value) -> Result<Entry> {
    let p: Target = parse(data)?;
    require(ctx.config.at_desk(&ctx.actor), 403, "Commands run for the person at this computer only.")?;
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
/// ends those whose record is gone, with its workspace for example. File changes that were cut off
/// are settled, and old copies swept.
fn tick(db: &Connection, config: &Arc<Config>, at: i64) -> Result<()> {
    let cut_off = "SELECT id,workspace,owner FROM entries WHERE kind='change' AND json_extract(data,'$.status')='writing'";
    for (id, workspace, owner) in rows(db, cut_off)? {
        if writing().contains(&id) {
            continue;
        }
        let Ok(ctx) = Ctx::new(db, &workspace, &owner, config) else { continue };
        if let Some(row) = ctx.load(&id)? {
            settle(&ctx, row)?;
        }
    }
    sweep(db, config, at)?;
    let sql = "SELECT id,workspace,owner FROM entries WHERE kind='command' AND json_extract(data,'$.status')='running'";
    let mut recorded = HashSet::new();
    for (id, workspace, owner) in rows(db, sql)? {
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
