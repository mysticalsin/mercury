//! A long message with the question at its end, as one types it under a pasted text.

use crew_core::retrieval::{self, Origin, Source, Weights};
use serde_json::json;

#[test]
fn what_stands_at_the_end_of_a_long_message_is_still_looked_for() {
    let page: String = (0..250).map(|n| format!("page{n} ")).collect();
    let note: String = (0..200).map(|n| format!("note{n} ")).collect();
    let source = Source { store: "note".into(), id: "n".into(), version: json!(1), title: "Page".into(), labels: String::new(),
        text: page.clone(), path: String::new(), date: 0, readers: "yours".into(), origin: Origin::Yours, vectors: None };
    let hits = retrieval::rank(&[source], None, &format!("{note}\n\n{page}"), Weights::default(), false, 5);
    assert_eq!(hits.len(), 1, "the page pasted at the end was not looked for");
}
