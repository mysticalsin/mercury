//! A first visit spans identities, sites and multiple linked agents.

use std::sync::RwLock;

use crew_core::{Config, execute, settings, workspaces};
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, denied, rev};

const SITE: &str = "https://example.invalid";

fn case(sites: &[&str]) -> Case {
    Case::with(Config {
        models: RwLock::new(vec!["Local tools".into(), "Ollama · example".into()]),
        sites: sites.iter().map(|s| s.to_string()).collect(),
        ..Config::default()
    })
}

impl Case {
    fn done(&self, actor: &str) -> Value {
        self.open(actor, |ctx| Ok(settings::personal(ctx)?["setup"].clone())).unwrap()
    }
    fn company(&self) -> Value {
        self.open(OWNER, |ctx| Ok(ctx.options.get("website").cloned().unwrap_or(json!("")))).unwrap()
    }
}

#[test]
fn installs_in_order_once_per_person_and_consumes_one_card_at_a_time() {
    let case = case(&["https://site.invalid"]);
    case.join(OTHER, "member");
    let result = case.act(
        "setup.finish",
        json!({
            "model": "Ollama · example", "mercuryVersion": case.lead.version,
            "templates": ["Weekly numbers", "Company writer"], "apps": ["Stripe", "Slack"],
        }),
    );
    assert_eq!(case.done(OWNER), true);
    // The chosen apps are kept beyond the card, so a repeat of setup starts with them.
    let chosen = |case: &Case| case.open(OWNER, |ctx| Ok(settings::member(ctx)?["apps"].clone())).unwrap();
    assert_eq!(chosen(&case), json!(["Stripe", "Slack"]));
    // Command J hires, so no other shortcut may take it.
    let taken = json!({"group": "personal", "values": {"captureKey": "Meta+J"}});
    denied(422, case.try_act("settings", OWNER, taken));
    denied(422, case.try_act("settings", OWNER, json!({"group": "personal", "values": {"setup": false}})));
    assert_eq!(case.done(OTHER), false);
    assert!(case.items_as(OTHER, "welcome").is_empty());
    assert_eq!(case.items_as(OTHER, "agent").len(), 1);
    let hired: Vec<_> =
        result["agents"].as_array().unwrap().iter().map(|id| case.get(id.as_str().unwrap())).collect();
    assert_eq!([hired[0].text("name"), hired[1].text("name")], ["Weekly numbers", "Company writer"]);
    assert_eq!([hired[0].text("setup"), hired[1].text("setup")], ["apps", "schedule"]);
    assert!(case.items("agent").iter().all(|a| a.text("model") == "Ollama · example"));
    assert_eq!(case.items("thread").len(), 3);
    assert!(case.items("job").is_empty());
    assert!(case.items("schedule").iter().all(|s| !s.has("enabled")));
    let card = case.items("welcome").remove(0);
    denied(404, case.try_act("setup.next", OTHER, rev(&card)));
    case.act("setup.next", rev(&card));
    denied(409, case.try_act("setup.next", OWNER, rev(&card)));
    for remaining in [&["Stripe", "Slack"][..], &["Stripe", "Slack"], &["Slack"]] {
        let plan = case.get(&card.id);
        assert_eq!(plan.strings("apps"), remaining);
        case.act("setup.next", rev(&plan));
    }
    assert!(case.items("welcome").is_empty());
    assert_eq!(chosen(&case), json!(["Stripe", "Slack"]));
    assert_eq!(case.items("agent").len(), 3);
    let second = case.store.write(|db| workspaces::create_workspace(db, &case.store.config, OWNER, "Other")).unwrap();
    let again = case.store.edit(&second, OWNER, |ctx| {
        execute(ctx, "setup.finish", json!({"templates": ["Research partner"]}))
    });
    denied(409, again);
    case.act_as(OTHER, "setup.finish", json!({}));
    assert_eq!(case.done(OTHER), true);
}

#[test]
fn disabled_or_unselected_read_no_implicit_work_and_role_checks() {
    let case = case(&["https://other.invalid"]);
    case.join(OTHER, "member");
    denied(403, case.try_act("setup.finish", OTHER, json!({"website": SITE})));
    denied(403, case.try_act("setup.finish", OWNER, json!({"website": SITE, "readSite": true})));
    assert_eq!((case.done(OWNER), case.company()), (json!(false), json!("")));
    case.act("setup.finish", json!({"website": SITE}));
    for kind in ["website", "welcome", "auditPlan"] {
        assert!(case.items(kind).is_empty(), "{kind}");
    }
    assert_eq!(case.company(), SITE);
}

#[test]
fn all_effects_roll_back_on_late_conflict() {
    let case = case(&[SITE]);
    case.hire("company writer", json!({}));
    let finish = |extra: Value| {
        let mut data = json!({"website": SITE, "readSite": true});
        data.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        case.try_act("setup.finish", OWNER, data)
    };
    for bad in [
        json!({"apps": ["Stripe", "Stripe"]}),
        json!({"apps": ["Unlisted"]}),
        json!({"templates": ["Company writer", "Company writer"]}),
        json!({"templates": ["Research partner", "Company writer"]}),
        json!({"model": "Hosted"}),
        json!({"website": format!("{SITE}?query")}),
    ] {
        denied(422, finish(bad));
    }
    denied(409, finish(json!({"previousSite": "other"})));
    denied(409, finish(json!({"model": "Local tools", "mercuryVersion": 91})));
    assert_eq!((case.done(OWNER), case.company()), (json!(false), json!("")));
    assert!(case.items("website").is_empty());
    assert_eq!(case.items("agent").len(), 2);
    let answer = finish(json!({})).unwrap();
    let plan = case.get(answer["site"].as_str().unwrap());
    assert_eq!((plan.text("status"), plan.text("cadence")), ("queued", "By hand"));
    assert_eq!(case.items("welcome")[0].text("site"), plan.id);
    assert!(case.items("knowledge").is_empty());
}

#[test]
fn a_site_read_during_setup_is_not_added_twice_when_setup_ends() {
    let case = case(&[SITE]);
    let read = case.act("company.site", json!({"url": SITE}));
    let data = json!({"website": SITE, "previousSite": SITE, "readSite": true});
    let done = case.act("setup.finish", data);
    assert_eq!(done["site"], read["site"]);
    assert_eq!(case.items("website").len(), 1);
    assert_eq!(case.company(), SITE);
}

#[test]
fn a_time_offered_in_first_run_is_saved_in_the_windows_time_zone() {
    let case = case(&[]);
    case.act("setup.finish", json!({"templates": ["Collections"], "zone": "America/Toronto"}));
    assert_eq!(case.items("schedule")[0].text("zone"), "America/Toronto");
}
