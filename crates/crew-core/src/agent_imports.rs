//! Creates only reviewed text records. No source archives or provider settings.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};

use crate::agents::Ability;
use crate::fields::{Line, List, Text, parse};
use crate::{Action, Ctx, Entry, Module, Result, agents, catalog, library, rooms, schedules, valid};

/// A backstop for explicit labels, not a guarantee of confidentiality. The person's review stays
/// necessary for unlabelled private information.
static SENSITIVE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\b(?:api[-_ ]?key|access[-_ ]?token|auth(?:orization)?|tokens?|",
        r#"password|passphrase|client[-_ ]?secret|secret|cookie|credential)s?["']?\s*[:=]"#,
        r"|\bbearer\s+[\w.-]+|-----BEGIN [\w ]*PRIVATE KEY-----",
        r"|https?://[^\s/]+@|https?://[^\s?]+\?\S+=",
    ))
    .expect("sensitive")
});

/// Only `true` is accepted: every record needs the person's review.
#[derive(Debug, Serialize)]
struct Reviewed(bool);

impl<'de> Deserialize<'de> for Reviewed {
    fn deserialize<D: Deserializer<'de>>(source: D) -> std::result::Result<Self, D::Error> {
        match bool::deserialize(source)? {
            true => Ok(Self(true)),
            false => Err(D::Error::custom("Input should be True")),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Page,
    Skill,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    name: Text<1, 80>,
    text: Text<1, 50000>,
    kind: Kind,
    reviewed: Reviewed,
    /// For a skill: when it fits and what it uses.
    #[serde(default)]
    when: Text<0, 300>,
    #[serde(default)]
    tools: Vec<Ability>,
}

fn one() -> i64 {
    1
}

fn evening() -> i64 {
    20
}

/// Only wall-clock recurrences. The new owner must resume each one.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Plan {
    name: Text<1, 120>,
    prompt: Text<1, 12000>,
    frequency: Frequency,
    at: Line,
    zone: Text<1, 80>,
    #[serde(default)]
    days: List<i64, 0, 7>,
    #[serde(default = "one")]
    month_day: i64,
    #[serde(default = "one")]
    interval: i64,
    #[serde(default = "evening")]
    end_hour: i64,
    reviewed: Reviewed,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum Frequency {
    Daily,
    Weekdays,
    Monthly,
    Hourly,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum Origin {
    Instructions,
    Markdown,
    Skill,
    #[serde(rename = "Agent JSON")]
    AgentJson,
    #[serde(rename = "Claude project")]
    ClaudeProject,
    #[serde(rename = "Crew role")]
    CrewRole,
    Copilot,
    #[serde(rename = "Assistant folder")]
    Assistant,
}

fn star() -> Line {
    Line::new("star")
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Role {
    name: Text<1, 64>,
    #[serde(default)]
    title: Text<0, 90>,
    #[serde(default = "star")]
    face: Line,
    purpose: Text<1, 1800>,
    instructions: Text<1, 50000>,
    #[serde(default)]
    rules: Text<0, 10000>,
    origin: Origin,
    #[serde(default)]
    notes: List<Note, 0, 40>,
    #[serde(default)]
    schedules: List<Plan, 0, 10>,
    /// Apps it used where it came from. Each is asked for, never granted by the import.
    #[serde(default)]
    apps: List<Line, 0, 12>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Import {
    roles: List<Role, 1, 12>,
    #[serde(default)]
    room_name: Text<0, 100>,
    #[serde(default)]
    lead: i64,
    #[serde(default)]
    goal: Text<0, 1800>,
    /// What did not come along, as the review showed it.
    #[serde(default)]
    omitted: List<Line, 0, 60>,
}

/// Characters that are not drawn but that a model reads: tag characters, direction marks and zero
/// width characters. The first choice is a flag emoji, which is written with tag characters.
static UNSEEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"\x{1F3F4}[\x{E0030}-\x{E0039}\x{E0061}-\x{E007A}]{2,7}\x{E007F}|",
        r"[\x{E0000}-\x{E007F}\x{061C}\x{180E}\x{200B}-\x{200F}\x{202A}-\x{202E}\x{2060}-\x{2064}\x{2066}-\x{206F}\x{FEFF}]",
    ))
    .expect("unseen")
});
static PICTURE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Extended_Pictographic}").expect("picture"));

/// The text without them. A joiner stays where it is written with: between joined emoji, and after
/// a letter of the scripts that use it.
fn unhide(text: &str) -> String {
    let joins = |c: char| matches!(c, '\u{600}'..='\u{DFF}' | '\u{1000}'..='\u{109F}' | '\u{1780}'..='\u{17FF}');
    let picture = |c: char| PICTURE.is_match(c.encode_utf8(&mut [0; 4]));
    let kept = |found: &regex::Captures| {
        let (all, at) = (&found[0], found.get(0).map_or(0..0, |m| m.range()));
        let before = text[..at.start].chars().next_back();
        let after = text[at.end..].chars().next();
        let joiner = matches!(all, "\u{200C}" | "\u{200D}");
        let flag = all.starts_with('\u{1F3F4}');
        let script = joiner && before.is_some_and(joins);
        let emoji = all == "\u{200D}"
            && before.is_some_and(|c| picture(c) || matches!(c, '\u{FE0F}' | '\u{1F3FB}'..='\u{1F3FF}'))
            && after.is_some_and(picture);
        if flag || script || emoji { all.to_string() } else { String::new() }
    };
    UNSEEN.replace_all(text, kept).into_owned()
}

/// [`unhide`] for every text of a request.
pub(crate) fn unhide_all(value: &mut Value) {
    match value {
        Value::Object(map) => map.values_mut().for_each(unhide_all),
        Value::Array(list) => list.iter_mut().for_each(unhide_all),
        Value::String(text) => *text = unhide(text),
        _ => {}
    }
}

fn check_content(value: &Value) -> Result<()> {
    match value {
        Value::Object(map) => map.values().try_for_each(check_content),
        Value::Array(list) => list.iter().try_for_each(check_content),
        Value::String(text) => {
            let binary = text.chars().any(|c| matches!(c, '\0'..='\x08' | '\x0b' | '\x0c' | '\x0e'..='\x1f'));
            let fine = !SENSITIVE.is_match(text) && !binary;
            valid(fine, "Remove sensitive or binary content and review the import again.")
        }
        _ => Ok(()),
    }
}

fn import(ctx: &Ctx, p: Import) -> Result<Entry> {
    let roles = &p.roles.0;
    valid(roles.len() == 1 || !p.room_name.is_empty(), "Name the team’s private room.")?;
    let lead = usize::try_from(p.lead).ok().filter(|lead| *lead < roles.len());
    valid(lead.is_some(), "Choose a member of the new team to lead the room.")?;
    let names: HashSet<String> = roles.iter().map(|r| r.name.to_lowercase()).collect();
    valid(names.len() == roles.len(), "Choose a different name for each agent on the team.")?;
    let whole = serde_json::to_value(&p)?;
    valid(whole.to_string().len() <= 1_500_000, "Import a smaller set of records.")?;
    check_content(&whole)?;
    let mut records = Vec::new();
    let mut roster = Map::new();
    let mut ids = Vec::new();
    for role in roles {
        valid(role.apps.0.iter().all(|app| catalog::is_app(app)), "Choose listed apps only.")?;
        let mut agent = agents::create(
            ctx,
            json!({"name": role.name, "title": role.title, "face": role.face, "purpose": role.purpose,
                "instructions": role.instructions, "rules": role.rules, "permission": "Ask me first", "tools": []}),
        )?;
        if !role.apps.0.is_empty() {
            agent.set("needs", serde_json::to_value(&role.apps)?);
            ctx.save(&mut agent)?;
        }
        roster.insert(role.name.to_string(), agent.id.clone().into());
        ids.push(agent.id.clone());
        let (mut pages, mut skills, mut plans) = (Vec::new(), Vec::new(), Vec::new());
        for note in &role.notes.0 {
            match note.kind {
                Kind::Page => {
                    let page = library::Page {
                        scope: "private".into(),
                        agent: agent.id.clone(),
                        name: note.name.to_string(),
                        text: note.text.to_string(),
                        kind: "Pages".into(),
                        ..library::Page::default()
                    };
                    pages.push(library::author(ctx, page, None)?.id);
                }
                Kind::Skill => {
                    let data = json!({"name": note.name, "instructions": note.text, "when": note.when,
                        "tools": note.tools});
                    skills.push(ctx.create("skill", data, "private")?.id);
                }
            }
        }
        for plan in &role.schedules.0 {
            let mut data = serde_json::to_value(plan)?;
            if let Some(fields) = data.as_object_mut() {
                fields.shift_remove("reviewed");
                fields.insert("agent".into(), agent.id.as_str().into());
                fields.insert("enabled".into(), false.into());
                // From a file, so the person did not type this task.
                fields.insert("written".into(), true.into());
            }
            plans.push(schedules::create(ctx, data)?.id);
        }
        records.push(json!({"agent": agent.id, "origin": role.origin, "pages": pages, "skills": skills,
            "schedules": plans, "apps": role.apps}));
    }
    let mut room = String::new();
    if !p.room_name.is_empty() {
        let lead = ids.get(lead.unwrap_or(0)).cloned().unwrap_or_default();
        let data = rooms::Room {
            name: Text::new(&p.room_name),
            agents: List(ids.iter().map(|id| Line::new(id)).collect()),
            lead: Line::new(&lead),
            goal: Text::new(&p.goal),
            ..rooms::Room::default()
        };
        let mut saved = rooms::save(ctx, data, "")?;
        saved.set("template", "").set("roster", roster);
        ctx.save(&mut saved)?;
        room = saved.id;
    }
    let team = !room.is_empty();
    let target = if team { room } else { ids.first().cloned().unwrap_or_default() };
    let data = json!({"roles": records, "target": target, "team": team, "omitted": p.omitted});
    ctx.create("agentImport", data, "private")
}

/// A line for an agent's instructions naming the apps its job needs that it cannot use now, so that
/// it says what is missing and does not guess. Empty when nothing is missing.
pub(crate) fn missing_apps(ctx: &Ctx, agent: &Entry) -> String {
    let mut needed = agent.strings("needs");
    if let Some(listed) = catalog::specialist_named(agent.text("template")) {
        needed.extend(listed.apps.iter().cloned());
    }
    let used = ctx.config.apps.get().map(|hub| hub.used_by(&ctx.actor, agent)).unwrap_or_default();
    needed.retain(|app| !used.contains(app));
    needed.sort();
    needed.dedup();
    if needed.is_empty() {
        return String::new();
    }
    format!(
        "Apps your job needs that are not connected for you: {}. When a request needs one of them, say which \
         is missing and that it can be connected under Settings, Connections. Never guess what it holds.",
        needed.join(", ")
    )
}

pub static MODULE: Module = Module {
    name: "agent_imports",
    actions: &[Action {
        name: "agent.import",
        run: |c, mut v| {
            // The review already took these out. Taken out again, whatever sent the request.
            unhide_all(&mut v);
            Ok(import(c, parse(v)?)?.view())
        },
    }],
    ..Module::NONE
};
