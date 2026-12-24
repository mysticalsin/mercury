//! Private and shared rooms. Roster changes and dependent jobs commit together.

use std::collections::{BTreeMap, HashSet};

use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::agents::Permission;
use crate::catalog::{CATALOG, Specialist, TEAM_RELEASE};
use crate::entry::clip;
use crate::fields::{Edit, Line, List, Text, parse};
use crate::jobs::{finish, step};
use crate::{Action, Command, Ctx, Entry, Module, Next, Result, agents, allow, brain, require, room_guests, room_rules,
    room_tasks, schedules};
use crate::{stale, valid};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Location {
    #[default]
    #[serde(rename = "Agent default")]
    Agent,
    Local,
}

/// Everything the room editor submits. Also how other features create and change rooms.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Room {
    #[serde(default)]
    pub id: Line,
    #[serde(default)]
    pub version: i64,
    pub name: Text<1, 100>,
    pub agents: List<Line, 1, 12>,
    #[serde(default)]
    pub members: List<Line, 0, 49>,
    #[serde(default)]
    pub share_agents: List<Edit, 0, 12>,
    #[serde(default)]
    pub lead: Line,
    #[serde(default)]
    pub goal: Text<0, 4000>,
    #[serde(default)]
    pub rules: Text<0, 10000>,
    #[serde(default)]
    pub shared: bool,
    #[serde(default)]
    pub reports: Line,
    #[serde(default)]
    pub location: Location,
    #[serde(default)]
    pub permission: Permission,
    /// Agents held to less than their own permission in this room. Left out, it stays as it is.
    #[serde(default)]
    pub access: Option<BTreeMap<String, Permission>>,
    /// Outside agents invited here. Left out, they stay as they are.
    #[serde(default)]
    pub guests: Option<List<Line, 0, 5>>,
    /// The planning run this room was made from.
    #[serde(default)]
    pub plan: Line,
}

fn texts<const MIN: usize, const MAX: usize>(items: &List<Line, MIN, MAX>) -> Vec<String> {
    items.0.iter().map(|item| item.to_string()).collect()
}

fn unique(items: &[String]) -> bool {
    items.iter().collect::<HashSet<_>>().len() == items.len()
}

/// Create or edit a room. `approved_job` names a reviewed request, which is the only way someone
/// other than the owner may change a shared room, and only to add people, agents or a new name.
pub fn save(ctx: &Ctx, p: Room, approved_job: &str) -> Result<Entry> {
    let existing = match p.id.is_empty() {
        true => None,
        false => Some(ctx.at(&p.id, "room", p.version)?),
    };
    let owner = existing.as_ref().map_or_else(|| ctx.actor.clone(), |room| room.owner.clone());
    let (mut roster, members) = (texts(&p.agents), texts(&p.members));
    if let Some(room) = existing.as_ref().filter(|_| owner != ctx.actor) {
        allow(!approved_job.is_empty() && room.has("shared") && p.shared && p.share_agents.0.is_empty())?;
        let kept = |key: &str, next: &[String]| room.strings(key).iter().all(|item| next.contains(item));
        allow(kept("members", &members) && kept("agents", &roster) && p.access.is_none() && p.guests.is_none())?;
        let same = |key: &str, value: &Value| {
            room.get(key).as_str().unwrap_or("").trim() == value.as_str().unwrap_or("").trim()
        };
        allow(
            [
                ("goal", json!(p.goal)),
                ("lead", json!(p.lead)),
                ("rules", json!(p.rules)),
                ("reports", json!(p.reports)),
                ("location", json!(p.location)),
                ("permission", json!(p.permission)),
            ]
            .iter()
            .all(|(key, value)| same(key, value)),
        )?;
    }
    valid(p.reports.is_empty() || ctx.member(&p.reports)?.is_some(), "Choose someone in the workspace.")?;
    valid(unique(&roster), "Remove duplicate agents.")?;
    valid(p.lead.is_empty() || roster.iter().any(|a| *a == *p.lead), "Choose a room participant as lead.")?;
    let mut here = !members.contains(&owner);
    for person in &members {
        here = here && ctx.member(person)?.is_some();
    }
    valid(here, "Choose teammates from this workspace.")?;
    valid(unique(&members), "Remove duplicate people.")?;
    valid(1 + roster.len() + members.len() <= 50, "Choose up to 50 people and agents, including yourself.")?;
    if let Some(room) = existing.as_ref().filter(|room| room.has(crate::team::FIELD)) {
        let kept = room.strings("members");
        let same = kept.len() == members.len() && kept.iter().all(|person| members.contains(person));
        valid(same, "This room follows its team. Change the team, or stop sharing the room with it.")?;
    }
    let teamed = existing.as_ref().is_some_and(|room| room.has(crate::team::FIELD));
    let shared = p.shared || !members.is_empty() || teamed;
    valid(!shared || p.permission != Permission::Free, "Shared rooms require review before saving.")?;
    // Sharing a room never publishes a specialist on its own. The explicit selections carry the
    // version of the instructions reviewed in the form and commit together with the room.
    if !p.share_agents.0.is_empty() {
        allow(ctx.admin)?;
        let selected: HashSet<&str> = p.share_agents.0.iter().map(|item| &*item.id).collect();
        let listed = selected.iter().all(|id| roster.iter().any(|a| a == id));
        valid(shared && listed && selected.len() == p.share_agents.0.len(), "Review the agents being added to the shared room.")?;
        for item in &p.share_agents.0 {
            let agent = ctx.own_at(&item.id, "agent", item.version.0)?;
            valid(!agent.has("lead") && agent.scope == "private", "Choose a private specialist.")?;
            let mut changes = Map::new();
            changes.insert("scope".into(), "workspace".into());
            agents::change(ctx, &item.id, item.version.0, changes)?;
        }
    }
    for key in &roster {
        let agent = agents::available(ctx, key)?;
        let allowed = !shared || agent.scope == "workspace";
        require(allowed, 422, &format!("Share {} with the workspace or remove it first.", agent.text("name")))?;
    }
    if !p.plan.is_empty() {
        let job = ctx.own(&p.plan, "job")?;
        let fits = existing.is_none() && job.data.contains_key("roomPlan") && job.text("status") == "completed";
        valid(fits, "Choose a room plan.")?;
        valid(!ctx.all("roomSetup")?.iter().any(|item| item.text("job") == &*p.plan), "This plan was already used.")?;
    }
    let lead = if p.lead.is_empty() { roster.first().cloned().unwrap_or_default() } else { p.lead.to_string() };
    let access = p.access.map(|mut access| {
        access.retain(|id, _| roster.contains(id));
        access
    });
    let narrow = access.as_ref().is_none_or(|a| a.values().all(|level| *level != Permission::Free));
    valid(narrow, "A room can only hold an agent to less than its own permission.")?;
    let guests = match &p.guests {
        Some(ids) => Some(room_guests::invited(ctx, &texts(ids), existing.as_ref(), &roster)?),
        None => None,
    };
    let mut data = json!({
        "name": p.name, "agents": std::mem::take(&mut roster), "members": members, "lead": lead, "goal": p.goal,
        "rules": p.rules, "shared": shared, "reports": p.reports, "location": p.location,
        "permission": p.permission,
    });
    if let Some(access) = access {
        data["access"] = json!(access);
    }
    if let Some(guests) = guests {
        data["guests"] = guests;
    }
    if let Some(mut room) = existing {
        const POLICY: [&str; 7] = ["agents", "members", "lead", "shared", "rules", "location", "permission"];
        let held = |value: &Value| value.as_object().cloned().unwrap_or_default();
        let access = data.get("access").is_some_and(|access| held(room.get("access")) != held(access));
        if access || POLICY.iter().any(|key| *room.get(key) != data[*key]) {
            agents::stop_dependent(ctx, &room.id, "Room participants or policy changed.", true, approved_job)?;
        }
        let leaving =
            room.strings("members").into_iter().filter(|m| !members_of(&data).contains(m)).collect();
        room_tasks::retire(ctx, &room, &leaving)?;
        room.update(data);
        ctx.save_with_history(&mut room)?;
        return Ok(room);
    }
    let room = ctx.create("room", data, "private")?;
    agents::main(ctx, &room)?;
    if !p.plan.is_empty() {
        ctx.create("roomSetup", json!({"job": p.plan, "target": room.id}), "private")?;
    }
    Ok(room)
}

fn members_of(data: &Value) -> Vec<String> {
    data["members"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(String::from)).collect()
}

fn leave(ctx: &Ctx, p: Edit) -> Result<()> {
    let mut room = ctx.at(&p.id, "room", p.version.0)?;
    require(room.owner != ctx.actor, 403, "The room’s owner can delete it instead.")?;
    let teamed = "You are in this room through a team. An administrator can take you out of the team.";
    require(!room.has(crate::team::FIELD), 409, teamed)?;
    agents::stop_dependent(ctx, &room.id, "Room participants changed.", true, "")?;
    room_tasks::retire(ctx, &room, &HashSet::from([ctx.actor.clone()]))?;
    let members: Vec<_> = room.strings("members").into_iter().filter(|m| *m != ctx.actor).collect();
    room.set("members", members);
    ctx.save(&mut room)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Delete {
    id: Line,
    version: i64,
    name: Line,
}

/// Delete an owned room with everything in it. The caller typed the room's exact name.
pub fn delete(ctx: &Ctx, id: &str, version: i64, name: &str) -> Result<()> {
    let room = ctx.own(id, "room")?;
    if room.version != version {
        return stale();
    }
    valid(name == room.text("name"), "Type the exact room name to confirm.")?;
    agents::stop_dependent(ctx, id, "Room deleted.", true, "")?;
    ctx.db.execute(
        "DELETE FROM entries WHERE workspace=? AND scope='room' AND json_extract(data,'$.room')=?",
        params![ctx.wid, id],
    )?;
    ctx.delete(&room)
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Role {
    name: Text<1, 64>,
    purpose: Text<1, 1800>,
    #[serde(default = "star")]
    face: Line,
}

fn star() -> Line {
    Line::new("star")
}

fn local() -> Line {
    Line::new("Local")
}

fn utc() -> Line {
    Line::new("UTC")
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Team {
    template: Line,
    #[serde(default)]
    custom: List<Role, 0, 12>,
    #[serde(default)]
    goal: Text<0, 1800>,
    name: Text<1, 100>,
    #[serde(default)]
    shared: bool,
    #[serde(default)]
    choices: BTreeMap<String, String>,
    #[serde(default)]
    names: BTreeMap<String, String>,
    #[serde(default)]
    tools: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    lead: Line,
    #[serde(default)]
    proposal: Line,
    #[serde(default = "local")]
    location: Line,
    #[serde(default = "utc")]
    zone: Line,
    #[serde(default)]
    schedules: List<Line, 0, 8>,
    /// What each new member may do per app, by role and app name.
    #[serde(default)]
    access: BTreeMap<String, BTreeMap<String, String>>,
}

impl Team {
    /// A listed team with its default roles, each renamed as given.
    pub fn listed(template: &str, name: &str, names: BTreeMap<String, String>) -> Self {
        Self {
            template: Line::new(template),
            name: Text::new(name),
            names,
            location: local(),
            zone: utc(),
            ..Self::default()
        }
    }
}

fn listed_team(name: &str) -> Option<&'static Value> {
    CATALOG["teams"].as_array()?.iter().find(|team| team["name"] == name)
}

struct Plan {
    purpose: String,
    roles: Vec<Specialist>,
    schedules: Vec<Value>,
    custom: bool,
}

fn plan(p: &Team) -> Result<Plan> {
    if !p.custom.0.is_empty() {
        let fits = p.proposal.is_empty() && p.template.is_empty() && !p.goal.is_empty();
        valid(fits, "Describe the team’s goal.")?;
        let names: Vec<String> = p.custom.0.iter().map(|role| role.name.to_lowercase()).collect();
        valid(unique(&names), "Choose different names for each role.")?;
        let roles = p.custom.0.iter().map(|role| Specialist {
            name: role.name.to_string(),
            group: String::new(),
            face: role.face.to_string(),
            title: role.name.to_string(),
            purpose: role.purpose.to_string(),
            task: "brief".into(),
            ..Specialist::default()
        });
        return Ok(Plan { purpose: p.goal.to_string(), roles: roles.collect(), schedules: vec![], custom: true });
    }
    let team = listed_team(&p.template);
    valid(team.is_some(), "Choose a team from the catalog.")?;
    let team = team.cloned().unwrap_or_default();
    Ok(Plan {
        purpose: team["purpose"].as_str().unwrap_or("").into(),
        roles: serde_json::from_value(team["agents"].clone())?,
        schedules: team["schedules"].as_array().cloned().unwrap_or_default(),
        custom: false,
    })
}

/// Hire a team and open its room. Returns `{room, roster}`.
pub fn hire_team(ctx: &Ctx, p: Team) -> Result<Value> {
    let team = plan(&p)?;
    valid(&*p.location == "Local", "Only local execution is connected.")?;
    valid(!p.shared || ctx.admin, "Only an admin can add shared agents.")?;
    let roles: Vec<&str> = team.roles.iter().map(|role| &*role.name).collect();
    let first = roles.first().copied().unwrap_or("");
    valid(p.lead.is_empty() || &*p.lead == first, "The team includes its lead.")?;
    valid(p.choices.get(first).is_none_or(|choice| choice == "new"), "Hire a new team lead.")?;
    let mut named = p.choices.keys().chain(p.names.keys()).chain(p.tools.keys()).chain(p.access.keys());
    let known = named.all(|k| roles.contains(&k.as_str()));
    valid(known, "Unknown team role.")?;
    if !p.proposal.is_empty() {
        let job = ctx.own(&p.proposal, "job")?;
        let open = job.text("teamProposal") == &*p.template && job.text("status") == "completed";
        valid(open, "Open this team's proposal in chat.")?;
        let used = ctx.all("hire")?.iter().any(|link| link.text("job") == &*p.proposal);
        valid(!used, "This team was already hired.")?;
    }
    let mut roster = Map::new();
    let mut members = Vec::new();
    let mut hired = Vec::new();
    for role in &team.roles {
        let label = &role.name;
        let choice = p.choices.get(label).map_or("new", String::as_str);
        if choice == "skip" {
            continue;
        }
        let chosen = p.access.get(label);
        let fits = chosen.is_none_or(|a| choice == "new" && a.keys().all(|app| role.apps.contains(app)));
        valid(fits, "Set app access only for the apps of a new agent’s job.")?;
        let agent = if choice == "new" {
            let agent = agents::hire_role(ctx, role, !team.custom, p.shared)?;
            let mut changes = Map::new();
            if p.names.contains_key(label) || p.tools.contains_key(label) {
                let name = p.names.get(label).unwrap_or(label);
                changes.insert("name".into(), name.as_str().into());
                let tools = p.tools.get(label).cloned().unwrap_or_else(|| agent.strings("tools"));
                changes.insert("tools".into(), tools.into());
            }
            if let Some(chosen) = chosen {
                changes.insert("apps".into(), agents::app_uses(role, chosen));
            }
            let agent = match changes.is_empty() {
                true => agent,
                false => agents::change(ctx, &agent.id, agent.version, changes)?,
            };
            hired.push(agent.id.clone());
            agent
        } else {
            agents::available(ctx, choice)?
        };
        roster.insert(label.clone(), agent.id.clone().into());
        members.push(agent.id);
    }
    let lead = roster.get(&*p.lead).and_then(Value::as_str).unwrap_or("").to_string();
    valid(!members.is_empty() && (p.lead.is_empty() || !lead.is_empty()), "Keep at least one agent to lead the room.")?;
    valid(unique(&members), "Choose a different agent for each role.")?;
    let room = Room {
        name: p.name.clone(),
        agents: List(members.iter().map(|id| Line::new(id)).collect()),
        shared: p.shared,
        lead: Line::new(&lead),
        goal: Text::new(&team.purpose),
        ..Room::default()
    };
    let mut room = save(ctx, room, "")?;
    room.set("template", &*p.template).set("roster", roster.clone()).set("teamVersion", TEAM_RELEASE);
    room.set("intro", introduction(ctx, &members, &lead)?);
    ctx.save(&mut room)?;
    let wanted = texts(&p.schedules);
    let offered: Vec<&str> = team.schedules.iter().filter_map(|s| s["name"].as_str()).collect();
    valid(unique(&wanted) && wanted.iter().all(|w| offered.contains(&w.as_str())), "Choose schedules offered by this team.")?;
    for name in &wanted {
        let Some(task) = team.schedules.iter().find(|s| s["name"] == name.as_str()) else { continue };
        let agent = task["role"].as_str().and_then(|role| roster.get(role)).and_then(Value::as_str);
        valid(agent.is_some(), "Include the specialist before adding this schedule.")?;
        offer(ctx, &room, agent.unwrap_or_default(), task, &p.zone)?;
    }
    for id in hired {
        let mut agent = agents::available(ctx, &id)?;
        // Listed under its team until the person writes to it directly.
        agent.set("team", room.id.as_str());
        ctx.save(&mut agent)?;
        agents::begin_setup(ctx, &mut agent)?;
    }
    if !p.proposal.is_empty() {
        let link = json!({"job": p.proposal, "team": p.template, "target": room.id});
        ctx.create("hire", link, "private")?;
    }
    Ok(json!({"room": room.view(), "roster": roster}))
}

/// An offered schedule. It starts paused until the person says yes.
fn offer(ctx: &Ctx, room: &Entry, agent: &str, task: &Value, zone: &str) -> Result<()> {
    if task["review"] == true {
        // Added by hand before, it is left as it is.
        if !room_rules::has_standing(ctx, room, "review")? {
            room_rules::offer_standing(ctx, room, zone, "review")?;
        }
        return Ok(());
    }
    let agent = agents::available(ctx, agent)?;
    schedules::suggest(ctx, &agent, task, zone)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Newer {
    id: Line,
    version: i64,
    zone: Line,
}

/// Takes a newer release of a hired team: the schedules it added arrive paused.
fn team_update(ctx: &Ctx, p: Newer) -> Result<Entry> {
    let mut room = ctx.own(&p.id, "room")?;
    if room.version != p.version {
        return stale();
    }
    let team = listed_team(room.text("template"));
    let have = room.int("teamVersion").max(1);
    let new: Vec<Value> = team
        .and_then(|team| team["schedules"].as_array())
        .into_iter()
        .flatten()
        .filter(|task| task["since"].as_i64().is_some_and(|since| since > have))
        .cloned()
        .collect();
    valid(!new.is_empty(), "This team has nothing new.")?;
    for task in &new {
        let role = task["role"].as_str().unwrap_or("");
        let agent = room.get("roster")[role].as_str().unwrap_or("").to_string();
        valid(!agent.is_empty(), &format!("The room has no {role} to run {}.", task["name"].as_str().unwrap_or("")))?;
        offer(ctx, &room, &agent, task, &p.zone)?;
    }
    room.set("teamVersion", TEAM_RELEASE);
    ctx.save(&mut room)?;
    Ok(room)
}

/// What the new room opens with: the lead and what each member does. The app writes these words,
/// and the interface says so.
fn introduction(ctx: &Ctx, members: &[String], lead: &str) -> Result<Value> {
    let lead = if lead.is_empty() { members.first().map_or("", String::as_str) } else { lead };
    let line = |id: &String| {
        let agent = agents::available(ctx, id)?;
        Ok(json!({"id": agent.id, "name": agent.text("name"), "does": agent.text("purpose")}))
    };
    Ok(json!({"lead": lead, "members": members.iter().map(line).collect::<Result<Vec<_>>>()?}))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Lesson {
    id: Line,
    version: i64,
    text: Text<1, 4000>,
}

/// An explicit, visible note from the requester of a declined proposal. It never changes a rule.
fn feedback(ctx: &Ctx, p: Lesson) -> Result<Entry> {
    let mut job = ctx.own(&p.id, "job")?;
    if job.version != p.version {
        return stale();
    }
    let declined = job.has("room") && job.text("status") == "denied" && job.text("decision") == "denied";
    valid(declined, "Choose a declined room proposal.")?;
    valid(!job.has("lesson"), "You already shared feedback on this decision.")?;
    let room = ctx.get(job.text("room"), "room")?;
    let note = brain::add(
        ctx,
        brain::Add {
            scope: "room".into(),
            room: room.id.clone(),
            area: "Learnings".into(),
            slot: "Room feedback".into(),
            title: clip(p.text.lines().next().unwrap_or(""), 90),
            text: p.text.to_string(),
            description: format!("Feedback on a decision in {}", room.text("name")),
            ..brain::Add::default()
        },
        None,
    )?;
    let mut source = ctx.get(note.text("source"), "source")?;
    source.set("job", job.id.as_str());
    ctx.save(&mut source)?;
    job.set("lesson", note.id.as_str());
    ctx.save(&mut job)?;
    Ok(note)
}

/// `/team name` from the Marketplace. Nothing is hired until the roles are reviewed.
fn propose_team(ctx: &Ctx, job: &mut Entry, agent: &Entry, name: &str) -> Result<Next> {
    valid(agent.has("lead") && !job.has("room"), "Ask Mercury in a personal conversation to propose a team.")?;
    let teams = CATALOG["teams"].as_array().into_iter().flatten();
    let team = teams
        .filter_map(|team| team["name"].as_str().map(|n| (n, team)))
        .find(|(n, _)| n.to_lowercase() == name.to_lowercase());
    valid(team.is_some(), "Choose a team in Marketplace.")?;
    let (found, team) = team.unwrap_or(("", &Value::Null));
    job.set("teamProposal", found);
    step(job, "Prepared a team proposal", "Marketplace");
    let text = format!("{} Review the roles before hiring.", team["purpose"].as_str().unwrap_or(""));
    finish(ctx, job, "completed", &text)?;
    Ok(Next::Rest)
}

pub static MODULE: Module = Module {
    name: "rooms",
    actions: &[
        Action { name: "room.save", run: |c, v| Ok(save(c, parse(v)?, "")?.view()) },
        Action { name: "room.leave", run: |c, v| leave(c, parse(v)?).map(|()| Value::Null) },
        Action {
            name: "room.delete",
            run: |c, v| {
                let p: Delete = parse(v)?;
                delete(c, &p.id, p.version, &p.name).map(|()| Value::Null)
            },
        },
        Action { name: "room.feedback", run: |c, v| Ok(feedback(c, parse(v)?)?.view()) },
        Action { name: "team.hire", run: |c, v| hire_team(c, parse(v)?) },
        Action { name: "room.team-update", run: |c, v| Ok(team_update(c, parse(v)?)?.view()) },
    ],
    commands: &[Command { name: "team", run: propose_team }],
    ..Module::NONE
};
