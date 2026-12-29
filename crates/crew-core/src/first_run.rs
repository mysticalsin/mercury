//! Finish personal onboarding and any explicitly chosen local work in one transaction.

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::error::{Result, require, stale, valid};
use crate::fields::{Edit, Line, List, Text, Whole, parse};
use crate::module::{Action, Module};
use crate::settings::{self, Group};
use crate::store::Ctx;
use crate::{agents, catalog, model_status, sites};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default, rename_all = "camelCase")]
struct Start {
    model: Text<0, 240>,
    mercury_version: Whole<0, { i64::MAX }>,
    website: Text<0, 1024>,
    previous_site: Text<0, 1024>,
    read_site: bool,
    apps: List<Line, 0, 12>,
    templates: List<Line, 0, 5>,
    /// The window's time zone, for the times a hired agent offers.
    zone: Line,
}

impl Default for Start {
    fn default() -> Self {
        Self {
            model: Text::default(),
            mercury_version: Whole(0),
            website: Text::default(),
            previous_site: Text::default(),
            read_site: false,
            apps: List::default(),
            templates: List::default(),
            zone: Line::default(),
        }
    }
}

fn unique(labels: &[Line], known: fn(&str) -> bool, message: &str) -> Result<()> {
    let distinct = labels.iter().map(|label| &**label).collect::<HashSet<_>>().len() == labels.len();
    valid(distinct && labels.iter().all(|label| known(label)), message)
}

fn one(key: &str, value: impl Into<Value>) -> Map<String, Value> {
    Map::from_iter([(key.to_string(), value.into())])
}

fn finish(ctx: &Ctx, p: Start) -> Result<Value> {
    // The flag lives on the person. Apps, chats and the website belong only to the workspace in
    // which the person completed setup.
    if settings::personal(ctx)?["setup"] == true {
        return stale();
    }
    unique(&p.apps.0, catalog::is_app, "Choose each listed app once.")?;
    let listed = |name: &str| catalog::specialist_named(name).is_some();
    unique(&p.templates.0, listed, "Choose each listed agent once.")?;
    valid(!p.website.is_empty() || !p.read_site, "Choose a public website first.")?;
    if !p.website.is_empty() {
        require(ctx.admin, 403, "Only an owner or admin can change the company website.")?;
        let seen = one("website", &*p.previous_site);
        settings::update(ctx, Group::Workspace, one("website", &*p.website), Some(seen))?;
    }
    // Queue one pass. The reader still enforces the allowed origins and sends new content to review.
    let site = if p.read_site { sites::add_website(ctx, &p.website)? } else { String::new() };
    if !p.model.is_empty() {
        let known = ctx.config.models().iter().any(|m| m == &*p.model);
        valid(known, "Select a configured model.")?;
        let mut lead = agents::lead(ctx)?;
        if lead.version != p.mercury_version.0 {
            return stale();
        }
        if lead.text("model") != &*p.model {
            lead.set("model", &*p.model);
            ctx.save(&mut lead)?;
        }
    }
    let active: Vec<_> = ctx.all("agent")?.into_iter().filter(|a| !a.has("archived")).collect();
    let mut hired = vec![];
    for name in &p.templates.0 {
        let taken = active.iter().any(|a| {
            a.text("template") == &**name || a.text("name").to_lowercase() == name.to_lowercase()
        });
        let message = format!("{} is already in this workspace. Leave it out of your selection.", &**name);
        valid(!taken, &message)?;
        let mut agent = agents::hire_catalog(ctx, name, &p.zone)?;
        if !p.model.is_empty() && agent.text("model") != &*p.model {
            agent.set("model", &*p.model);
            ctx.save(&mut agent)?;
        }
        hired.push(agent.id);
    }
    if !site.is_empty() || !p.apps.0.is_empty() || !hired.is_empty() {
        ctx.create("welcome", json!({"site": site, "apps": p.apps, "agents": hired}), "private")?;
    }
    // A model picked here is also what later hires think with.
    model_status::settle(ctx, &p.model)?;
    // The apps are kept for a repeat of setup. Only this key: the model was just written beside it.
    let chosen: Vec<&str> = p.apps.0.iter().map(|app| &**app).collect();
    let set = "UPDATE members SET prefs=json_set(coalesce(nullif(prefs,''),'{}'),'$.apps',json(?1)) \
               WHERE workspace=?2 AND address=?3";
    ctx.db.execute(set, [serde_json::to_string(&chosen)?, ctx.wid.to_string(), ctx.actor.to_string()])?;
    settings::update(ctx, Group::Personal, one("setup", true), Some(one("setup", false)))?;
    Ok(json!({"agents": hired, "site": site}))
}

/// Dismiss just the current card. Never changes agent, site or app access.
fn next_step(ctx: &Ctx, p: Edit) -> Result<Value> {
    let mut plan = ctx.own_at(&p.id, "welcome", p.version.0)?;
    if plan.has("site") {
        plan.set("site", "");
    } else if let Some(list) = ["agents", "apps"].into_iter().find(|list| plan.has(list)) {
        let rest = plan.items(list)[1..].to_vec();
        plan.set(list, rest);
    }
    if plan.has("site") || plan.has("agents") || plan.has("apps") {
        ctx.save(&mut plan)?;
    } else {
        ctx.delete(&plan)?;
    }
    Ok(Value::Null)
}

pub static MODULE: Module = Module {
    name: "first_run",
    actions: &[
        Action { name: "setup.finish", run: |ctx, data| finish(ctx, parse(data)?) },
        Action { name: "setup.next", run: |ctx, data| next_step(ctx, parse(data)?) },
    ],
    ..Module::NONE
};
