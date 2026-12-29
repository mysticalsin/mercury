//! Staying true: what a person decided about lines of their sources, lines that disagree or say the
//! same, lines that have become old, and the few "Still true?" questions of a day. Which of two
//! values is right is never decided here without the person. A decision names a line by a
//! fingerprint of its source and words, so it holds however often the source is read again.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ring::digest::{SHA256, digest};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::search::fold;

use crate::extract_claims;
use crate::fields::{Id, parse};
use crate::records::{self, Claim};
use crate::{Action, Config, Ctx, Entry, Module, Result, require, uid, valid};

const DAY: i64 = 86_400_000;
/// Questions one person gets in a day.
const A_DAY: i64 = 3;
/// A line that was asked about is left alone this long.
const REST: i64 = 30;
/// Pairs a list shows.
const PAIRS: usize = 10;

pub static MODULE: Module = Module {
    name: "staying",
    migrations: &[(
        "staying_true",
        "CREATE TABLE claim_verdicts (workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE, \
         person TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE, line TEXT NOT NULL, verdict TEXT NOT NULL, \
         other TEXT NOT NULL, store TEXT NOT NULL, source TEXT NOT NULL, at INTEGER NOT NULL, \
         PRIMARY KEY (workspace, person, line, verdict, other)); \
         CREATE TABLE claim_past (record TEXT, workspace TEXT NOT NULL, owner TEXT NOT NULL REFERENCES accounts \
         ON DELETE CASCADE, type TEXT NOT NULL, text TEXT NOT NULL, value TEXT NOT NULL, date TEXT NOT NULL, \
         speaker TEXT NOT NULL, says TEXT NOT NULL, store TEXT NOT NULL, source TEXT NOT NULL, start INTEGER NOT NULL, \
         \"end\" INTEGER NOT NULL, stated_on INTEGER NOT NULL, until INTEGER NOT NULL, by TEXT NOT NULL, kind TEXT, \
         name TEXT, key TEXT); \
         CREATE INDEX claim_past_source ON claim_past (store, source); \
         CREATE TABLE still_cards (id TEXT PRIMARY KEY, workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE, \
         person TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE, store TEXT NOT NULL, source TEXT NOT NULL, \
         line TEXT NOT NULL, other_store TEXT NOT NULL, other_source TEXT NOT NULL, other TEXT NOT NULL, \
         day INTEGER NOT NULL, asked INTEGER NOT NULL, answered INTEGER NOT NULL); \
         CREATE TABLE still_days (workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE, \
         person TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE, day INTEGER NOT NULL, \
         PRIMARY KEY (workspace, person));",
    )],
    actions: &[
        Action { name: "claims.choose", run: |c, v| choose(c, parse(v)?) },
        Action { name: "claims.join", run: |c, v| join(c, parse(v)?) },
        Action { name: "claims.restore", run: |c, v| restore(c, parse(v)?) },
        Action { name: "still.answer", run: |c, v| answer(c, parse(v)?) },
    ],
    tick: Some(tick),
    needs: Some(needs),
    notices: Some(notices),
    ..Module::NONE
};

/// Names a line by where it stands and what it says.
pub(crate) fn line_key(store: &str, source: &str, text: &str) -> String {
    let words = fold(text);
    let words: Vec<&str> = words.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let sum = digest(&SHA256, format!("{store}\n{source}\n{}", words.join(" ")).as_bytes());
    sum.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// Puts what the reader decided, up to `until`, onto the lines they are shown.
pub(crate) fn apply(ctx: &Ctx, claims: &mut [Claim], until: i64) -> Result<()> {
    let mut statement = ctx.db.prepare_cached(
        "SELECT line,verdict,other,at FROM claim_verdicts WHERE workspace=? AND person=? AND at<=? ORDER BY at",
    )?;
    let rows = statement
        .query_map(params![ctx.wid, ctx.actor, until], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.is_empty() {
        return Ok(());
    }
    let mut at: HashMap<String, Vec<usize>> = HashMap::new();
    for (n, claim) in claims.iter().enumerate() {
        at.entry(claim.line.clone()).or_default().push(n);
    }
    for (line, verdict, other, when) in rows {
        let Some(mine) = at.get(&line) else { continue };
        let theirs = at.get(&other).and_then(|found| found.first()).copied();
        match verdict.as_str() {
            "confirmed" => mine.iter().for_each(|n| claims[*n].confirmed_on = when),
            "replaced" => {
                let by = theirs.map(|n| claims[n].text.clone()).unwrap_or_default();
                for n in mine {
                    claims[*n].state = "replaced".into();
                    claims[*n].replaced_by = Some(by.clone());
                }
            }
            // Joined only while the line it was joined into can be read.
            "same" if theirs.is_some() => {
                let from = &claims[mine[0]];
                let also = (from.store.clone(), from.source.clone(), from.title.clone());
                mine.iter().for_each(|n| claims[*n].state = "joined".into());
                for n in &at[&other] {
                    claims[*n].also.push(also.clone());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Whether what was said may have changed: prices, dates and roles get old.
pub(crate) fn old(claim: &Claim, now: i64) -> bool {
    let days = match claim.kind.as_str() {
        "amount" | "date" => 180,
        "role" => 365,
        _ => return false,
    };
    now - claim.confirmed_on > days * DAY
}

/// One claim for every line in use: a line that gives a role stands for its role.
fn lines(claims: &[Claim]) -> Vec<&Claim> {
    let mut found: Vec<&Claim> = Vec::new();
    let mut at: HashMap<&str, usize> = HashMap::new();
    for claim in claims.iter().filter(|c| c.state == "kept" && c.says.is_empty()) {
        match at.get(claim.line.as_str()) {
            Some(n) if claim.kind == "role" => found[*n] = claim,
            Some(_) => {}
            None => {
                at.insert(&claim.line, found.len());
                found.push(claim);
            }
        }
    }
    found
}

/// The pairs the reader has said are both right, or are not the same.
fn apart(ctx: &Ctx) -> Result<HashSet<(String, String)>> {
    let mut statement =
        ctx.db.prepare_cached("SELECT line,other FROM claim_verdicts WHERE workspace=? AND person=? AND verdict='apart'")?;
    let rows = statement.query_map(params![ctx.wid, ctx.actor], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let pairs = rows.collect::<rusqlite::Result<Vec<(String, String)>>>()?;
    Ok(pairs.into_iter().flat_map(|(a, b)| [(a.clone(), b.clone()), (b, a)]).collect())
}

type Pair<'a> = (&'a Claim, &'a Claim);
/// What lines speak of and the kinds of their values.
type About = (String, Vec<String>);

/// Lines of two sources that speak of the same thing and give it another value.
pub(crate) fn disagreements<'a>(ctx: &Ctx, claims: &'a [Claim]) -> Result<Vec<Pair<'a>>> {
    let apart = apart(ctx)?;
    let mut seen: HashMap<About, Vec<(&Claim, Vec<String>)>> = HashMap::new();
    let mut out = Vec::new();
    for claim in lines(claims) {
        let role = if claim.kind == "role" { claim.value.as_str() } else { "" };
        let (about, values) = extract_claims::frame(&claim.text, role);
        // A line of one word says too little to be sure that two speak of the same.
        if values.is_empty() || about.split(' ').count() < 2 {
            continue;
        }
        let kinds = values.iter().map(|v| v.split(':').next().unwrap_or("").to_string()).collect();
        let group = seen.entry((about, kinds)).or_default();
        for (other, theirs) in group.iter() {
            if out.len() < PAIRS
                && other.source != claim.source
                && theirs != &values
                && !apart.contains(&(other.line.clone(), claim.line.clone()))
            {
                out.push((*other, claim));
            }
        }
        group.push((claim, values));
    }
    Ok(out)
}

/// The same words about the same thing in two sources.
pub(crate) fn twice<'a>(ctx: &Ctx, claims: &'a [Claim]) -> Result<Vec<Pair<'a>>> {
    let apart = apart(ctx)?;
    let mut first: HashMap<String, &Claim> = HashMap::new();
    let mut out = Vec::new();
    for claim in lines(claims) {
        let words = line_key("", "", &claim.text);
        match first.get(&words) {
            Some(other) if other.source != claim.source => {
                if out.len() < PAIRS && !apart.contains(&(other.line.clone(), claim.line.clone())) {
                    out.push((*other, claim));
                }
            }
            Some(_) => {}
            None => {
                first.insert(words, claim);
            }
        }
    }
    Ok(out)
}

fn decide(ctx: &Ctx, claim: &Claim, verdict: &str, other: &str) -> Result<()> {
    ctx.db.prepare_cached("INSERT OR REPLACE INTO claim_verdicts VALUES(?,?,?,?,?,?,?,?)")?.execute(params![
        ctx.wid, ctx.actor, claim.line, verdict, other, claim.store, claim.source, crate::now()
    ])?;
    Ok(())
}

/// A question about a line that was just decided is not asked any more.
fn settle(ctx: &Ctx, line: &str) -> Result<()> {
    ctx.db.execute(
        "UPDATE still_cards SET answered=1 WHERE workspace=?1 AND person=?2 AND (line=?3 OR other=?3)",
        params![ctx.wid, ctx.actor, line],
    )?;
    ctx.touch()
}

fn two<'a>(claims: &'a [Claim], a: &str, b: &str) -> Result<Pair<'a>> {
    let find = |id: &str| claims.iter().find(|c| c.id == id && c.state == "kept");
    let found = find(a).zip(find(b)).filter(|(a, b)| a.line != b.line);
    found.ok_or_else(|| crate::Error::new(409, "One of these lines has changed. Look again."))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choose {
    a: Id,
    b: Id,
    /// `a` or `b` is the one that is right, or `both` are.
    choice: String,
}

fn choose(ctx: &Ctx, p: Choose) -> Result<Value> {
    let claims = records::visible(ctx)?;
    let (a, b) = two(&claims, &p.a, &p.b)?;
    match p.choice.as_str() {
        "a" => decide(ctx, b, "replaced", &a.line)?,
        "b" => decide(ctx, a, "replaced", &b.line)?,
        "both" => decide(ctx, a, "apart", &b.line)?,
        _ => valid(false, "Choose one of the two, or say that both are right.")?,
    }
    // The one that was chosen was just looked at by the person.
    match p.choice.as_str() {
        "a" => decide(ctx, a, "confirmed", "")?,
        "b" => decide(ctx, b, "confirmed", "")?,
        _ => {}
    }
    settle(ctx, &a.line)?;
    settle(ctx, &b.line)?;
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Restore {
    id: Id,
}

/// Takes back a "No", or the choice against a line.
fn restore(ctx: &Ctx, p: Restore) -> Result<Value> {
    let claims = records::visible(ctx)?;
    let line = claims.iter().find(|c| c.id == *p.id && c.state == "replaced").map(|c| &c.line);
    let line = line.ok_or_else(|| crate::Error::new(409, "This line has changed. Look again."))?;
    ctx.db.execute(
        "DELETE FROM claim_verdicts WHERE workspace=? AND person=? AND line=? AND verdict='replaced'",
        params![ctx.wid, ctx.actor, line],
    )?;
    ctx.touch()?;
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Join {
    a: Id,
    b: Id,
    /// False says that they are not the same, and ends the offer.
    same: bool,
}

/// Joining is the reader's way of seeing: both sources stay, and the line names both.
fn join(ctx: &Ctx, p: Join) -> Result<Value> {
    let claims = records::visible(ctx)?;
    let (a, b) = two(&claims, &p.a, &p.b)?;
    if p.same {
        decide(ctx, b, "same", &a.line)?;
    } else {
        decide(ctx, a, "apart", &b.line)?;
    }
    ctx.touch()?;
    Ok(Value::Null)
}

/// A line a card names, as it stands now: its words, the title of its source and when it was said.
/// Nothing once the source changed, was locked or may no longer be read.
fn standing(ctx: &Ctx, store: &str, source: &str, line: &str) -> Result<Option<(String, String, i64)>> {
    let (title, version) = match store {
        "knowledge" => {
            let item = ctx.load(source)?.filter(|item| item.text("state") == "approved");
            let Some(item) = item else { return Ok(None) };
            if !ctx.visible(&item)? {
                return Ok(None);
            }
            (item.text("title").to_string(), item.version.to_string())
        }
        _ => {
            let Some(vault) = ctx.config.notes_of(&ctx.actor).map(|vault| vault.for_assistants()) else { return Ok(None) };
            let found = match store {
                "note" => vault.note(source).ok().filter(|n| !n.locked).map(|n| (n.title, n.version)),
                _ => vault.meeting(source).ok().map(|m| (m.title, m.version)),
            };
            let Some(found) = found else { return Ok(None) };
            found
        }
    };
    let mut statement = ctx.db.prepare_cached(
        "SELECT text,stated_on FROM claims WHERE store=? AND source=? AND source_version=? AND (workspace=? OR owner=?)",
    )?;
    let mut rows = statement.query(params![store, source, version, ctx.wid, ctx.actor])?;
    while let Some(row) = rows.next()? {
        let (text, said): (String, i64) = (row.get(0)?, row.get(1)?);
        if line_key(store, source, &text) == line {
            return Ok(Some((text, title, said)));
        }
    }
    Ok(None)
}

struct Card {
    id: String,
    store: String,
    source: String,
    line: String,
    other_store: String,
    other_source: String,
    other: String,
    asked: i64,
}

fn open_cards(ctx: &Ctx, only: Option<&str>) -> Result<Vec<Card>> {
    let mut statement = ctx.db.prepare_cached(
        "SELECT id,store,source,line,other_store,other_source,other,asked FROM still_cards \
         WHERE workspace=?1 AND person=?2 AND answered=0 AND (?3 IS NULL OR id=?3)",
    )?;
    let rows = statement.query_map(params![ctx.wid, ctx.actor, only], |r| {
        Ok(Card {
            id: r.get(0)?,
            store: r.get(1)?,
            source: r.get(2)?,
            line: r.get(3)?,
            other_store: r.get(4)?,
            other_source: r.get(5)?,
            other: r.get(6)?,
            asked: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The open questions of this member, as cards for Needs you.
fn notices(ctx: &Ctx, _: &[Entry]) -> Result<Vec<Entry>> {
    let mut cards = Vec::new();
    for card in open_cards(ctx, None)? {
        let Some((text, title, said)) = standing(ctx, &card.store, &card.source, &card.line)? else { continue };
        let mut data = json!({"title": text, "store": card.store, "source": card.source, "from": title, "said": said,
            "about": "still"});
        if !card.other.is_empty() {
            let Some((text, title, said)) = standing(ctx, &card.other_store, &card.other_source, &card.other)? else {
                continue;
            };
            data["about"] = "disagree".into();
            data["other"] = json!({"title": text, "store": card.other_store, "source": card.other_source,
                "from": title, "said": said});
        }
        cards.push(Entry {
            id: card.id,
            workspace: ctx.wid.clone(),
            kind: "stillTrue".into(),
            owner: ctx.actor.clone(),
            scope: "private".into(),
            created: card.asked,
            updated: card.asked,
            version: 1,
            data: data.as_object().cloned().unwrap_or_default(),
        });
    }
    Ok(cards)
}

fn needs(ctx: &Ctx, entry: &Entry) -> Result<Option<String>> {
    let mine = entry.kind == "stillTrue" && entry.owner == ctx.actor;
    let label = if entry.text("about") == "disagree" { "These two disagree" } else { "Still true?" };
    Ok(mine.then(|| label.to_string()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    id: Id,
    /// `yes`, `no` or `later` for one line; `a`, `b` or `both` for two that disagree.
    choice: String,
}

fn answer(ctx: &Ctx, p: Answer) -> Result<Value> {
    let gone = || crate::Error::new(409, "This was already answered, or its source changed.");
    let card = open_cards(ctx, Some(&p.id))?.into_iter().next().ok_or_else(gone)?;
    require(standing(ctx, &card.store, &card.source, &card.line)?.is_some(), 409, "Its source has changed.")?;
    let record = |line: &str, store: &str, source: &str, verdict: &str, other: &str| -> Result<()> {
        ctx.db.prepare_cached("INSERT OR REPLACE INTO claim_verdicts VALUES(?,?,?,?,?,?,?,?)")?.execute(params![
            ctx.wid, ctx.actor, line, verdict, other, store, source, crate::now()
        ])?;
        Ok(())
    };
    let first = (card.line.as_str(), card.store.as_str(), card.source.as_str());
    let second = (card.other.as_str(), card.other_store.as_str(), card.other_source.as_str());
    let pick = |right: (&str, &str, &str), wrong: (&str, &str, &str)| -> Result<()> {
        record(wrong.0, wrong.1, wrong.2, "replaced", right.0)?;
        record(right.0, right.1, right.2, "confirmed", "")
    };
    match (card.other.is_empty(), p.choice.as_str()) {
        (true, "yes") => record(first.0, first.1, first.2, "confirmed", "")?,
        (true, "no") => record(first.0, first.1, first.2, "replaced", "")?,
        (true, "later") => {}
        (false, "a") => pick(first, second)?,
        (false, "b") => pick(second, first)?,
        (false, "both") => record(first.0, first.1, first.2, "apart", second.0)?,
        _ => valid(false, "Choose one of the answers shown.")?,
    }
    ctx.db.execute("UPDATE still_cards SET answered=1 WHERE id=?", [&*p.id])?;
    ctx.touch()?;
    Ok(Value::Null)
}

/// Once a day for each member: what disagrees comes first, then what has become old.
fn tick(db: &Connection, config: &Arc<Config>, now: i64) -> Result<()> {
    let day = now / DAY;
    let due: Option<(String, String)> = db
        .prepare_cached(
            "SELECT m.workspace,m.address FROM members m JOIN accounts a ON a.address=m.address \
             LEFT JOIN still_days d ON d.workspace=m.workspace AND d.person=m.address \
             WHERE (d.day IS NULL OR d.day<?) \
             AND EXISTS (SELECT 1 FROM claims c WHERE c.workspace=m.workspace OR c.owner=m.address) LIMIT 1",
        )?
        .query_row([day], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let Some((workspace, person)) = due else { return Ok(()) };
    // Claims that are still being read are not judged yet.
    let read: bool = db.query_row("SELECT changed=read FROM record_marks", [], |r| r.get(0))?;
    if !read {
        return Ok(());
    }
    db.execute("INSERT OR REPLACE INTO still_days VALUES(?,?,?)", params![workspace, person, day])?;
    let asked: i64 =
        db.query_row("SELECT count(*) FROM still_cards WHERE person=? AND day=?", params![person, day], |r| r.get(0))?;
    if asked >= A_DAY {
        return Ok(());
    }
    let ctx = Ctx::new(db, &workspace, &person, config)?;
    let claims = records::visible(&ctx)?;
    let resting: HashSet<String> = db
        .prepare_cached(
            "SELECT line FROM still_cards WHERE workspace=?1 AND person=?2 AND (day>?3 OR answered=0) \
             UNION SELECT other FROM still_cards WHERE workspace=?1 AND person=?2 AND (day>?3 OR answered=0)",
        )?
        .query_map(params![workspace, person, day - REST], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut wanted: Vec<(&Claim, Option<&Claim>)> =
        disagreements(&ctx, &claims)?.into_iter().map(|(a, b)| (a, Some(b))).collect();
    let mut stale: Vec<&Claim> = lines(&claims).into_iter().filter(|c| old(c, now)).collect();
    stale.sort_by_key(|c| c.confirmed_on);
    wanted.extend(stale.into_iter().map(|c| (c, None)));
    let mut named = resting;
    let mut left = A_DAY - asked;
    for (a, b) in wanted {
        if left == 0 {
            break;
        }
        if named.contains(&a.line) || b.is_some_and(|b| named.contains(&b.line)) {
            continue;
        }
        named.insert(a.line.clone());
        named.extend(b.map(|b| b.line.clone()));
        let part = |pick: fn(&Claim) -> &String| b.map_or(String::new(), |b| pick(b).clone());
        db.execute(
            "INSERT INTO still_cards VALUES(?,?,?,?,?,?,?,?,?,?,?,0)",
            params![uid(), workspace, person, a.store, a.source, a.line, part(|c| &c.store), part(|c| &c.source),
                part(|c| &c.line), day, now],
        )?;
        left -= 1;
    }
    if left < A_DAY - asked {
        db.execute("UPDATE workspaces SET revision=revision+1 WHERE id=?", [&workspace])?;
    }
    Ok(())
}
