//! Compares account headlines with older notes, a few per viewer and day. The queue stores only
//! identities and versions; delivery and confirmation both recompute from current, visible records.
//! No suggestion is agent knowledge.

use std::collections::HashMap;
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, json};

use crate::brain::can_manage;
use crate::entry::clip;
use crate::fields::{Id, parse};
use crate::headlines::{self, Difference, Fact};
use crate::{Action, Config, Ctx, Entry, Error, Module, Result, require, uid, valid};

pub const DAY: i64 = 86_400_000;
const WEEK: i64 = 7 * DAY;
/// Questions one person gets in a day.
const LIMIT: usize = 3;
/// Two questions never come closer together than this.
const APART: i64 = 2 * 3_600_000;

type Companies = HashMap<String, (String, HashMap<&'static str, Fact>)>;

#[derive(Default)]
struct Facts<'a> {
    /// Approved personal or shared memories that may be out of date.
    memory: Vec<&'a Entry>,
    accounts: HashMap<&'a str, &'a Entry>,
    index: Companies,
}

fn collect(entries: &[Entry]) -> Facts<'_> {
    let sources: HashMap<&str, &Entry> = entries
        .iter()
        .filter(|o| o.kind == "source" && o.has("enabled"))
        .map(|o| (o.id.as_str(), o))
        .collect();
    let mut people: HashMap<String, Option<&Entry>> = HashMap::new();
    let mut facts = Facts::default();
    for item in entries.iter().filter(|o| o.kind == "knowledge") {
        if item.text("state") != "approved" || item.has("room") {
            continue;
        }
        let source = sources.get(item.text("source"));
        let Some(source) = source.filter(|s| s.scope == item.scope && s.text("agent") == item.text("agent")) else {
            continue;
        };
        if item.text("area") == "Customers" && item.text("slot") == "Accounts" {
            if item.scope == "workspace" && !item.has("agent") {
                let name = item.text("title").trim().to_lowercase();
                people.entry(name).and_modify(|known| *known = None).or_insert(Some(item));
            }
        } else if matches!(source.text("type"), "Memory" | "Imported") && item.text("area") != "People" {
            facts.memory.push(item);
        }
    }
    for (name, account) in people {
        let Some(account) = account.filter(|_| !name.is_empty()) else { continue };
        let fields = headlines::account_fields(account.text("text"));
        if !fields.is_empty() {
            facts.accounts.insert(&account.id, account);
            facts.index.insert(name, (account.id.clone(), fields));
        }
    }
    facts
}

/// The account that is newer than the note and contradicts it in exactly one place.
fn compare<'a>(note: &Entry, facts: &Facts<'a>) -> Option<(&'a Entry, Difference)> {
    let (id, difference) = headlines::compare(note.text("text"), &facts.index)?;
    let account = *facts.accounts.get(id.as_str())?;
    (account.updated > note.updated).then_some((account, difference))
}

fn process(db: &Connection, workspace: &str, stamp: i64) -> Result<()> {
    let read = "SELECT id,workspace,kind,owner,scope,data,created,updated,version FROM entries WHERE workspace=? \
                AND kind IN ('source','knowledge') AND scope!='room' \
                AND (kind='source' OR json_extract(data,'$.state')='approved') ORDER BY updated DESC";
    let mut statement = db.prepare_cached(read)?;
    let mut rows = statement.query([workspace])?;
    let mut entries = Vec::new();
    while let Some(r) = rows.next()? {
        entries.push(Entry {
            id: r.get(0)?,
            workspace: r.get(1)?,
            kind: r.get(2)?,
            owner: r.get(3)?,
            scope: r.get(4)?,
            data: serde_json::from_str::<Map<_, _>>(&r.get::<_, String>(5)?)?,
            created: r.get(6)?,
            updated: r.get(7)?,
            version: r.get(8)?,
        });
    }
    let facts = collect(&entries);
    if facts.accounts.is_empty() || facts.memory.is_empty() {
        return Ok(());
    }
    let roles: HashMap<String, String> = db
        .prepare_cached("SELECT address,role FROM members WHERE workspace=?")?
        .query_map([workspace], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let managers: Vec<&str> =
        roles.iter().filter(|(_, role)| matches!(role.as_str(), "owner" | "admin")).map(|(a, _)| a.as_str()).collect();
    // How many each person got in the last day, and when the first of them arrived.
    let mut counts: HashMap<String, (usize, i64)> = db
        .prepare_cached(
            "SELECT actor,count(*),min(opened) FROM note_checks WHERE workspace=? AND opened>? GROUP BY actor",
        )?
        .query_map(params![workspace, stamp - DAY], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
        .collect::<rusqlite::Result<_>>()?;
    let mut latest: HashMap<String, i64> = db
        .prepare_cached("SELECT actor,max(opened) FROM note_checks WHERE workspace=? GROUP BY actor")?
        .query_map([workspace], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let (mut changed, mut resume) = (false, None::<i64>);
    for note in &facts.memory {
        let Some((account, _)) = compare(note, &facts) else { continue };
        let users = if note.scope == "workspace" { managers.clone() } else { vec![note.owner.as_str()] };
        for user in users.into_iter().filter(|user| roles.contains_key(*user)) {
            let seen = db
                .prepare_cached(
                    "SELECT 1 FROM note_checks WHERE workspace=? AND actor=? AND note=? AND note_version=? \
                     AND account=? AND account_version=?",
                )?
                .exists(params![workspace, user, note.id, note.version, account.id, account.version])?;
            if seen {
                continue;
            }
            let budget = counts.entry(user.into()).or_insert((0, stamp));
            let spaced = latest.get(user).map_or(0, |at| at + APART);
            if budget.0 >= LIMIT || spaced > stamp {
                let deadline = if budget.0 >= LIMIT { spaced.max(budget.1 + DAY) } else { spaced };
                resume = Some(resume.map_or(deadline, |known| known.min(deadline)));
                continue;
            }
            db.execute(
                "INSERT INTO note_checks(id,workspace,actor,note,note_version,account,account_version,opened) \
                 VALUES(?,?,?,?,?,?,?,?)",
                params![uid(), workspace, user, note.id, note.version, account.id, account.version, stamp],
            )?;
            budget.0 += 1;
            latest.insert(user.into(), stamp);
            changed = true;
        }
    }
    if let Some(deadline) = resume {
        db.execute("INSERT INTO comparison_queue VALUES(?,?)", params![workspace, deadline])?;
    }
    if changed {
        db.execute("UPDATE workspaces SET revision=revision+1 WHERE id=?", [workspace])?;
    }
    Ok(())
}

/// Looks at one changed workspace.
pub fn tick(db: &Connection, _: &Arc<Config>, stamp: i64) -> Result<()> {
    let due: Option<String> = db
        .prepare_cached("SELECT workspace FROM comparison_queue WHERE deadline<=? ORDER BY deadline,rowid LIMIT 1")?
        .query_row([stamp], |r| r.get(0))
        .optional()?;
    let Some(workspace) = due else { return Ok(()) };
    db.execute("DELETE FROM comparison_queue WHERE workspace=?", [&workspace])?;
    db.execute(
        "DELETE FROM note_checks WHERE workspace=? AND opened<=? AND (note IS NULL OR account IS NULL)",
        params![workspace, stamp - WEEK],
    )?;
    process(db, &workspace, stamp)
}

/// The open checks of this member, as cards for Needs you.
fn notices(ctx: &Ctx, entries: &[Entry]) -> Result<Vec<Entry>> {
    let rows: Vec<(String, String, String, i64)> = ctx
        .db
        .prepare_cached(
            "SELECT c.id,c.note,c.account,c.opened FROM note_checks c \
             JOIN entries n ON n.id=c.note AND n.version=c.note_version \
             JOIN entries a ON a.id=c.account AND a.version=c.account_version \
             WHERE c.workspace=? AND actor=? AND decision IS NULL ORDER BY c.opened DESC",
        )?
        .query_map([&ctx.wid, &ctx.actor], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let facts = collect(entries);
    let lead = entries.iter().find(|a| a.kind == "agent" && a.has("lead") && a.owner == ctx.actor);
    let mut cards = Vec::new();
    for (id, note_id, account_id, opened) in rows {
        let Some(note) = facts.memory.iter().find(|n| n.id == note_id) else { continue };
        if !can_manage(ctx, note) {
            continue;
        }
        let Some((account, difference)) = compare(note, &facts).filter(|(a, _)| a.id == account_id) else {
            continue;
        };
        let agent = if note.has("agent") { note.text("agent") } else { lead.map_or("", |a| &a.id) };
        let corrected = if note.owner == ctx.actor { difference.corrected.as_str() } else { "" };
        let data = json!({"agent": agent, "note": note.id, "account": account.id, "field": difference.field,
            "previous": difference.old, "current": difference.new, "sentence": difference.line,
            "corrected": corrected});
        cards.push(Entry {
            id,
            workspace: ctx.wid.clone(),
            kind: "noteCheck".into(),
            owner: ctx.actor.clone(),
            scope: "private".into(),
            created: opened,
            updated: opened,
            version: 1,
            data: data.as_object().cloned().unwrap_or_default(),
        });
    }
    Ok(cards)
}

fn needs(ctx: &Ctx, entry: &Entry) -> Result<Option<String>> {
    let mine = entry.kind == "noteCheck" && entry.owner == ctx.actor;
    Ok(mine.then(|| "Check a note".to_string()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Choice {
    Update,
    Discard,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Decide {
    id: Id,
    choice: Choice,
}

/// Note, note version, account, account version and the decision already taken.
type Record = (Option<String>, i64, Option<String>, i64, Option<String>);

fn decide(ctx: &Ctx, p: Decide) -> Result<Entry> {
    let record: Option<Record> = ctx
        .db
        .prepare_cached(
            "SELECT note,note_version,account,account_version,decision FROM note_checks \
             WHERE id=? AND workspace=? AND actor=?",
        )?
        .query_row(params![&*p.id, ctx.wid, ctx.actor], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .optional()?;
    let Some((note, note_version, account, account_version, decision)) = record else {
        return Err(Error::new(404, "This check is unavailable."));
    };
    require(decision.is_none(), 409, "This check has already been answered.")?;
    let mut item = ctx.at(note.as_deref().unwrap_or(""), "knowledge", note_version)?;
    crate::allow(can_manage(ctx, &item))?;
    let account = ctx.at(account.as_deref().unwrap_or(""), "knowledge", account_version)?;
    let entries = ctx.everything()?;
    let facts = collect(&entries);
    // A disabled source or a new duplicate account need not change the note's version.
    let found = compare(&item, &facts).filter(|(current, _)| current.id == account.id);
    let enabled = ctx.get(item.text("source"), "source")?.has("enabled");
    let Some((_, difference)) = found.filter(|_| enabled) else {
        return Err(Error::new(409, "The source changed. Reopen Needs you."));
    };
    if p.choice == Choice::Update {
        require(item.owner == ctx.actor, 403, "Only the note creator can apply this suggestion.")?;
        let before = item.text("text").to_string();
        let text = difference.replace(&before);
        valid(text.chars().count() <= 250_000, "This correction would exceed the note length limit.")?;
        let heading = |text: &str| clip(text.lines().next().unwrap_or(""), 90);
        if item.text("title") == heading(&before) {
            item.set("title", heading(&text));
        }
        item.set("text", text);
        if item.has("inferred") {
            item.set("state", "pending").set("reviewed", 0).set("reviewer", "");
        }
        ctx.save_with_history(&mut item)?;
    }
    let decision = if p.choice == Choice::Update { "updated" } else { "discarded" };
    ctx.db.execute("UPDATE note_checks SET decision=? WHERE id=?", params![decision, &*p.id])?;
    ctx.touch()?;
    Ok(item)
}

pub static MODULE: Module = Module {
    name: "note_checks",
    actions: &[Action { name: "note.decide", run: |c, v| Ok(decide(c, parse(v)?)?.view()) }],
    tick: Some(tick),
    needs: Some(needs),
    notices: Some(notices),
    ..Module::NONE
};
