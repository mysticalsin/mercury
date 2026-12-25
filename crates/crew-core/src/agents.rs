//! Roster, resumable conversations and reusable instructions.

use agent_engine::Effort;
use rusqlite::params;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};

use crate::actions;
use crate::catalog::{self, Specialist};
use crate::entry::Entry;
use crate::error::{Error, Result, allow, require, valid};
use crate::fields::{Edit, Id, Line, List, Target, Text, Version, parse};
use crate::module::{Action, Module};
use crate::store::{Ctx, now};
use crate::{history, jobs, model_status, schedules, settings, sites, skills};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Permission {
    #[serde(rename = "Read only")]
    ReadOnly,
    #[default]
    #[serde(rename = "Ask me first")]
    Ask,
    #[serde(rename = "Just do it")]
    Free,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Ability {
    Brain,
    Attachments,
    Artifacts,
    Drafts,
    Memory,
    Delegation,
    Browser,
    /// Run commands and change files. Never on unless the person ticks it.
    Computer,
    /// Use other apps on this Mac, one approved step at a time. Never on unless the person ticks it.
    Mac,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Scope {
    #[default]
    Private,
    Workspace,
}

impl Scope {
    fn name(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Workspace => "workspace",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Location {
    #[default]
    Local,
}

/// What an agent may do with one app its job needs. Paying and deleting always ask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Access {
    None,
    #[default]
    Read,
    /// Reads, and changes with a yes each time.
    Ask,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AppUse {
    name: Text<1, 80>,
    #[serde(default)]
    access: Access,
}

/// A moment where the agent stops for a yes. It can be switched off.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stop {
    text: Text<1, 200>,
    #[serde(default = "on")]
    on: bool,
}

fn on() -> bool {
    true
}

/// The apps of a listed job at their least access, with the person's choices over it.
pub(crate) fn app_uses(role: &Specialist, chosen: &std::collections::BTreeMap<String, String>) -> Value {
    let least = |app: &String| if role.write.contains(app) { "ask" } else { "read" };
    let one = |app: &String| json!({"name": app, "access": chosen.get(app).map_or(least(app), String::as_str)});
    role.apps.iter().map(one).collect()
}

/// What a listed job brings to a new agent.
fn listed_fields(role: &Specialist) -> Value {
    let stops: Vec<Value> = role.stops.iter().map(|text| json!({"text": text, "on": true})).collect();
    json!({
        "name": role.name, "face": role.face, "purpose": role.purpose, "title": role.title,
        "instructions": role.job, "rules": role.rules.join("\n"), "stops": stops,
        "apps": app_uses(role, &Default::default()),
    })
}

fn star() -> Line {
    Line::new("star")
}

fn abilities() -> Vec<Ability> {
    use Ability::*;
    vec![Brain, Attachments, Artifacts, Drafts, Memory, Delegation]
}

/// Only a missing field means the default. `null` is refused.
fn named<'de, D: Deserializer<'de>>(source: D) -> std::result::Result<Option<Effort>, D::Error> {
    Effort::deserialize(source).map(Some)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hire {
    name: Text<1, 64>,
    #[serde(default = "star")]
    face: Line,
    #[serde(default)]
    title: Text<0, 90>,
    purpose: Text<1, 1800>,
    #[serde(default)]
    instructions: Text<0, 50000>,
    #[serde(default)]
    rules: Text<0, 10000>,
    #[serde(default)]
    reports: Line,
    #[serde(default)]
    model: Line,
    /// The workspace default applies when a new agent names none.
    #[serde(default, deserialize_with = "named")]
    effort: Option<Effort>,
    #[serde(default)]
    permission: Permission,
    #[serde(default)]
    location: Location,
    #[serde(default = "abilities")]
    tools: Vec<Ability>,
    #[serde(default)]
    skills: List<Line, 0, 25>,
    #[serde(default)]
    template: Line,
    #[serde(default, skip_serializing)]
    scope: Scope,
    #[serde(default)]
    apps: List<AppUse, 0, 8>,
    #[serde(default)]
    stops: List<Stop, 0, 10>,
    /// Pages read before each piece of work.
    #[serde(default)]
    references: List<Line, 0, 20>,
    /// Working times added paused with the hire.
    #[serde(default, skip_serializing)]
    schedules: List<Suggested, 0, 3>,
    #[serde(default, skip_serializing)]
    zone: Line,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Suggested {
    name: Text<1, 120>,
    at: Text<5, 5>,
    days: Vec<i64>,
    /// Set for a monthly time, which has no weekdays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    month_day: Option<i64>,
    prompt: Text<1, 12000>,
    /// The local command that does the same without a model, for a job's own time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    local: Option<Text<1, 12000>>,
}

/// Everything about an agent its owner can edit.
pub const EDITABLE: &[&str] = &[
    "name", "face", "title", "purpose", "instructions", "rules", "reports", "model", "effort", "permission",
    "location", "tools", "skills", "scope", "apps", "stops", "references",
];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    id: Id,
    version: Version,
    changes: Map<String, Value>,
}

fn check(ctx: &Ctx, spec: &Hire, lead: bool, previous: Option<&Entry>) -> Result<()> {
    let shared = spec.scope == Scope::Workspace;
    let was_shared = previous.is_some_and(|p| p.scope == "workspace");
    let teamed = previous.is_some_and(|p| p.has(crate::team::FIELD));
    require(!shared || (ctx.admin && !lead), 403, "Only an administrator can share a specialist.")?;
    let free = spec.permission == Permission::Free;
    valid(!(free && (shared || was_shared || teamed)), "Use a safer permission for a shared agent.")?;
    valid(catalog::FACES.contains(&&*spec.face), "Choose an available face.")?;
    if !spec.model.is_empty() && previous.is_none_or(|p| p.text("model") != &*spec.model) {
        let known = ctx.config.models().iter().any(|m| m == &*spec.model);
        valid(known, "Model unavailable. Select another model.")?;
    }
    let assigned = &spec.skills.0;
    valid(assigned.iter().enumerate().all(|(i, s)| !assigned[..i].contains(s)), "Duplicate skill.")?;
    for skill in assigned {
        let item = skills::resolve(ctx, skill)?;
        if previous.is_none_or(|p| !p.contains("skills", skill)) {
            skills::check_active(ctx, skill)?;
        }
        valid(item["scope"] == "workspace" || !(shared || teamed), "A shared agent can only use shared skills.")?;
    }
    let apps: Vec<&str> = spec.apps.0.iter().map(|a| &*a.name).collect();
    let once = apps.iter().enumerate().all(|(i, a)| !apps[..i].contains(a));
    valid(once && apps.iter().all(|a| catalog::is_app(a)), "Choose each listed app once.")?;
    for id in &spec.references.0 {
        // A page added before may be gone by now. It is skipped when the agent works.
        if previous.is_none_or(|p| !p.contains("references", id)) {
            valid(ctx.get(id, "artifact")?.text("type") == "Pages", "Choose a page to read first.")?;
        }
    }
    if !spec.reports.is_empty() {
        valid(ctx.member(&spec.reports)?.is_some(), "Choose a manager in this workspace.")?;
    }
    if let Some(agent) = previous.filter(|_| was_shared && !shared) {
        // Other people's personal room names are private, even to the agent owner.
        let active = crate::store::exists(
            ctx.db,
            "SELECT 1 FROM entries e, json_each(e.data,'$.agents') a WHERE e.workspace=? AND e.kind='room' \
             AND a.value=? AND (e.owner<>? OR json_extract(e.data,'$.shared')=1)",
            params![ctx.wid, agent.id, ctx.actor],
        )?;
        valid(!active, "Remove this agent from shared or other people’s rooms first.")?;
    }
    Ok(())
}

pub(crate) fn option<'a>(ctx: &'a Ctx, key: &str, default: &'a str) -> &'a str {
    ctx.options.get(key).and_then(Value::as_str).unwrap_or(default)
}

fn make(ctx: &Ctx, mut spec: Hire, lead: bool, template: Option<&Specialist>) -> Result<Entry> {
    check(ctx, &spec, lead, None)?;
    if spec.effort.is_none() {
        spec.effort = Some(parse(option(ctx, "effort", "Auto").into())?);
    }
    if spec.model.is_empty() {
        spec.model = Line::new(&model_status::for_new_agents(ctx)?);
    }
    if let Some(template) = template {
        spec.template = Line::new(&template.name);
    }
    let mut data = serde_json::to_value(&spec)?;
    data["lead"] = lead.into();
    data["archived"] = false.into();
    data["task"] = template.map_or("brief", |t| &t.task).into();
    let agent = ctx.create("agent", data, spec.scope.name())?;
    main(ctx, &agent)?;
    Ok(agent)
}

/// Hire a listed specialist with its own look and purpose.
pub fn from_template(ctx: &Ctx, template: &Specialist, lead: bool) -> Result<Entry> {
    make(ctx, parse(listed_fields(template))?, lead, Some(template))
}

/// A new member of a team. `listed` keeps the catalog name the role came from.
pub fn hire_role(ctx: &Ctx, role: &Specialist, listed: bool, shared: bool) -> Result<Entry> {
    let mut spec = listed_fields(role);
    spec["scope"] = if shared { "workspace" } else { "private" }.into();
    make(ctx, parse(spec)?, false, listed.then_some(role))
}

/// A new specialist from reviewed fields.
pub fn create(ctx: &Ctx, fields: Value) -> Result<Entry> {
    make(ctx, parse(fields)?, false, None)
}

/// The acting member's own Mercury, created on first use.
pub fn lead(ctx: &Ctx) -> Result<Entry> {
    match ctx.all("agent")?.into_iter().find(|a| a.has("lead") && a.owner == ctx.actor) {
        Some(agent) => Ok(agent),
        None => from_template(ctx, &catalog::LEAD, true),
    }
}

/// The person an agent has a seat under, or empty. It takes work from them alone, so whatever it
/// reads, it reads as them: never more than they may, now and later.
pub const SEAT: &str = "seat";

pub fn available(ctx: &Ctx, id: &str) -> Result<Entry> {
    let agent = ctx.get(id, "agent")?;
    valid(!agent.has("archived"), "This agent is archived.")?;
    let seat = agent.text(SEAT);
    require(seat.is_empty() || seat == ctx.actor, 403, "This agent sits under somebody else and takes work only from them.")?;
    Ok(agent)
}

fn hire(ctx: &Ctx, spec: Hire) -> Result<Entry> {
    let template = catalog::specialist_named(&spec.template);
    valid(spec.template.is_empty() || template.is_some(), "Choose an available template.")?;
    let (times, zone) = (spec.schedules.0.clone(), spec.zone.clone());
    let mut agent = make(ctx, spec, false, template)?;
    for time in times {
        let time = worded(serde_json::to_value(time)?);
        schedules::suggest(ctx, &agent, &time, &zone_or_own(ctx, &zone)?)?;
    }
    begin_setup(ctx, &mut agent)?;
    Ok(agent)
}

/// A job's time carries both wordings: the local command is the prompt, the sentence is what a
/// model is asked. A time without a local command stays as it is.
fn worded(mut time: Value) -> Value {
    if time["local"].is_string() {
        time["ask"] = time["prompt"].take();
        time["prompt"] = time["local"].take();
    }
    time
}

/// The window's time zone, else the one the person chose.
fn zone_or_own(ctx: &Ctx, zone: &str) -> Result<String> {
    if !zone.is_empty() {
        return Ok(zone.into());
    }
    let own = settings::personal(ctx)?;
    let none = Value::Null;
    let zone = settings::own_zone(own.get("zone").unwrap_or(&none), own.get("here").unwrap_or(&none));
    Ok(zone.unwrap_or("UTC").into())
}

/// The next card of a new agent's setup that has something to show.
fn next_stage(ctx: &Ctx, agent: &Entry, after: &str) -> Result<&'static str> {
    let listed = !agent.text("template").is_empty();
    let timed = || -> Result<bool> { Ok(!schedules::suggested(ctx, &agent.id)?.is_empty()) };
    if after.is_empty() && !agent.items("apps").is_empty() {
        return Ok("apps");
    }
    if (after.is_empty() || after == "apps") && (listed || timed()?) {
        return Ok("schedule");
    }
    let checks = after != "checks" && (listed || !agent.items("stops").is_empty());
    Ok(if checks { "checks" } else { "" })
}

pub(crate) fn begin_setup(ctx: &Ctx, agent: &mut Entry) -> Result<()> {
    let stage = next_stage(ctx, agent, "")?;
    if !stage.is_empty() {
        agent.set("setup", stage);
        ctx.save(agent)?;
    }
    Ok(())
}

/// Apply edits to an agent the member owns, keeping the earlier version in its history.
pub fn change(ctx: &Ctx, id: &str, version: i64, changes: Map<String, Value>) -> Result<Entry> {
    let mut agent = ctx.own_at(id, "agent", version)?;
    valid(!agent.has("archived"), "Restore the agent before editing.")?;
    let supported = !changes.is_empty() && changes.keys().all(|k| EDITABLE.contains(&k.as_str()));
    valid(supported, "Choose a supported property.")?;
    let fixed = ["name", "face", "scope"].iter().any(|k| changes.contains_key(*k));
    valid(!agent.has("lead") || !fixed, "Mercury keeps a fixed name, look and scope.")?;
    let mut fields = agent.data.clone();
    fields.insert("scope".into(), agent.scope.as_str().into());
    fields.retain(|key, _| EDITABLE.contains(&key.as_str()));
    let changes_reports = changes.contains_key("reports");
    fields.extend(changes);
    let mut spec: Hire = parse(Value::Object(fields))?;
    check(ctx, &spec, agent.has("lead"), Some(&agent))?;
    let seat = agent.text(SEAT).to_string();
    if !seat.is_empty() {
        let hides = seat != agent.owner && spec.scope == Scope::Private;
        let moves = changes_reports && *spec.reports != *seat;
        valid(!hides && !moves, "Take the seat away first.")?;
    }
    if agent.scope != spec.scope.name() {
        stop_dependent(ctx, id, "Agent sharing changed.", false, "")?;
    }
    if spec.model.is_empty() {
        spec.model = Line::new(option(ctx, "model", "Local tools"));
    }
    let mut data = serde_json::to_value(&spec)?;
    data.as_object_mut().and_then(|fields| fields.shift_remove("template"));
    let protected = |agent: &Entry| {
        (agent.text("permission").to_string(), agent.get("tools").clone(), agent.items("apps").to_vec())
    };
    let before = protected(&agent);
    let was = agent.clone();
    agent.update(data);
    agent.scope = spec.scope.name().into();
    ctx.wrote(&mut agent);
    ctx.save_with_history(&mut agent)?;
    // What the seated person switched on was for the agent as it was. A new name or look steers nothing.
    // A list that was never written and an empty one say the same.
    let said = |value: Option<&Value>| value.filter(|v| v.as_array().is_none_or(|list| !list.is_empty())).cloned();
    let steers = |key: &&str| !matches!(*key, "name" | "face" | "reports") && said(was.data.get(*key)) != said(agent.data.get(*key));
    if !seat.is_empty() && seat != ctx.actor && EDITABLE.iter().any(steers) {
        forget_apps(ctx, &seat, &agent)?;
    }
    // How far it may go in a connection is kept there, and only a stricter choice here moves it.
    if let Some(hub) = ctx.config.apps.get() {
        hub.settle(&ctx.actor, &was, &agent)?;
    }
    let after = protected(&agent);
    keep_waiting(ctx, &was, &agent)?;
    if before != after {
        let act = actions::Act {
            kind: "setting",
            agent: agent.text("name"),
            destination: "Agent permission and abilities",
            decision: &after.0,
            outcome: "changed",
            ..actions::Act::default()
        };
        actions::add(ctx, &act)?;
    }
    Ok(agent)
}

/// Switches the apps of `person` off for an agent: it is no longer what they switched them on for,
/// or no longer sits under them.
fn forget_apps(ctx: &Ctx, person: &str, agent: &Entry) -> Result<()> {
    let Some(hub) = ctx.config.apps.get() else { return Ok(()) };
    for app in hub.forget_agent(person, &agent.id)? {
        let act = actions::Act {
            kind: "setting",
            agent: agent.text("name"),
            destination: &app,
            outcome: "An agent may no longer use it",
            ..actions::Act::default()
        };
        actions::append(ctx.db, person, &act)?;
    }
    Ok(())
}

/// Stop every run, schedule and website read that relies on an agent, or on a room when `room` is set.
/// Work belongs to its own requester, so each item is changed as that member.
pub fn stop_dependent(ctx: &Ctx, id: &str, reason: &str, room: bool, except_job: &str) -> Result<()> {
    stop_where(ctx, id, reason, room, except_job, |_| true)
}

/// A change of level or thinking does not end a run that waits for the person: the yes counts for
/// what the card shows, and the run goes on no more freely than the stricter of both levels. Only
/// where the agent may now just read is the card dropped, which the page says beforehand.
fn keep_waiting(ctx: &Ctx, was: &Entry, agent: &Entry) -> Result<()> {
    let said = |value: Option<&Value>| value.filter(|v| v.as_array().is_none_or(|list| !list.is_empty())).cloned();
    let kept = ["permission", "effort", "name", "face"];
    if was.scope != agent.scope || EDITABLE.iter().any(|k| !kept.contains(k) && said(was.data.get(*k)) != said(agent.data.get(*k)))
    {
        return Ok(());
    }
    let rank = |level: &str| match level {
        "Just do it" => 2,
        "Ask me first" => 1,
        _ => 0,
    };
    let sql = "SELECT id,owner FROM entries WHERE workspace=?1 AND kind='job' AND json_extract(data,'$.status')='waiting' \
               AND (json_extract(data,'$.agent')=?2 OR json_extract(data,'$.delegatedBy')=?2)";
    let rows = ctx
        .db
        .prepare_cached(sql)?
        .query_map(params![ctx.wid, agent.id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (key, owner) in rows {
        if ctx.member(&owner)?.is_none() {
            continue;
        }
        let origin = ctx.as_member(&owner)?;
        let Some(mut job) = origin.load(&key)? else { continue };
        let lower = rank(agent.text("permission")) < rank(job.text("permission"));
        if lower && rank(agent.text("permission")) == 0 && job.text("wait") == "approval" {
            let why = "The agent may only read now, so this was not done.";
            jobs::finish(&origin, &mut job, "cancelled", why)?;
            continue;
        }
        if lower {
            job.set("permission", agent.text("permission"));
        }
        let own = job.text("agent") == agent.id;
        if own && job.int("configVersion") == was.version {
            job.set("configVersion", agent.version);
        }
        let sends = job.text("delegatedBy") == agent.id || own && !job.has("delegatedBy");
        if sends && job.int("senderVersion") == was.version {
            job.set("senderVersion", agent.version);
        }
        origin.save(&mut job)?;
    }
    Ok(())
}

/// The same, for only the items `applies` picks.
pub fn stop_where(
    ctx: &Ctx,
    id: &str,
    reason: &str,
    room: bool,
    except_job: &str,
    applies: impl Fn(&Entry) -> bool,
) -> Result<()> {
    let link = if room {
        "json_extract(data,'$.room')=?2"
    } else {
        "(json_extract(data,'$.agent')=?2 OR json_extract(data,'$.delegatedBy')=?2)"
    };
    let sql = format!(
        "SELECT id,owner FROM entries WHERE workspace=?1 AND kind IN ('job','schedule','website') AND {link}"
    );
    let rows = ctx
        .db
        .prepare_cached(&sql)?
        .query_map(params![ctx.wid, id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (key, owner) in rows {
        if key == except_job || ctx.member(&owner)?.is_none() {
            continue;
        }
        let origin = ctx.as_member(&owner)?;
        let Some(mut item) = origin.load(&key)? else { continue };
        if !origin.visible(&item)? || !applies(&item) {
            continue;
        }
        match item.kind.as_str() {
            "job" => jobs::interrupt(&origin, &mut item, reason)?,
            "website" => {
                sites::cancel(&mut item, reason);
                origin.save(&mut item)?;
            }
            _ if item.has("enabled") => {
                item.set("enabled", false).set("reason", reason).set("stopped", true);
                origin.save(&mut item)?;
            }
            _ => {}
        }
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Seat {
    id: Id,
    version: Version,
    /// Whom it sits under, or empty to take the seat away.
    person: String,
}

const UNSEATED: &str = "The seat was taken away.";

/// Gives an agent its seat under a person, or takes it away. The owner does either; the person it
/// sits under may take it away.
fn seat(ctx: &Ctx, p: Seat) -> Result<Entry> {
    let mut agent = ctx.get(&p.id, "agent")?;
    let seated = agent.text(SEAT).to_string();
    let person = p.person.trim();
    let owns = agent.owner == ctx.actor;
    let may = owns || (person.is_empty() && seated == ctx.actor);
    require(may, 403, "Only its owner gives an agent a seat. The person it sits under can take it away.")?;
    require(agent.version == p.version.0, 409, "This agent was changed somewhere else. Try again.")?;
    if person.is_empty() {
        valid(!seated.is_empty(), "This agent has no seat.")?;
        stop_where(ctx, &p.id, UNSEATED, false, "", |item| item.owner == seated)?;
        agent.data.shift_remove(SEAT);
        agent.data.shift_remove("reports");
        if seated != agent.owner {
            forget_apps(ctx, &seated, &agent)?;
        }
    } else {
        valid(!agent.has("lead"), "Mercury stays with its own person.")?;
        valid(!agent.has("archived"), "Restore the agent first.")?;
        valid(ctx.member(person)?.is_some(), "Choose a person in this workspace.")?;
        valid(person == agent.owner || agent.scope == "workspace", "Share the agent first, so that they can see it.")?;
        let in_rooms = crate::store::exists(
            ctx.db,
            "SELECT 1 FROM entries e, json_each(e.data,'$.agents') a WHERE e.workspace=? AND e.kind='room' AND a.value=?",
            params![ctx.wid, agent.id],
        )?;
        valid(!in_rooms, "Remove this agent from its rooms first: others could not give it work there.")?;
        stop_where(ctx, &p.id, "The agent now sits under somebody else.", false, "", |item| item.owner != person)?;
        if !seated.is_empty() && seated != person && seated != agent.owner {
            forget_apps(ctx, &seated, &agent)?;
        }
        agent.set(SEAT, person).set("reports", person);
    }
    // The person who takes a seat away need not own the agent.
    let as_owner = ctx.as_member(&agent.owner)?;
    as_owner.save_with_history(&mut agent)?;
    let act = actions::Act {
        kind: "setting",
        agent: agent.text("name"),
        destination: "Seat",
        decision: if person.is_empty() { &seated } else { person },
        outcome: if person.is_empty() { "taken away" } else { "given" },
        ..actions::Act::default()
    };
    actions::add(ctx, &act)?;
    Ok(agent)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    id: Id,
    version: Version,
    archived: bool,
}

const ARCHIVED: &str = "Agent archived.";

fn archive(ctx: &Ctx, p: Archive) -> Result<Entry> {
    let mut agent = ctx.own_at(&p.id, "agent", p.version.0)?;
    valid(!agent.has("lead"), "Mercury can’t be archived.")?;
    if p.archived {
        stop_dependent(ctx, &p.id, ARCHIVED, false, "")?;
    } else {
        // Its schedules stay off, and no longer read as if the agent were still archived.
        let sql = "SELECT id,owner FROM entries WHERE workspace=?1 AND kind='schedule' \
                   AND (json_extract(data,'$.agent')=?2 OR json_extract(data,'$.delegatedBy')=?2) \
                   AND json_extract(data,'$.reason')=?3";
        let rows = ctx
            .db
            .prepare_cached(sql)?
            .query_map(params![ctx.wid, &*p.id, ARCHIVED], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (key, owner) in rows {
            if ctx.member(&owner)?.is_none() {
                continue;
            }
            let origin = ctx.as_member(&owner)?;
            let Some(mut item) = origin.load(&key)? else { continue };
            item.set("reason", "Paused when the agent was archived. Turn it on again.");
            origin.save(&mut item)?;
        }
    }
    agent.set("archived", p.archived);
    ctx.wrote(&mut agent);
    ctx.save_with_history(&mut agent)?;
    Ok(agent)
}

/// The main conversation with an agent or room, created on first use.
pub fn main(ctx: &Ctx, target: &Entry) -> Result<Entry> {
    let known = ctx.all("thread")?.into_iter().find(|t| t.text("target") == target.id && t.text("type") == "main");
    if let Some(thread) = known {
        return Ok(thread);
    }
    let room = target.kind == "room";
    let data = json!({
        "target": target.id, "type": "main", "room": if room { &*target.id } else { "" }, "name": "Main chat",
        "model": "", "closed": false,
    });
    ctx.create("thread", data, if room { "room" } else { "private" })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ThreadType {
    #[default]
    Side,
    Job,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Branch {
    parent: Line,
    #[serde(default, rename = "type")]
    kind: ThreadType,
    #[serde(default)]
    name: Text<0, 120>,
    #[serde(default)]
    job: Line,
}

fn branch(ctx: &Ctx, p: Branch) -> Result<Entry> {
    let thread = ctx.get(&p.parent, "thread")?;
    valid(thread.text("type") == "main" && !thread.has("closed"), "Start from the main chat.")?;
    let mut name = p.name.to_string();
    let mut fork = vec![p.job.to_string()];
    if p.kind == ThreadType::Job {
        let job = ctx.get(&p.job, "job")?;
        let here = job.text("thread") == thread.id && !job.has("parentJob");
        valid(here, "Choose a job in this chat.")?;
        if let Some(open) = ctx.all("thread")?.into_iter().find(|t| t.text("job") == job.id) {
            return Ok(open);
        }
        if name.is_empty() {
            name = job.text("prompt").chars().take(80).collect();
        }
    }
    if !thread.has("room") {
        available(ctx, thread.text("target"))?;
    }
    if p.kind == ThreadType::Side {
        fork = history::recent(ctx, &thread.id, "", None)?.into_iter().map(|job| job.id).collect();
        if name.is_empty() {
            name = "Side chat".into();
        }
    }
    // An empty new chat starts with the model last picked, while that one is still there. One that
    // carries earlier words keeps the model that had them.
    let picked = settings::member(ctx)?["lastModel"].as_str().unwrap_or_default().to_string();
    let empty = fork.iter().all(String::is_empty);
    let fresh = empty && ctx.config.models().contains(&picked);
    let model = if fresh { picked.into() } else { thread.get("model").clone() };
    let data = json!({
        "target": thread.get("target"), "type": p.kind, "parent": thread.id, "fork": fork, "cutoff": now(),
        "room": thread.get("room"), "name": name, "job": p.job, "model": model, "closed": false,
    });
    ctx.create("thread", data, &thread.scope)
}

fn change_thread(ctx: &Ctx, p: Change) -> Result<Entry> {
    let mut item = ctx.at(&p.id, "thread", p.version.0)?;
    let main = item.text("type") == "main";
    if item.text("type") == "page" {
        allow(item.owner == ctx.actor)?;
        let only_model = p.changes.len() == 1 && p.changes.contains_key("model");
        valid(only_model, "A page keeps its conversation.")?;
    }
    if item.has("room") {
        let room = ctx.get(item.text("room"), "room")?;
        allow(room.owner == ctx.actor || (!main && item.owner == ctx.actor))?;
    }
    for (key, value) in p.changes {
        match key.as_str() {
            "model" => {
                let known = |m: &str| m.is_empty() || ctx.config.models().iter().any(|known| known == m);
                valid(value.as_str().is_some_and(known), "Unavailable model.")?;
            }
            "effort" => {
                let known = |e: &str| e.is_empty() || settings::EFFORTS.contains(&e);
                valid(value.as_str().is_some_and(known), "Choose a thinking depth.")?;
            }
            "name" if !main => {
                let fits = |n: &str| !n.trim().is_empty() && n.trim().chars().count() <= 120;
                valid(value.as_str().is_some_and(fits), "Enter a short chat name.")?;
            }
            "closed" if !main => valid(value.is_boolean(), "Choose open or closed.")?,
            _ => valid(false, "This chat property can’t change.")?,
        }
        // Picking the agent's default forgets the last pick.
        if key == "model" {
            let values = serde_json::Map::from_iter([("lastModel".to_string(), value.clone())]);
            settings::update(ctx, settings::Group::Member, values, None)?;
        }
        item.set(&key, value);
    }
    ctx.save(&mut item)?;
    Ok(item)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Skill {
    #[serde(default)]
    id: Line,
    #[serde(default)]
    version: i64,
    name: Text<1, 80>,
    instructions: Text<1, 50000>,
    #[serde(default)]
    when: Text<0, 300>,
    #[serde(default)]
    tools: Vec<Ability>,
    #[serde(default)]
    scope: Scope,
}

fn save_skill(ctx: &Ctx, p: Skill) -> Result<Entry> {
    allow(ctx.admin || p.scope == Scope::Private)?;
    let fields = json!({"name": p.name, "instructions": p.instructions, "when": p.when, "tools": p.tools});
    if p.id.is_empty() {
        let skill = ctx.create("skill", fields, p.scope.name())?;
        skills::toggle(ctx, &skill.id, true, false)?;
        return Ok(skill);
    }
    let mut skill = ctx.own_at(&p.id, "skill", p.version)?;
    valid(skill.scope == p.scope.name(), "Create a new skill to change its audience.")?;
    skill.update(fields);
    ctx.wrote(&mut skill);
    ctx.save_with_history(&mut skill)?;
    skill_rewritten(ctx, &skill.id)?;
    Ok(skill)
}

/// A skill is part of what an agent is told, so another person rewriting one counts as a change to
/// each agent that carries it.
pub(crate) fn skill_rewritten(ctx: &Ctx, skill: &str) -> Result<()> {
    let sql = "SELECT e.id FROM entries e, json_each(e.data,'$.skills') s WHERE e.workspace=? AND e.kind='agent' AND s.value=?";
    let carriers = ctx
        .db
        .prepare_cached(sql)?
        .query_map(params![ctx.wid, skill], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in carriers {
        let Some(agent) = ctx.load(&id)? else { continue };
        let seat = agent.text(SEAT);
        if !seat.is_empty() && seat != ctx.actor {
            forget_apps(ctx, seat, &agent)?;
        }
    }
    Ok(())
}

fn remove_skill(ctx: &Ctx, p: Edit) -> Result<()> {
    let skill = ctx.own_at(&p.id, "skill", p.version.0)?;
    let used = crate::store::exists(
        ctx.db,
        "SELECT 1 FROM entries e, json_each(e.data,'$.skills') s WHERE workspace=? AND kind='agent' AND s.value=?",
        params![ctx.wid, skill.id],
    )?;
    valid(!used, "Turn this skill off for all agents first.")?;
    if let Some(switch) = skills::activation(ctx, &skill.id)? {
        ctx.delete(&switch)?;
    }
    ctx.delete(&skill)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogHire {
    template: Line,
    /// Where the person is, for the suggested time.
    #[serde(default)]
    zone: Line,
}

/// Add a Marketplace agent, or return the active one that is already here. `true` when it is new.
pub(crate) fn add_listed(ctx: &Ctx, name: &str) -> Result<(Entry, bool)> {
    let template = catalog::specialist_named(name).ok_or_else(|| Error::new(422, "Choose a Marketplace agent."))?;
    let installed = ctx.all("agent")?.into_iter().find(|a| a.text("template") == name && !a.has("archived"));
    if let Some(agent) = installed {
        return Ok((agent, false));
    }
    let mut agent = from_template(ctx, template, false)?;
    begin_setup(ctx, &mut agent)?;
    Ok((agent, true))
}

/// [`add_listed`] with the job's suggested time, added paused.
pub fn hire_catalog(ctx: &Ctx, name: &str, zone: &str) -> Result<Entry> {
    let (agent, new) = add_listed(ctx, name)?;
    let time = catalog::specialist_named(name).and_then(|t| t.time.as_ref());
    if let Some(time) = time.filter(|_| new) {
        let time = worded(serde_json::to_value(time)?);
        schedules::suggest(ctx, &agent, &time, &zone_or_own(ctx, zone)?)?;
    }
    Ok(agent)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    Apps,
    Schedule,
    Checks,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Setup {
    id: Id,
    version: Version,
    stage: Stage,
    /// Which stop moments stay on, in the order shown.
    #[serde(default)]
    stops: Option<Vec<bool>>,
    /// "Set it": the suggested times start.
    #[serde(default)]
    start: bool,
    #[serde(default)]
    zone: Line,
}

fn configure(ctx: &Ctx, p: Setup) -> Result<Entry> {
    let mut agent = ctx.own_at(&p.id, "agent", p.version.0)?;
    let stage = match p.stage {
        Stage::Apps => "apps",
        Stage::Schedule => "schedule",
        Stage::Checks => "checks",
    };
    valid(!agent.has("archived") && agent.text("setup") == stage, "This setup step has changed.")?;
    if p.stage == Stage::Schedule && p.start {
        schedules::start_suggested(ctx, &agent.id, &zone_or_own(ctx, &p.zone)?)?;
    }
    if p.stage == Stage::Checks {
        if let Some(chosen) = p.stops {
            let mut stops = agent.items("stops").to_vec();
            valid(chosen.len() == stops.len(), "This setup step has changed.")?;
            for (stop, on) in stops.iter_mut().zip(chosen) {
                stop["on"] = on.into();
            }
            agent.set("stops", stops);
        }
        let mut thread = main(ctx, &agent)?;
        if !agent.text("template").is_empty()
            && !ctx.all("job")?.iter().any(|j| j.text("thread") == thread.id && !j.has("schedule"))
        {
            // A starting request is only an offer. Nothing runs until the person sends it.
            thread.set("firstJob", agent.get("template").clone());
            ctx.save(&mut thread)?;
        }
    }
    let next = next_stage(ctx, &agent, stage)?;
    agent.set("setup", next);
    ctx.save(&mut agent)?;
    Ok(agent)
}

fn dismiss_first_job(ctx: &Ctx, p: Edit) -> Result<Entry> {
    let mut thread = ctx.own_at(&p.id, "thread", p.version.0)?;
    let offered = thread.text("type") == "main" && !thread.has("room") && thread.has("firstJob");
    valid(offered, "This offer is no longer available.")?;
    thread.remove("firstJob");
    ctx.save(&mut thread)?;
    Ok(thread)
}

pub static MODULE: Module = Module {
    name: "agents",
    actions: &[
        Action { name: "agent.hire", run: |c, v| Ok(hire(c, parse(v)?)?.view()) },
        Action {
            name: "agent.change",
            run: |c, v| {
                let p: Change = parse(v)?;
                Ok(change(c, &p.id, p.version.0, p.changes)?.view())
            },
        },
        Action { name: "agent.archive", run: |c, v| Ok(archive(c, parse(v)?)?.view()) },
        Action { name: "agent.seat", run: |c, v| Ok(seat(c, parse(v)?)?.view()) },
        Action { name: "agent.setup", run: |c, v| Ok(configure(c, parse(v)?)?.view()) },
        Action {
            name: "catalog.hire",
            run: |c, v| {
                let p: CatalogHire = parse(v)?;
                Ok(hire_catalog(c, &p.template, &p.zone)?.view())
            },
        },
        Action {
            name: "thread.main",
            run: |c, v| {
                let p: Target = parse(v)?;
                Ok(main(c, &available(c, &p.id)?)?.view())
            },
        },
        Action { name: "thread.new", run: |c, v| Ok(branch(c, parse(v)?)?.view()) },
        Action { name: "thread.change", run: |c, v| Ok(change_thread(c, parse(v)?)?.view()) },
        Action { name: "thread.dismiss-first-job", run: |c, v| Ok(dismiss_first_job(c, parse(v)?)?.view()) },
        Action {
            name: "skill.save",
            run: |c, mut v| {
                // A skill often arrives from outside, and a model reads what a person cannot see.
                crate::agent_imports::unhide_all(&mut v);
                Ok(save_skill(c, parse(v)?)?.view())
            },
        },
        Action { name: "skill.remove", run: |c, v| remove_skill(c, parse(v)?).map(|()| Value::Null) },
    ],
    ..Module::NONE
};
