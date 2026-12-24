//! Retire a trusted local identity without expanding any shared audience.
//!
//! The review is an optimistic concurrency check. Authorization always comes from the local host.
//! No email or billing service is involved.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::actions;
use crate::computer;
use crate::error::{Result, require, valid};
use crate::fields::Text;
use crate::store::{Config, Ctx, exists, now};
use crate::{agents, outside, room_tasks, workspaces};

/// Invalid as a host address or invitation. Retained work keeps an author without an email, and a
/// new person with the same address gains no rights to it.
pub const DELETED: &str = "Deleted user";
const REASON: &str = "The creator deleted their account. Check the schedule before resuming.";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirmation {
    pub email: Text<1, { usize::MAX }>,
    /// The exact preview the person saw.
    pub review: Map<String, Value>,
}

/// What deleting this account would remove, keep or be blocked by.
pub fn preview(db: &Connection, actor: &str) -> Result<Value> {
    let (revision, instance): (i64, String) =
        db.query_row("SELECT revision,instance FROM accounts WHERE address=?", [actor], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let spaces = db
        .prepare(
            "SELECT w.id,w.name,w.revision+m.quiet,m.role,(SELECT COUNT(*) FROM members WHERE workspace=w.id) \
             FROM workspaces w JOIN members m ON m.workspace=w.id AND m.address=? ORDER BY w.id",
        )?
        .query_map([actor], |r| {
            let (role, people): (String, i64) = (r.get(3)?, r.get(4)?);
            let action = match (role.as_str(), people) {
                ("owner", 1) => "delete",
                ("owner", _) => "blocked",
                _ => "leave",
            };
            Ok(json!({
                "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "revision": r.get::<_, i64>(2)?,
                "role": role, "people": people, "action": action,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let blocked = spaces.iter().any(|space| space["action"] == "blocked");
    // A room is a private container even when shared. Its contents are counted separately. Names
    // from a workspace the person already left are not disclosed.
    let mut counts = BTreeMap::<String, i64>::new();
    let mut groups = db.prepare(
        "SELECT e.kind,e.scope,COUNT(*) FROM entries e WHERE e.owner=? \
         AND NOT EXISTS(SELECT 1 FROM members m WHERE m.address=e.owner AND m.workspace=e.workspace \
         AND m.role='owner') GROUP BY e.kind,e.scope",
    )?;
    let groups = groups.query_map([actor], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
    })?;
    for group in groups {
        let (kind, scope, total) = group?;
        let key = match kind.as_str() {
            "schedule" if scope != "private" => "schedules".into(),
            "room" => "rooms".into(),
            _ => scope,
        };
        *counts.entry(key).or_default() += total;
    }
    let invitations: i64 =
        db.query_row("SELECT COUNT(*) FROM invitations WHERE address=?1 OR inviter=?1", [actor], |r| r.get(0))?;
    Ok(json!({
        "email": actor, "revision": revision, "instance": instance, "spaces": spaces, "blocked": blocked,
        "counts": counts, "invitations": invitations,
    }))
}

/// Only a current participant may take over a room after its owner leaves.
fn pass_rooms(ctx: &Ctx, owner: &str) -> Result<()> {
    for mut room in ctx.all("room")? {
        if room.owner != ctx.actor {
            continue;
        }
        agents::stop_dependent(ctx, &room.id, "The room owner left the workspace.", true, "")?;
        room_tasks::retire(ctx, &room, &HashSet::from([ctx.actor.clone()]))?;
        let mut candidates = vec![];
        for person in room.strings("members") {
            if ctx.member(&person)?.is_some() {
                candidates.push(person);
            }
        }
        let Some(first) = candidates.first().cloned() else { continue };
        let successor = if candidates.iter().any(|person| person == owner) { owner.to_string() } else { first };
        candidates.retain(|person| *person != successor);
        room.set("members", candidates);
        ctx.db.execute(
            "UPDATE entries SET owner=?, data=?, version=version+1, updated=? WHERE id=?",
            params![successor, serde_json::to_string(&room.data)?, now(), room.id],
        )?;
    }
    Ok(())
}

fn workspace_owner(db: &Connection, wid: &str) -> Result<String> {
    let owner = "SELECT address FROM members WHERE workspace=? AND role='owner'";
    Ok(db.query_row(owner, [wid], |r| r.get(0))?)
}

/// Move only schedules that were already shared. Private run history never goes with them.
/// `only` limits this to one workspace and names who takes over there. Without it, every workspace's owner does.
pub(crate) fn pass_schedules(
    db: &Connection,
    config: &Arc<Config>,
    actor: &str,
    only: Option<(&str, &str)>,
    reason: &str,
) -> Result<()> {
    let items = db
        .prepare("SELECT id,workspace,scope,data FROM entries WHERE owner=? AND kind='schedule' AND scope!='private'")?
        .query_map([actor], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, wid, scope, data) in items {
        if only.is_some_and(|(one, _)| one != wid) {
            continue;
        }
        let mut data: Map<String, Value> = serde_json::from_str(&data)?;
        let mut owner = match only {
            Some((_, taker)) => taker.to_string(),
            None => workspace_owner(db, &wid)?,
        };
        if scope == "room" {
            let room = data.get("room").and_then(Value::as_str).unwrap_or("");
            let host = "SELECT owner FROM entries WHERE id=? AND workspace=? AND kind='room'";
            let host: Option<String> = db.query_row(host, [room, &wid], |r| r.get(0)).optional()?;
            // A room without other people is private and is being removed. A workspace owner
            // outside a shared room must not learn its schedule.
            let Some(host) = host.filter(|host| host != actor) else { continue };
            owner = host;
        }
        let ctx = Ctx::new(db, &wid, &owner, config)?;
        if scope == "workspace" {
            // A shared summary never includes the original private agent, chat, rules or history.
            // Only the timing and prompt move to the new owner's Mercury.
            const SHARED: &[&str] = &[
                "name", "prompt", "zone", "at", "frequency", "days", "monthDay", "onDate", "interval", "endHour",
                "skipWeekends", "away", "next",
            ];
            // An agent that was shared stays with the schedule when somebody takes it over.
            let kept = match (only, data.get("agent").and_then(Value::as_str)) {
                (Some(_), Some(agent)) => ctx.load(agent)?.filter(|a| a.kind == "agent" && a.scope == "workspace"),
                _ => None,
            };
            data.retain(|key, _| SHARED.contains(&key.as_str()));
            let lead = match kept {
                Some(agent) => agent,
                None => agents::lead(&ctx)?,
            };
            data.insert("agent".into(), lead.id.as_str().into());
            data.insert("room".into(), "".into());
            data.insert("leadJob".into(), false.into());
            data.insert("thread".into(), agents::main(&ctx, &lead)?.id.into());
            data.entry("next").or_insert(0.into());
        }
        for (key, value) in [
            ("enabled", json!(false)),
            ("notify", json!(false)),
            ("ask", json!(true)),
            ("reason", json!(reason)),
            ("stopped", json!(true)),
            ("last", json!("")),
            ("skipped", json!(0)),
        ] {
            data.insert(key.into(), value);
        }
        db.execute("DELETE FROM schedule_gaps WHERE schedule=?", [&id])?;
        db.execute("DELETE FROM revisions WHERE entry=?", [&id])?;
        db.execute(
            "UPDATE entries SET owner=?,data=?,version=version+1,updated=? WHERE id=?",
            params![owner, serde_json::to_string(&data)?, now(), id],
        )?;
        ctx.touch()?;
    }
    Ok(())
}

/// Remove the person from every saved monthly chart.
fn charts(db: &Connection, actor: &str) -> Result<()> {
    let saved = db
        .prepare("SELECT workspace,month,chart FROM organization")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (workspace, month, chart) in saved {
        let before: Value = serde_json::from_str(&chart)?;
        let list = |key: &str| before[key].as_array().cloned().unwrap_or_default();
        let mut members = list("members");
        members.retain(|member| member["address"] != actor);
        for member in members.iter_mut().filter(|member| member["manager"] == actor) {
            member["manager"] = Value::Null;
        }
        let mut agents = list("agents");
        agents.retain(|agent| agent["owner"] != actor || agent["scope"] == "workspace");
        for agent in &mut agents {
            if agent["owner"] == actor {
                agent["owner"] = DELETED.into();
            }
            if agent["reports"] == actor {
                agent["reports"] = Value::Null;
            }
        }
        let after = json!({"members": members, "agents": agents});
        if after != before {
            db.execute(
                "UPDATE organization SET chart=? WHERE workspace=? AND month=?",
                params![after.to_string(), workspace, month],
            )?;
            db.execute("UPDATE workspaces SET revision=revision+1 WHERE id=?", [workspace])?;
        }
    }
    Ok(())
}

/// Redact structured attribution only. Text a person wrote stays intact.
fn clean(data: &mut Map<String, Value>, actor: &str) {
    let redact = |fields: &mut Map<String, Value>, keys: &[&str]| {
        for key in keys {
            if let Some(value) = fields.get_mut(*key).filter(|value| **value == actor) {
                *value = DELETED.into();
            }
        }
    };
    redact(data, &["reviewer", "roomApprover", "pausedBy", "transcriber", "assignee"]);
    if data.contains_key("assignee")
        && let Some(events) = data.get_mut("events").and_then(Value::as_array_mut)
    {
        for event in events.iter_mut().filter_map(Value::as_object_mut) {
            redact(event, &["by", "assignee"]);
        }
    }
    if data.get("seat").is_some_and(|seat| *seat == actor) {
        data["seat"] = Value::Null;
    }
    if let Some(reports) = data.get_mut("reports").filter(|reports| **reports == actor) {
        *reports = "".into();
    }
    // What a change to a room lists and was asked as, which Mercury wrote and not the person.
    if let Some(Value::String(text)) = data.get_mut("proposal").and_then(|proposal| proposal.get_mut("text")) {
        let line = |line: &str| match line.split_once(" · ") {
            Some((what @ ("Add person" | "Remove person"), who)) if who == actor => format!("{what} · {DELETED}"),
            _ => line.into(),
        };
        *text = text.split('\n').map(line).collect::<Vec<_>>().join("\n");
    }
    if let Some(Value::String(asked)) = data.get_mut("roomArgument") {
        let part = |part: &str| match part.trim().split_once(' ') {
            Some((what, who))
                if matches!(what.to_lowercase().as_str(), "invite" | "exclude") && who.trim().to_lowercase() == actor =>
            {
                format!(" {what} {DELETED} ")
            }
            _ => part.into(),
        };
        *asked = asked.split('|').map(part).collect::<Vec<_>>().join("|").trim_end().into();
    }
    for key in ["people", "members"] {
        if let Some(list) = data.get_mut(key).and_then(Value::as_array_mut) {
            list.retain(|address| address != actor);
        }
    }
}

/// Takes out of a shared page or file what points at private work of the person leaving it.
pub(crate) fn unlink(db: &Connection, data: &mut Map<String, Value>) -> Result<()> {
    data.shift_remove("lastEdit");
    data.shift_remove("sharingChanged");
    for key in ["job", "thread", "maker", "agent"] {
        let shared = "SELECT 1 FROM entries WHERE id=? AND scope='workspace'";
        if let Some(link) = data.get(key).and_then(Value::as_str).filter(|link| !link.is_empty())
            && !exists(db, shared, [link])?
        {
            data.insert(key.into(), "".into());
        }
    }
    Ok(())
}

fn anonymize(db: &Connection, actor: &str) -> Result<()> {
    // Versions of shared work may predate sharing. Only the current shared version of a departing
    // person's own work stays.
    db.execute("DELETE FROM revisions WHERE entry IN (SELECT id FROM entries WHERE owner=?)", [actor])?;
    db.execute("UPDATE revisions SET actor=? WHERE actor=?", [DELETED, actor])?;
    let quoted = serde_json::to_string(actor)?;
    let needle = &quoted[1..quoted.len() - 1];
    let revisions = db
        .prepare("SELECT entry,version,data FROM revisions WHERE instr(data,?)")?
        .query_map([needle], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (entry, version, data) in revisions {
        let mut data = serde_json::from_str(&data)?;
        clean(&mut data, actor);
        db.execute(
            "UPDATE revisions SET data=? WHERE entry=? AND version=?",
            params![serde_json::to_string(&data)?, entry, version],
        )?;
    }
    db.execute("INSERT OR IGNORE INTO accounts(address,name) VALUES(?1,?1)", [DELETED])?;
    let rows = db
        .prepare("SELECT id,workspace,kind,owner,scope,data FROM entries WHERE owner=? OR instr(data,?)")?
        .query_map([actor, needle], |r| {
            Ok([r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?])
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut changed = BTreeSet::new();
    for [id, workspace, kind, author, scope, raw] in rows {
        let before: Map<String, Value> = serde_json::from_str(&raw)?;
        let mut data = before.clone();
        clean(&mut data, actor);
        let retired = author == actor;
        if !retired && data == before {
            continue;
        }
        if retired && kind == "artifact" && scope == "workspace" {
            unlink(db, &mut data)?;
        }
        db.execute(
            "UPDATE entries SET owner=?,data=?,version=version+1 WHERE id=?",
            params![if retired { DELETED } else { &author }, serde_json::to_string(&data)?, id],
        )?;
        changed.insert(workspace);
    }
    for workspace in changed {
        db.execute("UPDATE workspaces SET revision=revision+1 WHERE id=?", [workspace])?;
    }
    Ok(())
}

/// Delete the account after the person confirmed exactly what they were shown.
pub fn remove(db: &Connection, config: &Arc<Config>, actor: &str, p: &Confirmation) -> Result<Value> {
    valid(&*p.email == actor, "Type your local account email exactly.")?;
    let current = preview(db, actor)?;
    require(current.as_object() == Some(&p.review), 409, "The account changed. Review deletion again.")?;
    require(current["blocked"] == false, 409, "Transfer ownership or delete the listed workspaces first.")?;
    computer::end_all(db, actor)?;
    for space in current["spaces"].as_array().into_iter().flatten() {
        let wid = space["id"].as_str().unwrap_or("");
        if space["action"] == "delete" {
            outside::forget_all(db, "workspace", wid)?;
            db.execute("DELETE FROM workspaces WHERE id=?", [wid])?;
            continue;
        }
        let owner = workspace_owner(db, wid)?;
        pass_rooms(&Ctx::new(db, wid, actor, config)?, &owner)?;
        workspaces::remove_member(&Ctx::new(db, wid, &owner, config)?, actor)?;
    }
    outside::forget_all(db, "owner", actor)?;
    for sql in [
        "UPDATE workspaces SET revision=revision+1 WHERE id IN \
         (SELECT workspace FROM invitations WHERE address=?1 OR inviter=?1)",
        "DELETE FROM invitations WHERE address=?1 OR inviter=?1",
        "DELETE FROM submissions WHERE actor=?1",
        "DELETE FROM departures WHERE address=?1",
        "DELETE FROM proof_off WHERE address=?1",
        "DELETE FROM inbox_watch WHERE person=?1",
        "DELETE FROM inbox_item WHERE person=?1",
        "DELETE FROM inbox_muted WHERE person=?1",
        "DELETE FROM inbox_dismissed WHERE person=?1",
        "DELETE FROM inbox_checks WHERE person=?1",
        "DELETE FROM entries WHERE scope='room' AND json_extract(data,'$.room') IN \
         (SELECT id FROM entries WHERE owner=?1 AND kind='room')",
        "DELETE FROM entries WHERE owner=?1 AND scope='private'",
    ] {
        db.execute(sql, [actor])?;
    }
    pass_schedules(db, config, actor, None, REASON)?;
    charts(db, actor)?;
    anonymize(db, actor)?;
    db.execute("DELETE FROM accounts WHERE address=?", [actor])?;
    actions::forget(db, actor)?;
    // Only that it happened, and under no name.
    actions::append(db, DELETED, &actions::Act { kind: "account deletion", ..actions::Act::default() })?;
    Ok(json!({"deleted": true}))
}
