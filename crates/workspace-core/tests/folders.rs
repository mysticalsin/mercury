//! The folders on disk are the folders in Mercury (docs/rebuild/FOLDERS.md).

use std::fs;
use std::io::{Cursor, Write};

use workspace_core::{NoteEdit, NoteItem, SourceText, WorkspaceVault, save_account_items};
use zip::write::SimpleFileOptions;

fn vault() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    (dir, vault)
}

fn note(vault: &WorkspaceVault, title: &str, folder: &str) -> NoteItem {
    let edit = NoteEdit { title: Some(title.into()), body: Some(format!("About {title}")), folder: Some(folder.into()).filter(|f: &String| !f.is_empty()), ..Default::default() };
    vault.save_note(edit).unwrap()
}

fn titled(vault: &WorkspaceVault, title: &str) -> Vec<NoteItem> {
    vault.load_notes().into_iter().filter(|n| n.title == title).collect()
}

fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut out);
    for (name, content) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    out.into_inner()
}

fn sync(vault: &WorkspaceVault, stamp: &str) {
    let text = SourceText { title: "Offer".into(), folder: "Gmail".into(), body: "Signed".into(), tags: vec![], category: "email", created: None, updated: None };
    save_account_items(vault, "gmail", "Gmail", vec![("m1".into(), stamp.into(), text)], &[]).unwrap();
}

const ARCHIVED: &str = "---\nid: \"note_zip1\"\ntitle: \"Route\"\nfolder: \"Work\"\n---\n\nNorth then east.\n";

#[test]
fn every_way_of_adding_lands_in_its_folder() {
    let (_dir, vault) = vault();
    assert_eq!(note(&vault, "Loose", "").path, "Notes/Loose.md");
    assert_eq!(note(&vault, "Deep", "Work/Plans").path, "Notes/Work/Plans/Deep.md");
    let linked = vault.upsert_note_full(None, "Site", "x", None, None, vec![], Some("Links"), None, None, None).unwrap();
    assert_eq!(linked.path, "Notes/Links/Site.md");
    sync(&vault, "1");
    assert_eq!(titled(&vault, "Offer")[0].path, "Notes/Gmail/Offer.md");
    let report = vault.import_zip(&zip_of(&[("Notes/Route.md", ARCHIVED)])).unwrap();
    assert_eq!(report.paths, ["Notes/Work/Route.md"], "{report:?}");
}

#[test]
fn importing_or_syncing_again_makes_no_duplicate() {
    let (_dir, vault) = vault();
    let archive = zip_of(&[("Notes/Route.md", ARCHIVED)]);
    vault.import_zip(&archive).unwrap();
    assert_eq!(vault.import_zip(&archive).unwrap().imported_files, 0);
    vault.move_note_folder("note_zip1", "Home").unwrap();
    assert_eq!(vault.import_zip(&archive).unwrap().imported_files, 0, "also after the note has moved");
    sync(&vault, "1");
    let offer = titled(&vault, "Offer")[0].id.clone();
    vault.move_note_folder(&offer, "Home").unwrap();
    sync(&vault, "2");
    assert_eq!((titled(&vault, "Route").len(), titled(&vault, "Offer").len()), (1, 1));
    assert_eq!(vault.note(&offer).unwrap().path, "Notes/Home/Offer.md", "a sync leaves a moved note where it is");
}

#[test]
fn names_that_differ_only_in_case_or_unicode_form_are_one() {
    let (_dir, vault) = vault();
    let first = note(&vault, "Plan", "Caf\u{e9}");
    let second = note(&vault, "plan", "cafe\u{301}");
    assert_eq!((first.path.as_str(), second.path.as_str()), ("Notes/Caf\u{e9}/Plan.md", "Notes/Caf\u{e9}/plan 2.md"));
    assert_eq!(fs::read_dir(vault.root().join("Notes")).unwrap().flatten().filter(|e| e.path().is_dir()).count(), 1);
    assert_eq!(vault.note(&first.id).unwrap().body.trim(), "About Plan");
}

#[test]
fn moving_a_note_moves_its_file_and_everything_still_works() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Harbor", "Work/Plans");
    vault.pin_note(&made.id, true).unwrap();
    let (_, file) = vault.add_note_attachment(&made.id, "a.txt", "text/plain", b"rope").unwrap();
    note(&vault, "Index", "");
    fs::write(vault.root().join("Notes/Work/Plans/.DS_Store"), "x").unwrap();
    let moved = vault.move_note_folder(&made.id, "Home").unwrap();
    assert_eq!(moved.path, "Notes/Home/Harbor.md");
    assert!(!vault.root().join("Notes/Work").exists(), "folders Mercury empties go");
    assert!(moved.pinned && vault.read_attachment(&made.id, &file.id, None).unwrap().1 == b"rope");
    assert_eq!(vault.search("Harbor", 5)[0].path, moved.path);
    assert!(vault.delete_note(&made.id).unwrap());
    assert!(!vault.root().join("Notes/Home").exists());
    let item = vault.list_trash()[0].id.clone();
    vault.restore(&item).unwrap();
    let back = vault.note(&made.id).unwrap();
    assert_eq!((back.path.as_str(), back.folder.as_str()), ("Notes/Home/Harbor.md", "Home"));
}

#[test]
fn renaming_and_deleting_a_folder_move_the_files() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Harbor", "Work/Plans");
    vault.create_folder("Kept").unwrap();
    vault.rename_folder("Work", "Trade").unwrap();
    assert_eq!(vault.note(&made.id).unwrap().path, "Notes/Trade/Plans/Harbor.md");
    assert!(!vault.root().join("Notes/Work").exists());
    vault.rename_folder("Trade", "trade").unwrap();
    assert_eq!(vault.note(&made.id).unwrap().path, "Notes/trade/Plans/Harbor.md");
    note(&vault, "Harbor", "");
    vault.delete_folder("trade").unwrap();
    assert_eq!(vault.note(&made.id).unwrap().path, "Notes/Harbor 2.md", "nothing is overwritten");
    assert!(!vault.root().join("Notes/trade").exists());
    assert!(vault.list_folders().contains(&"Kept".to_string()));
}

#[test]
fn a_crash_between_the_rename_and_the_write_loses_nothing() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Harbor", "Home");
    let root = vault.root();
    // The file has been renamed and its folder line not written yet.
    fs::create_dir_all(root.join("Notes/Work")).unwrap();
    fs::rename(root.join(&made.path), root.join("Notes/Work/Harbor.md")).unwrap();
    let found = vault.note(&made.id).unwrap();
    assert_eq!((found.folder.as_str(), found.body.trim()), ("Work", "About Harbor"), "the disk wins");
    // Directly in Notes, the line in the file is the folder of an older note.
    fs::write(root.join("Notes/Old.md"), "---\nid: \"note_old\"\nfolder: \"Work\"\n---\n\nStays.\n").unwrap();
    let old = vault.note("note_old").unwrap();
    assert_eq!((old.folder.as_str(), old.path.as_str()), ("Work", "Notes/Old.md"));
    vault.pin_note("note_old", true).unwrap();
    assert_eq!(vault.note("note_old").unwrap().path, "Notes/Old.md", "older notes stay until a person asks");
}

#[cfg(unix)]
#[test]
fn neither_dots_nor_links_lead_out_of_the_vault() {
    let (dir, vault) = vault();
    let outside = dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, vault.root().join("Notes/Away")).unwrap();
    let linked = note(&vault, "Secret", "Away");
    assert_eq!((linked.path.as_str(), linked.folder.as_str()), ("Notes/Secret.md", "Away"));
    let dotted = vault.upsert_note_full(None, "../../Up", "x", None, None, vec![], Some("a/b"), None, None, None).unwrap();
    assert!(dotted.path.starts_with("Notes/a/b/"), "{}", dotted.path);
    vault.import_zip(&zip_of(&[("Notes/Away/In.md", "text"), ("Notes/Other.md", "---\nfolder: \"../../x\"\n---\ny\n")])).unwrap();
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    assert!(!dir.path().join("x").exists() && vault.root().join("Notes/x/Other.md").exists());
}
