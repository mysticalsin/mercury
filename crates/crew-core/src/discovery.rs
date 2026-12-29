//! Personal catalog suggestions. This boundary accepts no free-text chat data.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::catalog::{CATALOG, DISCOVERY_RULES, SPECIALISTS};
use crate::fields::{Edit, Line, List, Text, Whole, parse};
use crate::{Action, Config, Ctx, Entry, Module, Result, agents, now, rooms, schedules, stale, valid};

const DAY: i64 = 86_400_000;
pub const WEEK: i64 = 7 * DAY;
pub const LIFETIME: i64 = 30 * DAY;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Cadence {
    #[default]
    #[serde(rename = "")]
    None,
    Daily,
    Weekly,
    Weekdays,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Signal {
    template: Line,
    count: Whole<3, 500_000>,
    #[serde(default)]
    rules: List<Line, 0, 8>,
    #[serde(default)]
    cadence: Cadence,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    total: Whole<1, 500_000>,
    rows: List<Signal, 0, 21>,
    #[serde(default)]
    previous: Line,
    #[serde(default)]
    version: i64,
}

/// The listed team with this name, if it is one.
fn team(name: &str) -> Option<&'static Value> {
    CATALOG["teams"].as_array()?.iter().find(|team| team["name"] == name)
}

fn listed(name: &str) -> bool {
    team(name).is_some() || SPECIALISTS.iter().any(|s| s.name == name)
}

fn disconnected_apps(name: &str) -> bool {
    match team(name) {
        Some(team) => team["apps"].as_array().is_some_and(|apps| !apps.is_empty()),
        None => SPECIALISTS.iter().any(|s| s.name == name && !s.apps.is_empty()),
    }
}

/// Catalog entries already represented by a room or an agent.
fn targets(ctx: &Ctx) -> Result<BTreeMap<String, String>> {
    let mut found = BTreeMap::new();
    for kind in ["room", "agent"] {
        for item in ctx.all(kind)? {
            if item.has("template") {
                found.insert(item.text("template").to_string(), item.id);
            }
        }
    }
    Ok(found)
}

fn keys(list: &[Line]) -> HashSet<&str> {
    list.iter().map(|item| &**item).collect()
}

fn save(ctx: &Ctx, p: Save) -> Result<Entry> {
    let last = ctx.all("discovery")?.into_iter().next();
    let moved = match &last {
        Some(last) => last.id != *p.previous || last.version != p.version,
        None => !p.previous.is_empty(),
    };
    if moved {
        return stale();
    }
    let templates: HashSet<&str> = p.rows.0.iter().map(|s| &*s.template).collect();
    valid(templates.len() == p.rows.0.len(), "Duplicate catalog item.")?;
    let found = targets(ctx)?;
    let mut items: Vec<&Signal> = p.rows.0.iter().collect();
    items.sort_by_key(|item| -item.count.0);
    let mut rows = Vec::new();
    for item in items {
        valid(listed(&item.template) && item.count.0 <= p.total.0, "Check the catalog name and conversation count.")?;
        let supported = item.rules.0.iter().all(|r| DISCOVERY_RULES.iter().any(|(key, _)| *key == &**r));
        valid(supported && keys(&item.rules.0).len() == item.rules.0.len(), "Choose distinct supported rules.")?;
        let plain = item.rules.0.is_empty() && item.cadence == Cadence::None;
        valid(team(&item.template).is_none() || plain, "Choose rules for individual jobs only.")?;
        rows.push(json!({
            "template": item.template, "count": item.count.0, "rules": item.rules, "cadence": item.cadence,
            "skipped": false, "target": found.get(&*item.template).map_or("", |id| id),
        }));
    }
    if let Some(last) = last {
        ctx.delete(&last)?;
    }
    let stamp = now();
    let data = json!({
        "total": p.total.0, "rows": rows, "readAt": stamp, "expires": stamp + LIFETIME, "reminder": "", "shown": [],
        "nextOffer": stamp + WEEK,
    });
    ctx.create("discovery", data, "private")
}

fn report(ctx: &Ctx, id: &str, version: i64) -> Result<Entry> {
    let record = ctx.own_at(id, "discovery", version)?;
    valid(record.int("expires") > now(), "These matches have expired. Choose another export.")?;
    Ok(record)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Operation {
    Skip,
    Undo,
    Later,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    id: Line,
    version: i64,
    template: Line,
    operation: Operation,
}

fn row(rows: &[Value], template: &str) -> Option<usize> {
    rows.iter().position(|row| row["template"] == template)
}

fn taken(row: &Value) -> bool {
    row["target"].as_str().is_some_and(|t| !t.is_empty())
}

fn update(ctx: &Ctx, p: Update) -> Result<Entry> {
    let mut record = report(ctx, &p.id, p.version)?;
    let mut rows = record.items("rows").to_vec();
    let at = row(&rows, &p.template).filter(|at| !taken(&rows[*at]));
    valid(at.is_some(), "This suggestion is unavailable.")?;
    if p.operation == Operation::Later {
        valid(record.text("reminder") == &*p.template, "This suggestion changed.")?;
    } else if let Some(at) = at {
        rows[at]["skipped"] = (p.operation == Operation::Skip).into();
        record.set("rows", rows);
    }
    if record.text("reminder") == &*p.template {
        record.set("reminder", "");
    }
    ctx.save(&mut record)?;
    Ok(record)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Pick {
    template: Line,
    #[serde(default)]
    rules: List<Line, 0, 8>,
    #[serde(default)]
    paused_schedule: bool,
    #[serde(default = "utc")]
    zone: Text<0, 120>,
}

fn utc() -> Text<0, 120> {
    Text::new("UTC")
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hire {
    id: Line,
    version: i64,
    choices: List<Pick, 1, 21>,
}

fn unique(names: &mut HashSet<String>, wanted: &str) -> String {
    let (mut label, mut count) = (wanted.to_string(), 1);
    while names.contains(&label.to_lowercase()) {
        count += 1;
        label = format!("{wanted} {count}");
    }
    names.insert(label.to_lowercase());
    label
}

fn add_agent(ctx: &Ctx, choice: &Pick, row: &mut Value, names: &mut HashSet<String>) -> Result<String> {
    let template = &*choice.template;
    // The time is the person's own choice here, so the job's suggested one is not added.
    let mut agent = agents::add_listed(ctx, template)?.0;
    let name = unique(names, template);
    let offered: Vec<&str> = row["rules"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let matching = choice.rules.0.iter().all(|r| offered.contains(&&**r));
    let distinct = keys(&choice.rules.0).len() == choice.rules.0.len();
    valid(matching && distinct, "The selected rules do not match this job.")?;
    let rules: Vec<&str> = choice
        .rules
        .0
        .iter()
        .filter_map(|r| DISCOVERY_RULES.iter().find(|(key, _)| *key == &**r).map(|(_, text)| *text))
        .collect();
    // The job's own rules stay. What the person asked for in their chats is added under them.
    let own = agent.text("rules").to_string();
    let rules: Vec<&str> = std::iter::once(own.as_str()).filter(|r| !r.is_empty()).chain(rules).collect();
    agent.set("name", name.as_str()).set("rules", rules.join("\n"));
    ctx.save(&mut agent)?;
    if choice.paused_schedule {
        let cadence = row["cadence"].as_str().unwrap_or("").to_string();
        valid(!cadence.is_empty(), "There is no suggested time for this job.")?;
        let days: Vec<i64> = if cadence == "weekly" { vec![0] } else { (0..5).collect() };
        let plan = schedules::create(
            ctx,
            json!({"agent": agent.id, "zone": &*choice.zone, "name": format!("{name} review"), "at": "09:00",
                "days": days, "frequency": if cadence == "daily" { "Daily" } else { "Weekdays" },
                "prompt": format!("/search {template}"), "enabled": false}),
        )?;
        row["schedule"] = plan.id.into();
    }
    Ok(agent.id)
}

fn add_team(ctx: &Ctx, name: &str, names: &mut HashSet<String>) -> Result<String> {
    let roles = team(name).and_then(|t| t["agents"].as_array()).cloned().unwrap_or_default();
    let choices = roles
        .iter()
        .filter_map(|role| role["name"].as_str())
        .map(|role| (role.to_string(), unique(names, role)))
        .collect();
    let team = rooms::Team::listed(name, &unique(names, name), choices);
    let result = rooms::hire_team(ctx, team)?;
    Ok(result["room"]["id"].as_str().unwrap_or("").into())
}

fn hire(ctx: &Ctx, p: Hire) -> Result<Entry> {
    let mut record = report(ctx, &p.id, p.version)?;
    let mut rows = record.items("rows").to_vec();
    let mut names = HashSet::new();
    for kind in ["agent", "room"] {
        names.extend(ctx.all(kind)?.iter().map(|item| item.text("name").to_lowercase()));
    }
    let mut reminder = record.text("reminder").to_string();
    for choice in &p.choices.0 {
        let template = &*choice.template;
        let at = row(&rows, template).filter(|at| listed(template) && rows[*at]["skipped"] != true);
        valid(at.is_some(), "Review the active suggestions before hiring.")?;
        let Some(at) = at else { continue };
        let free = !taken(&rows[at]) && !targets(ctx)?.contains_key(template);
        valid(free, "This job already has an agent or room.")?;
        let single = p.choices.0.len() == 1 || !disconnected_apps(template);
        valid(single, "Review jobs with disconnected apps one at a time.")?;
        let id = if team(template).is_some() {
            valid(choice.rules.0.is_empty() && !choice.paused_schedule, "Choose a team without personal rules.")?;
            add_team(ctx, template, &mut names)?
        } else {
            add_agent(ctx, choice, &mut rows[at], &mut names)?
        };
        rows[at]["rules"] = serde_json::to_value(&choice.rules)?;
        rows[at]["target"] = id.into();
        if reminder == template {
            reminder.clear();
        }
    }
    record.set("rows", rows).set("reminder", reminder);
    ctx.save(&mut record)?;
    Ok(record)
}

fn clear(ctx: &Ctx, p: Edit) -> Result<()> {
    ctx.delete(&ctx.own_at(&p.id, "discovery", p.version.0)?)
}

/// After a long pause only one new card may be shown, however many weeks passed.
fn tick(db: &Connection, config: &Arc<Config>, stamp: i64) -> Result<()> {
    let due = db
        .prepare_cached(
            "SELECT e.workspace,e.owner,e.id FROM entries e JOIN members m ON e.workspace=m.workspace \
             AND e.owner=m.address WHERE e.kind='discovery' AND \
             min(json_extract(e.data,'$.nextOffer'),json_extract(e.data,'$.expires'))<=? LIMIT 20",
        )?
        .query_map(params![stamp], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (workspace, owner, id) in due {
        let ctx = Ctx::new(db, &workspace, &owner, config)?;
        let mut record = ctx.own(&id, "discovery")?;
        if stamp >= record.int("expires") {
            ctx.delete(&record)?;
            continue;
        }
        let existing = targets(&ctx)?;
        let shown = record.strings("shown");
        let next = record.items("rows").iter().find_map(|row| {
            let template = row["template"].as_str()?;
            let unseen = !taken(row)
                && row["skipped"] != true
                && !existing.contains_key(template)
                && !shown.iter().any(|s| s == template);
            unseen.then(|| template.to_string())
        });
        match next {
            Some(template) => {
                record.push("shown", template.as_str());
                record.set("reminder", template).set("nextOffer", stamp + WEEK);
            }
            None => {
                let expires = record.int("expires");
                record.set("nextOffer", expires);
            }
        }
        ctx.save(&mut record)?;
    }
    Ok(())
}

pub static MODULE: Module = Module {
    name: "discovery",
    actions: &[
        Action { name: "discovery.save", run: |c, v| Ok(save(c, parse(v)?)?.view()) },
        Action { name: "discovery.update", run: |c, v| Ok(update(c, parse(v)?)?.view()) },
        Action { name: "discovery.clear", run: |c, v| clear(c, parse(v)?).map(|()| Value::Null) },
        Action { name: "discovery.hire", run: |c, v| Ok(hire(c, parse(v)?)?.view()) },
    ],
    tick: Some(tick),
    ..Module::NONE
};
