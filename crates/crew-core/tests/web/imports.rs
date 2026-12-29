use crew_core::brain::Known;
use crew_core::imports;
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, denied};

fn step(case: &Case) -> bool {
    case.store.write(|db| imports::step(db, &case.store.config)).unwrap()
}

fn control(case: &Case, id: &str, operation: &str) -> Value {
    case.act("import.control", json!({"id": id, "operation": operation}))
}

fn chunks(case: &Case) -> i64 {
    case.store.read(|db| Ok(db.query_row("SELECT count(*) FROM import_chunks", [], |r| r.get(0))?)).unwrap()
}

#[test]
fn a_durable_import_pauses_resumes_deduplicates_and_cancels() {
    let case = Case::new();
    case.join("member");
    let mut memories: Vec<String> = (0..124).map(|n| format!("Decision {n}")).collect();
    memories.push("Decision 0".into());
    let pending = case.act("import.begin", json!({"memories": memories, "scope": "workspace"}));
    let id = pending["id"].as_str().unwrap();
    denied(404, case.try_get(OTHER, id));
    assert!(step(&case));
    assert_eq!(case.get(id).int("processed"), 100);
    control(&case, id, "pause");
    assert!(!step(&case));
    denied(422, case.try_act("import.control", json!({"id": id, "operation": "dismiss"})));
    control(&case, id, "resume");
    assert!(step(&case));
    assert_eq!(chunks(&case), 0);
    let done = case.get(id);
    assert_eq!((done.text("status"), done.int("added"), done.int("skipped")), ("completed", 124, 1));
    assert_eq!(case.open(OTHER, |ctx| ctx.all("knowledge")).unwrap().len(), 124);
    denied(422, case.try_act("import.control", json!({"id": id, "operation": "cancel"})));
    control(&case, id, "dismiss");
    assert!(case.items("import").is_empty());

    let pending = case.act("import.begin", json!({"memories": memories}));
    control(&case, pending["id"].as_str().unwrap(), "cancel");
    assert_eq!(chunks(&case), 0);
    assert!(!step(&case));
}

#[test]
fn an_import_is_checked_and_advances_on_the_worker_tick() {
    let case = Case::new();
    denied(422, case.try_act("import.begin", json!({"memories": []})));
    denied(422, case.try_act("import.begin", json!({"memories": [" ", ""]})));
    denied(422, case.try_act("import.begin", json!({"memories": ["x"], "area": "Nowhere"})));
    denied(422, case.try_act("import.begin", json!({"memories": ["x".repeat(250_001)]})));
    denied(422, case.try_act("import.begin", json!({"memories": ["x"], "scope": "room"})));
    let memories: Vec<String> = (0..350).map(|n| format!("Note {n}")).collect();
    let item = case.entry(&case.act("import.begin", json!({"memories": memories})));
    case.tick(crew_core::now() + 1000);
    let done = case.get(&item.id);
    assert_eq!((done.text("status"), done.int("added")), ("completed", 350));
    assert!(case.items("knowledge").iter().all(|k| k.text("state") == "pending" && k.owner == OWNER));
}

#[test]
fn every_chunk_of_an_import_is_saved_by_itself() {
    let case = Case::new();
    case.sql(
        "CREATE TRIGGER no_room BEFORE INSERT ON entries WHEN NEW.kind='knowledge' AND \
         json_extract(NEW.data,'$.text')='Note 250' BEGIN SELECT RAISE(ABORT,'no room'); END",
    );
    let memories: Vec<String> = (0..350).map(|n| format!("Note {n}")).collect();
    let item = case.entry(&case.act("import.begin", json!({"memories": memories})));
    case.tick(crew_core::now() + 1000);
    assert_eq!(case.get(&item.id).int("processed"), 200, "the chunks before the bad one stay");
    assert_eq!(case.items("knowledge").len(), 200);
}

#[test]
fn a_long_import_reads_each_known_record_once() {
    let case = Case::new();
    let memories: Vec<String> = (0..350).map(|n| format!("Note {n}")).collect();
    case.act("import.begin", json!({"memories": ["Older one", "Older two"]}));
    assert!(step(&case) && !step(&case));
    let item = case.entry(&case.act("import.begin", json!({"memories": memories})));
    let mut known = Known::default();
    while case.store.write(|db| imports::advance(db, &case.store.config, &mut known)).unwrap() {}
    assert_eq!(case.get(&item.id).int("added"), 350);
    // The two that were there, then each new one as the chunk after it starts.
    assert_eq!(known.read, 2 + 300);
}
