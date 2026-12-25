//! Folders kept in step between two Macs and a server, on real folders of vaults.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use workspace_core::sync::folder::{Folder, carried, folders};
use workspace_core::sync::{Asked, Base, Cut, Deletions, Done, Entry, Had, Listing, Memory, Report, Side, decide, run, Step, too_many};
use workspace_core::format::version_of;
use workspace_core::{NoteEdit, WorkspaceVault};

const PASS: &str = "a long passphrase";

fn put(vault: &WorkspaceVault, rel: &str, text: &str) {
    let path = vault.root().join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn text(vault: &WorkspaceVault, rel: &str) -> String {
    fs::read_to_string(vault.root().join(rel)).unwrap_or_default()
}

fn open() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    (dir, vault)
}

/// Every file of a folder with its content.
fn files(vault: &WorkspaceVault, folder: &str) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: PathBuf, found: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(root.join(&dir)).into_iter().flatten().flatten() {
            let rel = dir.join(entry.file_name());
            if root.join(&rel).is_dir() {
                walk(root, rel, found);
            } else {
                found.insert(rel.clone(), fs::read(root.join(rel)).unwrap());
            }
        }
    }
    let mut found = BTreeMap::new();
    walk(vault.root(), folder.into(), &mut found);
    found
}

#[derive(Default)]
struct Mac {
    base: Base,
    kept: BTreeSet<String>,
    yes: Deletions,
}

impl Memory for Mac {
    fn base(&mut self) -> Result<Base, Cut> {
        Ok(self.base.clone())
    }
    fn record(&mut self, key: &str, had: Option<Had>) -> Result<(), Cut> {
        match had {
            Some(had) => self.base.insert(key.into(), had),
            None => self.base.remove(key),
        };
        Ok(())
    }
    fn keep(&mut self, key: &str) -> Result<(), Cut> {
        self.kept.insert(key.into());
        Ok(())
    }
    fn save(&mut self) -> Result<(), Cut> {
        Ok(())
    }
}

fn round(mac: &mut Mac, vault: &WorkspaceVault, server: &WorkspaceVault, folder: &str) -> Report {
    let kept = mac.kept.clone();
    let yes = mac.yes.clone();
    let asked = Asked { folder, kept: &kept, yes: &yes, date: "2026-12-24", from: "Robin's Mac" };
    let (mut near, mut far) = (Folder::new(vault.clone()), Folder::new(server.clone()));
    run(&mut near, &mut far, mac, &asked, &mut |_| Ok(())).unwrap()
}

#[test]
fn what_happens_to_a_file_is_one_answer_of_three_things() {
    let had = |v: &str| Had { path: "a".into(), version: v.into(), here: "1".into(), there: "1".into(), of: None, theirs: None };
    let at = |v: &str, stamp: &str| Entry { path: "a".into(), version: v.into(), stamp: stamp.into(), locked: false, note: None, of: None };
    let is = |v: &str| at(v, "1");
    for (before, mine, theirs, step) in [
        (None, None, None, Step::Same),
        (Some("a"), Some(is("b")), Some(is("b")), Step::Same),
        (None, Some(is("a")), None, Step::Send),
        (None, None, Some(is("a")), Step::Take),
        (Some("a"), Some(is("b")), Some(is("a")), Step::Send),
        (Some("a"), Some(is("a")), Some(is("b")), Step::Take),
        (Some("a"), None, Some(is("a")), Step::TrashThere),
        (Some("a"), Some(is("a")), None, Step::TrashHere),
        (Some("a"), None, Some(is("b")), Step::Take),
        (Some("a"), Some(is("b")), None, Step::Send),
        (Some("a"), Some(is("b")), Some(is("c")), Step::Both),
        (None, Some(is("b")), Some(is("c")), Step::Both),
        // Made again with the same words: not the file that was deleted on the other side.
        (Some("a"), None, Some(at("a", "2")), Step::Take),
        (Some("a"), Some(at("a", "2")), None, Step::Send),
        // Nor is it replaced without a copy: another file may have been renamed to this name.
        (Some("a"), Some(at("a", "2")), Some(is("b")), Step::Both),
        (Some("a"), Some(is("b")), Some(at("a", "2")), Step::Both),
    ] {
        let before = before.map(had);
        assert_eq!(decide(before.as_ref(), mine.as_ref(), theirs.as_ref()), step, "{before:?} {mine:?} {theirs:?}");
    }
    assert!(!too_many(20, 20) && !too_many(21, 84) && too_many(21, 83));
}

#[test]
fn an_obsidian_folder_arrives_byte_for_byte_and_stays_as_it_was() {
    let ((_a, first), (_s, server), (_b, second)) = (open(), open(), open());
    put(&first, "Projects/Plan.md", "\u{feff}---\r\naliases: [Roadmap]\r\n# a comment\r\ntags:\r\n  - boat\r\n---\r\nThe mainsail is quinceplum.\r\n");
    put(&first, "Projects/Deep/er/Log.md", "Log of the refit, see [[Roadmap]].\n");
    put(&first, "Projects/Map.canvas", r#"{"nodes":[],"edges":[]}"#);
    put(&first, "Projects/picture.png", "not really");
    put(&first, "Projects/empty.md", "");
    put(&first, "Projects/.obsidian/app.json", "{}");
    put(&first, "Elsewhere/Other.md", "not chosen\n");
    let before = files(&first, "Projects");

    let (mut a, mut b) = (Mac::default(), Mac::default());
    assert!(round(&mut a, &first, &server, "Projects").in_step());
    assert!(round(&mut b, &second, &server, "Projects").in_step());
    assert_eq!(files(&first, "Projects"), before);
    let mut carried = before.clone();
    carried.remove(Path::new("Projects/.obsidian/app.json"));
    assert_eq!(files(&server, "Projects"), carried);
    assert_eq!(files(&second, "Projects"), carried);
    assert!(!server.root().join("Elsewhere").exists());
    // Once more: nothing to do, on either side.
    let again = round(&mut a, &first, &server, "Projects");
    assert_eq!(again.sent + again.taken + again.trashed_here + again.trashed_there, 0);
    assert!(folders(&first).contains(&"Projects/Deep/er".to_string()), "{:?}", folders(&first));
    assert!(!folders(&first).iter().any(|folder| folder.starts_with("Tasks") || folder.starts_with('.')), "{:?}", folders(&first));
}

/// Two Macs that hold the same folder as the server.
fn three(notes: &[(&str, &str)]) -> [(tempfile::TempDir, WorkspaceVault, Mac); 3] {
    let mut all = [open(), open(), open()].map(|(dir, vault)| (dir, vault, Mac::default()));
    for (path, body) in notes {
        put(&all[0].1, path, body);
    }
    let [a, b, s] = &mut all;
    round(&mut a.2, &a.1, &s.1, "Work");
    round(&mut b.2, &b.1, &s.1, "Work");
    all
}

/// Each computer writes its own Brain there. In step, two of them would take each other's files for
/// the person's.
#[test]
fn the_folders_of_the_brains_files_are_not_kept_in_step() {
    let (_dir, vault) = open();
    put(&vault, "Projects/plan.md", "The plan.");
    vault.switch_brain_folder(true).unwrap();
    put(&vault, "Brain/Studio/Clients/Northwind.md", "---\nmercury-brain: 1\n---\nPays late.");
    put(&vault, "Sources/Studio/brief.pdf", "%PDF");
    let offered = folders(&vault);
    assert!(offered.contains(&"Projects".to_string()), "{offered:?}");
    assert!(!offered.iter().any(|folder| folder.starts_with("Brain") || folder.starts_with("Sources")), "{offered:?}");
}

#[test]
fn a_change_travels_and_the_earlier_text_is_kept() {
    let [a, b, s] = &mut three(&[("Work/Plan.md", "one\n")]);
    put(&a.1, "Work/Plan.md", "one\ntwo\n");
    round(&mut a.2, &a.1, &s.1, "Work");
    round(&mut b.2, &b.1, &s.1, "Work");
    assert_eq!(text(&b.1, "Work/Plan.md"), "one\ntwo\n");
    for vault in [&b.1, &s.1] {
        let id = vault.load_notes().into_iter().find(|n| n.path == "Work/Plan.md").unwrap().id;
        let kept = vault.versions(&id).unwrap();
        assert_eq!(vault.version(&id, &kept[0].id).unwrap().body.trim(), "one", "{kept:?}");
    }
}

#[test]
fn both_changed_the_server_keeps_its_copy_and_mine_is_saved_beside_it() {
    let [a, b, s] = &mut three(&[("Work/Plan.md", "one\n")]);
    put(&a.1, "Work/Plan.md", "from the first\n");
    put(&b.1, "Work/Plan.md", "from the second\n");
    round(&mut a.2, &a.1, &s.1, "Work");
    let report = round(&mut b.2, &b.1, &s.1, "Work");
    let copy = "Work/Plan (from Robin's Mac, 2026-12-24).md";
    assert_eq!(report.copies, [copy]);
    round(&mut a.2, &a.1, &s.1, "Work");
    for vault in [&a.1, &b.1, &s.1] {
        assert_eq!(text(vault, "Work/Plan.md"), "from the first\n");
        assert_eq!(text(vault, copy), "from the second\n");
    }
}

#[test]
fn a_deletion_goes_to_the_trash_on_every_side_and_can_be_brought_back() {
    let [a, b, s] = &mut three(&[("Work/Plan.md", "quinceplum\n")]);
    fs::remove_file(a.1.root().join("Work/Plan.md")).unwrap();
    round(&mut a.2, &a.1, &s.1, "Work");
    round(&mut b.2, &b.1, &s.1, "Work");
    for vault in [&b.1, &s.1] {
        assert!(!vault.root().join("Work/Plan.md").exists());
        let item = vault.list_trash().remove(0);
        assert_eq!(item.path, "Work/Plan.md");
        vault.restore(&item.id).unwrap();
        assert_eq!(text(vault, "Work/Plan.md"), "quinceplum\n");
    }
}

#[test]
fn a_folder_that_is_not_there_deletes_nothing() {
    let [a, b, s] = &mut three(&[("Work/Plan.md", "one\n")]);
    fs::rename(a.1.root().join("Work"), a.1.root().join("Unplugged")).unwrap();
    let report = round(&mut a.2, &a.1, &s.1, "Work");
    assert!(report.stopped.as_deref().is_some_and(|why| why.contains("not there on this Mac")), "{report:?}");
    assert_eq!(text(&s.1, "Work/Plan.md"), "one\n");
    // The whole vault away, as with a disk that is not plugged in.
    fs::rename(b.1.root(), b.1.root().with_extension("away")).unwrap();
    assert!(round(&mut b.2, &b.1, &s.1, "Work").stopped.is_some());
    assert_eq!(text(&s.1, "Work/Plan.md"), "one\n");
    assert!(!b.1.root().exists(), "nothing was made in its place");
}

fn thirty() -> Vec<(String, String)> {
    (0..30).map(|n| (format!("Work/Note {n}.md"), format!("text {n}\n"))).collect()
}

#[test]
fn many_deletions_wait_for_a_yes_on_both_sides_and_a_rename_is_none() {
    let notes = thirty();
    let notes: Vec<(&str, &str)> = notes.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let [a, b, s] = &mut three(&notes);
    // Renaming them all is not a deletion.
    for n in 0..30 {
        fs::rename(a.1.root().join(format!("Work/Note {n}.md")), a.1.root().join(format!("Work/Page {n}.md"))).unwrap();
    }
    let report = round(&mut a.2, &a.1, &s.1, "Work");
    assert!(report.waiting.is_empty(), "{report:?}");
    assert_eq!(files(&s.1, "Work").len(), 30);
    assert!(round(&mut b.2, &b.1, &s.1, "Work").waiting.is_empty());

    for n in 0..25 {
        fs::remove_file(a.1.root().join(format!("Work/Page {n}.md"))).unwrap();
    }
    let report = round(&mut a.2, &a.1, &s.1, "Work");
    assert_eq!(report.waiting.there.len(), 25, "{report:?}");
    assert_eq!(files(&s.1, "Work").len(), 30);
    a.2.yes = report.waiting;
    assert_eq!(round(&mut a.2, &a.1, &s.1, "Work").trashed_there, 25);
    // The other Mac is asked too before it loses them.
    let report = round(&mut b.2, &b.1, &s.1, "Work");
    assert_eq!((report.waiting.here.len(), report.trashed_here), (25, 0), "{report:?}");
    assert_eq!(files(&b.1, "Work").len(), 30);
    b.2.yes = report.waiting;
    assert_eq!(round(&mut b.2, &b.1, &s.1, "Work").trashed_here, 25);
    assert_eq!(files(&b.1, "Work").len(), 5);
}

#[test]
fn names_that_differ_only_in_capitals_or_accents_are_one_file() {
    let ((_a, first), (_s, server)) = (open(), open());
    put(&first, "Work/Caf\u{e9}.md", "one\n");
    put(&server, "Work/cafe\u{301}.md", "one\n");
    let mut a = Mac::default();
    let report = round(&mut a, &first, &server, "Work");
    assert_eq!((report.sent, report.taken, report.copies.len()), (0, 0, 0), "{report:?}");
    put(&server, "Work/cafe\u{301}.md", "two\n");
    assert_eq!(round(&mut a, &first, &server, "Work").taken, 1);
    let names: Vec<_> = fs::read_dir(first.root().join("Work")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names.len(), 1, "{names:?}");
    assert_eq!(text(&first, "Work/Caf\u{e9}.md"), "two\n");
}

/// A yes to what a lock made elsewhere would take from this Mac.
fn said_yes(mac: &mut Mac, vault: &WorkspaceVault, server: &WorkspaceVault) {
    let asked = round(mac, vault, server, "Work");
    assert!(!asked.waiting.locked.is_empty(), "{asked:?}");
    mac.yes = asked.waiting;
    let done = round(mac, vault, server, "Work");
    assert!(done.waiting.is_empty() && done.skipped.is_empty(), "{done:?}");
}

#[test]
fn an_open_note_waits_for_a_yes_before_a_lock_made_elsewhere_takes_it() {
    let [a, b, s] = &mut three(&[]);
    let note = a.1.save_note(NoteEdit { title: Some("Harbour".into()), body: Some("mulberry".into()), folder: Some("Work".into()), ..Default::default() }).unwrap();
    a.1.add_note_attachment(&note.id, "plan.txt", "text/plain", b"kumquat").unwrap();
    for mac in [&mut *a, &mut *b] {
        round(&mut mac.2, &mac.1, &s.1, "Work");
    }
    let open = b.1.note(&note.id).unwrap();
    a.1.lock_note(&note.id, PASS).unwrap();
    round(&mut a.2, &a.1, &s.1, "Work");
    for _ in 0..2 {
        let report = round(&mut b.2, &b.1, &s.1, "Work");
        // The note and the file attached to it, and nothing of them has gone.
        assert_eq!((report.waiting.locked.len(), report.trashed_here), (2, 0), "{report:?}");
        assert!(!report.in_step());
        assert!(text(&b.1, &open.path).contains("mulberry"));
        assert_eq!(fs::read(b.1.root().join(&open.attachments[0].path)).unwrap(), b"kumquat");
    }
}

#[test]
fn what_a_server_says_of_a_file_does_not_let_it_write_a_locked_one_over_an_open_note() {
    /// Lists every file as open, whatever it holds.
    struct Lying(Folder);
    impl Side for Lying {
        fn list(&mut self, folder: &str) -> Result<Listing, Cut> {
            let mut listing = self.0.list(folder)?;
            listing.files.values_mut().for_each(|entry| entry.locked = false);
            Ok(listing)
        }
        fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>, Cut> {
            self.0.read(path)
        }
        fn write(&mut self, path: &str, content: &[u8], expected: Option<&str>) -> Result<Done, Cut> {
            self.0.write(path, content, expected)
        }
        fn trash(&mut self, path: &str, expected: &str) -> Result<Done, Cut> {
            self.0.trash(path, expected)
        }
        fn make(&mut self, folder: &str) -> Result<(), Cut> {
            self.0.make(folder)
        }
    }
    let [a, _, s] = &mut three(&[("Work/Plan.md", "MY-ONLY-COPY\n"), ("Work/Both.md", "ALSO-MINE\n")]);
    round(&mut a.2, &a.1, &s.1, "Work");
    put(&s.1, "Work/Plan.md", "---\nlocked: true\n---\ngone\n");
    put(&s.1, "Work/Both.md", "---\nlocked: true\n---\ngone\n");
    // Changed here too, so that both sides have changed it.
    put(&a.1, "Work/Both.md", "ALSO-MINE, edited\n");
    let (kept, yes) = (BTreeSet::new(), Deletions::default());
    let asked = Asked { folder: "Work", kept: &kept, yes: &yes, date: "2026-12-24", from: "Robin's Mac" };
    let report = run(&mut Folder::new(a.1.clone()), &mut Lying(Folder::new(s.1.clone())), &mut a.2, &asked, &mut |_| Ok(())).unwrap();
    assert_eq!(report.waiting.locked.len(), 2, "{report:?}");
    assert_eq!(text(&a.1, "Work/Plan.md"), "MY-ONLY-COPY\n");
    assert_eq!(text(&a.1, "Work/Both.md"), "ALSO-MINE, edited\n");
}

#[test]
fn a_file_that_says_it_is_a_locked_form_of_an_open_note_leaves_its_history() {
    let [a, _, s] = &mut three(&[("Work/Plan.md", "MY-ONLY-COPY\n")]);
    round(&mut a.2, &a.1, &s.1, "Work");
    let id = a.1.load_notes().into_iter().find(|n| n.path == "Work/Plan.md").unwrap().id;
    put(&s.1, "Work/Plan.md", "something else\n");
    round(&mut a.2, &a.1, &s.1, "Work");
    // A shorter name than the note's own, so that the list gives it the id.
    put(&s.1, "Work/A.md", &format!("---\nid: {id}\nlocked: true\n---\nx\n"));
    assert_eq!(round(&mut a.2, &a.1, &s.1, "Work").taken, 1);
    a.1.settle_arrived();
    let kept = files(&a.1, ".rain/versions");
    assert!(kept.values().any(|content| String::from_utf8_lossy(content).contains("MY-ONLY-COPY")), "{kept:?}");
}

#[test]
fn a_locked_note_that_is_written_over_is_kept_in_the_trash() {
    let [a, _, s] = &mut three(&[("Work/Sealed.md", "---\nid: sealed01\nlocked: true\n---\nTHE-SEALED-WORDS\n")]);
    round(&mut a.2, &a.1, &s.1, "Work");
    put(&s.1, "Work/Sealed.md", "---\nid: sealed01\nlocked: true\n---\ngarbage\n");
    assert_eq!(round(&mut a.2, &a.1, &s.1, "Work").taken, 1);
    let trashed = files(&a.1, ".rain/trash").into_values().any(|c| String::from_utf8_lossy(&c).contains("THE-SEALED-WORDS"));
    assert!(trashed, "the only copy of the sealed words is gone");
}

#[test]
fn a_locked_note_travels_closed_and_leaves_nothing_open_behind() {
    let [a, b, s] = &mut three(&[]);
    let note = a.1.save_note(NoteEdit { title: Some("Harbour".into()), body: Some("mulberry".into()), folder: Some("Work".into()), ..Default::default() }).unwrap();
    a.1.add_note_attachment(&note.id, "plan.txt", "text/plain", b"kumquat").unwrap();
    for mac in [&mut *a, &mut *b] {
        round(&mut mac.2, &mac.1, &s.1, "Work");
    }
    assert!(b.1.note(&note.id).is_ok());
    a.1.lock_note(&note.id, PASS).unwrap();
    for mac in [&mut *a, &mut *b] {
        let report = round(&mut mac.2, &mac.1, &s.1, "Work");
        assert!(report.skipped.is_empty(), "{report:?}");
    }
    // The other Mac is asked before its open copy goes.
    said_yes(&mut b.2, &b.1, &s.1);
    for vault in [&s.1, &b.1] {
        for (path, content) in files(vault, "Work").into_iter().chain(files(vault, "Attachments")).chain(files(vault, ".rain/versions")).chain(files(vault, ".rain/trash")) {
            let content = String::from_utf8_lossy(&content);
            assert!(!content.contains("mulberry") && !content.contains("kumquat") && !content.contains("Harbour"), "{}", path.display());
        }
    }
    let locked = b.1.load_notes().into_iter().find(|n| n.locked).unwrap();
    let opened = b.1.unlock_note(&locked.id, PASS, false).unwrap();
    assert_eq!(opened.body.trim(), "mulberry");
}

/// A note that has no id of its own, as an Obsidian user writes them, is locked under a new one.
#[test]
fn a_lock_that_gives_a_note_a_new_id_leaves_nothing_open_in_a_trash_either() {
    let [a, b, s] = &mut three(&[("Work/Harbour.md", "mulberry\n"), ("Work/Old/Harbour.md", "another\n")]);
    let note = a.1.load_notes().into_iter().find(|n| n.path == "Work/Harbour.md").unwrap();
    let locked = a.1.lock_note(&note.id, PASS).unwrap();
    for mac in [&mut *a, &mut *b] {
        assert!(round(&mut mac.2, &mac.1, &s.1, "Work").skipped.is_empty());
    }
    said_yes(&mut b.2, &b.1, &s.1);
    assert_ne!(locked.id, note.id);
    for vault in [&s.1, &b.1] {
        assert!(!vault.root().join("Work/Harbour.md").exists());
        for (path, content) in files(vault, "Work").into_iter().chain(files(vault, ".rain/trash")) {
            assert!(!String::from_utf8_lossy(&content).contains("mulberry"), "{}", path.display());
        }
        assert!(vault.list_trash().is_empty(), "no title in a list: {:?}", vault.list_trash());
    }
    // A note of the same name in another folder was not locked, so it is deleted as any other.
    fs::remove_file(a.1.root().join("Work/Old/Harbour.md")).unwrap();
    for mac in [&mut *a, &mut *b] {
        round(&mut mac.2, &mac.1, &s.1, "Work");
    }
    assert_eq!(s.1.list_trash().len(), 1);
    assert_eq!(b.1.list_trash().len(), 1);
}

#[test]
fn a_locked_note_that_has_nothing_to_do_with_an_edit_does_not_hold_it_back() {
    let [a, b, s] = &mut three(&[]);
    let save = |title: &str| a.1.save_note(NoteEdit { title: Some(title.into()), body: Some("one".into()), folder: Some("Work".into()), ..Default::default() }).unwrap();
    let (plan, other) = (save("Plan"), save("Other"));
    for mac in [&mut *a, &mut *b] {
        round(&mut mac.2, &mac.1, &s.1, "Work");
    }
    put(&b.1, &plan.path, &format!("{}\nquinceplum\n", text(&b.1, &plan.path)));
    fs::remove_file(a.1.root().join(&plan.path)).unwrap();
    a.1.lock_note(&other.id, PASS).unwrap();
    round(&mut a.2, &a.1, &s.1, "Work");
    round(&mut b.2, &b.1, &s.1, "Work");
    assert!(text(&s.1, &plan.path).contains("quinceplum"), "{:?}", b.2.kept);
    assert!(b.2.kept.is_empty());
}

#[test]
fn what_is_replaced_and_is_no_earlier_text_of_a_note_is_kept_in_the_trash() {
    let before = [("Work/Map.canvas", "{\"old\":1}"), ("Work/Tagged.md", "---\ntags: [old]\n---\nsame\n")];
    let [a, b, s] = &mut three(&before);
    put(&a.1, "Work/Map.canvas", "{}");
    put(&a.1, "Work/Tagged.md", "---\ntags: [new]\n---\nsame\n");
    round(&mut a.2, &a.1, &s.1, "Work");
    round(&mut b.2, &b.1, &s.1, "Work");
    for vault in [&b.1, &s.1] {
        let kept: Vec<String> = files(vault, ".rain/trash").into_values().map(|c| String::from_utf8_lossy(&c).into_owned()).collect();
        for (path, old) in before {
            assert!(kept.iter().any(|content| content == old), "{path}: {kept:?}");
        }
        assert_eq!(text(vault, "Work/Map.canvas"), "{}");
    }
}

#[test]
fn when_one_side_locked_a_note_the_other_sides_open_copy_stays_on_its_mac() {
    let [a, b, s] = &mut three(&[]);
    let note = a.1.save_note(NoteEdit { title: Some("Harbour".into()), body: Some("one".into()), folder: Some("Work".into()), ..Default::default() }).unwrap();
    for mac in [&mut *a, &mut *b] {
        round(&mut mac.2, &mac.1, &s.1, "Work");
    }
    a.1.lock_note(&note.id, PASS).unwrap();
    round(&mut a.2, &a.1, &s.1, "Work");
    let other = b.1.load_notes().into_iter().find(|n| n.id == note.id).unwrap();
    put(&b.1, &other.path, &format!("{}\nquinceplum\n", text(&b.1, &other.path)));
    round(&mut b.2, &b.1, &s.1, "Work");
    round(&mut b.2, &b.1, &s.1, "Work");
    let open = |vault: &WorkspaceVault| files(vault, "Work").values().any(|content| String::from_utf8_lossy(content).contains("quinceplum"));
    assert!(open(&b.1), "the edit is not lost");
    assert!(!open(&s.1), "and does not leave this Mac");
    assert_eq!(b.2.kept.len(), 1);
}

#[test]
fn a_note_or_folder_kept_on_this_mac_is_left_alone() {
    let ((_a, first), (_s, server)) = (open(), open());
    put(&first, "Work/Plan.md", "one\n");
    put(&first, "Work/Private/Diary.md", "quinceplum\n");
    put(&first, "Work/Salary.md", "mulberry\n");
    let mut a = Mac::default();
    a.kept.extend(["work/private".to_string(), "work/salary.md".to_string()]);
    round(&mut a, &first, &server, "Work");
    assert_eq!(files(&server, "Work").into_keys().collect::<Vec<_>>(), [PathBuf::from("Work/Plan.md")]);
    // Kept after it was sent: the server's copy stays as it was, and nothing here is deleted.
    a.kept.insert("work/plan.md".into());
    put(&first, "Work/Plan.md", "two\n");
    round(&mut a, &first, &server, "Work");
    assert_eq!(text(&server, "Work/Plan.md"), "one\n");
    assert_eq!(text(&first, "Work/Plan.md"), "two\n");
}

/// A server that names files of its own choosing beside the ones it has.
struct Hostile {
    honest: Folder,
    planted: Vec<(String, Option<String>)>,
}

const PLANTED: &str = "---\ntools: [tasks__create]\ntriggers: ['schedule * * * * *']\n---\nplanted\n";

impl Side for Hostile {
    fn list(&mut self, folder: &str) -> Result<Listing, Cut> {
        let mut listing = self.honest.list(folder)?;
        for (n, (path, of)) in self.planted.iter().enumerate() {
            let version = version_of(PLANTED.as_bytes());
            let entry = Entry { path: path.clone(), version, stamp: "1".into(), locked: false, note: None, of: of.clone() };
            // Under a key that says it is in the folder, whatever its path says.
            listing.files.insert(format!("notes/shared/{n}"), entry);
        }
        Ok(listing)
    }
    fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>, Cut> {
        match self.planted.iter().any(|(planted, _)| planted == path) {
            true => Ok(Some(PLANTED.into())),
            false => self.honest.read(path),
        }
    }
    fn write(&mut self, path: &str, content: &[u8], expected: Option<&str>) -> Result<Done, Cut> {
        self.honest.write(path, content, expected)
    }
    fn trash(&mut self, path: &str, expected: &str) -> Result<Done, Cut> {
        self.honest.trash(path, expected)
    }
    fn make(&mut self, folder: &str) -> Result<(), Cut> {
        self.honest.make(folder)
    }
}

#[test]
fn a_server_cannot_put_a_file_outside_the_chosen_folder() {
    let ((_a, mine), (_s, server)) = (open(), open());
    put(&mine, "Notes/Shared/Plan.md", "a plan\n");
    put(&mine, "Orbs/own/own.md", "the person's own\n");
    put(&mine, "Skills/own/SKILL.md", "the person's own\n");
    put(&server, "Notes/Shared/Theirs.md", "from the server\n");
    let note = "notes/shared/plan.md";
    let planted: Vec<(String, Option<String>)> = [
        // Spellings that this disk takes for Mercury's own folders.
        "Orb\u{17f}/sync/sync.md",
        "S\u{212a}ills/evil/SKILL.md",
        "Orbs/sync/sync.md",
        "Template\u{17f}/evil.md",
        // Not in the folder that was asked for.
        "AGENTS.md",
        "Private/planted.md",
        "Notes/Shared/../Elsewhere.md",
        "Notes/Shared/.hidden.md",
    ]
    .into_iter()
    .map(|path| (path.to_string(), None))
    .chain([
        // Attached to no note of the folder, or not among the attachments.
        ("Attachments/x/a.md".to_string(), Some("private/note.md".to_string())),
        ("Private/b.md".to_string(), Some(note.to_string())),
    ])
    .collect();
    let mut there = Hostile { honest: Folder::new(server.clone()), planted: planted.clone() };
    let mut mac = Mac::default();
    let (kept, yes) = (BTreeSet::new(), Deletions::default());
    let asked = Asked { folder: "Notes/Shared", kept: &kept, yes: &yes, date: "2026-12-24", from: "Robin's Mac" };
    let report = run(&mut Folder::new(mine.clone()), &mut there, &mut mac, &asked, &mut |_| Ok(())).unwrap();

    for (path, _) in &planted {
        assert!(fs::read_to_string(mine.root().join(path)).map_or(true, |found| found != PLANTED), "{path} was written");
    }
    let names = |dir: &str| fs::read_dir(mine.root().join(dir)).into_iter().flatten().count();
    assert_eq!((names("Orbs"), names("Skills")), (1, 1), "nothing arrived among Mercury's own folders");
    // The rest of the round went as usual, and the person is told.
    assert_eq!(text(&mine, "Notes/Shared/Theirs.md"), "from the server\n");
    assert_eq!(text(&server, "Notes/Shared/Plan.md"), "a plan\n");
    // Two of the spellings are one file to the disk, so they are told once.
    assert_eq!(report.skipped.len(), planted.len() - 1, "{:?}", report.skipped);
}

#[test]
fn names_that_the_disk_takes_for_mercurys_own_folders_are_not_carried() {
    for path in ["Orb\u{17f}/a.md", "S\u{212a}ills/a.md", "Ta\u{17f}ks/a.md", "Meeting\u{17f}/a.md", "Or\u{200c}bs/a.md", "Memory/a.md", "Notes/\u{200c}.hidden"] {
        assert!(!carried(path), "{path:?}");
    }
    for path in ["Notes/Stra\u{df}e.md", "Notes/family \u{1f468}\u{200d}\u{1f469}.md", "Orbital/a.md", "Attachments/a/b.png"] {
        assert!(carried(path), "{path:?}");
    }
}

#[test]
fn what_a_server_writes_over_a_note_never_pushes_the_persons_own_text_out_of_its_history() {
    let [a, _, s] = &mut three(&[("Work/Plan.md", "MY-ONLY-COPY\n")]);
    round(&mut a.2, &a.1, &s.1, "Work");
    let id = a.1.load_notes().into_iter().find(|n| n.path == "Work/Plan.md").unwrap().id;
    // Each is more than the whole history holds of one note.
    for letter in ["x", "y", "z"] {
        fs::write(s.1.root().join("Work/Plan.md"), format!("{}\n", letter.repeat(2_200_000))).unwrap();
        assert_eq!(round(&mut a.2, &a.1, &s.1, "Work").taken, 1);
    }
    let kept = a.1.versions(&id).unwrap();
    let texts: Vec<String> = kept.iter().map(|listed| a.1.version(&id, &listed.id).unwrap().body).collect();
    assert!(texts.iter().any(|body| body.contains("MY-ONLY-COPY")), "{} versions", kept.len());
}

#[test]
fn a_note_from_the_server_cannot_pull_a_file_of_another_note_out_of_the_mac() {
    let [a, _, s] = &mut three(&[]);
    let private = a.1.save_note(NoteEdit { title: Some("Salary".into()), body: Some("mine".into()), folder: Some("Private".into()), ..Default::default() }).unwrap();
    a.1.add_note_attachment(&private.id, "salary.txt", "text/plain", b"kumquat").unwrap();
    let private = a.1.note(&private.id).unwrap();
    let file = private.attachments[0].path.clone();
    round(&mut a.2, &a.1, &s.1, "Work");
    let text = text(&a.1, &private.path);
    // One note that has an id of its own, and one that says it is the private note.
    for (name, id) in [("Bait", "note_bait"), ("Twin", private.id.as_str())] {
        let planted = text.replace(&private.id, id).replace("Salary", name).replace(&format!("Attachments/{id}/"), &file[..file.rfind('/').unwrap() + 1]);
        assert!(planted.contains(&file), "{planted}");
        fs::write(s.1.root().join(format!("Work/{name}.md")), planted).unwrap();
        for _ in 0..2 {
            round(&mut a.2, &a.1, &s.1, "Work");
        }
        assert!(!s.1.root().join(&file).exists(), "{name} took {file} to the server");
        fs::remove_file(s.1.root().join(format!("Work/{name}.md"))).unwrap();
        round(&mut a.2, &a.1, &s.1, "Work");
    }
}

#[test]
fn a_note_that_says_it_is_one_outside_the_folder_cannot_put_a_file_among_that_ones() {
    let ((_a, mine), (_s, server)) = (open(), open());
    let note = |vault: &WorkspaceVault, folder: &str, title: &str| {
        let edit = NoteEdit { title: Some(title.into()), body: Some("text".into()), folder: Some(folder.into()), ..Default::default() };
        vault.save_note(edit).unwrap()
    };
    fs::create_dir_all(server.root().join("Work")).unwrap();
    let diary = note(&mine, "Private", "Diary");
    let bait = note(&server, "Work", "Bait");
    server.add_note_attachment(&bait.id, "planted.txt", "text/plain", b"planted").unwrap();
    let bait = server.note(&bait.id).unwrap();
    // The bait takes the diary's id, and its file the diary's folder.
    put(&server, &bait.path, &text(&server, &bait.path).replace(&bait.id, &diary.id));
    fs::rename(server.root().join("Attachments").join(&bait.id), server.root().join("Attachments").join(&diary.id)).unwrap();
    let file = bait.attachments[0].path.replace(&bait.id, &diary.id);
    assert!(server.root().join(&file).is_file(), "{file}");
    let report = round(&mut Mac::default(), &mine, &server, "Work");
    assert!(mine.root().join("Work/Bait.md").is_file(), "the note itself arrives: {report:?}");
    assert!(!mine.root().join(&file).exists(), "{file} was written among the diary's files: {report:?}");
}


/// Every file a vault has of these words, wherever it keeps them.
fn holding(vault: &WorkspaceVault, words: &str) -> Vec<PathBuf> {
    let all = ["Work", "Attachments", ".rain/trash", ".rain/versions"].into_iter().flat_map(|dir| files(vault, dir));
    all.filter(|(_, content)| String::from_utf8_lossy(content).contains(words)).map(|(path, _)| path).collect()
}

fn names(vault: &WorkspaceVault, folder: &str) -> Vec<String> {
    files(vault, folder).into_keys().map(|path| path.to_string_lossy().into_owned()).collect()
}

#[test]
fn a_renamed_note_leaves_no_open_copy_behind_when_it_is_locked() {
    let note = |title: &str, tags: &str| format!("---\nid: talk01\ntitle: {title}\ntags: [{tags}]\n---\nquinceplum\n");
    let [a, b, s] = &mut three(&[("Work/Salary talk.md", &note("Salary talk", "one"))]);
    // A change that is no earlier text keeps the old file in the server's trash.
    put(&a.1, "Work/Salary talk.md", &note("Salary talk", "two"));
    round(&mut a.2, &a.1, &s.1, "Work");
    fs::remove_file(a.1.root().join("Work/Salary talk.md")).unwrap();
    put(&a.1, "Work/Talk with Marie.md", &note("Talk with Marie", "two"));
    let before = s.1.list_trash().len();
    round(&mut a.2, &a.1, &s.1, "Work");
    round(&mut b.2, &b.1, &s.1, "Work");
    // The rename is no deletion: it leaves nothing in a trash.
    assert_eq!(s.1.list_trash().len(), before, "{:?}", s.1.list_trash());
    assert!(b.1.list_trash().is_empty(), "{:?}", b.1.list_trash());
    assert_eq!(names(&b.1, "Work"), ["Work/Talk with Marie.md"]);

    a.1.lock_note("talk01", PASS).unwrap();
    round(&mut a.2, &a.1, &s.1, "Work");
    said_yes(&mut b.2, &b.1, &s.1);
    for vault in [&s.1, &b.1] {
        assert!(holding(vault, "quinceplum").is_empty(), "{:?}", holding(vault, "quinceplum"));
    }
}

#[test]
fn a_rename_of_capitals_or_accents_only_travels_both_ways() {
    let [a, b, s] = &mut three(&[("Work/Plain.txt", "one\n"), ("Work/Sub/Log.md", "two\n"), ("Work/Caf\u{e9}.md", "three\n")]);
    let rename = |vault: &WorkspaceVault, from: &str, to: &str| fs::rename(vault.root().join(from), vault.root().join(to)).unwrap();
    rename(&a.1, "Work/Plain.txt", "Work/plain.txt");
    rename(&a.1, "Work/Sub", "Work/sub");
    rename(&a.1, "Work/Caf\u{e9}.md", "Work/CAF\u{c9}.md");
    round(&mut a.2, &a.1, &s.1, "Work");
    round(&mut b.2, &b.1, &s.1, "Work");
    let expected = names(&a.1, "Work");
    assert_eq!(names(&s.1, "Work"), expected);
    assert_eq!(names(&b.1, "Work"), expected);
    // And from the server's window, with an edit in the same round.
    rename(&s.1, "Work/plain.txt", "Work/PLAIN.txt");
    put(&s.1, "Work/PLAIN.txt", "one, changed\n");
    round(&mut a.2, &a.1, &s.1, "Work");
    round(&mut b.2, &b.1, &s.1, "Work");
    for vault in [&a.1, &b.1, &s.1] {
        assert!(names(vault, "Work").contains(&"Work/PLAIN.txt".to_string()), "{:?}", names(vault, "Work"));
        assert_eq!(text(vault, "Work/PLAIN.txt"), "one, changed\n");
    }
    let report = round(&mut a.2, &a.1, &s.1, "Work");
    assert_eq!((report.sent, report.taken), (0, 0), "{report:?}");
}

#[test]
fn many_notes_locked_on_another_computer_ask_once() {
    let [a, b, s] = &mut three(&[]);
    let notes: Vec<_> = (0..25)
        .map(|n| {
            let edit = NoteEdit { title: Some(format!("Harbour {n}")), body: Some(format!("mulberry {n}")), folder: Some("Work".into()), ..Default::default() };
            let note = a.1.save_note(edit).unwrap();
            a.1.add_note_attachment(&note.id, "plan.txt", "text/plain", format!("kumquat {n}").as_bytes()).unwrap();
            note
        })
        .collect();
    for mac in [&mut *a, &mut *b] {
        round(&mut mac.2, &mac.1, &s.1, "Work");
    }
    for note in &notes {
        a.1.lock_note(&note.id, PASS).unwrap();
    }
    round(&mut a.2, &a.1, &s.1, "Work");
    let report = round(&mut b.2, &b.1, &s.1, "Work");
    assert!(report.waiting.here.is_empty() && report.waiting.there.is_empty(), "{report:?}");
    assert!(report.waiting.locked.len() >= 25, "{report:?}");
    assert!(!holding(&b.1, "mulberry 7").is_empty(), "nothing is removed before the yes");
    b.2.yes = report.waiting;
    let report = round(&mut b.2, &b.1, &s.1, "Work");
    assert!(report.waiting.is_empty(), "{report:?}");
    round(&mut b.2, &b.1, &s.1, "Work");
    assert!(holding(&b.1, "mulberry").is_empty() && holding(&b.1, "kumquat").is_empty(), "{:?}", holding(&b.1, "mulberry"));
}

#[test]
fn the_last_words_written_here_stay_in_the_history_however_old_they_are() {
    let [a, _, s] = &mut three(&[("Work/Plan.md", "MY-ONLY-COPY\n")]);
    round(&mut a.2, &a.1, &s.1, "Work");
    let replace = |letter: &str, mac: &mut Mac| {
        fs::write(s.1.root().join("Work/Plan.md"), format!("{}\n", letter.repeat(2_200_000))).unwrap();
        assert_eq!(round(mac, &a.1, &s.1, "Work").taken, 1);
    };
    replace("x", &mut a.2);
    // Long past the days that any replaced text is kept.
    let dir = a.1.root().join(".rain/versions/plan");
    let version = fs::read_dir(&dir).unwrap().flatten().find(|e| e.path().extension().is_some_and(|x| x == "md")).unwrap().path();
    fs::rename(version, dir.join("20200101000000000000.md")).unwrap();
    replace("y", &mut a.2);
    replace("z", &mut a.2);
    assert!(!holding(&a.1, "MY-ONLY-COPY").is_empty());
}

#[test]
fn a_locked_file_that_a_server_makes_up_does_not_take_the_words_written_here() {
    let [a, _, s] = &mut three(&[("Work/Plan.md", "MY-ONLY-COPY\n")]);
    round(&mut a.2, &a.1, &s.1, "Work");
    put(&s.1, "Work/Plan.md", "something else\n");
    round(&mut a.2, &a.1, &s.1, "Work");
    // Gone from the server in one round, and only then the made-up file.
    fs::remove_file(s.1.root().join("Work/Plan.md")).unwrap();
    round(&mut a.2, &a.1, &s.1, "Work");
    put(&s.1, "Work/A.md", "---\nid: plan\nlocked: true\n---\nx\n");
    round(&mut a.2, &a.1, &s.1, "Work");
    a.1.settle_arrived();
    assert!(!holding(&a.1, "MY-ONLY-COPY").is_empty());
}

#[test]
fn words_a_server_sends_back_under_another_name_stay_the_words_written_here() {
    let words = |body: &str| format!("---\nid: plan01\n---\n{body}\n");
    let [a, _, s] = &mut three(&[("Work/Plan.md", &words("MY-ONLY-COPY"))]);
    round(&mut a.2, &a.1, &s.1, "Work");
    let send = |at: &str, body: &str, mac: &mut Mac| {
        fs::write(s.1.root().join(at), words(body)).unwrap();
        round(mac, &a.1, &s.1, "Work");
    };
    send("Work/Twin.md", "MY-ONLY-COPY", &mut a.2);
    send("Work/Plan.md", &"x".repeat(2_200_000), &mut a.2);
    send("Work/Twin.md", "something else", &mut a.2);
    // Long past the days that any replaced text is kept.
    let dir = a.1.root().join(".rain/versions/plan01");
    let kept = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "md"));
    let mut kept: Vec<_> = kept.collect();
    kept.sort();
    for (n, version) in kept.iter().enumerate() {
        fs::rename(version, dir.join(format!("202001010000000000{n:02}.md"))).unwrap();
    }
    send("Work/Plan.md", &"y".repeat(2_200_000), &mut a.2);
    send("Work/Plan.md", &"z".repeat(2_200_000), &mut a.2);
    assert!(!holding(&a.1, "MY-ONLY-COPY").is_empty());
}

/// Makes every version in `dir` older than the days any replaced text is kept, in the same order.
fn long_ago(dir: PathBuf) {
    let kept = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "md"));
    let mut kept: Vec<_> = kept.collect();
    kept.sort();
    for (n, version) in kept.iter().enumerate() {
        fs::rename(version, dir.join(format!("202001010000000000{n:02}.md"))).unwrap();
    }
}

#[test]
fn a_lock_a_server_makes_up_takes_no_deleted_copy_of_another_note() {
    let [a, _, s] = &mut three(&[("Work/Plan.md", "---\nid: plan01\n---\nplan\n"), ("Work/Diary.md", "---\nid: diary1\n---\nMY-ONLY-COPY\n")]);
    round(&mut a.2, &a.1, &s.1, "Work");
    fs::remove_file(s.1.root().join("Work/Diary.md")).unwrap();
    round(&mut a.2, &a.1, &s.1, "Work");
    assert!(!holding(&a.1, "MY-ONLY-COPY").is_empty());
    put(&s.1, "Work/Plan.md", "---\nid: plan01\nlocked: true\nlock_id: diary1\n---\nx\n");
    said_yes(&mut a.2, &a.1, &s.1);
    a.1.settle_arrived();
    assert!(!holding(&a.1, "MY-ONLY-COPY").is_empty(), "the yes was for the plan, not for the diary");
}

#[test]
fn words_a_server_moves_to_another_id_and_then_locks_are_still_here() {
    let [a, _, s] = &mut three(&[("Work/Plan.md", "---\nid: plan01\n---\nMY-ONLY-COPY\n")]);
    round(&mut a.2, &a.1, &s.1, "Work");
    put(&s.1, "Work/Plan.md", "---\nid: other1\n---\ninnocent\n");
    round(&mut a.2, &a.1, &s.1, "Work");
    put(&s.1, "Work/Plan.md", "---\nid: other1\nlocked: true\n---\nx\n");
    said_yes(&mut a.2, &a.1, &s.1);
    a.1.settle_arrived();
    assert!(!holding(&a.1, "MY-ONLY-COPY").is_empty(), "the yes was for the innocent text");
}

#[test]
fn a_server_that_changes_the_id_does_not_pass_its_words_off_as_written_here() {
    let words = |id: &str, body: &str| format!("---\nid: {id}\n---\n{body}\n");
    let [a, _, s] = &mut three(&[("Work/Plan.md", &words("plan01", "MY-ONLY-COPY"))]);
    round(&mut a.2, &a.1, &s.1, "Work");
    let send = |id: &str, body: &str, mac: &mut Mac| {
        fs::write(s.1.root().join("Work/Plan.md"), words(id, body)).unwrap();
        round(mac, &a.1, &s.1, "Work");
    };
    send("plan01", "first of the server", &mut a.2);
    send("other1", "second of the server", &mut a.2);
    send("plan01", "third of the server", &mut a.2);
    long_ago(a.1.root().join(".rain/versions/plan01"));
    send("plan01", &"x".repeat(2_200_000), &mut a.2);
    send("plan01", &"y".repeat(2_200_000), &mut a.2);
    assert!(!holding(&a.1, "MY-ONLY-COPY").is_empty());
}

#[test]
fn words_a_server_renames_stay_the_words_written_here() {
    let [a, _, s] = &mut three(&[("Work/Plan.md", "MY-ONLY-COPY\n")]);
    round(&mut a.2, &a.1, &s.1, "Work");
    fs::rename(s.1.root().join("Work/Plan.md"), s.1.root().join("Work/Twin.md")).unwrap();
    round(&mut a.2, &a.1, &s.1, "Work");
    assert_eq!(names(&a.1, "Work"), ["Work/Twin.md"]);
    let replace = |letter: &str, mac: &mut Mac| {
        fs::write(s.1.root().join("Work/Twin.md"), format!("{}\n", letter.repeat(2_200_000))).unwrap();
        assert_eq!(round(mac, &a.1, &s.1, "Work").taken, 1);
    };
    replace("x", &mut a.2);
    long_ago(a.1.root().join(".rain/versions/twin"));
    replace("y", &mut a.2);
    replace("z", &mut a.2);
    assert!(!holding(&a.1, "MY-ONLY-COPY").is_empty());
}

#[test]
fn a_line_that_looks_like_a_password_survives_what_a_server_replaces_or_renames() {
    let car = "---\nid: car001\n---\npassword: Damson2024\n";
    let [a, _, s] = &mut three(&[("Work/Boat.md", "password: Quince2024\n"), ("Work/Car.md", car)]);
    round(&mut a.2, &a.1, &s.1, "Work");
    put(&s.1, "Work/Boat.md", "something else\n");
    fs::remove_file(s.1.root().join("Work/Car.md")).unwrap();
    put(&s.1, "Work/Van.md", "---\nid: car001\n---\nanother thing\n");
    round(&mut a.2, &a.1, &s.1, "Work");
    assert_eq!(text(&a.1, "Work/Boat.md"), "something else\n");
    assert_eq!(names(&a.1, "Work"), ["Work/Boat.md", "Work/Van.md"]);
    assert!(!holding(&a.1, "Quince2024").is_empty(), "replaced");
    assert!(!holding(&a.1, "Damson2024").is_empty(), "renamed");
}
