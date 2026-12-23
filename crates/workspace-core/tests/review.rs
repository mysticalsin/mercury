//! Sequences that lost or hid notes.

use std::fs;
use std::time::{Duration, SystemTime};

use workspace_core::{NoteEdit, NoteItem, WorkspaceVault};

const P1: &str = "the first passphrase";
const P2: &str = "the second passphrase";

fn open(dir: &tempfile::TempDir) -> WorkspaceVault {
    WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap()
}

fn vault() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = open(&dir);
    (dir, vault)
}

fn note(vault: &WorkspaceVault, title: &str, folder: &str) -> NoteItem {
    let edit = NoteEdit { title: Some(title.into()), body: Some(format!("About {title}")), folder: Some(folder.into()).filter(|f: &String| !f.is_empty()), ..Default::default() };
    vault.save_note(edit).unwrap()
}

fn attach(vault: &WorkspaceVault, id: &str, name: &str, content: &str) -> String {
    vault.add_note_attachment(id, name, "text/plain", content.as_bytes()).unwrap().1.id
}

fn content(vault: &WorkspaceVault, id: &str) -> Vec<(String, String)> {
    let note = vault.note(id).unwrap();
    note.attachments.iter().map(|f| (f.name.clone(), String::from_utf8_lossy(&vault.read_attachment(id, &f.id, None).unwrap().1).into_owned())).collect()
}

fn owned(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

// ---- 2: deleted attachments of a locked note ----

#[test]
fn a_deleted_attachment_comes_back_after_locks_and_unlocks() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    let file = attach(&vault, &made.id, "a.txt", "rope");
    vault.delete_attachment(&made.id, &file).unwrap();
    for passphrase in [P1, P2] {
        vault.lock_note(&made.id, passphrase).unwrap();
        vault.unlock_note(&made.id, passphrase, true).unwrap();
    }
    let item = vault.list_trash().remove(0);
    assert_eq!(item.title, "a.txt");
    vault.restore(&item.id).unwrap();
    assert_eq!(content(&vault, &made.id), owned(&[("a.txt", "rope")]));
    vault.lock_note(&made.id, P1).unwrap();
    vault.unlock_note(&made.id, P1, true).unwrap();
    assert_eq!(content(&vault, &made.id), owned(&[("a.txt", "rope")]));
}

#[test]
fn one_damaged_attachment_does_not_keep_a_note_locked() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    attach(&vault, &made.id, "good.txt", "rope");
    attach(&vault, &made.id, "bad.txt", "sail");
    let locked = vault.lock_note(&made.id, P1).unwrap();
    fs::write(vault.root().join(&locked.attachments[1].path), "damaged").unwrap();
    let open = vault.unlock_note(&made.id, P1, true).unwrap();
    assert!(!open.locked && open.body.contains("About Plan"));
    assert_eq!(vault.read_attachment(&made.id, &open.attachments[0].id, None).unwrap().1, b"rope");
    assert_eq!(open.attachments[1].name, "bad.txt (still locked)");
    assert!(vault.read_attachment(&made.id, &open.attachments[1].id, None).is_err());
    assert!(vault.root().join(&open.attachments[1].path).exists(), "what is left of it stays");
}

// ---- 3: copies made outside share files ----

fn copied_by_hand(vault: &WorkspaceVault, of: &NoteItem) -> String {
    let rel = of.path.replace(".md", " copy.md");
    fs::copy(vault.root().join(&of.path), vault.root().join(&rel)).unwrap();
    vault.load_notes().into_iter().find(|n| n.path == rel).unwrap().id
}

#[test]
fn locking_or_deleting_a_note_leaves_the_files_of_its_copy() {
    let (_dir, vault) = vault();
    for (title, lock) in [("Locked one", true), ("Deleted one", false)] {
        let made = note(&vault, title, "");
        attach(&vault, &made.id, "a.txt", "rope");
        let made = vault.note(&made.id).unwrap();
        let copy = copied_by_hand(&vault, &made);
        if lock {
            vault.lock_note(&made.id, P1).unwrap();
        } else {
            vault.delete_note(&made.id).unwrap();
        }
        assert_eq!(content(&vault, &copy), owned(&[("a.txt", "rope")]), "{title}");
    }
}

#[test]
fn a_locked_note_is_not_duplicated_and_a_copy_made_by_hand_unlocks_on_its_own() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    attach(&vault, &made.id, "a.txt", "rope");
    let locked = vault.lock_note(&made.id, P1).unwrap();
    assert!(vault.duplicate_note(&made.id).is_err());
    let copy = copied_by_hand(&vault, &locked);
    let first = vault.unlock_note(&made.id, P1, true).unwrap();
    let second = vault.unlock_note(&copy, P1, true).unwrap();
    assert!(first.id != second.id && first.path != second.path);
    assert_ne!(first.attachments[0].path, second.attachments[0].path);
    vault.delete_note(&first.id).unwrap();
    assert_eq!(content(&vault, &second.id), owned(&[("a.txt", "rope")]));
}

// ---- 4: a folder is not left half moved ----

fn unmoved(vault: &WorkspaceVault, good: &NoteItem, why: &str) {
    for done in [vault.rename_folder("Work", "Trade").map(drop), vault.delete_folder("Work").map(drop)] {
        let error = done.unwrap_err().to_string();
        assert!(error.contains(why), "{error}");
        assert_eq!(vault.note(&good.id).unwrap().path, good.path);
        assert!(vault.list_folders().contains(&"Work".to_string()));
    }
}

#[test]
fn a_note_that_cannot_move_is_named_before_anything_moves() {
    let (_dir, vault) = vault();
    let good = note(&vault, "Alpha", "Work");
    fs::write(vault.root().join("Notes/Work/Odd.md"), "---\nid: odd\nlocked: true\n---\nplain\n").unwrap();
    unmoved(&vault, &good, "Notes/Work/Odd.md");
}

#[cfg(target_os = "macos")]
#[test]
fn a_note_locked_in_finder_is_named_before_anything_moves() {
    let (_dir, vault) = vault();
    let good = note(&vault, "Alpha", "Work");
    let held = note(&vault, "Beta", "Work");
    let flag = |flag: &str| assert!(std::process::Command::new("chflags").arg(flag).arg(vault.root().join(&held.path)).status().unwrap().success());
    flag("uchg");
    unmoved(&vault, &good, "Notes/Work/Beta.md");
    flag("nouchg");
}

#[test]
fn a_very_long_file_name_can_be_saved_and_moved() {
    let (_dir, vault) = vault();
    let rel = format!("Notes/Work/{}.md", "n".repeat(240));
    fs::create_dir_all(vault.root().join("Notes/Work")).unwrap();
    fs::write(vault.root().join(rel), "---\nid: long\n---\nText\n").unwrap();
    vault.pin_note("long", true).unwrap();
    vault.rename_folder("Work", "Trade").unwrap();
    assert!(vault.note("long").unwrap().path.starts_with("Notes/Trade/"));
}

// ---- 5: names that only the disk can give ----

#[cfg(unix)]
#[test]
fn a_note_named_with_a_colon_on_disk_is_saved_and_deleted() {
    let (_dir, vault) = vault();
    fs::write(vault.root().join("Notes/Q3:Q4 plan.md"), "---\nid: colon\n---\nText\n").unwrap();
    assert_eq!(vault.pin_note("colon", true).unwrap().path, "Notes/Q3:Q4 plan.md");
    assert!(vault.delete_note("colon").unwrap());
    assert!(!vault.root().join("Notes/Q3:Q4 plan.md").exists() && vault.note("colon").is_err());
    let item = vault.list_trash().remove(0);
    vault.restore(&item.id).unwrap();
    assert!(vault.note("colon").is_ok());
}

// ---- 6 and 10: finishing locks ----

fn put_back(path: &std::path::Path, content: &str, when: SystemTime) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
    fs::File::options().write(true).open(path).unwrap().set_modified(when).unwrap();
}

#[test]
fn a_readable_file_of_a_note_made_outside_does_not_survive_its_lock() {
    let dir = tempfile::tempdir().unwrap();
    let vault = open(&dir);
    let plain = vault.root().join("Attachments/elsewhere/map.txt");
    let before = SystemTime::now() - Duration::from_secs(60);
    put_back(&plain, "the hidden cove", before);
    let list = serde_json::json!([{ "id": "a", "name": "map.txt", "path": "Attachments/elsewhere/map.txt", "mime": "", "size_bytes": 15 }]).to_string();
    fs::write(vault.root().join("Notes/Out.md"), format!("---\nid: out\nattachments_json: {}\n---\nText\n", serde_json::Value::from(list))).unwrap();
    vault.lock_note("out", P1).unwrap();
    put_back(&plain, "the hidden cove", before);
    open(&dir);
    assert!(!plain.exists());
}

#[test]
fn a_file_with_other_content_is_never_removed_whatever_its_date() {
    let dir = tempfile::tempdir().unwrap();
    let vault = open(&dir);
    let made = note(&vault, "Plan", "");
    attach(&vault, &made.id, "a.txt", "rope");
    let plain = vault.root().join(&vault.note(&made.id).unwrap().attachments[0].path);
    vault.lock_note(&made.id, P1).unwrap();
    // From another computer, whose clock is behind.
    put_back(&plain, "knot", SystemTime::now() - Duration::from_secs(3600));
    open(&dir);
    assert_eq!(fs::read_to_string(&plain).unwrap(), "knot");
}

#[cfg(unix)]
#[test]
fn links_and_missing_files_are_not_locked() {
    let (dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    attach(&vault, &made.id, "a.txt", "rope");
    let file = vault.root().join(&vault.note(&made.id).unwrap().attachments[0].path);
    let outside = dir.path().join("outside.txt");
    fs::rename(&file, &outside).unwrap();
    let missing = vault.lock_note(&made.id, P1).unwrap_err().to_string();
    assert!(missing.contains("a.txt"), "{missing}");
    std::os::unix::fs::symlink(&outside, &file).unwrap();
    let linked = vault.lock_note(&made.id, P1).unwrap_err().to_string();
    assert!(linked.contains("link"), "{linked}");
    let away = dir.path().join("note.md");
    let linked = note(&vault, "Linked", "");
    fs::rename(vault.root().join(&linked.path), &away).unwrap();
    std::os::unix::fs::symlink(&away, vault.root().join(&linked.path)).unwrap();
    if vault.note(&linked.id).is_ok() {
        assert!(vault.lock_note(&linked.id, P1).is_err());
    }
    assert!(!vault.note(&made.id).unwrap().locked && fs::read_to_string(away).unwrap().contains("About Linked"));
}

#[test]
fn restoring_beside_a_taken_name_points_the_note_at_the_restored_file() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    let file = attach(&vault, &made.id, "a.txt", "rope");
    let path = vault.note(&made.id).unwrap().attachments[0].path.clone();
    vault.delete_attachment(&made.id, &file).unwrap();
    put_back(&vault.root().join(&path), "someone else", SystemTime::now());
    vault.restore(&vault.list_trash()[0].id).unwrap();
    assert_eq!(content(&vault, &made.id), owned(&[("a.txt", "rope")]));
}

#[test]
fn folders_that_people_made_are_where_their_notes_belong() {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path(), "Notes").unwrap();
    let long = "a long folder name ".repeat(7);
    let folders = ["Two  spaces", "Q3? plans", "Q3: goals", &"a".repeat(90), &"漢".repeat(27), long.trim(), "Notes", "Notes/Deeper"];
    for folder in folders {
        let at = dir.path().join("Notes").join(folder);
        fs::create_dir_all(&at).unwrap();
        fs::write(at.join("Plan.md"), format!("Plan in {folder}\n")).unwrap();
    }
    assert_eq!(vault.tidy_plan().moves, []);
    for folder in folders {
        let path = format!("Notes/{folder}/Plan.md");
        let note = vault.load_notes().into_iter().find(|n| n.path == path).unwrap_or_else(|| panic!("{path}"));
        let edit = NoteEdit { id: Some(note.id.clone()), body: Some("Changed".into()), folder: Some(note.folder.clone()), ..NoteEdit::default() };
        let saved = vault.save_note(edit).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(saved.path, path);
    }
    // A note moved into one of them goes to the directory that is there.
    let new = vault.save_note(NoteEdit { title: Some("New".into()), ..NoteEdit::default() }).unwrap();
    for folder in ["Q3? plans", "Notes/Notes", long.trim()] {
        let moved = vault.move_note_folder(&new.id, folder).unwrap();
        assert_eq!(moved.path, format!("Notes/{}/New.md", folder.trim_start_matches("Notes/")));
    }
}

#[test]
fn an_export_does_not_rewrite_encrypted_text() {
    use std::io::Read;
    let (_dir, vault) = vault();
    // Base64 can spell the start of a key by chance.
    let locked = "---\nid: note_sealed\ntitle: Locked\nlocked: true\nencrypted_blob: 'MERCURY-AES256:c2FsdA==:bm9uY2U=:abc+AKIA1234567890ABCDEF+xyz='\n---\n";
    fs::write(vault.root().join("Notes/Sealed.md"), locked).unwrap();
    let export = vault.export_zip().unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(export.content)).unwrap();
    let mut kept = String::new();
    zip.by_name("Notes/Sealed.md").unwrap().read_to_string(&mut kept).unwrap();
    assert_eq!(kept, locked);
}
