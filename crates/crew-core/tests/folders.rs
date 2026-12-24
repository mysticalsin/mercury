//! Connected folders, with synthetic temporary directories only.

use crate::jobs_base;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use crew_core::folder_io::{self, UNAVAILABLE};
use crew_core::{Config, Entry, brain, folder_sync, now};
use jobs_base::{Crew, OTHER, OWNER, rev, status};
use serde_json::{Value, json};

struct Folders {
    crew: Crew,
    disk: tempfile::TempDir,
    root: PathBuf,
    epoch: i64,
}

impl std::ops::Deref for Folders {
    type Target = Crew;
    fn deref(&self) -> &Crew {
        &self.crew
    }
}

const PRICE: &str = "Pier entry is three pounds.";

fn setup_for(user: &str) -> Folders {
    let disk = tempfile::tempdir().unwrap();
    let root = disk.path().join("reading");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("Costs.txt"), PRICE).unwrap();
    let mut config = Config::default();
    config.folders.insert("Board".into(), root.clone());
    config.user = user.into();
    Folders { crew: Crew::with(config), disk, root, epoch: now() }
}

fn setup() -> Folders {
    setup_for(OWNER)
}

impl Folders {
    fn binding(&self) -> String {
        folder_io::binding(&self.root).unwrap()
    }

    fn connect_as(&self, actor: &str, rules: Value) -> crew_core::Result<Value> {
        let data = json!({"name": "Board", "binding": self.binding(), "rules": rules});
        self.act_as(actor, "folder.connect", data)
    }

    fn connect(&self, rules: Value) -> Entry {
        self.entry(self.connect_as(OWNER, rules))
    }

    fn all_files(&self) -> Entry {
        self.connect(json!({"/": true}))
    }

    fn folder(&self) -> Entry {
        self.items("folder").remove(0)
    }

    fn sync(&self, plus: i64) -> Entry {
        assert!(folder_sync::step(&self.store, self.epoch + plus).unwrap(), "no folder was due");
        self.folder()
    }

    fn not_due(&self, plus: i64) {
        assert!(!folder_sync::step(&self.store, self.epoch + plus).unwrap());
    }

    fn mode(&self, mode: &str) {
        self.act("folder.control", rev(&self.folder(), json!({"mode": mode}))).unwrap();
    }

    fn item(&self, record: &Value, kind: &str) -> Entry {
        self.load(record[kind].as_str().unwrap())
    }

    fn approve_note(&self, note: &Entry) -> Entry {
        self.entry(self.act("brain.review", rev(note, json!({"decision": "approved"}))))
    }

    fn found(&self, query: &str, room: Option<&Entry>) -> Vec<Value> {
        let search = |ctx: &crew_core::Ctx| brain::search(ctx, query, "", room, 5, true);
        self.store.view(&self.wid, OWNER, search).unwrap()
    }

    fn theirs(&self, kind: &str) -> Vec<Entry> {
        self.store.view(&self.wid, OTHER, |ctx| ctx.all(kind)).unwrap()
    }
}

fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys
}

#[test]
fn a_preview_lists_names_without_reading_and_keeps_private_entries_out() {
    let f = setup();
    fs::write(f.root.join("handout.doc"), "Old").unwrap();
    fs::write(f.root.join(".hidden"), "Not selected").unwrap();
    fs::write(f.root.join("credentials.txt"), "Ignored").unwrap();
    symlink(f.root.join("Costs.txt"), f.root.join("shortcut.txt")).unwrap();
    fs::create_dir(f.disk.path().join("outside")).unwrap();
    fs::write(f.disk.path().join("outside/away.txt"), "Elsewhere").unwrap();
    symlink(f.disk.path().join("outside"), f.root.join("linked")).unwrap();
    let preview = folder_io::scan(&f.root, None).unwrap();
    assert!(preview.changes.is_empty());
    let choices = preview.choices();
    assert_eq!(keys(&choices["skipped"]), ["handout.doc", "linked", "shortcut.txt"]);
    assert_eq!(choices["omitted"], 2);
    assert_eq!(choices["files"], json!([{"path": "Costs.txt", "size": PRICE.len()}]));
}

#[test]
fn a_linked_or_replaced_root_is_refused() {
    let f = setup();
    let link = f.disk.path().join("alias");
    symlink(&f.root, &link).unwrap();
    assert_eq!(folder_io::binding(&link).unwrap_err().message, UNAVAILABLE);
}

#[test]
fn only_the_selected_files_become_private_copies_that_wait_for_review() {
    let f = setup();
    f.join();
    let sub = f.root.join("Handouts");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("Book.txt"), "Friday only").unwrap();
    fs::write(sub.join("Ignore.txt"), "Spare").unwrap();
    fs::write(f.root.join("also.txt"), "Blue").unwrap();
    fs::write(f.root.join("image.png"), "Malformed").unwrap();
    let plan = f.connect(json!({"Handouts/": true, "Handouts/Ignore.txt": false, "Costs.txt": true,
        "image.png": true}));
    assert_eq!(status(f.connect_as(OTHER, json!({"/": true}))), 403);
    assert_eq!(status(f.act_as(OTHER, "folder.control", rev(&plan, json!({"mode": "disconnect"})))), 404);
    let folder = f.sync(0);
    assert_eq!(folder.text("status"), "Synced with skips");
    assert!(folder.get("skipped").get("image.png").is_some());
    assert_eq!(keys(folder.get("manifest")), ["Costs.txt", "Handouts/Book.txt"]);
    for kind in ["artifact", "knowledge", "folder"] {
        assert!(f.theirs(kind).is_empty(), "{kind}");
    }
    assert!(f.found("Pier", None).is_empty());
    let record = folder.get("manifest")["Costs.txt"].clone();
    let note = f.approve_note(&f.item(&record, "knowledge"));
    assert!(f.found("Pier", None)[0]["excerpt"].as_str().unwrap().contains("Pier"));
    let (room, _) = f.room(&[&f.lead]);
    assert!(f.found("Pier", Some(&room)).is_empty());
    let source = f.item(&record, "source");
    assert_eq!(status(f.act("source.access", rev(&source, json!({"scope": "workspace"})))), 422);
    let file = f.item(&record, "artifact");
    assert_eq!(status(f.act("artifact.copy", rev(&file, json!({"name": "Copy", "scope": "workspace"})))), 422);
    assert_eq!(status(f.act("brain.add", json!({"sourceType": "File", "artifact": file.id}))), 422);
    f.act("brain.edit", rev(&note, json!({"area": "Business", "title": "Costs", "text": "Updated only here"})))
        .unwrap();
    assert_eq!(fs::read_to_string(f.root.join("Costs.txt")).unwrap(), PRICE);
    fs::write(f.root.join("New.txt"), "not added").unwrap();
    fs::write(sub.join("New.txt"), "yes").unwrap();
    f.not_due(59_999);
    let folder = f.sync(60_000);
    assert_eq!(folder.int("changes"), 1);
    assert_eq!(f.get(&note).text("text"), "Updated only here");
    assert!(folder.get("manifest").get("New.txt").is_none());
    assert!(folder.get("manifest").get("Handouts/New.txt").is_some());
}

#[test]
fn renames_edits_pauses_and_removals_on_disk_follow_into_the_copies() {
    let f = setup();
    f.all_files();
    let record = f.sync(0).get("manifest")["Costs.txt"].clone();
    let note = f.approve_note(&f.item(&record, "knowledge"));
    let renamed = f.root.join("Rates.txt");
    fs::rename(f.root.join("Costs.txt"), &renamed).unwrap();
    f.mode("sync");
    let synced = f.sync(1000);
    assert_eq!(synced.get("manifest")["Rates.txt"]["source"], record["source"]);
    assert_eq!(f.get(&note).text("state"), "approved");

    f.mode("pause");
    assert_eq!(status(f.act("folder.control", rev(&f.folder(), json!({"mode": "sync"})))), 422);
    fs::write(&renamed, "New admission price").unwrap();
    f.not_due(64_000);
    assert_eq!(f.get(&note).text("state"), "approved");
    f.mode("resume");
    f.sync(65_000);
    let changed = f.get(&note);
    assert_eq!((changed.text("text"), changed.text("state")), ("New admission price", "pending"));
    assert!(f.item(&record, "source").text("relative").ends_with("Rates.txt"));
    let revised = f.item(&record, "artifact");
    let first: i64 = f
        .store
        .read(|db| {
            let sql = "SELECT min(version) FROM revisions WHERE entry=?";
            Ok(db.query_row(sql, [&revised.id], |r| r.get(0))?)
        })
        .unwrap();
    assert_eq!(status(f.act("restore", rev(&revised, json!({"revision": first})))), 422);

    let moved = f.disk.path().join("moved");
    fs::rename(&f.root, &moved).unwrap();
    fs::create_dir(&f.root).unwrap();
    f.mode("sync");
    let failed = f.sync(67_000);
    assert_eq!(failed.text("issue"), UNAVAILABLE);
    assert_eq!(f.get(&note).data, changed.data);
    fs::remove_dir(&f.root).unwrap();
    fs::rename(&moved, &f.root).unwrap();

    fs::write(&renamed, b"Cannot read\x00").unwrap();
    assert_eq!(f.sync(128_000).text("status"), "Synced with skips");
    assert_eq!(f.get(&note).data, changed.data);
    fs::remove_file(&renamed).unwrap();
    fs::write(f.root.join("Costs.txt"), "A new file").unwrap();
    assert_eq!(f.sync(190_000).get("manifest").as_object().unwrap().len(), 1);
    assert_eq!(f.items("artifact")[0].text("name"), "Costs.txt");
    fs::remove_file(f.root.join("Costs.txt")).unwrap();
    assert!(f.sync(250_000).get("manifest").as_object().unwrap().is_empty());
    assert!(f.items("knowledge").is_empty() && f.items("artifact").is_empty());
    fs::write(f.root.join("Costs.txt"), "Final").unwrap();
    f.sync(310_000);
    f.mode("disconnect");
    assert!(f.items("folder").is_empty());
    assert!(!f.items("source")[0].has("folderId"));
    assert_eq!(f.items("knowledge")[0].text("text"), "Final");
    assert_eq!(fs::read_to_string(f.root.join("Costs.txt")).unwrap(), "Final");
}

#[test]
fn a_stale_scan_cannot_cross_a_pause_an_edit_or_a_membership_loss() {
    let f = setup();
    f.all_files();
    let plan = folder_sync::prepare(&f.store, f.epoch).unwrap().unwrap();
    f.mode("pause");
    let found = plan.scan();
    folder_sync::commit(&f.store, plan, found, f.epoch).unwrap();
    assert_eq!(f.folder().text("status"), "Paused");
    assert!(f.items("source").is_empty());

    f.mode("resume");
    f.sync(0);
    fs::write(f.root.join("Costs.txt"), "Changed on disk").unwrap();
    let note = f.items("knowledge").remove(0);
    let plan = folder_sync::prepare(&f.store, f.epoch + 65_000).unwrap().unwrap();
    f.act("brain.edit", rev(&note, json!({"title": "Edited", "text": "Save this edit"}))).unwrap();
    let found = plan.scan();
    folder_sync::commit(&f.store, plan, found, f.epoch + 65_000).unwrap();
    assert_eq!(f.folder().text("status"), "Needs attention");
    assert_eq!(f.get(&note).text("text"), "Save this edit");

    let f = setup_for(OTHER);
    f.join();
    f.connect_as(OTHER, json!({"/": true})).unwrap();
    let plan = folder_sync::prepare(&f.store, f.epoch).unwrap().unwrap();
    f.act("people.remove", json!({"address": OTHER})).unwrap();
    let found = plan.scan();
    folder_sync::commit(&f.store, plan, found, f.epoch).unwrap();
    let sql = "INSERT INTO members(workspace,address,role) VALUES(?,?,'member')";
    f.sql(sql, [&f.wid, OTHER]);
    assert!(f.theirs("source").is_empty());
    assert!(f.theirs("folder")[0].has("paused"));
}

#[test]
fn forgetting_a_copy_keeps_the_file_and_leaves_it_out_until_chosen_again() {
    let f = setup();
    f.all_files();
    let first = f.sync(0);
    let source = f.items("source").remove(0);
    f.act("source.delete", rev(&source, json!({}))).unwrap();
    assert!(f.root.join("Costs.txt").exists());
    assert_eq!(status(f.act("folder.choose", rev(&first, json!({"rules": {"/": true}})))), 409);
    let empty = f.sync(60_001);
    assert!(f.items("source").is_empty());
    for rules in [json!({"../etc": true}), json!({"a/../b": true}), json!({"/etc": true}), json!({"/": false})] {
        assert_eq!(status(f.act("folder.choose", rev(&empty, json!({"rules": rules})))), 422);
    }
    f.act("folder.choose", rev(&empty, json!({"rules": {"Costs.txt": true}}))).unwrap();
    let next = f.sync(60_005);
    assert_eq!(next.get("manifest").as_object().unwrap().len(), 1);
    f.act("folder.choose", rev(&next, json!({"rules": {"/": true, "Costs.txt": false}}))).unwrap();
    f.sync(60_010);
    assert!(f.items("knowledge").is_empty());
    assert_eq!(fs::read_to_string(f.root.join("Costs.txt")).unwrap(), PRICE);
}

#[test]
fn a_change_starts_its_private_schedule_without_names_or_knowledge() {
    let f = setup();
    let plan = f.all_files();
    let data = json!({"name": "Refresh", "prompt": "/search Pier", "agent": f.lead.id});
    let schedule = f.entry(f.act("schedule.save", data));
    let trigger = json!({"schedule": schedule.id, "scheduleVersion": schedule.version});
    f.act("folder.trigger", rev(&plan, trigger)).unwrap();
    f.sync(0);
    assert!(f.items("job").is_empty());
    f.approve_note(&f.items("knowledge")[0]);
    fs::write(f.root.join("extra.txt"), "New entry").unwrap();
    f.mode("sync");
    let folder = f.sync(3_000);
    let run = f.load(folder.text("lastRun"));
    assert_eq!(run.text("trigger"), "Folder change");
    assert!(run.items("attachments").is_empty() && run.has("folderEvent"));
    assert!(!serde_json::to_string(&run.data).unwrap().contains("Costs.txt"));
    assert_eq!(f.settle(&run).text("result"), "No matching approved knowledge.");
    assert_eq!(f.get(&schedule).int("next"), schedule.int("next"));
    fs::write(f.root.join("Costs.txt"), "Another price").unwrap();
    f.mode("sync");
    f.sync(6_000);
    assert_eq!(f.items("job").len(), 1);
    let second = f.sync(63_000);
    assert_eq!(f.items("job").len(), 2);
    f.settle(&f.load(second.text("lastRun")));
    f.act("schedule.enable", rev(&f.get(&schedule), json!({"enabled": false}))).unwrap();
    fs::write(f.root.join("Costs.txt"), "Updated prices").unwrap();
    let third = f.sync(124_000);
    assert!(third.text("triggerStatus").contains("unavailable"));
    assert!(!third.has("schedule"));
    assert_eq!(f.items("job").len(), 2);
}

#[test]
fn the_snapshot_shows_copies_but_no_signatures_or_pinned_schedule_text() {
    let f = setup();
    f.all_files();
    f.sync(0);
    let shown = f.snapshot(&f.wid, OWNER);
    let folder = shown["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "folder").unwrap();
    assert_eq!(keys(&folder["manifest"]["Costs.txt"]), ["artifact", "knowledge", "source"]);
    assert!(folder.get("triggerChoice").is_none());
}

#[test]
fn the_monitor_checks_due_folders_by_itself_until_stopped() {
    let f = setup();
    f.all_files();
    let monitor = folder_sync::Monitor::start(f.store.clone(), || true);
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while f.items("knowledge").is_empty() {
        assert!(std::time::Instant::now() < limit, "no check");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    monitor.stop();
    assert_eq!(f.folder().text("status"), "Sync complete");
}

#[test]
fn copying_pauses_when_this_mac_is_nearly_full_until_the_person_goes_on() {
    let disk = tempfile::tempdir().unwrap();
    let root = disk.path().join("reading");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("Costs.txt"), PRICE).unwrap();
    let mut config = Config { keep_free: u64::MAX, user: OWNER.into(), ..Config::default() };
    config.folders.insert("Board".into(), root.clone());
    let f = Folders { crew: Crew::with(config), disk, root, epoch: now() };
    f.all_files();
    let folder = f.sync(0);
    assert!(folder.has("paused") && folder.text("issue").contains("nearly full"), "{}", folder.text("issue"));
    assert!(f.items("source").is_empty());
    f.not_due(120_000);
    f.mode("resume");
    assert!(f.sync(240_000).has("paused"), "still full");
    let room = f.store.view(&f.wid, OWNER, |ctx| crew_core::storage::room(ctx, f.dir.path())).unwrap();
    assert_eq!(room["left"], 0);
}

#[test]
fn a_folder_of_more_than_a_thousand_entries_is_listed_and_a_large_choice_is_copied_in_steps() {
    let f = setup();
    for n in 0..1100 {
        fs::write(f.root.join(format!("spare-{n:04}.bin")), "x").unwrap();
    }
    for n in 0..250 {
        fs::write(f.root.join(format!("note-{n:03}.txt")), format!("Entry {n}")).unwrap();
    }
    assert_eq!(folder_io::scan(&f.root, None).unwrap().paths().len(), 251);
    f.all_files();
    let copied = |folder: &Entry| folder.get("manifest").as_object().unwrap().len();
    let folder = f.sync(0);
    assert_eq!((folder.text("status"), copied(&folder)), ("Syncing", 100));
    let shown = f.snapshot(&f.wid, OWNER);
    let seen = shown["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "folder").unwrap();
    assert_eq!((seen["skipped"].as_object().unwrap().len(), seen["skippedMore"].as_i64()), (200, Some(900)));
    assert_eq!((copied(&f.sync(1)), copied(&f.sync(2))), (200, 251));
    f.not_due(3);

    for n in 0..250 {
        fs::write(f.root.join(format!("note-{n:03}.txt")), format!("Changed entry {n}")).unwrap();
    }
    f.mode("sync");
    assert_eq!(f.sync(10).text("status"), "Syncing");
    f.sync(11);
    assert_eq!(f.sync(12).text("status"), "Synced with skips");
    let stale = f.items("knowledge").iter().filter(|k| k.text("text").starts_with("Entry ")).count();
    assert_eq!(stale, 0, "every changed file was read in the end");
}

#[test]
fn a_choice_larger_than_the_interface_can_hold_is_refused_in_words() {
    let f = setup();
    for n in 0..2000 {
        fs::write(f.root.join(format!("{n}.txt")), "x").unwrap();
    }
    f.all_files();
    let folder = f.sync(0);
    assert_eq!(folder.text("issue"), "Select at most 2,000 files, up to 500 MB in total.");
}

#[test]
fn unreadable_files_ahead_of_good_ones_do_not_stall_the_copy() {
    let f = setup();
    // Not text in any encoding Mercury reads, and together more than one step may read.
    let damaged = vec![0xffu8; 26_000_000];
    for name in ["a1.csv", "a2.csv"] {
        fs::write(f.root.join(name), &damaged).unwrap();
    }
    fs::write(f.root.join("notes.md"), "Opening hours").unwrap();
    f.all_files();
    f.sync(0);
    let folder = f.sync(1);
    let copied = folder.get("manifest").as_object().unwrap();
    assert!(copied.contains_key("notes.md"), "{copied:?}");
    assert_eq!(folder.text("status"), "Synced with skips");
    f.not_due(2);
    let skipped: Vec<_> = folder.get("skipped").as_object().unwrap().keys().cloned().collect();
    assert_eq!(skipped, ["a1.csv", "a2.csv"], "still listed although not read again");
    let shown = f.snapshot(&f.wid, OWNER);
    let seen = shown["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "folder").unwrap();
    assert!(seen.get("unreadable").is_none(), "no signatures reach the interface");
    // A file that was mended is read again.
    fs::write(f.root.join("a1.csv"), "item,price").unwrap();
    f.mode("sync");
    assert!(f.sync(10).get("manifest").as_object().unwrap().contains_key("a1.csv"));
}

#[test]
fn a_very_large_folder_is_checked_less_often_and_keeps_only_the_first_reasons() {
    let f = setup();
    for n in 0..6000 {
        fs::write(f.root.join(format!("spare-{n:04}.bin")), "x").unwrap();
    }
    f.all_files();
    let folder = f.sync(0);
    assert_eq!((folder.get("skipped").as_object().unwrap().len(), folder.int("skippedMore")), (200, 5800));
    f.not_due(60_000);
    f.sync(120_000);
}
