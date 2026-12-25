//! Interactive agent web-reading runs (`/browse`) with Take over, Continue here, Skip,
//! and Hand back controls. Every network call is strictly bounded in time and checked against
//! workspace/room membership both before and after loading.

use std::collections::HashSet;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::entry::clip;
use crate::fields::{Id, Text, Version, parse};
use crate::jobs::{finish, step, validate_job, waiting};
use crate::module::{Action, Command, Hook, Module, Next, Phase};
use crate::site_policy::{fetch_public_page, normalize_url, public_link};
use crate::store::{Ctx, Store};
use crate::{Entry, Error, Result, require, stale, valid, web};

const MAX_URLS: usize = 6;

pub static MODULE: Module = Module {
    name: "browsing",
    actions: &[Action { name: "browser.control", run: |ctx, data| control(ctx, parse(data)?) }],
    phases: &[Phase { name: "browse", run: browse_run, done: browse_done }],
    commands: &[Command { name: "browse", run: start_browse }],
    hooks: &[Hook {
        on: |job| job.has("browser"),
        check: Some(check_browser),
        stopped: " Any page already read stays in the receipt.",
        ..Hook::NONE
    }],
    ..Module::NONE
};

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum BrowserCmd {
    Take,
    Resume,
    Skip,
    Replace,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BrowserControl {
    id: Id,
    version: Version,
    generation: i64,
    command: BrowserCmd,
    #[serde(default)]
    url: Text<0, 2048>,
}

fn check_browser(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    let agent = ctx.get(job.text("agent"), "agent")?;
    require(agent.contains("tools", "Browser"), 403, "Browser is off for this agent.")?;
    let origin = job.get("browser")["origin"].as_str().unwrap_or("");
    if !origin.is_empty() {
        web::checked_origin(ctx.config, origin)?;
    }
    Ok(())
}

fn start_browse(ctx: &Ctx, job: &mut Entry, agent: &Entry, rest: &str) -> Result<Next> {
    require(agent.contains("tools", "Browser"), 403, "Browser is off for this agent.")?;
    let (raw_urls, phrase) = match rest.split_once('|') {
        Some((urls, phrase)) => (urls.trim(), phrase.trim()),
        None => (rest.trim(), ""),
    };
    let parts: Vec<&str> = raw_urls.split_whitespace().collect();
    valid(!parts.is_empty() && parts.len() <= MAX_URLS, "Choose one to six different public URLs.")?;

    let mut origin = String::new();
    let mut urls = Vec::with_capacity(parts.len());
    let mut seen = HashSet::new();
    for raw in parts {
        let orig = web::checked_origin(ctx.config, raw)?;
        valid(public_link(raw), "Choose public HTML pages without account actions.")?;
        if origin.is_empty() {
            origin = orig.clone();
        } else {
            valid(origin == orig, "List pages on one enabled website at a time.")?;
        }
        let normalized = normalize_url(raw, &orig);
        valid(seen.insert(normalized.clone()), "Choose one to six different public URLs.")?;
        urls.push(normalized);
    }

    let thread = ctx.get(job.text("thread"), "thread")?;
    let target = thread.text("target").to_string();
    job.set(
        "browser",
        json!({
            "target": target,
            "origin": origin,
            "urls": urls,
            "phrase": clip(phrase, 160),
            "pages": [],
            "generation": 1,
            "blocked": "",
        }),
    );
    job.set("phase", "browse");
    step(job, "Starting browser read", "Browser");
    ctx.save(job)?;
    Ok(Next::Rest)
}

fn browse_run(store: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let _scope = validate_job(ctx, job)?;
    check_browser(ctx, job)?;

    let browser = job.get("browser").clone();
    let urls: Vec<String> = browser["urls"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let done_count = browser["pages"].as_array().map_or(0, Vec::len);
    if done_count >= urls.len() {
        complete_browse(ctx, job)?;
        return Ok(Next::Rest);
    }

    let next_url = urls[done_count].clone();
    let config = store.config.clone();
    step(job, &format!("Reading {next_url}"), "Browser");
    ctx.save(job)?;

    Ok(Next::Spawn(Box::pin(async move {
        let page = fetch_public_page(&config, &next_url).await?;
        Ok(json!({
            "url": page.url,
            "title": page.title,
            "text": page.text,
            "truncated": page.truncated,
            "duration": page.duration,
        }))
    })))
}

fn browse_done(ctx: &Ctx, job: &mut Entry, result: Result<Value>) -> Result<Next> {
    let _scope = validate_job(ctx, job)?;
    check_browser(ctx, job)?;

    let mut browser = job.get("browser").clone();
    let urls: Vec<String> = browser["urls"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let index = browser["pages"].as_array().map_or(0, Vec::len);
    let current_url = urls.get(index).cloned().unwrap_or_default();
    let phrase = browser["phrase"].as_str().unwrap_or("").to_string();

    match result {
        Ok(val) => {
            let text = val["text"].as_str().unwrap_or("");
            let excerpt = excerpt_for(text, &phrase);
            let page = json!({
                "url": val["url"].as_str().unwrap_or(&current_url),
                "title": val["title"].as_str().unwrap_or("Public page"),
                "duration": val["duration"].as_i64().unwrap_or(1),
                "truncated": val["truncated"].as_bool().unwrap_or(false),
                "excerpt": excerpt,
                "skipped": "",
            });
            if let Some(pages) = browser.get_mut("pages").and_then(Value::as_array_mut) {
                pages.push(page);
            }
            browser["blocked"] = json!("");
            job.set("browser", browser);
            crate::command_safety::mark_tainted(job, "web");
            if index + 1 >= urls.len() {
                complete_browse(ctx, job)?;
            } else {
                job.set("phase", "browse");
                ctx.save(job)?;
            }
        }
        Err(error) => {
            if error.status == 403 || error.status == 422 {
                // Pause for browser handoff so the person can inspect, replace URL, or skip.
                browser["blocked"] = json!(error.message);
                job.set("browser", browser);
                waiting(ctx, job, "browser", "This page needs your attention in Browser.")?;
            } else {
                let page = json!({
                    "url": current_url,
                    "title": "",
                    "duration": 0,
                    "truncated": false,
                    "excerpt": "",
                    "skipped": error.message,
                });
                if let Some(pages) = browser.get_mut("pages").and_then(Value::as_array_mut) {
                    pages.push(page);
                }
                job.set("browser", browser);
                if index + 1 >= urls.len() {
                    complete_browse(ctx, job)?;
                } else {
                    job.set("phase", "browse");
                    ctx.save(job)?;
                }
            }
        }
    }
    Ok(Next::Rest)
}

fn complete_browse(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    let browser = job.get("browser").clone();
    let pages = browser["pages"].as_array().cloned().unwrap_or_default();
    let phrase = browser["phrase"].as_str().unwrap_or("");
    let mut lines = Vec::new();
    let mut read_count = 0usize;
    for page in &pages {
        let skipped = page["skipped"].as_str().unwrap_or("");
        let url = page["url"].as_str().unwrap_or("");
        if !skipped.is_empty() {
            lines.push(format!("- {url}: skipped ({skipped})"));
        } else {
            read_count += 1;
            let title = page["title"].as_str().unwrap_or("Public page");
            let excerpt = page["excerpt"].as_str().unwrap_or("");
            lines.push(format!("### {title}\n{url}\n{excerpt}"));
        }
    }
    let header = if phrase.is_empty() {
        format!("Read {read_count} of {} public page{}.", pages.len(), if pages.len() == 1 { "" } else { "s" })
    } else {
        format!(
            "Read {read_count} of {} public page{} for \"{phrase}\".",
            pages.len(),
            if pages.len() == 1 { "" } else { "s" }
        )
    };
    let summary = if lines.is_empty() { header } else { format!("{header}\n\n{}", lines.join("\n\n")) };
    finish(ctx, job, "completed", &summary)
}

fn excerpt_for(text: &str, phrase: &str) -> String {
    if !phrase.is_empty() {
        let needle = phrase.to_lowercase();
        let mut lower = String::with_capacity(text.len());
        let mut lower_to_orig: Vec<(usize, usize)> = Vec::new();
        for (orig_idx, ch) in text.char_indices() {
            let lstart = lower.len();
            for lc in ch.to_lowercase() {
                lower.push(lc);
            }
            lower_to_orig.push((lstart, orig_idx));
        }
        if let Some(pos) = lower.find(&needle) {
            let orig_pos = lower_to_orig
                .iter()
                .rev()
                .find(|(l, _)| *l <= pos)
                .map_or(0, |(_, o)| *o);
            let start = text[..orig_pos].char_indices().rev().nth(80).map_or(0, |(i, _)| i);
            let slice = &text[start..];
            return clip(slice, 320);
        }
        return format!("Phrase \"{phrase}\" not found. {}", clip(text, 220));
    }
    clip(text, 320)
}

fn control(ctx: &Ctx, p: BrowserControl) -> Result<Value> {
    let mut job = ctx.own(&p.id, "job")?;
    if job.version != p.version.0 {
        return stale();
    }
    valid(job.has("browser"), "This run is not using Browser.")?;
    let mut browser = job.get("browser").clone();
    let generation = browser["generation"].as_i64().unwrap_or(0);
    if generation != p.generation {
        return stale();
    }

    match p.command {
        BrowserCmd::Take => {
            valid(job.text("status") == "running", "Only an active browser read can be taken over.")?;
            browser["generation"] = json!(generation + 1);
            browser["blocked"] = json!("");
            job.remove("claim");
            job.set("browser", browser);
            waiting(ctx, &mut job, "browser", "You have control of the browser.")?;
        }
        BrowserCmd::Resume => {
            valid(job.text("status") == "waiting" && job.text("wait") == "browser", "Browser is not paused.")?;
            valid(browser["blocked"].as_str().unwrap_or("").is_empty(), "Replace or skip the blocked page first.")?;
            browser["generation"] = json!(generation + 1);
            job.set("browser", browser)
                .set("status", "queued")
                .set("wait", "")
                .set("question", "")
                .set("phase", "browse");
            step(&mut job, "Handed browser back to agent", "Browser");
            ctx.save(&mut job)?;
        }
        BrowserCmd::Skip => {
            valid(job.text("status") == "waiting" && job.text("wait") == "browser", "Browser is not paused.")?;
            let urls: Vec<String> = browser["urls"]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let index = browser["pages"].as_array().map_or(0, Vec::len);
            if let Some(skipped_url) = urls.get(index)
                && let Some(pages) = browser.get_mut("pages").and_then(Value::as_array_mut)
            {
                pages.push(json!({
                    "url": skipped_url,
                    "title": "",
                    "duration": 0,
                    "truncated": false,
                    "excerpt": "",
                    "skipped": "Skipped by you.",
                }));
            }
            browser["generation"] = json!(generation + 1);
            browser["blocked"] = json!("");
            job.set("browser", browser)
                .set("status", "queued")
                .set("wait", "")
                .set("question", "")
                .set("phase", "browse");
            step(&mut job, "Skipped page and continued", "Browser");
            ctx.save(&mut job)?;
        }
        BrowserCmd::Replace => {
            valid(job.text("status") == "waiting" && job.text("wait") == "browser", "Browser is not paused.")?;
            let origin = browser["origin"].as_str().unwrap_or("").to_string();
            let cand_origin = web::checked_origin(ctx.config, &p.url)?;
            valid(cand_origin == origin && public_link(&p.url), "Choose a public page on the same website.")?;
            let normalized = normalize_url(&p.url, &cand_origin);
            let index = browser["pages"].as_array().map_or(0, Vec::len);
            let urls = browser.get_mut("urls").and_then(Value::as_array_mut).ok_or_else(|| Error::new(422, "No pages queued."))?;
            valid(!urls.iter().any(|u| u.as_str() == Some(&normalized)), "This page is already in the run.")?;
            valid(index < urls.len(), "No remaining page to replace.")?;
            urls[index] = json!(normalized);
            browser["generation"] = json!(generation + 1);
            browser["blocked"] = json!("");
            job.set("browser", browser)
                .set("status", "queued")
                .set("wait", "")
                .set("question", "")
                .set("phase", "browse");
            step(&mut job, "Replaced page and handed browser back", "Browser");
            ctx.save(&mut job)?;
        }
    }
    Ok(job.view())
}
