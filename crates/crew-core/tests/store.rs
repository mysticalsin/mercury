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

/// A look at everything decodes only what may be this person's. It has to show the very items that
/// open for them one by one.
#[test]
fn everything_a_person_sees_is_what_opens_for_them_one_by_one() {
    let (_dir, store, wid) = store();
    let ids = store
        .edit(&wid, OWNER, |c| {
            let room = |members: &[&str]| c.create("room", json!({"name": "Room", "members": members}), "private");
            let team = |people: &[&str]| c.create("group", json!({"name": "Team", "people": people}), "workspace");
            let (rooms, teams) = ([room(&[OWNER, OTHER])?, room(&[OWNER])?], [team(&[OTHER])?, team(&[OWNER])?]);
            let mut ids: Vec<String> = rooms.iter().chain(&teams).map(|made| made.id.clone()).collect();
            for number in 0..6 {
                ids.push(c.create("message", json!({"room": rooms[number % 2].id, "text": "Hello"}), "room")?.id);
            }
            for scope in ["workspace", "private"] {
                ids.push(c.create("note", json!({"title": "Plan"}), scope)?.id);
            }
            for team in &teams {
                let mut shared = c.create("note", json!({"title": "For a team"}), "private")?;
                shared.set("sharedTeam", team.id.as_str());
                c.save(&mut shared)?;
                ids.push(shared.id);
            }
            Ok(ids)
        })
        .unwrap();
    // The other person: one room with its three messages, both teams, one note for all and one for their team.
    for (who, count) in [(OWNER, 14), (OTHER, 8)] {
        let (seen, opened) = store
            .view(&wid, who, |c| {
                let seen: Vec<String> = c.everything()?.into_iter().map(|entry| entry.id).collect();
                Ok((seen, ids.iter().filter(|id| c.find(id).is_ok()).cloned().collect::<Vec<_>>()))
            })
            .unwrap();
        assert_eq!((seen.len(), seen), (count, opened), "{who}");
    }
}
