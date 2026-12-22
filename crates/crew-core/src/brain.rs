// STUB: replaced at merge
use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

use crate::entry::clip;
use crate::{Ctx, Entry, Result, valid};

#[derive(Clone, Debug, Default)]
pub struct Add {
    pub scope: String,
    pub room: String,
    pub agent: String,
    pub area: String,
    pub title: String,
    pub text: String,
}

pub fn add(ctx: &Ctx, input: Add, job: Option<&Entry>) -> Result<Entry> {
    valid(!input.text.trim().is_empty(), "Write something for the Brain.")?;
    let title = if input.title.is_empty() { clip(input.text.lines().next().unwrap_or(""), 90) } else { input.title };
    let source = ctx.create(
        "source",
        json!({"title": title, "type": "Memory", "url": "", "original": input.text, "artifact": "",
            "room": input.room, "agent": input.agent, "folder": "", "job": job.map_or("", |j| &j.id),
            "notice": "", "enabled": true}),
        &input.scope,
    )?;
    let pending = job.is_some() || (input.scope == "workspace" && !ctx.admin);
    ctx.create(
        "knowledge",
        json!({"source": source.id, "area": input.area, "slot": "", "title": title, "text": input.text,
            "description": "", "room": input.room, "agent": input.agent, "inferred": job.is_some(),
            "state": if pending { "pending" } else { "approved" }, "reviewed": 0, "reviewer": ""}),
        &input.scope,
    )
}

pub fn permitted(ctx: &Ctx, item: &Entry, agent: &str, room: Option<&Entry>) -> Result<bool> {
    if item.text("state") != "approved" || (item.has("agent") && item.text("agent") != agent) {
        return Ok(false);
    }
    if item.has("room") && room.is_none_or(|r| r.id != item.text("room")) {
        return Ok(false);
    }
    if item.scope == "private" && room.is_some_and(|r| r.has("shared")) {
        return Ok(false);
    }
    let source = ctx.get(item.text("source"), "source")?;
    Ok(!(room.is_some() && source.has("folder")) && source.has("enabled") && item.has("text"))
}

const STOP: &str = "to do a an for on that of the is are or this please find it in my i and how who we our me about \
    what know can from tell where with at be why when would you which any show research write draft create prepare \
    information list search brief";
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\w+").expect("word"));

pub fn words(text: &str) -> HashSet<String> {
    let lower = text.to_lowercase();
    WORD.find_iter(&lower)
        .map(|m| m.as_str())
        .filter(|w| w.chars().count() > 1 && !STOP.split(' ').any(|s| s == *w))
        .map(String::from)
        .collect()
}

pub fn search(
    ctx: &Ctx,
    query: &str,
    agent: &str,
    room: Option<&Entry>,
    limit: usize,
    folders: bool,
) -> Result<Vec<Value>> {
    let terms = words(query);
    let mut found = Vec::new();
    for item in ctx.all("knowledge")? {
        if !permitted(ctx, &item, agent, room)? || (!folders && ctx.get(item.text("source"), "source")?.has("folder")) {
            continue;
        }
        let heading = ["title", "description", "area", "slot"].map(|k| item.text(k)).join(" ");
        let boost = terms.intersection(&words(&heading)).count() * 2;
        let pieces: Vec<&str> = item.text("text").lines().filter(|l| !l.trim().is_empty()).collect();
        let scores: Vec<usize> = pieces.iter().map(|p| terms.intersection(&words(p)).count()).collect();
        let best = scores.iter().copied().max().unwrap_or(0);
        if terms.is_empty() || best + boost > 0 {
            let start = scores.iter().position(|s| *s == best).unwrap_or(0);
            let excerpt = clip(&pieces[start..pieces.len().min(start + 3)].join("\n"), 1200);
            found.push((
                best + boost,
                item.updated,
                json!({"id": item.id, "version": item.version, "source": item.text("source"),
                    "title": item.text("title"), "excerpt": excerpt}),
            ));
        }
    }
    found.sort_by_key(|(score, updated, _)| std::cmp::Reverse((*score, *updated)));
    Ok(found.into_iter().take(limit).map(|(_, _, hit)| hit).collect())
}
