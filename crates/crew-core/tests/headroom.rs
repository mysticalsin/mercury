//! What a backup needs of the disk, and the room a write that failed gives back.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use crew_core::headroom::{self, Disk};
use crew_core::keep::server;
use crew_core::store::{Homes, Host};
use crew_core::{Config, Error, Store};
use workspace_core::WorkspaceVault;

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

#[derive(Debug)]
struct Folders(PathBuf);

impl Homes for Folders {
    fn company(&self) -> PathBuf {
        self.0.join("company")
    }

    fn notes(&self, _: &str) -> Option<WorkspaceVault> {
        None
    }
}

/// Measuring a server looks at every file, and a folder of notes brings one request for each file.
#[test]
fn a_server_is_measured_once_for_many_files_and_nobody_is_refused_on_an_old_measure() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_path_buf();
    let config = Config { host: Host::Shared { homes: Arc::new(Folders(data.clone())) }, ..Config::default() };
    config.disk.set(Disk(Arc::new(|_| Some(1_500_000_000)))).unwrap();
    let store = Store::open(data.join("workspace.sqlite"), Arc::new(config)).unwrap();
    let ask = |new: u64| store.read(|db| headroom::for_new(db, &store.config, &data, "ana@example.com", new));
    let ballast = data.join("people");
    let fill = |bytes: u64| {
        fs::create_dir_all(&ballast).unwrap();
        fs::File::create(ballast.join("ballast")).unwrap().set_len(bytes).unwrap();
    };

    let before = headroom::reserve(&store.config, &data, true);
    ask(10_000_000).unwrap();
    // What came in is on top, though nothing was measured anew.
    assert_eq!(headroom::reserve(&store.config, &data, false), before + 20_000_000);
    fill(100_000_000);
    assert_eq!(headroom::reserve(&store.config, &data, false), before + 20_000_000);
    assert!(headroom::reserve(&store.config, &data, true) >= before + 200_000_000);

    // Too much for one file by the last measure, and in truth.
    fill(600_000_000);
    headroom::reserve(&store.config, &data, true);
    assert_eq!(ask(10_000_000).unwrap_err().status, 507);
    // Somebody made room a moment ago.
    fill(0);
    ask(10_000_000).unwrap();
}
