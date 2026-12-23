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
