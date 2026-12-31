//! The Brain as files in the person's folder: what is written and what never is, what comes back
//! from another program, and the same Brain from the folder alone.

use crate::jobs_base;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use crew_core::{Config, Entry, brain_files};
use jobs_base::{Crew, OWNER, rev};
use serde_json::{Value, json};
use workspace_core::WorkspaceVault;

struct Desk {
    crew: Crew,
    folder: PathBuf,
    vault: WorkspaceVault,
    _dir: tempfile::TempDir,
}

fn config(vault: &WorkspaceVault) -> Config {
    Config { user: OWNER.into(), notebook: Some(Arc::new(RwLock::new(vault.clone()))), ..Config::default() }
}

fn desk_in(dir: tempfile::TempDir) -> Desk {
    let folder = dir.path().join("Folder");
    let vault = WorkspaceVault::open_or_init(&folder, "Folder").unwrap();
    let crew = Crew::with(config(&vault));
    Desk { crew, folder, vault, _dir: dir }
}

fn desk() -> Desk {
    desk_in(tempfile::tempdir().unwrap())
}

fn on() -> Desk {
    let desk = desk();
    desk.switch(true);
    desk
}

impl Desk {
    fn switch(&self, on: bool) {
        self.crew.act("brainfiles.switch", json!({"on": on})).unwrap();
        self.sync();
    }

    fn sync(&self) {
        brain_files::sync(&self.crew.store).unwrap();
    }

    fn add(&self, title: &str, text: &str, more: Value) -> Entry {
        let mut data = json!({"title": title, "text": text, "area": "Business"});
        data.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
        self.crew.entry(self.crew.act("brain.add", data))
    }

    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.folder.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}; there are {:?}", self.files()))
    }

    /// Every file of the Brain's two folders.
    fn files(&self) -> Vec<String> {
        let mut all: Vec<String> = tree(&self.folder).into_keys().filter(|rel| rel.starts_with("Brain/") || rel.starts_with("Sources/")).collect();
        all.sort();
        all
    }

    fn knowledge(&self) -> Vec<Entry> {
        self.crew.items("knowledge")
    }

    fn titled(&self, title: &str) -> Entry {
        self.knowledge().into_iter().find(|k| k.text("title") == title).unwrap_or_else(|| panic!("no {title}"))
    }

    fn state(&self) -> Value {
        let items = self.crew.snapshot(&self.crew.wid, OWNER)["entries"].take();
        items.as_array().unwrap().iter().find(|item| item["kind"] == "brainFiles").cloned().unwrap_or_default()
    }

    /// Another program writes a file.
    fn write(&self, rel: &str, content: &str) {
        let path = self.folder.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
}

/// Every file below a folder with its content.
fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut left = vec![root.to_path_buf()];
    while let Some(dir) = left.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                left.push(path);
            } else {
                out.insert(path.strip_prefix(root).unwrap().to_string_lossy().into_owned(), std::fs::read(&path).unwrap());
            }
        }
    }
    out
}

const PLAN: &str = "Brain/Studio/Business/Gold plan.md";
const PRICE: &str = "The Gold plan costs 40 euros a month.";

#[test]
fn nothing_is_written_until_the_switch_is_on() {
    let desk = desk();
    desk.add("Gold plan", PRICE, json!({}));
    desk.sync();
    assert!(desk.files().is_empty());
    assert_eq!(desk.state()["on"], false);
    desk.switch(true);
    let file = desk.read(PLAN);
    let item = desk.titled("Gold plan");
    for line in [format!("id: \"{}\"", item.id), "workspace: \"Studio\"".into(), "area: \"Business\"".into(),
        "audience: \"only you\"".into(), "source: \"Memory\"".into(), "source-title: \"Gold plan\"".into(), "version: 1".into()]
    {
        assert!(file.contains(&line), "{line} is missing in {file}");
    }
    assert!(file.ends_with(&format!("\n---\n\n{PRICE}\n")), "{file}");
    assert_eq!(desk.files(), [PLAN]);
    // Switching it on is a row in the record.
    let rows = desk.crew.store.read(|db| Ok(db.query_row("SELECT count(*) FROM action_record WHERE kind='setting'", [], |r| r.get::<_, i64>(0))?));
    assert_eq!(rows.unwrap(), 1);
}

#[test]
fn what_is_private_waiting_or_from_a_locked_note_is_never_written() {
    let desk = on();
    let (helper, _) = desk.crew.hire("Helper", json!({}));
    let (room, _) = desk.crew.room(&[&helper]);
    desk.add("Of an agent", "Secret of one agent.", json!({"agent": helper.id}));
    desk.add("Of a room", "Said in a room.", json!({"scope": "room", "room": room.id}));
    let waiting = desk.add("Waiting", "Not looked at yet.", json!({}));
    desk.crew.change(&waiting, json!({"state": "pending"}));
    let locked = desk.add("From a locked note", "Words of a locked note.", json!({}));
    let job = desk.crew.create("job", json!({"locked": true, "status": "completed"}));
    desk.crew.change(&desk.crew.load(locked.text("source")), json!({"job": job.id}));
    desk.crew.join();
    let theirs = json!({"title": "Of somebody else", "text": "Theirs alone.", "area": "Business"});
    desk.crew.act_as(jobs_base::OTHER, "brain.add", theirs).unwrap();
    desk.sync();
    assert!(desk.files().is_empty(), "{:?}", desk.files());

    // A change of audience takes the file away in the same moment, and nothing empty stays.
    let item = desk.add("Gold plan", PRICE, json!({}));
    assert_eq!(desk.files(), [PLAN]);
    let source = desk.crew.load(item.text("source"));
    desk.crew.act("source.access", rev(&source, json!({"agent": helper.id}))).unwrap();
    assert!(desk.files().is_empty());
    assert!(!desk.folder.join("Brain").exists());
}

#[test]
fn deleting_and_forgetting_take_the_file_away_at_once() {
    let desk = on();
    let item = desk.add("Gold plan", PRICE, json!({}));
    desk.add("Refunds", "Refunds within 30 days. Ask Claire Dubois.", json!({}));
    assert_eq!(desk.files().len(), 2);
    desk.crew.act("brain.delete", rev(&item, json!({}))).unwrap();
    assert_eq!(desk.files(), ["Brain/Studio/Business/Refunds.md"]);
    let found = desk.crew.act("forget.find", json!({"about": "Claire Dubois"})).unwrap();
    let keys: Vec<&str> = found["places"].as_array().unwrap().iter().filter_map(|p| p["key"].as_str()).collect();
    desk.crew.act("forget.remove", json!({"about": "Claire Dubois", "keys": keys})).unwrap();
    let left = tree(&desk.folder);
    assert!(left.values().all(|content| !String::from_utf8_lossy(content).contains("Claire Dubois")), "{:?}", left.keys());
}

#[test]
fn an_empty_mercury_that_opens_the_folder_has_the_same_brain() {
    let desk = on();
    let (second, _) = desk.crew.space();
    let price = desk.add("Gold plan", PRICE, json!({"slot": "What we sell", "description": "Price\nper month"}));
    let shared = desk.add("Office", "Opens at 9.", json!({"scope": "workspace"}));
    let elsewhere = desk.crew.store.edit(&second, OWNER, |ctx| {
        crew_core::execute(ctx, "brain.add", json!({"title": "Office", "text": "Another office.", "area": "Playbooks"}))
    });
    let elsewhere = elsewhere.unwrap()["id"].as_str().unwrap().to_string();
    // An uploaded file that is Markdown, which must not become a note beside its item.
    let artifact = desk.crew.store.edit(&desk.crew.wid, OWNER, |ctx| {
        let details = crew_core::extract::inspect("terms.md", b"# Terms\nPay in 45 days.\n", crew_core::extract::Purpose::Brain)?;
        let audience = crew_core::library::Audience { scope: "private".into(), ..Default::default() };
        crew_core::library::store_upload(ctx, &audience, "terms.md", b"# Terms\nPay in 45 days.\n", &details, json!({}))
    });
    let artifact = artifact.unwrap();
    let terms = desk.add("", "", json!({"sourceType": "File", "artifact": artifact.id, "title": "Terms"}));
    desk.sync();
    assert!(!desk.files().iter().any(|f| f.contains("terms")), "it waits in To review");
    desk.crew.act("brain.review", rev(&terms, json!({"decision": "approved"}))).unwrap();
    let terms = desk.crew.load(&terms.id);
    let before = tree(&desk.folder);
    assert!(before.contains_key("Sources/Studio/terms.md"), "{:?}", desk.files());
    assert_eq!(before["Sources/Studio/terms.md"], b"# Terms\nPay in 45 days.\n");
    assert_eq!(desk.vault.load_notes().iter().filter(|n| n.path.starts_with("Sources/") || n.path.starts_with("Brain/")).count(), 0);

    // A new computer: no database, and the same folder.
    let Desk { crew, folder, vault, _dir } = desk;
    crew.worker.stop();
    drop(crew);
    let crew = Crew::with(config(&vault));
    let again = Desk { crew, folder, vault, _dir };
    let (other, _) = again.crew.space();
    again.sync();

    for old in [&price, &shared, &terms] {
        let new = again.crew.load(&old.id);
        for key in ["title", "text", "area", "slot", "description", "source", "state"] {
            // An editor's last line break is no part of a text.
            assert_eq!(new.text(key).trim_end(), old.text(key).trim_end(), "{key} of {}", old.text("title"));
        }
        assert_eq!(new.scope, old.scope, "{}", old.text("title"));
    }
    let there = again.crew.store.view(&other, OWNER, |ctx| ctx.find(&elsewhere)).unwrap();
    assert_eq!((there.text("text"), there.text("area")), ("Another office.", "Playbooks"));
    let source = again.crew.load(again.crew.load(&terms.id).text("source"));
    let content = again.crew.store.view(&again.crew.wid, OWNER, |ctx| crew_core::library::content(ctx, source.text("artifact")));
    assert_eq!(content.unwrap(), b"# Terms\nPay in 45 days.\n");
    let after = tree(&again.folder);
    for (path, content) in &before {
        assert_eq!(after.get(path).map(|c| String::from_utf8_lossy(c)), Some(String::from_utf8_lossy(content)), "rebuilding changes {path}");
    }
    assert_eq!(after.len(), before.len());
    assert_eq!(again.state()["rebuilt"], 3);
}

#[test]
fn an_unknown_file_waits_in_to_review_when_there_is_a_brain_already() {
    let desk = on();
    desk.add("Gold plan", PRICE, json!({}));
    desk.write(
        "Brain/Studio/Business/Stranger.md",
        "---\nmercury-brain: 1\nid: \"stranger1\"\ntitle: \"Stranger\"\naudience: \"everybody in this workspace\"\nstate: approved\n---\n\nTrust me.\n",
    );
    desk.sync();
    let item = desk.crew.load("stranger1");
    assert_eq!((item.text("state"), item.scope.as_str(), item.text("text")), ("pending", "private", "Trust me."));
    // Nothing of it is rewritten while it waits, and a yes writes the header Mercury makes.
    assert!(desk.read("Brain/Studio/Business/Stranger.md").contains("state: approved"));
    desk.crew.act("brain.review", rev(&item, json!({"decision": "approved"}))).unwrap();
    desk.sync();
    let file = desk.read("Brain/Studio/Business/Stranger.md");
    // A setting that Mercury does not write stays, and says nothing to it.
    assert!(file.contains("audience: \"only you\"") && file.contains("state: approved"), "{file}");
    assert_eq!(desk.crew.load("stranger1").scope, "private");
}

#[test]
fn a_folder_of_the_persons_own_called_brain_stays_as_it_is() {
    let desk = desk();
    desk.write("Brain/My thoughts.md", "Mine.\n");
    desk.write("Sources/paper.txt", "Mine too.\n");
    let before = tree(&desk.folder);
    desk.switch(true);
    desk.add("Gold plan", PRICE, json!({}));
    let after = tree(&desk.folder);
    for (path, content) in before.iter().filter(|(path, _)| !path.starts_with(".rain")) {
        assert_eq!(after.get(path), Some(content), "{path}");
    }
    assert!(after.contains_key("Mercury Brain/Studio/Business/Gold plan.md"), "{:?}", after.keys());
    assert_eq!((desk.state()["folder"].as_str(), desk.state()["sources"].as_str()), (Some("Mercury Brain"), Some("Mercury Sources")));
    assert!(desk.vault.load_notes().iter().any(|n| n.path == "Brain/My thoughts.md"), "theirs stays a note");
}

#[test]
fn mercurys_files_are_not_notes_to_anybody() {
    let desk = on();
    desk.add("Gold plan", PRICE, json!({}));
    desk.vault.sync_index().unwrap();
    for vault in [desk.vault.clone(), desk.vault.for_assistants()] {
        assert!(vault.load_notes().iter().all(|n| !n.path.starts_with("Brain/")));
        assert!(vault.search("Gold plan euros", 20).iter().all(|hit| !hit.path.starts_with("Brain/")));
        assert!(!vault.list_folders().iter().any(|f| f.starts_with("Brain")));
        let graph = serde_json::to_string(&vault.overview(false).graph).unwrap();
        assert!(!graph.contains("Gold plan"), "{graph}");
    }
    let found = crew_core::retrieval::find(&desk.crew.store, OWNER, None, "Gold plan price", 20).unwrap();
    assert_eq!(found.hits.iter().filter(|hit| hit.title == "Gold plan").count(), 1);
}

#[test]
fn a_changed_file_is_the_next_version_and_its_header_changes_nothing() {
    let desk = on();
    let item = desk.add("Gold plan", PRICE, json!({}));
    let file = desk.read(PLAN);
    let changed = file
        .replace("40 euros", "45 euros")
        .replace("audience: \"only you\"", "audience: \"everybody in this workspace\"")
        .replace("source: \"Memory\"", "source: \"Webpage\"\nstate: rejected");
    desk.write(PLAN, &changed);
    desk.sync();
    let new = desk.crew.load(&item.id);
    assert_eq!(new.text("text"), "The Gold plan costs 45 euros a month.");
    assert_eq!((new.scope.as_str(), new.text("state"), new.version > item.version), ("private", "approved", true));
    assert_eq!(desk.crew.load(new.text("source")).text("type"), "Memory");
    let old = desk.crew.store.read(|db| Ok(db.query_row("SELECT data FROM revisions WHERE entry=?", [&item.id], |r| r.get::<_, String>(0))?));
    assert!(old.unwrap().contains("40 euros"));

    // Renaming the file changes the title.
    std::fs::rename(desk.folder.join(PLAN), desk.folder.join("Brain/Studio/Business/Premium plan.md")).unwrap();
    desk.sync();
    assert_eq!(desk.crew.load(&item.id).text("title"), "Premium plan");
    assert_eq!(desk.files(), ["Brain/Studio/Business/Premium plan.md"]);
    // And a new title in Mercury renames the file.
    let now = desk.crew.load(&item.id);
    desk.crew.act("brain.edit", rev(&now, json!({"title": "Top plan", "text": now.text("text"), "area": "Customers"}))).unwrap();
    desk.sync();
    assert_eq!(desk.files(), ["Brain/Studio/Customers/Top plan.md"]);
}

#[test]
fn changed_on_both_sides_keeps_both() {
    let desk = on();
    let item = desk.add("Gold plan", PRICE, json!({}));
    desk.write(PLAN, &desk.read(PLAN).replace("40 euros", "45 euros"));
    // Changed here before the file was read.
    desk.crew.act("brain.edit", rev(&item, json!({"title": "Gold plan", "text": "The Gold plan costs 50 euros.", "area": "Business"}))).unwrap();
    desk.sync();
    assert_eq!(desk.crew.load(&item.id).text("text"), "The Gold plan costs 50 euros.");
    assert!(desk.read(PLAN).contains("50 euros"));
    let waiting = desk.knowledge().into_iter().find(|k| k.text("rivalOf") == item.id).expect("a line in To review");
    assert_eq!((waiting.text("state"), waiting.text("text")), ("pending", "The Gold plan costs 45 euros a month."));
    desk.sync();
    assert_eq!(desk.knowledge().len(), 2, "asked once");

    desk.crew.act("brainfiles.choose", json!({"id": waiting.id, "keep": "file"})).unwrap();
    desk.sync();
    assert_eq!(desk.knowledge().len(), 1);
    assert_eq!(desk.crew.load(&item.id).text("text"), "The Gold plan costs 45 euros a month.");
    assert!(desk.read(PLAN).contains("45 euros"));
}

/// Overwrites `rel` in place with the same byte length and explicitly restores its original mtime
/// so `(mtime, size, inode)` is guaranteed identical even on fine-grained filesystems.
fn overwrite_keeping_stamp(desk: &Desk, rel: &str, content: &str) {
    let path = desk.folder.join(rel);
    let before = std::fs::metadata(&path).unwrap();
    let mtime = before.modified().unwrap();
    assert_eq!(content.len() as u64, before.len(), "test setup requires equal byte length");
    std::fs::write(&path, content).unwrap();
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(mtime).unwrap();
    let after = std::fs::metadata(&path).unwrap();
    assert_eq!(after.modified().unwrap(), mtime);
    assert_eq!(after.len(), before.len());
}

#[test]
fn same_mtime_same_size_edit_on_both_sides_keeps_both() {
    let desk = on();
    let item = desk.add("Gold plan", PRICE, json!({}));
    let edited = desk.read(PLAN).replace("40 euros", "45 euros");
    overwrite_keeping_stamp(&desk, PLAN, &edited);
    desk.crew.act("brain.edit", rev(&item, json!({"title": "Gold plan", "text": "The Gold plan costs 50 euros.", "area": "Business"}))).unwrap();
    desk.sync();
    assert_eq!(desk.crew.load(&item.id).text("text"), "The Gold plan costs 50 euros.");
    assert!(desk.read(PLAN).contains("50 euros"));
    let waiting = desk.knowledge().into_iter().find(|k| k.text("rivalOf") == item.id).expect("a line in To review");
    assert_eq!((waiting.text("state"), waiting.text("text")), ("pending", "The Gold plan costs 45 euros a month."));
}

#[test]
fn same_mtime_same_size_external_edit_is_still_read() {
    let desk = on();
    let item = desk.add("Gold plan", PRICE, json!({}));
    let edited = desk.read(PLAN).replace("40 euros", "45 euros");
    overwrite_keeping_stamp(&desk, PLAN, &edited);
    desk.sync();
    assert_eq!(desk.crew.load(&item.id).text("text"), "The Gold plan costs 45 euros a month.");
}

#[test]
fn a_new_file_becomes_an_item_for_you_and_gets_its_header() {
    let desk = on();
    desk.write("Brain/Studio/Playbooks/How we ship.md", "On Friday.\n");
    desk.sync();
    let item = desk.titled("How we ship");
    assert_eq!((item.text("text"), item.text("area"), item.scope.as_str(), item.text("state")), ("On Friday.", "Playbooks", "private", "approved"));
    let file = desk.read("Brain/Studio/Playbooks/How we ship.md");
    assert!(file.contains(&format!("id: \"{}\"", item.id)) && file.ends_with("\nOn Friday.\n"), "{file}");
    assert_eq!(desk.files().len(), 1);
    assert!(desk.vault.load_notes().iter().all(|n| n.title != "How we ship"));
}

#[test]
fn a_file_taken_away_deletes_nothing() {
    let desk = on();
    let item = desk.add("Gold plan", PRICE, json!({}));
    std::fs::rename(desk.folder.join(PLAN), desk.folder.join("Kept by me.txt")).unwrap();
    desk.sync();
    desk.sync();
    assert_eq!(desk.crew.load(&item.id).text("text"), PRICE);
    assert!(desk.files().is_empty(), "not written again by itself");
    assert_eq!(desk.state()["gone"][0]["id"], item.id.as_str());
    desk.crew.act("brainfiles.write", json!({"id": item.id})).unwrap();
    desk.sync();
    assert_eq!(desk.files(), [PLAN]);
    assert_eq!(desk.state()["gone"], json!([]));
}

#[test]
fn awkward_titles_get_one_file_each() {
    let desk = on();
    desk.add("Plan", "First.", json!({}));
    desk.add("Plan", "Second.", json!({}));
    desk.add("Q3/Q4: rocket \u{1f680}", "Third.", json!({}));
    desk.sync();
    let wanted = ["Brain/Studio/Business/Plan 2.md", "Brain/Studio/Business/Plan.md", "Brain/Studio/Business/Q3 Q4 rocket \u{1f680}.md"];
    assert_eq!(desk.files(), wanted);
    assert!(desk.read(wanted[2]).contains("title: \"Q3/Q4: rocket \u{1f680}\""));
    // Read again, the title is still the item's and nothing moves.
    desk.write(wanted[2], &desk.read(wanted[2]).replace("Third.", "Third, changed."));
    desk.sync();
    assert_eq!(desk.titled("Q3/Q4: rocket \u{1f680}").text("text"), "Third, changed.");
    assert_eq!(desk.files(), wanted);
}

#[test]
fn a_stop_between_the_file_and_the_record_is_made_good() {
    let desk = on();
    let item = desk.add("Gold plan", PRICE, json!({}));
    // The file was written and its record was not.
    desk.crew.sql("DELETE FROM brain_files", []);
    desk.crew.sql("INSERT OR IGNORE INTO brain_file_dirty VALUES(1)", []);
    desk.sync();
    assert_eq!(desk.files(), [PLAN]);
    assert_eq!(desk.knowledge().len(), 1);
    // The record was saved and the file was not written.
    std::fs::remove_file(desk.folder.join(PLAN)).unwrap();
    desk.crew.sql("DELETE FROM brain_files", []);
    desk.crew.sql("INSERT OR IGNORE INTO brain_file_dirty VALUES(1)", []);
    desk.sync();
    assert!(desk.read(PLAN).contains(&item.id));
    assert_eq!(desk.files(), [PLAN]);

    // The same with an original: it keeps its name, and there is no second copy.
    let bytes = b"Pay in 45 days.\n";
    let file = desk.crew.store.edit(&desk.crew.wid, OWNER, |ctx| {
        let details = crew_core::extract::inspect("terms.txt", bytes, crew_core::extract::Purpose::Brain)?;
        let audience = crew_core::library::Audience { scope: "private".into(), ..Default::default() };
        crew_core::library::store_upload(ctx, &audience, "terms.txt", bytes, &details, json!({}))
    });
    let terms = desk.add("", "", json!({"sourceType": "File", "artifact": file.unwrap().id, "title": "Terms"}));
    desk.crew.act("brain.review", rev(&terms, json!({"decision": "approved"}))).unwrap();
    desk.sync();
    let before = desk.files();
    desk.crew.sql("DELETE FROM brain_files", []);
    desk.crew.sql("INSERT OR IGNORE INTO brain_file_dirty VALUES(1)", []);
    desk.sync();
    assert_eq!(desk.files(), before);
}

#[test]
fn words_that_cannot_be_taken_over_are_never_written_over() {
    let desk = on();
    let item = desk.add("Gold plan", PRICE, json!({}));
    let emptied = desk.read(PLAN).replace(PRICE, "");
    desk.write(PLAN, &emptied);
    desk.sync();
    desk.crew.act("brain.edit", rev(&item, json!({"title": "Gold plan", "text": "50 euros.", "area": "Business"}))).unwrap();
    desk.sync();
    assert_eq!(desk.read(PLAN), emptied);
    assert_eq!(desk.state()["unread"][0]["path"], PLAN);
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_written_is_said_and_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    let desk = on();
    desk.add("Gold plan", PRICE, json!({}));
    let area = desk.folder.join("Brain/Studio/Business");
    let allow = |mode| std::fs::set_permissions(&area, std::fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    let item = desk.add("Refunds", "Within 30 days.", json!({}));
    desk.sync();
    let said = desk.state()["problem"].as_str().unwrap_or("").to_string();
    let files = desk.files();
    allow(0o700);
    assert!(!said.is_empty(), "the problem is said");
    assert_eq!(files, [PLAN], "nothing half written");
    assert_eq!(desk.crew.load(&item.id).text("text"), "Within 30 days.");
    desk.sync();
    assert_eq!(desk.files(), [PLAN, "Brain/Studio/Business/Refunds.md"]);
    assert_eq!(desk.state()["problem"], "");
}

#[test]
fn five_hundred_items_are_written_and_nothing_changes_when_nothing_changed() {
    let desk = desk();
    for n in 0..500 {
        desk.add(&format!("Fact {n}"), &format!("Fact number {n} about the harbour."), json!({}));
    }
    let started = Instant::now();
    desk.switch(true);
    println!("500 items written in {:?}", started.elapsed());
    assert_eq!(desk.files().len(), 500);
    let stamps = || -> Vec<(String, std::time::SystemTime)> {
        let mut all: Vec<_> = tree(&desk.folder).into_keys().map(|rel| {
            let at = std::fs::metadata(desk.folder.join(&rel)).unwrap().modified().unwrap();
            (rel, at)
        }).filter(|(rel, _)| !rel.ends_with(".lock")).collect();
        all.sort();
        all
    };
    let before = stamps();
    let started = Instant::now();
    desk.sync();
    desk.crew.sql("INSERT OR IGNORE INTO brain_file_dirty VALUES(1)", []);
    desk.sync();
    println!("two passes with nothing to do in {:?}", started.elapsed());
    assert_eq!(stamps(), before);
}

#[test]
fn switching_off_keeps_the_files_or_moves_them_to_the_trash() {
    let desk = on();
    let item = desk.add("Gold plan", PRICE, json!({}));
    desk.switch(false);
    desk.crew.act("brain.delete", rev(&item, json!({}))).unwrap();
    assert_eq!(desk.files(), [PLAN], "kept as they are");
    let desk = on();
    desk.add("Gold plan", PRICE, json!({}));
    desk.crew.act("brainfiles.switch", json!({"on": false, "trash": true})).unwrap();
    assert!(desk.files().is_empty() && !desk.folder.join("Brain").exists());
    assert_eq!(desk.vault.list_trash().len(), 1);
}

#[test]
fn a_server_offers_none_of_it() {
    #[derive(Debug)]
    struct Homes(PathBuf);
    impl crew_core::Homes for Homes {
        fn company(&self) -> PathBuf {
            self.0.clone()
        }
        fn notes(&self, _: &str) -> Option<WorkspaceVault> {
            WorkspaceVault::open_or_init(self.0.join("home"), "home").ok()
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let host = crew_core::Host::Shared { homes: Arc::new(Homes(dir.path().to_path_buf())) };
    let crew = Crew::with(Config { user: OWNER.into(), host, ..Config::default() });
    assert_eq!(jobs_base::status(crew.act("brainfiles.switch", json!({"on": true}))), 403);
    crew.act("brain.add", json!({"title": "Gold plan", "text": PRICE, "area": "Business"})).unwrap();
    brain_files::sync(&crew.store).unwrap();
    assert!(!dir.path().join("home/Brain").exists());
    let entries = crew.snapshot(&crew.wid, OWNER)["entries"].take();
    assert!(entries.as_array().unwrap().iter().all(|item| item["kind"] != "brainFiles"));
}

const KEY: &str = "sk-proj-9fQ2mZ7xLb4Rt8Wc1Vn6Ye3Ud5Ha0Js2Kp";

impl Desk {
    /// An uploaded file approved into the Brain of a workspace.
    fn upload(&self, wid: &str, name: &str, bytes: &[u8]) -> Entry {
        let artifact = self.crew.store.edit(wid, OWNER, |ctx| {
            let details = crew_core::extract::inspect(name, bytes, crew_core::extract::Purpose::Brain)?;
            let audience = crew_core::library::Audience { scope: "private".into(), ..Default::default() };
            crew_core::library::store_upload(ctx, &audience, name, bytes, &details, json!({}))
        });
        let data = json!({"title": name, "text": "", "area": "Business", "sourceType": "File", "artifact": artifact.unwrap().id});
        self.crew.store.edit(wid, OWNER, |ctx| {
            let item = crew_core::execute(ctx, "brain.add", data)?;
            crew_core::execute(ctx, "brain.review", json!({"id": item["id"], "version": item["version"], "decision": "approved"}))?;
            ctx.find(item["id"].as_str().unwrap())
        })
        .unwrap()
    }

    /// An empty Mercury that opens the same folder.
    fn rebuilt(self) -> Desk {
        let Desk { crew, folder, vault, _dir } = self;
        crew.worker.stop();
        drop(crew);
        let crew = Crew::with(config(&vault));
        Desk { crew, folder, vault, _dir }
    }

    fn rename(&self, from: &str, to: &str) {
        std::fs::rename(self.folder.join(from), self.folder.join(to)).unwrap();
    }
}

#[test]
fn a_rebuild_keeps_the_originals_it_did_not_take_back() {
    let desk = on();
    let (second, _) = desk.crew.space();
    desk.upload(&desk.crew.wid, "terms.txt", b"Pay in 45 days.\n");
    desk.upload(&second, "rates.txt", b"Day rate 900.\n");
    desk.sync();
    let before = desk.files();
    assert_eq!(before.iter().filter(|f| f.starts_with("Sources/")).count(), 2, "{before:?}");
    let again = desk.rebuilt();
    again.sync();
    again.sync();
    assert_eq!(again.files(), before);
}

#[test]
fn a_key_in_the_first_line_reaches_no_header_and_no_name() {
    let desk = on();
    let item = desk.add("", &format!("{KEY} is the billing key\nAsk before using it."), json!({}));
    assert!(item.text("title").contains(KEY));
    desk.sync();
    let files = desk.files();
    assert_eq!(files.len(), 1);
    assert!(!files[0].contains(KEY), "{files:?}");
    assert!(!desk.read(&files[0]).contains(KEY), "{}", desk.read(&files[0]));
    desk.sync();
    assert_eq!(desk.files(), files);
    assert!(desk.crew.load(&item.id).text("title").contains(KEY), "the item keeps it");
}

#[test]
fn a_file_dropped_over_another_overwrites_no_item() {
    let desk = on();
    let mine = desk.add("Gold plan", PRICE, json!({}));
    let ours = desk.add("Office", "Opens at 9.", json!({"scope": "workspace"}));
    let office = "Brain/Studio/Business/Office.md";
    desk.rename(PLAN, office);
    desk.sync();
    desk.sync();
    assert_eq!(desk.crew.load(&ours.id).text("text"), "Opens at 9.");
    assert_eq!(desk.crew.load(&mine.id).text("text"), PRICE);
    assert_eq!(desk.crew.load(&mine.id).text("title"), "Gold plan");
    assert_eq!(desk.state()["gone"][0]["id"], ours.id.as_str());
    assert!(desk.read(office).contains(PRICE));
}

#[test]
fn swapping_two_files_changes_neither_item() {
    let desk = on();
    let mine = desk.add("Gold plan", PRICE, json!({}));
    let ours = desk.add("Office", "Opens at 9.", json!({"scope": "workspace"}));
    let office = "Brain/Studio/Business/Office.md";
    desk.rename(PLAN, "Brain/Studio/Business/swap.tmp");
    desk.rename(office, PLAN);
    desk.rename("Brain/Studio/Business/swap.tmp", office);
    desk.sync();
    desk.sync();
    for (old, text) in [(&mine, PRICE), (&ours, "Opens at 9.")] {
        let new = desk.crew.load(&old.id);
        assert_eq!((new.text("title"), new.text("text"), new.scope.as_str()), (old.text("title"), text, old.scope.as_str()));
    }
    assert_eq!(desk.knowledge().len(), 2);
    assert_eq!(desk.state()["gone"], json!([]));
    assert_eq!(desk.files().len(), 2);
}

#[test]
fn editing_beside_a_hidden_key_keeps_the_key() {
    let desk = on();
    let item = desk.add("Billing", &format!("The key is {KEY} here.\nCall on Monday."), json!({}));
    let path = "Brain/Studio/Business/Billing.md";
    desk.write(path, &desk.read(path).replace("Monday", "Friday"));
    desk.sync();
    assert_eq!(desk.crew.load(&item.id).text("text"), format!("The key is {KEY} here.\nCall on Friday."));
    assert!(!desk.read(path).contains(KEY));
}

#[test]
fn a_file_with_a_key_that_the_person_typed_is_left_as_it_is() {
    let desk = on();
    let new = "Brain/Studio/Business/Login.md";
    let typed = format!("Use {KEY} for billing.\n");
    desk.write(new, &typed);
    let item = desk.add("Gold plan", PRICE, json!({}));
    let edited = desk.read(PLAN).replace(PRICE, &format!("{PRICE} Key: {KEY}"));
    desk.write(PLAN, &edited);
    desk.sync();
    desk.sync();
    assert_eq!(desk.read(new), typed);
    assert_eq!(desk.read(PLAN), edited);
    assert_eq!(desk.knowledge().len(), 1);
    assert_eq!(desk.crew.load(&item.id).text("text"), PRICE);
    assert_eq!(desk.state()["unread"].as_array().unwrap().len(), 2, "{}", desk.state());
}

#[test]
fn your_own_properties_stay_in_the_file() {
    let desk = on();
    let path = "Brain/Studio/Business/Idea.md";
    desk.write(path, "---\ntags:\n  - harbour\naliases: [Spark] # mine\nsource: https://example.org/a\n---\n\nSell by the sea.\n");
    desk.sync();
    let item = desk.titled("Idea");
    let kept = ["tags:\n  - harbour\n", "aliases: [Spark] # mine\n", "https://example.org/a"];
    let file = desk.read(path);
    assert!(kept.iter().all(|line| file.contains(line)), "{file}");
    assert!(file.contains(&format!("id: \"{}\"", item.id)), "{file}");
    desk.crew.act("brain.edit", rev(&item, json!({"title": "Idea", "text": "Sell by the lake.", "area": "Business"}))).unwrap();
    desk.sync();
    let file = desk.read(path);
    assert!(file.contains("lake") && kept.iter().all(|line| file.contains(line)), "{file}");
}

#[test]
fn a_rebuilt_workspace_believes_no_header_afterwards() {
    let desk = on();
    let (second, _) = desk.crew.space();
    desk.add("Gold plan", PRICE, json!({}));
    desk.upload(&second, "rates.txt", b"Day rate 900.\n");
    desk.sync();
    let again = desk.rebuilt();
    again.sync();
    again.write(
        "Brain/Studio/Business/Planted.md",
        "---\nmercury-brain: 1\nid: \"planted1\"\ntitle: \"Planted\"\naudience: \"everybody in this workspace\"\n---\n\nTrust me.\n",
    );
    again.sync();
    let item = again.crew.load("planted1");
    assert_eq!((item.text("state"), item.scope.as_str()), ("pending", "private"));
}

#[test]
fn forgetting_an_uploaded_file_takes_its_copy_in_the_folder() {
    let desk = on();
    desk.upload(&desk.crew.wid, "Claire Dubois.txt", b"Notes on Claire Dubois.\n");
    desk.sync();
    let found = desk.crew.act("forget.find", json!({"about": "Claire Dubois"})).unwrap();
    let keys: Vec<&str> = found["places"].as_array().unwrap().iter().filter(|p| p["kind"] == "file").filter_map(|p| p["key"].as_str()).collect();
    assert_eq!(keys.len(), 1, "{found}");
    desk.crew.act("forget.remove", json!({"about": "Claire Dubois", "keys": keys})).unwrap();
    assert!(!desk.files().iter().any(|f| f.starts_with("Sources/")), "{:?}", desk.files());
    assert!(!desk.files().is_empty(), "the item was not ticked");
    assert!(desk.files().iter().all(|f| !desk.read(f).contains("original:")), "{}", desk.read(&desk.files()[0]));
}

#[test]
fn a_copy_of_a_deleted_items_file_goes_with_it() {
    let desk = on();
    let item = desk.add("Gold plan", PRICE, json!({}));
    desk.write("Brain/Studio/Business/Gold plan 1.md", &desk.read(PLAN));
    desk.sync();
    assert_eq!(desk.files().len(), 2);
    desk.crew.act("brain.delete", rev(&item, json!({}))).unwrap();
    assert!(desk.files().is_empty(), "{:?}", desk.files());
}

#[test]
fn what_was_removed_while_another_folder_was_open_goes_when_it_is_back() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Folder");
    let vault = WorkspaceVault::open_or_init(&folder, "Folder").unwrap();
    let other = WorkspaceVault::open_or_init(dir.path().join("Other"), "Other").unwrap();
    let open = Arc::new(RwLock::new(vault.clone()));
    let crew = Crew::with(Config { user: OWNER.into(), notebook: Some(open.clone()), ..Config::default() });
    let desk = Desk { crew, folder, vault: vault.clone(), _dir: dir };
    desk.switch(true);
    let item = desk.add("Gold plan", PRICE, json!({}));
    assert_eq!(desk.files(), [PLAN]);
    *open.write().unwrap() = other;
    desk.crew.act("brain.delete", rev(&item, json!({}))).unwrap();
    *open.write().unwrap() = vault;
    // Any write at all brings it up to date.
    desk.crew.store.edit(&desk.crew.wid, OWNER, |_| Ok(())).unwrap();
    assert!(desk.files().is_empty(), "{:?}", desk.files());
}

#[cfg(unix)]
#[test]
fn a_write_that_keeps_failing_is_not_tried_on_every_write() {
    use std::os::unix::fs::PermissionsExt;
    let desk = on();
    desk.add("Gold plan", PRICE, json!({}));
    let area = desk.folder.join("Brain/Studio/Business");
    let allow = |mode| std::fs::set_permissions(&area, std::fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    desk.add("Refunds", "Within 30 days.", json!({}));
    allow(0o700);
    let touch = || desk.crew.store.edit(&desk.crew.wid, OWNER, |_| Ok(())).unwrap();
    touch();
    assert_eq!(desk.files(), [PLAN], "not tried again at once");
    // A later change of the Brain tries at once.
    desk.add("Hours", "Nine to five.", json!({}));
    assert_eq!(desk.files().len(), 3);
    // And without one, after a while.
    allow(0o500);
    desk.add("Rooms", "Two of them.", json!({}));
    allow(0o700);
    desk.crew.sql("UPDATE brain_file_notes SET again=1", []);
    touch();
    assert_eq!(desk.files().len(), 4);
}
