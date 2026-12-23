//! Hiring as briefing: what a listed job brings, the setup cards, and the draft of a new agent.

use std::sync::RwLock;

use crew_core::catalog::{CATALOG, SPECIALISTS};
use crew_core::{Config, drafting};
use serde_json::{Value, json};

use crate::case::{Case, OWNER, denied, edit};

#[test]
fn every_listed_agent_and_team_role_says_how_it_works_and_where_it_stops() {
    let roles = CATALOG["teams"].as_array().unwrap().iter().flat_map(|team| team["agents"].as_array().unwrap());
    let listed: Vec<Value> = SPECIALISTS.iter().map(|s| json!(s)).chain(roles.cloned()).collect();
    for role in &listed {
        let count = |key: &str| role[key].as_array().map_or(0, Vec::len);
        assert!((3..=6).contains(&count("rules")), "{}", role["name"]);
        assert!(count("stops") > 0, "{}", role["name"]);
        assert!(role["job"].as_str().is_some_and(|job| !job.is_empty()), "{}", role["name"]);
        assert!(!role["purpose"].as_str().unwrap().starts_with("Handles "), "{}", role["name"]);
    }
}

#[test]
fn a_listed_agent_arrives_with_its_rules_and_a_time_that_waits_for_a_yes() {
    let case = Case::new();
    let hired = case.act("catalog.hire", json!({"template": "Collections", "zone": "Europe/Paris"}));
    let agent = case.entry(&hired);
    assert!(agent.text("rules").contains("Never offer a discount"), "{}", agent.text("rules"));
    assert!(agent.text("instructions").contains("past due"));
    assert_eq!(*agent.get("apps"), json!([{"name": "Stripe", "access": "read"}, {"name": "Gmail", "access": "ask"}]));
    let times = case.items("schedule");
    assert_eq!(times.len(), 1);
    assert_eq!((times[0].text("name"), times[0].has("enabled")), ("Weekly collections", false));

    let next = case.entry(&case.act("agent.setup", edit(&agent, json!({"stage": "apps"}))));
    let step = edit(&next, json!({"stage": "schedule", "start": true, "zone": "America/Toronto"}));
    let next = case.entry(&case.act("agent.setup", step));
    let time = case.get(&times[0].id);
    assert_eq!((time.has("enabled"), time.text("zone")), (true, "America/Toronto"));
    assert!(time.int("next") > 0);

    let count = next.items("stops").len();
    let short = edit(&next, json!({"stage": "checks", "stops": [false]}));
    denied(422, case.try_act("agent.setup", OWNER, short));
    let chosen: Vec<bool> = (0..count).map(|i| i != 0).collect();
    let done = case.entry(&case.act("agent.setup", edit(&next, json!({"stage": "checks", "stops": chosen}))));
    assert_eq!(done.text("setup"), "");
    assert_eq!((done.items("stops")[0]["on"].as_bool(), done.items("stops")[1]["on"].as_bool()), (Some(false), Some(true)));
}

#[test]
fn a_reviewed_draft_is_hired_with_its_apps_stops_and_paused_times() {
    let case = Case::new();
    let time = json!({"name": "Monday plan", "at": "09:00", "days": [0], "prompt": "Plan the week"});
    let agent = case.hire(
        "Planner",
        json!({"apps": [{"name": "Gmail"}], "stops": [{"text": "Sending mail"}], "schedules": [time], "zone": "UTC"}),
    );
    assert_eq!(*agent.get("apps"), json!([{"name": "Gmail", "access": "read"}]));
    assert_eq!(*agent.get("stops"), json!([{"text": "Sending mail", "on": true}]));
    assert_eq!(agent.text("setup"), "apps");
    let times = case.items("schedule");
    assert_eq!((times.len(), times[0].has("enabled")), (1, false));
    let next = case.entry(&case.act("agent.setup", edit(&agent, json!({"stage": "apps"}))));
    assert_eq!(next.text("setup"), "schedule");

    let unknown = json!({"name": "X", "purpose": "Y", "apps": [{"name": "Nonesuch"}]});
    denied(422, case.try_act("agent.hire", OWNER, unknown));
    let not_a_page = json!({"name": "X", "purpose": "Y", "references": [case.lead.id]});
    denied(404, case.try_act("agent.hire", OWNER, not_a_page));
    // Nothing to set up: no cards.
    assert_eq!(case.hire("Plain", json!({})).text("setup"), "");
}

#[test]
fn a_draft_from_a_model_drops_and_names_what_mercury_does_not_have() {
    let reply = r#"Here you go:
{"name": "Invoice chaser", "title": "Collector", "purpose": "Chases late invoices.",
 "rules": ["Be polite.", ""], "apps": [{"name": "gmail", "access": "ask"}, {"name": "Stripe", "access": "delete"},
 {"name": "Moneybot"}], "tools": ["Brain", "Computer", "Teleport"],
 "schedules": [{"name": "Weekly", "at": "09:00", "days": [0, 9], "prompt": "Check"},
 {"name": "Bad time", "at": "25:00", "days": [0], "prompt": "Check"}], "stops": ["Sending a reminder"]}"#;
    let draft = drafting::read(reply).unwrap();
    assert_eq!(draft["apps"], json!([{"name": "Gmail", "access": "ask"}, {"name": "Stripe", "access": "read"}]));
    assert_eq!(draft["tools"], json!(["Brain"]));
    assert_eq!(draft["rules"], json!(["Be polite."]));
    assert_eq!(draft["schedules"], json!([{"name": "Weekly", "at": "09:00", "days": [0], "prompt": "Check"}]));
    assert_eq!(draft["dropped"], json!(["Moneybot", "Computer", "Teleport", "Bad time"]));
    denied(422, drafting::read("I would rather not."));
}

#[test]
fn a_monthly_time_from_the_hire_sheet_is_added_with_the_words_for_the_agent_that_runs_it() {
    let job = SPECIALISTS.iter().find(|s| s.time.as_ref().is_some_and(|t| t.month_day.is_some())).unwrap();
    let time = job.time.as_ref().unwrap();
    // What the sheet sends for a time it took from a ready-made job.
    let sheet = json!({"name": time.name, "at": time.at, "days": time.days, "monthDay": time.month_day,
        "prompt": time.prompt, "local": time.local});
    let case = Case::with(Config {
        models: RwLock::new(vec!["Local tools".into(), "Ollama · example".into()]),
        ..Config::default()
    });
    for (name, model, said) in [("Plain", "Local tools", &time.local), ("Modelled", "Ollama · example", &time.prompt)] {
        let agent = case.hire(name, json!({"model": model, "schedules": [sheet], "zone": "UTC"}));
        let saved = case.items("schedule").into_iter().find(|s| s.text("agent") == agent.id).unwrap();
        assert_eq!((saved.text("frequency"), saved.int("monthDay")), ("Monthly", time.month_day.unwrap()));
        assert_eq!((saved.text("prompt"), saved.has("enabled")), (said.as_str(), false));
    }
}
