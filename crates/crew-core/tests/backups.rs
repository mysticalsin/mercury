//! The workspace file survives updates and damage.

use crate::jobs_base;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crew_core::{Config, Error, Store, backup, now};
use jobs_base::Crew;
use rusqlite::Connection;

fn open(path: &Path) -> Result<Arc<Store>, Error> {
    Store::open(path, Arc::new(Config::default()))
}

/// Why the store did not open.
fn refused(path: &Path) -> String {
    open(path).err().expect("refused").message
}

/// A workspace as version 13 left it: everything but the newest script.
fn old(path: &Path) {
    let db = Connection::open(path).unwrap();
    db.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(())).unwrap();
    for script in SCRIPTS {
        db.execute_batch(script).unwrap();
    }
    db.execute_batch("PRAGMA user_version=13; INSERT INTO accounts(address,name) VALUES('a@b.invalid','Kept')").unwrap();
}

const SCRIPTS: [&str; 13] = [
    include_str!("../migrations/001_base.sql"),
    include_str!("../migrations/002_imports.sql"),
    include_str!("../migrations/003_org.sql"),
    include_str!("../migrations/004_skills.sql"),
    include_str!("../migrations/005_history.sql"),
    include_str!("../migrations/006_web_due.sql"),
    include_str!("../migrations/007_scheduled_review.sql"),
    include_str!("../migrations/008_exports.sql"),
    include_str!("../migrations/009_schedule_gaps.sql"),
    include_str!("../migrations/010_note_checks.sql"),
    include_str!("../migrations/011_account_instances.sql"),
    include_str!("../migrations/012_attention_order.sql"),
    include_str!("../migrations/013_local_sessions.sql"),
];

fn number(path: &Path, sql: &str) -> i64 {
    Connection::open(path).unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
}

const VERSION: &str = "PRAGMA user_version";
const PEOPLE: &str = "SELECT count(*) FROM accounts";

/// Backup files of `path`, oldest first.
fn copies(path: &Path, kind: &str) -> Vec<PathBuf> {
    let mut folder = path.as_os_str().to_owned();
    folder.push(".backups");
    let entries = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
    let mut found: Vec<PathBuf> = entries.filter(|p| p.to_str().unwrap().ends_with(&format!("-{kind}.sqlite"))).collect();
    found.sort();
    found
}

/// A current workspace with one person in it, closed.
fn made(path: &Path) {
    let store = open(path).unwrap();
    store.write(|db| Ok(db.execute("INSERT INTO accounts(address,name) VALUES('a@b.invalid','Kept')", [])?)).unwrap();
}

fn scribble(path: &Path) {
    let mut bytes = fs::read(path).unwrap();
    let start = 4096.min(bytes.len() / 2);
    bytes[start..].fill(0xAB);
    fs::write(path, bytes).unwrap();
}

#[test]
fn a_complete_copy_is_made_before_an_update() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    old(&path);
    // Rows still only in the write-ahead log belong to the copy too.
    let held = Connection::open(&path).unwrap();
    held.execute_batch("PRAGMA wal_autocheckpoint=0; INSERT INTO accounts(address,name) VALUES('c@d.invalid','In the log')").unwrap();
    open(&path).unwrap();
    let copy = copies(&path, "upgrade").pop().expect("a copy");
    assert_eq!((number(&copy, VERSION), number(&copy, PEOPLE)), (13, 2));
    assert!(number(&path, VERSION) > 13);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&copy), mode(copy.parent().unwrap())), (0o600, 0o700));
    }
    // Nothing to update the next time, so no second copy.
    open(&path).unwrap();
    assert_eq!(copies(&path, "upgrade").len(), 1);
}

#[test]
fn a_new_workspace_needs_no_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    open(&path).unwrap();
    assert!(copies(&path, "upgrade").is_empty());
}

#[test]
fn without_a_copy_nothing_is_updated() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    old(&path);
    let folder = dir.path().join("workspace.sqlite.backups");
    // The folder for copies cannot be made.
    fs::write(&folder, "in the way").unwrap();
    let why = refused(&path);
    assert!(why.contains("copy") && why.contains("not changed"), "{why}");
    assert_eq!(number(&path, VERSION), 13);
    assert_eq!(number(&path, "SELECT count(*) FROM sqlite_schema WHERE name='notch_cards'"), 0);
}

#[test]
fn a_failed_update_leaves_the_workspace_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    old(&path);
    // The newest script cannot run over a table of the same name.
    Connection::open(&path).unwrap().execute_batch("CREATE TABLE notch_cards(x)").unwrap();
    assert!(open(&path).is_err());
    assert_eq!((number(&path, VERSION), number(&path, PEOPLE)), (13, 1));
    assert_eq!(copies(&path, "upgrade").len(), 1);
}

/// Run by the test below in a process of its own, which dies in the middle of an update.
#[test]
fn crash_helper() {
    let Ok(path) = std::env::var("MERCURY_CRASH_DB") else { return };
    let db = Connection::open(path).unwrap();
    db.execute_batch("PRAGMA cache_size=1; BEGIN EXCLUSIVE").unwrap();
    db.execute_batch(include_str!("../migrations/014_notch_cards.sql")).unwrap();
    db.execute_batch("PRAGMA user_version=14; DELETE FROM accounts; CREATE TABLE big(x); INSERT INTO big VALUES(zeroblob(400000))").unwrap();
    std::process::abort();
}

#[test]
fn a_crash_in_the_middle_of_an_update_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    old(&path);
    let died = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["backups::crash_helper", "--exact"])
        .env("MERCURY_CRASH_DB", &path)
        .output()
        .unwrap();
    assert!(!died.status.success());
    open(&path).unwrap();
    assert_eq!(number(&path, PEOPLE), 1);
    let copy = copies(&path, "upgrade").pop().expect("a copy");
    assert_eq!((number(&copy, VERSION), number(&copy, PEOPLE)), (13, 1));
}

#[test]
fn a_damaged_workspace_is_said_to_be_damaged_and_left_in_place() {
    for damage in [&|p: &Path| scribble(p), &|p: &Path| fs::write(p, vec![7u8; 9000]).unwrap()] as [&dyn Fn(&Path); 2] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.sqlite");
        made(&path);
        damage(&path);
        let before = fs::read(&path).unwrap();
        let why = refused(&path);
        assert!(why.contains("damaged"), "{why}");
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}

#[test]
fn a_lost_or_emptied_workspace_with_backups_never_starts_empty() {
    for empty in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.sqlite");
        old(&path);
        open(&path).unwrap();
        if empty { fs::write(&path, "").unwrap() } else { fs::remove_file(&path).unwrap() }
        for extra in ["workspace.sqlite-wal", "workspace.sqlite-shm"] {
            let _ = fs::remove_file(dir.path().join(extra));
        }
        let why = refused(&path);
        assert!(why.contains("damaged") || why.contains("missing"), "{why}");
        assert!(!path.exists() || fs::metadata(&path).unwrap().len() == 0);
    }
}

#[test]
fn a_busy_workspace_is_not_called_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    made(&path);
    let other = Connection::open(&path).unwrap();
    other.execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; UPDATE accounts SET name=name").unwrap();
    let why = refused(&path);
    assert!(!why.contains("damaged"), "{why}");
    drop(other);
    open(&path).unwrap();
}

#[test]
fn a_workspace_from_a_newer_mercury_is_left_untouched() {
    for newer in ["PRAGMA user_version=99", "INSERT INTO module_migrations VALUES('from_the_future',0)"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.sqlite");
        made(&path);
        Connection::open(&path).unwrap().execute_batch(newer).unwrap();
        let before = fs::read(&path).unwrap();
        let why = refused(&path);
        assert!(why.contains("newer version"), "{why}");
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    // Also one that does not use a write-ahead log, which Mercury must not switch on.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    Connection::open(&path).unwrap().execute_batch("CREATE TABLE t(x); PRAGMA user_version=99").unwrap();
    let before = fs::read(&path).unwrap();
    assert!(refused(&path).contains("newer version"));
    assert_eq!(fs::read(&path).unwrap(), before);
}

/// Runs `full_disk_helper` where no file can grow past a small size, as on a full disk.
#[cfg(unix)]
fn on_a_full_disk(path: &Path, what: &str) -> String {
    let script = "trap '' XFSZ; ulimit -f 200; exec \"$0\" backups::full_disk_helper --exact --nocapture";
    let out = std::process::Command::new("/bin/sh")
        .args(["-c", script])
        .arg(std::env::current_exe().unwrap())
        .env("MERCURY_FULL_DB", path)
        .env("MERCURY_FULL_DO", what)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "{said}");
    said
}

#[test]
fn full_disk_helper() {
    let Ok(path) = std::env::var("MERCURY_FULL_DB") else { return };
    let path = Path::new(&path);
    let why = match std::env::var("MERCURY_FULL_DO").unwrap().as_str() {
        "open" => refused(path),
        file => backup::restore(path, &backup::workspace(), file).unwrap_err().message,
    };
    println!("{why}");
}

const BULK: &str = "CREATE TABLE bulk(x); INSERT INTO bulk VALUES(zeroblob(2000000))";

#[cfg(unix)]
#[test]
fn a_full_disk_stops_an_update_before_it_starts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    old(&path);
    Connection::open(&path).unwrap().execute_batch(BULK).unwrap();
    let said = on_a_full_disk(&path, "open");
    assert!(said.contains("safety copy") && said.contains("not changed"), "{said}");
    assert_eq!(number(&path, VERSION), 13);
    assert!(backup::list(&path).is_empty(), "no half copy counts");
}

#[cfg(unix)]
#[test]
fn a_full_disk_stops_a_restore_before_anything_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    made(&path);
    let file = backup::copy(&path, backup::Kind::Daily).unwrap();
    Connection::open(&path).unwrap().execute_batch(BULK).unwrap();
    let said = on_a_full_disk(&path, &file);
    assert!(said.contains("Nothing was restored"), "{said}");
    assert_eq!(number(&path, "SELECT length(x) FROM bulk"), 2_000_000);
}

#[test]
fn what_a_cut_off_copy_leaves_is_never_offered_and_is_cleared_later() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    made(&path);
    backup::copy(&path, backup::Kind::Daily).unwrap();
    let left = backup::folder(&path).join("20000101T000000000-daily.sqlite.partial");
    fs::write(&left, "half").unwrap();
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    fs::File::options().write(true).open(&left).unwrap().set_modified(std::time::SystemTime::now() - day).unwrap();
    assert_eq!(backup::list(&path).len(), 1);
    backup::copy(&path, backup::Kind::Daily).unwrap();
    assert!(!left.exists());
}

/// A queued and a waiting run, a backup that holds both, and that backup in a folder of its own.
fn runs_in_a_backup() -> (Crew, tempfile::TempDir, String) {
    let c = Crew::new();
    let queued = c.send("Old work");
    let waiting = c.send("Old question");
    let sql = "UPDATE entries SET data=json_set(data,'$.status','waiting') WHERE id=?";
    c.store.write(|db| Ok(db.execute(sql, [&waiting.id])?)).unwrap();
    assert_eq!(c.get(&queued).text("status"), "queued");
    let file = backup::copy(c.store.path(), backup::Kind::Daily).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let folder = backup::folder(&dir.path().join("workspace.sqlite"));
    fs::create_dir(&folder).unwrap();
    fs::copy(backup::folder(c.store.path()).join(&file), folder.join(&file)).unwrap();
    (c, dir, file)
}

const UNSTOPPED: &str = "SELECT count(*) FROM entries WHERE kind='job' \
    AND json_extract(data,'$.status') IN ('queued','running','waiting')";

#[test]
fn a_backup_put_back_from_the_recovery_page_starts_none_of_its_runs() {
    let (_c, dir, file) = runs_in_a_backup();
    let path = dir.path().join("workspace.sqlite");
    fs::write(&path, vec![7u8; 9000]).unwrap();
    backup::recover(&path, &backup::workspace(), Some(&file)).unwrap();
    assert_eq!(number(&path, UNSTOPPED), 2, "nothing has opened it yet");
    let _store = open(&path).unwrap();
    assert_eq!(number(&path, UNSTOPPED), 0);
}

#[test]
fn a_restore_cut_off_before_its_runs_were_stopped_is_finished_at_the_next_start() {
    let (_c, dir, file) = runs_in_a_backup();
    let path = dir.path().join("workspace.sqlite");
    fs::copy(backup::folder(&path).join(&file), &path).unwrap();
    // As a Mercury that died right after the file was replaced would leave it.
    backup::restore(&path, &backup::workspace(), &file).unwrap();
    let _store = open(&path).unwrap();
    assert_eq!(number(&path, UNSTOPPED), 0);
    assert!(!dir.path().join("workspace.sqlite.stop-runs").exists());
}

#[test]
fn no_run_starts_while_restored_runs_are_still_to_be_stopped() {
    let c = Crew::new();
    let job = c.send("Old work");
    let mut mark = c.store.path().as_os_str().to_owned();
    mark.push(".stop-runs");
    fs::write(&mark, "").unwrap();
    c.tick();
    assert_eq!(c.get(&job).text("status"), "queued");
    fs::remove_file(&mark).unwrap();
    c.tick();
    assert_ne!(c.get(&job).text("status"), "queued");
}

#[test]
fn a_planned_restore_waits_while_another_mercury_has_the_workspace_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    made(&path);
    let file = backup::copy(&path, backup::Kind::Daily).unwrap();
    let first = open(&path).unwrap();
    first.write(|db| Ok(db.execute("INSERT INTO accounts(address,name) VALUES('c@d.invalid','Later')", [])?)).unwrap();
    backup::plan(&path, &backup::workspace(), &file).unwrap();
    let second = open(&path).unwrap();
    assert_eq!(number(&path, PEOPLE), 2, "nothing changes under the first");
    assert_eq!(backup::planned(&path), Some(file));
    let why = second.restored.as_ref().unwrap().as_ref().unwrap_err().message.clone();
    assert!(why.contains("open"), "{why}");
    drop((first, second));
    let alone = open(&path).unwrap();
    assert!(matches!(alone.restored, Some(Ok(()))));
    assert_eq!((number(&path, PEOPLE), backup::planned(&path)), (1, None));
}

/// A workspace with one backup, and the note that an account deletion leaves before it commits.
fn deleting(dir: &Path) -> (PathBuf, String) {
    let path = dir.join("workspace.sqlite");
    drop(open(&path).unwrap());
    let db = Connection::open(&path).unwrap();
    db.execute("INSERT INTO accounts(address,name,instance) VALUES('a@b.invalid','Gone','theirs')", []).unwrap();
    drop(db);
    let old = backup::copy(&path, backup::Kind::Daily).unwrap();
    fs::write(dir.join("workspace.sqlite.forgetting"), "theirs").unwrap();
    fs::write(dir.join("workspace.sqlite.restoring"), "Gone").unwrap();
    (path, old)
}

#[test]
fn an_account_deletion_cut_off_by_a_quit_loses_the_old_copies_at_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let (path, old) = deleting(dir.path());
    Connection::open(&path).unwrap().execute("DELETE FROM accounts", []).unwrap();
    let _store = open(&path).unwrap();
    assert!(backup::list(&path).iter().all(|copy| copy.file != old));
    assert!(!dir.path().join("workspace.sqlite.restoring").exists());
    assert!(!dir.path().join("workspace.sqlite.forgetting").exists());
}

#[test]
fn an_account_deletion_that_never_happened_keeps_the_backups() {
    let dir = tempfile::tempdir().unwrap();
    let (path, old) = deleting(dir.path());
    let _store = open(&path).unwrap();
    assert!(backup::list(&path).iter().any(|copy| copy.file == old));
    assert!(!dir.path().join("workspace.sqlite.forgetting").exists());
}

#[test]
fn a_mercury_left_running_backs_up_again_after_a_day_when_something_changed() {
    let c = Crew::new();
    let path = c.store.path().to_path_buf();
    backup::copy(&path, backup::Kind::Daily).unwrap();
    let folder = backup::folder(&path);
    let first = backup::list(&path)[0].file.clone();
    fs::rename(folder.join(first), folder.join("20000101T000000000-daily.sqlite")).unwrap();
    c.store.write(|db| Ok(db.execute("INSERT INTO accounts(address,name) VALUES('n@b.invalid','New')", [])?)).unwrap();
    let daily = || backup::list(&path).iter().filter(|copy| copy.kind == "daily").count();
    let start = now();
    c.worker.tick(start).unwrap();
    assert_eq!(daily(), 1, "the start of Mercury makes its own");
    let hour = 60 * 60 * 1000;
    c.worker.tick(start + hour + 1).unwrap();
    assert_eq!(daily(), 2);
    c.worker.tick(start + 2 * hour + 2).unwrap();
    assert_eq!(daily(), 2, "not twice on one day");
}
