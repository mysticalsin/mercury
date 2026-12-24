//! What a person sent here from their own Mac: a note, a meeting, a record of their Brain or a
//! file. The server gives it an id of its own and keeps the sender's, so that sending it twice makes
//! one. When it was changed here since the last time, the new version is kept beside it.

use ring::digest::{SHA256, digest};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::brain::{self, Add, SourceType};
use crate::catalog::AREAS;
use crate::extract::{Details, TEXT_LIMIT};
use crate::fields::parse;
use crate::library::{self, Audience, Share};
use crate::{Action, Ctx, Entry, Module, Result, team, valid};

/// The sender's id of an item.
const FROM: &str = "sentFrom";
/// What arrived from them last, to tell whether it was changed here.
const HASH: &str = "sentHash";
/// An earlier version that was kept because it had been changed here.
const KEPT: &str = "sentKept";

pub struct Item {
    pub from: String,
    pub title: String,
    pub text: String,
    pub share: Share,
    /// Where a record goes in the Brain: that of the sender's record, else what was found out.
    pub area: String,
    pub slot: String,
    /// A file that goes as it is, with what was read from it. Without one, this is text.
    pub file: Option<(String, Vec<u8>, Details)>,
}

fn hash(parts: &[&[u8]]) -> String {
    let mut all = Vec::new();
    for part in parts {
        all.extend_from_slice(&(part.len() as u64).to_le_bytes());
        all.extend_from_slice(part);
    }
    digest(&SHA256, &all).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn sender(from: &str) -> Result<()> {
    let plain = (8..=64).contains(&from.len()) && from.bytes().all(|b| b.is_ascii_hexdigit());
    valid(plain, "This did not come from a Mac that Mercury knows how to answer.")
}

/// Everything of the person that came from this id, older versions too.
fn copies(ctx: &Ctx, from: &str) -> Result<Vec<Entry>> {
    let mut found = Vec::new();
    for kind in ["knowledge", "artifact"] {
        found.extend(ctx.all(kind)?.into_iter().filter(|item| item.owner == ctx.actor && item.text(FROM) == from));
    }
    Ok(found)
}

/// What the item holds now.
fn held(ctx: &Ctx, item: &Entry) -> Result<String> {
    Ok(match item.kind.as_str() {
        "artifact" => hash(&[&library::content(ctx, &item.id)?]),
        _ => hash(&[item.text("title").as_bytes(), item.text("text").as_bytes()]),
    })
}

/// Marks the name of an earlier version that is kept, so that it can be told from the new one and
/// from those in `kept` before it.
fn set_apart(item: &mut Entry, changed: bool, kept: &[Entry]) {
    let word = if changed { "edited here" } else { "earlier version" };
    let key = if item.kind == "artifact" { "name" } else { "title" };
    let name = item.text(key).to_string();
    // The ending of a file stays last.
    let ending = name.rfind('.').filter(|at| item.kind == "artifact" && *at > 0 && name.len() - at <= 9);
    let (stem, ending) = name.split_at(ending.unwrap_or(name.len()));
    let marked = |n: usize| {
        let mark = if n == 1 { format!(" ({word})") } else { format!(" ({word} {n})") };
        let stem: String = stem.chars().take(180 - mark.len() - ending.chars().count()).collect();
        format!("{stem}{mark}{ending}")
    };
    let free = (1..=kept.len() + 1).map(marked).find(|name| kept.iter().all(|other| other.text(key) != name));
    if let Some(free) = free {
        item.set(key, free);
    }
}

/// Shows an item to whom the sender says now, so that a choice of "Only you" is never dropped.
/// A member who widens it waits for a yes, as for a new one. Whether anything changed.
fn show_to(ctx: &Ctx, item: &mut Entry, share: Share) -> Result<bool> {
    let private = share == Share::Private;
    if item.scope == share.name() && !(private && item.has(team::FIELD)) {
        return Ok(false);
    }
    item.scope = share.name().into();
    if private {
        item.remove(team::FIELD);
    }
    if item.kind == "artifact" {
        let read = library::is_source(ctx, &item.id)?;
        valid(!read, "The Brain there reads this file. Change who sees it on the server.")?;
        library::detach(ctx, item)?;
        ctx.save(item)?;
        return Ok(true);
    }
    // A record and what it was learned from always have the same audience.
    let mut source = ctx.get(item.text("source"), "source")?;
    source.scope = item.scope.clone();
    if private {
        source.remove(team::FIELD);
        item.set("state", "approved");
    } else if !ctx.admin {
        brain::back_to_review(item);
    }
    ctx.save(&mut source)?;
    ctx.save_with_history(item)?;
    Ok(true)
}

fn answer(item: &Entry, outcome: &str) -> Value {
    json!({"id": item.id, "outcome": outcome, "waits": item.text("state") == "pending"})
}

pub fn put(ctx: &Ctx, sent: Item) -> Result<Value> {
    sender(&sent.from)?;
    let title: String = sent.title.trim().chars().take(180).collect();
    valid(!title.is_empty(), "Give it a title.")?;
    valid(sent.share != Share::Room, "Keep it for yourself or for the workspace.")?;
    let arrived = match &sent.file {
        Some((_, data, _)) => hash(&[data]),
        None => {
            valid(!sent.text.trim().is_empty(), "Nothing is left to send.")?;
            valid(sent.text.chars().count() <= TEXT_LIMIT, "This is too long to send in one piece.")?;
            hash(&[title.as_bytes(), sent.text.as_bytes()])
        }
    };
    let kind = if sent.file.is_some() { "artifact" } else { "knowledge" };
    let mut found = copies(ctx, &sent.from)?;
    found.retain(|item| item.kind == kind);
    let at = found.iter().position(|item| !item.has(KEPT));
    let mut earlier = at.map(|at| found.remove(at));
    // Narrowing reaches the earlier versions that were kept too. Widening never does.
    if sent.share == Share::Private {
        for item in &mut found {
            show_to(ctx, item, sent.share)?;
        }
    }
    let mut shown = false;
    if let Some(item) = &mut earlier {
        // A version that is about to be kept beside a new one is not shown to more people.
        let stays = item.text(HASH) == arrived || (kind == "knowledge" && held(ctx, item)? == item.text(HASH));
        if stays || sent.share == Share::Private {
            shown = show_to(ctx, item, sent.share)?;
        }
    }
    let outcome = match earlier {
        None => "new",
        Some(item) if item.text(HASH) == arrived => return Ok(answer(&item, if shown { "updated" } else { "same" })),
        Some(mut item) if held(ctx, &item)? == item.text(HASH) && kind == "knowledge" => {
            // A record that others read goes back to them for a yes, as any change by a member does.
            let mut source = ctx.get(item.text("source"), "source")?;
            source.set("title", title.as_str()).set("original", sent.text.as_str());
            ctx.save(&mut source)?;
            item.set("title", title.as_str()).set("text", sent.text.as_str()).set(HASH, arrived.as_str());
            if item.scope == "workspace" && !ctx.admin {
                brain::back_to_review(&mut item);
            }
            ctx.save_with_history(&mut item)?;
            return Ok(answer(&item, "updated"));
        }
        Some(mut item) => {
            // Changed here, or a file, which is never written over: both are kept.
            let changed = held(ctx, &item)? != item.text(HASH);
            item.set(KEPT, true);
            set_apart(&mut item, changed, &found);
            ctx.save_with_history(&mut item)?;
            if changed { "both" } else { "updated" }
        }
    };
    let mut item = match sent.file {
        Some((name, data, details)) => {
            let audience = Audience { scope: sent.share.name().into(), ..Audience::default() };
            library::store_upload(ctx, &audience, &name, &data, &details, Value::Null)?
        }
        None => {
            let input = Add {
                scope: sent.share.name().into(),
                area: if AREAS.contains(&sent.area.as_str()) { sent.area } else { "Learnings".into() },
                slot: sent.slot.chars().take(100).collect(),
                title,
                text: sent.text,
                kind: SourceType::Memory,
                ..Add::default()
            };
            brain::add(ctx, input, None)?
        }
    };
    item.set(FROM, sent.from.as_str()).set(HASH, arrived);
    ctx.save(&mut item)?;
    Ok(answer(&item, outcome))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Take {
    from: String,
}

/// The sender's own copies go, with their earlier versions. Nothing is kept of them to bring back.
/// What others made from them stays theirs.
fn take_back(ctx: &Ctx, p: Take) -> Result<Value> {
    sender(&p.from)?;
    let found = copies(ctx, &p.from)?;
    for item in &found {
        if item.kind == "knowledge" {
            let source = ctx.get(item.text("source"), "source")?;
            ctx.delete(item)?;
            if !ctx.all("knowledge")?.iter().any(|other| other.text("source") == source.id) {
                ctx.delete(&source)?;
            }
        } else {
            ctx.delete(item)?;
        }
    }
    Ok(json!({"removed": found.len()}))
}

pub static MODULE: Module = Module {
    name: "sent",
    actions: &[Action { name: "sent.take", run: |c, v| take_back(c, parse(v)?) }],
    ..Module::NONE
};
