//! A bounded list of proposed changes to one visible room.

use rusqlite::params;
use serde_json::{Map, Value, json};

use crate::fields::{Line, List, Text};
use crate::room_requests::{Review, candidates, find_room, named_agent, unique_name};
use crate::{Ctx, Entry, Result, require, rooms, valid};

/// Versions of every record in the room, without the job that asks.
fn contents(ctx: &Ctx, room: &Entry, except: &str) -> Result<Map<String, Value>> {
    let mut statement = ctx.db.prepare_cached(
        // A card of the board follows its task by itself a second later. That is nobody's change.
        "SELECT id,CASE kind WHEN 'boardCard' THEN 0 ELSE version END FROM entries WHERE scope='room' AND workspace=? AND id!=? \
         AND json_extract(data,'$.room')=?",
    )?;
    let rows = statement.query_map(params![ctx.wid, except, room.id], |r| {
        Ok((r.get::<_, String>(0)?, Value::from(r.get::<_, i64>(1)?)))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn removal(ctx: &Ctx, job: &Entry, name: &str) -> Result<Review> {
    let room = find_room(ctx, job, name)?;
    require(room.owner == ctx.actor, 403, "Only the owner can delete this room.")?;
    let items = contents(ctx, &room, &job.id)?;
    let text = format!(
        "{} room records will be removed, including conversations, tasks, room memory, files and \
         schedules. Active work will stop. All participants lose access. Workspace agents stay \
         available. You cannot undo this.",
        items.len()
    );
    Ok(Review {
        pins: json!({"operation": "delete", "id": room.id, "version": room.version, "contents": items}),
        question: format!("Delete “{}”?", room.text("name")),
        proposal: json!({"tool": "delete-room", "name": room.text("name"), "text": text}),
        room: None,
        brief: String::new(),
    })
}

#[derive(Default)]
struct Roster {
    add: Vec<String>,
    remove: Vec<String>,
    invite: Vec<String>,
    exclude: Vec<String>,
}

fn commands(parts: &[&str]) -> Result<(Map<String, Value>, Roster)> {
    valid((1..=60).contains(&parts.len()), "List the room changes after |.")?;
    let (mut changes, mut group) = (Map::new(), Roster::default());
    for part in parts {
        let (key, rest) = part.split_once(' ').unwrap_or((part, ""));
        let (key, rest) = (key.to_lowercase(), rest.trim());
        let value: Value = if key == "share" || key == "private" {
            valid(rest.is_empty(), "Use share or private on its own.")?;
            (key == "share").into()
        } else {
            valid(!rest.is_empty(), "Include a value for each change.")?;
            rest.into()
        };
        let list = match key.as_str() {
            "add" => Some(&mut group.add),
            "remove" => Some(&mut group.remove),
            "invite" => Some(&mut group.invite),
            "exclude" => Some(&mut group.exclude),
            _ => None,
        };
        if let Some(list) = list {
            list.push(rest.into());
            continue;
        }
        let field = match key.as_str() {
            "name" => "name",
            "goal" => "goal",
            "access" => "permission",
            "location" => "location",
            "lead" => "lead",
            "share" | "private" => "shared",
            _ => "",
        };
        let hint = "Use name, goal, lead, location, access, add, remove, invite, exclude, share or private.";
        valid(!field.is_empty(), hint)?;
        valid(!changes.contains_key(field), "List each new setting only once.")?;
        changes.insert(field.into(), value);
    }
    Ok((changes, group))
}

fn choose(value: &str, options: &[&str]) -> Result<String> {
    let found = options.iter().find(|o| o.to_lowercase() == value.to_lowercase());
    require(found.is_some(), 422, &format!("Choose {}.", options.join(" or ")))?;
    Ok(found.copied().unwrap_or("").into())
}

pub(crate) fn change(ctx: &Ctx, job: &Entry, arg: &str) -> Result<Review> {
    let parts: Vec<&str> = arg.split('|').map(str::trim).collect();
    let room = find_room(ctx, job, parts[0])?;
    let (mut edits, roster) = commands(&parts[1..])?;
    if room.owner != ctx.actor {
        let limited = edits.keys().all(|key| key == "name") && roster.exclude.is_empty() && roster.remove.is_empty();
        require(room.has("shared") && limited, 403, "Only the room owner can approve these changes.")?;
    }
    let shared = edits.get("shared").and_then(Value::as_bool).unwrap_or_else(|| room.has("shared"));
    let text = |edits: &Map<String, Value>, key: &str| edits.get(key).and_then(Value::as_str).map(String::from);
    if let Some(name) = text(&edits, "name") {
        unique_name(ctx, &name, &room.id)?;
    }
    if let Some(goal) = text(&edits, "goal") {
        valid(goal.chars().count() <= 4000, "Keep the goal under 4,001 characters.")?;
    }
    if let Some(permission) = text(&edits, "permission") {
        edits.insert("permission".into(), choose(&permission, &["Read only", "Ask me first"])?.into());
    }
    if let Some(location) = text(&edits, "location") {
        edits.insert("location".into(), choose(&location, &["Agent default", "Local"])?.into());
    }

    let mut members = room.strings("members");
    if !shared {
        let none = roster.invite.is_empty() && roster.exclude.is_empty();
        valid(none, "Share a room before selecting people.")?;
        members.clear();
    }
    for address in &roster.invite {
        let address = address.to_lowercase();
        let fits = ctx.member(&address)?.is_some() && address != room.owner && !members.contains(&address);
        valid(fits, "Choose a workspace member who is not in this room.")?;
        members.push(address);
    }
    for address in &roster.exclude {
        let address = address.to_lowercase();
        let fits = room.contains("members", &address) && members.contains(&address);
        valid(fits, "Choose a current member other than the owner.")?;
        members.retain(|m| *m != address);
    }

    // A shared chat must never offer a private agent by name, even if the request also makes the
    // room private.
    let pool = candidates(ctx, shared || (job.has("room") && room.has("shared")))?;
    let current = room.strings("agents").iter().map(|id| ctx.get(id, "agent")).collect::<Result<Vec<_>>>()?;
    let mut selected = current.clone();
    let has = |list: &[Entry], agent: &Entry| list.iter().any(|a| a.id == agent.id);
    for label in &roster.remove {
        let agent = named_agent(&current, label)?;
        valid(has(&selected, &agent), "Remove each agent only once.")?;
        selected.retain(|a| a.id != agent.id);
    }
    for label in &roster.add {
        valid(room.text("permission") != "Just do it", "Lower room access before adding an agent.")?;
        let agent = named_agent(&pool, label)?;
        valid(!has(&selected, &agent) && !has(&current, &agent), "Choose a new agent to add.")?;
        selected.push(agent);
    }
    let size = (1..=12).contains(&selected.len()) && selected.len() + members.len() < 50;
    valid(size, "Choose 1 to 12 agents and at most 50 participants including the owner.")?;
    let eligible = selected.iter().all(|a| !a.has("archived") && (!shared || a.scope == "workspace"));
    valid(eligible, "Check for archived or private agents before sharing.")?;
    if let Some(lead) = text(&edits, "lead") {
        edits.insert("lead".into(), named_agent(&selected, &lead)?.id.into());
    }
    let ids: Vec<String> = selected.iter().map(|a| a.id.clone()).collect();
    let lead = text(&edits, "lead").unwrap_or_else(|| room.text("lead").into());
    valid(ids.contains(&lead), "Select a new lead on the same card before removing this one.")?;
    let permission = text(&edits, "permission").unwrap_or_else(|| room.text("permission").into());
    valid(!shared || permission != "Just do it", "Shared rooms require review before saving.")?;

    let name_of = |id: &str| {
        current.iter().chain(&selected).find(|a| a.id == id).map_or(String::new(), |a| a.text("name").into())
    };
    let mut lines = Vec::new();
    for (field, value) in &edits {
        if room.get(field) == value {
            continue;
        }
        if field == "shared" {
            let share = value == &Value::Bool(true);
            lines.push(match share {
                true => "Share with selected teammates".to_string(),
                false => "Make private · Remove all teammates".to_string(),
            });
            continue;
        }
        let (before, after) = match field.as_str() {
            "lead" => (name_of(room.text("lead")), name_of(value.as_str().unwrap_or(""))),
            _ => (room.text(field).to_string(), value.as_str().unwrap_or("").to_string()),
        };
        let label = match field.as_str() {
            "permission" => "Access".to_string(),
            other => other[..1].to_uppercase() + &other[1..],
        };
        let before = if before.is_empty() { "None".into() } else { before };
        lines.push(format!("{label} · {before} → {after}"));
    }
    let gone = current.iter().filter(|a| !has(&selected, a));
    lines.extend(gone.map(|a| format!("Remove agent · {}", a.text("name"))));
    let added = selected.iter().filter(|a| !has(&current, a));
    lines.extend(added.map(|a| format!("Add agent · {}", a.text("name"))));
    let before = room.strings("members");
    lines.extend(before.iter().filter(|a| !members.contains(a)).map(|a| format!("Remove person · {a}")));
    lines.extend(members.iter().filter(|a| !before.contains(a)).map(|a| format!("Add person · {a}")));
    valid(!lines.is_empty(), "The room already has these settings.")?;
    let versions: Map<String, Value> =
        current.iter().chain(&selected).map(|a| (a.id.clone(), a.version.into())).collect();
    let mut pins = json!({"operation": "change", "id": room.id, "version": room.version, "agents": versions});
    if !roster.invite.is_empty() {
        lines.push("New members will see this room’s whole history.".into());
        pins["contents"] = contents(ctx, &room, &job.id)?.into();
    }
    let mut next = room.data.clone();
    next.extend(edits.clone());
    next.insert("members".into(), members.clone().into());
    next.insert("agents".into(), ids.clone().into());
    let changed = next.iter().any(|(key, value)| key != "name" && key != "goal" && room.get(key) != value);
    if changed {
        lines.push("Active work will stop and room schedules will pause.".into());
    }
    let field = |key: &str| next.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let updated = rooms::Room {
        id: Line::new(&room.id),
        version: room.version,
        name: Text::new(&field("name")),
        agents: List(ids.iter().map(|id| Line::new(id)).collect()),
        members: List(members.iter().map(|m| Line::new(m)).collect()),
        lead: Line::new(&field("lead")),
        goal: Text::new(&field("goal")),
        rules: Text::new(&field("rules")),
        shared,
        reports: Line::new(&field("reports")),
        location: crate::fields::parse(match field("location").as_str() {
            "" => "Agent default".into(),
            other => other.into(),
        })?,
        permission: crate::fields::parse(match field("permission").as_str() {
            "" => "Ask me first".into(),
            other => other.into(),
        })?,
        ..rooms::Room::default()
    };
    Ok(Review {
        pins,
        question: format!("Change “{}”?", room.text("name")),
        proposal: json!({"tool": "change-room", "name": room.text("name"), "text": lines.join("\n")}),
        room: Some(updated),
        brief: String::new(),
    })
}
