//! "Draft it with Mercury": a real run, and only a draft that names its sources is offered.

use crate::jobs_base;

use jobs_base::{Crew, FIXTURE, Reply, status};
use serde_json::json;

fn ask() -> serde_json::Value {
    json!({"area": "Business", "slot": "What we sell"})
}

fn crew(model: &str) -> Crew {
    let crew = Crew::new();
    crew.change(&crew.lead, json!({"model": model}));
    crew
}

#[test]
fn a_draft_with_its_sources_waits_in_to_review() {
    let crew = crew(FIXTURE);
    crew.note("We sell audits to small firms.", "");
    crew.script.replies.lock().unwrap().push_back(Reply::Text("We sell audits [1]."));
    let job = crew.entry(crew.act("brain.draft", ask()));
    let job = crew.settle(&job);
    assert_eq!(job.text("status"), "completed", "{}", job.text("result"));
    assert!(crew.last_request().contains("[1] We sell audits to small firms."));
    let draft = crew.load(job.text("output"));
    assert_eq!((draft.text("state"), draft.text("slot")), ("pending", "What we sell"));
    assert_eq!(draft.text("text"), "We sell audits [1].\n\nSources:\n[1] We sell audits to small firms.");
    assert_eq!(status(crew.act("brain.draft", ask())), 409);
}

#[test]
fn a_draft_without_a_source_is_not_offered() {
    for said in ["We sell everything.", "We sell everything [7].", "NOTHING"] {
        let crew = crew(FIXTURE);
        crew.note("We sell audits.", "");
        crew.script.replies.lock().unwrap().push_back(Reply::Text(said));
        let job = crew.entry(crew.act("brain.draft", ask()));
        assert_eq!(crew.settle(&job).text("status"), "failed", "{said}");
        assert_eq!(crew.items("knowledge").len(), 1, "{said}");
    }
}

#[test]
fn pressing_twice_makes_one_job() {
    let crew = crew(FIXTURE);
    crew.note("We sell audits.", "");
    let first = crew.entry(crew.act("brain.draft", ask()));
    let second = crew.entry(crew.act("brain.draft", ask()));
    assert_eq!(first.id, second.id);
    assert_eq!(crew.items("job").len(), 1);
}

#[test]
fn without_a_model_or_anything_saved_there_is_no_job() {
    let none = crew("Local tools");
    none.note("We sell audits.", "");
    assert_eq!(status(none.act("brain.draft", ask())), 422);
    let empty = crew(FIXTURE);
    assert_eq!(status(empty.act("brain.draft", ask())), 422);
    assert!(none.items("job").is_empty() && empty.items("job").is_empty());
}

#[test]
fn a_draft_made_from_anything_private_stays_private() {
    let crew = crew(FIXTURE);
    crew.note("We plan to close one office.", "");
    let shared = crew.note("We sell audits to small firms.", "");
    crew.sql("UPDATE entries SET scope='workspace', updated=updated+1000 WHERE id=?", [&shared.id]);
    // Only the shared source is cited, but the model was given both.
    crew.script.replies.lock().unwrap().push_back(Reply::Text("We sell audits [1]."));
    let job = crew.entry(crew.act("brain.draft", ask()));
    let job = crew.settle(&job);
    assert_eq!(job.text("status"), "completed", "{}", job.text("result"));
    assert_eq!(crew.load(job.text("output")).scope, "private");
}

#[test]
fn a_draft_is_written_from_the_sources_alone() {
    let crew = crew(FIXTURE);
    crew.note("We sell audits to small firms.", "");
    crew.script.replies.lock().unwrap().push_back(Reply::Text("Noted."));
    let said = crew.send("Our unannounced plan is to move to Porto.");
    assert_eq!(crew.settle(&said).text("status"), "completed");
    let page = crew.create("artifact", json!({"type": "Pages", "name": "Salaries", "text": "Ana earns a lot."}));
    crew.change(&crew.lead, json!({"references": [page.id]}));
    crew.script.replies.lock().unwrap().push_back(Reply::Text("We sell audits [1]."));
    let job = crew.entry(crew.act("brain.draft", ask()));
    assert_eq!(crew.settle(&job).text("status"), "completed");
    let asked = crew.last_request();
    assert!(!asked.contains("Porto") && !asked.contains("Ana earns"), "{asked}");
}
