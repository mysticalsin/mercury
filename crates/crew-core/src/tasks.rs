//! One list of tasks, wherever each is written: a task file, a checkbox of a note, an action of a
//! meeting, or a to-do in the database. Nothing is copied from one to another. A tick, a move or a
//! day is written back to the place the task came from.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use workspace_core::{FormatError, TaskEdit, WorkspaceVault};

use crate::fields::{Line, parse};
use crate::{Action, Ctx, Error, Module, Result, execute, require, valid};

pub static MODULE: Module = Module {
    name: "tasks",
    actions: &[
        Action { name: "tasks.list", run: |c, _| Ok(json!({"tasks": all(c)?})) },
        Action { name: "tasks.set", run: |c, v| set(c, parse(v)?) },
    ],
    ..Module::NONE
};

/// A ticked box or action is listed for this long, so that a tick can be taken back.
const RECENT_DAYS: i64 = 14;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Task {
    /// `task:`, `note:`, `meeting:` or `todo:`, then where it is.
    pub key: String,
    pub from: &'static str,
    pub title: String,
    pub done: bool,
    /// `todo`, `in-progress` or `done`.
    pub status: String,
    /// `YYYY-MM-DD`, or empty.
    pub due: String,
    /// Empty means the person's own.
    pub owner: String,
    /// `low` to `urgent` for a task of the Tasks page, empty for a line written elsewhere.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub priority: String,
    /// Where it comes from: the store and id that open it, and its name.
    pub store: &'static str,
    pub source: String,
    pub source_title: String,
    pub version: String,
    /// Cannot be ticked: a promise made to the person ends with a follow up.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
    /// The note or meeting that says it, and its words there.
    #[serde(skip)]
    pub written: Option<(String, String)>,
    /// A meeting's action that names nobody.
    #[serde(skip)]
    pub unowned: bool,
}

/// Whether the person's own name is meant.
pub(crate) fn mine(ctx: &Ctx, name: &str) -> bool {
    let name = name.trim().to_lowercase();
    let own = ctx.name.to_lowercase();
    ["", "you", "me", "us", "we"].contains(&name.as_str()) || name == own || own.split_whitespace().next() == Some(&name)
}

pub(crate) fn all(ctx: &Ctx) -> Result<Vec<Task>> {
    let mut out = Vec::new();
    if let Some(vault) = ctx.config.notes_of(&ctx.actor).filter(|v| v.present().is_ok()) {
        from_files(ctx, &vault, &mut out);
    }
    for item in ctx.all("todo")? {
        let state = item.text("state");
        if item.owner != ctx.actor || ["dismissed", "not-promise"].contains(&state) {
            continue;
        }
        let done = state == "done";
        out.push(Task {
            key: format!("todo:{}", item.id),
            from: "todo",
            title: item.text("title").into(),
            done,
            status: if done { "done" } else if state == "delegated" { "in-progress" } else { "todo" }.into(),
            due: item.text("due").into(),
            owner: if item.text("type") == "theirs" { "Somebody else".into() } else { String::new() },
            priority: String::new(),
            store: "todo",
            source: item.id.clone(),
            source_title: match item.text("type") {
                "todo" => "To-do",
                "mine" => "Your promise",
                _ => "Promise to you",
            }
            .into(),
            version: item.version.to_string(),
            fixed: item.text("type") == "theirs",
            written: None,
            unowned: false,
        });
    }
    Ok(out)
}

fn from_files(ctx: &Ctx, vault: &WorkspaceVault, out: &mut Vec<Task>) {
    let since = (chrono::Utc::now() - chrono::Duration::days(RECENT_DAYS)).to_rfc3339();
    let recent = |updated: &str| updated >= since.as_str();
    let owner = |name: Option<String>| name.filter(|n| !mine(ctx, n)).unwrap_or_default();
    let mut actions = vault.filed_actions();
    for task in vault.load_tasks().into_iter().filter(|t| t.status != "cancelled") {
        out.push(Task {
            written: actions.remove(&task.id),
            unowned: false,
            fixed: false,
            key: format!("task:{}", task.id),
            from: "task",
            title: task.title.clone(),
            done: task.status == "done",
            status: task.status,
            due: task.due.unwrap_or_default(),
            owner: owner(task.assignee),
            priority: task.priority,
            store: "task",
            source: task.id,
            source_title: task.source.unwrap_or_else(|| "Tasks".into()).replace(['[', ']'], ""),
            version: task.version.to_string(),
        });
    }
    for found in vault.note_boxes().into_iter().filter(|b| !b.done || recent(&b.updated)) {
        out.push(Task {
            written: Some((found.note.clone(), found.text.clone())),
            unowned: false,
            fixed: false,
            key: format!("note:{}:{}", found.note, found.place),
            from: "note",
            title: found.text,
            done: found.done,
            status: if found.done { "done" } else { "todo" }.into(),
            due: found.due.unwrap_or_default(),
            owner: String::new(),
            priority: String::new(),
            store: "note",
            source: found.note,
            source_title: found.title,
            version: found.version,
        });
    }
    for found in vault.loose_actions().into_iter().filter(|a| !a.done || recent(&a.updated)) {
        out.push(Task {
            written: Some((found.meeting.clone(), found.text.clone())),
            unowned: found.owner.is_none(),
            fixed: false,
            key: format!("meeting:{}:{}", found.meeting, found.place),
            from: "meeting",
            title: found.text,
            done: found.done,
            status: if found.done { "done" } else { "todo" }.into(),
            due: found.due.unwrap_or_default(),
            owner: owner(found.owner),
            priority: String::new(),
            store: "meeting",
            source: found.meeting,
            source_title: found.title,
            version: found.version,
        });
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Set {
    key: Line,
    /// The version of the note, meeting, task or to-do the person was looking at.
    version: Line,
    #[serde(default)]
    status: Option<Line>,
    /// An empty day takes the day away.
    #[serde(default)]
    due: Option<Line>,
    /// The time zone of this window, for a to-do.
    #[serde(default)]
    zone: Option<Line>,
}

fn refused(error: FormatError) -> Error {
    let status = match error {
        FormatError::Conflict(_) => 409,
        FormatError::NotFound(_) => 404,
        _ => 422,
    };
    Error::new(status, error.to_string())
}

fn set(ctx: &Ctx, p: Set) -> Result<Value> {
    let (kind, rest) = p.key.split_once(':').unwrap_or_default();
    let status = p.status.as_deref();
    valid(status.is_some_and(|s| ["todo", "in-progress", "done"].contains(&s)) || status.is_none() && p.due.is_some(),
        "Choose to do, in progress, done, or a day.")?;
    // A date field reports each year on the way to the one being typed.
    valid(p.due.as_deref().is_none_or(|d| d.is_empty() || d >= "1970"), "Write the whole year.")?;
    if kind == "todo" {
        return todo(ctx, rest, &p);
    }
    let vault = ctx.config.notes_of(&ctx.actor).filter(|v| v.present().is_ok());
    let vault = vault.ok_or_else(|| Error::new(404, "Your notes folder is not open."))?;
    let due = p.due.as_deref();
    if kind == "task" {
        let edit = TaskEdit {
            id: Some(rest.into()),
            version: Some(p.version.to_string()),
            status: status.map(str::to_string),
            due: due.map(str::to_string),
            ..TaskEdit::default()
        };
        vault.save_task(edit).map_err(refused)?;
    } else {
        let (id, place) = rest.rsplit_once(':').unwrap_or_default();
        let place: usize = place.parse().map_err(|_| Error::new(404, "This task is gone."))?;
        valid(status != Some("in-progress"), "A checkbox is either ticked or not.")?;
        let done = status.map(|s| s == "done");
        match kind {
            "note" => drop(vault.set_note_box(id, place, &p.version, done, due).map_err(refused)?),
            "meeting" => drop(vault.set_action(id, place, &p.version, done, due).map_err(refused)?),
            _ => require(false, 404, "This task is gone.")?,
        }
    }
    ctx.touch()?;
    Ok(Value::Null)
}

/// A to-do changes through its own operations, so their rules hold here too.
fn todo(ctx: &Ctx, id: &str, p: &Set) -> Result<Value> {
    let version: i64 = p.version.parse().map_err(|_| Error::new(422, "Check the version."))?;
    let item = ctx.own_at(id, "todo", version)?;
    let zone = p.zone.as_deref().unwrap_or("UTC");
    let mut version = item.version;
    if let Some(due) = p.due.as_deref() {
        let data = json!({"id": id, "version": version, "title": item.text("title"), "text": item.text("text"),
            "due": due, "zone": zone});
        version = execute(ctx, "todo.edit", data)?["version"].as_i64().unwrap_or(version);
    }
    let choice = match p.status.as_deref() {
        Some("done") => "done",
        Some("todo") if item.text("state") == "done" => "restore",
        Some("in-progress") => return Err(Error::new(422, "A to-do is in progress while Mercury works on it.")),
        _ => return Ok(Value::Null),
    };
    execute(ctx, "todo.decide", json!({"id": id, "version": version, "choice": choice, "zone": zone}))?;
    Ok(Value::Null)
}
