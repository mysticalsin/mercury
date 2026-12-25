//! Multi-page public website crawling and scheduled refresh into the Brain (`To review`).

use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::catalog::AREAS;
use crate::fields::{Id, Line, Text, Version, parse};
use crate::library::{Audience, Share, check_audience};
use crate::site_policy::{self, fetch_public_page, normalize_url, public_link};
use crate::store::{Store, exists};
use crate::{Action, Ctx, Entry, Module, Result, brain, now, require, stale, uid, valid, web};

const MAX_PAGES: usize = 20;
const DAY_MS: i64 = 86_400_000;
const WEEK_MS: i64 = 7 * DAY_MS;
const CADENCES: &[&str] = &["By hand", "Daily", "Weekly"];

pub static MODULE: Module = Module {
    name: "sites",
    actions: &[
        Action { name: "website.add", run: |ctx, data| create(ctx, parse(data)?) },
        Action { name: "website.control", run: |ctx, data| control(ctx, parse(data)?) },
    ],
    ..Module::NONE
};

fn business() -> Line {
    Line::new("Business")
}

fn by_hand() -> Line {
    Line::new("By hand")
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AddSite {
    url: Text<1, 2048>,
    #[serde(default = "business")]
    area: Line,
    #[serde(default)]
    slot: Text<0, 100>,
    #[serde(default)]
    title: Text<0, 180>,
    #[serde(default)]
    description: Text<0, 1200>,
    #[serde(default = "by_hand")]
    cadence: Line,
    #[serde(default)]
    scope: Share,
    #[serde(default)]
    room: Line,
    #[serde(default)]
    agent: Line,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum SiteOp {
    Pause,
    Resume,
    Cancel,
    Refresh,
    Cadence,
    Disconnect,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct SiteControl {
    id: Id,
    version: Version,
    #[serde(default)]
    pass_id: Line,
    operation: SiteOp,
    #[serde(default)]
    cadence: Option<Line>,
}

pub(crate) fn next_due(cadence: &str, stamp: i64) -> i64 {
    match cadence {
        "Daily" => stamp + DAY_MS,
        "Weekly" => stamp + WEEK_MS,
        _ => 0,
    }
}

/// Queues one reading pass of a company website for the workspace (used by first-run setup).
pub fn add_website(ctx: &Ctx, address: &str) -> Result<String> {
    let origin = web::checked_origin(ctx.config, address)?;
    valid(public_link(address), "Choose a public HTML page without account actions.")?;
    require(ctx.admin, 403, "Only owners and admins can add a website for the workspace.")?;
    let url = normalize_url(address, &origin);
    let mine: Vec<_> = ctx.all("website")?.into_iter().filter(|site| site.owner == ctx.actor).collect();
    let same = |site: &Entry| {
        site.text("url") == url && site.scope == "workspace" && !site.has("agent") && !site.has("room")
    };
    valid(!mine.iter().any(same), "You already have this website. Open it in Sources.")?;
    valid(mine.len() < 20, "Disconnect an existing website before adding another.")?;
    let (at, host) = (now(), origin.split("://").nth(1).unwrap_or(""));
    let data = json!({
        "room": "", "agent": "", "url": url, "title": host, "description": "", "area": "Business", "slot": "",
        "cadence": "By hand", "addresses": [url], "checked": 0, "excluded": [], "passes": 0, "status": "queued",
        "todo": [url], "report": [], "error": "", "capped": false, "started": at, "nextRead": at, "due": 0,
        "passId": uid(),
    });
    Ok(ctx.create("website", data, "workspace")?.id)
}

fn create(ctx: &Ctx, p: AddSite) -> Result<Value> {
    let audience = Audience {
        scope: p.scope.name().into(),
        room: p.room.into_string(),
        agent: p.agent.into_string(),
    };
    check_audience(ctx, &audience)?;
    if audience.scope == "workspace" {
        require(ctx.admin, 403, "Only owners and admins can add a website for the workspace.")?;
    }
    valid(AREAS.contains(&&*p.area), "Choose a Brain area.")?;
    valid(CADENCES.contains(&&*p.cadence), "Choose By hand, Daily or Weekly.")?;
    let origin = web::checked_origin(ctx.config, &p.url)?;
    valid(public_link(&p.url), "Choose a public HTML page without account actions.")?;
    let url = normalize_url(&p.url, &origin);
    let mine: Vec<_> = ctx.all("website")?.into_iter().filter(|site| site.owner == ctx.actor).collect();
    let same = |site: &Entry| {
        site.text("url") == url
            && site.scope == audience.scope
            && site.text("room") == audience.room
            && site.text("agent") == audience.agent
    };
    valid(!mine.iter().any(same), "You already have this website. Open it in Sources.")?;
    valid(mine.len() < 20, "Disconnect an existing website before adding another.")?;

    let at = now();
    let host = origin.split("://").nth(1).unwrap_or("");
    let title = if p.title.is_empty() { host.to_string() } else { p.title.into_string() };
    let data = json!({
        "room": audience.room,
        "agent": audience.agent,
        "url": url,
        "title": title,
        "description": *p.description,
        "area": *p.area,
        "slot": *p.slot,
        "cadence": *p.cadence,
        "addresses": [url],
        "checked": 0,
        "excluded": [],
        "passes": 0,
        "status": "queued",
        "todo": [url],
        "report": [],
        "error": "",
        "capped": false,
        "started": at,
        "nextRead": at,
        "due": 0,
        "passId": uid(),
    });
    let entry = ctx.create("website", data, &audience.scope)?;
    Ok(entry.view())
}

/// Stops an active website read. The caller saves the record.
pub fn cancel_website(website: &mut Entry, reason: &str) {
    website.update(json!({
        "status": "cancelled",
        "todo": [],
        "cadence": "By hand",
        "due": 0,
        "nextRead": 0,
        "error": reason,
    }));
}

/// A page someone deleted stays out of the next check. Its address stays reserved so other
/// links cannot take its place.
pub fn forget_page(ctx: &Ctx, source: &Entry) -> Result<()> {
    if !source.has("site") {
        return Ok(());
    }
    let Some(mut website) = ctx.load(source.text("site"))? else {
        return Ok(());
    };
    if website.kind != "website" {
        return Ok(());
    }
    if !website.contains("excluded", source.text("url")) {
        website.push("excluded", source.text("url"));
    }
    let mut todo = website.strings("todo");
    todo.retain(|u| u != source.text("url"));
    website.set("todo", todo);
    ctx.save(&mut website)
}

fn control(ctx: &Ctx, p: SiteControl) -> Result<Value> {
    let mut site = brain::managed(ctx, &p.id, "website", Some(p.version.0))?;
    if !p.pass_id.is_empty() && site.text("passId") != &*p.pass_id {
        return stale();
    }
    let status = site.text("status").to_string();
    match p.operation {
        SiteOp::Pause => {
            valid(matches!(status.as_str(), "queued" | "reading"), "Only an active read can be paused.")?;
            site.set("status", "paused");
            ctx.save(&mut site)?;
        }
        SiteOp::Resume => {
            require(site.owner == ctx.actor, 403, "Only the owner can resume this website read.")?;
            valid(status == "paused", "Only a paused read can resume.")?;
            web::checked_origin(ctx.config, site.text("url"))?;
            site.set("status", "queued").set("error", "").set("nextRead", now());
            ctx.save(&mut site)?;
        }
        SiteOp::Cancel => {
            valid(matches!(status.as_str(), "queued" | "reading" | "paused"), "This read has already ended.")?;
            cancel_website(&mut site, "");
            ctx.save(&mut site)?;
        }
        SiteOp::Refresh => {
            require(site.owner == ctx.actor, 403, "Only the owner can refresh this website.")?;
            valid(!matches!(status.as_str(), "queued" | "reading" | "paused"), "Finish or cancel the current read first.")?;
            web::checked_origin(ctx.config, site.text("url"))?;
            let excluded = site.strings("excluded");
            let mut todo: Vec<String> = site
                .strings("addresses")
                .into_iter()
                .filter(|u| !excluded.contains(u))
                .collect();
            if todo.is_empty() && !excluded.contains(&site.text("url").to_string()) {
                todo.push(site.text("url").to_string());
            }
            let at = now();
            site.update(json!({
                "status": "queued",
                "todo": todo,
                "report": [],
                "error": "",
                "started": at,
                "nextRead": at,
                "passId": uid(),
            }));
            ctx.save(&mut site)?;
        }
        SiteOp::Cadence => {
            require(site.owner == ctx.actor, 403, "Only the owner can change check frequency.")?;
            let cadence = p.cadence.as_deref().unwrap_or("");
            valid(CADENCES.contains(&cadence), "Choose By hand, Daily or Weekly.")?;
            if cadence != "By hand" {
                web::checked_origin(ctx.config, site.text("url"))?;
            }
            let due = next_due(cadence, now());
            site.set("cadence", cadence).set("due", due);
            ctx.save(&mut site)?;
        }
        SiteOp::Disconnect => {
            ctx.delete(&site)?;
            return Ok(json!({}));
        }
    }
    Ok(site.view())
}

/// Runs one page step for any queued or due website crawl. Never holds a DB lock across network I/O.
pub async fn step_due_websites(store: &Store) -> Result<bool> {
    let stamp = now();
    // Cheap indexed read-only probe so idle 450ms polls never acquire a BEGIN IMMEDIATE write lock.
    let has_work = store.read(|db| {
        let due = exists(
            db,
            "SELECT 1 FROM entries e JOIN members m ON m.workspace=e.workspace AND m.address=e.owner \
             WHERE e.kind='website' \
               AND json_extract(e.data,'$.due')>0 AND json_extract(e.data,'$.due')<=? \
               AND json_extract(e.data,'$.status') IN ('completed','partial','failed') LIMIT 1",
            [stamp],
        )?;
        if due {
            return Ok(true);
        }
        exists(
            db,
            "SELECT 1 FROM entries e JOIN members m ON m.workspace=e.workspace AND m.address=e.owner \
             WHERE e.kind='website' AND json_extract(e.data,'$.status') IN ('queued','reading') LIMIT 1",
            [],
        )
    })?;
    if !has_work {
        return Ok(false);
    }

    let candidate: Option<(String, String, String, String, String)> = store.write(|db| {
        // First wake any scheduled website whose next due check has arrived (JOIN members prevents B6 orphan starvation).
        let due_row: Option<(String, String, String)> = db
            .query_row(
                "SELECT e.id,e.workspace,e.owner FROM entries e \
                 JOIN members m ON m.workspace=e.workspace AND m.address=e.owner \
                 WHERE e.kind='website' \
                 AND json_extract(e.data,'$.due')>0 AND json_extract(e.data,'$.due')<=? \
                 AND json_extract(e.data,'$.status') IN ('completed','partial','failed') \
                 ORDER BY json_extract(e.data,'$.due'),e.rowid LIMIT 1",
                [stamp],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((id, workspace, owner)) = due_row {
            let ctx = Ctx::new(db, &workspace, &owner, &store.config)?;
            if let Some(mut site) = ctx.load(&id)? {
                if web::checked_origin(&store.config, site.text("url")).is_ok() {
                    let excluded = site.strings("excluded");
                    let mut todo: Vec<String> = site
                        .strings("addresses")
                        .into_iter()
                        .filter(|u| !excluded.contains(u))
                        .collect();
                    if todo.is_empty() && !excluded.contains(&site.text("url").to_string()) {
                        todo.push(site.text("url").to_string());
                    }
                    site.update(json!({
                        "status": "queued",
                        "todo": todo,
                        "report": [],
                        "error": "",
                        "started": stamp,
                        "nextRead": stamp,
                        "passId": uid(),
                    }));
                    ctx.save(&mut site)?;
                } else {
                    site.set("due", next_due(site.text("cadence"), stamp))
                        .set("error", "This website isn’t enabled on the local server.");
                    ctx.save(&mut site)?;
                }
            }
        }

        let active: Option<(String, String, String)> = db
            .query_row(
                "SELECT e.id,e.workspace,e.owner FROM entries e \
                 JOIN members m ON m.workspace=e.workspace AND m.address=e.owner \
                 WHERE e.kind='website' \
                 AND json_extract(e.data,'$.status') IN ('queued','reading') \
                 ORDER BY e.created,e.rowid LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((id, workspace, owner)) = active else {
            return Ok(None);
        };
        let ctx = Ctx::new(db, &workspace, &owner, &store.config)?;
        let Some(mut site) = ctx.load(&id)? else {
            return Ok(None);
        };
        let audience = Audience {
            scope: site.scope.clone(),
            room: site.text("room").into(),
            agent: site.text("agent").into(),
        };
        if check_audience(&ctx, &audience).is_err() || (site.scope == "workspace" && !ctx.admin) {
            cancel_website(&mut site, "Access to this destination changed.");
            ctx.save(&mut site)?;
            return Ok(None);
        }
        let todo = site.strings("todo");
        if todo.is_empty() {
            finish_pass(&mut site, stamp);
            ctx.save(&mut site)?;
            return Ok(None);
        }
        let next_url = todo[0].clone();
        let pass_id = site.text("passId").to_string();
        site.set("status", "reading");
        ctx.save(&mut site)?;
        Ok(Some((id, workspace, owner, pass_id, next_url)))
    })?;

    let Some((id, workspace, owner, pass_id, url)) = candidate else {
        return Ok(false);
    };

    let fetched = fetch_public_page(&store.config, &url).await;

    store.write(|db| {
        if !exists(db, "SELECT 1 FROM members WHERE workspace=? AND address=?", params![workspace, owner])? {
            return Ok(());
        }
        let ctx = Ctx::new(db, &workspace, &owner, &store.config)?;
        let Some(mut site) = ctx.load(&id)? else {
            return Ok(());
        };
        if site.text("passId") != pass_id || site.text("status") != "reading" {
            return Ok(());
        }
        let mut todo = site.strings("todo");
        todo.retain(|u| u != &url);
        let excluded = site.strings("excluded");
        let checked_at = now();

        if excluded.contains(&url) {
            let empty = todo.is_empty();
            site.set("todo", todo);
            if empty {
                finish_pass(&mut site, checked_at);
            }
            ctx.save(&mut site)?;
            return Ok(());
        }

        match fetched {
            Ok(page) => {
                let outcome = ingest_site_page(&ctx, &mut site, &page, checked_at)?;
                site.push("report", json!({"url": url, "outcome": outcome, "detail": "", "checked": checked_at}));
                let mut addresses = site.strings("addresses");
                for link in page.links {
                    if excluded.contains(&link) || addresses.contains(&link) {
                        continue;
                    }
                    if addresses.len() >= MAX_PAGES {
                        site.set("capped", true);
                        break;
                    }
                    addresses.push(link.clone());
                    if !todo.contains(&link) {
                        todo.push(link);
                    }
                }
                site.set("addresses", addresses);
            }
            Err(error) => {
                site.push(
                    "report",
                    json!({"url": url, "outcome": "Skipped", "detail": error.message, "checked": checked_at}),
                );
            }
        }
        site.set("todo", todo);
        if site.strings("todo").is_empty() {
            finish_pass(&mut site, checked_at);
        } else {
            site.set("status", "queued").set("nextRead", checked_at);
        }
        ctx.save(&mut site)
    })?;

    Ok(true)
}

fn ingest_site_page(ctx: &Ctx, site: &mut Entry, page: &site_policy::FetchedPage, checked_at: i64) -> Result<&'static str> {
    let existing = ctx
        .all("source")?
        .into_iter()
        .find(|s| s.text("site") == site.id && s.text("url") == page.url);
    if let Some(mut source) = existing {
        if !source.has("enabled") {
            return Ok("Disabled");
        }
        let knowledge = ctx
            .all("knowledge")?
            .into_iter()
            .find(|k| k.text("source") == source.id);
        if let Some(mut item) = knowledge {
            if item.text("state") == "pending" {
                source.set("checked", checked_at);
                ctx.save(&mut source)?;
                return Ok("Waiting for review");
            }
            if source.text("original") == page.text {
                source.set("checked", checked_at);
                ctx.save(&mut source)?;
                return Ok("Unchanged");
            }
            source.set("title", page.title.as_str()).set("original", page.text.as_str()).set("checked", checked_at);
            ctx.save_with_history(&mut source)?;
            item.set("title", page.title.as_str())
                .set("text", page.text.as_str())
                .set("state", "pending")
                .set("reviewed", 0)
                .set("reviewer", "");
            ctx.save_with_history(&mut item)?;
            return Ok("Updated");
        }
    }

    if page.text.trim().is_empty() {
        return Ok("No text");
    }

    let created = brain::add(
        ctx,
        brain::Add {
            scope: site.scope.clone(),
            room: site.text("room").into(),
            agent: site.text("agent").into(),
            area: site.text("area").into(),
            slot: site.text("slot").into(),
            title: page.title.clone(),
            text: page.text.clone(),
            description: site.text("description").into(),
            kind: brain::SourceType::Webpage,
            url: page.url.clone(),
            ..brain::Add::default()
        },
        None,
    )?;
    if let Some(mut source) = ctx.load(created.text("source"))? {
        source.set("site", site.id.as_str()).set("checked", checked_at).set("cadence", site.text("cadence"));
        ctx.save(&mut source)?;
    }
    if site.text("url") == page.url && !page.title.is_empty() {
        site.set("title", page.title.as_str());
    }
    Ok("Added")
}

fn finish_pass(site: &mut Entry, stamp: i64) {
    let report = site.items("report");
    let total = report.len();
    let failed = report.iter().filter(|r| r["outcome"] == "Skipped").count();
    let status = if total > 0 && failed == total {
        "failed"
    } else if failed > 0 || site.has("capped") {
        "partial"
    } else {
        "completed"
    };
    let passes = site.get("passes").as_i64().unwrap_or(0) + 1;
    let due = next_due(site.text("cadence"), stamp);
    let error = if status == "failed" {
        report
            .first()
            .and_then(|r| r["detail"].as_str())
            .unwrap_or("Couldn’t read the website.")
            .to_string()
    } else {
        String::new()
    };
    site.update(json!({
        "status": status,
        "checked": stamp,
        "passes": passes,
        "due": due,
        "nextRead": 0,
        "error": error,
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_due_computes_daily_and_weekly() {
        assert_eq!(next_due("By hand", 1_000), 0);
        assert_eq!(next_due("Daily", 1_000), 1_000 + DAY_MS);
        assert_eq!(next_due("Weekly", 1_000), 1_000 + WEEK_MS);
    }
}
