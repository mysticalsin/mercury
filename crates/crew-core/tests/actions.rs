//! The record of actions: what goes in, what never does, and how changes to it are noticed.

mod jobs_base;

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
        self.store.write(|db| actions::verify(db, OWNER)).unwrap()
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
    assert_eq!(check.problems, ["The newest entries were removed or changed."]);

    book.add("four");
    assert!(!book.check().ok);
    assert!(book.rows().iter().any(|row| row["kind"] == "break"));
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
    assert_eq!(book.rows()[0]["outcome"], "This record came from another computer.");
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
    let out = c.store.write(|db| actions::export(db, OWNER)).unwrap();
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
