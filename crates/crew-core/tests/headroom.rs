//! What a backup needs of the disk, and the room a write that failed gives back.

use std::fs;
use std::sync::Arc;

use crew_core::keep::server;
use crew_core::{Config, Error, Store};

const SECRET: &str = "a-server-secret-of-at-least-32-characters";

#[test]
fn a_backup_needs_room_for_what_is_kept_not_for_the_room_the_database_once_took() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("workspace.sqlite"), Arc::new(Config::default())).unwrap();
    store
        .write(|db| {
            db.execute_batch("CREATE TABLE ballast(x); INSERT INTO ballast VALUES(zeroblob(60000000))")?;
            Ok(())
        })
        .unwrap();
    store.write(|db| Ok(db.execute_batch("DELETE FROM ballast")?)).unwrap();
    store.release();
    drop(store);

    server::make_with_room(dir.path(), SECRET, 1_800_000_000_000, Some(150_000_000)).unwrap();
}

#[test]
fn a_write_that_fails_gives_its_room_back() {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("workspace.sqlite");
    let store = Store::open(&database, Arc::new(Config::default())).unwrap();
    store.write(|db| Ok(db.execute_batch("CREATE TABLE ballast(x)")?)).unwrap();
    let failed: Result<(), Error> = store.write(|db| {
        db.execute_batch("INSERT INTO ballast VALUES(randomblob(40000000))")?;
        Err(Error::new(507, "No room."))
    });
    assert!(failed.is_err());
    let left = fs::metadata(dir.path().join("workspace.sqlite-wal")).map_or(0, |found| found.len());
    assert!(left <= 17_000_000, "{left} bytes are still taken");
}
