//! Daily checks of personal notes against newer account facts.

use crate::jobs_base;

use crew_core::{Entry, execute, note_checks};
use jobs_base::{Crew, OTHER, OWNER, rev, status};
use serde_json::{Value, json};

const ADMIN: &str = "admin@example.invalid";
const NOTE: &str = "Cedar Books gets 15% off.";

struct Checks {
    crew: Crew,
    clock: std::cell::Cell<i64>,
}

impl std::ops::Deref for Checks {
    type Target = Crew;
    fn deref(&self) -> &Crew {
        &self.crew
    }
}

fn setup() -> Checks {
    Checks { crew: Crew::new(), clock: std::cell::Cell::new(crew_core::now()) }
}

impl Checks {
    fn add_as(&self, actor: &str, data: Value) -> Entry {
        self.clock.set(self.clock.get() + 100);
        let mut data = data;
        if data.get("text").is_none() {
            data["text"] = NOTE.into();
        }
        let item = self.entry_of(actor, self.act_as(actor, "brain.add", data));
        // Order in time matters: an account must be newer than a note to correct it.
        self.sql("UPDATE entries SET updated=? WHERE id=?", rusqlite::params![self.clock.get(), item.id]);
        self.entry_of(actor, Ok(json!({"id": item.id})))
    }

    fn entry_of(&self, actor: &str, value: crew_core::Result<Value>) -> Entry {
        let id = value.unwrap()["id"].as_str().unwrap().to_string();
        self.store.view(&self.wid, actor, |ctx| ctx.find(&id)).unwrap()
    }

    fn add(&self) -> Entry {
        self.add_as(OWNER, json!({}))
    }

    fn account(&self, more: Value) -> Entry {
        let mut data = json!({"title": "Cedar Books", "slot": "Accounts", "area": "Customers",
            "text": "Discount: 10%", "scope": "workspace"});
        data.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        self.add_as(OWNER, data)
    }

    fn notices(&self, actor: &str) -> Vec<Value> {
        let cards = |ctx: &crew_core::Ctx| {
            let all = ctx.everything()?;
            Ok(crew_core::attention::notices(ctx, &all)?.iter().map(Entry::view).collect())
        };
        self.store.view(&self.wid, actor, cards).unwrap()
    }

    fn checks(&self, actor: &str) -> Vec<Value> {
        self.store.write(|db| note_checks::tick(db, &self.store.config, self.clock.get())).unwrap();
        self.notices(actor)
    }

    fn decide(&self, actor: &str, check: &Value, choice: &str) -> crew_core::Result<Value> {
        self.act_as(actor, "note.decide", json!({"id": check["id"], "choice": choice}))
    }

    fn add_admin(&self) {
        let account = "INSERT INTO accounts(address,name) VALUES(?,'x')";
        self.sql(account, [ADMIN]);
        let member = "INSERT INTO members(workspace,address,role) VALUES(?,?,'admin')";
        self.sql(member, [self.wid.as_str(), ADMIN]);
    }
}

#[test]
fn a_private_note_is_offered_only_to_its_writer_and_updating_keeps_its_history() {
    let c = setup();
    c.join();
    let note = c.add_as(OTHER, json!({}));
    let account = c.account(json!({}));
    assert!(c.checks(OWNER).is_empty());
    let [check] = <[Value; 1]>::try_from(c.checks(OTHER)).unwrap();
    assert_eq!((check["previous"].as_str(), check["current"].as_str()), (Some("15%"), Some("10%")));
    assert_eq!(check["corrected"], "Cedar Books gets 10% off.");
    assert_eq!(status(c.decide(OWNER, &check, "update")), 404);
    let applied = c.decide(OTHER, &check, "update").unwrap();
    assert_eq!(applied["text"], check["corrected"]);
    assert_eq!(applied["title"], applied["text"]);
    assert!(c.checks(OTHER).is_empty());
    assert_eq!(status(c.decide(OTHER, &check, "discard")), 409);
    let history = c.store.view(&c.wid, OTHER, |ctx| crew_core::library::versions(ctx, &note.id)).unwrap();
    assert_eq!(serde_json::to_value(history).unwrap()[0]["values"]["text"], note.text("text"));
    assert_eq!(c.load(&account.id).text("text"), "Discount: 10%");
}

#[test]
fn hidden_duplicate_disabled_or_replaced_facts_are_never_applied() {
    let c = setup();
    let (agent, _) = c.hire("Scout", json!({"shared": true}));
    c.add();
    c.account(json!({"scope": "private"}));
    c.account(json!({"agent": agent.id}));
    c.account(json!({"sourceType": "Imported"}));
    assert!(c.checks(OWNER).is_empty());
    let fact = c.account(json!({}));
    let check = c.checks(OWNER).remove(0);
    let another = c.account(json!({}));
    assert!(c.checks(OWNER).is_empty());
    assert_eq!(status(c.decide(OWNER, &check, "update")), 409);
    c.act("brain.delete", rev(&c.load(&another.id), json!({}))).unwrap();
    assert_eq!(c.checks(OWNER)[0]["id"], check["id"]);
    let source = c.load(fact.text("source"));
    let off = c.entry(c.act("source.toggle", rev(&source, json!({"enabled": false}))));
    assert!(c.notices(OWNER).is_empty());
    assert_eq!(status(c.decide(OWNER, &check, "update")), 409);
    c.act("source.toggle", rev(&off, json!({"enabled": true}))).unwrap();
    let edit = json!({"title": "Cedar Books", "area": "Customers", "slot": "Accounts", "text": "Discount: 9%"});
    c.act("brain.edit", rev(&c.load(&fact.id), edit)).unwrap();
    assert_eq!(status(c.decide(OWNER, &check, "update")), 409);
}

#[test]
fn a_discarded_check_stays_away_and_at_most_three_arrive_a_day_two_hours_apart() {
    let c = setup();
    for i in 0..5 {
        c.add_as(OWNER, json!({"title": format!("Reminder {i}")}));
    }
    c.account(json!({}));
    // One question at a time, and the next no sooner than two hours later.
    let mut first = Vec::new();
    for _ in 0..3 {
        let found = c.checks(OWNER);
        assert_eq!(found.len(), 1);
        c.decide(OWNER, &found[0], "discard").unwrap();
        first.extend(found);
        c.clock.set(c.clock.get() + 2 * 3_600_000 - 1);
        assert!(c.checks(OWNER).is_empty());
        c.clock.set(c.clock.get() + 1);
    }
    assert!(c.checks(OWNER).is_empty(), "a fourth within a day");
    c.clock.set(c.clock.get() + note_checks::DAY);
    assert_eq!(c.checks(OWNER).len(), 1);
    c.clock.set(c.clock.get() + 2 * 3_600_000);
    let second = c.checks(OWNER);
    assert_eq!(second.len(), 2);
    assert!(second.iter().all(|s| first.iter().all(|f| f["note"] != s["note"])));
    assert!(c.items("knowledge").iter().filter(|k| !k.has("slot")).all(|k| k.text("text") == NOTE));
    assert_eq!(c.inbox(OWNER)["ids"].as_array().unwrap().len(), 2);
    let brief = c.settle(&c.send("what needs me"));
    assert!(brief.text("result").contains("Check a note"), "{}", brief.text("result"));
}

#[test]
fn a_shared_note_goes_to_managers_without_a_correction_and_stops_with_the_role() {
    let c = setup();
    c.join();
    c.add_admin();
    c.add_as(OWNER, json!({"scope": "workspace"}));
    c.account(json!({}));
    assert!(c.checks(OTHER).is_empty());
    let manager = c.checks(ADMIN).remove(0);
    assert_eq!(manager["corrected"], "");
    assert_eq!(status(c.decide(ADMIN, &manager, "update")), 403);
    c.act("people.role", json!({"address": ADMIN, "role": "member"})).unwrap();
    assert!(c.checks(ADMIN).is_empty());
    assert_eq!(status(c.decide(ADMIN, &manager, "discard")), 403);
    assert_ne!(c.checks(OWNER)[0]["corrected"], "");
}

#[test]
fn a_newer_note_is_left_alone_and_leaving_or_deleting_cleans_up() {
    let c = setup();
    c.join();
    c.account(json!({}));
    c.add_as(OTHER, json!({}));
    assert!(c.checks(OTHER).is_empty());
    c.add_as(OTHER, json!({"text": "Larch gets 30% off."}));
    c.account(json!({"title": "Larch"}));
    let check = c.checks(OTHER).remove(0);
    c.act("people.remove", json!({"address": OTHER})).unwrap();
    let back = "INSERT INTO members(workspace,address,role) VALUES(?,?,'member')";
    c.sql(back, [c.wid.as_str(), OTHER]);
    assert_eq!(status(c.decide(OTHER, &check, "update")), 404);
    let revision: i64 = c
        .store
        .read(|db| Ok(db.query_row("SELECT revision FROM workspaces WHERE id=?", [&c.wid], |r| r.get(0))?))
        .unwrap();
    let delete = |ctx: &crew_core::Ctx| execute(ctx, "workspace.delete", json!({"name": "Studio", "revision": revision}));
    c.store.edit(&c.wid, OWNER, delete).unwrap();
    let left: i64 = c
        .store
        .read(|db| {
            assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
            Ok(db.query_row("SELECT count(*) FROM comparison_queue", [], |r| r.get(0))?)
        })
        .unwrap();
    assert_eq!(left, 0);
}
