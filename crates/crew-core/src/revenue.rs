//! Read-only revenue calculations on explicitly attached CSV files.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use chrono::{Months, NaiveDate};
use regex::Regex;

use crate::fields::printable;
use crate::finance_csv::{Amount, Csv, commas, iso_date};
use crate::jobs::{self, LOCAL, Scope, finish, step};
use crate::module::{Command, Hook, Module, Next};
use crate::{Ctx, Entry, Error, Result, skills, valid};

const NAME: &str = "Revenue report";

pub static MODULE: Module = Module {
    name: "revenue",
    // Mercury works the figures out itself, whatever model the chat uses.
    hooks: &[Hook { on: |job| job.text("skill") == NAME, skill: Some(skill), ..Hook::NONE }],
    // `/revenue-report` picks the skill where it is on. Where it is off, both say so.
    commands: &[Command { name: "revenue", run: command }, Command { name: "revenue-report", run: command }],
    ..Module::NONE
};

/// The documented question that picks this skill without a command.
pub(crate) static QUESTION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^how did revenue do(?: in (.+?))?[?.!]?$").expect("question"));

const MONTHS: [&str; 12] = [
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november",
    "december",
];
const PERIOD_HINT: &str = "Use /revenue-report, /revenue-report for October or /revenue-report for YYYY-MM.";

static MONTH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9]{4}-(0[1-9]|1[012])$").expect("month"));
static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[A-Z]{3}$").expect("currency"));

fn year_month(text: &str) -> bool {
    MONTH.is_match(text) && !text.starts_with("0000")
}

/// `""`, `MM` or `YYYY-MM`.
fn requested_period(arg: &str) -> Result<String> {
    let mut arg = arg.trim().to_lowercase();
    if let Some(found) = QUESTION.captures(&arg) {
        arg = found.get(1).map_or("", |when| when.as_str()).to_string();
    }
    if ["", "revenue report", "all", "all payments"].contains(&arg.as_str()) {
        return Ok(String::new());
    }
    let arg = arg.strip_prefix("for ").unwrap_or(&arg).trim().trim_end_matches(['.', '?', '!']);
    if year_month(arg) {
        return Ok(arg.into());
    }
    let parts: Vec<&str> = arg.split_whitespace().collect();
    let month = parts.first().and_then(|first| MONTHS.iter().position(|m| m == first));
    let Some(month) = month.filter(|_| parts.len() <= 2) else { return Err(Error::new(422, PERIOD_HINT)) };
    let month = format!("{:02}", month + 1);
    let Some(year) = parts.get(1) else { return Ok(month) };
    let real = year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit()) && *year != "0000";
    valid(real, PERIOD_HINT)?;
    Ok(format!("{year}-{month}"))
}

#[derive(Debug)]
struct Entryline {
    period: String,
    currency: String,
    account: String,
    /// Empty for a subscription row.
    status: String,
    value: Amount,
}

fn read_file(file: &Entry, filtered: bool, each: &mut impl FnMut(Entryline) -> Result<()>) -> Result<()> {
    let complete = file.text("name").to_lowercase().ends_with(".csv") && !file.has("notice");
    valid(complete, "Attach a complete CSV without truncation.")?;
    let broken = |_| Error::new(422, "Check the CSV quoting and field lengths.");
    let mut reader = Csv::new(file.text("text"));
    let header = reader.record().map_err(broken)?.unwrap_or_default();
    let header: Vec<String> = header.iter().map(|key| key.trim().to_lowercase()).collect();
    commas(&header)?;
    let unique: BTreeSet<&str> = header.iter().map(String::as_str).collect();
    valid(unique.len() == header.len() && !unique.contains(""), "Check the CSV for blank or repeated columns.")?;
    let has = |names: &[&str]| names.iter().all(|name| unique.contains(name));
    let payments = has(&["amount", "currency", "status"]);
    let recurring = has(&["month", "account", "currency", "mrr"]);
    let separate = "Use separate payment (amount, currency, status) and subscription (month, account, currency, mrr) files.";
    valid(payments != recurring, separate)?;
    let dated = recurring || !filtered || unique.contains("date");
    valid(dated, "For a monthly report include a date column (YYYY-MM-DD) on each payment.")?;
    while let Some(fields) = reader.record().map_err(broken)? {
        if fields.is_empty() {
            continue;
        }
        let i = reader.line;
        valid(fields.len() == header.len(), &format!("Check the number of columns on row {i}."))?;
        let cell = |name: &str| {
            header.iter().position(|key| key == name).map_or("", |at| fields[at].trim())
        };
        let (currency, account) = (cell("currency").to_uppercase(), cell("account"));
        valid(CODE.is_match(&currency), &format!("Check currency on row {i}."))?;
        let value = Amount::parse(cell(if recurring { "mrr" } else { "amount" }));
        let value = value.ok_or_else(|| Error::new(422, format!("Check the amount on row {i}.")))?;
        let plain = (!recurring || !account.is_empty())
            && account.chars().count() <= 120
            && printable(account)
            && !account.contains('`');
        valid(plain, &format!("Check account on row {i}."))?;
        let (mut status, mut period) = (String::new(), String::new());
        if recurring {
            period = cell("month").into();
            valid(year_month(&period), &format!("Use YYYY-MM for month on row {i}."))?;
        } else {
            status = cell("status").to_lowercase();
            let known = ["paid", "open", "failed", "refunded"].contains(&status.as_str());
            valid(known, &format!("Check status on row {i}."))?;
            if unique.contains("date") {
                let date = cell("date");
                valid(iso_date(date).is_some(), &format!("Use YYYY-MM-DD for date on row {i}."))?;
                period = date[..7].into();
            }
        }
        each(Entryline { period, currency, account: account.into(), status, value })?;
    }
    Ok(())
}

fn cashflow(rows: &[&Entryline]) -> Vec<String> {
    let mut totals: BTreeMap<&str, Amount> = BTreeMap::new();
    let mut accounts: BTreeMap<&str, Amount> = BTreeMap::new();
    let (mut failed, mut missing) = (0, 0);
    for row in rows {
        let total = totals.entry(&row.status).or_default();
        *total = *total + row.value;
        failed += usize::from(row.status == "failed");
        if matches!(row.status.as_str(), "paid" | "refunded") {
            if row.account.is_empty() {
                missing += 1;
                continue;
            }
            let account = accounts.entry(&row.account).or_default();
            *account = if row.status == "paid" { *account + row.value } else { *account - row.value };
        }
    }
    let total = |status: &str| totals.get(status).copied().unwrap_or_default();
    let mut result = vec![
        format!("- Paid {}", total("paid").text()),
        format!("- Refunds {}", total("refunded").text()),
        format!("- Net collected {}", (total("paid") - total("refunded")).text()),
        format!("- Open {}", total("open").text()),
        format!("- Failed {} ({failed} payment{})", total("failed").text(), if failed != 1 { "s" } else { "" }),
    ];
    if missing > 0 {
        result.push("- Top accounts unavailable. Include an account for every payment and refund.".into());
    } else if !accounts.is_empty() {
        let mut top: Vec<_> = accounts.into_iter().collect();
        top.sort_by_key(|(name, amount)| (-amount.units(), *name));
        result.push("Top accounts by net collections".into());
        result.extend(top.iter().take(5).map(|(name, amount)| format!("- `{name}` · {}", amount.text())));
    }
    result
}

/// `value / base` as a percentage with two places, rounded half to even.
fn percent(value: i128, base: i128) -> String {
    let scaled = value.unsigned_abs() * 10_000;
    let base_size = base.unsigned_abs();
    let (mut whole, rest) = (scaled / base_size, scaled % base_size);
    if rest * 2 > base_size || (rest * 2 == base_size && whole % 2 == 1) {
        whole += 1;
    }
    let sign = if (value < 0) != (base < 0) { "-" } else { "" };
    format!("{sign}{}.{:02}%", whole / 100, whole % 100)
}

fn movements(period: &str, current: &BTreeMap<String, Amount>, prior: Option<&BTreeMap<String, Amount>>) -> Vec<String> {
    let sum = |plan: &BTreeMap<String, Amount>| plan.values().fold(Amount::default(), |a, b| a + *b);
    let mrr = sum(current);
    let mut result = vec![format!("- MRR {} · ARR {}", mrr.text(), mrr.times(12).text())];
    let Some(prior) = prior.filter(|prior| prior.keys().eq(current.keys())) else {
        result.push("- Movement unavailable. Include each account in both months, with zero when inactive.".into());
        return result;
    };
    let opening = sum(prior);
    let [mut new, mut churn, mut expansion, mut contraction] = [Amount::default(); 4];
    for (account, &value) in current {
        let before = prior[account];
        if before.is_zero() {
            new = new + value;
        } else if value.is_zero() {
            churn = churn + before;
        } else if before.units() < value.units() {
            expansion = expansion + (value - before);
        } else {
            contraction = contraction + (before - value);
        }
    }
    let growth = if opening.is_zero() {
        "unavailable from a zero base".into()
    } else {
        percent((mrr - opening).units(), opening.units())
    };
    result.extend([
        format!("- New or reactivated {} · Churned {}", new.text(), churn.text()),
        format!("- Expansion {} · Contraction {}", expansion.text(), contraction.text()),
        format!("- MRR growth from {period} · {growth}"),
    ]);
    result
}

/// The report from the attached files for the month `arg` asks for.
pub fn report(files: &[Entry], arg: &str) -> Result<String> {
    let mut requested = requested_period(arg)?;
    valid(!files.is_empty(), "Stripe is disconnected. Attach payment or subscription CSVs for a local report.")?;
    let mut payments: Vec<Entryline> = vec![];
    let mut plans: BTreeMap<(String, String), BTreeMap<String, Amount>> = BTreeMap::new();
    let mut periods = BTreeSet::new();
    for file in files {
        read_file(file, !requested.is_empty(), &mut |line| {
            periods.insert(line.period.clone());
            if line.status.is_empty() {
                let snapshot = plans.entry((line.period, line.currency)).or_default();
                let single = !snapshot.contains_key(&line.account);
                valid(single, "Include a single MRR value per month, currency and account.")?;
                snapshot.insert(line.account, line.value);
            } else {
                payments.push(line);
            }
            Ok(())
        })?;
    }
    let needs_month = plans.is_empty() || !requested.is_empty();
    valid(needs_month, &format!("Choose a month for your subscription report. {PERIOD_HINT}"))?;
    if requested.len() == 2 {
        let suffix = format!("-{requested}");
        let choices: Vec<&String> = periods.iter().filter(|p| p.ends_with(&suffix)).collect();
        valid(choices.len() <= 1, "This month occurs in multiple years. Use YYYY-MM.")?;
        let Some(choice) = choices.first() else { return Err(Error::new(422, "No rows match the requested month.")) };
        requested = (*choice).clone();
    }
    let wanted = |period: &str| requested.is_empty() || period == requested;
    let mut currencies = BTreeSet::new();
    currencies.extend(payments.iter().filter(|r| wanted(&r.period)).map(|r| r.currency.as_str()));
    currencies.extend(plans.keys().filter(|(p, _)| wanted(p)).map(|(_, c)| c.as_str()));
    let empty = if requested.is_empty() { "There are no payment rows." } else { "No rows match the requested month." };
    valid(!currencies.is_empty(), empty)?;
    valid(currencies.len() <= 40, "Choose at most 40 currencies per report.")?;
    let heading = if requested.is_empty() { "All payment rows" } else { &requested };
    let mut result = vec![
        format!("# Revenue report · {heading}"),
        "From supplied CSVs only. Stripe is disconnected.".into(),
    ];
    let mut prior = String::new();
    if !requested.is_empty() && requested != "0001-01" {
        let first = NaiveDate::parse_from_str(&format!("{requested}-01"), "%Y-%m-%d").ok();
        let before = first.and_then(|day| day.checked_sub_months(Months::new(1)));
        prior = before.map_or(String::new(), |day| day.format("%Y-%m").to_string());
    }
    for currency in currencies {
        let rows: Vec<&Entryline> =
            payments.iter().filter(|r| wanted(&r.period) && r.currency == currency).collect();
        let noun = if rows.len() != 1 { "s" } else { "" };
        result.push(format!("## {currency} · {} payment row{noun}", rows.len()));
        if !rows.is_empty() {
            result.extend(cashflow(&rows));
        }
        match plans.get(&(requested.clone(), currency.to_string())) {
            Some(current) => {
                result.extend(movements(&prior, current, plans.get(&(prior.clone(), currency.to_string()))));
            }
            None => result.push("Recurring measures unavailable without a monthly MRR snapshot.".into()),
        }
    }
    Ok(result.join("\n"))
}

fn command(ctx: &Ctx, job: &mut Entry, agent: &Entry, arg: &str) -> Result<Next> {
    let on = agent.contains("skills", NAME) && skills::check_active(ctx, NAME).is_ok();
    valid(on, "Turn on the Revenue report skill for this agent in Skills, then send the command again.")?;
    let files = jobs::attachments(ctx, job, agent)?;
    calculate(ctx, job, &files, arg)
}

fn skill(ctx: &Ctx, job: &mut Entry, scope: &Scope, arg: &str) -> Result<Next> {
    calculate(ctx, job, &scope.files, arg)
}

fn calculate(ctx: &Ctx, job: &mut Entry, files: &[Entry], arg: &str) -> Result<Next> {
    let result = report(files, arg)?;
    job.set("model", LOCAL);
    step(job, "Calculated measures from the attached CSVs by currency", NAME);
    finish(ctx, job, "completed", &result)?;
    Ok(Next::Rest)
}
