//! Optional checks of the company website and of single public pages.
//!
//! The database holds the next due time. Reads run outside write transactions, only on allowed
//! origins, with no cookies or sign-in.

use std::sync::Arc;

use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{Error, Result, allow, require, stale, valid};
use crate::fields::{Id, Line, Version, parse};
use crate::module::{Errand, Memory};
use crate::web::{self, Cadence, Page};
use crate::{Action, Ctx, Entry, Module, Store, now};

/// Drops the daily website check, for one owner or for everyone.
pub fn cancel_audits(ctx: &Ctx, owner: Option<&str>) -> Result<()> {
    for plan in ctx.all("auditPlan")? {
        if owner.is_none_or(|owner| owner == plan.owner) {
            ctx.delete(&plan)?;
        }
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Daily {
    url: Line,
    #[serde(default)]
    previous: Line,
    enabled: bool,
}

fn daily(ctx: &Ctx, p: Daily) -> Result<Value> {
    allow(ctx.admin)?;
    let plan = ctx.all("auditPlan")?.into_iter().next();
    let website = ctx.options.get("website").and_then(Value::as_str);
    if website != Some(&*p.url) || plan.as_ref().map_or("", |plan| &plan.id) != &*p.previous {
        return stale();
    }
    if !p.enabled {
        if let Some(plan) = plan {
            ctx.delete(&plan)?;
        }
        return Ok(Value::Null);
    }
    web::checked_origin(ctx.config, &p.url)?;
    if let Some(plan) = plan {
        return Ok(plan.view());
    }
    let data = json!({"url": &*p.url, "cadence": "Daily", "enabled": true, "webDue": now(), "checked": 0,
        "webError": ""});
    Ok(ctx.create("auditPlan", data, "workspace")?.view())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Frequency {
    id: Id,
    version: Version,
    cadence: Cadence,
}

fn change(ctx: &Ctx, p: Frequency) -> Result<Entry> {
    let mut source = ctx.own_at(&p.id, "source", p.version.0)?;
    valid(source.text("type") == "Webpage", "Select a webpage.")?;
    valid(!source.has("site"), "Change the frequency on the whole website.")?;
    if p.cadence != Cadence::ByHand {
        valid(source.has("enabled"), "Enable this source first.")?;
        web::checked_origin(ctx.config, source.text("url"))?;
    }
    let cadence = p.cadence.name();
    source.update(json!({"cadence": cadence, "webDue": web::next_check(cadence, now()), "webError": ""}));
    ctx.save_with_history(&mut source)?;
    Ok(source)
}

/// What one check was aimed at. Anything that differs later discards its reply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    pub workspace: String,
    pub owner: String,
    pub key: String,
    pub url: String,
    pub version: i64,
    pub knowledge: String,
    pub knowledge_version: i64,
}

/// `site` is the website a page belongs to, or empty.
pub fn prepare(ctx: &Ctx, entry: &Entry, site: &str) -> Result<Target> {
    allow(entry.owner == ctx.actor)?;
    valid(entry.text("site") == site, "Use the website to check for changes.")?;
    valid(entry.has("enabled"), "Enable this source first.")?;
    let mut target = Target {
        workspace: ctx.wid.clone(),
        owner: ctx.actor.clone(),
        key: entry.id.clone(),
        url: entry.text("url").into(),
        version: entry.version,
        ..Target::default()
    };
    if entry.kind == "auditPlan" {
        let website = ctx.options.get("website").and_then(Value::as_str);
        allow(ctx.admin && website == Some(entry.text("url")))?;
        return Ok(target);
    }
    valid(entry.kind == "source" && entry.text("type") == "Webpage", "Choose a webpage source.")?;
    let mut items = ctx.all("knowledge")?;
    items.retain(|item| item.text("source") == entry.id);
    let [item] = items.as_slice() else { return Err(Error::new(422, "Reopen this webpage source.")) };
    valid(item.text("state") != "pending", "Review the current text before refreshing.")?;
    target.knowledge = item.id.clone();
    target.knowledge_version = item.version;
    Ok(target)
}

/// Applies the outcome of one read. `page` is absent exactly when `error` says why.
pub fn finish(ctx: &Ctx, target: &Target, page: Option<&Page>, stamp: i64, error: &str, site: &str) -> Result<Value> {
    let mut entry = ctx.find(&target.key)?;
    allow(entry.owner == ctx.actor)?;
    if entry.version != target.version || &prepare(ctx, &entry, site)? != target {
        return stale();
    }
    let mut changed = false;
    if error.is_empty() {
        let page = page.ok_or_else(|| Error::new(422, "Unable to check the page."))?;
        valid(target.url == page.url, "The website changed.")?;
        if entry.kind == "auditPlan" {
            web::save_audit(ctx, page, true, stamp)?;
        } else {
            valid(page.indexable, "This page does not allow indexing.")?;
            valid(!page.text.trim().is_empty(), "No readable text was returned.")?;
            changed = entry.text("original") != page.text;
            if changed {
                let mut item = ctx.own(&target.knowledge, "knowledge")?;
                if item.version != target.knowledge_version {
                    return stale();
                }
                item.update(json!({"text": page.text, "inferred": true, "state": "pending", "reviewed": 0,
                    "reviewer": ""}));
                ctx.save_with_history(&mut item)?;
                entry.set("original", page.text.as_str()).set("notice", web::truncation_notice(page));
            }
        }
        entry.set("checked", stamp);
    }
    let cadence = if entry.has("cadence") { entry.text("cadence") } else { "By hand" };
    let due = web::next_check(cadence, stamp);
    entry.set("webError", error).set("attempted", stamp).set("webDue", due);
    if changed {
        ctx.save_with_history(&mut entry)?;
    } else {
        ctx.save(&mut entry)?;
    }
    Ok(json!({"changed": changed, "checked": entry.int("checked"), "error": error}))
}

/// The longest overdue check that may run now.
fn due(db: &Connection, store: &Store, stamp: i64) -> Result<Option<Target>> {
    let rows = db
        .prepare_cached(
            "SELECT e.id,e.workspace,e.owner FROM entries e JOIN members m ON m.workspace=e.workspace AND \
             m.address=e.owner WHERE kind IN ('source','auditPlan') AND json_extract(data,'$.enabled')=1 AND \
             json_extract(data,'$.webDue') BETWEEN 1 AND ? ORDER BY json_extract(data,'$.webDue'),e.rowid",
        )?
        .query_map(params![stamp], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, workspace, owner) in rows {
        let ctx = Ctx::new(db, &workspace, &owner, &store.config)?;
        // Review, membership, permission and allowed origins all pause unattended reads.
        let target = ctx.find(&id).and_then(|entry| {
            web::checked_origin(ctx.config, entry.text("url"))?;
            prepare(&ctx, &entry, "")
        });
        match target {
            Ok(target) => return Ok(Some(target)),
            Err(error) if error.status == 500 => return Err(error),
            Err(_) => {}
        }
    }
    Ok(None)
}

/// One outstanding read per database. A missed check catches up once.
fn errand(store: &Arc<Store>, db: &Connection, stamp: i64, _: &mut Memory) -> Result<Option<Errand>> {
    let Some(target) = due(db, store, stamp)? else { return Ok(None) };
    let (config, url) = (store.config.clone(), target.url.clone());
    let work = Box::pin(async move { Ok(serde_json::to_value(web::fetch(&config, &url).await?)?) });
    Ok(Some(Errand {
        work,
        done: Box::new(move |db, config, stamp, _, result| {
            let (mut page, mut error) = (None, String::new());
            match result.and_then(|value| Ok(serde_json::from_value::<Page>(value)?)) {
                Ok(read) => {
                    require(!read.url.is_empty(), 500, "Unable to check the page.")?;
                    if !target.knowledge.is_empty() && !read.indexable {
                        error = "This page does not allow indexing.".into();
                    } else if !target.knowledge.is_empty() && read.text.trim().is_empty() {
                        error = "No readable text was returned.".into();
                    }
                    page = Some(read);
                }
                Err(failure) => error = failure.message,
            }
            let ctx = Ctx::new(db, &target.workspace, &target.owner, config)?;
            finish(&ctx, &target, page.as_ref(), stamp, &error, "")?;
            Ok(())
        }),
    }))
}

pub static MODULE: Module = Module {
    name: "updates",
    actions: &[
        Action { name: "site.daily", run: |c, v| daily(c, parse(v)?) },
        Action { name: "source.cadence", run: |c, v| Ok(change(c, parse(v)?)?.view()) },
    ],
    errand: Some(errand),
    ..Module::NONE
};
