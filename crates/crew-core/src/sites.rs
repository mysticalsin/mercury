//! Durable, bounded subscriptions to a whole site, with the source of every page.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::catalog::AREAS;
use crate::error::{Error, Result, allow, require, stale, valid};
use crate::fields::{Id, Line, Text, Version, parse};
use crate::library::{Audience, Share, check_audience};
use crate::web::{self, Cadence, ImportPage, Page};
use crate::{Action, Ctx, Entry, Module, brain, now, site_policy, uid, updates};

pub const LIMIT: usize = 20;
/// The most pages a person may ask one website read to take.
const LIMITS: [usize; 3] = [LIMIT, 50, 200];
/// Websites one person may connect.
const OWNED: usize = 20;
pub const ACTIVE: [&str; 2] = ["queued", "reading"];

pub fn is_active(website: &Entry) -> bool {
    ACTIVE.contains(&website.text("status"))
}

fn audience(ctx: &Ctx, audience: &Audience) -> Result<()> {
    check_audience(ctx, audience)?;
    let admin = audience.scope != "workspace" || ctx.admin;
    require(admin, 403, "Only owners and admins can add a website for the workspace.")?;
    if !audience.agent.is_empty() {
        valid(!ctx.get(&audience.agent, "agent")?.has("archived"), "Choose an active agent.")?;
    }
    if !audience.room.is_empty() {
        valid(!ctx.get(&audience.room, "room")?.has("archived"), "Choose an active room.")?;
    }
    Ok(())
}

/// The origin to read, while the owner may still add this website to its audience.
pub fn authorize(ctx: &Ctx, record: &Entry) -> Result<String> {
    allow(record.owner == ctx.actor)?;
    let target =
        Audience { scope: record.scope.clone(), room: record.text("room").into(), agent: record.text("agent").into() };
    audience(ctx, &target)?;
    web::checked_origin(ctx.config, record.text("url"))
}

pub fn pages(ctx: &Ctx, record: &Entry) -> Result<Vec<Entry>> {
    let mut sources = ctx.all("source")?;
    sources.retain(|source| source.text("site") == record.id);
    Ok(sources)
}

/// The first address and the pages found before are each read once again.
pub fn begin(record: &mut Entry, stamp: i64) {
    let todo = record.get("addresses").clone();
    record.update(json!({"status": "queued", "todo": todo, "report": [], "error": "", "capped": false,
        "started": stamp, "nextRead": stamp, "due": 0, "passId": uid()}));
}

fn business() -> Line {
    Line::new("Business")
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Website {
    url: Text<1, 2048>,
    #[serde(default)]
    title: Text<0, 180>,
    #[serde(default)]
    description: Text<0, 1200>,
    #[serde(default = "business")]
    area: Line,
    #[serde(default)]
    slot: Text<0, 100>,
    #[serde(default)]
    cadence: Cadence,
    #[serde(default)]
    scope: Share,
    #[serde(default)]
    room: Line,
    #[serde(default)]
    agent: Line,
    #[serde(default)]
    pages: Option<usize>,
}

fn add(ctx: &Ctx, p: Website) -> Result<Entry> {
    let origin = web::checked_origin(ctx.config, &p.url)?;
    valid(site_policy::public_link(&origin, &p.url), "Choose a public HTML page without account actions.")?;
    valid(AREAS.contains(&&*p.area), "Choose a Brain area.")?;
    let limit = p.pages.unwrap_or(LIMIT);
    valid(LIMITS.contains(&limit), "Choose up to 20, 50 or 200 pages.")?;
    let scope = p.scope.name();
    audience(ctx, &Audience { scope: scope.into(), room: p.room.to_string(), agent: p.agent.to_string() })?;
    let bare = p.url.split_once("://").is_some_and(|(_, rest)| !rest.contains('/'));
    let address = if bare { format!("{origin}/") } else { p.url.to_string() };
    let mut mine = ctx.all("website")?;
    mine.retain(|site| site.owner == ctx.actor);
    let same = |site: &Entry| {
        site.text("url") == address && site.scope == scope && site.text("agent") == &*p.agent
            && site.text("room") == &*p.room
    };
    valid(!mine.iter().any(same), "You already have this website. Open it in Sources.")?;
    valid(mine.len() < OWNED, "Disconnect an existing website before adding another.")?;
    let host = address.split('/').nth(2).unwrap_or("");
    let title = if p.title.is_empty() { host } else { &p.title };
    let data = json!({"url": address, "title": title, "description": p.description, "area": p.area, "slot": p.slot,
        "cadence": p.cadence.name(), "room": p.room, "agent": p.agent, "addresses": [address], "checked": 0,
        "excluded": [], "passes": 0, "limit": limit});
    let Value::Object(data) = data else { unreachable!("an object") };
    let mut draft = Entry {
        id: String::new(),
        workspace: String::new(),
        kind: "website".into(),
        owner: String::new(),
        scope: String::new(),
        created: 0,
        updated: 0,
        version: 0,
        data,
    };
    begin(&mut draft, now());
    ctx.create("website", Value::Object(draft.data), scope)
}

/// Queues one reading pass of a company website for the whole workspace.
pub fn add_website(ctx: &Ctx, address: &str) -> Result<String> {
    // Setup reads the site before it ends, so ending it must find that reading again.
    let bare = |url: &str| url.trim_end_matches('/').to_ascii_lowercase();
    let known = ctx.all("website")?.into_iter().find(|site| {
        site.owner == ctx.actor && site.scope == "workspace" && bare(site.text("url")) == bare(address)
    });
    if let Some(known) = known {
        return Ok(known.id);
    }
    let website = Website {
        url: parse(json!(address))?,
        title: Text::default(),
        description: Text::default(),
        area: business(),
        slot: Text::default(),
        cadence: Cadence::ByHand,
        scope: Share::Workspace,
        room: Line::default(),
        agent: Line::default(),
        pages: None,
    };
    Ok(add(ctx, website)?.id)
}

/// Stops reading and future checks. The caller saves the record.
pub fn cancel(website: &mut Entry, reason: &str) {
    website.update(json!({
        "status": "cancelled", "todo": [], "cadence": "By hand", "due": 0, "nextRead": 0, "error": reason,
    }));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Operation {
    Pause,
    Resume,
    Cancel,
    Refresh,
    Disconnect,
    Cadence,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Control {
    id: Id,
    version: Version,
    operation: Operation,
    #[serde(default)]
    cadence: Option<Cadence>,
    #[serde(default)]
    pass_id: Text<0, 64>,
}

fn control(ctx: &Ctx, p: Control) -> Result<Value> {
    let mut record = ctx.get(&p.id, "website")?;
    allow(brain::can_manage(ctx, &record))?;
    let op = p.operation;
    // Discovering a link changes the version every few seconds. A pause or cancellation should
    // still apply to that same, currently running pass.
    let halting = matches!(op, Operation::Pause | Operation::Cancel)
        && *p.pass_id == *record.text("passId")
        && p.version.0 <= record.version;
    if !halting && record.version != p.version.0 {
        return stale();
    }
    let paused = record.text("status") == "paused";
    match op {
        Operation::Disconnect => {
            for mut source in pages(ctx, &record)? {
                source.remove("site");
                source.set("cadence", "By hand").set("webDue", 0);
                ctx.save(&mut source)?;
            }
            ctx.delete(&record)?;
            return Ok(Value::Null);
        }
        Operation::Pause => {
            valid(is_active(&record), "This website isn’t being read.")?;
            record.set("status", "paused").set("nextRead", 0);
        }
        Operation::Cancel => {
            valid(is_active(&record) || paused, "This reading has finished.")?;
            cancel(&mut record, "");
        }
        _ => {
            if op != Operation::Cadence || p.cadence != Some(Cadence::ByHand) {
                authorize(ctx, &record)?;
            }
            let busy = is_active(&record) || paused;
            match op {
                Operation::Resume => {
                    valid(paused, "This read is no longer paused.")?;
                    record.update(json!({"status": "queued", "nextRead": now(), "passId": uid(), "error": ""}));
                }
                Operation::Refresh => {
                    valid(!busy, "A read is already in progress.")?;
                    begin(&mut record, now());
                }
                _ => {
                    let cadence = p.cadence.filter(|_| !busy);
                    let cadence = cadence.ok_or_else(|| Error::new(422, "Wait until reading finishes."))?.name();
                    record.set("cadence", cadence).set("due", web::next_check(cadence, now()));
                }
            }
        }
    }
    ctx.save(&mut record)?;
    Ok(record.view())
}

/// A page someone deleted stays out of the next check. Its address stays reserved, so other links
/// cannot take its place.
pub fn forget_page(ctx: &Ctx, source: &Entry) -> Result<()> {
    if !source.has("site") {
        return Ok(());
    }
    let mut website = ctx.get(source.text("site"), "website")?;
    if !website.contains("excluded", source.text("url")) {
        website.push("excluded", source.text("url"));
    }
    ctx.save(&mut website)
}

/// What a website page was when its read began.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pin {
    New,
    Saved { source: String, version: i64, knowledge: String, knowledge_version: i64 },
}

/// The pin for an address, or why it is skipped, before any request.
pub fn inspect_page(ctx: &Ctx, record: &Entry, address: &str) -> Result<std::result::Result<Pin, &'static str>> {
    if record.contains("excluded", address) {
        return Ok(Err("Removed"));
    }
    let Some(source) = pages(ctx, record)?.into_iter().find(|source| source.text("url") == address) else {
        return Ok(Ok(Pin::New));
    };
    let same = source.scope == record.scope
        && source.text("room") == record.text("room")
        && source.text("agent") == record.text("agent");
    allow(source.owner == record.owner && same)?;
    if !source.has("enabled") {
        return Ok(Err("Disabled"));
    }
    let mut found = ctx.all("knowledge")?;
    found.retain(|item| item.text("source") == source.id);
    let [item] = found.as_slice() else { return Ok(Err("Unavailable")) };
    if item.text("state") == "pending" {
        return Ok(Err("Review first"));
    }
    Ok(Ok(Pin::Saved {
        source: source.id.clone(),
        version: source.version,
        knowledge: item.id.clone(),
        knowledge_version: item.version,
    }))
}

/// Called inside the transaction that advances this site's cursor.
pub fn save_page(ctx: &Ctx, record: &Entry, pin: &Pin, page: &Page, stamp: i64) -> Result<&'static str> {
    if !page.indexable {
        return Ok("Indexing declined");
    }
    if page.text.trim().is_empty() {
        return Ok("No readable text");
    }
    if let Pin::Saved { source, version, knowledge, knowledge_version } = pin {
        let target = updates::Target {
            workspace: ctx.wid.clone(),
            owner: ctx.actor.clone(),
            key: source.clone(),
            url: page.url.clone(),
            version: *version,
            knowledge: knowledge.clone(),
            knowledge_version: *knowledge_version,
        };
        let done = updates::finish(ctx, &target, Some(page), stamp, "", &record.id)?;
        return Ok(if done["changed"] == true { "Changed" } else { "Unchanged" });
    }
    let import = ImportPage {
        url: parse(json!(page.url))?,
        scope: parse(json!(record.scope))?,
        room: Line::new(record.text("room")),
        agent: Line::new(record.text("agent")),
        area: Line::new(record.text("area")),
        slot: parse(json!(record.text("slot")))?,
        title: Text::default(),
        text: Text::default(),
        description: parse(json!(record.text("description")))?,
        artifact: Line::default(),
        folder: Text::default(),
        source_type: brain::SourceType::Webpage,
        cadence: Cadence::ByHand,
    };
    let item = web::new_webpage(ctx, &import, page)?;
    let mut source = ctx.own(item.text("source"), "source")?;
    source.set("site", record.id.as_str()).set("checked", stamp);
    ctx.save(&mut source)?;
    Ok("Added")
}

pub fn discover(record: &mut Entry, origin: &str, page: &Page) {
    let limit = usize::try_from(record.int("limit")).unwrap_or(0).max(LIMIT);
    for link in &page.links {
        if !site_policy::public_link(origin, link) || record.contains("addresses", link) {
            continue;
        }
        if record.items("addresses").len() >= limit {
            record.set("capped", true);
            break;
        }
        record.push("addresses", link.as_str());
        record.push("todo", link.as_str());
    }
}

/// Settles the status of a finished pass.
pub fn end(record: &mut Entry, stamp: i64, error: &str) {
    let results: Vec<&str> = record.items("report").iter().filter_map(|row| row["outcome"].as_str()).collect();
    let any = |wanted: &[&str]| results.iter().any(|result| wanted.contains(result));
    let failures = any(&["Failed", "No readable text", "Unavailable", "Changed during read"]);
    let limitations = any(&["Restricted by website", "Indexing declined", "Excluded"]);
    let success = any(&["Added", "Changed", "Unchanged", "Review first"]);
    let status = if !error.is_empty() || (failures && !success) {
        "failed"
    } else if failures || limitations || record.has("capped") {
        "partial"
    } else {
        "completed"
    };
    let (passes, due) = (record.int("passes") + 1, web::next_check(record.text("cadence"), stamp));
    record.update(json!({"status": status, "checked": stamp, "error": error, "todo": [], "nextRead": 0,
        "passes": passes, "due": due}));
}

/// Takes the current address off the list with its outcome and saves.
pub fn record_result(
    ctx: &Ctx,
    record: &mut Entry,
    stamp: i64,
    outcome: &str,
    error: &str,
    delay: i64,
) -> Result<()> {
    let mut todo = record.strings("todo");
    valid(!todo.is_empty(), "This reading has finished.")?;
    let address = todo.remove(0);
    record.push("report", json!({"url": address, "outcome": outcome, "detail": error, "checked": stamp}));
    let done = todo.is_empty();
    record.set("todo", todo);
    if done {
        end(record, stamp, "");
    } else {
        record.set("status", "reading").set("nextRead", stamp + delay);
    }
    ctx.save(record)
}

pub static MODULE: Module = Module {
    name: "sites",
    actions: &[
        Action { name: "website.add", run: |c, v| Ok(add(c, parse(v)?)?.view()) },
        Action { name: "website.control", run: |c, v| control(c, parse(v)?) },
    ],
    ..Module::NONE
};
