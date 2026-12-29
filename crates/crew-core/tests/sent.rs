//! What a person's Mac sends to the company: one item however often it is sent, both kept when both
//! sides changed it, and nothing left after it is taken back.

use crew_core::library::Share;
use crew_core::sent::{Item, put};
use crew_core::{Ctx, Entry};
use serde_json::{Value, json};

use crate::jobs_base::{Crew, OTHER, OWNER, rev};

const FROM: &str = "0123456789abcdef";

fn send(crew: &Crew, who: &str, text: &str) -> Value {
    let item = Item { from: FROM.into(), title: "Offer".into(), text: text.into(), share: Share::Workspace, area: String::new(), slot: String::new(), file: None };
    crew.store.edit(&crew.wid, who, |ctx: &Ctx| put(ctx, item)).unwrap()
}

fn brain(crew: &Crew) -> Vec<Entry> {
    crew.items("knowledge")
}

#[test]
fn what_is_sent_twice_is_one_item_and_a_new_version_takes_its_place() {
    let crew = Crew::new();
    let first = send(&crew, OWNER, "Version one");
    assert_eq!(first["outcome"], "new");
    let again = send(&crew, OWNER, "Version one");
    assert_eq!((again["outcome"].as_str(), &again["id"]), (Some("same"), &first["id"]));
    let new = send(&crew, OWNER, "Version two");
    assert_eq!((new["outcome"].as_str(), &new["id"]), (Some("updated"), &first["id"]));
    let held = brain(&crew);
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].text("text"), "Version two");
    assert_eq!(crew.items("source").len(), 1);
}

#[test]
fn when_it_was_changed_on_the_server_too_both_are_kept() {
    let crew = Crew::new();
    send(&crew, OWNER, "Version one");
    let item = brain(&crew)[0].clone();
    crew.act("brain.edit", rev(&item, json!({"text": "Changed here", "title": "Offer"}))).unwrap();
    let both = send(&crew, OWNER, "Changed on the Mac");
    assert_eq!(both["outcome"], "both");
    let mut texts: Vec<String> = brain(&crew).iter().map(|item| item.text("text").to_string()).collect();
    texts.sort();
    assert_eq!(texts, ["Changed here", "Changed on the Mac"]);
    // The newest is the one a later version replaces.
    assert_eq!(send(&crew, OWNER, "Third")["outcome"], "updated");
    assert_eq!(brain(&crew).len(), 2);
}

#[test]
fn taking_back_removes_every_copy_the_sender_put_there_and_nothing_else() {
    let crew = Crew::new();
    crew.join();
    send(&crew, OTHER, "Theirs");
    send(&crew, OWNER, "Mine");
    let mine = brain(&crew).into_iter().find(|item| item.text("text") == "Mine").unwrap();
    crew.act("brain.edit", rev(&mine, json!({"text": "Mine, edited", "title": "Offer"}))).unwrap();
    send(&crew, OWNER, "Mine, newer");
    let removed = crew.act("sent.take", json!({"from": FROM})).unwrap();
    assert_eq!(removed["removed"], 2);
    let left: Vec<Entry> = crew.items_of_everyone("knowledge");
    assert_eq!(left.len(), 1, "what another person sent stays");
    assert_eq!(left[0].text("text"), "Theirs");
    assert_eq!(crew.items_of_everyone("source").len(), 1);
}

#[test]
fn what_a_member_sends_to_everyone_waits_for_a_yes_like_any_suggestion() {
    let crew = Crew::new();
    crew.join();
    assert_eq!(send(&crew, OTHER, "Suggestion")["waits"], true);
}

fn send_to(crew: &Crew, who: &str, text: &str, share: Share) -> Value {
    let item = Item { from: FROM.into(), title: "Offer".into(), text: text.into(), share, area: String::new(), slot: String::new(), file: None };
    crew.store.edit(&crew.wid, who, |ctx: &Ctx| put(ctx, item)).unwrap()
}

#[test]
fn choosing_only_you_on_a_new_send_takes_it_from_everyone_else() {
    let crew = Crew::new();
    crew.join();
    send_to(&crew, OWNER, "Version one", Share::Workspace);
    let same = send_to(&crew, OWNER, "Version one", Share::Private);
    assert_eq!(same["outcome"], "updated");
    assert!(brain(&crew).iter().all(|item| item.scope == "private"));
    assert!(crew.items("source").iter().all(|source| source.scope == "private"));

    // New text for everyone again, then new text for the person only.
    send_to(&crew, OWNER, "Version one", Share::Workspace);
    send_to(&crew, OWNER, "Version two", Share::Private);
    let held = brain(&crew);
    assert_eq!((held[0].scope.as_str(), held[0].text("text")), ("private", "Version two"));

    // A version kept because it was changed there is narrowed too.
    send_to(&crew, OWNER, "Version two", Share::Workspace);
    let item = brain(&crew)[0].clone();
    crew.act("brain.edit", rev(&item, json!({"text": "Changed there", "title": "Offer"}))).unwrap();
    assert_eq!(send_to(&crew, OWNER, "Mine now", Share::Private)["outcome"], "both");
    assert_eq!(brain(&crew).len(), 2);
    assert!(brain(&crew).iter().all(|item| item.scope == "private"));
}

#[test]
fn a_member_who_then_shares_it_with_everyone_waits_for_a_yes() {
    let crew = Crew::new();
    crew.join();
    assert_eq!(send_to(&crew, OTHER, "Mine", Share::Private)["waits"], false);
    let shared = send_to(&crew, OTHER, "Mine", Share::Workspace);
    assert_eq!((shared["outcome"].as_str(), shared["waits"].as_bool()), (Some("updated"), Some(true)));
    assert_eq!(brain(&crew)[0].scope, "workspace");
    let narrowed = send_to(&crew, OTHER, "Mine", Share::Private);
    assert_eq!(narrowed["waits"], false);
}

#[test]
fn the_two_kept_versions_can_be_told_apart() {
    let crew = Crew::new();
    send(&crew, OWNER, "Version one");
    let item = brain(&crew)[0].clone();
    crew.act("brain.edit", rev(&item, json!({"text": "Changed here", "title": "Offer"}))).unwrap();
    send(&crew, OWNER, "Changed on the Mac");
    let mut titles: Vec<String> = brain(&crew).iter().map(|item| item.text("title").to_string()).collect();
    titles.sort();
    assert_eq!(titles, ["Offer", "Offer (edited here)"]);
}

#[test]
fn versions_kept_one_after_another_keep_names_of_their_own() {
    let crew = Crew::new();
    send(&crew, OWNER, "Version one");
    for next in ["Version two", "Version three"] {
        let current = brain(&crew).into_iter().find(|item| item.text("title") == "Offer").unwrap();
        crew.act("brain.edit", rev(&current, json!({"text": format!("Changed here before {next}"), "title": "Offer"}))).unwrap();
        send(&crew, OWNER, next);
    }
    let mut titles: Vec<String> = brain(&crew).iter().map(|item| item.text("title").to_string()).collect();
    titles.sort();
    assert_eq!(titles, ["Offer", "Offer (edited here 2)", "Offer (edited here)"]);
}
