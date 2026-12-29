//! The import transaction accepts reviewed text only.

use serde_json::{Value, json};

use crate::case::{OTHER, OWNER};
use crate::run::Run;

fn role(more: Value) -> Value {
    let mut data = json!({"name": "Trail planner", "purpose": "Prepare a trip plan", "origin": "Agent JSON",
        "instructions": "List a route and a return time."});
    data.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    data
}

fn plan(more: Value) -> Value {
    let mut data = json!({"name": "Brief", "prompt": "/today", "frequency": "Daily", "at": "07:00",
        "zone": "UTC", "reviewed": true});
    data.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    data
}

#[test]
fn unreviewed_or_operational_input_creates_nothing() {
    let run = Run::new();
    for add in [
        json!({"permission": "Just do it"}),
        json!({"location": "Cloud"}),
        json!({"model": "Other"}),
        json!({"tools": ["Brain"]}),
        json!({"scope": "workspace"}),
        json!({"instructions": "password: omit"}),
        json!({"rules": "Use https://person@site.invalid/x"}),
        json!({"purpose": "binary \u{1} text"}),
        json!({"notes": [{"name": "Reference", "text": "Today", "kind": "page", "reviewed": false}]}),
        json!({"schedules": [plan(json!({"enabled": true}))]}),
    ] {
        run.fails(422, OWNER, "agent.import", json!({"roles": [role(add)]}));
    }
    assert_eq!(run.items("agent"), std::slice::from_ref(&run.lead));
}

#[test]
fn a_private_crew_is_created_at_once_with_recurring_plans_off() {
    let run = Run::new();
    run.join(OTHER, "member");
    let notes: Vec<Value> = ["page", "skill"]
        .map(|kind| json!({"name": "Brief", "text": "Bring water.", "kind": kind, "reviewed": true}))
        .into();
    let first = role(json!({ "notes": notes }));
    let mut other = role(json!({"name": "Scout", "schedules": [plan(json!({"zone": "Unknown/place"}))]}));
    run.fails(422, OWNER, "agent.import", json!({"roles": [first, other], "roomName": "Team"}));
    for kind in ["room", "artifact", "schedule", "skill", "agentImport"] {
        assert!(run.items(kind).is_empty(), "{kind}");
    }
    assert_eq!(run.items("thread"), std::slice::from_ref(&run.main));
    other["schedules"] = json!([plan(json!({}))]);
    let result = run.act("agent.import", json!({"roles": [first, other], "roomName": "Team", "lead": 1}));
    let room = run.get(result["target"].as_str().unwrap());
    assert_eq!(run.get(room.text("lead")).text("name"), "Scout");
    assert!(!room.has("shared"));
    assert!(run.items("activation").is_empty());
    assert!(!run.items("schedule")[0].has("enabled"));
    assert_eq!(run.items("artifact")[0].text("agent"), result["roles"][0]["agent"].as_str().unwrap());
    for item in result["roles"].as_array().unwrap() {
        let agent = run.get(item["agent"].as_str().unwrap());
        assert_eq!((agent.text("permission"), agent.scope.as_str()), ("Ask me first", "private"));
        assert!(agent.strings("tools").is_empty() && agent.strings("skills").is_empty());
    }
    for kind in ["room", "artifact", "schedule", "skill", "agentImport"] {
        assert!(run.items_as(OTHER, kind).is_empty(), "{kind}");
    }
    assert!(run.items_as(OTHER, "agent").iter().all(|a| a.owner == OTHER));
}

#[test]
fn an_import_keeps_what_it_left_out_and_the_apps_it_used() {
    let run = Run::new();
    let skill = json!({"name": "Route", "text": "1. Walk it.", "kind": "skill", "reviewed": true,
        "when": "Before a long walk.", "tools": ["Drafts"]});
    let first = role(json!({"origin": "Assistant folder", "apps": ["Slack"], "notes": [skill]}));
    let record = run.act("agent.import", json!({"roles": [first], "omitted": ["run.sh: scripts stay out"]}));
    assert_eq!(record["omitted"], json!(["run.sh: scripts stay out"]));
    assert_eq!(record["roles"][0]["apps"], json!(["Slack"]));
    let agent = run.get(record["roles"][0]["agent"].as_str().unwrap());
    assert_eq!(agent.strings("needs"), ["Slack"]);
    assert!(agent.strings("tools").is_empty(), "an app it used is asked for later, never granted");
    let saved = &run.items("skill")[0];
    assert_eq!((saved.text("when"), saved.strings("tools")), ("Before a long walk.", vec!["Drafts".to_string()]));
    run.fails(422, OWNER, "agent.import", json!({"roles": [role(json!({"apps": ["Nowhere"]}))]}));
}

#[test]
fn hidden_characters_never_reach_an_imported_agent_or_skill() {
    let run = Run::new();
    // Tag characters, a direction mark and a zero width space, then an emoji family and a flag.
    let hidden = "\u{e0073}\u{e0065}\u{202e}\u{200b}";
    let kept = "\u{1f468}\u{200d}\u{1f469} \u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}";
    let text = format!("Walk it{hidden}. {kept}");
    let clean = format!("Walk it. {kept}");
    let skill = json!({"name": format!("Route{hidden}"), "text": text, "kind": "skill", "reviewed": true,
        "when": format!("Before a walk{hidden}.")});
    let page = json!({"name": "Map", "text": text, "kind": "page", "reviewed": true});
    let result = run.act("agent.import", json!({"roles": [role(json!({"instructions": text, "notes": [skill, page]}))]}));
    let made = &result["roles"][0];
    assert_eq!(run.get(made["agent"].as_str().unwrap()).text("instructions"), clean);
    let saved = run.get(made["skills"][0].as_str().unwrap());
    assert_eq!((saved.text("name"), saved.text("when"), saved.text("instructions")), ("Route", "Before a walk.", clean.as_str()));
    let added = run.act("skill.save", json!({"name": format!("Pack{hidden}"), "instructions": text}));
    let added = run.get(added["id"].as_str().unwrap());
    assert_eq!((added.text("name"), added.text("instructions")), ("Pack", clean.as_str()));
}
