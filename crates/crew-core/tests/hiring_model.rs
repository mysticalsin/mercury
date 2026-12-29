//! What a model is told about a hired agent: the moments it stops at and the pages it reads first.

use crate::jobs_base;

use jobs_base::{Crew, FIXTURE, Reply};
use serde_json::json;

#[test]
fn switched_on_stops_and_reference_pages_reach_the_model_and_a_gone_page_is_reported() {
    let c = Crew::new();
    let kept = c.file("Price rules", "Never discount more than five percent.");
    let gone = c.file("Old notes", "Obsolete.");
    let stops = json!([{"text": "Sending a quote", "on": true}, {"text": "Booking a room", "on": false}]);
    c.change(&c.lead, json!({"model": FIXTURE, "stops": stops, "references": [kept.id, gone.id]}));
    c.store.edit(&c.wid, jobs_base::OWNER, |ctx| ctx.delete(&ctx.find(&gone.id)?)).unwrap();
    c.script.replies.lock().unwrap().push_back(Reply::Text("Done."));

    let job = c.settle(&c.send("Check this offer"));

    assert_eq!(job.text("status"), "completed");
    let asked = c.last_request();
    assert!(asked.contains("stop, ask the person and wait for a yes:\n- Sending a quote"), "{asked}");
    assert!(!asked.contains("Booking a room"));
    assert!(asked.contains("## Price rules\nNever discount more than five percent."), "{asked}");
    assert!(!asked.contains("Obsolete"));
    let steps: Vec<&str> = job.items("steps").iter().filter_map(|s| s["text"].as_str()).collect();
    assert!(steps.contains(&"Read 1 reference page"), "{steps:?}");
    assert!(steps.contains(&"Skipped 1 reference page that was removed or made private"), "{steps:?}");
}
