//! Bookkeeper and Weekly numbers tools over one explicitly attached local ledger.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::LazyLock;

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use regex::{Regex, RegexBuilder};

use crate::finance_csv::{Amount, calendar_day, records, today};
use crate::jobs::{self, LOCAL, finish, step};
use crate::module::{Command, Module, Next};
use crate::{Ctx, Entry, Error, Result, valid};

const LEDGER: &str = "id,date,type,status,amount,currency,account,category";

pub static MODULE: Module = Module {
    name: "statements",
    commands: &[
        Command { name: "month-close", run: |ctx, job, agent, arg| run(ctx, job, agent, "month-close", arg) },
        Command { name: "weekly-numbers", run: |ctx, job, agent, arg| run(ctx, job, agent, "weekly-numbers", arg) },
    ],
    literal: Some(literal),
    ..Module::NONE
};

fn role(tool: &str) -> &'static str {
    if tool == "month-close" { "Bookkeeper" } else { "Weekly numbers" }
}

/// The plain questions of the two specialists, only answered by their local tools.
fn literal(_: &Ctx, job: &mut Entry, agent: &Entry, text: &str) -> Result<Option<(&'static str, String)>> {
    static QUESTIONS: LazyLock<[(&str, &str, Regex); 2]> = LazyLock::new(|| {
        let question = |text: &str| RegexBuilder::new(text).case_insensitive(true).build().expect("question");
        [
            ("Bookkeeper", "month-close", question(r"^close the books(?: for (\d{4}-\d{2}))?[.?]?$")),
            (
                "Weekly numbers",
                "weekly-numbers",
                question(r"^(?:show (?:me )?)?(?:the )?weekly numbers(?: for (\d{4}-\d{2}-\d{2}))?[.?]?$"),
            ),
        ]
    });
    if job.text("model") != LOCAL {
        return Ok(None);
    }
    let asked = QUESTIONS.iter().filter(|q| q.0 == agent.text("template"));
    Ok(asked.filter_map(|(_, tool, pattern)| {
        let found = pattern.captures(text)?;
        Some((*tool, found.get(1).map_or(String::new(), |when| when.as_str().into())))
    })
    .next())
}

type ByCurrency<'a> = BTreeMap<&'a str, Vec<&'a Line>>;

struct Line {
    id: String,
    date: NaiveDate,
    kind: String,
    status: String,
    amount: Amount,
    currency: String,
    account: String,
    category: String,
}

fn ledger(files: &[Entry]) -> Result<Vec<Line>> {
    let (mut lines, mut currencies) = (vec![], HashSet::new());
    records(files, LEDGER, 5000, |row| {
        let n = row.line;
        let kind = row.text("type").to_lowercase();
        let known = matches!(kind.as_str(), "payment" | "refund" | "payout");
        valid(known, &format!("Use payment, refund or payout on row {n}."))?;
        let settled = matches!(row.status.as_str(), "settled" | "pending" | "failed");
        valid(settled, &format!("Use settled, pending or failed on row {n}."))?;
        let date = calendar_day(row.text("date"), &format!("Use YYYY-MM-DD for date on row {n}."))?;
        currencies.insert(row.currency.clone());
        valid(currencies.len() <= 20, "Use at most 20 currencies in one statement.")?;
        lines.push(Line {
            id: row.text("id").into(),
            date,
            kind,
            account: row.text("account").into(),
            category: row.text("category").into(),
            status: row.status,
            amount: row.amount,
            currency: row.currency,
        });
        Ok(())
    })?;
    lines.sort_by(|a, b| (&a.currency, a.date, &a.id).cmp(&(&b.currency, b.date, &b.id)));
    Ok(lines)
}

#[derive(Default)]
struct Totals<'a> {
    payments: Amount,
    refunds: Amount,
    payouts: Amount,
    customers: BTreeMap<&'a str, Amount>,
    payers: HashSet<&'a str>,
    unknown: usize,
}

impl Totals<'_> {
    fn net(&self) -> Amount {
        self.payments - self.refunds
    }
}

fn totals<'a>(rows: &[&'a Line]) -> Totals<'a> {
    let mut sums = Totals::default();
    for row in rows.iter().filter(|r| r.status == "settled") {
        let (value, account) = (row.amount, row.account.as_str());
        let total = match row.kind.as_str() {
            "payment" => &mut sums.payments,
            "refund" => &mut sums.refunds,
            _ => &mut sums.payouts,
        };
        *total = *total + value;
        if row.kind == "payout" || value.is_zero() {
            continue;
        }
        if account.is_empty() {
            sums.unknown += 1;
            continue;
        }
        let customer = sums.customers.entry(account).or_default();
        if row.kind == "payment" {
            sums.payers.insert(account);
            *customer = *customer + value;
        } else {
            *customer = *customer - value;
        }
    }
    sums
}

fn summary(rows: &[&Line]) -> Vec<String> {
    let sums = totals(rows);
    let count = |status: &str| rows.iter().filter(|r| r.status == status).count();
    let customers = if sums.unknown > 0 {
        format!("Customer count incomplete · {} entries need an account", sums.unknown)
    } else {
        format!("Paying customers {}", sums.payers.len())
    };
    vec![
        format!("Payments {} · Refunds {}", sums.payments.money(), sums.refunds.money()),
        format!("Net collected {} · Payouts {}", sums.net().money(), sums.payouts.money()),
        format!("Cash movement after payouts {}", (sums.net() - sums.payouts).money()),
        customers,
        format!("Excluded from totals · {} pending · {} failed", count("pending"), count("failed")),
    ]
}

fn examples(values: &[String]) -> String {
    let shown = values.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
    match values.len().checked_sub(8).filter(|extra| *extra > 0) {
        Some(extra) => format!("{shown} and {extra} more"),
        None => shown,
    }
}

fn close_details(rows: &[&Line]) -> Result<Vec<String>> {
    let mut groups: BTreeMap<(&str, &str), Amount> = BTreeMap::new();
    let (mut pending, mut uncategorized, mut anonymous) = (vec![], vec![], vec![]);
    for row in rows {
        if row.status != "settled" {
            pending.push(format!("{} ({})", row.id, row.status));
            continue;
        }
        if row.category.is_empty() {
            uncategorized.push(row.id.clone());
        }
        if row.account.is_empty() && row.kind != "payout" && !row.amount.is_zero() {
            anonymous.push(row.id.clone());
        }
        let total = groups.entry((&row.kind, &row.category)).or_default();
        *total = *total + row.amount;
    }
    valid(groups.len() <= 80, "Use at most 80 category and transaction type pairs per currency.")?;
    let mut output: Vec<String> = groups
        .iter()
        .map(|((kind, category), value)| {
            let label = kind[..1].to_uppercase() + &kind[1..];
            let category = if category.is_empty() { "No category".into() } else { quoted(category) };
            format!("• {label} · {category} · {}", value.money())
        })
        .collect();
    let questions = [
        ("Which categories apply to ", &uncategorized, "?"),
        ("Which accounts match ", &anonymous, "?"),
        ("Can these entries be reconciled? ", &pending, ""),
    ];
    for (ask, ids, end) in questions {
        if !ids.is_empty() {
            output.push(format!("{ask}{}{end}", examples(ids)));
        }
    }
    if uncategorized.is_empty() && anonymous.is_empty() && pending.is_empty() {
        output.push("No missing categories, missing payment accounts or unsettled rows in this period.".into());
    }
    Ok(output)
}

/// Words from the file, shown as they are and never as a link or emphasis. Values have no backticks.
fn quoted(value: &str) -> String {
    format!("`{value}`")
}

fn signed(value: Amount) -> String {
    format!("{}{}", if value.is_positive() { "+" } else { "" }, value.money())
}

fn comparison(rows: &[&Line], prior: &[&Line]) -> Vec<String> {
    if rows.is_empty() || prior.is_empty() {
        return vec!["Comparison unavailable · no entries for one of the weeks in this currency.".into()];
    }
    let (new, old) = (totals(rows), totals(prior));
    let mut result = vec![format!("Prior net {} · Change {}", old.net().money(), signed(new.net() - old.net()))];
    if new.unknown > 0 || old.unknown > 0 {
        result.push("Customer movements unavailable · an account is missing.".into());
        return result;
    }
    let count = new.payers.len() as i64 - old.payers.len() as i64;
    result.push(format!("Change in paying customers {count:+}"));
    let accounts: BTreeSet<&str> = new.customers.keys().chain(old.customers.keys()).copied().collect();
    let mut movements: Vec<(&str, Amount)> = accounts
        .into_iter()
        .filter_map(|account| {
            let now = new.customers.get(account).copied().unwrap_or_default();
            let before = old.customers.get(account).copied().unwrap_or_default();
            (now.units() != before.units()).then(|| (account, now - before))
        })
        .collect();
    if movements.is_empty() {
        result.push("No change by customer.".into());
        return result;
    }
    result.push("Largest changes in net collected".into());
    movements.sort_by_key(|(account, change)| (-change.abs().units(), *account));
    result.extend(movements.iter().take(5).map(|(account, change)| format!("• {} · {}", quoted(account), signed(*change))));
    result
}

/// The statement of one month or week, compared with the week before for weekly numbers.
pub fn report(files: &[Entry], tool: &str, arg: &str, as_of: NaiveDate) -> Result<String> {
    let lowered = arg.trim().to_lowercase();
    let period = lowered.strip_prefix("for ").unwrap_or(&lowered).trim();
    let close = tool == "month-close";
    let range = |date: Option<NaiveDate>| date.ok_or_else(|| Error::new(422, "Check the dates."));
    let (start, end, mut lines);
    if close {
        start = if period.is_empty() {
            range(as_of.with_day(1).and_then(|d| d.checked_sub_months(Months::new(1))))?
        } else {
            calendar_day(&format!("{period}-01"), "Use /month-close YYYY-MM.")?
        };
        end = range(start.checked_add_months(Months::new(1)))?;
        lines = vec![format!("Month close · {}", start.format("%Y-%m"))];
    } else {
        start = if period.is_empty() {
            range(as_of.checked_sub_days(Days::new(u64::from(as_of.weekday().num_days_from_monday()) + 7)))?
        } else {
            calendar_day(period, "Use /weekly-numbers YYYY-MM-DD with the Monday of the week.")?
        };
        valid(start.weekday() == Weekday::Mon, "Choose the Monday that starts the week.")?;
        end = range(start.checked_add_days(Days::new(7)))?;
        let last = |date: NaiveDate| range(date.pred_opt());
        let before = range(start.checked_sub_days(Days::new(7)))?;
        lines = vec![
            format!("Weekly numbers · {start} to {}", last(end)?),
            format!("Compared with {before} to {}", last(start)?),
        ];
    }
    let data = ledger(files)?;
    let week_before = start.checked_sub_days(Days::new(7)).unwrap_or(start);
    let (mut values, mut previous) = (ByCurrency::new(), ByCurrency::new());
    for row in &data {
        if start <= row.date && row.date < end {
            values.entry(&row.currency).or_default().push(row);
        } else if !close && week_before <= row.date && row.date < start {
            previous.entry(&row.currency).or_default().push(row);
        }
    }
    valid(!values.is_empty(), "No entries for that period. Check the dates in your CSV.")?;
    lines.push("Local statement only. Payments less refunds, before payouts. No external accounts checked.".into());
    let currencies: BTreeSet<&str> = values.keys().chain(previous.keys()).copied().collect();
    for currency in currencies {
        let rows = values.get(currency).map_or(&[][..], Vec::as_slice);
        lines.push(String::new());
        let noun = if rows.len() == 1 { "entry" } else { "entries" };
        lines.push(format!("{currency} · {} {noun}", rows.len()));
        if !rows.is_empty() {
            lines.extend(summary(rows));
        }
        if close {
            lines.extend(close_details(rows)?);
        } else {
            lines.extend(comparison(rows, previous.get(currency).map_or(&[][..], Vec::as_slice)));
        }
    }
    lines.push(String::new());
    lines.push(format!("Source · {} · {} rows checked", files[0].text("name"), data.len()));
    let result = lines.join("\n");
    valid(result.chars().count() <= 32_000, "Use fewer categories or currencies for a single report.")?;
    Ok(result)
}

fn run(ctx: &Ctx, job: &mut Entry, agent: &Entry, tool: &str, arg: &str) -> Result<Next> {
    let role = role(tool);
    let chosen = agent.text("template") == role;
    valid(chosen, &format!("Choose {role} from Marketplace for this job."))?;
    let separate = !(job.has("handoff") || job.has("todo"));
    valid(separate, "Start a separate chat turn with one ledger attached.")?;
    let files = jobs::attachments(ctx, job, agent)?;
    let result = report(&files, tool, arg, today(ctx)?)?;
    job.set("model", LOCAL);
    step(job, "Validated transaction IDs, dates, types and settlement status", role);
    step(job, "Grouped settled rows by currency without converting amounts", role);
    finish(ctx, job, "completed", &result)?;
    Ok(Next::Rest)
}
