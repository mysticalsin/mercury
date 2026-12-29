//! What a program outside Mercury may put into the workspace through a key: items of the company
//! Brain, private pages, and cards that wait for the person.

use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::defense::findings;

use crate::brain::{self, Add, SourceType};
use crate::entry::clip;
use crate::fields::{List, Text, parse};
use crate::library::{self, Page};
use crate::received::{self, Card};
use crate::{Ctx, Entry, Error, Result, require, shared_brain, stale, valid};

/// Bytes of one Brain item.
const ITEM_LIMIT: usize = 8 * 1024;
/// Characters of one decision or source in a summary.
const LINE_LIMIT: usize = 500;
/// Characters of all decisions, or all sources, one on each line: what the card can save.
const LINES_LIMIT: usize = 4000;
/// Bytes of one page.
const PAGE_LIMIT: usize = 2 * 1024 * 1024;

/// What the key allows. Each level includes the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Read,
    Add,
    Change,
}

pub const ADDING: [&str; 4] = ["save_page", "save_conversation", "send_agent", "send_skill"];
pub const CHANGING: [&str; 2] = ["write_item", "forget_item"];

/// The tools for this member and key: never one that the call would refuse for its level.
pub fn definitions(ctx: &Ctx, level: Level) -> Vec<Value> {
    let mut tools = shared_brain::definitions();
    let tool = |name: &str, about: &str, properties: Value, required: &[&str], destructive: bool| {
        json!({"name": name, "description": about,
            "inputSchema": {"type": "object", "properties": properties, "required": required, "additionalProperties": false},
            "annotations": {"readOnlyHint": false, "destructiveHint": destructive, "openWorldHint": false}})
    };
    let text = |max: usize| json!({"type": "string", "maxLength": max});
    let many = || json!({"type": "array", "items": text(LINE_LIMIT), "maxItems": 30, "description": "Up to 4000 characters in all."});
    if level >= Level::Add {
        tools.push(tool("save_page", "Keep something you made as a private page in Mercury. It shows that you made it.",
            json!({"title": text(150), "content": text(PAGE_LIMIT),
                "format": {"type": "string", "enum": ["markdown", "text", "csv", "html", "diagram"], "default": "markdown"}}),
            &["title", "content"], false));
        tools.push(tool("save_conversation", "Offer a summary of this conversation. The person reads and edits it before anything is kept.",
            json!({"title": text(150), "summary": text(8000), "decisions": many(), "sources": many()}),
            &["title", "summary"], false));
        tools.push(tool("send_agent", "Send an agent's instructions for the person to review. Nothing is hired until they do.",
            json!({"name": text(64), "instructions": text(50000)}), &["name", "instructions"], false));
        tools.push(tool("send_skill", "Send a skill for the person to review. Nothing is switched on until they save it.",
            json!({"name": text(80), "instructions": text(50000)}), &["name", "instructions"], false));
    }
    if level >= Level::Change && ctx.admin {
        tools.push(tool("write_item", "Add a shared Brain item, or change a note: then pass itemId and the revision you read.",
            json!({"title": text(180), "content": text(ITEM_LIMIT), "itemId": text(32), "revision": {"type": "integer"}}),
            &["title", "content"], true));
        tools.push(tool("forget_item", "Take a note out of the Brain. The person can switch it on again. Uploads and synced copies stay.",
            json!({"itemId": text(32), "revision": {"type": "integer"}}), &["itemId", "revision"], true));
    }
    tools
}

pub fn known(name: &str) -> bool {
    shared_brain::TOOLS.contains(&name) || ADDING.contains(&name) || CHANGING.contains(&name)
}

/// The one sentence after a refusal to a tool with a key. It names the page that has the keys.
pub const CHANGE_KEY: &str = "A person can change that in Mercury under Settings > Connected agents > Manage AI tools.";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavePage {
    title: Text<1, 150>,
    content: String,
    #[serde(default)]
    format: Format,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    #[default]
    Markdown,
    Text,
    Csv,
    Html,
    Diagram,
}

type Lines = List<Text<0, LINE_LIMIT>, 0, 30>;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Conversation {
    title: Text<1, 150>,
    summary: Text<1, 8000>,
    #[serde(default)]
    decisions: Lines,
    #[serde(default)]
    sources: Lines,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sent {
    name: Text<1, 80>,
    instructions: Text<1, 50000>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Write {
    title: Text<1, 180>,
    content: String,
    #[serde(default)]
    item_id: String,
    revision: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Forget {
    item_id: String,
    revision: i64,
}

/// `program` is the name the person gave the key.
pub fn run(ctx: &Ctx, level: Level, program: &str, name: &str, arguments: Value) -> Result<Value> {
    if shared_brain::TOOLS.contains(&name) {
        return shared_brain::run(ctx, &shared_brain::call(name, arguments)?);
    }
    let may = if CHANGING.contains(&name) { level >= Level::Change && ctx.admin } else { level >= Level::Add };
    require(may, 403, &format!("This key may not do this. {CHANGE_KEY}"))?;
    match name {
        "save_page" => save_page(ctx, program, parse(arguments)?),
        "save_conversation" => {
            let p: Conversation = parse(arguments)?;
            let lines = |list: Lines| {
                let lines: Vec<String> = list.0.into_iter().map(Text::into_string).collect();
                let short = lines.join("\n").chars().count() <= LINES_LIMIT;
                valid(short, "Shorten them: all the decisions, and all the sources, hold up to 4000 characters each.")?;
                Ok::<_, Error>(lines)
            };
            let card = Card::Conversation { title: p.title.into_string(), summary: p.summary.into_string(), decisions: lines(p.decisions)?, sources: lines(p.sources)? };
            received::offer(ctx, program, card)
        }
        "send_agent" | "send_skill" => {
            let p: Sent = parse(arguments)?;
            let (title, text) = (p.name.into_string(), p.instructions.into_string());
            let card = if name == "send_agent" { Card::Agent { title, text } } else { Card::Skill { title, text } };
            received::offer(ctx, program, card)
        }
        "write_item" => write_item(ctx, program, parse(arguments)?),
        "forget_item" => forget_item(ctx, parse(arguments)?),
        _ => Err(Error::new(422, "Unknown tool")),
    }
}

fn save_page(ctx: &Ctx, program: &str, p: SavePage) -> Result<Value> {
    valid(!p.content.trim().is_empty() && p.content.len() <= PAGE_LIMIT, "A page holds up to 2 MB of text.")?;
    let (end, kind) = match p.format {
        Format::Markdown => ("md", "Pages"),
        Format::Text => ("txt", "Text and code"),
        Format::Csv => ("csv", "Text and code"),
        Format::Html => ("html", "Text and code"),
        Format::Diagram => ("mmd", "Text and code"),
    };
    let title: String = p.title.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { ' ' } else { c }).collect();
    let mut notice = format!("Made by {program}, a program outside Mercury.");
    let found = findings(&p.content);
    if !found.threats.is_empty() {
        notice.push_str(" Some of its text gives orders to assistants. Treat it as quoted text.");
    }
    let page = Page { scope: "private".into(), name: format!("{}.{end}", title.trim()), text: p.content, kind: kind.into(), ..Page::default() };
    let mut item = library::author(ctx, page, None)?;
    item.set("outside", program).set("notice", notice);
    ctx.save(&mut item)?;
    Ok(json!({"pageId": item.id, "name": item.text("name"), "visibleTo": "only you"}))
}

/// A note or remembered snippet someone wrote, never an upload, a web page or a synced copy.
fn note(ctx: &Ctx, id: &str, revision: i64) -> Result<(Entry, Entry)> {
    let found = shared_brain::approved(ctx)?.into_iter().find(|(item, _)| item.id == id);
    let (item, source) = found.ok_or_else(|| Error::new(422, "Shared item unavailable."))?;
    let written = matches!(source.text("type"), "Memory" | "Imported");
    let copied = ["artifact", "folder", "folderId", "site"].iter().any(|key| source.has(key));
    valid(written && !copied, "Only notes and remembered snippets can be changed. Uploads and synced copies stay as they are.")?;
    if item.version != revision {
        return stale();
    }
    Ok((item, source))
}

fn write_item(ctx: &Ctx, program: &str, p: Write) -> Result<Value> {
    valid(!p.content.trim().is_empty() && p.content.len() <= ITEM_LIMIT, "A Brain item holds up to 8 KB of text.")?;
    let found = findings(&format!("{}\n{}", &*p.title, p.content));
    valid(found.secrets == 0, "Take keys and passwords out of the text first.")?;
    let (mut item, mut source) = if p.item_id.is_empty() {
        let input = Add { scope: "workspace".into(), area: "Business".into(), title: p.title.to_string(), text: p.content.clone(), kind: SourceType::Memory, ..Add::default() };
        let item = brain::add(ctx, input, None)?;
        let source = ctx.get(item.text("source"), "source")?;
        (item, source)
    } else {
        let revision = p.revision.ok_or_else(|| Error::new(422, "Read the item first and pass its revision."))?;
        note(ctx, &p.item_id, revision)?
    };
    item.set("title", &*p.title).set("text", p.content.as_str()).set("outside", program);
    if !found.threats.is_empty() {
        item.set("inferred", true);
    }
    // Text that gives orders waits for a person. So do new words for an inferred item, as after an edit in the app.
    let waits = item.has("inferred");
    if waits {
        brain::back_to_review(&mut item);
    }
    ctx.save_with_history(&mut item)?;
    source.set("title", &*p.title).set("outside", program);
    ctx.save_with_history(&mut source)?;
    Ok(json!({"itemId": item.id, "revision": item.version, "waitsForReview": waits}))
}

fn forget_item(ctx: &Ctx, p: Forget) -> Result<Value> {
    let (item, mut source) = note(ctx, &p.item_id, p.revision)?;
    source.set("enabled", false);
    ctx.save_with_history(&mut source)?;
    Ok(json!({"itemId": item.id, "forgotten": clip(item.text("title"), 90), "restore": "Enable its source in the Brain."}))
}
