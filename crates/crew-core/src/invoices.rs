//! Collections reviews. Only the member's latest explicit private snapshot can seed a draft.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use chrono::NaiveDate;
use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::fields::{Id, Text, Version, parse};
use crate::finance_csv::{Amount, calendar_day, records, today};
use crate::jobs::{self, LOCAL, finish, interrupt, step, validate_job};
use crate::mail::{self, Message};
use crate::module::{Action, Command, Hook, Module, Next};
use crate::{Ctx, Entry, Error, Result, require, valid};

const COLUMNS: &str = "id,account,email,due,amount,currency,status";
const SPECIALISTS: [&str; 2] = ["Collections", "Ledger"];
const LIMIT: usize = 500;

pub static MODULE: Module = Module {
    name: "invoices",
    actions: &[Action { name: "invoice.reminder", run: remind }],
    commands: &[Command { name: "collections", run: collections }],
    hooks: &[Hook {
        on: |job| job.has("invoiceRequest"),
        check: Some(|ctx, job| check(ctx, job)),
        ..Hook::NONE
    }],
    ..Module::NONE
};

/// The youngest age in days a review takes, from `/collections over 30 days`.
pub fn threshold(arg: &str) -> Result<i64> {
    static OVER: LazyLock<Regex> = LazyLock::new(|| {
        RegexBuilder::new(r"^over ([0-9]{1,4}) days?$").case_insensitive(true).build().expect("age")
    });
    if arg.is_empty() {
        return Ok(0);
    }
    let found = OVER.captures(arg);
    let age = found.and_then(|found| found[1].parse().ok());
    age.ok_or_else(|| Error::new(422, "Use /collections or /collections over 30 days."))
}

fn title(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// One row per invoice with why it is left out, or the tone of its reminder. No address is kept.
/// The contact is read again from the exact file revision when a draft is prepared.
pub fn snapshot(files: &[Entry], day: NaiveDate, age: i64, held: &HashSet<String>) -> Result<Vec<Value>> {
    let mut rows = vec![];
    records(files, COLUMNS, LIMIT, |row| {
        let line = row.line;
        let status = row.status.as_str();
        let known = matches!(status, "open" | "paid" | "void" | "disputed");
        valid(known, &format!("Use open, paid, void or disputed on row {line}."))?;
        let due = calendar_day(row.text("due"), &format!("Use YYYY-MM-DD for due on row {line}."))?;
        let days = (day - due).num_days();
        let (account, email) = (row.text("account"), row.text("email"));
        let reason = if status != "open" {
            title(status)
        } else if held.contains(&row.text("id").to_lowercase()) {
            "Earlier dispute".into()
        } else if row.amount.is_zero() {
            "No balance".into()
        } else if days <= 0 {
            "Not overdue".into()
        } else if days <= age {
            "Below threshold".into()
        } else if account.is_empty() || !mail::mailbox(email) {
            "Check contact".into()
        } else {
            String::new()
        };
        let tone = match days {
            _ if !reason.is_empty() => "",
            30.. => "Firm",
            14.. => "Follow-up",
            _ => "Gentle",
        };
        rows.push(json!({
            "id": row.text("id"), "account": account, "days": days, "due": row.text("due"),
            "amount": row.amount.money(), "currency": row.currency, "row": line, "reason": reason, "tone": tone,
        }));
        Ok(())
    })?;
    rows.sort_by_key(|r| {
        (r["reason"] != "", -r["days"].as_i64().unwrap_or(0), r["id"].as_str().unwrap_or("").to_string())
    });
    Ok(rows)
}

fn summary(rows: &[Value], day: NaiveDate, age: i64) -> String {
    let eligible: Vec<&Value> = rows.iter().filter(|r| r["reason"] == "").collect();
    let period = if age > 0 {
        format!("more than {age} day{} past due", if age != 1 { "s" } else { "" })
    } else {
        "overdue".into()
    };
    let mut lines = vec![
        format!("Collections · {day}"),
        format!("{} of {} invoices ready for review · {period} with a contact", eligible.len(), rows.len()),
    ];
    let mut totals: BTreeMap<&str, Amount> = BTreeMap::new();
    for row in &eligible {
        let total = totals.entry(row["currency"].as_str().unwrap_or("")).or_default();
        *total = *total + Amount::parse(row["amount"].as_str().unwrap_or("")).unwrap_or_default();
    }
    lines.extend(totals.iter().map(|(code, total)| format!("• {code} {}", total.money())));
    if eligible.len() != rows.len() {
        let mut reasons: BTreeMap<&str, usize> = BTreeMap::new();
        for reason in rows.iter().filter_map(|r| r["reason"].as_str()).filter(|r| !r.is_empty()) {
            *reasons.entry(reason).or_default() += 1;
        }
        let listed: Vec<String> = reasons.iter().map(|(why, n)| format!("{why} {n}")).collect();
        lines.push(format!("Excluded · {}", listed.join(" · ")));
    }
    lines.push("Local snapshot only. Review each draft separately. Nothing was sent or changed in billing.".into());
    lines.join("\n")
}

/// The member's reviews in submission order, even if two workers finished out of order.
fn reports(ctx: &Ctx) -> Result<Vec<Entry>> {
    Ok(ctx.all("job")?.into_iter().filter(|j| j.has("invoiceReport") && j.owner == ctx.actor).collect())
}

/// Invoices that were ever marked disputed stay on hold.
fn disputed(reviews: &[Entry]) -> HashSet<String> {
    reviews
        .iter()
        .flat_map(|review| review.get("invoiceReport")["rows"].as_array().into_iter().flatten())
        .filter(|row| row["reason"] == "Disputed")
        .filter_map(|row| row["id"].as_str().map(str::to_lowercase))
        .collect()
}

fn collections(ctx: &Ctx, job: &mut Entry, agent: &Entry, arg: &str) -> Result<Next> {
    let extras = ["room", "delegatedBy", "planJob", "schedule", "handoff", "todo"];
    let own = SPECIALISTS.contains(&agent.text("template"))
        && agent.owner == ctx.actor
        && !extras.iter().any(|key| job.has(key));
    require(own, 403, "Use your own Collections or Ledger chat for an invoice review.")?;
    let files = jobs::attachments(ctx, job, agent)?;
    let private = files.iter().all(|f| f.owner == ctx.actor && f.scope == "private");
    valid(private, "Use a private invoice CSV that you own.")?;
    let (age, day) = (threshold(arg)?, today(ctx)?);
    let rows = snapshot(&files, day, age, &disputed(&reports(ctx)?))?;
    let text = summary(&rows, day, age);
    job.set("model", LOCAL);
    job.set("invoiceReport", json!({"rows": rows, "date": day.to_string(), "threshold": age}));
    step(job, "Checked IDs, contacts, due dates, balances and dispute status", "Collections");
    step(job, "Grouped eligible invoices by currency and age", "Collections");
    finish(ctx, job, "completed", &text)?;
    withdraw(ctx)?;
    Ok(Next::Rest)
}

/// A newer statement can invalidate the basis of a draft that is still open or set aside. Sent
/// history and saved files stay.
fn withdraw(ctx: &Ctx) -> Result<()> {
    let reviews = reports(ctx)?;
    let Some(latest) = reviews.last() else { return Ok(()) };
    let held = disputed(&reviews);
    for mut item in ctx.all("job")? {
        if !item.has("invoiceRequest") || item.owner != ctx.actor {
            continue;
        }
        let request = item.get("invoiceRequest");
        let invoice = request["invoice"].as_str().unwrap_or("").to_lowercase();
        if request["report"] == latest.id.as_str() && !held.contains(&invoice) {
            continue;
        }
        if jobs::is_active(&item) || item.text("decision") == "deferred" {
            item.set("decision", "withdrawn").set("replacedBy", latest.id.as_str());
            let reason = "Invoice review changed. This reminder was withdrawn. Not sent.";
            if jobs::is_active(&item) {
                interrupt(ctx, &mut item, reason)?;
            } else {
                item.set("result", reason);
                ctx.save(&mut item)?;
            }
        }
    }
    Ok(())
}

/// The row and attached files of an eligible invoice in the latest review `source`.
fn eligible(ctx: &Ctx, source: &Entry, key: &str) -> Result<(Value, Vec<Entry>)> {
    let reviews = reports(ctx)?;
    valid(reviews.last().is_some_and(|r| r.id == source.id), "Use the latest Collections report.")?;
    valid(!disputed(&reviews).contains(&key.to_lowercase()), "This invoice has a dispute. No reminder is available.")?;
    let rows = source.get("invoiceReport")["rows"].as_array().cloned().unwrap_or_default();
    let row = rows.into_iter().find(|r| r["id"] == key).filter(|r| r["reason"] == "");
    let row = row.ok_or_else(|| Error::new(422, "Choose an eligible overdue invoice."))?;
    let files = validate_job(ctx, &mut source.clone())?.files;
    Ok((row, files))
}

/// Refuses a reminder whose review was superseded, disputed or changed.
fn check(ctx: &Ctx, job: &Entry) -> Result<()> {
    let request = job.get("invoiceRequest");
    let text = |key: &str| request[key].as_str().unwrap_or("");
    let original = ctx.own_at(text("report"), "job", request["version"].as_i64().unwrap_or(0))?;
    let same = job.text("agent") == original.text("agent") && job.text("thread") == original.text("thread");
    require(same, 403, "You don’t have permission for this action.")?;
    eligible(ctx, &original, text("invoice")).map(drop)
}

fn link(ctx: &Ctx, job: &mut Entry, request: Value, files: Value) -> Result<()> {
    let invoice = request["invoice"].as_str().unwrap_or("").to_string();
    job.set("invoiceRequest", request).set("evidence", files);
    step(job, &format!("Based on the private snapshot for invoice {invoice}"), "Collections");
    ctx.save(job)
}

/// Dismissing and replacing a draft never cuts its link to the billing snapshot.
pub(crate) fn carry(ctx: &Ctx, old: &Entry, new: &mut Entry) -> Result<()> {
    check(ctx, old)?;
    let request = old.get("invoiceRequest");
    let jobs = ctx.all("job")?;
    let latest = jobs.iter().rev().find(|i| i.get("invoiceRequest") == request && i.owner == ctx.actor);
    valid(latest.is_some_and(|latest| latest.id == old.id), "A newer draft exists for this invoice.")?;
    link(ctx, new, request.clone(), old.get("evidence").clone())
}

fn wording(row: &Value) -> String {
    let text = |key: &str| row[key].as_str().unwrap_or("");
    let (intro, ask) = match text("tone") {
        "Firm" => (
            "Please review the outstanding balance on",
            "Please confirm the expected payment date or tell us about any issue holding it up.",
        ),
        "Follow-up" => ("I’m following up on", "Could you let us know when to expect payment?"),
        _ => ("A friendly reminder about", "Could you confirm you received the invoice?"),
    };
    format!(
        "Hello,\n\n{intro} invoice {}. The balance of {} {} was due on {}.\n\n{ask} \
         If you’ve already paid, please disregard this note.\n\nThank you.",
        text("id"),
        text("currency"),
        text("amount"),
        text("due"),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reminder {
    id: Id,
    version: Version,
    invoice: Text<1, 64>,
}

fn remind(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Reminder = parse(data)?;
    let source = ctx.own_at(&p.id, "job", p.version.0)?;
    let done = source.has("invoiceReport") && source.text("status") == "completed";
    valid(done, "Open a completed invoice review.")?;
    let (row, files) = eligible(ctx, &source, &p.invoice)?;
    let request = json!({"report": source.id, "version": source.version, "invoice": &*p.invoice});
    let exists = ctx.all("job")?.iter().any(|i| i.get("invoiceRequest") == &request);
    valid(!exists, "Open the existing reminder.")?;
    let mut contact = String::new();
    records(&files, COLUMNS, LIMIT, |r| {
        if r.text("id") == &*p.invoice {
            contact = r.text("email").into();
        }
        Ok(())
    })?;
    let draft = Message {
        to: vec![contact],
        cc: vec![],
        subject: format!("Invoice {} · payment reminder", &*p.invoice),
        text: wording(&row),
        ..Message::default()
    };
    let mut job = mail::begin(ctx, source.text("thread"), &draft, "")?;
    link(ctx, &mut job, request, source.get("fileVersions").clone())?;
    Ok(job.view())
}
