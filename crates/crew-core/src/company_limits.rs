//! What the owner of a server limits for everybody: runs at once, runs per day, tokens per month,
//! for each person and all together, and one switch that stops all agents. A Mac on its own has no
//! limits and writes nothing here. Days and months are those of UTC.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use agent_engine::meter::Held;
use chrono::{DateTime, Datelike, NaiveDate};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::{self, Act};
use crate::module::Module;
use crate::{Config, Ctx, Result, Store, jobs, now, stale, valid};

pub static MODULE: Module = Module {
    name: "company_limits",
    migrations: &[("company_use", include_str!("../migrations/company_use.sql"))],
    ..Module::NONE
};

/// Why a run or a request ends while the switch is off.
pub const STOPPED: &str = "The owner of this server has stopped all agents.";

const NOBODYS: &str = "You are in no workspace on this server, so Mercury asks no model for you. Ask an admin of \
     a workspace to invite you.";

const DAY: i64 = 86_400_000;
/// Longer than the longest month, so that a row is never dropped while it still counts.
const KEPT: i64 = 62 * DAY;

/// Zero means no limit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    /// Goes up with every change, so that a page that shows old values cannot put them back.
    pub version: i64,
    pub stopped: bool,
    pub person_at_once: i64,
    pub all_at_once: i64,
    pub person_per_day: i64,
    pub all_per_day: i64,
    pub person_tokens: i64,
    pub all_tokens: i64,
    /// Bytes each person may keep on the server.
    pub person_room: i64,
}

fn server(config: &Config) -> bool {
    config.desk_person().is_none()
}

/// The limits in force. A desk has none.
pub fn read(db: &Connection, config: &Config) -> Result<Limits> {
    if !server(config) {
        return Ok(Limits::default());
    }
    let sql = "SELECT value FROM server_settings WHERE key='limits'";
    let saved: Option<String> = db.query_row(sql, [], |r| r.get(0)).optional()?;
    Ok(match saved {
        Some(saved) => serde_json::from_str(&saved)?,
        None => Limits::default(),
    })
}

fn day_start(at: i64) -> i64 {
    at - at.rem_euclid(DAY)
}

fn month_start(at: i64) -> i64 {
    let day = DateTime::from_timestamp_millis(at).map(|at| at.date_naive());
    let first = day.and_then(|day| NaiveDate::from_ymd_opt(day.year(), day.month(), 1));
    first.and_then(|day| day.and_hms_opt(0, 0, 0)).map_or(0, |at| at.and_utc().timestamp_millis())
}

/// The account behind an address, or an empty string.
fn account(db: &Connection, person: &str) -> Result<String> {
    let sql = "SELECT instance FROM accounts WHERE address=?";
    Ok(db.query_row(sql, [person], |r| r.get(0)).optional()?.unwrap_or_default())
}

/// Runs and tokens since `from`, of one account or of everybody.
fn since(db: &Connection, from: i64, account: Option<&str>) -> Result<(i64, i64)> {
    let sql = "SELECT COALESCE(SUM(runs),0), COALESCE(SUM(tokens),0) FROM model_use \
               WHERE at>=?1 AND (?2 IS NULL OR account=?2)";
    Ok(db.query_row(sql, params![from, account], |r| Ok((r.get(0)?, r.get(1)?)))?)
}

fn add(db: &Connection, person: Option<&str>, at: i64, runs: i64, tokens: i64) -> Result<()> {
    let account = match person {
        Some(person) => account(db, person)?,
        None => String::new(),
    };
    db.execute("DELETE FROM model_use WHERE at<?", [at - KEPT])?;
    db.execute("INSERT INTO model_use VALUES(?,?,?,?)", params![account, at, runs, tokens])?;
    Ok(())
}

/// Whether the company's models are for this person at all: they are in a workspace, or the server
/// is theirs.
fn belongs(db: &Connection, person: &str) -> Result<bool> {
    let sql = "SELECT EXISTS(SELECT 1 FROM members WHERE address=?1) OR EXISTS(SELECT 1 FROM server_settings s \
               JOIN accounts a ON a.instance=s.value WHERE s.key='owner' AND a.address=?1)";
    Ok(db.query_row(sql, [person], |r| r.get(0))?)
}

/// Why nothing may be asked of a model for `person` now. `under_way` is the tokens set aside for
/// requests that have not reported yet: everybody's, and this person's.
fn spent(
    db: &Connection,
    limits: &Limits,
    person: Option<&str>,
    at: i64,
    under_way: (i64, i64),
) -> Result<Option<String>> {
    if limits.stopped {
        return Ok(Some(STOPPED.into()));
    }
    if let Some(person) = person
        && !belongs(db, person)?
    {
        return Ok(Some(NOBODYS.into()));
    }
    let month = month_start(at);
    if limits.all_tokens > 0 {
        let used = since(db, month, None)?.1;
        if used >= limits.all_tokens {
            return Ok(Some("This server has used all of its tokens for this month.".into()));
        }
        if used.saturating_add(under_way.0) >= limits.all_tokens {
            let why = "Work that is still under way may use the rest of this server's tokens for this month. \
                       Try again when it has ended.";
            return Ok(Some(why.into()));
        }
    }
    if let Some(person) = person
        && limits.person_tokens > 0
    {
        let used = since(db, month, Some(&account(db, person)?))?.1;
        if used >= limits.person_tokens {
            return Ok(Some("You have used all of your tokens for this month on this server.".into()));
        }
        if used.saturating_add(under_way.1) >= limits.person_tokens {
            let why = "Work of yours that is still under way may use the rest of your tokens for this month. \
                       Try again when it has ended.";
            return Ok(Some(why.into()));
        }
    }
    Ok(None)
}

/// Whether a model may be asked nothing for `person` now, as the meter would answer. Work nobody waits
/// for is left until it may.
pub(crate) fn holds(db: &Connection, config: &Config, person: &str) -> Result<bool> {
    if !server(config) {
        return Ok(false);
    }
    // Let go of at once: the meter keeps it while it reads the database.
    let under_way = totals(&held(config), Some(person));
    Ok(spent(db, &read(db, config)?, Some(person), now(), under_way)?.is_some())
}

/// Why this run of `person` may not go ahead now. `fresh` is a run that has not started yet, which
/// is the only one that counts against the day.
pub(crate) fn refusal(db: &Connection, limits: &Limits, person: &str, fresh: bool) -> Result<Option<String>> {
    if limits.stopped {
        return Ok(Some(STOPPED.into()));
    }
    if !fresh {
        return Ok(None);
    }
    let today = day_start(now());
    if limits.all_per_day > 0 && since(db, today, None)?.0 >= limits.all_per_day {
        return Ok(Some("This server has started all of its runs for today.".into()));
    }
    if limits.person_per_day > 0 && since(db, today, Some(&account(db, person)?))?.0 >= limits.person_per_day {
        return Ok(Some("You have started all of your runs for today on this server.".into()));
    }
    Ok(None)
}

pub(crate) fn started(db: &Connection, config: &Config, person: &str) -> Result<()> {
    if server(config) { add(db, Some(person), now(), 1, 0) } else { Ok(()) }
}

/// What a page asks to change. What it leaves out stays as it is.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Change {
    /// The one the page showed. Only stopping all agents needs none: it can undo nobody's choice.
    pub version: Option<i64>,
    pub stopped: Option<bool>,
    pub person_at_once: Option<i64>,
    pub all_at_once: Option<i64>,
    pub person_per_day: Option<i64>,
    pub all_per_day: Option<i64>,
    pub person_tokens: Option<i64>,
    pub all_tokens: Option<i64>,
    pub person_room: Option<i64>,
}

pub fn change(db: &Connection, config: &Arc<Config>, actor: &str, asked: Change) -> Result<()> {
    let before = read(db, config)?;
    let numbers = [
        asked.person_at_once,
        asked.all_at_once,
        asked.person_per_day,
        asked.all_per_day,
        asked.person_tokens,
        asked.all_tokens,
        asked.person_room,
    ];
    let only_stops = asked.stopped == Some(true) && numbers.iter().all(Option::is_none);
    if asked.version != Some(before.version) && !only_stops {
        return stale();
    }
    crate::valid(asked.person_at_once.is_none_or(|n| n <= crate::queueing::LIMIT), "Each person can have 3 runs at once at most. Type 3 or less.")?;
    let chosen = Limits {
        version: before.version,
        stopped: asked.stopped.unwrap_or(before.stopped),
        person_at_once: asked.person_at_once.unwrap_or(before.person_at_once),
        all_at_once: asked.all_at_once.unwrap_or(before.all_at_once),
        person_per_day: asked.person_per_day.unwrap_or(before.person_per_day),
        all_per_day: asked.all_per_day.unwrap_or(before.all_per_day),
        person_tokens: asked.person_tokens.unwrap_or(before.person_tokens),
        all_tokens: asked.all_tokens.unwrap_or(before.all_tokens),
        person_room: asked.person_room.unwrap_or(before.person_room),
    };
    save(db, config, actor, chosen)
}

/// Saves what the owner chose and writes it down. Switching the agents off stops every run that is
/// queued or under way. One that waits for a person stays, and ends if that person says yes.
pub fn save(db: &Connection, config: &Arc<Config>, actor: &str, chosen: Limits) -> Result<()> {
    valid(server(config), "Only a server has limits.")?;
    let numbers = [
        chosen.person_at_once,
        chosen.all_at_once,
        chosen.person_per_day,
        chosen.all_per_day,
        chosen.person_tokens,
        chosen.all_tokens,
        chosen.person_room,
    ];
    valid(numbers.iter().all(|n| (0..=1_000_000_000_000).contains(n)), "Use whole numbers from 0 to a trillion.")?;
    let before = read(db, config)?;
    let mut chosen = Limits { version: before.version, ..chosen };
    if before == chosen {
        return Ok(());
    }
    chosen.version += 1;
    let outcome = match (before.stopped, chosen.stopped) {
        (false, true) => "Stopped all agents",
        (true, false) => "Let agents work again",
        _ => "Changed the limits",
    };
    let arguments = serde_json::to_value(chosen)?;
    let act = Act { kind: "setting", destination: "Limits of this server", outcome, decision: "by you",
        arguments: Some(&arguments), ..Act::default() };
    actions::append(db, actor, &act)?;
    let sql = "INSERT OR REPLACE INTO server_settings VALUES('limits',?)";
    db.execute(sql, [serde_json::to_string(&chosen)?])?;
    if chosen.stopped { stop_all(db, config) } else { Ok(()) }
}

fn stop_all(db: &Connection, config: &Arc<Config>) -> Result<()> {
    let sql = "SELECT e.id,e.owner,e.workspace FROM entries e \
               JOIN members m ON m.workspace=e.workspace AND m.address=e.owner \
               WHERE e.kind='job' AND json_extract(e.data,'$.status') IN ('queued','running')";
    let rows = db
        .prepare(sql)?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, owner, workspace) in rows {
        let ctx = Ctx::new(db, &workspace, &owner, config)?;
        // Stopping one run can already have taken another with it.
        if let Some(mut job) = ctx.load(&id)? {
            jobs::interrupt(&ctx, &mut job, STOPPED)?;
        }
    }
    Ok(())
}

/// The limits and what was used, for the owner's page.
pub fn report(db: &Connection, config: &Config) -> Result<Value> {
    let at = now();
    let (today, month) = (day_start(at), month_start(at));
    let sql = "SELECT a.address, a.name, a.instance FROM accounts a \
               WHERE EXISTS(SELECT 1 FROM model_use u WHERE u.account=a.instance AND u.at>=?) ORDER BY a.address";
    let used = db
        .prepare(sql)?
        .query_map([month], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut people = Vec::new();
    for (address, name, instance) in used {
        people.push(json!({"address": address, "name": name,
            "runsToday": since(db, today, Some(&instance))?.0,
            "tokensMonth": since(db, month, Some(&instance))?.1}));
    }
    let data = crate::headroom::folder_of(db);
    let sql = "SELECT address, name FROM accounts WHERE address NOT IN (?,?) ORDER BY address";
    let everybody = db
        .prepare(sql)?
        .query_map([crate::workspaces::LOCAL, crate::account_removal::DELETED], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut room = Vec::new();
    for (address, name) in everybody {
        let bytes = crate::headroom::used(db, data, &address)?;
        room.push(json!({"address": address, "name": name, "bytes": bytes}));
    }
    Ok(json!({"room": room, "limits": read(db, config)?, "runsToday": since(db, today, None)?.0,
        "tokensMonth": since(db, month, None)?.1, "people": people}))
}

/// Tokens set aside for requests that have not reported, by person. Held in memory: a request does
/// not outlive the server. It is part of [`Config`], so that the meter and [`holds`] see the same.
pub type UnderWay = Mutex<HashMap<Option<String>, i64>>;

fn held(config: &Config) -> MutexGuard<'_, HashMap<Option<String>, i64>> {
    config.under_way.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Everybody's tokens under way, and those of `person`.
fn totals(under_way: &HashMap<Option<String>, i64>, person: Option<&str>) -> (i64, i64) {
    let all = under_way.values().fold(0, |sum: i64, tokens| sum.saturating_add(*tokens));
    (all, under_way.get(&person.map(str::to_owned)).copied().unwrap_or(0))
}

/// What one request has set aside, given back when it is dropped.
struct Aside(Arc<Config>, Option<String>, i64);

impl Drop for Aside {
    fn drop(&mut self) {
        let mut under_way = held(&self.0);
        if let Some(tokens) = under_way.get_mut(&self.1) {
            *tokens = tokens.saturating_sub(self.2);
            if *tokens == 0 {
                under_way.remove(&self.1);
            }
        }
    }
}

/// Counts every request to the company's models, and refuses one that is over a limit.
pub struct Meter(Arc<Store>);

impl Meter {
    pub fn new(store: Arc<Store>) -> Self {
        Self(store)
    }
}

impl agent_engine::meter::Meter for Meter {
    fn allow(&self, person: Option<&str>, most: u64) -> std::result::Result<Held, String> {
        let person = person.map(str::to_owned);
        // Held until this request is set aside too, so that many at once cannot all find room.
        let mut under_way = held(&self.0.config);
        let set_aside = totals(&under_way, person.as_deref());
        let refused = self.0.read(|db| {
            spent(db, &read(db, &self.0.config)?, person.as_deref(), now(), set_aside)
        });
        match refused {
            Ok(None) => {
                let most = i64::try_from(most).unwrap_or(i64::MAX);
                let tokens = under_way.entry(person.clone()).or_default();
                *tokens = tokens.saturating_add(most);
                Ok(Box::new(Aside(self.0.config.clone(), person, most)))
            }
            Ok(Some(why)) => Err(why),
            Err(error) => {
                tracing::error!("limits: {error}");
                Err("Mercury could not check the limits, so nothing was sent.".into())
            }
        }
    }

    fn used(&self, person: Option<&str>, tokens: u64) {
        let tokens = i64::try_from(tokens).unwrap_or(i64::MAX);
        if let Err(error) = self.0.write(|db| add(db, person, now(), 0, tokens)) {
            tracing::error!("counting tokens: {error}");
        }
    }
}
