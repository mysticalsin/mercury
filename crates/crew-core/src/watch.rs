//! The cheap look for something new. A schedule and a sleeping run name their sources, and a
//! fingerprint of each is compared with the one before. It never asks a model and changes nothing
//! outside Mercury.

use std::sync::Arc;

use ring::digest::{SHA256, digest};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::{self, Act};
use crate::module::{Errand, Memory, Module};
use crate::{Config, Ctx, Entry, Result, Store, brain, company_limits, require, schedules, sleeping, valid, web};

pub static MODULE: Module = Module { name: "watch", errand: Some(errand), ..Module::NONE };

/// A watched page is read again after this long.
const AGAIN: i64 = 15 * 60_000;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Source {
    /// A page of a site this computer may read.
    Page { address: String },
    /// A connected folder.
    Folder { id: String },
    /// One file or page of the workspace.
    File { id: String },
    /// Approved knowledge the agent may use.
    Knowledge,
    /// The person's own notes. Locked ones are never read.
    Notes,
}

/// Refuses a list that cannot be looked at.
pub(crate) fn check(ctx: &Ctx, sources: &[Source], in_room: bool) -> Result<()> {
    valid(!sources.is_empty(), "Choose what to look at before each run.")?;
    valid(sources.len() <= 6, "Choose up to six things to look at.")?;
    for source in sources {
        match source {
            Source::Page { address } => drop(web::checked_origin(ctx.config, address)?),
            Source::Folder { id } => drop(ctx.own(id, "folder")?),
            Source::File { id } => drop(ctx.get(id, "artifact")?),
            Source::Knowledge => {}
            Source::Notes => {
                let own = !in_room && ctx.config.notes_of(&ctx.actor).is_some();
                valid(own, "Your notes can only be looked at for your own schedules.")?;
            }
        }
    }
    Ok(())
}

pub(crate) fn print(parts: &[String]) -> String {
    let joined = parts.join("\n");
    digest(&SHA256, joined.as_bytes()).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The fingerprint of a source that the database holds. `None` when it cannot be told.
pub(crate) fn stored(ctx: &Ctx, source: &Source, agent: &str, room: Option<&Entry>) -> Result<Option<String>> {
    Ok(match source {
        Source::Folder { id } => ctx
            .load(id)?
            .filter(|folder| folder.kind == "folder" && !folder.has("paused") && !folder.has("issue"))
            .map(|folder| print(&[folder.get("manifest").to_string()])),
        Source::File { id } => match ctx.load(id)? {
            // What the person may no longer open tells them nothing, not even that it changed.
            Some(file) if file.kind == "artifact" && ctx.visible(&file)? => Some(format!("{id}:{}", file.version)),
            _ => None,
        },
        Source::Knowledge => {
            let mut known = Vec::new();
            for item in ctx.all("knowledge")? {
                if item.text("state") == "approved" && brain::permitted(ctx, &item, agent, room)? {
                    known.push(format!("{}:{}", item.id, item.version));
                }
            }
            known.sort();
            Some(print(&known))
        }
        Source::Page { .. } | Source::Notes => None,
    })
}

#[derive(Clone)]
enum Waiting {
    Schedule(i64),
    Sleeper,
}

struct Task {
    workspace: String,
    actor: String,
    id: String,
    waiting: Waiting,
    sources: Vec<Source>,
    /// What the database already told, in the order of `sources`.
    known: Vec<Option<String>>,
}

fn notes(config: &Config, person: &str) -> Option<String> {
    let vault = config.notes_of(person)?.for_assistants();
    let mut notes: Vec<String> =
        vault.load_notes().into_iter().map(|note| print(&[note.id, note.title, note.body])).collect();
    notes.sort();
    Some(print(&notes))
}

/// Reads what is outside the database. The answer is the fingerprint of everything, or nothing.
async fn gather(store: Arc<Store>, actor: String, sources: Vec<Source>, known: Vec<Option<String>>) -> Result<Value> {
    let mut parts = Vec::new();
    for (source, known) in sources.into_iter().zip(known) {
        let part = match source {
            Source::Page { address } => {
                // Written down before anything leaves this computer.
                let outcome = web::outcome_before(&store.config, &address);
                let act = Act { kind: "web read", destination: &address, outcome, ..Act::default() };
                store.write(|db| actions::append(db, &actor, &act))?;
                let page = web::fetch(&store.config, &address).await.ok();
                page.map(|page| print(&[page.title, page.text]))
            }
            Source::Notes => {
                let (config, person) = (store.config.clone(), actor.clone());
                tokio::task::spawn_blocking(move || notes(&config, &person)).await.ok().flatten()
            }
            _ => known,
        };
        let Some(part) = part else { return Ok(Value::Null) };
        parts.push(part);
    }
    Ok(json!(print(&parts)))
}

/// The next schedule that waits for its look, or else the next watched page that is due.
fn select(db: &Connection, config: &Arc<Config>, stamp: i64) -> Result<Option<Task>> {
    let found = |sql: &str, at: i64| {
        db.query_row(sql, params![at], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
            .optional()
    };
    // While the owner of a server has all agents stopped, nothing is looked at, so nothing is sent.
    if company_limits::read(db, config)?.stopped {
        return Ok(None);
    }
    // An owner who is no longer a member has nothing looked at.
    const SCHEDULE: &str = "SELECT e.id,e.workspace,e.owner FROM entries e JOIN members m \
        ON m.workspace=e.workspace AND m.address=e.owner WHERE e.kind='schedule' \
        AND json_extract(e.data,'$.looking')>?1 ORDER BY json_extract(e.data,'$.looking') LIMIT 1";
    const SLEEPER: &str = "SELECT e.id,e.workspace,e.owner FROM entries e JOIN members m \
        ON m.workspace=e.workspace AND m.address=e.owner WHERE e.kind='job' \
        AND json_extract(e.data,'$.status')='waiting' AND json_extract(e.data,'$.wait')='sleep' \
        AND json_extract(e.data,'$.sleep.on')='page' AND json_extract(e.data,'$.sleep.checked')<=?1 \
        ORDER BY json_extract(e.data,'$.sleep.checked') LIMIT 1";
    if let Some((id, workspace, actor)) = found(SCHEDULE, 0)? {
        let ctx = Ctx::new(db, &workspace, &actor, config)?;
        let item = ctx.own(&id, "schedule")?;
        let room = ctx.load(item.text("room"))?;
        let sources: Vec<Source> = serde_json::from_value(item.get("sources").clone())?;
        let known = sources
            .iter()
            .map(|source| stored(&ctx, source, item.text("agent"), room.as_ref()))
            .collect::<Result<_>>()?;
        let waiting = Waiting::Schedule(item.int("looking"));
        return Ok(Some(Task { workspace, actor, id, waiting, sources, known }));
    }
    let Some((id, workspace, actor)) = found(SLEEPER, stamp - AGAIN)? else { return Ok(None) };
    let ctx = Ctx::new(db, &workspace, &actor, config)?;
    let job = ctx.own(&id, "job")?;
    let address = job.get("sleep")["target"].as_str().unwrap_or("").to_string();
    let (sources, known) = (vec![Source::Page { address }], vec![None]);
    Ok(Some(Task { workspace, actor, id, waiting: Waiting::Sleeper, sources, known }))
}

/// A schedule that watches a file its owner may no longer open is stopped with this, not run.
fn may_still_see(ctx: &Ctx, schedule: &Entry) -> Result<()> {
    let sources: Vec<Source> = serde_json::from_value(schedule.get("sources").clone())?;
    for source in sources {
        if let Source::File { id } = source
            && let Some(file) = ctx.load(&id)?
        {
            let why = "This watched a file that you can no longer open, so it stopped. Choose what it looks \
                       at, then switch it on again.";
            require(ctx.visible(&file)?, 403, why)?;
        }
    }
    Ok(())
}

fn apply(ctx: &Ctx, id: &str, waiting: &Waiting, found: Option<String>, stamp: i64) -> Result<()> {
    match waiting {
        Waiting::Schedule(looking) => {
            let mut item = ctx.own(id, "schedule")?;
            if item.int("looking") != *looking {
                return Ok(());
            }
            item.set("looking", 0);
            // Paused while the look was under way.
            if item.has("enabled") {
                may_still_see(ctx, &item)?;
                schedules::looked(ctx, &mut item, *looking, found)?;
            }
            ctx.save(&mut item)
        }
        Waiting::Sleeper => sleeping::page(ctx, id, found, stamp),
    }
}

fn errand(store: &Arc<Store>, db: &Connection, stamp: i64, _: &mut Memory) -> Result<Option<Errand>> {
    let Some(task) = select(db, &store.config, stamp)? else { return Ok(None) };
    let Task { workspace, actor, id, waiting, sources, known } = task;
    let work = Box::pin(gather(store.clone(), actor.clone(), sources, known));
    Ok(Some(Errand {
        work,
        done: Box::new(move |db, config, stamp, _, result| {
            let ctx = Ctx::new(db, &workspace, &actor, config)?;
            // A look that failed or ran out of time could not tell, so the run goes ahead.
            let found = result.ok().and_then(|value| value.as_str().map(str::to_owned));
            db.execute_batch("SAVEPOINT looked")?;
            if let Err(error) = apply(&ctx, &id, &waiting, found, stamp) {
                db.execute_batch("ROLLBACK TO looked")?;
                if matches!(waiting, Waiting::Schedule(_)) {
                    schedules::stop_with(db, &workspace, &id, &error.message)?;
                }
            }
            db.execute_batch("RELEASE looked")?;
            Ok(())
        }),
    }))
}
