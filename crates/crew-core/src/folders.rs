//! Personal Brain folders and optional schedule triggers. Nothing here writes to disk.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::fields::{Line, Text, Version, Whole, parse};
use crate::jobs::{Send, Submit, submit};
use crate::{Action, Ctx, Entry, Module, Result, folder_io, require, schedules, valid};

pub(crate) const MINUTE: i64 = 60_000;

/// The label of a configured folder.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Label {
    pub name: Text<1, 64>,
}

type Rules = BTreeMap<String, bool>;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Connect {
    name: Text<1, 64>,
    rules: Rules,
    binding: Text<3, 80>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Choose {
    id: Line,
    version: Version,
    rules: Rules,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Sync,
    Pause,
    Resume,
    Disconnect,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    id: Line,
    version: Version,
    mode: Mode,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Trigger {
    id: Line,
    version: Version,
    #[serde(default)]
    schedule: Text<0, 64>,
    #[serde(default)]
    schedule_version: Option<Whole<0, { i64::MAX }>>,
}

fn check_rules(rules: &Rules) -> Result<()> {
    let sized = !rules.is_empty() && rules.len() <= folder_io::MAX_ITEMS + 1;
    valid(sized && rules.values().any(|chosen| *chosen), "Choose a file or folder.")?;
    for key in rules.keys().filter(|key| *key != "/") {
        let inside = key.strip_suffix('/').unwrap_or(key).split('/');
        let safe = inside.into_iter().all(|part| !part.is_empty() && !folder_io::hidden(part));
        valid(key.chars().count() <= 1000 && safe, "Check the selected files.")?;
    }
    Ok(())
}

/// The folder is still the directory the person connected.
fn unchanged(ctx: &Ctx, name: &str, binding: &str) -> Result<()> {
    let path = folder_io::location(ctx, name)?;
    require(folder_io::binding(&path)? == binding, 409, folder_io::UNAVAILABLE)
}

fn connect(ctx: &Ctx, p: Connect) -> Result<Entry> {
    check_rules(&p.rules)?;
    unchanged(ctx, &p.name, &p.binding)?;
    let known = ctx.all("folder")?.iter().any(|f| f.text("name") == &*p.name || f.text("binding") == &*p.binding);
    valid(!known, "This folder is already connected.")?;
    ctx.create(
        "folder",
        json!({"name": p.name, "rules": p.rules, "binding": p.binding, "status": "Syncing", "next": 0,
            "paused": false, "checked": 0, "manifest": {}, "skipped": {}, "omitted": 0, "issue": "",
            "initial": true, "schedule": "", "triggerChoice": {}, "triggerDue": 0, "triggerAt": 0,
            "triggerStatus": "", "lastRun": "", "changes": 0}),
        "private",
    )
}

fn bump(folder: &mut Entry) {
    let control = folder.int("control") + 1;
    folder.set("control", control);
}

fn choose(ctx: &Ctx, p: Choose) -> Result<Entry> {
    check_rules(&p.rules)?;
    let mut folder = ctx.own_at(&p.id, "folder", p.version.0)?;
    unchanged(ctx, folder.text("name"), folder.text("binding"))?;
    folder.set("rules", json!(p.rules)).set("initial", true).set("triggerDue", 0);
    bump(&mut folder);
    if !folder.has("paused") {
        folder.set("status", "Syncing").set("next", 0);
    }
    ctx.save(&mut folder)?;
    Ok(folder)
}

fn halt(folder: &mut Entry) {
    folder.update(json!({"paused": true, "status": "Paused", "next": 0, "triggerDue": 0}));
    bump(folder);
}

/// Stops a folder and forgets the schedule that would start it again, when its owner leaves.
pub fn retire(ctx: &Ctx, folder: &mut Entry) -> Result<()> {
    halt(folder);
    folder.update(json!({"schedule": "", "triggerChoice": {}}));
    ctx.save(folder)
}

fn control(ctx: &Ctx, p: Control) -> Result<Value> {
    let mut folder = ctx.own_at(&p.id, "folder", p.version.0)?;
    match p.mode {
        Mode::Disconnect => {
            // Leave the copies private, with no future updates and no permission to write.
            for target in folder.get("manifest").as_object().into_iter().flat_map(|files| files.values()) {
                for kind in ["source", "artifact"] {
                    let mut entry = ctx.own(target[kind].as_str().unwrap_or(""), kind)?;
                    entry.remove("folderId");
                    ctx.save(&mut entry)?;
                }
            }
            ctx.delete(&folder)?;
            return Ok(Value::Null);
        }
        Mode::Pause => halt(&mut folder),
        mode => {
            folder_io::location(ctx, folder.text("name"))?;
            valid(mode == Mode::Resume || !folder.has("paused"), "Resume this folder first.")?;
            folder.update(json!({"paused": false, "status": "Syncing", "next": 0, "issue": ""}));
        }
    }
    ctx.save(&mut folder)?;
    Ok(folder.view())
}

/// Deleting one Brain copy keeps this file out of later passes.
pub fn forget(ctx: &Ctx, source: &Entry) -> Result<()> {
    if !source.has("folderId") {
        return Ok(());
    }
    let mut folder = ctx.own(source.text("folderId"), "folder")?;
    let relative = source.text("relative");
    let entry = folder.get("manifest")[relative].clone();
    valid(entry["source"] == source.id, "Open the latest version of this file.")?;
    let (mut rules, mut manifest) = (folder.get("rules").clone(), folder.get("manifest").clone());
    if !rules.is_object() {
        rules = json!({});
    }
    rules[relative] = false.into();
    manifest.as_object_mut().and_then(|files| files.shift_remove(relative));
    folder.update(json!({"rules": rules, "manifest": manifest}));
    bump(&mut folder);
    ctx.save(&mut folder)?;
    let mut file = ctx.own(entry["artifact"].as_str().unwrap_or(""), "artifact")?;
    file.remove("folderId");
    ctx.save(&mut file)
}

/// What a schedule must still say for a folder to start it.
fn choice(schedule: &Entry) -> Result<Value> {
    let own = schedule.has("enabled") && schedule.scope == "private" && !schedule.has("room");
    valid(own, "Choose one of your active private schedules.")?;
    Ok(json!({"agent": schedule.get("agent"), "prompt": schedule.get("prompt"), "thread": schedule.get("thread"),
        "ask": schedule.get("ask")}))
}

fn trigger(ctx: &Ctx, p: Trigger) -> Result<Entry> {
    let mut folder = ctx.own_at(&p.id, "folder", p.version.0)?;
    let mut details = json!({});
    if !p.schedule.is_empty() {
        folder_io::location(ctx, folder.text("name"))?;
        let version = p.schedule_version.map_or(0, |version| version.0);
        let schedule = ctx.own_at(&p.schedule, "schedule", version)?;
        details = choice(&schedule)?;
        schedules::check_target(ctx, &schedule)?;
    }
    folder.update(json!({"schedule": p.schedule, "triggerChoice": details, "triggerDue": 0, "triggerStatus": ""}));
    ctx.save(&mut folder)?;
    Ok(folder)
}

fn fire(ctx: &Ctx, folder: &mut Entry, stamp: i64) -> Result<()> {
    let mut item = ctx.own(folder.text("schedule"), "schedule")?;
    valid(choice(&item)? == *folder.get("triggerChoice"), "Review the updated schedule first.")?;
    schedules::check_target(ctx, &item)?;
    if !schedules::active(ctx, &item)?.is_empty() {
        folder.set("triggerStatus", "Skipped while another run was active.");
        return Ok(());
    }
    let send = Send {
        thread: item.text("thread").into(),
        prompt: item.text("prompt").into(),
        delegate: item.text("agent").into(),
        ..Send::default()
    };
    let mut job = submit(ctx, send, Submit { schedule: item.id.clone(), ..Submit::default() })?;
    job.set("folderEvent", true);
    schedules::mark_job(ctx, &mut item, &mut job, stamp, "Folder change", None)?;
    ctx.save(&mut item)?;
    folder.update(json!({"triggerAt": stamp, "lastRun": job.id, "triggerStatus": "Started after a change."}));
    Ok(())
}

/// One automatic run per minute, with no path, name or bytes attached. The caller saves the folder.
pub(crate) fn run_if_due(ctx: &Ctx, folder: &mut Entry, stamp: i64) -> Result<()> {
    if !folder.has("schedule") || !folder.has("triggerDue") || folder.int("triggerDue") > stamp {
        return Ok(());
    }
    folder.set("triggerDue", 0);
    ctx.db.execute_batch("SAVEPOINT file_change")?;
    if fire(ctx, folder, stamp).is_err() {
        ctx.db.execute_batch("ROLLBACK TO file_change")?;
        folder.update(json!({"schedule": "", "triggerChoice": {},
            "triggerStatus": "Schedule changed or unavailable. Choose it again."}));
    }
    ctx.db.execute_batch("RELEASE file_change")?;
    Ok(())
}

/// The interface needs no signatures of the person's files and never the pinned schedule text.
fn present(items: &mut [Value]) {
    let only = |value: &Value, keys: &[&str]| {
        Value::Object(keys.iter().map(|key| (key.to_string(), value[*key].clone())).collect())
    };
    for item in items.iter_mut().filter(|item| item["kind"] == "folder") {
        let Some(fields) = item.as_object_mut() else { continue };
        let manifest = fields.get("manifest").and_then(Value::as_object).into_iter().flatten();
        let manifest: serde_json::Map<_, _> = manifest
            .map(|(path, record)| (path.clone(), only(record, &["artifact", "source", "knowledge"])))
            .collect();
        let saved = fields.get("saved").and_then(Value::as_array).into_iter().flatten();
        let saved: Vec<_> = saved.map(|record| only(record, &["job", "path", "at"])).collect();
        fields.insert("manifest".into(), manifest.into());
        fields.insert("saved".into(), saved.into());
        fields.shift_remove("triggerChoice");
        fields.shift_remove("unreadable");
    }
}

pub static MODULE: Module = Module {
    name: "folders",
    actions: &[
        Action { name: "folder.connect", run: |c, v| Ok(connect(c, parse(v)?)?.view()) },
        Action { name: "folder.choose", run: |c, v| Ok(choose(c, parse(v)?)?.view()) },
        Action { name: "folder.control", run: |c, v| control(c, parse(v)?) },
        Action { name: "folder.trigger", run: |c, v| Ok(trigger(c, parse(v)?)?.view()) },
    ],
    present: Some(|_, items| {
        present(items);
        Ok(())
    }),
    ..Module::NONE
};
