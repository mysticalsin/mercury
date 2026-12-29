//! The first connected model: offered once to the agents that are still on Local tools.

use crate::jobs_base;

use jobs_base::{Crew, FIXTURE, OTHER, OWNER, status};
use serde_json::{Value, json};

const OWN: &str = "Cloud · fixture";

fn team() -> Crew {
    let crew = Crew::new();
    crew.hire("Writer", json!({}));
    crew.hire("Reader", json!({}));
    crew
}

fn offer(crew: &Crew, yes: bool) -> Value {
    crew.act("models.offer", json!({"model": FIXTURE, "yes": yes})).unwrap()
}

fn model(crew: &Crew, id: &str) -> String {
    crew.load(id).text("model").to_string()
}

fn answered(crew: &Crew, actor: &str) -> Value {
    crew.store.view(&crew.wid, actor, |ctx| Ok(crew_core::settings::member(ctx)?["modelOffer"].clone())).unwrap()
}

fn hired(crew: &Crew) -> String {
    let made = crew.act("agent.hire", json!({"name": "Later", "title": "Assistant", "purpose": "Review notes."}));
    model(crew, made.unwrap()["id"].as_str().unwrap())
}

#[test]
fn a_yes_gives_three_agents_the_model_and_all_three_answer_with_it() {
    let crew = team();
    let done = offer(&crew, true);
    assert_eq!(done["agents"].as_array().unwrap().len(), 3);
    assert_eq!(answered(&crew, OWNER), "yes");
    for agent in crew.items("agent") {
        assert_eq!(agent.text("model"), FIXTURE, "{}", agent.text("name"));
        let thread = crew.items("thread").into_iter().find(|t| t.text("target") == agent.id).unwrap();
        let job = crew.entry(crew.try_send("Hello", json!({"thread": thread.id})));
        let job = crew.settle(&job);
        assert_eq!(job.text("model"), FIXTURE, "{}", agent.text("name"));
    }
    assert!(crew.script.requests.lock().unwrap().len() >= 3);
    assert_eq!(hired(&crew), FIXTURE);
}

#[test]
fn a_no_is_kept_and_changes_nothing() {
    let crew = team();
    offer(&crew, false);
    assert_eq!(answered(&crew, OWNER), "no");
    assert!(crew.items("agent").iter().all(|a| a.text("model") == "Local tools"));
    assert_eq!(hired(&crew), "Local tools");
}

#[test]
fn an_agent_with_a_model_of_its_own_is_left_alone() {
    let crew = team();
    let (own, _) = crew.hire("Analyst", json!({"model": OWN}));
    let done = offer(&crew, true);
    assert_eq!(done["agents"].as_array().unwrap().len(), 3);
    assert_eq!(model(&crew, &own.id), OWN);
}

#[test]
fn a_member_decides_only_for_their_own_agents() {
    let crew = team();
    crew.join();
    crew.act_as(OTHER, "models.offer", json!({"model": FIXTURE, "yes": true})).unwrap();
    assert_eq!(answered(&crew, OTHER), "yes");
    assert!(crew.items("agent").iter().all(|a| a.text("model") == "Local tools"));
    assert_eq!(hired(&crew), "Local tools");
    let theirs = crew.act_as(OTHER, "agent.hire", json!({"name": "Mine", "title": "Assistant", "purpose": "Notes."}));
    let held = crew.store.view(&crew.wid, OTHER, |ctx| ctx.find(theirs.unwrap()["id"].as_str().unwrap()));
    assert_eq!(held.unwrap().text("model"), FIXTURE);
}

#[test]
fn only_a_connected_model_can_be_given() {
    let crew = team();
    for model in ["Local tools", "Ollama · never connected"] {
        assert_eq!(status(crew.act("models.offer", json!({"model": model, "yes": true}))), 422);
    }
    assert_eq!(answered(&crew, OWNER), "");
}
