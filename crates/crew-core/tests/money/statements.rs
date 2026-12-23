//! Local statements from one ledger. Currencies are never converted and money is exact.

use chrono::NaiveDate;
use crew_core::statements::report;
use crew_core::{Entry, Result};
use serde_json::json;

use crate::jobs_base::Crew;
use crate::{refused, text_file};

const TRADES: &str = "id,date,type,status,amount,currency,account,category
d0,2026-09-20,payment,settled,40.00,USD,Before,Service
p1,2026-10-05,payment,settled,100.01,USD,Juniper,Service
p2,2026-10-06,payment,settled,80,EUR,Rose,Hosting
p3,2026-10-07,payment,settled,22.50,USD,Cedar,Service
p4,2026-10-12,payment,settled,145.21,usd,Juniper,Service
r1,2026-10-15,refund,settled,10.20,USD,Juniper,Service
t1,2026-10-16,payout,settled,100,USD,,Transfer
f1,2026-10-17,payment,failed,83,USD,Cedar,Service
f2,2026-10-18,payment,pending,60,USD,Cedar,Service
p5,2026-10-20,payment,settled,5,GBP,Finch,
d1,2026-11-01,payment,settled,34,USD,After,Service
";

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn file(c: &Crew, text: &str, notice: &str) -> Entry {
    let data = json!({"name": "ledger.csv", "text": text, "notice": notice, "type": "Text and code"});
    c.create("artifact", data)
}

fn run(tool: &str, arg: &str, text: &str, as_of: &str, notice: &str) -> Result<String> {
    let c = Crew::new();
    report(&[file(&c, text, notice)], tool, arg, day(as_of))
}

fn statement(tool: &str, arg: &str, text: &str) -> String {
    run(tool, arg, text, "2026-10-21", "").unwrap()
}

#[test]
fn a_monthly_breakdown_separates_payouts_and_asks_about_gaps() {
    let month = statement("month-close", "for 2026-10", TRADES);
    assert_eq!(month, run("month-close", "", TRADES, "2026-11-01", "").unwrap());
    for value in [
        "Net collected 257.52",
        "Cash movement after payouts 157.52",
        "Paying customers 2",
        "Payment · `Service` · 267.72",
        "Refund · `Service` · 10.20",
        "Payout · `Transfer` · 100.00",
        "f1 (failed)",
        "f2 (pending)",
        "Which categories apply to p5?",
        "EUR · 1 entry",
        "GBP · 1 entry",
        "11 rows checked",
    ] {
        assert!(month.contains(value), "{value}\n{month}");
    }
    assert!(!month.contains("After") && !month.contains("Before"));
    assert!(statement("month-close", "", TRADES).contains("Month close · 2026-09"));
}

#[test]
fn weekly_numbers_compare_full_monday_weeks_by_customer_and_currency() {
    let weekly = statement("weekly-numbers", "", TRADES);
    assert_eq!(weekly, statement("weekly-numbers", "2026-10-12", TRADES));
    for part in [
        "2026-10-12 to 2026-10-18",
        "Prior net 122.51 · Change +12.50",
        "`Juniper` · +35.00",
        "`Cedar` · -22.50",
        "Change in paying customers -1",
        "1 pending · 1 failed",
        "EUR · 0 entries",
        "Comparison unavailable",
    ] {
        assert!(weekly.contains(part), "{part}\n{weekly}");
    }
    assert!(!weekly.contains("Finch"));
    let missing = statement("weekly-numbers", "", &TRADES.replace("usd,Juniper", "USD,"));
    assert!(missing.contains("Customer movements unavailable"));
    assert!(!missing.contains("`Cedar` · -"));
    assert!(missing.contains("Customer count incomplete"));
}

#[test]
fn duplicates_rounding_unknown_status_and_wrong_weeks_are_refused() {
    for (original, invalid) in [
        ("p4,", "P1,"),
        ("10.20", "10.20000"),
        ("usd,", "12x,"),
        ("2026-10-05", "2026-02-29"),
        ("failed", "paid"),
        ("refund", "transfer"),
        ("GBP", "\"GBP"),
        ("amount", "amount,amount"),
        ("100.01", "-1"),
        ("100.01", "NaN"),
        ("Juniper", "Juni\u{202e}per"),
    ] {
        let text = TRADES.replace(original, invalid);
        refused(422, run("weekly-numbers", "", &text, "2026-10-21", ""));
    }
    for (tool, arg) in [
        ("weekly-numbers", "2026-10-01"),
        ("weekly-numbers", "0001-01-01"),
        ("month-close", "November"),
        ("month-close", "2001-01"),
    ] {
        refused(422, run(tool, arg, TRADES, "2026-10-21", ""));
    }
    refused(422, run("month-close", "", TRADES, "2026-10-21", "Truncated"));
}

#[test]
fn the_role_and_its_tools_are_checked_again_when_a_run_is_retried() {
    let c = Crew::new();
    let (keeper, _) = c.hire("Bookkeeper", json!({"template": "Bookkeeper"}));
    let ledger = text_file(&c, "ledger.csv", TRADES);
    let send = |prompt: &str, agent: &str| c.send_with(prompt, json!({"delegate": agent, "attachments": [ledger.id]}));
    let prompt = "/month-close 2026-10";
    let (other, _) = c.hire("Specialist", json!({}));
    assert!(c.advance(&send(prompt, &other.id)).text("result").contains("Choose Bookkeeper"));
    let waiting = send(prompt, &keeper.id);
    let off = c.change(&keeper, json!({"tools": []}));
    let failed = c.advance(&waiting);
    assert_eq!(failed.text("status"), "failed");
    refused(422, c.act("job.retry", json!({"id": failed.id})));
    c.change(&off, json!({"tools": ["Attachments"], "permission": "Read only"}));
    let retried = c.entry(c.act("job.retry", json!({"id": failed.id})));
    let result = c.advance(&retried);
    assert!(result.text("result").contains("Net collected 257.52"), "{}", result.text("result"));
    assert_eq!(result.text("permission"), "Read only");
    assert_eq!(c.items("artifact").len(), 1);
    let asked = c.advance(&send("Close the books for 2026-10", &keeper.id));
    assert_eq!(asked.text("result"), result.text("result"));
}
