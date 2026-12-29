//! Who decides what: short rules that say for one kind of thing, up to one limit, which person
//! decides, or which agent may go ahead on its own, and who steps in when that person is away.
//!
//! A rule only narrows. A person named by a rule is asked even where the agent would have gone
//! ahead, and an agent named by a rule goes ahead only where its own permission already lets it.
//! Anything over every limit, or of a size that cannot be read, goes to a person.

use agent_engine::Risk;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{self, Act};
use crate::entry::clip;
use crate::fields::{Line, Text, parse};
use crate::jobs::{self, Respond, finish};
use crate::module::{Module, Tool};
use crate::{Action, Ctx, Entry, Error, Result, agent_tools, approval, browser_tools, now, require, schedule_review, stale, valid};

const RULE: &str = "decisionRule";
const AWAY: &str = "away";
/// How often the same thing was allowed, and never refused, before a rule is proposed for it.
const OFTEN: usize = 3;

/// The kinds a rule can be about, each with the words for many of them.
const KINDS: [(&str, &str); 5] = [
    ("refund", "refunds"),
    ("payment", "payments"),
    ("discount", "discounts"),
    ("contract", "contracts"),
    ("publishing", "publishing"),
];
/// An agent never goes ahead with these: paying asks at every level, and what is published is seen at once.
pub(crate) const PEOPLE_ONLY: [&str; 3] = ["refund", "payment", "publishing"];

fn plural(kind: &str) -> &str {
    KINDS.iter().find(|known| known.0 == kind).map_or(kind, |known| known.1)
}

/// Where one call goes.
#[derive(Debug)]
pub(crate) enum Goes {
    /// The agent named by the rule may go ahead without asking.
    Free,
    To {
        person: String,
        why: String,
    },
}

/// What kind of thing one call does, and how much of it. `figure` is `None` when it cannot be read.
struct Ruled {
    kind: &'static str,
    figure: Option<f64>,
    /// A currency, `%`, or empty when the call names none.
    unit: String,
}

/// The sum of money in the arguments, in whole units. A count or a price for one means that the
/// figure found may not be the sum, so it cannot be read.
fn money(input: &Value) -> (Option<f64>, String) {
    const EACH: [&str; 8] =
        ["qty", "quantity", "count", "units", "seats", "unitprice", "unitamount", "priceperunit"];
    let mut counted = false;
    fields(input, &mut |key, _| {
        let plain: String = key.chars().filter(char::is_ascii_alphanumeric).collect();
        counted |= EACH.contains(&plain.as_str());
    });
    match approval::amount(input).filter(|_| !counted) {
        Some((number, currency, cents)) => {
            let number = number.parse::<f64>().ok().map(|n| if cents { n / 100.0 } else { n });
            (number, currency.unwrap_or_default())
        }
        None => (None, String::new()),
    }
}

/// Every named argument, at any depth, with its name in lower case.
fn fields(value: &Value, see: &mut impl FnMut(&str, &Value)) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| fields(item, see)),
        Value::Object(map) => {
            for (key, value) in map {
                see(&key.to_ascii_lowercase(), value);
                fields(value, see);
            }
        }
        _ => {}
    }
}

/// The percentage of a discount. `None` when the call names none, and `Some(None)` when what it names
/// cannot be read: two percentages, or a percentage beside a sum taken off.
fn percent(input: &Value) -> Option<Option<f64>> {
    let (mut found, mut sum) = (Vec::new(), false);
    fields(input, &mut |key, value| {
        let off = ["discount", "coupon", "rebate", "promo", "off"].iter().any(|word| key.contains(word));
        let number = value.as_f64().or_else(|| value.as_str()?.trim().trim_end_matches('%').parse().ok());
        if key.contains("percent") && !value.is_object() {
            // A percentage of something else, such as a tax, is not the discount.
            if off || ["percent", "percentage"].contains(&key) {
                found.push(number.filter(|n| *n >= 0.0));
            }
        } else if (off && !key.ends_with("id") || key == "amount") && number.is_some() {
            sum = true;
        }
    });
    match found[..] {
        [] => None,
        [one] => Some(one.filter(|_| !sum)),
        _ => Some(None),
    }
}

/// Every kind one call is, worked out from the tool's name and the arguments that will be sent.
fn kinds(name: &str, input: &Value) -> Vec<Ruled> {
    let mut said = approval::words(name);
    if let Some(path) = input["path"].as_str() {
        said.extend(approval::words(path));
    }
    let first = approval::words(name).into_iter().next().unwrap_or_default();
    if ["get", "list", "search", "read", "find", "fetch", "look", "check"].contains(&first.as_str())
        || input["method"].as_str().is_some_and(|method| ["GET", "HEAD"].contains(&method))
    {
        return Vec::new();
    }
    let has = |any: &[&str]| said.iter().any(|word| any.contains(&word.as_str()));
    let keys = serde_json::to_string(input).unwrap_or_default().to_ascii_lowercase();
    let effect = approval::effect(name, input);
    let mut found = Vec::new();
    if effect.pays {
        let (figure, unit) = money(input);
        let kind = if effect.verb.starts_with("Refund") { "refund" } else { "payment" };
        found.push(Ruled { kind, figure, unit });
    }
    let discounted = ["\"discount", "\"coupon", "_off\":", "percent_discount"].iter().any(|key| keys.contains(key));
    if has(&["discount", "discounts", "coupon", "coupons", "promo"]) || discounted {
        let (figure, unit) = match percent(input) {
            Some(figure) => (figure, "%".into()),
            None => money(input),
        };
        found.push(Ruled { kind: "discount", figure, unit });
    }
    if has(&["contract", "contracts", "agreement", "agreements", "nda", "esign", "signature", "envelope"]) {
        let (figure, unit) = money(input);
        found.push(Ruled { kind: "contract", figure, unit });
    }
    if has(&["publish", "post", "posts", "tweet", "tweets", "announce"]) && !has(&["draft", "drafts"]) {
        found.push(Ruled { kind: "publishing", figure: None, unit: String::new() });
    }
    found
}

/// Keeps on the run what the rules look at, for the call that is about to be asked about.
pub(crate) fn note(job: &mut Entry, tool: &Tool, input: &Value) {
    let found = if approval::app(tool) { kinds(&tool.spec.name, input) } else { Vec::new() };
    if found.is_empty() {
        job.remove("ruled");
        return;
    }
    // Whether a rule alone could ever let the agent make this call: not where every level asks anyway.
    let alone = tool.spec.risk == Risk::Write && !approval::effect(&tool.spec.name, input).always_asks();
    let found: Vec<Value> =
        found.iter().map(|r| json!({"of": r.kind, "figure": r.figure, "unit": r.unit, "alone": alone})).collect();
    job.set("ruled", found);
}

/// `None` when no rule is about any kind of this call: then it goes as it did before there were rules.
pub(crate) fn of_call(ctx: &Ctx, job: &Entry, tool: &Tool, input: &Value) -> Result<Option<Goes>> {
    if !approval::app(tool) || tool.spec.risk == Risk::Read {
        return Ok(None);
    }
    first(ctx, job, &kinds(&tool.spec.name, input))
}

/// The same for the call that waits on a card.
fn waiting(ctx: &Ctx, job: &Entry) -> Result<Option<Goes>> {
    if job.text("status") != "waiting" || job.text("wait") != "approval" || !job.has("modelCall") {
        return Ok(None);
    }
    let ruled: Vec<Ruled> = job
        .items("ruled")
        .iter()
        .filter_map(|item| {
            let kind = KINDS.iter().find(|known| item["of"] == known.0)?.0;
            let unit = item["unit"].as_str().unwrap_or("").to_string();
            Some(Ruled { kind, figure: item["figure"].as_f64(), unit })
        })
        .collect();
    first(ctx, job, &ruled)
}

fn first(ctx: &Ctx, job: &Entry, ruled: &[Ruled]) -> Result<Option<Goes>> {
    if ruled.is_empty() {
        return Ok(None);
    }
    let rules = ctx.all(RULE)?;
    // One call can be two kinds of thing, and the rules of each hold.
    let (mut free, mut own, mut named) = (false, None, Vec::new());
    for item in ruled {
        let mut about: Vec<&Entry> = rules.iter().filter(|rule| rule.text("of") == item.kind).collect();
        if !about.is_empty() {
            // The smallest limit first, and no limit last.
            about.sort_by(|a, b| {
                let limit = |rule: &Entry| rule.get("limit").as_f64().unwrap_or(f64::INFINITY);
                limit(a).total_cmp(&limit(b))
            });
            match route(ctx, job, item, &about)? {
                Routed::Free => free = true,
                Routed::Own(why) => own = Some(Goes::To { person: job.owner.clone(), why }),
                Routed::Named(person, why) => named.push((person, why)),
            }
        }
    }
    let Some((person, why)) = named.first().cloned() else {
        return Ok(own.or_else(|| free.then_some(Goes::Free)));
    };
    if named.iter().all(|other| other.0 == person) {
        return Ok(Some(Goes::To { person, why }));
    }
    let owner = owner_of(ctx)?;
    let why = format!("The rules for this name different people, so {} decides.", name_of(ctx, &owner));
    Ok(Some(Goes::To { person: owner, why }))
}

fn covers(rule: &Entry, item: &Ruled) -> bool {
    match rule.get("limit").as_f64() {
        None => true,
        Some(limit) => rule.text("unit") == item.unit && item.figure.is_some_and(|figure| figure <= limit),
    }
}

fn amount_words(limit: f64, unit: &str) -> String {
    match unit {
        "%" => format!("{limit}%"),
        "" => format!("{limit}"),
        unit => format!("{limit} {unit}"),
    }
}

fn name_of(ctx: &Ctx, address: &str) -> String {
    let found: rusqlite::Result<String> =
        ctx.db.query_row("SELECT name FROM accounts WHERE address=?", [address], |r| r.get(0));
    found.ok().filter(|name| !name.is_empty()).unwrap_or_else(|| address.into())
}

fn owner_of(ctx: &Ctx) -> Result<String> {
    let sql = "SELECT address FROM members WHERE workspace=? AND role='owner' ORDER BY rowid LIMIT 1";
    Ok(ctx.db.query_row(sql, [&ctx.wid], |r| r.get(0))?)
}

fn away(ctx: &Ctx, person: &str) -> Result<bool> {
    Ok(ctx.all(AWAY)?.iter().any(|item| item.text("person") == person && item.int("until") > now()))
}

/// A member who is here to decide.
fn here(ctx: &Ctx, person: &str) -> Result<bool> {
    Ok(!person.is_empty() && ctx.member(person)?.is_some() && !away(ctx, person)?)
}

/// Where the rules for one kind send a call.
enum Routed {
    Free,
    /// No rule names anybody for it, and the agent may not go ahead: the run's own person, as before.
    Own(String),
    Named(String, String),
}

fn route(ctx: &Ctx, job: &Entry, item: &Ruled, rules: &[&Entry]) -> Result<Routed> {
    let many = plural(item.kind);
    let mut covered = false;
    for rule in rules.iter().filter(|rule| covers(rule, item)) {
        covered = true;
        let up_to =
            rule.get("limit").as_f64().map(|limit| format!(" up to {}", amount_words(limit, rule.text("unit"))));
        let up_to = up_to.unwrap_or_default();
        if rule.has("agent") {
            // Only that agent, and only where it would not have asked anyway.
            let own = job.text("agent") == rule.text("agent") && job.text("permission") == "Just do it";
            if own && !PEOPLE_ONLY.contains(&item.kind) {
                return Ok(Routed::Free);
            }
            continue;
        }
        let person = rule.text("person");
        if here(ctx, person)? {
            let why = format!("A rule says {} decides {many}{up_to}.", name_of(ctx, person));
            return Ok(Routed::Named(person.into(), why));
        }
        let gone = format!("{} is away", name_of(ctx, person));
        let backup = rule.text("backup");
        if here(ctx, backup)? {
            let why = format!("{gone}, so {} steps in for {many}{up_to}.", name_of(ctx, backup));
            return Ok(Routed::Named(backup.into(), why));
        }
        let owner = owner_of(ctx)?;
        let why = format!("{gone} and nobody else can step in, so {} decides.", name_of(ctx, &owner));
        return Ok(Routed::Named(owner, why));
    }
    if covered {
        return Ok(Routed::Own(format!("The rules for {many} do not let this agent go ahead on its own.")));
    }
    let owner = owner_of(ctx)?;
    let size = match item.figure {
        Some(figure) => format!("{} is over every limit set for {many}", amount_words(figure, &item.unit)),
        None => format!("The size of this could not be read against the rules for {many}"),
    };
    let why = format!("{size}, so {} decides.", name_of(ctx, &owner));
    Ok(Routed::Named(owner, why))
}

/// Whether this call may go on with the yes it has. Asked again right before it is made.
pub(crate) fn cleared(ctx: &Ctx, job: &Entry, tool: &Tool, input: &Value, call: &str) -> Result<bool> {
    Ok(match of_call(ctx, job, tool, input)? {
        Some(Goes::To { person, .. }) => *job.get("cleared") == json!({"call": call, "by": person}),
        _ => true,
    })
}

/// The owner of a run says yes to its card: refused when a rule gives that to somebody else.
pub(crate) fn own_yes(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    if let Some(Goes::To { person, .. }) = waiting(ctx, job)? {
        let who = name_of(ctx, &person);
        require(person == ctx.actor, 403, &format!("{who} decides this. You can still say No."))?;
    }
    if job.has("modelCall") {
        let call = job.get("modelCall")["id"].clone();
        job.set("cleared", json!({"call": call, "by": ctx.actor}));
    }
    Ok(())
}

/// Whether a waiting card is for somebody other than the owner of the run.
pub(crate) fn given_away(ctx: &Ctx, job: &Entry) -> Result<bool> {
    Ok(matches!(waiting(ctx, job)?, Some(Goes::To { person, .. }) if person != job.owner))
}

/// Whether the waiting call of this run is this person's to weigh: their own run, or one a rule
/// gives them.
pub(crate) fn concerns(ctx: &Ctx, job: &Entry) -> Result<bool> {
    let waits = job.text("status") == "waiting" && job.text("wait") == "approval" && job.has("ruled");
    Ok(waits
        && (job.owner == ctx.actor
            || matches!(waiting(ctx, job)?, Some(Goes::To { ref person, .. }) if *person == ctx.actor)))
}

// ---- The card of the person who decides ----

/// Runs of other people that wait for this person, as cards of their own. Computed, so a card is
/// gone as soon as the run no longer waits or a rule changes.
fn notices(ctx: &Ctx, _: &[Entry]) -> Result<Vec<Entry>> {
    let sql = "SELECT id FROM entries WHERE workspace=?1 AND kind='job' AND owner<>?2 \
               AND json_extract(data,'$.status')='waiting' AND json_extract(data,'$.ruled') IS NOT NULL";
    let ids = ctx
        .db
        .prepare_cached(sql)?
        .query_map([&ctx.wid, &ctx.actor], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut found = Vec::new();
    for id in ids {
        let Some(job) = ctx.load(&id)? else { continue };
        let Some(Goes::To { person, why }) = waiting(ctx, &job)? else { continue };
        if person != ctx.actor {
            continue;
        }
        let proposal = job.get("proposal");
        let hidden = agent_tools::Locks::new(ctx.config).hidden(&job.owner, &job.data).is_some();
        // The chat behind a card is its owner's: the request and what was made there are shown only to
        // somebody who can open the run itself. Even then what the run wrote may quote what it read of its
        // owner's: notes, files, mail, apps or a signed-in page. What would be sent is shown either way.
        let private =
            hidden || browser_tools::private_material(&job) || job.has("sitesRead") || !ctx.visible(&job)?;
        let mut pieces = Vec::new();
        if !private {
            let sql = "SELECT id FROM entries WHERE workspace=?1 AND kind='artifact' \
                       AND json_extract(data,'$.job')=?2 ORDER BY rowid LIMIT 5";
            let made = ctx
                .db
                .prepare_cached(sql)?
                .query_map([&ctx.wid, &job.id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for piece in made {
                if let Some(piece) = ctx.load(&piece)?
                    && ctx.visible(&piece)?
                {
                    pieces.push(json!({"name": piece.text("name"), "text": clip(piece.text("text"), 4000)}));
                }
            }
        }
        let shown = |key: &str| if hidden { Value::Null } else { proposal[key].clone() };
        let data = json!({
            "job": job.id, "jobVersion": job.version, "agent": job.text("agent"), "agentName": job.text("agentName"),
            "from": name_of(ctx, &job.owner), "why": why, "hidden": hidden,
            "question": job.text("question"), "name": proposal["name"], "text": shown("text"), "view": shown("view"),
            "verb": proposal["verb"], "secret": proposal["secret"], "note": proposal["note"],
            "asked": if private { String::new() } else { clip(job.text("prompt"), 500) }, "pieces": pieces,
        });
        found.push(Entry {
            id: format!("decision-{}", job.id),
            workspace: ctx.wid.clone(),
            kind: "decision".into(),
            owner: ctx.actor.clone(),
            scope: "private".into(),
            created: job.created,
            updated: job.updated,
            // What was put off until tomorrow comes back at once when the run asks something new.
            version: job.version,
            data: data.as_object().cloned().unwrap_or_default(),
        });
    }
    Ok(found)
}

fn needs(_: &Ctx, entry: &Entry) -> Result<Option<String>> {
    Ok((entry.kind == "decision").then(|| format!("Decision · {}", entry.text("agentName"))))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    /// The run that waits.
    id: Line,
    version: i64,
    /// `approve` or `deny`.
    choice: Line,
}

/// The yes or no of the person a rule names, on somebody else's run.
fn answer(ctx: &Ctx, p: Answer) -> Result<Value> {
    let gone = || Error::new(404, "This request isn’t waiting for you.");
    let mut job = ctx.load(&p.id)?.filter(|job| job.kind == "job").ok_or_else(gone)?;
    let decides = matches!(waiting(ctx, &job)?, Some(Goes::To { ref person, .. }) if *person == ctx.actor);
    require(decides && job.owner != ctx.actor, 404, "This request isn’t waiting for you.")?;
    if job.version != p.version {
        return stale();
    }
    let owner = ctx.as_member(&job.owner)?;
    schedule_review::check_deadline(&job)?;
    let name = name_of(ctx, &ctx.actor);
    let yes = match &*p.choice {
        "approve" => true,
        "deny" => false,
        _ => return Err(Error::new(422, "Choose yes or no.")),
    };
    // Both sides keep a record of who decided.
    let to = job.get("modelCall")["to"].as_str().unwrap_or("").to_string();
    let act = Act {
        kind: if yes { "approval" } else { "refusal" },
        agent: job.text("agentName"),
        model: job.text("model"),
        destination: &to,
        arguments: Some(job.get("proposal")),
        decision: &p.choice,
        outcome: "Decided for a colleague under a rule",
        ..Act::default()
    };
    actions::add(ctx, &act)?;
    if yes {
        let locked = agent_tools::Locks::new(ctx.config).hidden(&job.owner, &job.data).is_some();
        valid(!locked, "What this would send is hidden from you, so you can only say no.")?;
        let call = job.get("modelCall")["id"].clone();
        job.set("cleared", json!({"call": call, "by": ctx.actor}));
        let respond = Respond {
            id: job.id.clone(),
            version: job.version,
            choice: "approve".into(),
            text: String::new(),
            name: String::new(),
        };
        jobs::step(&mut job, &format!("{name} decides this"), "");
        jobs::decide(&owner, &mut job, &respond)?;
        job.set("wait", "").set("status", "queued");
        owner.save(&mut job)?;
    } else {
        jobs::record(&owner, &job, "refusal", "deny")?;
        jobs::decided(&mut job, false);
        job.set("decision", "denied");
        approval::refused(&mut job, &format!("{name} said no"), "", "no");
        finish(&owner, &mut job, "denied", &format!("{name} said no. Nothing was done."))?;
    }
    Ok(Value::Null)
}

// ---- The rules ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    of: Line,
    #[serde(default)]
    limit: Option<f64>,
    #[serde(default)]
    unit: Text<0, 3>,
    #[serde(default)]
    person: Line,
    #[serde(default)]
    agent: Line,
    #[serde(default)]
    backup: Line,
}

/// Sets one rule. One with the same kind and limit is replaced.
fn set(ctx: &Ctx, p: Rule) -> Result<Value> {
    require(ctx.admin, 403, "Only an owner or an admin sets who decides.")?;
    let kind = KINDS.iter().find(|known| known.0 == &*p.of);
    let kind = kind.ok_or_else(|| Error::new(422, "Choose what the rule is about."))?.0;
    let unit = p.unit.to_ascii_uppercase();
    match p.limit {
        Some(limit) => {
            valid(limit.is_finite() && limit >= 0.0, "Give a limit of zero or more.")?;
            valid(kind != "publishing", "Publishing has no amount, so its rule has no limit.")?;
            let currency = unit.len() == 3 && unit.chars().all(|c| c.is_ascii_alphabetic());
            let percent = kind == "discount" && unit == "%";
            valid(currency || percent, "Name the currency of the limit, such as EUR.")?;
        }
        None => valid(unit.is_empty(), "A currency goes with a limit.")?,
    }
    valid(p.person.is_empty() != p.agent.is_empty(), "Choose one person or one agent.")?;
    if !p.person.is_empty() {
        valid(ctx.member(&p.person)?.is_some(), "Choose a person of this workspace.")?;
    }
    if !p.backup.is_empty() {
        let other = *p.backup != *p.person && ctx.member(&p.backup)?.is_some();
        valid(!p.person.is_empty() && other, "Choose another person to step in.")?;
    }
    if !p.agent.is_empty() {
        let agent = ctx.get(&p.agent, "agent")?;
        valid(!agent.has("archived"), "That agent is archived.")?;
        valid(!PEOPLE_ONLY.contains(&kind), &format!("A person decides {}, never an agent.", plural(kind)))?;
        let name = agent.text("name");
        let may = format!("{name} asks first, and a rule never allows more than that.");
        valid(agent.text("permission") == "Just do it", &may)?;
    }
    for old in ctx.all(RULE)? {
        if old.text("of") == kind && old.get("limit").as_f64() == p.limit && old.text("unit") == unit {
            ctx.delete(&old)?;
        }
    }
    let data = json!({"of": kind, "limit": p.limit, "unit": unit, "person": &*p.person, "agent": &*p.agent,
        "backup": &*p.backup});
    let rule = ctx.create(RULE, data, "workspace")?;
    record(ctx, &rule, "A rule about who decides was set")?;
    Ok(rule.view())
}

fn record(ctx: &Ctx, rule: &Entry, outcome: &str) -> Result<()> {
    let what = rule.view();
    let act = Act { kind: "setting", arguments: Some(&what), decision: "rule", outcome, ..Act::default() };
    actions::add(ctx, &act)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Remove {
    id: Line,
}

fn remove(ctx: &Ctx, p: Remove) -> Result<Value> {
    require(ctx.admin, 403, "Only an owner or an admin sets who decides.")?;
    let rule = ctx.get(&p.id, RULE)?;
    record(ctx, &rule, "A rule about who decides was removed")?;
    ctx.delete(&rule)?;
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Away {
    #[serde(default)]
    person: Line,
    /// When they are back. Zero for here now.
    until: i64,
}

fn set_away(ctx: &Ctx, p: Away) -> Result<Value> {
    let person = if p.person.is_empty() { ctx.actor.clone() } else { p.person.to_string() };
    require(person == ctx.actor || ctx.admin, 403, "You can only say this about yourself.")?;
    valid(ctx.member(&person)?.is_some(), "Choose a person of this workspace.")?;
    let what = json!({"person": person, "until": p.until});
    let act = Act {
        kind: "setting",
        arguments: Some(&what),
        decision: "away",
        outcome: "Who is away was set",
        ..Act::default()
    };
    actions::add(ctx, &act)?;
    for old in ctx.all(AWAY)? {
        if old.text("person") == person {
            ctx.delete(&old)?;
        }
    }
    if p.until > now() {
        ctx.create(AWAY, json!({"person": person, "until": p.until}), "workspace")?;
    }
    Ok(Value::Null)
}

/// Rules worth adding, from what this person decided. Nothing is added until they press the button.
fn proposed(ctx: &Ctx) -> Result<Vec<Value>> {
    let sql = "SELECT data FROM entries WHERE workspace=?1 AND kind='job' AND owner=?2 \
               AND json_extract(data,'$.ruled') IS NOT NULL";
    let runs = ctx
        .db
        .prepare_cached(sql)?
        .query_map([&ctx.wid, &ctx.actor], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let set = ctx.all(RULE)?;
    let mut found = Vec::new();
    for (kind, many) in KINDS {
        if set.iter().any(|rule| rule.text("of") == kind) {
            continue;
        }
        let (mut yes, mut no) = (Vec::new(), 0);
        for data in &runs {
            let data: Value = serde_json::from_str(data)?;
            for decision in data["decisions"].as_array().into_iter().flatten() {
                for item in decision["ruled"].as_array().into_iter().flatten().filter(|item| item["of"] == kind) {
                    if decision["yes"] == true {
                        yes.push((item["figure"].as_f64(), item["unit"].as_str().unwrap_or("").to_string()));
                    } else {
                        no += 1;
                    }
                }
            }
        }
        if yes.len() < OFTEN || no > 0 {
            continue;
        }
        // A limit only when every yes had a size in the same unit.
        let unit = yes[0].1.clone();
        let sized = !unit.is_empty() && yes.iter().all(|(figure, u)| figure.is_some() && *u == unit);
        if !sized && kind != "publishing" {
            continue;
        }
        let limit = sized.then(|| yes.iter().filter_map(|(figure, _)| *figure).fold(0.0, f64::max));
        let unit = if sized { unit } else { String::new() };
        let up_to = limit.map_or(String::new(), |limit| format!(" up to {}", amount_words(limit, &unit)));
        found.push(json!({"of": kind, "limit": limit, "unit": unit, "person": ctx.actor,
            "why": format!("You said yes to {} {many} and never no. Rule: you decide {many}{up_to}.", yes.len())}));
    }
    Ok(found)
}

/// Adds who decides to the owner's waiting cards, and the rules worth adding.
fn present(ctx: &Ctx, items: &mut Vec<Value>) -> Result<()> {
    for item in items.iter_mut() {
        let waits = item["kind"] == "job" && item["status"] == "waiting" && item["owner"] == ctx.actor.as_str();
        if !waits || item["ruled"].is_null() {
            continue;
        }
        let Some(job) = ctx.load(item["id"].as_str().unwrap_or(""))? else { continue };
        if let Some(Goes::To { person, why }) = waiting(ctx, &job)? {
            item["decider"] = json!({"person": person, "name": name_of(ctx, &person), "why": why});
        }
    }
    if ctx.admin {
        for (n, mut hint) in proposed(ctx)?.into_iter().enumerate() {
            hint["kind"] = "decisionHint".into();
            hint["id"] = format!("hint-{n}").into();
            items.push(hint);
        }
    }
    Ok(())
}

pub static MODULE: Module = Module {
    name: "authority",
    actions: &[
        Action { name: "decide.rule", run: |c, v| set(c, parse(v)?) },
        Action { name: "decide.remove", run: |c, v| remove(c, parse(v)?) },
        Action { name: "decide.away", run: |c, v| set_away(c, parse(v)?) },
        Action { name: "decision.answer", run: |c, v| answer(c, parse(v)?) },
    ],
    notices: Some(notices),
    needs: Some(needs),
    present: Some(present),
    ..Module::NONE
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_told_apart_by_its_name_and_what_it_sends() {
        let of = |name: &str, input: Value| {
            kinds(name, &input).iter().map(|r| (r.kind, r.figure, r.unit.clone())).collect::<Vec<_>>()
        };
        assert_eq!(
            of("shop__create_refund", json!({"amount": 700, "currency": "eur"})),
            [("refund", Some(700.0), "EUR".to_string())]
        );
        assert_eq!(of("shop__pay", json!({"amount_cents": 500, "currency": "usd"}))[0].1, Some(5.0));
        assert_eq!(of("shop__apply_discount", json!({"percent_off": 15}))[0], ("discount", Some(15.0), "%".into()));
        assert_eq!(of("shop__update_quote", json!({"discount": 15}))[0], ("discount", None, String::new()));
        assert_eq!(of("docs__send_contract", json!({"to": "a@x.example"}))[0].0, "contract");
        assert_eq!(of("chat__post_message", json!({"text": "Hello"}))[0].0, "publishing");
        assert!(of("shop__list_refunds", json!({})).is_empty());
        assert!(of("desk__create_issue", json!({"title": "A"})).is_empty());
    }

    #[test]
    fn a_size_that_could_be_something_else_cannot_be_read() {
        let figure = |name: &str, input: Value| (kinds(name, &input)[0].figure, kinds(name, &input)[0].unit.clone());
        // A tax is not the discount: the sum taken off is what counts, or it cannot be read.
        let tax = json!({"amount": 5000, "tax_percent": 5, "currency": "eur"});
        assert_eq!(figure("shop__apply_discount", tax), (Some(5000.0), "EUR".to_string()));
        for input in [
            json!({"discount_amount": 5000, "tax_percent": 5, "currency": "eur"}),
            json!({"discount_amount": 5000, "percent_off": 5, "currency": "eur"}),
            json!({"discount": {"percent": 5}, "coupon": 40}),
            json!({"percent_off": 5, "discount_percent": 50}),
        ] {
            assert_eq!(figure("shop__apply_discount", input.clone()).0, None, "{input}");
        }
        for input in [
            json!({"price": 10, "qty": 1000, "currency": "eur"}),
            json!({"amount": 10, "count": 1000, "currency": "eur"}),
            json!({"total": 10, "units": 1000, "currency": "eur"}),
            json!({"unit_price": 10, "amount": 10, "currency": "eur"}),
        ] {
            assert_eq!(figure("shop__pay", input.clone()).0, None, "{input}");
        }
    }
}
