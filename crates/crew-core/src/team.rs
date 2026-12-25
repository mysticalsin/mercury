//! A team as the audience of one agent, room, Brain item or page. The item stays private and names
//! its team, and [`Ctx::visible`] lets the people of that team see it. Only its owner changes it. A
//! room keeps its members equal to the team, so that it works as every other room does.

use std::collections::{HashMap, HashSet};

use ring::digest::{SHA256, digest};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{Result, allow, require, stale, valid};
use crate::fields::{Id, Line, Version};
use crate::store::Ctx;
use crate::{Entry, actions, agents, jobs, library, room_tasks};

/// The field of an item that names its team. `team` is taken: hired agents name their room in it.
pub const FIELD: &str = "sharedTeam";

const ENDED: &str = "You no longer have access through the team.";
const CHANGED: &str = "Room participants changed.";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Shared {
    id: Id,
    version: Version,
    /// Empty takes it back.
    #[serde(default)]
    team: Line,
}

fn people(ctx: &Ctx, team: &str) -> Result<Vec<String>> {
    let group = ctx.load(team)?.filter(|group| group.kind == "group");
    Ok(group.map_or_else(Vec::new, |group| group.strings("people")))
}

/// Lets a team see one of the person's own private items, or takes it back.
pub(crate) fn share(ctx: &Ctx, p: Shared) -> Result<Value> {
    let mut item = ctx.find(&p.id)?;
    allow(item.owner == ctx.actor)?;
    if item.version != p.version.0 {
        return stale();
    }
    let team = p.team.into_string();
    if item.text(FIELD) == team {
        return Ok(item.view());
    }
    if !team.is_empty() {
        let group = ctx.get(&team, "group")?;
        valid(group.contains("people", &ctx.actor) || ctx.admin, "Choose a team you are in.")?;
        check(ctx, &item)?;
    }
    valid(matches!(item.kind.as_str(), "agent" | "room" | "knowledge" | "artifact"), "This can’t be shared with a team.")?;
    let next = people(ctx, &team)?;
    record(ctx, &item, if team.is_empty() { "Taken back" } else { "Shared with a team" })?;
    if item.kind == "room" {
        if team.is_empty() {
            item.remove(FIELD);
        } else {
            item.set(FIELD, team);
        }
        follow(ctx, &mut item, &next)?;
        return Ok(item.view());
    }
    let gone = people(ctx, item.text(FIELD))?;
    let mut items = vec![item];
    // What a Brain item was made from is read with it, down to the document.
    if items[0].kind == "knowledge" {
        let source = ctx.own(items[0].text("source"), "source")?;
        let file = source.text("artifact").to_string();
        items.push(source);
        if !file.is_empty() {
            items.push(ctx.own(&file, "artifact")?);
        }
    }
    for item in &mut items {
        end(ctx, item, gone.iter().filter(|person| !next.contains(person)))?;
        name(ctx, item, &team)?;
    }
    Ok(items[0].view())
}

/// Takes the team back from a document, once the Brain item that shared it is gone.
pub(crate) fn withdraw(ctx: &Ctx, file: &str, team: &str) -> Result<()> {
    let Some(mut file) = ctx.load(file)? else { return Ok(()) };
    if team.is_empty() || file.text(FIELD) != team || file.owner != ctx.actor {
        return Ok(());
    }
    end(ctx, &file, people(ctx, team)?.iter())?;
    name(ctx, &mut file, "")
}

fn name(ctx: &Ctx, item: &mut Entry, team: &str) -> Result<()> {
    if team.is_empty() {
        item.remove(FIELD);
    } else {
        item.set(FIELD, team);
    }
    // As for a page shared with everybody: its private chats no longer write to it.
    if item.kind == "artifact" {
        library::detach(ctx, item)?;
    }
    ctx.save(item)
}

fn record(ctx: &Ctx, item: &Entry, outcome: &str) -> Result<()> {
    let name = ["name", "title"].iter().map(|key| item.text(key)).find(|name| !name.is_empty()).unwrap_or_default();
    let act = actions::Act { kind: "setting", agent: name, destination: "Team access", outcome, ..actions::Act::default() };
    actions::add(ctx, &act)
}

/// What an agent is told, as one mark. A run of somebody else's agent keeps the one it was sent with.
pub(crate) fn taught(agent: &Entry) -> String {
    let [name, title, purpose, instructions, rules] =
        ["name", "title", "purpose", "instructions", "rules"].map(|key| agent.text(key));
    let told = json!([name, title, purpose, instructions, rules, crate::briefing::stops(agent), agent.strings("skills")]);
    let told = told.to_string();
    digest(&SHA256, told.as_bytes()).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Says of a colleague's agent that what it is told changed since the person last used it. A run of a
/// schedule starts by itself, so it counts only while the person never sent one.
#[allow(clippy::ptr_arg)] // The hook of a module hands over the list itself.
pub(crate) fn present(ctx: &Ctx, items: &mut Vec<Value>) -> Result<()> {
    let theirs = |item: &&mut Value| item["kind"] == "agent" && item["owner"] != ctx.actor.as_str();
    if !items.iter_mut().any(|item| theirs(&item)) {
        return Ok(());
    }
    // Every agent in one pass over the person's runs, oldest first.
    let used = "SELECT json_extract(data,'$.agent'),json_extract(data,'$.taught'),\
                coalesce(json_extract(data,'$.schedule'),'')<>'' FROM entries WHERE workspace=?1 AND kind='job' \
                AND owner=?2 AND json_extract(data,'$.taught') IS NOT NULL ORDER BY rowid";
    let mut last: HashMap<String, (String, bool)> = HashMap::new();
    let mut statement = ctx.db.prepare_cached(used)?;
    let mut rows = statement.query(params![ctx.wid, ctx.actor])?;
    while let Some(row) = rows.next()? {
        let (agent, told, scheduled): (String, String, bool) = (row.get(0)?, row.get(1)?, row.get(2)?);
        if scheduled {
            last.entry(agent).or_insert((told, true));
        } else {
            last.insert(agent, (told, false));
        }
    }
    for item in items.iter_mut().filter(theirs) {
        let Some((told, _)) = item["id"].as_str().and_then(|id| last.get(id)) else { continue };
        let Some(agent) = ctx.load(item["id"].as_str().unwrap_or(""))? else { continue };
        if *told != taught(&agent) {
            item["retaught"] = true.into();
        }
    }
    Ok(())
}

/// What may be shared with a team is what could be shared with others at all.
fn check(ctx: &Ctx, item: &Entry) -> Result<()> {
    match item.kind.as_str() {
        "room" => {
            for id in item.strings("agents") {
                let agent = ctx.get(&id, "agent")?;
                let shared = agent.scope == "workspace";
                require(shared, 422, &format!("Share {} with the workspace or remove it first.", agent.text("name")))?;
            }
            valid(item.text("permission") != "Just do it", "Shared rooms require review before saving.")
        }
        _ if item.scope != "private" || item.has("room") => valid(false, "Only a private item can be shared with a team."),
        "agent" => {
            valid(!item.has("lead"), "Mercury stays your own.")?;
            valid(item.text("permission") != "Just do it", "Use a safer permission for a shared agent.")?;
            for skill in item.strings("skills") {
                let shared = crate::skills::resolve(ctx, &skill)?["scope"] == "workspace";
                valid(shared, "A shared agent can only use shared skills.")?;
            }
            Ok(())
        }
        "artifact" => {
            valid(!item.has("folderCopy") && !item.has("folderId"), "Folder copies stay private.")?;
            valid(!library::is_source(ctx, &item.id)?, "This page is a Brain source. Share the Brain item instead.")
        }
        "knowledge" => {
            valid(item.text("state") == "approved", "Accept this item before sharing it.")?;
            valid(item.text("area") != "People", "What you know about people stays yours.")?;
            let source = item.text("source");
            let alone = !ctx.all("knowledge")?.iter().any(|other| other.id != item.id && other.text("source") == source);
            valid(alone, "Other items come from the same source, so this one can’t be shared by itself.")?;
            check_file(ctx, item, source)
        }
        _ => Ok(()),
    }
}

/// The document behind a Brain item goes to the team with it, so it has to be one that could.
fn check_file(ctx: &Ctx, item: &Entry, source: &str) -> Result<()> {
    let source = ctx.own(source, "source")?;
    let file = source.text("artifact");
    if file.is_empty() {
        return Ok(());
    }
    let others = "SELECT 1 FROM entries WHERE workspace=? AND kind='source' AND id!=? AND json_extract(data,'$.artifact')=?";
    let used = crate::store::exists(ctx.db, others, params![ctx.wid, source.id, file])?;
    valid(!used, "Multiple sources use this file. Make an independent copy first.")?;
    let file = ctx.own(file, "artifact")?;
    valid(!file.has("folderCopy") && !file.has("folderId"), "Folder copies stay private.")?;
    let free = !file.has(FIELD) || file.text(FIELD) == item.text(FIELD);
    valid(free, "The document is already shared with a team. Take it back first.")
}

/// Makes the members of a room the people of its team, without its owner. `ctx` is the owner's.
fn follow(ctx: &Ctx, room: &mut Entry, team: &[String]) -> Result<()> {
    let mut members = Vec::new();
    for person in team.iter().filter(|person| **person != room.owner) {
        if ctx.member(person)?.is_some() {
            members.push(person.clone());
        }
    }
    let before = room.strings("members");
    if before != members {
        let leaving: HashSet<String> = before.into_iter().filter(|person| !members.contains(person)).collect();
        agents::stop_dependent(ctx, &room.id, CHANGED, true, "")?;
        room_tasks::retire(ctx, room, &leaving)?;
    }
    // A room of a team is shared also while nobody else is in the team.
    room.set("shared", !members.is_empty() || room.has(FIELD)).set("members", members);
    ctx.save(room)
}

/// Stops what these people have going that relies on an item they are about to stop seeing.
fn end<'a>(ctx: &Ctx, item: &Entry, gone: impl Iterator<Item = &'a String>) -> Result<()> {
    for person in gone.filter(|person| **person != item.owner) {
        if ctx.member(person)?.is_none() {
            continue;
        }
        if item.kind == "agent" {
            agents::stop_where(ctx, &item.id, ENDED, false, "", |found| found.owner == *person)?;
        }
        let theirs = ctx.as_member(person)?;
        let read = "workspace=?1 AND kind='job' AND owner=?2 AND instr(data,?3)>0";
        for job in theirs.select(read, params![ctx.wid, person, item.id])? {
            jobs::interrupt(&theirs, &mut theirs.find(&job.id)?, ENDED)?;
        }
    }
    Ok(())
}

/// What a person shared with a team ends with them: running work of the others that used it stops.
/// Called once they are removed or switched off.
pub(crate) fn ended_with(ctx: &Ctx, address: &str) -> Result<()> {
    // A room of a team stays with its members, who see it by name, and so does their work in it.
    let named = format!(
        "SELECT id FROM entries WHERE workspace=?1 AND owner=?2 AND kind<>'room' AND json_extract(data,'$.{FIELD}')<>''"
    );
    let ids = ctx
        .db
        .prepare_cached(&named)?
        .query_map(params![ctx.wid, address], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in ids {
        let Some(item) = ctx.load(&id)? else { continue };
        end(ctx, &item, people(ctx, item.text(FIELD))?.iter())?;
    }
    Ok(())
}

/// Called before a team gets new people, or none because it is deleted.
pub(crate) fn regroup(ctx: &Ctx, team: &str, next: Option<&[String]>) -> Result<()> {
    let before = people(ctx, team)?;
    let now = next.unwrap_or_default();
    let lost = before.iter().any(|person| !now.contains(person));
    let called = ctx.load(team)?.map_or_else(String::new, |group| group.text("name").to_string());
    let mut told = false;
    let named = format!("SELECT id FROM entries WHERE workspace=?1 AND json_extract(data,'$.{FIELD}')=?2");
    let ids = ctx
        .db
        .prepare_cached(&named)?
        .query_map(params![ctx.wid, team], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in ids {
        let Some(found) = ctx.load(&id)? else { continue };
        if ctx.member(&found.owner)?.is_none() {
            continue;
        }
        let owner = ctx.as_member(&found.owner)?;
        // Stopping the work of one item can have changed another.
        let Some(mut item) = owner.load(&id)? else { continue };
        if lost {
            record(&owner, &item, "Team members lost access")?;
            // Whoever changed the team gets the team's name, never the title of another's item.
            if found.owner != ctx.actor && !told {
                told = true;
                let outcome = "Team members lost access";
                let act = actions::Act { kind: "setting", agent: &called, destination: "Team access", outcome, ..actions::Act::default() };
                actions::add(ctx, &act)?;
            }
        }
        if item.kind != "room" {
            end(ctx, &item, before.iter().filter(|person| !now.contains(person)))?;
        }
        if next.is_none() {
            item.remove(FIELD);
        }
        if item.kind == "room" {
            follow(&owner, &mut item, now)?;
        } else if next.is_none() {
            owner.save(&mut item)?;
        }
    }
    Ok(())
}
