//! After a meeting: the follow-up as a mail card that only a press sends, chosen parts for the
//! company Brain that wait for review and can be taken back, and who of the meeting has a page.

use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::{FormatError, MeetingRecord};
use workspace_core::brief::{same_person, written_name};
use workspace_core::meetings::words::{self, Part, USUAL};

use crate::actions::{self, Act};
use crate::brain::{self, SourceType};
use crate::entry::clip;
use crate::extract::TEXT_LIMIT;
use crate::fields::{Id, Line, List, parse};
use crate::records;
use crate::{Action, Ctx, Entry, Error, Module, Result, agents, mail, require, valid};

pub static MODULE: Module = Module {
    name: "after_call",
    actions: &[
        Action { name: "meeting.followup", run: follow_up },
        Action { name: "meeting.preview", run: preview },
        Action { name: "meeting.share", run: share },
        Action { name: "meeting.shared", run: shared },
        Action { name: "meeting.unshare", run: unshare },
        Action { name: "meeting.people", run: people },
        Action { name: "meeting.link", run: link },
    ],
    ..Module::NONE
};

/// One of the person's own meetings. A locked one is not among them.
fn meeting(ctx: &Ctx, id: &str) -> Result<MeetingRecord> {
    let vault = ctx.config.notes_of(&ctx.actor);
    let found = vault.and_then(|vault| vault.for_assistants().meeting(id).ok());
    found.ok_or_else(|| Error::new(404, "This meeting is not available."))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FollowUp {
    id: Line,
    to: List<Line, 1, 25>,
}

/// An ordinary mail card in the lead's chat, with the summary and what was agreed. The transcript
/// is not in it.
fn follow_up(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: FollowUp = parse(data)?;
    let meeting = meeting(ctx, &p.id.into_string())?;
    let body = words::text_of(&meeting, &USUAL, false);
    valid(!body.is_empty(), "This meeting has nothing to follow up yet.")?;
    let lead = agents::lead(ctx)?;
    let thread = agents::main(ctx, &lead)?;
    let letter = mail::Message {
        to: p.to.0.into_iter().map(Line::into_string).collect(),
        subject: clip(&format!("Follow-up: {}", meeting.title), 180),
        text: format!("Notes of {}, {}\n\n{body}", meeting.title, meeting.date),
        ..mail::Message::default()
    };
    let job = mail::begin(ctx, &thread.id, &letter, "")?;
    Ok(json!({"job": job.view(), "agent": lead.id, "thread": thread.id}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chosen {
    id: Line,
    parts: List<Part, 1, 6>,
    /// The words the person was shown: the title, an empty line, the parts.
    #[serde(default)]
    seen: String,
}

fn chosen(ctx: &Ctx, id: &str, parts: &[Part]) -> Result<(MeetingRecord, String)> {
    let meeting = meeting(ctx, id)?;
    let text = words::text_of(&meeting, parts, true);
    valid(!text.is_empty(), "The parts you chose are empty.")?;
    valid(text.chars().count() <= TEXT_LIMIT, "This is too long for the Brain. Leave out the transcript.")?;
    Ok((meeting, text))
}

/// Exactly what would be shared.
fn preview(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Chosen = parse(data)?;
    let (meeting, text) = chosen(ctx, &p.id.into_string(), &p.parts.0)?;
    Ok(json!({"title": title_of(&meeting), "text": text}))
}

fn title_of(meeting: &MeetingRecord) -> String {
    clip(&format!("{}, {}", meeting.title, meeting.date), 180)
}

fn record(ctx: &Ctx, decision: &str, outcome: &str) -> Result<()> {
    actions::add(ctx, &Act { kind: "company push", destination: "company Brain", decision, outcome, ..Act::default() })
}

/// The chosen parts go to the shared Brain and wait for review there, also from an administrator.
fn share(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Chosen = parse(data)?;
    let id = p.id.into_string();
    let (meeting, text) = chosen(ctx, &id, &p.parts.0)?;
    valid(format!("{}\n\n{text}", title_of(&meeting)) == p.seen, "The meeting changed since you looked. Look again, then share.")?;
    record(ctx, "shared parts of a meeting", "waiting for review")?;
    let input = brain::Add {
        scope: "workspace".into(),
        area: "Learnings".into(),
        title: title_of(&meeting),
        text,
        kind: SourceType::Imported,
        ..Default::default()
    };
    let item = brain::add(ctx, input, None)?;
    let mut source = ctx.get(item.text("source"), "source")?;
    source.set("meeting", id.as_str());
    ctx.save(&mut source)?;
    Ok(json!({"source": source.id}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct One {
    id: Line,
}

fn mine(ctx: &Ctx, kind: &str, meeting: &str) -> Result<Vec<Entry>> {
    let found = ctx.all(kind)?.into_iter().filter(|item| item.owner == ctx.actor && item.text("meeting") == meeting);
    Ok(found.collect())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Of {
    /// Empty asks for what was shared of meetings that are gone since.
    #[serde(default)]
    id: Line,
}

/// What the person shared and can still take back.
fn shared(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Of = parse(data)?;
    let id = p.id.into_string();
    let sources = if id.is_empty() { left(ctx)? } else { mine(ctx, "source", &id)? };
    let items = ctx.all("knowledge")?;
    let listed = sources.iter().filter_map(|source| {
        let item = items.iter().find(|item| item.text("source") == source.id)?;
        Some(json!({"source": source.id, "title": item.text("title"), "state": item.text("state"), "at": source.created}))
    });
    Ok(json!({"shared": listed.collect::<Vec<_>>()}))
}

/// Shared parts whose meeting is deleted, so that no page of a meeting lists them any more.
fn left(ctx: &Ctx) -> Result<Vec<Entry>> {
    let Some(vault) = ctx.config.notes_of(&ctx.actor) else { return Ok(Vec::new()) };
    let gone = |source: &Entry| matches!(vault.meeting(source.text("meeting")), Err(FormatError::NotFound(_)));
    let found = ctx.all("source")?.into_iter().filter(|source| source.owner == ctx.actor && source.has("meeting") && gone(source));
    Ok(found.collect())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Back {
    source: Id,
}

/// The person takes back what they shared, approved or not. No copy is kept for restoring.
fn unshare(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Back = parse(data)?;
    let source = ctx.get(&p.source, "source")?;
    require(source.owner == ctx.actor && source.has("meeting"), 403, "Only who shared this can take it back.")?;
    record(ctx, "took back parts of a meeting", "removed")?;
    for item in ctx.all("knowledge")? {
        if item.text("source") == source.id {
            ctx.delete(&item)?;
        }
    }
    ctx.delete(&source)?;
    Ok(Value::Null)
}

/// For each person of the meeting: the page they were linked to, or the pages that may be theirs.
fn people(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: One = parse(data)?;
    let meeting = meeting(ctx, &p.id.into_string())?;
    records::fresh(ctx)?;
    let claims = records::visible(ctx)?;
    let pages = records::grouped(&claims);
    let links = mine(ctx, "meetingPerson", &meeting.id)?;
    let listed = meeting.attendees.iter().map(|written| {
        let name = written_name(written);
        let linked = links.iter().find(|link| link.text("name") == name);
        let linked = linked.and_then(|link| pages.iter().find(|page| page.key == link.text("page")));
        let offered: Vec<Value> = pages
            .iter()
            .filter(|page| page.kind == "person" && same_person(&name, &page.name))
            .map(|page| json!({"id": page.id, "name": page.name}))
            .collect();
        json!({"name": name, "page": linked.map(|page| json!({"id": page.id, "name": page.name})), "offered": offered})
    });
    Ok(json!({"people": listed.collect::<Vec<_>>()}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    id: Line,
    name: Line,
    /// The page the person confirmed. Empty takes the link away.
    #[serde(default)]
    page: Line,
}

fn link(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Link = parse(data)?;
    let meeting = meeting(ctx, &p.id.into_string())?;
    let (name, page) = (p.name.into_string(), p.page.into_string());
    valid(meeting.attendees.iter().any(|a| written_name(a) == name), "This person is not on the meeting.")?;
    for old in mine(ctx, "meetingPerson", &meeting.id)?.into_iter().filter(|link| link.text("name") == name) {
        ctx.delete(&old)?;
    }
    if page.is_empty() {
        return Ok(Value::Null);
    }
    let claims = records::visible(ctx)?;
    let found = records::grouped(&claims).into_iter().find(|p| p.id == page && p.kind == "person");
    let found = found.ok_or_else(|| Error::new(404, "Nothing is known under this name any more."))?;
    // The key outlives the record's id, which is made anew when its sources are read again.
    ctx.create("meetingPerson", json!({"meeting": meeting.id, "name": name, "page": found.key}), "private")?;
    Ok(Value::Null)
}
