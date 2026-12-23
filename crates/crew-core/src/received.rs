//! What a program outside Mercury sent for the person to look at: a summary of a conversation, an
//! agent or a skill. It waits in Needs you, and nothing is kept, hired or switched on by itself.

use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::defense::findings;

use crate::brain::{self, Add, SourceType};
use crate::entry::clip;
use crate::fields::{Id, Text, Version, parse};
use crate::library::Share;
use crate::{Action, Ctx, Entry, Module, Result, valid};

/// How many cards one person can leave waiting.
const WAITING: usize = 20;

pub enum Card {
    Conversation { title: String, summary: String, decisions: Vec<String>, sources: Vec<String> },
    Agent { title: String, text: String },
    Skill { title: String, text: String },
}

pub fn offer(ctx: &Ctx, program: &str, card: Card) -> Result<Value> {
    let waiting = ctx.all("received")?.into_iter().filter(|c| c.owner == ctx.actor).count();
    valid(waiting < WAITING, "Twenty cards already wait in Needs you. Ask the person to answer them first.")?;
    let (kind, title, mut fields) = match card {
        Card::Conversation { title, summary, decisions, sources } => ("conversation", title, json!({"summary": summary, "decisions": decisions, "sources": sources})),
        Card::Agent { title, text } => ("agent", title, json!({"text": text})),
        Card::Skill { title, text } => ("skill", title, json!({"text": text})),
    };
    let warns = !findings(&format!("{title}\n{fields}")).threats.is_empty();
    // The shell lists every entry that waits with these names.
    let common = json!({"type": kind, "title": title, "agentName": clip(program, 60), "prompt": title, "status": "waiting",
        "wait": "to review", "warning": if warns { "Some of this text gives orders to assistants. Read it with care." } else { "" }});
    if let (Some(fields), Value::Object(common)) = (fields.as_object_mut(), common) {
        fields.extend(common);
    }
    let card = ctx.create("received", fields, "private")?;
    Ok(json!({"cardId": card.id, "waitsFor": "the person, in Needs you", "stored": "nothing yet"}))
}

fn needs(ctx: &Ctx, item: &Entry) -> Result<Option<String>> {
    if item.kind != "received" || item.owner != ctx.actor {
        return Ok(None);
    }
    Ok(Some(format!("From {} · {}", item.text("agentName"), item.text("title"))))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    id: Id,
    version: Version,
    title: Text<1, 180>,
    summary: Text<1, 8000>,
    #[serde(default)]
    decisions: Text<0, 4000>,
    #[serde(default)]
    sources: Text<0, 4000>,
    #[serde(default)]
    scope: Share,
}

/// Keeps what the person has read and edited. One decision or source on each line.
fn save(ctx: &Ctx, p: Save) -> Result<Entry> {
    let card = ctx.own_at(&p.id, "received", p.version.0)?;
    valid(card.text("type") == "conversation", "Open this card to review it.")?;
    valid(p.scope != Share::Room, "Keep it for yourself or for the workspace.")?;
    let list = |heading: &str, lines: &str| {
        let lines: Vec<String> = lines.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| format!("- {l}")).collect();
        if lines.is_empty() { String::new() } else { format!("\n\n{heading}\n{}", lines.join("\n")) }
    };
    let text = format!("{}{}{}", p.summary.trim(), list("Decisions", &p.decisions), list("Sources", &p.sources));
    let input = Add { scope: p.scope.name().into(), area: "Business".into(), title: p.title.to_string(), text, kind: SourceType::Memory, ..Add::default() };
    let mut item = brain::add(ctx, input, None)?;
    let program = card.text("agentName").to_string();
    item.set("outside", program.as_str());
    ctx.save(&mut item)?;
    let mut source = ctx.get(item.text("source"), "source")?;
    source.set("outside", program.as_str());
    ctx.save(&mut source)?;
    ctx.delete(&card)?;
    Ok(item)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Dismiss {
    id: Id,
    version: Version,
}

fn dismiss(ctx: &Ctx, p: Dismiss) -> Result<()> {
    let card = ctx.own_at(&p.id, "received", p.version.0)?;
    ctx.delete(&card)
}

pub static MODULE: Module = Module {
    name: "received",
    actions: &[
        Action { name: "received.save", run: |c, v| Ok(save(c, parse(v)?)?.view()) },
        Action { name: "received.dismiss", run: |c, v| dismiss(c, parse(v)?).map(|()| Value::Null) },
    ],
    needs: Some(needs),
    ..Module::NONE
};
