//! Account and membership changes. Identities are supplied by the trusted host.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use regex::Regex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::error::{Error, Result, allow, require, stale, valid};
use crate::fields::{Edit, Line, List, Text, parse};
use crate::module::{Action, Module};
use crate::store::{Config, Ctx, exists, now, uid};
use crate::{agents, folders, imports, jobs, room_tasks, sites, updates};

static ADDRESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[^\s@]{1,80}@[^\s@.]{1,80}(?:\.[^\s@.]{1,50})+$").expect("address"));

pub const LOCAL: &str = "local@example.invalid";

pub fn address(value: &str) -> Result<String> {
    let value = value.to_lowercase().trim().to_string();
    valid(ADDRESS.is_match(&value), "Enter a valid email address.")?;
    Ok(value)
}

/// No passwords, access codes, tokens or provider grants are minted here.
pub fn introduce(db: &Connection, actor: &str) -> Result<()> {
    let name = if actor == LOCAL { "You" } else { actor.split('@').next().unwrap_or(actor) };
    db.execute("INSERT OR IGNORE INTO accounts(address,name) VALUES(?,?)", params![actor, name])?;
    Ok(())
}

/// The profile, workspaces and open invitations of one account (optionally scoped to one `tenant_id`).
pub fn session(db: &Connection, actor: &str) -> Result<Map<String, Value>> {
    session_for_tenant(db, actor, None)
}

pub fn session_for_tenant(db: &Connection, actor: &str, tenant_id: Option<&str>) -> Result<Map<String, Value>> {
    introduce(db, actor)?;
    let user = db.query_row("SELECT address,name,prefs,revision,instance FROM accounts WHERE address=?", [actor], |r| {
        let prefs: String = r.get(2)?;
        Ok((
            json!({
                "address": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "prefs": {},
                "revision": r.get::<_, i64>(3)?, "instance": r.get::<_, String>(4)?,
            }),
            prefs,
        ))
    })?;
    let (mut user, prefs) = user;
    user["prefs"] = serde_json::from_str(&prefs)?;
    let workspaces: Vec<Value> = if let Some(tid) = tenant_id {
        db.prepare_cached(
            "SELECT w.id,w.name,m.role,w.revision FROM members m JOIN workspaces w ON m.workspace=w.id \
             WHERE m.address=? AND w.tenant_id=? ORDER BY w.created",
        )?
        .query_map(params![actor, tid], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "role": r.get::<_, String>(2)?,
                "revision": r.get::<_, i64>(3)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        db.prepare_cached(
            "SELECT w.id,w.name,m.role,w.revision FROM members m JOIN workspaces w ON m.workspace=w.id \
             WHERE m.address=? ORDER BY w.created",
        )?
        .query_map([actor], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "role": r.get::<_, String>(2)?,
                "revision": r.get::<_, i64>(3)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let invitations: Vec<Value> = if let Some(tid) = tenant_id {
        db.prepare_cached(
            "SELECT w.id,w.name,i.role,i.created,i.inviter FROM invitations i JOIN workspaces w ON w.id=i.workspace \
             WHERE i.address=? AND w.tenant_id=?",
        )?
        .query_map(params![actor, tid], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "role": r.get::<_, String>(2)?,
                "created": r.get::<_, i64>(3)?, "inviter": r.get::<_, String>(4)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        db.prepare_cached(
            "SELECT w.id,w.name,i.role,i.created,i.inviter FROM invitations i JOIN workspaces w ON w.id=i.workspace \
             WHERE i.address=?",
        )?
        .query_map([actor], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "role": r.get::<_, String>(2)?,
                "created": r.get::<_, i64>(3)?, "inviter": r.get::<_, String>(4)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    Ok(Map::from_iter([
        ("user".to_string(), user),
        ("workspaces".to_string(), workspaces.into()),
        ("invitations".to_string(), invitations.into()),
    ]))
}

pub fn create_workspace(db: &Connection, config: &Arc<Config>, actor: &str, name: &str) -> Result<String> {
    create_workspace_for_tenant(db, config, actor, workspace_core::tenant::LOCAL_TENANT_ID, name)
}

/// Creates a workspace bound strictly to `tenant_id`, enforcing `tenant_quotas.max_workspaces`.
pub fn create_workspace_for_tenant(
    db: &Connection,
    config: &Arc<Config>,
    actor: &str,
    tenant_id: &str,
    name: &str,
) -> Result<String> {
    let name = name.trim();
    let fits = (1..=80).contains(&name.chars().count());
    valid(fits, "Choose a workspace name of up to 80 characters.")?;
    crate::tenancy::enforce_workspace_quota(db, tenant_id)?;
    introduce(db, actor)?;
    let id = uid();
    db.execute(
        "INSERT INTO workspaces(id,name,created,tenant_id) VALUES(?,?,?,?)",
        params![id, name, now(), tenant_id],
    )?;
    db.execute("INSERT INTO members(workspace,address,role) VALUES(?,?,'owner')", params![id, actor])?;
    agents::lead(&Ctx::new(db, &id, actor, config)?)?;
    Ok(id)
}

/// Creates a workspace row + owner membership inside an existing DB transaction (used by tenant control plane).
pub fn create_workspace_in_db(db: &Connection, actor: &str, name: &str) -> Result<String> {
    let id = uid();
    db.execute(
        "INSERT OR IGNORE INTO accounts(address, name, prefs, instance) VALUES(?, ?, '{}', ?)",
        params![actor, actor, uid()],
    )?;
    db.execute("INSERT INTO workspaces(id,name,created) VALUES(?,?,?)", params![id, name, now()])?;
    db.execute("INSERT INTO members(workspace,address,role) VALUES(?,?,'owner')", params![id, actor])?;
    Ok(id)
}

pub fn answer_invite(db: &Connection, config: &Arc<Config>, actor: &str, wid: &str, accept: bool) -> Result<()> {
    let role: Option<String> = db
        .query_row("SELECT role FROM invitations WHERE workspace=? AND address=?", params![wid, actor], |r| r.get(0))
        .optional()?;
    let role = role.ok_or_else(|| Error::new(404, "No pending invitation for this account."))?;
    db.execute("DELETE FROM invitations WHERE workspace=? AND address=?", params![wid, actor])?;
    db.execute("UPDATE workspaces SET revision=revision+1 WHERE id=?", [wid])?;
    if accept {
        db.execute("INSERT INTO members(workspace,address,role) VALUES(?,?,?)", params![wid, actor, role])?;
        agents::lead(&Ctx::new(db, wid, actor, config)?)?;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rename {
    name: Text<1, 80>,
    previous: Line,
}

fn rename(ctx: &Ctx, p: Rename) -> Result<()> {
    allow(ctx.admin)?;
    if *p.previous != *ctx.name {
        return stale();
    }
    ctx.db.execute("UPDATE workspaces SET name=? WHERE id=?", params![&*p.name, ctx.wid])?;
    ctx.touch()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Invited {
    #[default]
    Member,
    Admin,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Invite {
    address: Line,
    #[serde(default)]
    role: Invited,
}

fn invited_role(ctx: &Ctx, address: &str) -> Result<Option<String>> {
    Ok(ctx
        .db
        .prepare_cached("SELECT role FROM invitations WHERE workspace=? AND address=?")?
        .query_row(params![ctx.wid, address], |r| r.get(0))
        .optional()?)
}

fn invite(ctx: &Ctx, p: Invite) -> Result<()> {
    let owner = ctx.role == "owner";
    allow(ctx.admin && (owner || p.role == Invited::Member))?;
    let address = address(&p.address)?;
    valid(ctx.member(&address)?.is_none(), "This person is already a member.")?;
    allow(owner || invited_role(ctx, &address)?.is_none_or(|role| role == "member"))?;
    let role = if p.role == Invited::Admin { "admin" } else { "member" };
    ctx.db.execute(
        "INSERT OR REPLACE INTO invitations VALUES(?,?,?,?,?)",
        params![ctx.wid, address, role, now(), ctx.actor],
    )?;
    ctx.touch()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Person {
    address: Line,
}

fn revoke(ctx: &Ctx, p: Person) -> Result<()> {
    let role = invited_role(ctx, &p.address)?;
    allow(ctx.admin && role.is_some_and(|role| ctx.role == "owner" || role == "member"))?;
    ctx.db.execute("DELETE FROM invitations WHERE workspace=? AND address=?", params![ctx.wid, &*p.address])?;
    ctx.touch()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Role {
    Member,
    Admin,
    Owner,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NewRole {
    address: Line,
    role: Role,
}

fn change_role(ctx: &Ctx, p: NewRole) -> Result<()> {
    allow(ctx.role == "owner" && *ctx.actor != *p.address && ctx.member(&p.address)?.is_some())?;
    if p.role == Role::Member {
        updates::cancel_audits(ctx, Some(&p.address))?;
        for mut website in ctx.all("website")? {
            if website.scope == "workspace" && website.owner == *p.address {
                sites::cancel_website(&mut website, "The creator is no longer a workspace manager.");
                ctx.save(&mut website)?;
            }
        }
    }
    let set = "UPDATE members SET role=? WHERE workspace=? AND address=?";
    if p.role == Role::Owner {
        ctx.db.execute(set, params!["admin", ctx.wid, ctx.actor])?;
    }
    let role = match p.role {
        Role::Member => "member",
        Role::Admin => "admin",
        Role::Owner => "owner",
    };
    ctx.db.execute(set, params![role, ctx.wid, &*p.address])?;
    ctx.touch()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reporting {
    address: Line,
    #[serde(default)]
    manager: Option<Line>,
}

fn report(ctx: &Ctx, p: Reporting) -> Result<()> {
    allow(ctx.admin && ctx.member(&p.address)?.is_some())?;
    let manager = p.manager.map(Line::into_string).filter(|m| !m.is_empty());
    let mut seen = vec![p.address.to_string()];
    let mut at = manager.clone();
    while let Some(person) = at.filter(|person| !person.is_empty()) {
        let (_, next) = ctx.member(&person)?.ok_or_else(|| Error::new(422, "Choose a workspace member."))?;
        valid(!seen.contains(&person), "A reporting line can’t form a circle.")?;
        seen.push(person);
        at = next;
    }
    ctx.db.execute(
        "UPDATE members SET manager=? WHERE workspace=? AND address=?",
        params![manager, ctx.wid, &*p.address],
    )?;
    ctx.touch()
}

/// End a membership. Private work stops, shared rooms continue without the person.
pub fn remove_member(ctx: &Ctx, address: &str) -> Result<()> {
    let row = ctx.member(address)?;
    let removable = |role: &str| role != "owner" && (ctx.role == "owner" || (ctx.admin && role == "member"));
    let Some((_, manager)) = row.filter(|(role, _)| removable(role)) else { return allow(false) };
    updates::cancel_audits(ctx, Some(address))?;
    // Remove room access and pending decisions before removing membership. This also covers rooms
    // and private jobs the removing administrator cannot normally see.
    let departing = ctx.as_member(address)?;
    for mut item in departing.everything()? {
        if item.owner != address {
            continue;
        }
        match item.kind.as_str() {
            "discovery" | "welcome" => departing.delete(&item)?,
            // Stopping one job can already have stopped or changed another.
            "job" => jobs::interrupt(&departing, &mut departing.find(&item.id)?, "Membership ended.")?,
            "import" if ["queued", "paused", "failed"].contains(&item.text("status")) => {
                imports::cancel_import(&departing, &mut item)?;
            }
            "folder" => folders::retire(&departing, &mut item)?,
            "website" => {
                sites::cancel_website(&mut item, "Membership ended.");
                departing.save(&mut item)?;
            }
            "source" if item.has("webDue") => {
                item.set("cadence", "By hand").set("webDue", 0);
                departing.save(&mut item)?;
            }
            "schedule" => {
                item.set("enabled", false);
                departing.save(&mut item)?;
            }
            _ => {}
        }
    }
    for mut room in departing.all("room")? {
        if room.contains("members", address) {
            agents::stop_dependent(&departing, &room.id, "A member left the workspace.", true, "")?;
            room_tasks::retire(&departing, &room, &HashSet::from([address.to_string()]))?;
            let members: Vec<_> = room.strings("members").into_iter().filter(|m| m != address).collect();
            room.set("members", members);
            departing.save(&mut room)?;
        } else if room.owner == address {
            let leaving = room.strings("members").into_iter().chain([address.to_string()]).collect();
            room_tasks::retire(&departing, &room, &leaving)?;
            if !room.has("shared") {
                continue;
            }
            agents::stop_dependent(&departing, &room.id, "The owner left the workspace.", true, "")?;
            room.set("members", json!([])).set("shared", false);
            departing.save(&mut room)?;
        }
    }
    for mut group in ctx.all("group")? {
        if group.contains("people", address) {
            let people: Vec<_> = group.strings("people").into_iter().filter(|p| p != address).collect();
            group.set("people", people);
            ctx.save(&mut group)?;
        }
    }
    ctx.db.execute(
        "UPDATE entries SET data=json_remove(data,'$.reports'), version=version+1 \
         WHERE kind='agent' AND workspace=? AND json_extract(data,'$.reports')=?",
        params![ctx.wid, address],
    )?;
    ctx.db.execute(
        "UPDATE members SET manager=? WHERE workspace=? AND manager=?",
        params![manager, ctx.wid, address],
    )?;
    ctx.db.execute("DELETE FROM members WHERE workspace=? AND address=?", params![ctx.wid, address])?;
    ctx.touch()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    #[serde(default)]
    id: Option<Line>,
    #[serde(default)]
    version: i64,
    name: Text<1, 80>,
    #[serde(default)]
    people: List<Line, 0, 500>,
}

fn save_group(ctx: &Ctx, p: Group) -> Result<Value> {
    allow(ctx.admin)?;
    let mut people: Vec<String> = vec![];
    for person in p.people.0 {
        valid(ctx.member(&person)?.is_some(), "Select members of this workspace.")?;
        if !people.contains(&person.to_string()) {
            people.push(person.into_string());
        }
    }
    let data = json!({"name": p.name, "people": people});
    let Some(id) = p.id.filter(|id| !id.is_empty()) else {
        return Ok(ctx.create("group", data, "workspace")?.view());
    };
    let mut group = ctx.at(&id, "group", p.version)?;
    group.update(data);
    ctx.save(&mut group)?;
    Ok(group.view())
}

fn delete_group(ctx: &Ctx, p: Edit) -> Result<()> {
    allow(ctx.admin)?;
    ctx.delete(&ctx.at(&p.id, "group", p.version.0)?)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Delete {
    name: Line,
    revision: i64,
}

fn delete(ctx: &Ctx, p: Delete) -> Result<()> {
    allow(ctx.role == "owner")?;
    valid(*ctx.name == *p.name, "Enter the full workspace name to confirm.")?;
    if ctx.revision != p.revision {
        return stale();
    }
    let held = exists(
        ctx.db,
        "SELECT 1 FROM legal_holds h JOIN workspaces w ON w.tenant_id = h.tenant_id \
         WHERE w.id=? AND h.released_at=0 AND (h.workspace_id='' OR h.workspace_id=w.id)",
        [&ctx.wid],
    )?;
    require(
        !held,
        409,
        "This workspace is protected by an active compliance Legal Hold and cannot be deleted.",
    )?;
    ctx.db.execute("DELETE FROM workspaces WHERE id=?", [&ctx.wid])?;
    Ok(())
}

/// Addresses, roles, managers and profile labels of everyone in the workspace.
pub fn members(ctx: &Ctx) -> Result<Vec<Value>> {
    let members = ctx
        .db
        .prepare_cached(
            "SELECT m.address,m.role,m.manager,a.name,json_extract(a.prefs,'$.title') FROM members m \
             JOIN accounts a ON a.address=m.address WHERE m.workspace=? ORDER BY m.rowid",
        )?
        .query_map([&ctx.wid], |r| {
            Ok(json!({
                "address": r.get::<_, String>(0)?, "role": r.get::<_, String>(1)?,
                "manager": r.get::<_, Option<String>>(2)?, "name": r.get::<_, String>(3)?,
                "title": r.get::<_, Option<String>>(4)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(members)
}

/// Pending invitations. Only owners and administrators see them.
pub fn invitations(ctx: &Ctx) -> Result<Vec<Value>> {
    if !ctx.admin {
        return Ok(vec![]);
    }
    let invitations = ctx
        .db
        .prepare_cached("SELECT address,role,created,inviter FROM invitations WHERE workspace=?")?
        .query_map([&ctx.wid], |r| {
            Ok(json!({
                "address": r.get::<_, String>(0)?, "role": r.get::<_, String>(1)?, "created": r.get::<_, i64>(2)?,
                "inviter": r.get::<_, String>(3)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(invitations)
}

fn done(result: Result<()>) -> Result<Value> {
    result.map(|()| Value::Null)
}

pub static MODULE: Module = Module {
    name: "workspaces",
    actions: &[
        Action { name: "workspace.rename", run: |c, v| done(rename(c, parse(v)?)) },
        Action { name: "workspace.delete", run: |c, v| done(delete(c, parse(v)?)) },
        Action { name: "people.invite", run: |c, v| done(invite(c, parse(v)?)) },
        Action { name: "people.revoke", run: |c, v| done(revoke(c, parse(v)?)) },
        Action { name: "people.role", run: |c, v| done(change_role(c, parse(v)?)) },
        Action { name: "people.report", run: |c, v| done(report(c, parse(v)?)) },
        Action {
            name: "people.remove",
            run: |c, v| {
                let person: Person = parse(v)?;
                done(remove_member(c, &person.address))
            },
        },
        Action { name: "group.save", run: |c, v| save_group(c, parse(v)?) },
        Action { name: "group.delete", run: |c, v| done(delete_group(c, parse(v)?)) },
    ],
    ..Module::NONE
};
