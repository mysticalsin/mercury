//! What an agent is told beside its job: the moments it stops for a yes, and the reference pages
//! it reads before it works.

use crate::entry::clip;
use crate::{Ctx, Entry, Result};

/// The most text of all reference pages together that goes to a model.
const PAGES: usize = 40_000;

/// The stop moments that are switched on, as the model is told them.
pub fn stops(agent: &Entry) -> String {
    let on: Vec<String> = agent
        .items("stops")
        .iter()
        .filter(|stop| stop["on"] != false)
        .filter_map(|stop| stop["text"].as_str().map(|text| format!("- {text}")))
        .collect();
    if on.is_empty() {
        return String::new();
    }
    format!("Before any of these, stop, ask the person and wait for a yes:\n{}", on.join("\n"))
}

#[derive(Default)]
pub struct Reading {
    pub text: String,
    pub read: usize,
    /// Removed, or no longer visible to whoever this work is for.
    pub skipped: usize,
    pub cut: bool,
    /// Pages left out because a note behind them is locked or closed.
    pub kept: usize,
    /// The pages that were read.
    pub ids: Vec<String>,
}

/// The agent's reference pages as they are now. A page that is gone or private to someone else is
/// counted, never named.
pub fn references(ctx: &Ctx, agent: &Entry, room: Option<&Entry>) -> Result<Reading> {
    let mut found = Reading::default();
    let mut pages = Vec::new();
    for id in agent.strings("references") {
        let page = ctx.load(&id)?.filter(|p| p.kind == "artifact" && p.text("type") == "Pages");
        let page = match page {
            Some(page) if ctx.visible(&page)? => page,
            _ => {
                found.skipped += 1;
                continue;
            }
        };
        let elsewhere = page.has("room") && room.is_none_or(|r| r.id != page.text("room"));
        if elsewhere || (page.scope == "private" && room.is_some_and(|r| r.has("shared"))) {
            found.skipped += 1;
            continue;
        }
        if crate::readers::kept_back(ctx, &page)? {
            found.kept += 1;
            continue;
        }
        pages.push(page);
    }
    found.read = pages.len();
    found.ids = pages.iter().map(|page| page.id.clone()).collect();
    let each = PAGES / pages.len().max(1);
    for page in pages {
        found.cut |= page.text("text").chars().count() > each;
        let by = crate::others::writer(ctx, &page, &ctx.actor)?.map(|name| format!(" (written by {name})"));
        let (title, body) = (page.text("name"), clip(page.text("text"), each));
        found.text += &format!("\n\n## {title}{}\n{body}", by.unwrap_or_default());
    }
    Ok(found)
}
