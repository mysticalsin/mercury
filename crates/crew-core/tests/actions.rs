//! The record of actions: what goes in, what never does, and how changes to it are noticed.

use crate::jobs_base;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crew_core::account_removal::{self, Confirmation};
use crew_core::actions::{self, Act, Filter};
use crew_core::{Config, Store, backup, workspaces};
use jobs_base::{Crew, OWNER};
use rusqlite::Connection;
use serde_json::{Value, json};

struct Book {
    dir: tempfile::TempDir,
    store: Arc<Store>,
}

fn open(path: &Path) -> Arc<Store> {
    Store::open(path, Arc::new(Config::default())).unwrap()
}

impl Book {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir.path().join("workspace.sqlite"));
        store.write(|db| workspaces::introduce(db, OWNER)).unwrap();
        Self { dir, store }
    }

    fn path(&self) -> PathBuf {
        self.store.path().to_path_buf()
    }

    fn add(&self, destination: &str) {
        self.add_at(destination, 0);
    }

    fn add_at(&self, destination: &str, at: i64) {
        let act = Act { kind: "send", destination, at, ..Act::default() };
        self.store.write(|db| actions::append(db, OWNER, &act)).unwrap();
    }

    fn sql(&self, sql: &str) {
        self.store.write(|db| Ok(db.execute_batch(sql)?)).unwrap();
    }

    fn check(&self) -> actions::Check {
        actions::verify(&self.store, OWNER).unwrap()
    }

    fn rows(&self) -> Vec<Value> {
        let filter = Filter { limit: Some(500), ..Filter::default() };
        let page = self.store.read(|db| actions::list(db, OWNER, &filter)).unwrap();
        page["entries"].as_array().unwrap().clone()
    }
}

#[test]
fn rows_form_a_chain_that_checks_out_also_after_reopening() {
    let mut book = Book::new();
    for place in ["https://user:secret@mail.example/send?key=abc", "Acme Desk", "This Mac"] {
        book.add(place);
    }
    book.store = open(&book.path());
    let check = book.check();
    assert!(check.ok, "{:?}", check.problems);
    assert_eq!(check.entries, 3);
    let rows = book.rows();
    assert_eq!(rows[0]["previous"], rows[1]["chain"]);
    // Only the host of a whole address is kept.
    assert_eq!(rows[2]["destination"], "mail.example");
}

#[test]
fn a_changed_row_is_noticed() {
    let book = Book::new();
    book.add("one.example");
    book.add("two.example");
    book.sql("UPDATE action_record SET destination='other.example' WHERE seq=1");
    let check = book.check();
    assert!(!check.ok);
    assert!(check.problems.iter().any(|p| p == "Entry 1 was changed."), "{:?}", check.problems);
}

#[test]
fn a_removed_row_is_noticed() {
    let book = Book::new();
    for place in ["one", "two", "three"] {
        book.add(place);
    }
    book.sql("DELETE FROM action_record WHERE seq=2");
    assert!(!book.check().ok);
}

#[test]
fn rows_cut_off_the_end_are_noticed_and_adding_more_does_not_hide_it() {
    let book = Book::new();
    for place in ["one", "two", "three"] {
        book.add(place);
    }
    book.sql("DELETE FROM action_record WHERE seq>1");
    let check = book.check();
    assert!(!check.ok && check.problems.is_empty(), "{check:?}");
    assert!(check.confirm[0].text.contains("2 newer entries are not in it."), "{check:?}");

    // Asked until the person has seen it, and not after.
    book.add("four");
    let entry = book.check().confirm[0].entry;
    book.store.write(|db| actions::confirm(db, OWNER, entry)).unwrap();
    book.add("five");
    let check = book.check();
    assert!(check.ok, "{check:?}");
    assert!(book.rows().iter().any(|row| row["kind"] == "check"), "the row stays");

    // Confirmed is not forgotten: the result still says what was missing, when and who saw it.
    let gap = &check.gaps[0];
    assert_eq!((gap.entry, gap.by.as_deref()), (entry, Some(OWNER)), "{check:?}");
    assert!(gap.text.contains("2 newer entries are not in it."), "{check:?}");
    assert!(gap.at > 0 && gap.confirmed.is_some_and(|at| at >= gap.at), "{check:?}");
}

#[test]
fn a_write_that_is_rolled_back_is_no_alarm() {
    let book = Book::new();
    book.add("one");
    let failed = book.store.write(|db| {
        actions::append(db, OWNER, &Act { kind: "send", ..Act::default() })?;
        Err::<(), _>(crew_core::Error::new(422, "No."))
    });
    assert!(failed.is_err());
    book.add("two");
    let check = book.check();
    assert!(check.ok && check.entries == 2, "{:?}", check.problems);
}

#[test]
fn a_restored_backup_says_so_instead_of_raising_an_alarm() {
    let mut book = Book::new();
    book.add("one");
    let path = book.path();
    let copy = backup::copy(&path, backup::Kind::Daily).unwrap();
    book.add("two");
    book.add("three");
    book.store.release();
    backup::restore(&path, &backup::workspace(), &copy).unwrap();
    book.store = open(&path);

    let check = book.check();
    assert!(check.ok, "{:?}", check.problems);
    let rows = book.rows();
    assert_eq!(rows[0]["kind"], "restore");
    assert_eq!(rows[0]["outcome"], "A backup was restored. 2 newer entries are not in it.");
    assert_eq!((check.gaps.len(), check.gaps[0].by.as_deref()), (1, None), "{check:?}");
}

#[test]
fn a_restore_with_no_check_value_says_the_count_cannot_be_told() {
    let mut book = Book::new();
    book.add("one");
    let path = book.path();
    let copy = backup::copy(&path, backup::Kind::Daily).unwrap();
    book.add("two");
    book.store.release();
    // Only the check value goes: this Mac still knows the database is its own.
    let account = guard::secrets::vault_account(&path.join(OWNER), "record");
    let own = book.sealed().into_iter().find(|file| file.to_string_lossy().ends_with(&account));
    fs::remove_file(own.unwrap()).unwrap();
    backup::restore(&path, &backup::workspace(), &copy).unwrap();
    book.store = open(&path);

    book.check();
    let said = "A backup was restored. How many entries are missing cannot be told.";
    assert_eq!(book.rows()[0]["outcome"], said);
}

#[test]
fn a_database_from_another_computer_says_so_instead_of_raising_an_alarm() {
    let mut book = Book::new();
    book.add("one");
    book.store.release();
    // Another Mac has the database and none of what this one remembers about it.
    for file in fs::read_dir(book.dir.path()).unwrap().flatten() {
        if file.file_name().to_string_lossy().contains(".record_") {
            fs::remove_file(file.path()).unwrap();
        }
    }
    book.store = open(&book.path());

    let check = book.check();
    assert!(check.ok, "{:?}", check.problems);
    let said = "This record came from another computer. How many entries are missing cannot be told.";
    assert_eq!(book.rows()[0]["outcome"], said);
}

#[test]
fn old_rows_go_after_the_chosen_time_and_the_rest_still_checks_out() {
    let book = Book::new();
    let day = 24 * 60 * 60 * 1000;
    let now = crew_core::now();
    book.add_at("old", now - 400 * day);
    book.add_at("older than a month", now - 40 * day);
    book.add("new");

    book.store.write(|db| actions::prune(db, now)).unwrap();
    assert_eq!(book.rows().len(), 2);
    assert!(book.check().ok, "{:?}", book.check().problems);

    let refused = book.store.write(|db| actions::set_days(db, OWNER, 7));
    assert_eq!(refused.unwrap_err().status, 422);
    book.store.write(|db| actions::set_days(db, OWNER, 30)).unwrap();
    book.store.write(|db| actions::prune(db, now)).unwrap();
    let rows = book.rows();
    assert!(rows.iter().all(|row| row["destination"] != "older than a month"), "{rows:?}");
    assert!(book.check().ok, "{:?}", book.check().problems);

    book.store.write(|db| actions::set_days(db, OWNER, 0)).unwrap();
    let kept = book.rows().len();
    book.store.write(|db| actions::prune(db, now + 4000 * day)).unwrap();
    assert_eq!(book.rows().len(), kept);
}

#[test]
fn an_approval_makes_a_row_and_the_export_holds_no_words() {
    let c = Crew::new();
    let asked = c.settle(&c.send("/remember Secret title | The vault code is 4711"));
    assert_eq!(asked.text("status"), "waiting", "{}", asked.text("result"));
    c.approve(&asked);
    let out = actions::export(&c.store, OWNER).unwrap();
    let row: Value = serde_json::from_str(out.lines().next().unwrap()).unwrap();
    assert_eq!((row["kind"].as_str(), row["decision"].as_str()), (Some("approval"), Some("approve")));
    assert_eq!(row["person"], OWNER);
    assert_eq!(row["arguments"].as_str().unwrap().len(), 64);
    for word in ["Secret title", "4711", "vault code"] {
        assert!(!out.contains(word), "{out}");
    }
    let last: Value = serde_json::from_str(out.lines().last().unwrap()).unwrap();
    assert_eq!(last["check"]["ok"], true);
}

#[test]
fn a_refusal_makes_a_row() {
    let c = Crew::new();
    let asked = c.settle(&c.send("/remember Title | Words"));
    c.respond(&asked, "deny", json!({})).unwrap();
    let page = c.store.read(|db| actions::list(db, OWNER, &Filter::default())).unwrap();
    assert_eq!(page["entries"][0]["kind"], "refusal");
}

#[test]
fn deleting_the_account_removes_its_record() {
    let c = Crew::with(Config { user: OWNER.into(), ..Config::default() });
    let act = Act { kind: "send", ..Act::default() };
    c.store.write(|db| actions::append(db, OWNER, &act)).unwrap();
    let review = c.store.read(|db| account_removal::preview(db, OWNER)).unwrap();
    let confirm: Confirmation = serde_json::from_value(json!({"email": OWNER, "review": review})).unwrap();
    c.store.write(|db| account_removal::remove(db, &c.store.config, OWNER, &confirm)).unwrap();

    let db = Connection::open(c.store.path()).unwrap();
    let kinds: Vec<(String, String)> = db
        .prepare("SELECT person,kind FROM action_record")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(kinds, [(account_removal::DELETED.to_string(), "account deletion".to_string())]);
}

impl Book {
    fn verdict(&self) -> Value {
        serde_json::to_value(self.check()).unwrap()
    }

    fn kinds(&self) -> Vec<String> {
        self.rows().iter().map(|row| row["kind"].as_str().unwrap().to_string()).collect()
    }

    /// The sealed copies beside the database, which stand in for the Keychain in tests.
    fn sealed(&self) -> Vec<PathBuf> {
        let files = fs::read_dir(self.dir.path()).unwrap().flatten().map(|file| file.path());
        files.filter(|file| file.to_string_lossy().contains(".record_")).collect()
    }

    fn home(&self) -> String {
        let sql = "SELECT computer FROM action_record_home";
        self.store.read(|db| Ok(db.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }
}

#[test]
fn a_file_older_than_the_record_is_a_question_and_not_damage() {
    let book = Book::new();
    for place in ["one", "two", "three"] {
        book.add(place);
    }
    // As after a power cut, or Time Machine: the Keychain is ahead of the file.
    book.sql("DELETE FROM action_record WHERE seq>1");
    book.add("four");
    let verdict = book.verdict();
    assert_eq!(verdict["problems"], json!([]), "{verdict}");
    assert_eq!(verdict["confirm"].as_array().map(Vec::len), Some(1), "{verdict}");
    let text = verdict["confirm"][0]["text"].as_str().unwrap();
    assert!(text.contains("older than the record on this Mac: a restore, a crash or a change by hand"), "{text}");
}

#[test]
fn a_newest_row_rewritten_with_its_own_hash_is_damage() {
    let book = Book::new();
    book.add("one");
    book.add("two");
    let other = Book::new();
    other.add("one");
    other.add("elsewhere");
    let sql = "SELECT chain FROM action_record WHERE seq=2";
    let chain: String = other.store.read(|db| Ok(db.query_row(sql, [], |r| r.get(0))?)).unwrap();
    book.sql(&format!("UPDATE action_record SET chain='{chain}' WHERE seq=2"));
    let check = book.check();
    assert!(!check.problems.is_empty() && check.confirm.is_empty(), "{check:?}");
}

#[test]
fn a_keychain_that_cannot_be_read_writes_no_history_and_changes_no_id() {
    let mut book = Book::new();
    book.add("one");
    let home = book.home();
    let saved: Vec<(PathBuf, Vec<u8>)> =
        book.sealed().into_iter().map(|file| (file.clone(), fs::read(file).unwrap())).collect();
    for (file, _) in &saved {
        fs::remove_file(file).unwrap();
        fs::create_dir(file).unwrap();
    }
    book.store = open(&book.path());
    book.add("two");
    assert_eq!(book.kinds(), ["send", "send"]);
    assert_eq!(book.home(), home);
    let verdict = book.verdict();
    assert_eq!((&verdict["unchecked"], &verdict["problems"]), (&json!(true), &json!([])), "{verdict}");

    for (file, content) in &saved {
        fs::remove_dir(file).unwrap();
        fs::write(file, content).unwrap();
    }
    let verdict = book.verdict();
    assert!(verdict["ok"] == true && book.kinds() == ["send", "send"], "{verdict}");
}

#[test]
fn rows_added_while_the_keychain_is_unreadable_are_never_called_tampering() {
    let mut book = Book::new();
    for place in ["one", "two", "three"] {
        book.add(place);
    }
    let saved: Vec<(PathBuf, Vec<u8>)> =
        book.sealed().into_iter().map(|file| (file.clone(), fs::read(file).unwrap())).collect();
    for (file, _) in &saved {
        fs::remove_file(file).unwrap();
        fs::create_dir(file).unwrap();
    }
    // The file falls behind and new rows take the numbers of the lost ones.
    book.sql("DELETE FROM action_record WHERE seq>1");
    book.store = open(&book.path());
    for place in ["four", "five", "six"] {
        book.add(place);
    }
    for (file, content) in &saved {
        fs::remove_dir(file).unwrap();
        fs::write(file, content).unwrap();
    }

    let check = book.check();
    assert!(check.problems.is_empty() && check.confirm.len() == 1, "{check:?}");
    let text = &check.confirm[0].text;
    assert!(text.contains("from entry 2 on. 2 newer entries are not in it."), "{text}");

    // Once compared again, a changed newest row is tampering as before.
    let last = book.rows()[0]["seq"].as_i64().unwrap();
    book.sql(&format!("UPDATE action_record SET chain='other' WHERE seq={last}"));
    assert!(!book.check().problems.is_empty());
}

/// Holds the lock another process would hold, and says whether `work` waited for it.
fn waits_for_the_lock(path: &Path, work: impl FnOnce() + Send) -> bool {
    let mut name = path.as_os_str().to_owned();
    name.push(".record-lock");
    let other = fs::OpenOptions::new().create(true).append(true).open(name).unwrap();
    other.lock().unwrap();
    std::thread::scope(|scope| {
        let running = scope.spawn(work);
        std::thread::sleep(std::time::Duration::from_millis(400));
        let waited = !running.is_finished();
        other.unlock().unwrap();
        waited
    })
}

#[test]
fn comparing_and_pruning_wait_for_another_process() {
    let book = Book::new();
    let now = crew_core::now();
    book.add_at("old", now - 400 * 24 * 60 * 60 * 1000);
    book.add("new");
    let path = book.path();
    assert!(waits_for_the_lock(&path, || assert!(book.check().ok)));
    assert!(waits_for_the_lock(&path, || book.store.write(|db| actions::prune(db, now)).unwrap()));
    assert_eq!(book.rows().len(), 1);
}
