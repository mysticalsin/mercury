//! What the person can do by hand, asked of the lead agent in their own private chat.
//!
//! A tool call changes nothing. It is added to the one card of the request. The card is made by
//! running the same actions as the screens and undoing them, so it can only offer what the person
//! may do. After a yes the card is made again, and only if it still says the same are the actions
//! run for good, all of them or none.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use agent_engine::Risk;
use chrono::{TimeZone, Utc};
use chrono_tz::Tz;
use regex::Regex;
use serde_json::{Map, Value, json};

use crate::agent_tools::Locks;
use crate::entry::clip;
use crate::jobs::{self, Respond, finish, step, waiting};
use crate::module::{Hook, Module, Phase, Tool, ToolContext, ToolOutput};
use crate::room_requests::{by_name, unique_name};
use crate::{Ctx, Entry, Error, Next, Result, Store, agents, attention, execute, now, require, schedules, settings, valid};

/// How long a card waits for an answer.
const OPEN: i64 = 30 * 24 * 60 * 60 * 1000;
const ON_CARD: &str = "Added to the card. Nothing has changed yet: it changes only after the person says yes. \
    Add more to the same card with more calls, or answer in one short sentence.";
const CHANGED: &str = "Something changed since this card was made. Nothing was changed. Ask again.";
const APPS: &str = "Connect it under Settings, Connections. If Mercury does not list the app, add your own server there.";
const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

pub static MODULE: Module = Module {
    name: "lead",
    tools: Some(tools),
    hooks: &[
        // Deleting a memory for good takes its own confirmation. The first set of choices counts.
        Hook { on: |job| !job.get("leadCard")["forgets"][0].is_null(), choices: &["forget"], ..Hook::NONE },
        Hook {
            on: |job| job.has("leadCard"),
            choices: &["approve"],
            decide: Some(decide),
            apply: Some(&Phase { name: "", run: apply, done: applied }),
            ..Hook::NONE
        },
    ],
    ..Module::NONE
};

/// The lead agent, talking with its owner alone, about nothing that came from elsewhere.
pub(crate) fn private(ctx: &Ctx, agent: &Entry, job: &Entry) -> bool {
    let elsewhere =
        ["room", "schedule", "delegatedBy", "parentJob", "planJob", "folderEvent", "handoff", "attachments", "skill",
            "pageTarget"];
    agent.has("lead")
        && agent.owner == ctx.actor
        && job.owner == ctx.actor
        && job.scope == "private"
        && !elsewhere.iter().any(|key| job.has(key))
}

// ---- The tools ----

/// `kind` is `s` text, `b` yes or no, `i` a number, `l` a list of texts or `o` a list of objects.
fn schema(fields: &[(&str, char, &str)], required: &[&str]) -> Value {
    let property = |(name, kind, about): &(&str, char, &str)| {
        let mut field = match kind {
            'b' => json!({"type": "boolean"}),
            'i' => json!({"type": "integer"}),
            'l' => json!({"type": "array", "items": {"type": "string"}}),
            'o' => json!({"type": "array", "items": {"type": "object",
                "properties": {"name": {"type": "string"}, "job": {"type": "string"}}}}),
            _ => json!({"type": "string"}),
        };
        if !about.is_empty() {
            field["description"] = (*about).into();
        }
        (name.to_string(), field)
    };
    let properties: Map<String, Value> = fields.iter().map(property).collect();
    json!({"type": "object", "properties": properties, "required": required})
}

fn tools(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<Vec<Tool>> {
    let can = |ability: &str| agent.contains("tools", ability);
    if !private(ctx, agent, job) {
        return Ok(vec![]);
    }
    let mut found = Vec::new();
    if can("Delegation") {
        let about = "See agents, rooms, schedules, what waits for the person, what runs and which models are set up. \
            For an app that is not connected, tell the person to add it under Settings, Connections, or to add \
            their own server there if Mercury does not list it.";
        let look = Tool::new("look_around", "Look around", Risk::Read, about, schema(&[], &[]), |ctx, _| {
            Box::pin(look(ctx))
        });
        found.push(look);
    }
    if job.text("permission") == "Read only" {
        return Ok(found);
    }
    let mut offer = |name: &'static str, label: &str, about: &str, fields: Value| {
        let run = move |ctx, input| -> Answer { Box::pin(draft(ctx, name, input)) };
        let mut card = Tool::new(name, label, Risk::Write, about, fields, run);
        // A later call may need what an earlier one adds, so they never run side by side.
        (card.outside, card.drafts) = (false, true);
        found.push(card);
    };
    if can("Delegation") {
        offer(
            "propose_agent",
            "Propose an agent",
            "Propose hiring one new agent. Give room to add it to that room.",
            schema(
                &[("name", 's', ""), ("job", 's', "What it does"), ("title", 's', "Short role"), ("rules", 's', ""),
                    ("model", 's', ""), ("permission", 's', "Read only, Ask me first or Just do it"),
                    ("tools", 'l', ""), ("room", 's', "")],
                &["name", "job"],
            ),
        );
        offer(
            "propose_room",
            "Propose a room",
            "Propose a new room with its team. The first brief is posted to the lead.",
            schema(
                &[("name", 's', ""), ("brief", 's', "Goal and first request"), ("lead", 's', "Agent name"),
                    ("agents", 'l', "Names of existing agents"), ("new_agents", 'o', "Agents to hire for it"),
                    ("people", 'l', "Addresses of teammates to share with")],
                &["name", "brief", "lead"],
            ),
        );
        offer(
            "change_agent",
            "Change an agent",
            "Propose changes to one agent. Give only what changes.",
            schema(
                &[("agent", 's', "Current name"), ("name", 's', "New name"), ("job", 's', ""), ("title", 's', ""),
                    ("rules", 's', "The whole new rules"), ("model", 's', ""),
                    ("permission", 's', "Read only, Ask me first or Just do it"), ("tools", 'l', "The whole new list"),
                    ("apps", 'l', "The whole list of connected apps it may use")],
                &["agent"],
            ),
        );
        offer(
            "archive_agent",
            "Archive an agent",
            "Propose archiving an agent, or restoring it. Nothing is deleted.",
            schema(&[("agent", 's', ""), ("restore", 'b', "")], &["agent"]),
        );
        offer(
            "change_room",
            "Change a room",
            "Propose changes to one room. Give only what changes.",
            schema(
                &[("room", 's', ""), ("name", 's', "New name"), ("lead", 's', ""), ("add", 'l', "Agents to add"),
                    ("remove", 'l', "Agents to remove"), ("new_agents", 'o', "Agents to hire into it"),
                    ("goal", 's', ""), ("rules", 's', ""), ("invite", 'l', "Addresses of teammates"),
                    ("exclude", 'l', "Addresses to remove"), ("private", 'b', "Stop sharing")],
                &["room"],
            ),
        );
        offer(
            "schedule",
            "Schedule",
            "Create, change, pause, resume or run a schedule. To change or run one, give its name.",
            schema(
                &[("action", 's', "create, change or run"), ("name", 's', ""), ("task", 's', "What to do each time"),
                    ("agent", 's', ""), ("room", 's', ""),
                    ("frequency", 's', "Once, Hourly, Daily, Weekdays or Monthly"), ("time", 's', "HH:MM, 24 hours"),
                    ("days", 'l', "For Weekdays"), ("date", 's', "YYYY-MM-DD for Once"), ("month_day", 'i', ""),
                    ("every_hours", 'i', ""), ("zone", 's', "Only if the person named one"),
                    ("enabled", 'b', "false pauses"), ("ask", 'b', "Ask before saving"),
                    ("model", 's', "Only if the person named one"),
                    ("look_in", 'l', "Look first and run only on news: page addresses, folder or file names, knowledge, notes. Empty turns it off."),
                    ("full_daily", 'b', "Run at least once a day even without news"),
                    ("per_day", 'i', "Runs per day, 0 for no limit"),
                    ("why", 's', "One short reason for the time, agent, model and limit")],
                &["action", "name"],
            ),
        );
        offer(
            "change_workflow",
            "Change a workflow",
            "Propose the standing work of a room: who works, who reviews and what comes back.",
            schema(
                &[("room", 's', ""), ("task", 's', "Find passages, Action items or Summarize"), ("workers", 'l', ""),
                    ("reviewer", 's', ""), ("parallel", 'i', "1 to 3"), ("delivery", 's', "Return to chat or Review a page")],
                &["room"],
            ),
        );
    }
    if can("Memory") && can("Brain") {
        offer(
            "memory",
            "Correct or forget a memory",
            "Propose correcting one memory (give the whole new text) or forgetting it (give no text).",
            schema(&[("title", 's', "Exact title"), ("text", 's', "")], &["title"]),
        );
    }
    Ok(found)
}

type Answer = futures::future::BoxFuture<'static, Result<ToolOutput>>;

fn said(text: impl Into<String>) -> ToolOutput {
    ToolOutput { text: text.into(), ..ToolOutput::default() }
}

async fn draft(ctx: ToolContext, name: &'static str, input: Value) -> Result<ToolOutput> {
    ctx.edit(move |ctx, job, _| {
        if name == "schedule" && text(&input, "action").eq_ignore_ascii_case("run") {
            let item = one(ctx, "schedule", text(&input, "name"), "schedule")?;
            // Words read along the way may be what asks for the run, so then the person decides.
            if !job.has("readOutside") && asked_to_run(jobs::typed(job), item.text("name")) {
                execute(ctx, "schedule.run", json!({"id": item.id, "version": item.version}))?;
                job.set("acted", true);
                ctx.save(job)?;
                return Ok(said(format!("Started {} now. No card is needed.", item.text("name"))));
            }
        }
        let mut input = input;
        // A memory being forgotten is kept by its id alone, so that the run holds no copy of it.
        if name == "memory" && text(&input, "text").is_empty() {
            input = json!({"id": memory_named(ctx, &input)?.id});
        }
        let mut calls = job.items("leadCalls").to_vec();
        let call = json!([name, input]);
        if !calls.contains(&call) {
            calls.push(call);
            build(ctx, job, &calls, false)?;
            job.set("leadCalls", calls);
            ctx.save(job)?;
        }
        Ok(said(ON_CARD))
    })
    .await
}

/// Whether the person's own message tells Mercury to run this schedule now: the verb opens a
/// sentence, the whole name follows, and nothing after it says another time.
fn asked_to_run(prompt: &str, name: &str) -> bool {
    let asked = format!(
        r"(?i)(?:^|[.!?\n])\s*(?:(?:mercury|please|now|ok|okay|hey|can you|could you)[,:]?\s+)*(?:run|start|trigger)\s+(?:(?:my|the|our)\s+)?{}(?:\s+(?:schedule|now|please|again|today|for me|right now))*\s*(?:[.!?]|$)",
        regex::escape(name)
    );
    Regex::new(&asked).is_ok_and(|asked| asked.is_match(prompt))
}

// ---- Reading what a model sends ----

fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    input[key].as_str().map_or("", str::trim)
}

fn need<'a>(input: &'a Value, key: &str) -> Result<&'a str> {
    let found = text(input, key);
    valid(!found.is_empty(), &format!("{key} must be a text and not empty."))?;
    Ok(found)
}

/// Models also send a list as one text.
fn list(input: &Value, key: &str) -> Option<Vec<String>> {
    let clean = |text: &str| text.trim().to_string();
    let found: Vec<String> = match &input[key] {
        Value::Array(items) => items.iter().filter_map(Value::as_str).map(clean).collect(),
        Value::String(text) => text.split(',').map(clean).collect(),
        _ => return None,
    };
    Some(found.into_iter().filter(|item| !item.is_empty()).collect())
}

fn flag(input: &Value, key: &str) -> Option<bool> {
    input[key].as_bool().or_else(|| text(input, key).to_lowercase().parse().ok())
}

fn number(input: &Value, key: &str) -> Option<i64> {
    input[key].as_i64().or_else(|| text(input, key).parse().ok())
}

fn pick(value: &str, options: &[&str]) -> Result<String> {
    let found = options.iter().find(|option| option.eq_ignore_ascii_case(value));
    let found = found.ok_or_else(|| Error::new(422, format!("Choose {}.", options.join(" or "))))?;
    Ok((*found).into())
}

/// The one record of `kind` with this name.
fn one(ctx: &Ctx, kind: &str, name: &str, what: &str) -> Result<Entry> {
    let found = ctx.all(kind)?;
    let hint = format!("There is not exactly one {what} named {name}. Use look_around for the exact name.");
    by_name(found, name, &hint)
}

fn agent_named(ctx: &Ctx, name: &str) -> Result<Entry> {
    let mut found = ctx.all("agent")?;
    found.retain(|agent| !agent.has("archived"));
    let hint = format!("There is not exactly one active agent named {name}. Use look_around for the exact name.");
    by_name(found, name, &hint)
}

/// The one memory a call means, by the id kept on the card or by its exact title.
fn memory_named(ctx: &Ctx, input: &Value) -> Result<Entry> {
    if !text(input, "id").is_empty() {
        return ctx.get(text(input, "id"), "knowledge");
    }
    let title = need(input, "title")?;
    let mut found = ctx.all("knowledge")?;
    found.retain(|item| item.text("title").eq_ignore_ascii_case(title) && item.text("state") != "rejected");
    valid(found.len() == 1, "There is not exactly one memory with this title. Ask the person to open the Brain.")?;
    Ok(found.remove(0))
}

/// The label of a model that is set up, by its whole label or the part after the provider.
fn model(ctx: &Ctx, wanted: &str) -> Result<String> {
    let lower = wanted.to_lowercase();
    let known = ctx.config.models();
    let fits = |label: &&String| {
        let label = label.to_lowercase();
        label == lower || label.ends_with(&format!(" · {lower}"))
    };
    let found = known.iter().find(fits).cloned();
    found.ok_or_else(|| Error::new(422, format!("That model is not set up. Choose one of: {}.", known.join(", "))))
}

/// The person's time zone. "Automatic" is the zone of this computer, and on a server that of the
/// window the person last used.
pub(crate) fn zone(ctx: &Ctx) -> Result<Option<String>> {
    let prefs = settings::personal(ctx)?;
    let none = Value::Null;
    let chosen = prefs.get("zone").unwrap_or(&none);
    if let Some(chosen) = chosen.as_str().filter(|zone| zone.parse::<Tz>().is_ok()) {
        return Ok(Some(chosen.into()));
    }
    // A server's own clock is nobody's.
    if ctx.config.desk_person().is_none() {
        return Ok(settings::own_zone(chosen, prefs.get("here").unwrap_or(&none)).map(String::from));
    }
    let link = std::fs::read_link("/etc/localtime").ok();
    let link = link.and_then(|path| path.to_str().map(String::from));
    let name = link.and_then(|path| path.split_once("zoneinfo/").map(|(_, name)| name.to_string()));
    Ok(name.filter(|name| name.parse::<Tz>().is_ok()))
}

// ---- The card ----

struct Card<'a> {
    ctx: &'a Ctx<'a>,
    /// The run that asks.
    job: &'a Entry,
    /// Every record as it was before the first call of the card.
    before: HashMap<String, Entry>,
    /// The versions, from before the card, of the records it was made from.
    pins: Map<String, Value>,
    /// Records this card makes. Their ids differ each time it is made.
    made: HashSet<String>,
    lines: Vec<String>,
    buttons: Vec<String>,
    /// Which agent may use which connection from now on. Kept outside the database.
    apps: Vec<(String, String, bool)>,
    /// Memories this card deletes. The card names them by id and the screen reads them live.
    forgets: Vec<String>,
    /// Set when the card is being carried out.
    keep: bool,
}

impl Card<'_> {
    fn pin(&mut self, item: &Entry) {
        if !self.made.contains(&item.id) {
            let version = self.before.get(&item.id).map_or(item.version, |was| was.version);
            self.pins.entry(item.id.clone()).or_insert_with(|| version.into());
        }
    }

    fn line(&mut self, label: &str, value: &str) {
        let value = if value.is_empty() { "None" } else { value };
        if value.contains('\n') || value.chars().count() > 80 {
            self.lines.push(format!("{label}\n{value}"));
        } else {
            self.lines.push(format!("{label} · {value}"));
        }
    }

    /// One line with what was and what will be. Nothing when they are the same.
    fn differ(&mut self, label: &str, before: &str, after: &str) -> bool {
        if before == after {
            return false;
        }
        let shown = |text: &str| if text.is_empty() { "None".to_string() } else { text.to_string() };
        let (before, after) = (shown(before), shown(after));
        if format!("{before}{after}").contains('\n') || before.chars().count() + after.chars().count() > 80 {
            self.lines.push(format!("{label}\nBefore: {before}\nAfter: {after}"));
        } else {
            self.lines.push(format!("{label} · {before} → {after}"));
        }
        true
    }

    fn hire(&mut self, spec: &Value) -> Result<Entry> {
        let name = need(spec, "name")?;
        let taken = self.ctx.all("agent")?.iter().any(|a| a.text("name").eq_ignore_ascii_case(name));
        valid(!taken, &format!("An agent named {name} already exists."))?;
        let mut fields = json!({"name": name, "purpose": need(spec, "job")?});
        for key in ["title", "rules"] {
            if !text(spec, key).is_empty() {
                fields[key] = text(spec, key).into();
            }
        }
        if !text(spec, "model").is_empty() {
            fields["model"] = model(self.ctx, text(spec, "model"))?.into();
        } else if agents::option(self.ctx, "model", jobs::LOCAL) == jobs::LOCAL {
            // The workspace has no model for its agents. With the tools alone this one could not do
            // its job, so it gets the model of the run that proposes it.
            fields["model"] = self.job.get("model").clone();
        }
        if !text(spec, "permission").is_empty() {
            fields["permission"] = pick(text(spec, "permission"), settings::PERMISSIONS)?.into();
        }
        if let Some(tools) = list(spec, "tools") {
            fields["tools"] = tools.into();
        }
        let made = execute(self.ctx, "agent.hire", fields)?;
        let agent = self.ctx.get(made["id"].as_str().unwrap_or(""), "agent")?;
        self.made.insert(agent.id.clone());
        self.line("New agent", &format!("{} · only you", agent.text("name")));
        self.line("Job", agent.text("purpose"));
        if agent.has("rules") {
            self.line("Rules", agent.text("rules"));
        }
        self.line("Model", agent.text("model"));
        self.line("Permission", agent.text("permission"));
        self.line("Tools", &abilities(&agent));
        Ok(agent)
    }

    /// Asks each new agent of a room to introduce itself, where a model can answer and the room's
    /// lead may ask it to.
    fn introduce(&mut self, room: &str, agents: &[Entry]) -> Result<()> {
        let room = self.ctx.get(room, "room")?;
        let lead = self.ctx.get(room.text("lead"), "agent")?;
        let may = |a: &Entry| a.id == lead.id || lead.contains("tools", "Delegation");
        let speaking: Vec<&Entry> = agents.iter().filter(|a| a.text("model") != jobs::LOCAL && may(a)).collect();
        if speaking.is_empty() {
            return Ok(());
        }
        let names: Vec<&str> = speaking.iter().map(|a| a.text("name")).collect();
        self.line("Then", &format!("{} introduces itself in the room, asked in your name", names.join(", ")));
        if self.keep {
            let thread = agents::main(self.ctx, &room)?.id;
            for agent in speaking {
                let prompt = "Introduce yourself to this room in two short sentences.".to_string();
                let send = jobs::Send { thread: thread.clone(), prompt, delegate: agent.id.clone(), ..Default::default() };
                // Not the room's goal: the person never wrote these words.
                jobs::submit(self.ctx, send, jobs::Submit { aside: true, ..Default::default() })?;
            }
        }
        Ok(())
    }

    fn call(&mut self, tool: &str, input: &Value) -> Result<()> {
        match tool {
            "propose_agent" => self.propose_agent(input),
            "propose_room" => self.propose_room(input),
            "change_agent" => self.change_agent(input),
            "archive_agent" => self.archive_agent(input),
            "change_room" => self.change_room(input),
            "schedule" => self.schedule(input),
            "change_workflow" => self.change_workflow(input),
            "memory" => self.memory(input),
            _ => Err(Error::new(422, "Use a supported change.")),
        }
    }

    fn propose_agent(&mut self, input: &Value) -> Result<()> {
        let agent = self.hire(input)?;
        self.buttons.push(format!("Hire {}", agent.text("name")));
        if !text(input, "room").is_empty() {
            let room = one(self.ctx, "room", text(input, "room"), "room")?;
            let mut next = fields(&room);
            let mut ids = room.strings("agents");
            ids.push(agent.id.clone());
            next["agents"] = ids.into();
            self.save_room(&room, next)?;
            self.line("Room", &format!("{} joins {}", agent.text("name"), room.text("name")));
            self.stops(&room);
            self.introduce(&room.id, &[agent])?;
        }
        Ok(())
    }

    fn propose_room(&mut self, input: &Value) -> Result<()> {
        let name = need(input, "name")?;
        unique_name(self.ctx, name, "")?;
        let brief = need(input, "brief")?;
        valid(!brief.starts_with(['@', '/']), "Write the brief as plain words.")?;
        let mut team = Vec::new();
        for label in list(input, "agents").unwrap_or_default() {
            let agent = agent_named(self.ctx, &label)?;
            self.pin(&agent);
            team.push(agent);
        }
        let hired = input["new_agents"].as_array().cloned().unwrap_or_default();
        for spec in &hired {
            team.push(self.hire(spec)?);
        }
        let lead = need(input, "lead")?;
        let found = team.iter().find(|a| a.text("name").eq_ignore_ascii_case(lead));
        let lead = match found {
            Some(agent) => agent.clone(),
            None => {
                let agent = agent_named(self.ctx, lead)?;
                self.pin(&agent);
                team.push(agent.clone());
                agent
            }
        };
        team.sort_by_key(|a| a.id != lead.id);
        let people = list(input, "people").unwrap_or_default();
        let ids: Vec<&str> = team.iter().map(|a| a.id.as_str()).collect();
        let room = execute(
            self.ctx,
            "room.save",
            json!({"name": name, "agents": ids, "members": people, "lead": lead.id, "goal": clip(brief, 4000),
                "shared": !people.is_empty()}),
        )?;
        let id = room["id"].as_str().unwrap_or("").to_string();
        self.made.insert(id.clone());
        self.line("New room", name);
        let names: Vec<&str> = team.iter().map(|a| a.text("name")).collect();
        self.line("Agents", &names.join(", "));
        self.line("Lead", &format!("{} · {}", lead.text("name"), lead.text("model")));
        if people.is_empty() {
            self.line("Sharing", "Only you and these agents");
        } else {
            self.line("Sharing", &format!("{} can see the whole room and its answers", people.join(", ")));
        }
        self.line("Brief, posted as you to the lead", brief);
        if self.keep {
            let room = self.ctx.get(&id, "room")?;
            let thread = agents::main(self.ctx, &room)?.id;
            let send = jobs::Send { thread, prompt: brief.into(), ..Default::default() };
            // The person said yes to these words, and did not type them.
            let mut first = jobs::submit(self.ctx, send, Default::default())?;
            first.set("typed", "");
            self.ctx.save(&mut first)?;
        }
        self.buttons.push(match hired.is_empty() {
            true => format!("Create room {name}"),
            false => format!("Hire {} and open {name}", hired.len()),
        });
        Ok(())
    }

    fn change_agent(&mut self, input: &Value) -> Result<()> {
        let agent = agent_named(self.ctx, need(input, "agent")?)?;
        self.pin(&agent);
        let mut changes = Map::new();
        for (key, field) in [("name", "name"), ("job", "purpose"), ("title", "title"), ("rules", "rules")] {
            if !text(input, key).is_empty() {
                changes.insert(field.into(), text(input, key).into());
            }
        }
        if !text(input, "model").is_empty() {
            changes.insert("model".into(), model(self.ctx, text(input, "model"))?.into());
        }
        if !text(input, "permission").is_empty() {
            let permission = pick(text(input, "permission"), settings::PERMISSIONS)?;
            changes.insert("permission".into(), permission.into());
        }
        if let Some(tools) = list(input, "tools") {
            changes.insert("tools".into(), tools.into());
        }
        changes.retain(|key, value| agent.get(key) != value);
        let apps = list(input, "apps");
        valid(!changes.is_empty() || apps.is_some(), "The agent already has these settings.")?;
        let name = agent.text("name");
        self.line("Agent", name);
        let mut any = false;
        if !changes.is_empty() {
            let made = execute(
                self.ctx,
                "agent.change",
                json!({"id": agent.id, "version": agent.version, "changes": changes}),
            )?;
            let next = self.ctx.get(made["id"].as_str().unwrap_or(""), "agent")?;
            for (field, label) in [("name", "Name"), ("title", "Role"), ("purpose", "Job"), ("rules", "Rules"),
                ("model", "Model"), ("permission", "Permission")]
            {
                any |= self.differ(label, agent.text(field), next.text(field));
            }
            any |= self.differ("Tools", &abilities(&agent), &abilities(&next));
        }
        if let Some(wanted) = apps {
            any |= self.allow_apps(&agent, &wanted)?;
        }
        valid(any, "The agent already has these settings.")?;
        self.buttons.push(format!("Change {name}"));
        Ok(())
    }

    fn allow_apps(&mut self, agent: &Entry, wanted: &[String]) -> Result<bool> {
        let hub = self.ctx.config.apps.get();
        let found = hub.map(|hub| hub.connected(&self.ctx.actor, agent)).unwrap_or_default();
        for name in wanted {
            let known = found.iter().any(|(_, app, _)| app.eq_ignore_ascii_case(name));
            valid(known, &format!("{name} is not connected. {APPS}"))?;
        }
        let names = |allowed: &dyn Fn(&(String, String, bool)) -> bool| {
            let mut names: Vec<&str> = found.iter().filter(|c| allowed(c)).map(|c| c.1.as_str()).collect();
            names.sort_unstable();
            names.join(", ")
        };
        let asked = |app: &str| wanted.iter().any(|name| name.eq_ignore_ascii_case(app));
        let (before, after) = (names(&|c| c.2), names(&|c| asked(&c.1)));
        for (id, app, on) in &found {
            // Switching an app off is allowed for any agent, as on the Connections screen.
            if asked(app) && !*on {
                let own = agent.owner == self.ctx.actor;
                require(own, 403, "You can connect apps only to your own agents.")?;
                let reaches = hub.map(|hub| hub.would_reach(&self.ctx.actor, id, agent));
                let none = format!("{name} may not use {app}, as chosen for it. Change that on its page.", name = agent.text("name"));
                valid(reaches != Some(false), &none)?;
            }
            if asked(app) != *on {
                self.apps.push((id.clone(), agent.id.clone(), asked(app)));
            }
        }
        Ok(self.differ("Apps", &before, &after))
    }

    fn archive_agent(&mut self, input: &Value) -> Result<()> {
        let restore = flag(input, "restore") == Some(true);
        let name = need(input, "agent")?;
        let mut found = self.ctx.all("agent")?;
        found.retain(|a| a.has("archived") == restore);
        let state = if restore { "archived" } else { "active" };
        let agent = by_name(found, name, &format!("There is not exactly one {state} agent named {name}."))?;
        self.pin(&agent);
        execute(self.ctx, "agent.archive", json!({"id": agent.id, "version": agent.version, "archived": !restore}))?;
        let name = agent.text("name");
        self.line("Agent", name);
        let (before, after) = if restore { ("Archived", "Active") } else { ("Active", "Archived") };
        self.differ("Status", before, after);
        if !restore {
            self.line("Also", "Its work stops and its schedules pause. Its chats stay.");
        }
        self.buttons.push(format!("{} {name}", if restore { "Restore" } else { "Archive" }));
        Ok(())
    }

    fn save_room(&mut self, room: &Entry, next: Value) -> Result<Entry> {
        self.pin(room);
        for id in room.strings("agents") {
            let agent = self.ctx.get(&id, "agent")?;
            self.pin(&agent);
        }
        let saved = execute(self.ctx, "room.save", next)?;
        self.ctx.get(saved["id"].as_str().unwrap_or(""), "room")
    }

    fn stops(&mut self, room: &Entry) {
        self.line("Also", &format!("Work in {} that is under way stops and its schedules pause.", room.text("name")));
    }

    fn change_room(&mut self, input: &Value) -> Result<()> {
        let room = one(self.ctx, "room", need(input, "room")?, "room")?;
        let mut next = fields(&room);
        let name_of = |ctx: &Ctx, id: &str| ctx.get(id, "agent").map(|a| a.text("name").to_string());
        let mut ids = room.strings("agents");
        for label in list(input, "remove").unwrap_or_default() {
            let agent = agent_named(self.ctx, &label)?;
            valid(ids.contains(&agent.id), &format!("{label} is not in this room."))?;
            ids.retain(|id| *id != agent.id);
        }
        let mut added = Vec::new();
        for label in list(input, "add").unwrap_or_default() {
            let agent = agent_named(self.ctx, &label)?;
            valid(!ids.contains(&agent.id), &format!("{label} is already in this room."))?;
            self.pin(&agent);
            ids.push(agent.id.clone());
            added.push(agent);
        }
        self.line("Room", room.text("name"));
        let mut hired = Vec::new();
        for spec in input["new_agents"].as_array().cloned().unwrap_or_default() {
            let agent = self.hire(&spec)?;
            ids.push(agent.id.clone());
            hired.push(agent);
        }
        next["agents"] = ids.clone().into();
        let mut members = room.strings("members");
        members.extend(list(input, "invite").unwrap_or_default().iter().map(|a| a.to_lowercase()));
        let gone: Vec<String> = list(input, "exclude").unwrap_or_default().iter().map(|a| a.to_lowercase()).collect();
        members.retain(|member| !gone.contains(member));
        let mut shared = room.has("shared") || !list(input, "invite").unwrap_or_default().is_empty();
        if flag(input, "private") == Some(true) {
            (shared, members) = (false, vec![]);
        }
        next["members"] = members.clone().into();
        next["shared"] = shared.into();
        if !text(input, "name").is_empty() {
            unique_name(self.ctx, text(input, "name"), &room.id)?;
        }
        for key in ["name", "goal", "rules"] {
            if !text(input, key).is_empty() {
                next[key] = text(input, key).into();
            }
        }
        if !text(input, "lead").is_empty() {
            let lead = text(input, "lead");
            let found = ids.iter().find(|id| name_of(self.ctx, id).is_ok_and(|n| n.eq_ignore_ascii_case(lead)));
            let found = found.ok_or_else(|| Error::new(422, format!("{lead} is not in this room.")))?;
            next["lead"] = found.as_str().into();
        }
        valid(ids.iter().any(|id| next["lead"] == id.as_str()), "Name a new lead before removing this one.")?;
        let saved = self.save_room(&room, next)?;
        let mut any = self.differ("Name", room.text("name"), saved.text("name"));
        any |= self.differ("Lead", &name_of(self.ctx, room.text("lead"))?, &name_of(self.ctx, saved.text("lead"))?);
        let names = |ids: Vec<String>| -> Result<String> {
            Ok(ids.iter().map(|id| name_of(self.ctx, id)).collect::<Result<Vec<_>>>()?.join(", "))
        };
        let (before, after) = (names(room.strings("agents"))?, names(saved.strings("agents"))?);
        any |= self.differ("Agents", &before, &after);
        any |= self.differ("Goal", room.text("goal"), saved.text("goal"));
        any |= self.differ("Rules", room.text("rules"), saved.text("rules"));
        let people = |room: &Entry| match room.strings("members") {
            members if !room.has("shared") || members.is_empty() => "Only you".to_string(),
            members => members.join(", "),
        };
        if self.differ("People who see it", &people(&room), &people(&saved)) {
            any = true;
            if saved.strings("members").iter().any(|m| !room.contains("members", m)) {
                self.line("Sharing", "New people see this room’s whole history.");
            }
        }
        valid(any, "The room already has these settings.")?;
        const POLICY: [&str; 5] = ["agents", "members", "lead", "shared", "rules"];
        if POLICY.iter().any(|key| room.get(key) != saved.get(key)) {
            self.stops(&room);
        }
        self.introduce(&saved.id, &hired)?;
        self.buttons.push(match hired.as_slice() {
            [] => format!("Change {}", room.text("name")),
            [agent] => format!("Hire {}", agent.text("name")),
            agents => format!("Hire {} agents", agents.len()),
        });
        Ok(())
    }

    fn schedule(&mut self, input: &Value) -> Result<()> {
        let action = pick(need(input, "action")?, &["create", "change", "run"])?;
        let name = need(input, "name")?;
        if action == "run" {
            let item = one(self.ctx, "schedule", name, "schedule")?;
            self.pin(&item);
            execute(self.ctx, "schedule.run", json!({"id": item.id, "version": item.version}))?;
            self.line("Run now", item.text("name"));
            self.buttons.push(format!("Run {} now", item.text("name")));
            return Ok(());
        }
        let old = match action.as_str() {
            "change" => Some(one(self.ctx, "schedule", name, "schedule")?),
            _ => {
                let taken = self.ctx.all("schedule")?.iter().any(|s| s.text("name").eq_ignore_ascii_case(name));
                valid(!taken, &format!("A schedule named {name} already exists. Change it instead."))?;
                None
            }
        };
        let room = match &old {
            Some(item) if item.has("room") => Some(self.ctx.get(item.text("room"), "room")?),
            None if !text(input, "room").is_empty() => Some(one(self.ctx, "room", text(input, "room"), "room")?),
            _ => None,
        };
        let agent = match (&old, text(input, "agent")) {
            (Some(item), _) => self.ctx.get(item.text("agent"), "agent")?,
            (None, "") => {
                let id = room.as_ref().map_or(self.job.text("agent"), |room| room.text("lead"));
                self.ctx.get(id, "agent")?
            }
            (None, label) => agent_named(self.ctx, label)?,
        };
        self.pin(&agent);
        if let Some(room) = &room {
            self.pin(room);
        }
        let mut data = json!({"name": name, "agent": agent.id, "frequency": "Daily", "enabled": true,
            "room": room.as_ref().map_or("", |r| r.id.as_str())});
        match &old {
            Some(item) => {
                self.pin(item);
                const SAVED: [&str; 20] = ["name", "prompt", "zone", "frequency", "at", "onDate", "interval",
                    "endHour", "days", "monthDay", "enabled", "away", "notify", "skipWeekends", "ask", "model", "look",
                    "sources", "fullDaily", "perDay"];
                // A schedule saved before a setting existed has none of it.
                for key in SAVED {
                    if !item.get(key).is_null() {
                        data[key] = item.get(key).clone();
                    }
                }
                data["leadJob"] = item.has("leadJob").into();
                // Another agent is another audience, which the schedule refuses for itself.
                if !text(input, "agent").is_empty() {
                    data["agent"] = agent_named(self.ctx, text(input, "agent"))?.id.into();
                }
                data["id"] = item.id.as_str().into();
                data["version"] = item.version.into();
            }
            None => {
                data["prompt"] = need(input, "task")?.into();
                let zone = zone(self.ctx)?;
                valid(zone.is_some() || !text(input, "zone").is_empty(), "Set your time zone in Settings first.")?;
                data["zone"] = zone.into();
            }
        }
        // A task written here is approved on the card, and still nobody typed it.
        if !text(input, "task").is_empty() || old.as_ref().is_none_or(|item| item.has("written")) {
            data["written"] = true.into();
        }
        for (key, field) in [("task", "prompt"), ("time", "at"), ("zone", "zone"), ("date", "onDate")] {
            if !text(input, key).is_empty() {
                data[field] = text(input, key).into();
            }
        }
        if !text(input, "frequency").is_empty() {
            let wanted = text(input, "frequency");
            let wanted = if wanted.eq_ignore_ascii_case("weekly") { "Weekdays" } else { wanted };
            data["frequency"] = pick(wanted, &["Once", "Hourly", "Daily", "Weekdays", "Monthly"])?.into();
        }
        if let Some(days) = list(input, "days") {
            let day = |text: &String| {
                let text = text.to_lowercase();
                let found = WEEKDAYS.iter().position(|d| text.len() >= 3 && d.to_lowercase().starts_with(&text));
                found.ok_or_else(|| Error::new(422, "Name the days, for example Monday."))
            };
            data["days"] = days.iter().map(day).collect::<Result<Vec<_>>>()?.into();
        }
        if !text(input, "model").is_empty() {
            data["model"] = text(input, "model").into();
        }
        if let Some(names) = list(input, "look_in") {
            let sources = names.iter().map(|name| source(self.ctx, name)).collect::<Result<Vec<_>>>()?;
            data["look"] = (!sources.is_empty()).into();
            data["sources"] = sources.into();
        }
        if let Some(value) = flag(input, "full_daily") {
            data["fullDaily"] = value.into();
        }
        for (key, field) in [("month_day", "monthDay"), ("every_hours", "interval"), ("per_day", "perDay")] {
            if let Some(value) = number(input, key) {
                data[field] = value.into();
            }
        }
        for (key, field) in [("enabled", "enabled"), ("ask", "ask")] {
            if let Some(value) = flag(input, key) {
                data[field] = value.into();
            }
        }
        valid(old.is_some() || data["at"].is_string() || data["frequency"] == "Hourly", "Say at what time.")?;
        let only_switch = old.as_ref().filter(|item| {
            let same = data.as_object().is_some_and(|fields| {
                fields.iter().all(|(key, value)| {
                    ["enabled", "id", "version"].contains(&key.as_str()) || item.get(key) == value
                })
            });
            same && item.get("enabled") != &data["enabled"]
        });
        let made = match only_switch {
            Some(item) => execute(
                self.ctx,
                "schedule.enable",
                json!({"id": item.id, "version": item.version, "enabled": data["enabled"]}),
            )?,
            None => execute(self.ctx, "schedule.save", data)?,
        };
        let next = self.ctx.get(made["id"].as_str().unwrap_or(""), "schedule")?;
        let own = zone(self.ctx)?;
        // An earlier call on this card may have paused it already: "before" is how it was before the card.
        let was = old.as_ref().map(|item| self.before.get(&item.id).unwrap_or(item).clone());
        match &was {
            None => {
                self.made.insert(next.id.clone());
                self.line("New schedule", next.text("name"));
                self.line("What it does", next.text("prompt"));
                self.line("When", &cadence(&next, own.as_deref()));
                if next.get("enabled") != &Value::Bool(true) {
                    self.line("Status", "Paused");
                }
            }
            Some(item) => {
                self.line("Schedule", item.text("name"));
                let mut any = self.differ("What it does", item.text("prompt"), next.text("prompt"));
                any |= self.differ("When", &cadence(item, own.as_deref()), &cadence(&next, own.as_deref()));
                let state = |s: &Entry| if s.has("enabled") { "On" } else { "Paused" };
                any |= self.differ("Status", state(item), state(&next));
                let asks = |s: &Entry| asks(s, &agent);
                any |= self.differ("Asks first", asks(item), asks(&next));
                any |= self.differ("Model", &model_of(item, &agent), &model_of(&next, &agent));
                any |= self.differ("Look first", &looks(self.ctx, item), &looks(self.ctx, &next));
                any |= self.differ("Runs per day", &limit(item), &limit(&next));
                let touched = old.as_ref().is_some_and(|now| now.version != item.version);
                valid(any || touched, "The schedule already has these settings.")?;
            }
        }
        let model = model_of(&next, &agent);
        self.line("Agent and model", &format!("{} · {model}", agent.text("name")));
        self.line("Asks first", asks(&next, &agent));
        self.line("Look first", &looks(self.ctx, &next));
        let most = match next.int("perDay") {
            0 => daily(&next),
            most => most.min(daily(&next)),
        };
        self.line("Runs by itself", &format!("At most {most} a day"));
        // No price list exists, so only work that asks no model has a known cost.
        self.line("Cost", if model == jobs::LOCAL { "No model charge" } else { "Not known" });
        if !text(input, "why").is_empty() {
            self.line("Why", text(input, "why"));
        }
        let mut shared = false;
        if let Some(room) = &room {
            shared = !room.strings("members").is_empty();
            let who = if shared { "Everyone in it can see the schedule and its answers." } else { "Only you see it." };
            self.line("Answers in room", &format!("{}. {who}", room.text("name")));
        }
        self.buttons.push(match (&old, only_switch.is_some()) {
            (None, _) if shared => "Share and create".into(),
            (None, _) => "Create schedule".into(),
            (Some(_), true) if next.has("enabled") => "Resume schedule".into(),
            (Some(_), true) => "Pause schedule".into(),
            (Some(_), false) => "Change schedule".into(),
        });
        Ok(())
    }

    fn change_workflow(&mut self, input: &Value) -> Result<()> {
        let room = one(self.ctx, "room", need(input, "room")?, "room")?;
        self.pin(&room);
        let flow = self.ctx.all("workflow")?.into_iter().find(|flow| flow.text("room") == room.id);
        let before = flow.as_ref().map_or(Value::Null, |flow| flow.get("spec").clone());
        let mut spec = match &flow {
            Some(flow) => {
                self.pin(flow);
                before.clone()
            }
            None => json!({"parallel": 1, "task": "Find passages", "delivery": "Return to chat"}),
        };
        if !text(input, "task").is_empty() {
            spec["task"] = pick(text(input, "task"), &["Find passages", "Action items", "Summarize"])?.into();
        }
        if !text(input, "delivery").is_empty() {
            spec["delivery"] = pick(text(input, "delivery"), &["Return to chat", "Review a page"])?.into();
        }
        if let Some(parallel) = number(input, "parallel") {
            spec["parallel"] = parallel.into();
        }
        if let Some(workers) = list(input, "workers") {
            let ids = workers.iter().map(|w| agent_named(self.ctx, w).map(|a| a.id));
            spec["workers"] = ids.collect::<Result<Vec<_>>>()?.into();
        }
        if !text(input, "reviewer").is_empty() {
            spec["reviewer"] = agent_named(self.ctx, text(input, "reviewer"))?.id.into();
        }
        valid(spec["workers"].is_array() && spec["reviewer"].is_string(), "Name the workers and the reviewer.")?;
        valid(spec != before, "The workflow already has these settings.")?;
        let revision = flow.as_ref().map_or(0, |flow| flow.version);
        let plan = execute(self.ctx, "workflow.propose", json!({"room": room.id, "revision": revision, "spec": spec}))?;
        execute(
            self.ctx,
            "workflow.decide",
            json!({"id": plan["id"], "version": plan["version"], "accept": true}),
        )?;
        self.line("Workflow of", room.text("name"));
        let name_of = |id: &Value| {
            id.as_str().and_then(|id| self.ctx.get(id, "agent").ok()).map_or(String::new(), |a| a.text("name").into())
        };
        let shown = |spec: &Value| {
            let workers = spec["workers"].as_array().into_iter().flatten().map(name_of).collect::<Vec<_>>();
            [
                ("Step", spec["task"].as_str().unwrap_or("").to_string()),
                ("Workers", workers.join(", ")),
                ("Reviewer", name_of(&spec["reviewer"])),
                ("At the same time", spec["parallel"].as_i64().map_or(String::new(), |n| n.to_string())),
                ("Result", spec["delivery"].as_str().unwrap_or("").to_string()),
            ]
        };
        for ((label, before), (_, after)) in shown(&before).into_iter().zip(shown(&spec)) {
            self.differ(label, &before, &after);
        }
        self.buttons.push(if flow.is_some() { "Change workflow" } else { "Start workflow" }.into());
        Ok(())
    }

    fn memory(&mut self, input: &Value) -> Result<()> {
        let item = memory_named(self.ctx, input)?;
        self.pin(&item);
        let source = self.ctx.get(item.text("source"), "source")?;
        self.pin(&source);
        let new = text(input, "text");
        if !new.is_empty() {
            self.line("Memory", item.text("title"));
        }
        if item.scope == "workspace" {
            self.line("Sharing", "Everyone in this workspace can see this memory.");
        } else if item.has("room") {
            let room = self.ctx.get(item.text("room"), "room")?;
            if room.has("shared") && !room.strings("members").is_empty() {
                self.line("Sharing", &format!("Everyone in {} can see this memory.", room.text("name")));
            }
        }
        if new.is_empty() {
            execute(self.ctx, "brain.delete", json!({"id": item.id, "version": item.version}))?;
            self.line("Also", "Forgetting deletes it and its history. Earlier chat messages stay. You can’t undo this.");
            self.forgets.push(item.id.clone());
            self.buttons.push("Forget memory".into());
            return Ok(());
        }
        valid(new != item.text("text"), "The memory already has this text.")?;
        let heading = clip(item.text("text").lines().next().unwrap_or(""), 90);
        let kept = if item.text("title") == heading { "" } else { item.text("title") };
        execute(
            self.ctx,
            "brain.edit",
            json!({"id": item.id, "version": item.version, "area": item.text("area"), "title": kept, "text": new,
                "slot": item.text("slot"), "description": item.text("description")}),
        )?;
        self.differ("Text", item.text("text"), new);
        if item.has("inferred") {
            self.line("Also", "It goes back to To review before agents use it.");
        }
        self.buttons.push("Correct memory".into());
        Ok(())
    }
}

fn abilities(agent: &Entry) -> String {
    let shown = |tool: String| match tool.as_str() {
        "Computer" => "Change files on this Mac".into(),
        "Mac" => "Use other apps on this Mac".into(),
        _ => tool,
    };
    agent.strings("tools").into_iter().map(shown).collect::<Vec<_>>().join(", ")
}

/// Everything the room editor submits, as the room is now.
fn fields(room: &Entry) -> Value {
    let mut fields = json!({"id": room.id, "version": room.version});
    for key in ["name", "agents", "members", "lead", "goal", "rules", "shared", "reports", "location", "permission"] {
        if !room.get(key).is_null() {
            fields[key] = room.get(key).clone();
        }
    }
    fields
}

fn model_of(schedule: &Entry, agent: &Entry) -> String {
    let own = schedule.text("model");
    if own.is_empty() { agent.text("model") } else { own }.into()
}

fn limit(schedule: &Entry) -> String {
    match schedule.int("perDay") {
        0 => "No limit".into(),
        most => most.to_string(),
    }
}

/// What a name in `look_in` points at.
fn source(ctx: &Ctx, name: &str) -> Result<Value> {
    Ok(match name.to_lowercase().as_str() {
        "knowledge" => json!({"kind": "knowledge"}),
        "notes" => json!({"kind": "notes"}),
        _ if name.contains("://") => json!({"kind": "page", "address": name}),
        _ => match one(ctx, "folder", name, "folder") {
            Ok(folder) => json!({"kind": "folder", "id": folder.id}),
            Err(_) => json!({"kind": "file", "id": one(ctx, "artifact", name, "folder or file")?.id}),
        },
    })
}

/// What a schedule looks at before it runs, in words.
fn looks(ctx: &Ctx, schedule: &Entry) -> String {
    if !schedule.has("look") {
        return "No, every time runs".into();
    }
    let name = |id: &Value| {
        // Only what the person may still open is named, whatever it was when it was chosen.
        let found = ctx.find(id.as_str().unwrap_or(""));
        found.map_or("Unavailable".to_string(), |item| item.text("name").into())
    };
    let seen: Vec<String> = schedule
        .items("sources")
        .iter()
        .map(|source| match source["kind"].as_str() {
            Some("page") => source["address"].as_str().unwrap_or("").into(),
            Some("folder" | "file") => name(&source["id"]),
            Some("knowledge") => "Saved knowledge".into(),
            _ => "Your notes".into(),
        })
        .collect();
    let daily = if schedule.has("fullDaily") { ". One full run a day anyway" } else { "" };
    format!("At {}{daily}", seen.join(", "))
}

fn asks(schedule: &Entry, agent: &Entry) -> &'static str {
    if schedule.has("ask") || agent.text("permission") != "Just do it" { "Yes" } else { "No" }
}

/// Runs the clock can start in one day.
fn daily(schedule: &Entry) -> i64 {
    if schedule.text("frequency") != "Hourly" {
        return 1;
    }
    let start: i64 = schedule.text("at").get(..2).and_then(|hour| hour.parse().ok()).unwrap_or(0);
    (schedule.int("endHour") - start).max(0) / schedule.int("interval").max(1) + 1
}

/// When a schedule runs, with the person's own time beside another zone's.
fn cadence(item: &Entry, own: Option<&str>) -> String {
    let (at, zone) = (item.text("at"), item.text("zone"));
    let days = || {
        let chosen = item.items("days").iter().filter_map(Value::as_u64);
        let names = chosen.filter_map(|day| WEEKDAYS.get(usize::try_from(day).ok()?).copied());
        names.collect::<Vec<_>>().join(", ")
    };
    let mut when = match item.text("frequency") {
        "Once" => format!("Once on {} at {at}", item.text("onDate")),
        "Hourly" => format!("Every {} hours from {at} to {}:00", item.int("interval"), item.int("endHour")),
        "Weekdays" => format!("{} at {at}", days()),
        "Monthly" => format!("Day {} of each month at {at}", item.int("monthDay")),
        _ => format!("Every day at {at}"),
    };
    if item.has("skipWeekends") {
        when += ", not on weekends";
    }
    when = format!("{when}, {zone}");
    if let Some(own) = own.filter(|own| *own != zone) {
        let next = schedules::upcoming(&item.data, now());
        if let (Ok(own_zone), Some(next)) = (own.parse::<Tz>(), Utc.timestamp_millis_opt(next).single()) {
            when = format!("{when} ({} your time, {own})", next.with_timezone(&own_zone).format("%H:%M"));
        }
    }
    when
}

struct Built {
    text: String,
    button: String,
    pins: Value,
    apps: Vec<(String, String, bool)>,
    forgets: Vec<String>,
}

/// Puts back the words of replies being written that a preview stopped and then did not.
fn restore(ctx: &Ctx, words: HashMap<String, (String, i64)>) {
    let mut partial = ctx.config.partial.lock().expect("partial");
    for (job, (said, saved)) in words {
        let current = partial.entry(job).or_insert_with(|| (String::new(), saved));
        if !current.0.starts_with(&said) {
            current.0.insert_str(0, &said);
        }
    }
}

/// Runs the card's actions in order. Without `keep` they are undone again. Either all stay or none.
fn build(ctx: &Ctx, job: &Entry, calls: &[Value], keep: bool) -> Result<Built> {
    let before = ctx.everything()?.into_iter().map(|item| (item.id.clone(), item)).collect();
    // Kept in memory, where undoing the database does not reach.
    let words = ctx.config.partial.lock().expect("partial").clone();
    ctx.db.execute_batch("SAVEPOINT lead_card")?;
    let mut card = Card {
        ctx,
        job,
        before,
        pins: Map::new(),
        made: HashSet::new(),
        lines: vec![],
        buttons: vec![],
        apps: vec![],
        forgets: vec![],
        keep,
    };
    let done = calls.iter().try_for_each(|call| card.call(call[0].as_str().unwrap_or(""), &call[1]));
    if done.is_err() || !keep {
        ctx.db.execute_batch("ROLLBACK TO lead_card")?;
        restore(ctx, words);
    }
    ctx.db.execute_batch("RELEASE lead_card")?;
    done?;
    let button = match card.buttons.as_slice() {
        [only] => only.clone(),
        all => format!("Apply all {} changes", all.len()),
    };
    Ok(Built { text: card.lines.join("\n"), button, pins: card.pins.into(), apps: card.apps, forgets: card.forgets })
}

/// Shows the one card of a run that filled it. `said` is the model's own answer.
pub(crate) fn card(ctx: &Ctx, job: &mut Entry, said: &str) -> Result<()> {
    let built = build(ctx, job, job.items("leadCalls"), false)?;
    let forgets = built.forgets;
    let (mut said, mut tool) = (said, "lead");
    // What the model said, or what it was shown, may repeat the memory that is to be forgotten.
    if !forgets.is_empty() {
        (said, tool) = ("", "forget");
        if let Some(Value::Array(cited)) = job.data.get_mut("citations") {
            cited.retain(|link| !forgets.iter().any(|id| link["id"] == id.as_str()));
        }
    }
    let leadcard = json!({"pins": built.pins, "text": built.text, "button": built.button, "said": said,
        "forgets": forgets});
    job.set("leadCard", leadcard);
    job.set("proposal", json!({"tool": tool, "name": built.button, "text": built.text}));
    job.set("askUntil", now() + OPEN);
    step(job, "Prepared a change for review", "Mercury");
    waiting(ctx, job, "approval", &format!("{}?", built.button))
}

/// The card again, refused unless it still says what the person saw.
fn check(ctx: &Ctx, job: &Entry, keep: bool) -> Result<Built> {
    let shown = job.get("leadCard");
    // Looked at before anything runs, so that a change never takes effect on other versions.
    let fresh = build(ctx, job, job.items("leadCalls"), false);
    let fresh = fresh.map_err(|error| Error::new(409, format!("{CHANGED} {}", error.message)))?;
    let same = shown["pins"] == fresh.pins && shown["text"] == fresh.text.as_str();
    require(same, 409, CHANGED)?;
    if keep { build(ctx, job, job.items("leadCalls"), true) } else { Ok(fresh) }
}

fn decide(ctx: &Ctx, job: &mut Entry, _: &Respond) -> Result<()> {
    check(ctx, job, false).map(|_| ())
}

fn done(ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let summary = format!("Done: {}.", job.get("leadCard")["button"].as_str().unwrap_or("the change"));
    step(job, "Applied the listed changes together", "Mercury");
    finish(ctx, job, "completed", &summary)?;
    Ok(Next::Rest)
}

fn apply(_: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    require(job.text("decision") == "approved", 403, "Approval required.")?;
    let built = check(ctx, job, true)?;
    if built.apps.is_empty() {
        return done(ctx, job);
    }
    // Connections keep their own file and their own record, so they are set once the rest is saved.
    let hub = ctx.config.apps.get().cloned().ok_or_else(|| Error::new(422, APPS))?;
    let owner = ctx.actor.clone();
    let apps = built.apps.into_iter().map(|(id, agent, on)| Ok((id, ctx.find(&agent)?, on)));
    let apps = apps.collect::<Result<Vec<_>>>()?;
    Ok(Next::Spawn(Box::pin(async move {
        let set = move || apps.iter().try_for_each(|(id, agent, on)| hub.set_agent(&owner, id, agent, *on).map(|_| ()));
        let set = tokio::task::spawn_blocking(set).await;
        set.unwrap_or_else(|_| Err(Error::new(500, "App access could not be saved.")))?;
        Ok(Value::Null)
    })))
}

fn applied(ctx: &Ctx, job: &mut Entry, result: Result<Value>) -> Result<Next> {
    if let Err(error) = result {
        let why = format!("The other changes were made, but app access could not be set: {}", error.message);
        finish(ctx, job, "failed", &why)?;
        return Ok(Next::Rest);
    }
    done(ctx, job)
}

const WITH_FILES: &str = "Changes cannot be proposed in a message that has files with it, so the tools for hiring, \
    changing and scheduling are not offered now. If the person asks for such a change, say so and ask them to send the \
    request again in a message without files.";

/// Whether only the attached files keep the lead's tools from this run.
fn held_back(ctx: &Ctx, job: &Entry) -> bool {
    let mut bare = job.clone();
    bare.remove("attachments");
    job.has("attachments")
        && job.text("permission") != "Read only"
        && ctx.load(job.text("agent")).ok().flatten().is_some_and(|agent| private(ctx, &agent, &bare))
}

/// What the lead is told about this request: why its tools are missing, or about a card that the person
/// wants changed.
pub(crate) fn revising(ctx: &Ctx, job: &Entry) -> String {
    if held_back(ctx, job) {
        return WITH_FILES.into();
    }
    let old = ctx.get(job.text("revises"), "job").ok().filter(|old| old.has("leadCard"));
    old.map_or(String::new(), |old| {
        // A forgotten memory was kept by id. The model knows it by its title.
        let named = |call: &Value| match ctx.get(text(&call[1], "id"), "knowledge") {
            Ok(item) => json!([call[0], {"title": item.text("title")}]),
            Err(_) => call.clone(),
        };
        let calls = Value::from(old.items("leadCalls").iter().map(named).collect::<Vec<_>>());
        format!("The person wants your last proposal changed. Propose it again, whole, with their change. It was: {calls}")
    })
}

// ---- Looking ----

async fn look(ctx: ToolContext) -> Result<ToolOutput> {
    ctx.edit(|ctx, job, _| {
        let mut out = Vec::new();
        let everything = ctx.everything()?;
        let name = |id: &str| everything.iter().find(|e| e.id == id).map_or("", |e| e.text("name"));
        let mut block = |title: &str, mut lines: Vec<String>| {
            if lines.is_empty() {
                lines.push("None".into());
            }
            lines.truncate(30);
            out.push(format!("{title}\n{}", lines.join("\n")));
        };
        let mut needs = Vec::new();
        for item in &everything {
            if let Some(label) = attention::label(ctx, item)? {
                needs.push(label);
            }
        }
        block("Waiting for the person", needs);
        let locks = Locks::new(ctx.config);
        let working = everything.iter().filter(|e| {
            e.kind == "job" && e.id != job.id && matches!(e.text("status"), "queued" | "running" | "waiting")
        });
        let working = working.map(|item| {
            let mut data = item.data.clone();
            locks.withhold(&item.owner, &mut data);
            let prompt = data.get("prompt").and_then(Value::as_str).unwrap_or("");
            format!("{} · {} · {}", item.text("agentName"), item.text("status"), clip(prompt, 80))
        });
        block("Under way", working.collect());
        let of = |kind: &str| everything.iter().filter(|e| e.kind == kind).collect::<Vec<_>>();
        let agents = of("agent").into_iter().map(|a| {
            let gone = if a.has("archived") { " · archived" } else { "" };
            format!("{} · {} · {} · {}{gone}", a.text("name"), a.text("title"), a.text("model"), a.text("permission"))
        });
        block("Agents", agents.collect());
        let rooms = of("room").into_iter().map(|room| {
            let team: Vec<&str> = room.items("agents").iter().filter_map(Value::as_str).map(name).collect();
            let shared = if room.has("shared") { " · shared" } else { "" };
            format!("{} · lead {} · {}{shared}", room.text("name"), name(room.text("lead")), team.join(", "))
        });
        block("Rooms", rooms.collect());
        let own = zone(ctx)?;
        let plans = of("schedule").into_iter().filter(|s| s.owner == ctx.actor).map(|item| {
            let state = if item.has("enabled") { "on" } else { "paused" };
            let why = item.text("reason");
            format!("{} · {} · {} · {state} {why}", item.text("name"), cadence(item, own.as_deref()), name(item.text("agent")))
        });
        block("Schedules", plans.collect());
        block("Models set up (not tested here)", ctx.config.models());
        let hub = ctx.config.apps.get();
        let asking = ctx.find(job.text("agent"))?;
        let apps = hub.map(|hub| hub.connected(&ctx.actor, &asking)).unwrap_or_default();
        block("Connected apps", apps.into_iter().map(|(_, app, _)| app).collect());
        Ok(said(out.join("\n\n")))
    })
    .await
}
