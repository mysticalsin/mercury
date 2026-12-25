//! Removing a person: what they share moves to the owner or an administrator, what was private to
//! them stays closed for thirty days and is then deleted. Inviting them again in that time brings it
//! back.

use std::collections::HashSet;
use std::sync::Arc;

use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions;
use crate::error::{Result, allow, valid};
use crate::fields::Line;
use crate::module::Module;
use crate::store::{Config, Ctx, now};
use crate::{Entry, account_removal, agents, jobs, room_tasks, schedules, workspaces};

/// How long the private work of a removed person is kept, closed.
pub const KEPT: i64 = 30 * 86_400_000;
const SCHEDULE_REASON: &str = "The person who made it left the workspace. Check the schedule before resuming.";
const OFF_REASON: &str = "The person who made it was switched off. Check the schedule before resuming.";
/// A room that others are in, as [`shared_room`] tells it.
const SHARED_ROOM: &str = "(coalesce(json_extract(data,'$.shared'),0)=1 OR coalesce(json_array_length(data,'$.members'),0)>0)";

pub static MODULE: Module = Module {
    name: "handover",
    migrations: &[
        ("departures", include_str!("../migrations/departures.sql")),
        ("shared_since", include_str!("../migrations/shared_since.sql")),
    ],
    tick: Some(|db, _, at| purge(db, at)),
    ..Module::NONE
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shared {
    address: Line,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Removal {
    address: Line,
    /// The owner when left out.
    #[serde(default)]
    takeover: Option<Line>,
}

fn removable(ctx: &Ctx, address: &str) -> Result<()> {
    let role = ctx.member(address)?.map(|(role, _)| role);
    allow(role.is_some_and(|role| role != "owner" && (ctx.role == "owner" || (ctx.admin && role == "member"))))
}

/// The people who can take over: the owner and the administrators who stay.
fn takers(ctx: &Ctx, leaving: &str) -> Result<Vec<String>> {
    Ok(ctx
        .db
        .prepare_cached(
            "SELECT address FROM members WHERE workspace=? AND role IN ('owner','admin') AND address<>? \
             ORDER BY role='owner' DESC, rowid",
        )?
        .query_map(params![ctx.wid, leaving], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

fn shared_room(room: &Entry) -> bool {
    room.has("shared") || !room.strings("members").is_empty()
}

/// Which line of the card an entry belongs on. `None` for what is private or only history.
fn line(item: &Entry) -> Option<&'static str> {
    match item.kind.as_str() {
        "room" => shared_room(item).then_some("rooms"),
        _ if item.scope == "private" => None,
        "schedule" => Some("schedules"),
        "agent" => Some("agents"),
        "artifact" => Some(if item.text("type") == "Pages" { "pages" } else { "files" }),
        "job" | "roomTask" | "thread" | "boardCard" => None,
        _ => Some("other"),
    }
}

/// What the person shares. Names are given only for what the one asking can already open.
pub fn preview(ctx: &Ctx, p: Shared) -> Result<Value> {
    removable(ctx, &p.address)?;
    let ids = ctx
        .db
        .prepare_cached("SELECT id FROM entries WHERE workspace=? AND owner=? ORDER BY rowid")?
        .query_map(params![ctx.wid, &*p.address], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut lines = json!({});
    for key in ["rooms", "agents", "pages", "schedules", "files", "other", "theirs"] {
        lines[key] = json!({"count": 0, "names": []});
    }
    for id in ids {
        let Some(item) = ctx.load(&id)? else { continue };
        let Some(mut key) = line(&item) else { continue };
        if item.scope == "room" {
            let Some(room) = ctx.load(item.text("room"))? else { continue };
            if room.owner != *p.address {
                key = "theirs";
            } else if !shared_room(&room) {
                // It goes with their private room.
                continue;
            }
        }
        lines[key]["count"] = (lines[key]["count"].as_i64().unwrap_or(0) + 1).into();
        if key != "other"
            && ctx.visible(&item)?
            && let Some(names) = lines[key]["names"].as_array_mut()
        {
            names.push(item.text("name").into());
        }
    }
    Ok(json!({"address": &*p.address, "takers": takers(ctx, &p.address)?, "shared": lines}))
}

/// Ends what the person has running while they can still see it, rooms included.
fn stop_work(departing: &Ctx) -> Result<()> {
    for job in departing.all("job")? {
        // Stopping one job can already have stopped or changed another.
        if job.owner == departing.actor {
            jobs::interrupt(departing, &mut departing.find(&job.id)?, "Membership ended.")?;
        }
    }
    Ok(())
}

/// Rooms the person owns and shares get the new owner, and keep working.
fn pass_rooms(departing: &Ctx, taker: &str) -> Result<()> {
    let leaving = HashSet::from([departing.actor.clone()]);
    for mut room in departing.all("room")? {
        if room.owner != departing.actor || !shared_room(&room) {
            continue;
        }
        room_tasks::retire(departing, &room, &leaving)?;
        // A change that waited for this person's yes can't be answered any more.
        let waiting = departing
            .db
            .prepare_cached(
                "SELECT id,owner FROM entries WHERE workspace=?1 AND kind='job' AND json_extract(data,'$.room')=?2 \
                 AND json_extract(data,'$.status')='waiting' AND json_extract(data,'$.roomApprover')=?3",
            )?
            .query_map(params![departing.wid, room.id, departing.actor], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, owner) in waiting {
            if departing.member(&owner)?.is_some() {
                let asking = departing.as_member(&owner)?;
                jobs::interrupt(&asking, &mut asking.find(&id)?, "The room has a new owner. Ask again.")?;
            }
        }
        // Read again: retiring its cards can have saved the room.
        room = departing.find(&room.id)?;
        let members: Vec<_> = room.strings("members").into_iter().filter(|m| m != taker).collect();
        room.set("members", members).set("shared", true);
        // Earlier versions can be older than the sharing.
        departing.db.execute("DELETE FROM revisions WHERE entry=?", [&room.id])?;
        departing.db.execute(
            "UPDATE entries SET owner=?,data=?,version=version+1,updated=? WHERE id=?",
            params![taker, serde_json::to_string(&room.data)?, now(), room.id],
        )?;
    }
    Ok(())
}

/// Everything else the person shared. Run history keeps its author.
fn pass_entries(ctx: &Ctx, address: &str, taker: &str) -> Result<()> {
    const WORKSPACE: &str = "workspace=?1 AND owner=?2 AND scope='workspace' AND kind<>'job'";
    // Versions from before a thing was shared are not for whoever takes it over.
    ctx.db.execute(
        &format!(
            "DELETE FROM revisions WHERE entry IN (SELECT id FROM entries WHERE {WORKSPACE}) AND version< \
             coalesce((SELECT version FROM shared_since s WHERE s.entry=revisions.entry),0)"
        ),
        params![ctx.wid, address],
    )?;
    // What a shared page or file says about private work does not move with it, in any version.
    for (table, key) in [("entries", "id"), ("revisions", "entry")] {
        let files = ctx
            .db
            .prepare(&format!(
                "SELECT rowid,data FROM {table} WHERE {key} IN (SELECT id FROM entries WHERE {WORKSPACE} AND kind='artifact')"
            ))?
            .query_map(params![ctx.wid, address], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (row, data) in files {
            let mut data = serde_json::from_str(&data)?;
            account_removal::unlink(ctx.db, &mut data)?;
            let save = format!("UPDATE {table} SET data=? WHERE rowid=?");
            ctx.db.execute(&save, params![serde_json::to_string(&data)?, row])?;
        }
    }
    ctx.db.execute(
        &format!("UPDATE entries SET owner=?3,version=version+1,updated=?4 WHERE {WORKSPACE}"),
        params![ctx.wid, address, taker, now()],
    )?;
    // Chats, pages, files and knowledge inside a room go to whoever owns that room.
    ctx.db.execute(
        "UPDATE entries SET version=version+1,owner=(SELECT r.owner FROM entries r WHERE r.kind='room' \
         AND r.id=json_extract(entries.data,'$.room')) WHERE workspace=?1 AND owner=?2 AND scope='room' \
         AND kind IN ('thread','artifact','knowledge') AND EXISTS(SELECT 1 FROM entries r WHERE r.kind='room' \
         AND r.id=json_extract(entries.data,'$.room') AND r.owner<>?2)",
        params![ctx.wid, address],
    )?;
    Ok(())
}

/// Ends a membership: access and running work at once, shared things to `takeover`.
pub fn remove(ctx: &Ctx, p: Removal) -> Result<()> {
    let address = p.address.to_string();
    removable(ctx, &address)?;
    let takers = takers(ctx, &address)?;
    let taker = p.takeover.map(Line::into_string).or_else(|| takers.first().cloned()).unwrap_or_default();
    valid(takers.contains(&taker), "Choose the owner or an administrator to take over.")?;
    actions::add(ctx, &actions::Act {
        kind: "setting",
        destination: "Workspace membership",
        decision: "removed by you",
        outcome: "changed",
        ..actions::Act::default()
    })?;
    let departing = ctx.as_member(&address)?;
    stop_work(&departing)?;
    pass_rooms(&departing, &taker)?;
    workspaces::remove_member(ctx, &address)?;
    // What they invited others to would outlast their own access.
    ctx.db.execute("DELETE FROM invitations WHERE workspace=? AND inviter=?", params![ctx.wid, address])?;
    account_removal::pass_schedules(ctx.db, ctx.config, &address, Some((&ctx.wid, &taker)), SCHEDULE_REASON)?;
    pass_entries(ctx, &address, &taker)?;
    // The card promises thirty days from now, also for somebody who was switched off before.
    ctx.db.execute("INSERT OR REPLACE INTO departures VALUES(?,?,?)", params![ctx.wid, address, now()])?;
    ctx.touch()
}

/// What was private to a removed person goes. What they wrote into shared rooms stays there.
fn erase(db: &Connection, wid: &str, address: &str) -> Result<()> {
    // A removed person's shared rooms have a new owner by now. Those of one who is switched off stay.
    let rooms = format!(
        "DELETE FROM entries WHERE workspace=?1 AND scope='room' AND json_extract(data,'$.room') IN \
         (SELECT id FROM entries WHERE workspace=?1 AND owner=?2 AND kind='room' AND NOT {SHARED_ROOM})"
    );
    let private = format!(
        "DELETE FROM entries WHERE workspace=?1 AND owner=?2 AND scope='private' \
         AND NOT (kind='room' AND {SHARED_ROOM})"
    );
    for sql in [
        rooms.as_str(),
        private.as_str(),
        "DELETE FROM submissions WHERE workspace=?1 AND actor=?2",
        "DELETE FROM departures WHERE workspace=?1 AND address=?2",
        "DELETE FROM deleted_files WHERE workspace=?1 AND owner=?2",
    ] {
        db.execute(sql, params![wid, address])?;
    }
    Ok(())
}

/// Deletes what has been closed for thirty days. An invitation sent within them holds it until the
/// invitation is answered or lapses.
pub fn purge(db: &Connection, at: i64) -> Result<()> {
    let due = db
        .prepare_cached(
            "SELECT workspace,address FROM departures d WHERE at<=?1 AND NOT EXISTS(SELECT 1 FROM invitations i \
             WHERE i.workspace=d.workspace AND i.address=d.address AND i.created<=d.at+?2 AND i.created>?3)",
        )?
        .query_map([at - KEPT, KEPT, at - workspaces::INVITED_FOR], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (wid, address) in due {
        erase(db, &wid, &address)?;
    }
    Ok(())
}

/// Where this person is a member.
fn memberships(db: &Connection, address: &str) -> Result<Vec<String>> {
    let mut mine = db.prepare_cached("SELECT workspace FROM members WHERE address=?")?;
    Ok(mine.query_map([address], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// A person of a server is switched off and stays a member: their runs and schedules stop at once, and
/// what is private to them is deleted [`KEPT`] later unless they are switched on again.
pub(crate) fn switched_off(db: &Connection, config: &Arc<Config>, address: &str, at: i64) -> Result<()> {
    for wid in memberships(db, address)? {
        stop_work(&Ctx::new(db, &wid, address, config)?)?;
        let running = "SELECT id FROM entries WHERE workspace=? AND owner=? AND kind='schedule' \
                       AND json_extract(data,'$.enabled')=1";
        let schedules = db
            .prepare_cached(running)?
            .query_map(params![wid, address], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for id in schedules {
            schedules::stop_with(db, &wid, &id, OFF_REASON)?;
        }
        db.execute("INSERT OR IGNORE INTO departures VALUES(?,?,?)", params![wid, address, at])?;
        crate::team::ended_with(&Ctx::new(db, &wid, address, config)?, address)?;
    }
    Ok(())
}

/// Switched on again. What has not reached its time is theirs as before; nothing starts by itself.
pub(crate) fn switched_on(db: &Connection, config: &Arc<Config>, address: &str, at: i64) -> Result<()> {
    purge(db, at)?;
    for wid in memberships(db, address)? {
        db.execute("DELETE FROM departures WHERE workspace=? AND address=?", params![wid, address])?;
        // Their Mercury went with the rest if the time had passed, and a window needs one.
        agents::lead(&Ctx::new(db, &wid, address, config)?)?;
    }
    Ok(())
}

/// The person joined again. What was kept is theirs once more, unless its time has passed.
pub fn returned(db: &Connection, wid: &str, address: &str) -> Result<()> {
    purge(db, now())?;
    db.execute("DELETE FROM departures WHERE workspace=? AND address=?", params![wid, address])?;
    Ok(())
}
