//! Upgrade and recover temporary on-disk stores.

use std::path::Path;
use std::sync::{Arc, Barrier};

use crew_core::{Config, Store};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

const VERSION: i64 = 14;

fn open(path: &Path) -> crew_core::Result<Arc<Store>> {
    Store::open(path, Arc::new(Config::default()))
}

fn assert_ready(path: &Path) {
    let store = open(path).unwrap();
    store
        .read(|db| {
            assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?, VERSION);
            assert_eq!(db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))?, "ok");
            assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
            assert_eq!(db.query_row("PRAGMA foreign_keys", [], |r| r.get::<_, i64>(0))?, 1);
            Ok(())
        })
        .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn concurrent_first_open_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.sqlite");
    for _ in 0..2 {
        let barrier = Barrier::new(12);
        std::thread::scope(|scope| {
            for _ in 0..12 {
                scope.spawn(|| {
                    barrier.wait();
                    assert_ready(&path);
                });
            }
        });
    }
}

#[test]
fn a_failed_upgrade_rolls_back_and_can_be_resumed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.sqlite");
    // The ninth script creates this table, so an existing one stops the upgrade half way.
    Connection::open(&path).unwrap().execute_batch("CREATE TABLE schedule_gaps(x INT)").unwrap();
    assert_eq!(open(&path).err().unwrap().status, 500);
    let db = Connection::open(&path).unwrap();
    assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    assert!(!db.prepare("SELECT 1 FROM sqlite_master WHERE name='accounts'").unwrap().exists([]).unwrap());
    db.execute_batch("DROP TABLE schedule_gaps").unwrap();
    drop(db);
    assert_ready(&path);
}

#[test]
fn v1_upgrade_preserves_work_and_backfills_without_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.sqlite");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(include_str!("../../migrations/001_base.sql")).unwrap();
    db.execute_batch(
        "PRAGMA user_version=1; INSERT INTO accounts(address,name) VALUES('a','Operator'); \
         INSERT INTO workspaces(id,name,created) VALUES('w','Studio',1); \
         INSERT INTO members(workspace,address,role) VALUES('w','a','owner');",
    )
    .unwrap();
    for key in 0..27 {
        db.execute("INSERT INTO entries VALUES(?,'w','skill','a','workspace','{}',1,2,1)", [key.to_string()]).unwrap();
    }
    for (key, payload) in [
        ("review", json!({"status": "waiting", "wait": "approval", "schedule": "daily"})),
        ("chat", json!({"status": "waiting", "wait": "question"})),
    ] {
        let insert = "INSERT INTO entries VALUES(?,'w','job','a','private',?,7,100,1)";
        db.execute(insert, params![key, payload.to_string()]).unwrap();
    }
    drop(db);
    for _ in 0..2 {
        assert_ready(&path);
        let read = |sql: &str| -> Vec<(Value, i64)> {
            let db = Connection::open(&path).unwrap();
            let mut rows = db.prepare(sql).unwrap();
            let rows = rows.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?))).unwrap();
            rows.map(|r| r.map(|(data, version)| (serde_json::from_str(&data).unwrap(), version)).unwrap()).collect()
        };
        let on = read("SELECT data,version FROM entries WHERE kind='activation' ORDER BY rowid");
        let keys: Vec<_> = on.iter().map(|(data, _)| data["key"].as_str().unwrap().to_string()).collect();
        assert_eq!(keys, (0..25).map(|n| n.to_string()).collect::<Vec<_>>());
        let jobs = read("SELECT data,version FROM entries WHERE kind='job' ORDER BY rowid");
        assert_eq!((&jobs[0].0["askUntil"], jobs[0].1), (&json!(604_800_100), 2));
        assert_eq!((jobs[1].0.get("askUntil"), jobs[1].1), (None, 1));
    }
}

#[test]
fn a_future_version_is_never_downgraded() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.sqlite");
    drop(open(&path).unwrap());
    Connection::open(&path).unwrap().execute_batch("PRAGMA user_version=5000").unwrap();
    assert!(open(&path).err().unwrap().message.contains("newer"));
    let db = Connection::open(&path).unwrap();
    assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 5000);
}

#[cfg(unix)]
#[test]
fn a_new_folder_for_the_workspace_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("support/mercury/project.sqlite");
    open(&path).unwrap();
    for folder in path.ancestors().skip(1).take(2) {
        assert_eq!(std::fs::metadata(folder).unwrap().permissions().mode() & 0o777, 0o700, "{}", folder.display());
    }
}
