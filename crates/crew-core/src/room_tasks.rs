//! Person-to-person room tasks. Updates and reminders stay inside the room.

use std::collections::HashSet;
use std::sync::Arc;

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::fields::{Line, Text, parse};
use crate::{Action, Config, Ctx, Entry, Module, Result, agents, allow, now, valid};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Cadence {
    #[default]
    Never,
    Hourly,
    Daily,
    #[serde(rename = "Every three days")]
    ThreeDays,
}

fn delay(cadence: &str) -> i64 {
    match cadence {
        "Hourly" => 3_600_000,
        "Daily" => 86_400_000,
        "Every three days" => 259_200_000,
        _ => 0,
    }
}

fn active(item: &Entry) -> bool {
    ["open", "blocked"].contains(&item.text("state"))
}

/// Whether the task waits for this person: its assignee, or its author while it is blocked.
pub fn pending(item: &Entry, actor: &str) -> bool {
    active(item) && (item.text("assignee") == actor || (item.text("state") == "blocked" && item.owner == actor))
}

fn record(item: &mut Entry, event: &str, actor: &str, note: &str, stamp: i64) {
    let entry = json!({
        "event": event, "by": actor, "at": stamp, "note": note, "assignee": item.get("assignee"),
        "count": item.get("nudges"),
    });
    item.push("events", entry);
    if let Some(extra) = item.items("events").len().checked_sub(100).filter(|extra| *extra > 0) {
        let kept = item.items("events")[extra..].to_vec();
        item.set("events", kept).set("trimmed", true);
    }
    let wait = delay(item.text("cadence"));
    let next = if item.text("state") == "open" && wait > 0 { stamp + wait } else { 0 };
    item.set("next", next);
}

fn participant(ctx: &Ctx, room: &Entry, person: &str) -> Result<()> {
    let here = person == room.owner || room.contains("members", person);
    valid(here && ctx.member(person)?.is_some(), "Choose a person who is still in this room.")
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Add {
    id: Line,
    version: i64,
    assignee: Text<1, 254>,
    title: Text<1, 180>,
    #[serde(default)]
    text: Text<0, 4000>,
    #[serde(default)]
    cadence: Cadence,
}

fn assign(ctx: &Ctx, p: Add) -> Result<Entry> {
    let room = ctx.at(&p.id, "room", p.version)?;
    participant(ctx, &room, &p.assignee)?;
    let thread = agents::main(ctx, &room)?;
    valid(!thread.has("closed"), "Reopen this room first.")?;
    let mut item = Entry {
        id: String::new(),
        workspace: ctx.wid.clone(),
        kind: "roomTask".into(),
        owner: ctx.actor.clone(),
        scope: "room".into(),
        created: 0,
        updated: 0,
        version: 0,
        data: Default::default(),
    };
    item.update(json!({
        "room": room.id, "thread": thread.id, "lead": room.get("lead"), "state": "open", "nudges": 0, "events": [],
        "assignee": p.assignee, "title": p.title, "text": p.text, "cadence": p.cadence,
    }));
    record(&mut item, "Assigned", &ctx.actor, "", now());
    ctx.create("roomTask", Value::Object(item.data), "room")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Operation {
    Progress,
    Block,
    Complete,
    Cancel,
    Reassign,
    Resume,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    id: Line,
    version: i64,
    operation: Operation,
    #[serde(default)]
    assignee: Line,
    #[serde(default)]
    note: Text<0, 2000>,
}

fn update(ctx: &Ctx, p: Update) -> Result<Entry> {
    let mut item = ctx.at(&p.id, "roomTask", p.version)?;
    let room = ctx.get(item.text("room"), "room")?;
    valid(active(&item), "This task is closed.")?;
    let manages = ctx.actor == room.owner || ctx.actor == item.owner;
    let assigned = item.text("assignee") == ctx.actor;
    let reassigning = p.operation == Operation::Reassign;
    valid(reassigning || p.assignee.is_empty(), "Choose Reassign to change the assignee.")?;
    let note = &*p.note;
    let event = match p.operation {
        Operation::Cancel => {
            allow(manages)?;
            item.set("state", "cancelled");
            "Cancelled"
        }
        Operation::Reassign => {
            allow(manages)?;
            participant(ctx, &room, &p.assignee)?;
            valid(&*p.assignee != item.text("assignee"), "Choose another person.")?;
            item.set("assignee", &*p.assignee).set("state", "open").set("nudges", 0);
            "Reassigned"
        }
        operation => {
            allow(assigned)?;
            let open = item.text("state") == "open";
            match operation {
                Operation::Complete => {
                    valid(!note.is_empty(), "Record an outcome to complete the task.")?;
                    item.set("state", "completed");
                    "Completed"
                }
                Operation::Block => {
                    valid(open && !note.is_empty(), "Explain what is blocking this open task.")?;
                    item.set("state", "blocked");
                    "Blocked"
                }
                Operation::Resume => {
                    valid(item.text("state") == "blocked", "Only a blocked task can resume.")?;
                    item.set("state", "open").set("nudges", 0);
                    "Resumed"
                }
                _ => {
                    valid(open && !note.is_empty(), "Add a progress note to an open task.")?;
                    item.set("nudges", 0);
                    "Progress"
                }
            }
        }
    };
    record(&mut item, event, &ctx.actor, note, now());
    ctx.save(&mut item)?;
    Ok(item)
}

/// A task a plan gives a person. It is followed up once a day until it is done.
pub(crate) fn give(ctx: &Ctx, room: &str, assignee: &str, title: &str, text: &str) -> Result<Entry> {
    let version = ctx.get(room, "room")?.version;
    let task = json!({"id": room, "version": version, "assignee": assignee, "title": title, "text": text,
        "cadence": "Daily"});
    assign(ctx, parse(task)?)
}

/// The work of a task was shown to be done on its card.
pub(crate) fn complete(ctx: &Ctx, id: &str, by: &str, note: &str) -> Result<()> {
    if let Some(mut task) = ctx.load(id)?.filter(active) {
        task.set("state", "completed");
        record(&mut task, "Completed", by, note, now());
        ctx.save(&mut task)?;
    }
    Ok(())
}

/// The check of a task's card sent the work back: the task is open again, with the reason.
pub(crate) fn came_back(ctx: &Ctx, id: &str, why: &str) -> Result<()> {
    if let Some(mut task) = ctx.load(id)?.filter(|task| task.text("state") != "cancelled") {
        task.set("state", "open");
        record(&mut task, "Came back", "", why, now());
        ctx.save(&mut task)?;
    }
    Ok(())
}

/// Closes one open task, because what it belonged to stopped.
pub(crate) fn close(ctx: &Ctx, id: &str, why: &str) -> Result<()> {
    if let Some(mut task) = ctx.load(id)?.filter(active) {
        task.set("state", "cancelled");
        record(&mut task, "Cancelled", "", why, now());
        ctx.save(&mut task)?;
    }
    Ok(())
}

/// Closes open tasks that involve people who are leaving the room. Call it while the departing
/// member can still read the room.
pub fn retire(ctx: &Ctx, room: &Entry, leaving: &HashSet<String>) -> Result<()> {
    if leaving.is_empty() {
        return Ok(());
    }
    for mut task in ctx.all("roomTask")? {
        let involved = leaving.contains(task.text("assignee")) || leaving.contains(&task.owner);
        if task.text("room") != room.id || !active(&task) || !involved {
            continue;
        }
        task.set("state", "cancelled");
        record(&mut task, "Cancelled", "", "A participant left this room.", now());
        ctx.save(&mut task)?;
    }
    Ok(())
}

/// Follow up on tasks without an update. Catches up once per task, however long the computer slept.
fn due(db: &Connection, config: &Arc<Config>, stamp: i64) -> Result<()> {
    let rows = db
        .prepare_cached(
            "SELECT e.workspace,e.id,e.owner FROM entries e JOIN members m ON m.workspace=e.workspace \
             AND m.address=e.owner WHERE e.kind='roomTask' AND json_extract(e.data,'$.next') BETWEEN 1 AND ? \
             ORDER BY e.rowid LIMIT 100",
        )?
        .query_map(params![stamp], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (workspace, id, author) in rows {
        let ctx = Ctx::new(db, &workspace, &author, config)?;
        let Some(mut item) = ctx.load(&id)? else { continue };
        if !ctx.visible(&item)? || item.text("state") != "open" {
            continue;
        }
        let room = ctx.get(item.text("room"), "room")?;
        let assignee = item.text("assignee").to_string();
        if participant(&ctx, &room, &assignee).is_err() {
            retire(&ctx, &room, &HashSet::from([assignee]))?;
            continue;
        }
        let nudges = item.int("nudges") + 1;
        item.set("nudges", nudges);
        record(&mut item, "Follow-up", "", "", stamp);
        if nudges >= 3 {
            item.set("state", "blocked");
            record(&mut item, "Blocked", "", "No update after three follow-ups.", stamp);
        }
        ctx.save(&mut item)?;
    }
    Ok(())
}

fn needs(ctx: &Ctx, item: &Entry) -> Result<Option<String>> {
    let waits = item.kind == "roomTask" && pending(item, &ctx.actor);
    Ok(waits.then(|| format!("Room task · {}", item.text("title"))))
}

pub static MODULE: Module = Module {
    name: "room_tasks",
    actions: &[
        Action {
            name: "room.assign",
            run: |c, v| {
                let task = assign(c, parse(v)?)?;
                crate::board::for_task(c, &task)?;
                Ok(task.view())
            },
        },
        Action { name: "room.task", run: |c, v| Ok(update(c, parse(v)?)?.view()) },
    ],
    tick: Some(due),
    needs: Some(needs),
    ..Module::NONE
};
