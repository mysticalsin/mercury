//! A new agent's suggested first task is an offer. Only an accepted message uses it up.

use crate::jobs_base;

use jobs_base::{Crew, status};
use serde_json::json;

#[test]
fn a_refused_message_keeps_the_offer_and_an_accepted_one_uses_it_once() {
    let c = Crew::new();
    let (_, thread) = c.hire("Company writer", json!({}));
    let thread = c.change(&thread, json!({"firstJob": "Company writer"}));
    let twice = json!({"thread": thread.id, "attachments": ["a", "a"]});
    assert_eq!(status(c.try_send("/summary", twice)), 422);
    assert_eq!(c.get(&thread), thread);
    let job = c.send_with("/search voice", json!({"thread": thread.id}));
    assert!(!c.get(&thread).has("firstJob"));
    assert_eq!(c.advance(&job).text("status"), "completed");
    assert_eq!(c.items("job").len(), 1);
    let after = c.get(&thread).version;
    c.send_with("/today", json!({"thread": thread.id}));
    assert_eq!(c.get(&thread).version, after);
}

#[test]
fn a_scheduled_run_leaves_the_offer_for_the_person() {
    let c = Crew::new();
    let main = c.change(&c.main, json!({"firstJob": "Company writer"}));
    c.advance(&c.occurrence(&c.schedule("/draft Weekly | Review"), None));
    assert_eq!(c.get(&main), main);
}
