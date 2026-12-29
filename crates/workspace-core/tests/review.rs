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
    // Not without being told: the record that could open it later would be gone.
    let told = vault.unlock_note(&made.id, P1, true).unwrap_err().to_string();
    assert!(vault.note(&made.id).unwrap().locked);
    let open = vault.unlock_losing(&made.id, P1, &told).unwrap().0;
    assert!(!open.locked && open.body.contains("About Plan"));
    assert_eq!(vault.read_attachment(&made.id, &open.attachments[0].id, None).unwrap().1, b"rope");
    assert_eq!(open.attachments[1].name, "bad.txt (still locked)");
    assert!(vault.read_attachment(&made.id, &open.attachments[1].id, None).is_err());
    assert!(vault.root().join(&open.attachments[1].path).exists(), "what is left of it stays");
}

#[test]
fn only_the_files_that_were_named_are_given_up() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    attach(&vault, &made.id, "same.txt", "rope");
    attach(&vault, &made.id, "same.txt", "sail");
    let locked = vault.lock_note(&made.id, P1).unwrap();
    let path = |at: usize| vault.root().join(&locked.attachments[at].path);
    let good = fs::read(path(0)).unwrap();
    fs::write(path(0), "damaged").unwrap();
    let told = vault.unlock_note(&made.id, P1, true).unwrap_err().to_string();
    // The one that was named arrives and the other, of the same name, fails.
    fs::write(path(0), good).unwrap();
    fs::write(path(1), "damaged").unwrap();
    let refused = vault.unlock_losing(&made.id, P1, &told).unwrap_err().to_string();
    assert!(refused.contains("same.txt (file 2)"), "{refused}");
    assert!(vault.note(&made.id).unwrap().locked);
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
            // It is locked, and says which file is still readable.
            let said = vault.lock_note(&made.id, P1).unwrap_err().to_string();
            assert!(said.contains("is locked") && said.contains("a.txt"), "{said}");
            assert!(vault.note(&made.id).unwrap().locked);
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

// ---- Recheck ----

#[cfg(unix)]
fn mode(path: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// As a new start of Mercury: nothing is remembered of the files.
fn restart(dir: &tempfile::TempDir, vault: WorkspaceVault) -> WorkspaceVault {
    let index = vault.state_dir().join("search.db");
    drop(vault);
    for end in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(format!("{}{end}", index.display()));
    }
    open(dir)
}

/// Every file below `Attachments` that is not encrypted.
fn readable(vault: &WorkspaceVault) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for folder in fs::read_dir(vault.root().join("Attachments")).into_iter().flatten().flatten() {
        let files = fs::read_dir(folder.path()).unwrap().flatten().map(|e| e.path());
        found.extend(files.filter(|p| !p.to_string_lossy().ends_with(".locked")));
    }
    found
}

#[cfg(unix)]
#[test]
fn a_file_that_is_missing_or_cannot_be_read_stops_the_unlock() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    attach(&vault, &made.id, "a.txt", "rope");
    let locked = vault.lock_note(&made.id, P1).unwrap();
    let sealed = vault.root().join(&locked.attachments[0].path);
    let aside = vault.root().join("aside");
    let stays_locked = |why: &str| {
        assert!(vault.unlock_note(&made.id, P1, true).is_err(), "{why}");
        let now = vault.note(&made.id).unwrap();
        assert!(now.locked && now.attachments[0].path == locked.attachments[0].path, "{why}");
        assert_eq!(readable(&vault), Vec::<std::path::PathBuf>::new(), "{why}");
    };
    fs::rename(&sealed, &aside).unwrap();
    stays_locked("missing");
    fs::rename(&aside, &sealed).unwrap();
    mode(&sealed, 0o000);
    stays_locked("cannot be read");
    mode(&sealed, 0o600);
    vault.unlock_note(&made.id, P1, true).unwrap();
    assert_eq!(content(&vault, &made.id), [("a.txt".to_string(), "rope".to_string())]);
}

#[cfg(unix)]
#[test]
fn a_deleted_file_that_cannot_be_read_stops_the_unlock() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    let gone = attach(&vault, &made.id, "a.txt", "rope");
    vault.delete_attachment(&made.id, &gone).unwrap();
    vault.lock_note(&made.id, P1).unwrap();
    let item = vault.list_trash().remove(0);
    let kept = vault.root().join(".rain/trash").join(&item.id).join("0");
    mode(&kept, 0o000);
    assert!(vault.unlock_note(&made.id, P1, true).is_err());
    assert!(vault.note(&made.id).unwrap().locked);
    mode(&kept, 0o600);
    vault.unlock_note(&made.id, P1, true).unwrap();
    vault.restore(&item.id).unwrap();
    assert_eq!(content(&vault, &made.id), [("a.txt".to_string(), "rope".to_string())]);
}

#[cfg(unix)]
#[test]
fn an_unlock_that_cannot_write_the_note_leaves_nothing_readable() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Plan", "Deep");
    attach(&vault, &made.id, "a.txt", "rope");
    let gone = attach(&vault, &made.id, "b.txt", "sail");
    vault.delete_attachment(&made.id, &gone).unwrap();
    let locked = vault.lock_note(&made.id, P1).unwrap();
    let item = vault.list_trash().remove(0);
    let trashed = vault.root().join(".rain/trash").join(&item.id);
    let before = (fs::read(trashed.join("0")).unwrap(), fs::read(trashed.join("item.json")).unwrap());
    let folder = vault.root().join(&locked.path).parent().unwrap().to_path_buf();
    mode(&folder, 0o500);
    let refused = vault.unlock_note(&made.id, P1, true);
    mode(&folder, 0o700);
    assert!(refused.is_err());
    assert_eq!(readable(&vault), Vec::<std::path::PathBuf>::new());
    assert_eq!((fs::read(trashed.join("0")).unwrap(), fs::read(trashed.join("item.json")).unwrap()), before);
    vault.unlock_note(&made.id, P1, true).unwrap();
    vault.restore(&item.id).unwrap();
    assert_eq!(content(&vault, &made.id).len(), 2);
}

#[test]
fn a_lock_whose_last_step_fails_is_finished_at_the_next_start() {
    let (dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    attach(&vault, &made.id, "a.txt", "rope");
    // Without its tables the index refuses the locked note, after its file was written.
    vault.sync_index().unwrap();
    let db = rusqlite::Connection::open(vault.state_dir().join("search.db")).unwrap();
    let tables: Vec<String> = db.prepare("SELECT name FROM sqlite_master WHERE type='table'").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
    // All but the one that says the index is ready.
    for table in tables.iter().filter(|t| *t != "meta") {
        let _ = db.execute_batch(&format!("DROP TABLE \"{table}\""));
    }
    drop(db);
    assert!(vault.lock_note(&made.id, P1).is_err());
    assert!(vault.note(&made.id).unwrap().locked);
    assert_eq!(readable(&vault).len(), 1);
    let vault = restart(&dir, vault);
    assert!(vault.note(&made.id).unwrap().locked);
    assert_eq!(readable(&vault), Vec::<std::path::PathBuf>::new());
}

#[cfg(target_os = "macos")]
#[test]
fn a_note_that_cannot_be_read_at_start_keeps_its_unfinished_lock() {
    let (dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    attach(&vault, &made.id, "a.txt", "rope");
    let file = vault.root().join(&vault.note(&made.id).unwrap().attachments[0].path);
    let flag = |flag: &str| assert!(std::process::Command::new("chflags").arg(flag).arg(&file).status().unwrap().success());
    flag("uchg");
    assert!(vault.lock_note(&made.id, P1).is_err());
    flag("nouchg");
    let written = vault.root().join(vault.note(&made.id).unwrap().path);
    mode(&written, 0o000);
    let vault = restart(&dir, vault);
    mode(&written, 0o600);
    let vault = restart(&dir, vault);
    assert!(vault.note(&made.id).unwrap().locked);
    assert_eq!(readable(&vault), Vec::<std::path::PathBuf>::new());
}

#[test]
fn the_same_picture_added_elsewhere_is_not_taken_for_a_sealed_one() {
    let (dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    attach(&vault, &made.id, "photo.png", "pixels");
    vault.lock_note(&made.id, P1).unwrap();
    let copy = vault.root().join("Attachments/mine/photo.png");
    fs::create_dir_all(copy.parent().unwrap()).unwrap();
    fs::write(&copy, "pixels").unwrap();
    let old = SystemTime::now() - Duration::from_secs(3600);
    fs::File::options().write(true).open(&copy).unwrap().set_modified(old).unwrap();
    fs::write(vault.root().join("Notes/Album.md"), "![[photo.png]]\n").unwrap();
    drop(vault);
    let _vault = open(&dir);
    assert!(copy.exists());
}

#[test]
fn an_unfinished_lock_of_the_version_before_is_picked_up() {
    let (dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    let locked = vault.lock_note(&made.id, P1).unwrap();
    // As that version left it: locked, and the file still under its old name.
    fs::rename(vault.root().join(&locked.path), vault.root().join("Notes/Plan.md")).unwrap();
    let record = vault.state_dir().join("locking.txt");
    fs::write(&record, &locked.id).unwrap();
    drop(vault);
    let vault = open(&dir);
    assert!(vault.note(&locked.id).unwrap().path.starts_with("Notes/Locked "));
    assert!(!record.exists());
}

#[test]
fn a_file_that_is_lost_for_good_can_be_removed_and_the_note_unlocked() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    attach(&vault, &made.id, "a.txt", "rope");
    let locked = vault.lock_note(&made.id, P1).unwrap();
    fs::remove_file(vault.root().join(&locked.attachments[0].path)).unwrap();
    vault.delete_attachment(&made.id, &locked.attachments[0].id).unwrap();
    assert!(!vault.unlock_note(&made.id, P1, true).unwrap().locked);
}

// ---- Third round ----

/// The `0` of the only item in the trash, and its folder.
fn trashed(vault: &WorkspaceVault) -> (std::path::PathBuf, String) {
    let item = vault.list_trash().remove(0);
    (vault.root().join(".rain/trash").join(&item.id), item.id)
}

fn with_deleted(vault: &WorkspaceVault) -> NoteItem {
    let made = note(vault, "Plan", "");
    let gone = attach(vault, &made.id, "a.txt", "rope");
    vault.delete_attachment(&made.id, &gone).unwrap();
    made
}

#[test]
fn a_title_that_starts_with_locked_gets_a_neutral_name_too() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Locked out of the bank, PIN reset", "");
    let locked = vault.lock_note(&made.id, P1).unwrap();
    assert!(!locked.path.contains("bank"), "{}", locked.path);
}

#[test]
fn a_half_opened_file_never_takes_the_place_of_the_sealed_one() {
    let (_dir, vault) = vault();
    let made = with_deleted(&vault);
    vault.lock_note(&made.id, P1).unwrap();
    let (folder, item) = trashed(&vault);
    fs::write(folder.join("0.open"), "junk").unwrap();
    vault.restore(&item).unwrap();
    assert!(!folder.join("0.open").exists());
    vault.unlock_note(&made.id, P1, true).unwrap();
    assert_eq!(content(&vault, &made.id), [("a.txt".to_string(), "rope".to_string())]);
}

#[test]
fn a_damaged_record_in_the_trash_stops_locking_and_unlocking() {
    let (_dir, vault) = vault();
    let made = with_deleted(&vault);
    attach(&vault, &made.id, "b.txt", "sail");
    let (folder, _) = trashed(&vault);
    let record = fs::read(folder.join("item.json")).unwrap();
    fs::write(folder.join("item.json"), "{").unwrap();
    assert!(vault.lock_note(&made.id, P1).is_err());
    assert!(!vault.note(&made.id).unwrap().locked);
    assert_eq!(fs::read_dir(vault.root().join("Attachments").join(&made.id)).unwrap().count(), 1);
    fs::write(folder.join("item.json"), &record).unwrap();
    vault.lock_note(&made.id, P1).unwrap();
    let sealed = fs::read(folder.join("item.json")).unwrap();
    fs::write(folder.join("item.json"), "{").unwrap();
    assert!(vault.unlock_note(&made.id, P1, true).is_err());
    assert!(vault.note(&made.id).unwrap().locked);
    fs::write(folder.join("item.json"), &sealed).unwrap();
    vault.unlock_note(&made.id, P1, true).unwrap();
}

#[test]
fn an_older_note_with_the_same_id_does_not_leave_the_deleted_files_sealed() {
    let (_dir, vault) = vault();
    let made = with_deleted(&vault);
    vault.lock_note(&made.id, P1).unwrap();
    fs::write(vault.root().join("Notes/Aaa.md"), format!("---\nid: {}\n---\nOld\n", made.id)).unwrap();
    let locked = vault.load_notes().into_iter().find(|n| n.locked).unwrap();
    let open = vault.unlock_note(&locked.id, P1, true).unwrap();
    let (_, item) = trashed(&vault);
    vault.restore(&item).unwrap();
    assert_eq!(content(&vault, &open.id), [("a.txt".to_string(), "rope".to_string())]);
}

#[test]
fn an_attachment_in_the_cloud_is_not_taken_off_its_note() {
    let (_dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    let file = attach(&vault, &made.id, "a.txt", "rope");
    let path = vault.root().join(&vault.note(&made.id).unwrap().attachments[0].path);
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    fs::rename(&path, path.with_file_name(format!(".{name}.icloud"))).unwrap();
    assert!(vault.delete_attachment(&made.id, &file).is_err());
    assert_eq!(vault.note(&made.id).unwrap().attachments.len(), 1);
}

#[test]
fn a_restore_of_a_file_that_is_not_there_keeps_the_item() {
    let (_dir, vault) = vault();
    let made = with_deleted(&vault);
    let (folder, item) = trashed(&vault);
    fs::rename(folder.join("0"), folder.join("aside")).unwrap();
    assert!(vault.restore(&item).is_err());
    assert!(folder.join("item.json").exists() && vault.note(&made.id).unwrap().attachments.is_empty());
    fs::rename(folder.join("aside"), folder.join("0")).unwrap();
    vault.restore(&item).unwrap();
    assert_eq!(content(&vault, &made.id), [("a.txt".to_string(), "rope".to_string())]);
}

#[cfg(target_os = "macos")]
#[test]
fn a_lock_that_cannot_finish_says_so_and_keeps_saying_so() {
    let (dir, vault) = vault();
    let made = note(&vault, "Plan", "");
    attach(&vault, &made.id, "a.txt", "rope");
    let file = vault.root().join(&vault.note(&made.id).unwrap().attachments[0].path);
    let flag = |flag: &str| assert!(std::process::Command::new("chflags").arg(flag).arg(&file).status().unwrap().success());
    flag("uchg");
    let said = vault.lock_note(&made.id, P1).unwrap_err().to_string();
    assert!(said.contains("is locked") && said.contains("a.txt"), "{said}");
    let vault = restart(&dir, vault);
    assert!(vault.unfinished_locks().iter().any(|p| p.reason.contains("a.txt")));
    // Changed meanwhile: it is never removed, and it is still reported.
    flag("nouchg");
    fs::write(&file, "rope and more").unwrap();
    let vault = restart(&dir, vault);
    assert!(file.exists());
    assert!(vault.unfinished_locks().iter().any(|p| p.reason.contains("a.txt")));
    fs::remove_file(&file).unwrap();
    let vault = restart(&dir, vault);
    assert!(vault.unfinished_locks().is_empty());
}
