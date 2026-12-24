//! Folders kept in step between two Macs and a server, on real folders of vaults.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use workspace_core::sync::folder::{Folder, folders};
use workspace_core::sync::{Asked, Base, Cut, Deletions, Entry, Had, Memory, Report, decide, run, Step, too_many};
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
    let had = |v: &str| Had { path: "a".into(), version: v.into(), here: "1".into(), there: "1".into(), of: None };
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
