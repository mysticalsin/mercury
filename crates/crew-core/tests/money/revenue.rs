//! The guide's monthly question never silently totals unrelated rows.

use crew_core::Entry;
use crew_core::finance_csv::{Amount, Csv, Malformed};
use crew_core::revenue::report;
use serde_json::json;

use crate::jobs_base::Crew;
use crate::{refused, text_file};

const PAYMENTS: &str = "date,amount,currency,status,account
2026-09-30,99,usd,paid,Before
2026-10-01,123.50,usd,paid,Branch
2026-10-12,50.50,USD,refunded,Branch
2026-10-20,42.10,EUR,paid,Beam
2026-10-20,94.30,USD,paid,Finch
2026-10-23,10,USD,failed,Zephyr
2026-11-01,80,EUR,open,Later
";
const MRR: &str = "month,currency,account,mrr
2026-09,USD,Branch,70
2026-10,USD,Branch,80
2026-09,USD,Finch,0
2026-10,USD,Finch,30
2026-09,USD,Globe,20
2026-10,USD,Globe,15
2026-09,USD,Air,10
2026-10,USD,Air,0
";

fn files(texts: &[&str]) -> (Crew, Vec<Entry>) {
    let c = Crew::new();
    let files = texts.iter().map(|text| c.create("artifact", json!({"name": "rows.csv", "text": text, "notice": ""})));
    let files = files.collect();
    (c, files)
}

fn run(texts: &[&str], period: &str) -> crew_core::Result<String> {
    report(&files(texts).1, period)
}

#[test]
fn currencies_are_filtered_and_split_and_each_movement_is_computed() {
    let both = [PAYMENTS, MRR];
    let text = run(&both, "for October").unwrap();
    assert_eq!(text, run(&both, "for 2026-10").unwrap());
    assert_eq!(text, run(&both, "for October 2026").unwrap());
    for value in ["EUR · 1 payment row", "Net collected 42.10", "USD · 4 payment rows", "Net collected 167.30", "Failed 10 (1 payment"] {
        assert!(text.contains(value), "{value}\n{text}");
    }
    assert!(!text.contains("Before") && !text.contains("Later"));
    assert!(text.find("Finch").unwrap() < text.find("Branch").unwrap());
    for value in [
        "MRR 125",
        "ARR 1500",
        "New or reactivated 30",
        "Churned 10",
        "Expansion 10",
        "Contraction 5",
        "growth from 2026-09 · 25.00%",
    ] {
        assert!(text.contains(value), "{value}\n{text}");
    }
}

#[test]
fn year_rollover_incomplete_data_and_a_zero_base() {
    let january = "month,currency,account,mrr\n2026-01,USD,A,90\n";
    let partial = run(&[january], "for January").unwrap();
    assert!(partial.contains("Movement unavailable") && !partial.contains("Churned"));
    let opening = run(&[&format!("{january}2025-12,USD,A,0")], "for January").unwrap();
    assert!(opening.contains("from 2025-12 · unavailable"));
    assert!(opening.contains("New or reactivated 90"));
    let unknown = run(&[&format!("{january}2025-12,USD,A,0\n2025-12,USD,B,40")], "for January").unwrap();
    assert!(unknown.contains("Movement unavailable"));
}

#[test]
fn growth_rounds_half_to_even_and_shrinking_revenue_is_negative() {
    let rows = "month,currency,account,mrr\n2026-01,USD,A,8\n2026-02,USD,A,7\n2025-12,EUR,B,1\n";
    let text = run(&[rows], "2026-02").unwrap();
    assert!(text.contains("growth from 2026-01 · -12.50%"), "{text}");
    let text = run(&["month,currency,account,mrr\n2026-01,USD,A,800\n2026-02,USD,A,801\n"], "2026-02").unwrap();
    assert!(text.contains("· 0.12%"), "{text}");
}

#[test]
fn ambiguous_dates_incomplete_snapshots_and_bad_files_are_refused() {
    let ambiguous = format!("{PAYMENTS}2025-10-01,50,USD,open,Fir");
    for (data, period) in [
        (ambiguous.clone(), "October"),
        (PAYMENTS.into(), "Feb 2026"),
        (PAYMENTS.into(), "2026-02"),
        (PAYMENTS.into(), "2026-13"),
        (PAYMENTS.replace("2026-10-01", "2026-02-29"), "October"),
        (format!("{MRR}2026-10,USD,Finch,45"), "October"),
        (MRR.into(), ""),
        ("amount,currency,status\n24,USD,paid".into(), "October"),
        ("AMOUNT,Amount,currency,status\n0,10,USD,paid".into(), ""),
        ("amount,currency,status\n20,USD,paid,other".into(), ""),
        (format!("{PAYMENTS}2026-10-04,33,USD,open,\""), "October"),
        (PAYMENTS.replace("123.50", "1e9"), "October"),
        (PAYMENTS.replace("Branch", "\"Hidden\nrow\""), "October"),
        (PAYMENTS.replace("123.50", "1234567890123"), "October"),
        (String::new(), ""),
    ] {
        refused(422, run(&[&data], period));
    }
    refused(422, run(&[], ""));
}

#[test]
fn quoted_names_stay_literal_and_missing_accounts_prevent_a_ranking() {
    let raw = "\u{feff}AMOUNT,currency,Status,account\n42,USD,paid,\"https://a.invalid, **label**\"";
    assert!(run(&[raw], "").unwrap().contains("`https://a.invalid, **label**`"));
    let total = run(&[&format!("{raw}\n80,USD,paid,")], "").unwrap();
    assert!(total.contains("Top accounts unavailable"));
    assert!(total.contains("Net collected 122"));
    assert!(!total.contains("a.invalid"));
}

#[test]
fn money_keeps_the_input_places_and_adds_exactly() {
    let amount = |text| Amount::parse(text).unwrap();
    assert_eq!((amount("0.1") + amount("0.2")).text(), "0.3");
    assert_eq!((amount("999999999999.9999") + amount("0.0001")).money(), "1000000000000.0000");
    assert_eq!((amount("87") - amount("100.5")).money(), "-13.50");
    assert_eq!(amount("10.125").money(), "10.125");
    for bad in ["", "1.", ".5", "-1", "+1", "1,5", "1.00000", "1234567890123", "١", "1e3"] {
        assert_eq!(Amount::parse(bad), None, "{bad}");
    }
}

#[test]
fn any_text_is_read_or_refused_without_panicking() {
    let pieces = ["a", "\"", ",", "\n", "\r", "\u{feff}", "é", " ", "\0", "=", "1.5"];
    let mut seed = 7u64;
    for _ in 0..20_000 {
        let mut text = String::new();
        for _ in 0..12 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            text.push_str(pieces[(seed >> 33) as usize % pieces.len()]);
        }
        let mut reader = Csv::new(&text);
        while let Ok(Some(_)) = reader.record() {}
        let header = format!("amount,currency,status\n{text}");
        let _ = run_quietly(&header);
    }
    assert_eq!(Csv::new("\"a\"b").record(), Err(Malformed));
    assert_eq!(Csv::new("a\"b,c\r\n").record(), Ok(Some(vec!["a\"b".into(), "c".into()])));
    assert_eq!(Csv::new("\"a\"\"b\",\n").record(), Ok(Some(vec!["a\"b".into(), String::new()])));
    assert_eq!(Csv::new(&"a".repeat(140_000)).record(), Err(Malformed));
}

fn run_quietly(text: &str) -> bool {
    let entry = Entry {
        id: String::new(),
        workspace: String::new(),
        kind: "artifact".into(),
        owner: String::new(),
        scope: "private".into(),
        created: 0,
        updated: 0,
        version: 1,
        data: json!({"name": "a.csv", "text": text, "notice": ""}).as_object().unwrap().clone(),
    };
    report(&[entry], "").is_ok()
}

#[test]
fn the_documented_question_needs_an_assigned_skill_and_a_source() {
    let c = Crew::new();
    let prompt = "How did revenue do in October?";
    assert_eq!(c.advance(&c.send(prompt)).text("skill"), "");
    c.act("skill.set", json!({"key": "Revenue report", "enabled": true, "previous": false})).unwrap();
    let (analyst, _) = c.hire("Analyst", json!({"skills": ["Revenue report"]}));
    let disconnected = c.advance(&c.send_with(prompt, json!({"delegate": analyst.id})));
    assert_eq!(disconnected.text("status"), "failed");
    assert!(disconnected.text("result").contains("Stripe is disconnected"));
    let ids: Vec<String> = [PAYMENTS, MRR]
        .iter()
        .enumerate()
        .map(|(i, rows)| text_file(&c, &format!("{i}.csv"), rows).id)
        .collect();
    let job = c.advance(&c.send_with(&format!("@Analyst {prompt}"), json!({"attachments": ids})));
    assert_eq!(job.text("skill"), "Revenue report");
    assert!(job.text("result").contains("MRR 125"), "{}", job.text("result"));
    assert!(job.text("result").contains("Net collected 167.30"));
    assert_eq!(job.text("status"), "completed");
}
