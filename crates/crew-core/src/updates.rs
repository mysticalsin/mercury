//! Single-webpage Brain ingestion, refresh-on-demand, scheduled source cadence, and daily
//! company website health audits.

use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::catalog::AREAS;
use crate::fields::{Id, Line, Text, Version, parse};
use crate::library::{Audience, Share, check_audience};
use crate::site_policy::{fetch_public_page, normalize_url, public_link};
use crate::sites::next_due;
use crate::store::{Store, exists};
use crate::{Action, Ctx, Entry, Error, Module, Result, brain, now, require, settings, stale, valid, web};

const CADENCES: &[&str] = &["By hand", "Daily", "Weekly"];

pub static MODULE: Module = Module {
    name: "updates",
    actions: &[
        Action { name: "site.daily", run: |ctx, data| site_daily(ctx, parse(data)?) },
        Action { name: "source.cadence", run: |ctx, data| source_cadence(ctx, parse(data)?) },
    ],
    ..Module::NONE
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SiteDaily {
    url: Text<0, 2048>,
    #[serde(default)]
    previous: Line,
    enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceCadence {
    id: Id,
    version: Version,
    cadence: Line,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WebpageInput {
    pub url: Text<1, 2048>,
    #[serde(default = "default_business")]
    pub area: Line,
    #[serde(default)]
    pub slot: Text<0, 100>,
    #[serde(default)]
    pub title: Text<0, 180>,
    #[serde(default)]
    pub description: Text<0, 1200>,
    #[serde(default = "default_hand")]
    pub cadence: Line,
    #[serde(default)]
    pub scope: Share,
    #[serde(default)]
    pub room: Line,
    #[serde(default)]
    pub agent: Line,
    #[serde(default)]
    pub source_type: Option<Line>,
}

fn default_business() -> Line {
    Line::new("Business")
}

fn default_hand() -> Line {
    Line::new("By hand")
}

/// Drops the daily website check, for one owner or for everyone.
pub fn cancel_audits(ctx: &Ctx, owner: Option<&str>) -> Result<()> {
    for plan in ctx.all("auditPlan")? {
        if owner.is_none_or(|owner| owner == plan.owner) {
            ctx.delete(&plan)?;
        }
    }
    Ok(())
}

fn site_daily(ctx: &Ctx, p: SiteDaily) -> Result<Value> {
    require(ctx.admin, 403, "Only owners and admins can manage daily site checks.")?;
    let current = ctx.all("auditPlan")?.into_iter().next();
    let known = current.as_ref().map(|e| e.id.as_str()).unwrap_or("");
    if known != &*p.previous {
        return stale();
    }
    let website = settings::workspace(ctx)?
        .get("website")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    valid(!website.is_empty() && website == *p.url, "Company website changed. Reopen Site health.")?;
    if !p.enabled {
        if let Some(plan) = current {
            ctx.delete(&plan)?;
        }
        return Ok(json!({}));
    }
    web::checked_origin(ctx.config, &website)?;
    valid(public_link(&website), "Choose a public HTML page without account actions.")?;
    let plan = ctx.create(
        "auditPlan",
        json!({"url": website, "enabled": true, "webDue": now(), "webError": ""}),
        "workspace",
    )?;
    Ok(plan.view())
}

fn source_cadence(ctx: &Ctx, p: SourceCadence) -> Result<Value> {
    let mut source = brain::managed(ctx, &p.id, "source", Some(p.version.0))?;
    valid(source.text("type") == "Webpage" && !source.has("site"), "Only standalone webpage sources have their own schedule.")?;
    valid(CADENCES.contains(&&*p.cadence), "Choose By hand, Daily or Weekly.")?;
    if &*p.cadence != "By hand" {
        valid(source.has("enabled"), "Enable this source before turning on scheduled refreshes.")?;
        web::checked_origin(ctx.config, source.text("url"))?;
    }
    let due = next_due(&p.cadence, now());
    source.set("cadence", &*p.cadence).set("webDue", due).set("webError", "");
    ctx.save(&mut source)?;
    Ok(source.view())
}

/// Runs a single Site Health check for the workspace's company website.
pub async fn run_audit(store: &Store, workspace: &str, actor: &str, automatic: bool) -> Result<Entry> {
    let url = store.view(workspace, actor, |ctx| {
        require(ctx.admin, 403, "Only owners and admins can run Site health checks.")?;
        let site = settings::workspace(ctx)?
            .get("website")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        valid(!site.is_empty(), "Add a company website first.")?;
        web::checked_origin(ctx.config, &site)?;
        valid(public_link(&site), "Choose a public HTML page without account actions.")?;
        Ok(site)
    })?;

    let fetched = fetch_public_page(&store.config, &url).await?;
    let checked = now();
    store.edit(workspace, actor, |ctx| {
        require(ctx.admin, 403, "Only owners and admins can run Site health checks.")?;
        let current = settings::workspace(ctx)?
            .get("website")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        valid(current == url, "Company website changed during the check.")?;
        ctx.create(
            "audit",
            json!({
                "url": url,
                "title": fetched.title,
                "duration": fetched.duration,
                "length": fetched.length,
                "checks": fetched.checks,
                "checked": checked,
                "automatic": automatic,
            }),
            "workspace",
        )
    })
}

/// Fetches a single public webpage and saves it to Brain (`To review`).
pub async fn add_webpage(store: &Store, workspace: &str, actor: &str, p: WebpageInput) -> Result<Entry> {
    let audience = Audience {
        scope: p.scope.name().into(),
        room: p.room.into_string(),
        agent: p.agent.into_string(),
    };
    let normalized = store.view(workspace, actor, |ctx| {
        check_audience(ctx, &audience)?;
        valid(AREAS.contains(&&*p.area), "Choose a Brain area.")?;
        valid(CADENCES.contains(&&*p.cadence), "Choose By hand, Daily or Weekly.")?;
        let origin = web::checked_origin(ctx.config, &p.url)?;
        valid(public_link(&p.url), "Choose a public HTML page without account actions.")?;
        Ok(normalize_url(&p.url, &origin))
    })?;

    let fetched = fetch_public_page(&store.config, &normalized).await?;
    valid(!fetched.text.trim().is_empty(), "No readable text was found on this webpage.")?;
    let checked = now();
    let title = if p.title.is_empty() { fetched.title.clone() } else { p.title.into_string() };
    let due = next_due(&p.cadence, checked);

    store.edit(workspace, actor, |ctx| {
        let item = brain::add(
            ctx,
            brain::Add {
                scope: audience.scope.clone(),
                room: audience.room.clone(),
                agent: audience.agent.clone(),
                area: p.area.to_string(),
                slot: p.slot.to_string(),
                title,
                text: fetched.text.clone(),
                description: p.description.to_string(),
                kind: brain::SourceType::Webpage,
                url: fetched.url.clone(),
                ..brain::Add::default()
            },
            None,
        )?;
        if let Some(mut source) = ctx.load(item.text("source"))? {
            source
                .set("cadence", &*p.cadence)
                .set("checked", checked)
                .set("webDue", due)
                .set("webError", "");
            ctx.save(&mut source)?;
        }
        Ok(item)
    })
}

/// Re-fetches one standalone webpage source; if its text changed, queues the new version for review.
pub async fn refresh_page(store: &Store, workspace: &str, actor: &str, id: &str, version: i64) -> Result<Value> {
    let url = store.view(workspace, actor, |ctx| {
        let source = brain::managed(ctx, id, "source", Some(version))?;
        valid(source.text("type") == "Webpage" && !source.has("site"), "Only standalone webpage sources can be refreshed here.")?;
        valid(source.has("enabled"), "Enable this source before refreshing it.")?;
        let pending = ctx
            .all("knowledge")?
            .into_iter()
            .any(|k| k.text("source") == source.id && k.text("state") == "pending");
        valid(!pending, "Review the current text before refreshing.")?;
        web::checked_origin(ctx.config, source.text("url"))?;
        valid(public_link(source.text("url")), "Choose a public HTML page without account actions.")?;
        Ok(source.text("url").to_string())
    })?;

    let fetched = fetch_public_page(&store.config, &url).await?;
    let checked = now();

    store.edit(workspace, actor, |ctx| {
        let mut source = brain::managed(ctx, id, "source", Some(version))?;
        let items: Vec<Entry> = ctx
            .all("knowledge")?
            .into_iter()
            .filter(|k| k.text("source") == source.id)
            .collect();
        if items.iter().any(|k| k.text("state") == "pending") {
            return Err(Error::new(409, "Review the current text before refreshing."));
        }
        let changed = source.text("original") != fetched.text;
        source.set("checked", checked).set("webError", "");
        if source.text("cadence") != "By hand" {
            source.set("webDue", next_due(source.text("cadence"), checked));
        }
        if changed {
            source.set("original", fetched.text.as_str()).set("title", fetched.title.as_str());
            ctx.save_with_history(&mut source)?;
            for mut item in items {
                item.set("text", fetched.text.as_str())
                    .set("title", fetched.title.as_str())
                    .set("state", "pending")
                    .set("reviewed", 0)
                    .set("reviewer", "");
                ctx.save_with_history(&mut item)?;
            }
        } else {
            ctx.save(&mut source)?;
        }
        Ok(json!({"changed": changed}))
    })
}

/// Advances one due `auditPlan` or scheduled `Webpage` source.
pub async fn step_due_updates(store: &Store) -> Result<bool> {
    let stamp = now();
    let due_item: Option<(String, String, String, String)> = store.read(|db| {
        db.query_row(
            "SELECT id,kind,workspace,owner FROM entries WHERE kind IN ('auditPlan','source') \
             AND json_extract(data,'$.enabled')=1 \
             AND json_extract(data,'$.webDue')>0 AND json_extract(data,'$.webDue')<=? \
             ORDER BY json_extract(data,'$.webDue'),rowid LIMIT 1",
            [stamp],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(Into::into)
    })?;

    let Some((id, kind, workspace, owner)) = due_item else {
        return Ok(false);
    };
    let active = store.read(|db| {
        exists(db, "SELECT 1 FROM members WHERE workspace=? AND address=?", params![workspace, owner])
    })?;
    if !active {
        return Ok(false);
    }

    if kind == "auditPlan" {
        match run_audit(store, &workspace, &owner, true).await {
            Ok(_) => {
                let next = next_due("Daily", now());
                let _ = store.edit(&workspace, &owner, |ctx| {
                    if let Some(mut plan) = ctx.load(&id)? {
                        plan.set("webDue", next).set("webError", "");
                        ctx.save(&mut plan)?;
                    }
                    Ok(())
                });
            }
            Err(error) => {
                let next = next_due("Daily", now());
                let _ = store.edit(&workspace, &owner, |ctx| {
                    if let Some(mut plan) = ctx.load(&id)? {
                        plan.set("webDue", next).set("webError", error.message);
                        ctx.save(&mut plan)?;
                    }
                    Ok(())
                });
            }
        }
        return Ok(true);
    }

    let version_opt: Option<i64> = store.view(&workspace, &owner, |ctx| {
        Ok(ctx.load(&id)?.map(|s| s.version))
    })?;
    if let Some(version) = version_opt
        && let Err(error) = refresh_page(store, &workspace, &owner, &id, version).await
    {
        let _ = store.edit(&workspace, &owner, |ctx| {
            if let Some(mut source) = ctx.load(&id)? {
                let next = next_due(source.text("cadence"), now());
                source.set("webDue", next).set("webError", error.message);
                ctx.save(&mut source)?;
            }
            Ok(())
        });
    }
    Ok(true)
}
