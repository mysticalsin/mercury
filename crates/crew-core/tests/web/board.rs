//! The proof of a card about a web page: Mercury reads the page again itself.

use std::time::{Duration, Instant};

use crew_core::{Entry, now};
use serde_json::json;

use crate::case::{Case, OWNER, with};

/// Tick until the card waits for a person.
fn asked(c: &Case, card: &Entry) -> Entry {
    let limit = Instant::now() + Duration::from_secs(20);
    loop {
        c.tick(now());
        let card = c.get(&card.id);
        if card.has("decide") {
            return card;
        }
        assert!(Instant::now() < limit, "{:?}", card.data);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_page_is_read_again_and_one_that_is_gone_is_not_proof() {
    let c = Case::new();
    let lead = c.lead.id.clone();
    let room = json!({"name": "Site", "agents": [lead], "lead": lead, "members": [], "shared": false,
        "location": "Local", "permission": "Ask me first"});
    let room = c.entry(&c.act("room.save", room));
    let card = |path: &str| {
        let fields = json!({"id": room.id, "version": c.get(&room.id).version, "title": "Publish the guide",
            "done": "it is online", "who": OWNER, "proof": "page", "address": c.site.url(path)});
        let card = c.entry(&c.act("card.add", fields));
        c.entry(&c.act("card.hand-in", with(&card, json!({"note": "It is up."}))))
    };
    let up = asked(&c, &card("/guide"));
    assert!(c.site.paths().contains(&"/guide".to_string()), "{:?}", c.site.paths());
    assert_eq!(up.get("proof")["name"], "Trail guide, read again");
    // No agent here can check it, and the person may not accept their own work.
    assert!(c.try_act("card.decide", with(&up, json!({"choice": "accept"}))).is_err());
    assert_ne!(up.text("state"), "done");

    c.site.status(503);
    let gone = asked(&c, &card("/gone"));
    assert!(!gone.has("proof") && gone.text("why").starts_with("The page could not be read."), "{:?}", gone.data);
}
