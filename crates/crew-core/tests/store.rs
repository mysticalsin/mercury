use std::sync::Arc;

use crew_core::{Config, Store, uid};
use rusqlite::params;
use serde_json::json;

const OWNER: &str = "owner@example.invalid";
const OTHER: &str = "member@example.invalid";

fn store() -> (tempfile::TempDir, Arc<Store>, String) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("w.sqlite"), Arc::new(Config::default())).unwrap();
    let wid = uid();
    store
        .write(|db| {
            for who in [OWNER, OTHER] {
                db.execute("INSERT INTO accounts(address,name) VALUES(?,'x')", [who])?;
            }
            db.execute("INSERT INTO workspaces(id,name,created) VALUES(?,'Studio',1)", [&wid])?;
            db.execute("INSERT INTO members(workspace,address,role) VALUES(?,?,'owner')", params![wid, OWNER])?;
            db.execute("INSERT INTO members(workspace,address,role) VALUES(?,?,'member')", params![wid, OTHER])?;
            Ok(())
        })
        .unwrap();
    (dir, store, wid)
}

#[test]
fn private_entries_stay_private_and_stale_saves_are_refused() {
    let (_dir, store, wid) = store();
    let mut note = store.edit(&wid, OWNER, |c| c.create("note", json!({"title": "Plan"}), "private")).unwrap();
    assert_eq!(store.view(&wid, OTHER, |c| c.find(&note.id)).unwrap_err().status, 404);
    let old = note.clone();
    store.edit(&wid, OWNER, |c| { note.set("title", "Plan B"); c.save_with_history(&mut note) }).unwrap();
    assert_eq!(note.version, 2);
    let mut late = old;
    assert_eq!(store.edit(&wid, OWNER, |c| c.save(&mut late)).unwrap_err().status, 409);
    assert_eq!(store.view(&wid, OWNER, |c| Ok(c.find(&note.id)?.text("title").to_string())).unwrap(), "Plan B");
}

#[test]
fn an_error_rolls_back_the_whole_write() {
    let (_dir, store, wid) = store();
    let failed = store.edit(&wid, OWNER, |c| {
        c.create("note", json!({"title": "Lost"}), "private")?;
        crew_core::valid(false, "No.")
    });
    assert_eq!(failed.unwrap_err().status, 422);
    assert!(store.view(&wid, OWNER, |c| c.all("note")).unwrap().is_empty());
    assert_eq!(store.view("nope", OWNER, |c| Ok(c.revision)).unwrap_err().status, 404);
}

#[test]
fn reopening_keeps_data_and_does_not_repeat_migrations() {
    let (dir, store, wid) = store();
    store.edit(&wid, OWNER, |c| c.create("note", json!({"title": "Kept"}), "workspace")).unwrap();
    drop(store);
    let again = Store::open(dir.path().join("w.sqlite"), Arc::new(Config::default())).unwrap();
    assert_eq!(again.view(&wid, OTHER, |c| c.all("note")).unwrap().len(), 1);
}
