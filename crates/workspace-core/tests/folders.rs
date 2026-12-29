//! The folders on disk are the folders in Mercury (docs/rebuild/FOLDERS.md).

use std::fs;
use std::io::{Cursor, Write};

use workspace_core::{NoteEdit, NoteItem, SmartFolder, SourceText, WorkspaceVault, load_smart_folders, save_account_items, save_smart_folder};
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

#[test]
fn a_new_title_leaves_links_by_another_name_as_they_were_written() {
    let (_dir, vault) = vault();
    let acme = note(&vault, "Acme Corporation", "");
    let path = vault.root().join(&acme.path);
    let raw = fs::read_to_string(&path).unwrap().replacen("---\n", "---\naliases: [Acme, ACME Corp]\n", 1);
    fs::write(&path, raw).unwrap();
    let edit = NoteEdit { title: Some("Day".into()), body: Some("met [[Acme]] team, signed with [[ACME Corp]], wrote [[Acme Corporation]]".into()), ..Default::default() };
    let day = vault.save_note(edit).unwrap();
    let rename = NoteEdit { id: Some(acme.id.clone()), title: Some("Acme master record".into()), ..Default::default() };
    vault.save_note(rename).unwrap();
    let body = vault.note(&day.id).unwrap().body;
    assert_eq!(body.trim(), "met [[Acme]] team, signed with [[ACME Corp]], wrote [[Acme master record]]");
}

#[test]
fn a_moved_note_does_not_keep_the_old_folder_in_its_file() {
    let (_dir, vault) = vault();
    let plan = note(&vault, "Plan", "");
    assert!(fs::read_to_string(vault.root().join(&plan.path)).unwrap().contains("folder: \"Notes\""));
    let moved = vault.move_note_folder(&plan.id, "Test/Plans").unwrap();
    assert_eq!(moved.path, "Notes/Test/Plans/Plan.md");
    let file = fs::read_to_string(vault.root().join(&moved.path)).unwrap();
    assert!(file.contains("folder: \"Test/Plans\"") && !file.contains("folder: \"Notes\""), "{file}");
}

#[test]
fn a_renamed_folder_takes_its_links_its_smart_folders_and_its_closed_state_along() {
    let (_dir, vault) = vault();
    note(&vault, "Keel", "Boat");
    vault.set_folder_closed("Boat", true).unwrap();
    let edit = NoteEdit { title: Some("Index".into()), body: Some("[[Boat/Keel]] and [[Keel]] and [plan](Boat/Keel.md)".into()), ..Default::default() };
    let index = vault.save_note(edit).unwrap();
    let smart = load_smart_folders(vault.root()).remove(0);
    save_smart_folder(vault.root(), SmartFolder { id: "sf_boat".into(), folder: Some("Boat".into()), ..smart }).unwrap();

    vault.rename_folder("Boat", "Ship").unwrap();

    assert_eq!(vault.note(&index.id).unwrap().body.trim(), "[[Notes/Ship/Keel]] and [[Keel]] and [plan](Ship/Keel.md)");
    assert_eq!(vault.closed_folders().unwrap(), ["Ship"]);
    let smart = load_smart_folders(vault.root());
    assert_eq!(smart.iter().find(|f| f.id == "sf_boat").unwrap().folder.as_deref(), Some("Ship"));
}

#[test]
fn a_deleted_folder_sends_its_notes_to_the_trash_and_a_closed_one_stays_closed() {
    let (_dir, vault) = vault();
    let secret = note(&vault, "Salary", "Private/Pay");
    vault.create_folder("Private/Empty").unwrap();
    vault.set_folder_closed("Private", true).unwrap();

    assert_eq!(vault.trash_folder("Private").unwrap(), 1);

    assert!(vault.list_folders().iter().all(|f| !f.starts_with("Private")));
    assert!(!vault.root().join("Notes/Private").exists());
    let trashed = vault.list_trash().into_iter().find(|item| item.title == "Salary").unwrap();
    vault.restore(&trashed.id).unwrap();
    assert_eq!(vault.note(&secret.id).unwrap().folder, "Private/Pay");
    assert!(vault.for_assistants().note(&secret.id).is_err());
}

#[test]
fn an_export_brought_into_a_new_vault_gives_the_same() {
    let (_a, from) = vault();
    fs::create_dir_all(from.root().join("Clients/attachments")).unwrap();
    fs::write(from.root().join("Clients/attachments/acme-chart.png"), [137, 80, 78, 71]).unwrap();
    fs::write(from.root().join("Clients/Clients.base"), "views: []\n").unwrap();
    fs::write(from.root().join("Clients/Acme.md"), "![[acme-chart.png]]\n").unwrap();
    from.set_folder_closed("Secret Clients", true).unwrap();
    from.create_folder("Secret Clients").unwrap();
    let mine = load_smart_folders(from.root()).pop().unwrap();
    save_smart_folder(from.root(), SmartFolder { id: "sf_mine".into(), name: "Mine".into(), ..mine }).unwrap();
    let export = from.export_zip().unwrap();

    let (_b, to) = vault();
    to.set_folder_closed("Private", true).unwrap();
    let report = to.import_zip(&export.content).unwrap();
    assert!(report.problems.iter().all(|p| p.path.starts_with("Notes/")), "{report:?}");
    for file in ["Clients/attachments/acme-chart.png", "Clients/Clients.base", "Clients/Acme.md"] {
        assert_eq!(fs::read(to.root().join(file)).unwrap(), fs::read(from.root().join(file)).unwrap(), "{file}");
    }
    assert_eq!(to.closed_folders().unwrap(), ["Private", "Secret Clients"]);
    assert!(to.list_folders().contains(&"Secret Clients".to_string()) || to.closed().folder("Secret Clients"));
    assert!(load_smart_folders(to.root()).iter().any(|folder| folder.name == "Mine"));
    assert!(!to.root().join("What is not in this export.txt").exists());
}

#[test]
fn a_canvas_left_behind_in_a_closed_folder_stays_closed() {
    for delete in [true, false] {
        let (_dir, vault) = vault();
        note(&vault, "Salary", "Private");
        fs::write(vault.root().join("Notes/Private/map.canvas"), "{\"nodes\":[],\"edges\":[]}").unwrap();
        vault.set_folder_closed("Private", true).unwrap();
        if delete {
            vault.trash_folder("Private").unwrap();
        } else {
            vault.rename_folder("Private", "Archive").unwrap();
        }
        assert!(vault.closed().file("Notes/Private/map.canvas"), "delete: {delete}");
    }
}

#[test]
fn deleting_a_folder_takes_only_the_notes_listed_under_that_spelling() {
    let (_dir, vault) = vault();
    note(&vault, "Plan", "Work");
    fs::write(vault.root().join("Notes/Work/Other.md"), "---\nfolder: work\n---\nWritten by another program.\n").unwrap();
    let listed = vault.load_notes().iter().filter(|n| n.folder == "Work").count();
    assert_eq!(listed, 1);

    assert_eq!(vault.trash_folder("Work").unwrap(), listed);
    assert_eq!(titled(&vault, "Other").len(), 1);
}

#[test]
fn an_older_copy_of_a_closed_note_comes_in_closed() {
    let (_dir, vault) = vault();
    let salary = note(&vault, "Salary", "");
    vault.set_note_closed(&salary.id, true).unwrap();
    let export = vault.export_zip().unwrap();
    vault.save_note(NoteEdit { id: Some(salary.id.clone()), body: Some("Edited since".into()), ..Default::default() }).unwrap();

    vault.import_zip(&export.content).unwrap();

    let both = titled(&vault, "Salary");
    assert_eq!(both.len(), 2);
    assert!(both.iter().all(|n| vault.closed().note(n)), "{both:?}");
}

#[test]
fn a_folder_that_an_export_was_unzipped_into_can_be_exported_again() {
    let (_dir, vault) = vault();
    fs::write(vault.root().join("What is not in this export.txt"), "From an earlier export.").unwrap();
    vault.export_zip().unwrap();
}
