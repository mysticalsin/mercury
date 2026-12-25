//! What a review found could go wrong with a locked note, and the records that the installed
//! earlier version leaves behind when it is stopped.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use workspace_core::alerts::{AlertEvalContext, dismiss_alert, evaluate_proactive_alerts};
use workspace_core::{NoteEdit, Problem, WorkspaceVault, encrypt_note_body};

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

fn note(vault: &WorkspaceVault, title: &str) -> String {
    vault.save_note(NoteEdit { title: Some(title.into()), body: Some("The text.".into()), ..Default::default() }).unwrap().id
}

fn attach(vault: &WorkspaceVault, id: &str, name: &str, content: &str) -> String {
    vault.add_note_attachment(id, name, "text/plain", content.as_bytes()).unwrap().1.id
}

fn said(vault: &WorkspaceVault) -> String {
    vault.unfinished_locks().into_iter().map(|p| format!("{} ", p.reason)).collect()
}

fn path_of(vault: &WorkspaceVault, id: &str) -> PathBuf {
    vault.root().join(vault.note(id).unwrap().path)
}

/// The only item of the trash that is a deleted attachment: its folder and id.
fn deleted(vault: &WorkspaceVault) -> (PathBuf, String) {
    let item = vault.list_trash().remove(0);
    (vault.root().join(".rain/trash").join(&item.id), item.id)
}

#[test]
fn a_locked_note_whose_file_shows_its_title_is_reported_after_a_restart() {
    let (dir, vault) = vault();
    let id = note(&vault, "Quinceplum");
    let locked = vault.lock_note(&id, P1).unwrap();
    assert_eq!(said(&vault), "");
    fs::rename(vault.root().join(&locked.path), vault.root().join("Notes/Quinceplum.md")).unwrap();
    drop(vault);
    let said = said(&open(&dir));
    assert!(said.contains("the name of its file, Notes/Quinceplum.md"), "{said}");
}

#[test]
fn dismissing_one_lock_alert_does_not_hide_a_later_one() {
    let dir = tempfile::tempdir().unwrap();
    let alerts = |reason: &str| {
        let unfinished = [Problem { path: "Notes/Locked a.md".into(), reason: reason.into() }];
        let context = AlertEvalContext { notes: &[], tasks: &[], meetings: &[], unlinked_mentions: &[], mental_models: &[], connected_oauth_count: 1, connected_mac_count: 1, oauth_errors: &[], old_key_file: false, unfinished: &unfinished };
        evaluate_proactive_alerts(dir.path(), &context).alerts
    };
    let first = alerts("one file is readable").remove(0);
    dismiss_alert(dir.path(), &first.id).unwrap();
    assert!(alerts("one file is readable").is_empty());
    assert_eq!(alerts("another file is readable").len(), 1);
}

#[test]
fn an_original_put_back_from_a_backup_stays_when_the_sealed_file_is_damaged() {
    let (dir, vault) = vault();
    let id = note(&vault, "Plan");
    attach(&vault, &id, "a.txt", "rope");
    let plain = vault.root().join(&vault.note(&id).unwrap().attachments[0].path);
    let locked = vault.lock_note(&id, P1).unwrap();
    let sealed = vault.root().join(&locked.attachments[0].path);
    fs::write(&sealed, "damaged, but still long enough to look like it holds four letters").unwrap();
    fs::create_dir_all(plain.parent().unwrap()).unwrap();
    fs::write(&plain, "rope").unwrap();
    fs::File::options().write(true).open(&plain).unwrap().set_modified(SystemTime::now() - Duration::from_secs(3600)).unwrap();
    drop(vault);
    let vault = open(&dir);
    assert_eq!(fs::read_to_string(&plain).unwrap(), "rope");
    assert!(said(&vault).contains("a.txt"), "{}", said(&vault));
}

#[test]
fn a_note_of_an_earlier_version_that_cannot_be_sealed_says_why() {
    let (_dir, vault) = vault();
    let blob = encrypt_note_body("The text.", P1).unwrap();
    let list = serde_json::json!([{ "id": "att_a", "name": "map.txt", "path": "Attachments/old/map.txt", "mime": "", "size_bytes": 4 }]).to_string();
    let old = format!("---\nid: \"note_old\"\ntitle: \"Quinceplum\"\nlocked: true\nencrypted_blob: \"{blob}\"\nattachments_json: {}\n---\n\n[Locked Note]\n", serde_json::Value::from(list));
    fs::write(vault.root().join("Notes/Quinceplum.md"), old).unwrap();
    let (shown, warning) = vault.unlock_saying("note_old", P1, false).unwrap();
    assert_eq!(shown.body.trim(), "The text.");
    let warning = warning.unwrap();
    assert!(warning.contains("its title") && warning.contains("could not be sealed") && warning.contains("is missing"), "{warning}");
}

/// A note "Plan" with an attachment, and a copy of its file made by hand, under the same id. Once
/// the original is locked its file has the longer name, so the copy then holds the id.
fn twins(vault: &WorkspaceVault) -> String {
    let id = note(vault, "Plan");
    attach(vault, &id, "a.txt", "rope");
    let original = path_of(vault, &id);
    fs::copy(&original, original.with_file_name("Plan 2.md")).unwrap();
    vault.sync_index().unwrap();
    id
}

/// As at a new start, where the file with the shorter name holds the id: a file is read again
/// only when it changed.
fn read_copy_again(vault: &WorkspaceVault) {
    let copy = vault.root().join("Notes/Plan 2.md");
    let text = fs::read_to_string(&copy).unwrap();
    fs::write(&copy, text + "\n").unwrap();
    vault.sync_index().unwrap();
}

fn reads(vault: &WorkspaceVault, locked: &workspace_core::NoteItem, passphrase: &str) -> Option<Vec<u8>> {
    vault.read_attachment(&locked.id, &locked.attachments[0].id, Some(passphrase)).ok().map(|read| read.1)
}

#[test]
fn the_second_copy_of_a_locked_note_is_locked_under_an_id_of_its_own() {
    let (_dir, vault) = vault();
    let id = twins(&vault);
    // The attachment is also the copy's until that one is locked too.
    let _ = vault.lock_note(&id, P1);
    read_copy_again(&vault);
    let _ = vault.lock_note(&id, P2);
    let locked: Vec<_> = vault.load_notes().into_iter().filter(|n| n.locked).collect();
    assert_eq!(locked.len(), 2);
    let bound = |n: &workspace_core::NoteItem| n.extra["lock_id"].as_str().unwrap().to_string();
    assert_ne!(bound(&locked[0]), bound(&locked[1]));
    for note in &locked {
        assert_eq!([P1, P2].iter().find_map(|p| reads(&vault, note, p)), Some(b"rope".to_vec()), "{}", note.path);
    }
}

#[test]
fn a_sealed_file_that_is_already_there_is_never_written_over() {
    let (dir, vault) = vault();
    let id = twins(&vault);
    let _ = vault.lock_note(&id, P1);
    // The note that was locked has not arrived on this computer: only its attachment has.
    let first = vault.load_notes().into_iter().find(|n| n.locked).unwrap();
    fs::rename(vault.root().join(&first.path), dir.path().join("away.md")).unwrap();
    let kept = fs::read(vault.root().join(&first.attachments[0].path)).unwrap();
    read_copy_again(&vault);
    vault.lock_note(&id, P2).unwrap();
    assert_eq!(fs::read(vault.root().join(&first.attachments[0].path)).unwrap(), kept);
}

#[test]
fn a_deleted_file_that_stays_sealed_is_reported_and_keeps_its_name() {
    let (_dir, vault) = vault();
    let id = note(&vault, "Plan");
    let file = attach(&vault, &id, "a.txt", "rope");
    vault.delete_attachment(&id, &file).unwrap();
    vault.lock_note(&id, P1).unwrap();
    let (folder, item) = deleted(&vault);
    let good = fs::read(folder.join("0")).unwrap();
    fs::write(folder.join("0"), "not whole yet").unwrap();
    vault.unlock_note(&id, P1, true).unwrap();
    assert!(said(&vault).contains("still sealed") && said(&vault).contains(&item), "{}", said(&vault));
    vault.lock_note(&id, P1).unwrap();
    fs::write(folder.join("0"), good).unwrap();
    vault.unlock_note(&id, P1, true).unwrap();
    assert_eq!(said(&vault), "");
    assert_eq!(vault.list_trash()[0].title, "a.txt");
    vault.restore(&item).unwrap();
    let restored = vault.note(&id).unwrap().attachments.remove(0);
    assert_eq!(vault.read_attachment(&id, &restored.id, None).unwrap().1, b"rope");
}

#[test]
fn an_older_version_that_arrives_late_under_another_id_is_reported() {
    let (dir, vault) = vault();
    let id = note(&vault, "Quinceplum salary");
    vault.lock_note(&id, P1).unwrap();
    let late = vault.root().join(".rain/versions/note_from_elsewhere");
    fs::create_dir_all(&late).unwrap();
    fs::write(late.join("1.md"), "---\ntitle: \"Quinceplum salary\"\nsaved: \"2026-01-01T00:00:00Z\"\n---\n\nThe old text.\n").unwrap();
    drop(vault);
    let vault = open(&dir);
    assert!(said(&vault).contains(".rain/versions/note_from_elsewhere"), "{}", said(&vault));
}

// ---- What a second review found ----

#[test]
fn an_attachment_named_like_a_sealed_file_is_sealed_all_the_same() {
    let (_dir, vault) = vault();
    let id = note(&vault, "Plan");
    attach(&vault, &id, "x.locked", "rope");
    let gone = attach(&vault, &id, "y.locked", "sail");
    vault.delete_attachment(&id, &gone).unwrap();
    let locked = vault.lock_note(&id, P1).unwrap();
    assert!(!holds(vault.root(), b"rope") && !holds(vault.root(), b"sail"));
    assert_eq!(said(&vault), "");
    assert_eq!(reads(&vault, &locked, P1), Some(b"rope".to_vec()));
    // One that is readable beside a locked note is named, whatever it is called.
    fs::write(vault.root().join(&locked.attachments[0].path), "rope").unwrap();
    assert!(said(&vault).contains(&locked.attachments[0].path), "{}", said(&vault));
    fs::remove_file(vault.root().join(&locked.attachments[0].path)).unwrap();
    vault.delete_attachment(&id, &locked.attachments[0].id).unwrap();
    let open = vault.unlock_note(&id, P1, true).unwrap();
    assert!(open.attachments.is_empty());
    let item = vault.list_trash().into_iter().find(|item| item.title == "y.locked").unwrap();
    vault.restore(&item.id).unwrap();
    assert_eq!(content(&vault, &id), [("y.locked".to_string(), b"sail".to_vec())]);
}

fn content(vault: &WorkspaceVault, id: &str) -> Vec<(String, Vec<u8>)> {
    let note = vault.note(id).unwrap();
    note.attachments.iter().map(|f| (f.name.clone(), vault.read_attachment(id, &f.id, None).unwrap().1)).collect()
}

#[test]
fn a_locked_note_keeps_a_key_exactly_as_it_was_typed() {
    let (_dir, vault) = vault();
    let id = note(&vault, "Keys");
    vault.lock_note(&id, P1).unwrap();
    let body = format!("The key is sk-ant-api03-{}", "A".repeat(40));
    let edit = workspace_core::LockedEdit { title: "Keys".into(), body: body.clone(), tags: vec![], version: Some(vault.note(&id).unwrap().version) };
    assert_eq!(vault.save_locked(&id, P1, edit).unwrap().body, body);
    assert_eq!(vault.unlock_note(&id, P1, false).unwrap().body, body);
}

#[test]
fn a_new_lock_is_of_the_second_form_and_asks_for_a_long_passphrase() {
    let (_dir, vault) = vault();
    let id = note(&vault, "Quinceplum salary");
    assert!(vault.lock_note(&id, "eleven char").is_err());
    let locked = vault.lock_note(&id, "twelve chars").unwrap();
    let file = vault.root().join(&locked.path);
    let written = fs::read_to_string(&file).unwrap();
    assert!(written.contains("rain-lock-v2:600000:") && written.contains("lock_id:"), "{written}");
    assert!(!written.contains("title_marks") && !written.to_lowercase().contains("quinceplum"), "{written}");

    // Removing the encrypted record is noticed. The text is still shown and nothing changes.
    let without: String = written.lines().filter(|l| !l.starts_with("sealed_meta:")).map(|l| format!("{l}\n")).collect();
    fs::write(&file, &without).unwrap();
    assert!(vault.unlock_note(&id, "twelve chars", true).is_err());
    let (shown, warning) = vault.unlock_saying(&id, "twelve chars", false).unwrap();
    assert_eq!(shown.body.trim(), "The text.");
    assert!(warning.unwrap().contains("removed"));
    assert!(said(&vault).contains("removed"), "{}", said(&vault));
    assert_eq!(fs::read_to_string(&file).unwrap(), without);
}

#[test]
fn the_encrypted_text_of_one_note_does_not_open_in_another() {
    let (_dir, vault) = vault();
    let (one, two) = (note(&vault, "One"), note(&vault, "Two"));
    let (one, two) = (vault.lock_note(&one, P1).unwrap(), vault.lock_note(&two, P1).unwrap());
    let line = |text: &str, key: &str| text.lines().find(|l| l.starts_with(key)).unwrap().to_string();
    let other = fs::read_to_string(vault.root().join(&two.path)).unwrap();
    let file = vault.root().join(&one.path);
    let mut mine = fs::read_to_string(&file).unwrap();
    for key in ["encrypted_blob:", "sealed_meta:"] {
        mine = mine.replace(&line(&mine.clone(), key), &line(&other, key));
    }
    fs::write(&file, mine).unwrap();
    assert!(vault.unlock_note(&one.id, P1, false).is_err());
}

#[test]
fn locking_names_the_copies_that_stay_readable() {
    let (_dir, vault) = vault();
    let passage = "The sum that was agreed for the quarry is kept between us two.";
    let id = vault.save_note(NoteEdit { title: Some("Quinceplum".into()), body: Some(passage.into()), ..Default::default() }).unwrap().id;
    fs::create_dir_all(vault.root().join("Templates")).unwrap();
    fs::write(vault.root().join("Templates/Old.md"), format!("{passage}\n")).unwrap();
    fs::write(vault.root().join("Notes/Other.md"), "Ask about Quinceplum on Monday.\n").unwrap();
    fs::write(vault.root().join("Notes/Unrelated.md"), "Quinceplums are fruit.\n").unwrap();
    fs::write(vault.root().join("Notes/.Other.md.123.tmp"), passage).unwrap();
    vault.sync_index().unwrap();
    let before = vault.note(&id).unwrap();
    vault.lock_note(&id, P1).unwrap();
    let named = vault.copies_left(&before).unwrap();
    for path in ["Templates/Old.md", "Notes/Other.md", "Notes/.Other.md.123.tmp"] {
        assert!(named.contains(path), "{path}: {named}");
    }
    assert!(!named.contains("Unrelated"), "{named}");
    // A temporary file that Mercury did not name is named, and left where it is.
    assert!(vault.root().join("Notes/.Other.md.123.tmp").exists());
}

#[cfg(unix)]
#[test]
fn a_link_in_the_attachments_never_leads_outside_the_vault() {
    let (dir, vault) = vault();
    let id = note(&vault, "Plan");
    let file = attach(&vault, &id, "a.txt", "rope");
    let folder = vault.root().join(&vault.note(&id).unwrap().attachments[0].path).parent().unwrap().to_path_buf();
    let outside = dir.path().join("outside");
    fs::rename(&folder, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &folder).unwrap();
    assert!(vault.delete_attachment(&id, &file).is_err());
    assert!(vault.lock_note(&id, P1).is_err());
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
}

#[test]
fn what_an_encrypted_record_names_stays_among_the_files_of_its_note() {
    let (_dir, vault) = vault();
    let seal = |text: &str| encrypt_note_body(text, P1).unwrap();
    fs::create_dir_all(vault.root().join("Attachments/note_old")).unwrap();
    fs::write(vault.root().join("Attachments/note_old/att_a.locked"), seal("rope")).unwrap();
    let was = |path: &str| serde_json::json!({ "id": "att_a", "name": "a.txt", "path": path, "mime": "", "size_bytes": 4 });
    let hidden = serde_json::json!({ "id": "note_old", "stem": "Plan", "title": "Plan", "aliases": [], "tags": [], "extra": {}, "source_ref": null, "files": [["att_a", was(".noura/planted.yaml")]] });
    let list = serde_json::json!([{ "id": "att_a", "name": "Locked file", "path": "Attachments/note_old/att_a.locked", "mime": "", "size_bytes": 4 }]).to_string();
    let text = format!("---\nid: \"note_old\"\ntitle: \"Locked note\"\nlocked: true\nencrypted_blob: \"{}\"\nsealed_meta: \"{}\"\nattachments_json: {}\n---\n\n[Locked Note]\n", seal("The text."), seal(&hidden.to_string()), serde_json::Value::from(list));
    fs::write(vault.root().join("Notes/Locked t_old.md"), text).unwrap();
    let open = vault.unlock_note("note_old", P1, true).unwrap();
    assert!(!vault.root().join(".noura/planted.yaml").exists());
    assert!(open.attachments[0].path.starts_with("Attachments/note_old/"), "{}", open.attachments[0].path);
}

// ---- Records of the installed earlier version ----

/// What that version had written when it was stopped just after the note was written locked:
/// the originals are still there, the deleted file has its encrypted form beside it, the file of
/// the note has its old name, and its record says what was left to do.
fn stopped_by_the_earlier_version(dir: &tempfile::TempDir) -> (WorkspaceVault, String, PathBuf, PathBuf) {
    let vault = open(dir);
    let id = note(&vault, "Quinceplum plan");
    attach(&vault, &id, "a.txt", "rope");
    let gone = attach(&vault, &id, "b.txt", "sail");
    vault.delete_attachment(&id, &gone).unwrap();
    let plain = vault.note(&id).unwrap().attachments[0].path.clone();
    let (folder, _) = deleted(&vault);
    let (item_before, deleted_before) = (fs::read(folder.join("item.json")).unwrap(), fs::read(folder.join("0")).unwrap());

    let locked = vault.lock_note(&id, P1).unwrap();
    // Back to the state of the earlier version: its files under the names of then.
    fs::create_dir_all(vault.root().join(&plain).parent().unwrap()).unwrap();
    fs::write(vault.root().join(&plain), "rope").unwrap();
    fs::rename(folder.join("0"), folder.join("0.sealed")).unwrap();
    fs::write(folder.join("0"), &deleted_before).unwrap();
    let item: serde_json::Value = serde_json::from_slice(&fs::read(folder.join("item.json")).unwrap()).unwrap();
    fs::write(folder.join("item.json"), &item_before).unwrap();
    fs::rename(vault.root().join(&locked.path), vault.root().join("Notes/Quinceplum plan.md")).unwrap();
    let _ = fs::remove_file(vault.state_dir().join("sealed.json"));
    let sealed = &locked.attachments[0].path;
    let digest = ring::digest::digest(&ring::digest::SHA256, b"rope").as_ref().iter().map(|b| format!("{b:02x}")).collect::<String>();
    let record = serde_json::json!({
        "id": locked.id, "was": id, "stem": "Quinceplum plan", "folder": "Notes", "reference": null,
        "remove": [{ "path": plain, "at": "", "sealed": sealed, "size": 4, "sha": digest, "modified": u64::MAX / 2 }],
        "trash": [item],
    });
    fs::write(vault.state_dir().join(format!("locking-{}.json", locked.id)), record.to_string()).unwrap();
    let plain = vault.root().join(plain);
    drop(vault);
    let vault = open(dir);
    (vault, locked.id, plain, folder)
}

#[test]
fn a_lock_the_earlier_version_did_not_finish_loses_nothing_and_says_what_is_readable() {
    let dir = tempfile::tempdir().unwrap();
    let (vault, id, plain, folder) = stopped_by_the_earlier_version(&dir);
    assert!(vault.note(&id).unwrap().path.starts_with("Notes/Locked "), "{}", vault.note(&id).unwrap().path);
    // Without a hash of the sealed file nothing is removed, so both are named.
    assert_eq!((fs::read_to_string(&plain).unwrap().as_str(), fs::read_to_string(folder.join("0")).unwrap().as_str()), ("rope", "sail"));
    let item = folder.file_name().unwrap().to_string_lossy().into_owned();
    let both = |said: &str| said.contains(plain.file_name().unwrap().to_str().unwrap()) && said.contains(&item);
    assert!(both(&said(&vault)), "{}", said(&vault));
    drop(vault);
    let vault = open(&dir);
    assert!(both(&said(&vault)), "after a second start: {}", said(&vault));

    // Unlocking keeps both, and locking again seals them.
    vault.unlock_note(&id, P1, true).unwrap();
    assert_eq!(said(&vault), "");
    vault.restore(&item).unwrap();
    let note = vault.note(&id).unwrap();
    let all: Vec<Vec<u8>> = note.attachments.iter().map(|f| vault.read_attachment(&id, &f.id, None).unwrap().1).collect();
    assert_eq!(all, [b"rope".to_vec(), b"sail".to_vec()]);
    vault.lock_note(&id, P1).unwrap();
    assert_eq!(said(&vault), "");
    assert!(!holds(vault.root(), b"rope") && !holds(vault.root(), b"sail"));
}

fn holds(folder: &Path, word: &[u8]) -> bool {
    fs::read_dir(folder).into_iter().flatten().flatten().any(|e| match e.path() {
        path if path.is_dir() => holds(&path, word),
        path => fs::read(path).is_ok_and(|c| c == word),
    })
}

// ---- What a third review found, mostly in notes of the installed version ----

/// A locked note as the installed version (78bb7f3) wrote one that had an attachment `x.locked`,
/// and a deleted one `y.locked`: their names made it take them for sealed, so it moved them in
/// clear. `meta` is false for a note of a version older still, which kept no record.
fn installed(vault: &WorkspaceVault, meta: bool) {
    let seal = |text: &str| encrypt_note_body(text, P1).unwrap();
    let was = |id: &str, name: &str| serde_json::json!({ "id": id, "name": name, "path": format!("Attachments/note_old/{id}-{name}"), "mime": "", "size_bytes": 4 });
    let held = |id: &str| serde_json::json!({ "id": id, "name": "Locked file", "path": format!("Attachments/note_old/{id}.locked"), "mime": "", "size_bytes": 4 });
    let hidden = serde_json::json!({ "id": "note_old", "stem": "Plan", "title": "Plan", "aliases": [], "tags": [], "extra": {}, "source_ref": null,
        "files": [["att_a", was("att_a", "x.locked")], ["att_b", was("att_b", "y.locked")]] });
    fs::create_dir_all(vault.root().join("Attachments/note_old")).unwrap();
    fs::write(vault.root().join("Attachments/note_old/att_a.locked"), "rope").unwrap();
    let record = if meta { format!("sealed_meta: \"{}\"\n", seal(&hidden.to_string())) } else { String::new() };
    let list = serde_json::Value::from(serde_json::json!([held("att_a")]).to_string());
    let text = format!("---\nid: \"note_old\"\ntitle: \"Locked note\"\nlocked: true\nencrypted_blob: \"{}\"\n{record}attachments_json: {list}\n---\n\n[Locked Note]\n", seal("The text."));
    fs::write(vault.root().join("Notes/Locked te_old.md"), text).unwrap();
    if meta {
        trash(vault, "trash_b", "Locked file", "att_b", "Attachments/note_old/att_b.locked", b"sail");
    }
}

fn trash(vault: &WorkspaceVault, item: &str, title: &str, file: &str, path: &str, content: &[u8]) {
    let folder = vault.root().join(".rain/trash").join(item);
    fs::create_dir_all(&folder).unwrap();
    let attachment = serde_json::json!({ "id": file, "name": title, "path": path, "mime": "", "size_bytes": 4 });
    let record = serde_json::json!({ "id": item, "kind": "attachment", "title": title, "path": path, "deletedAt": "2026-01-01T00:00:00Z", "deletedBy": "you", "files": [path], "attachment": ["note_old", attachment] });
    fs::write(folder.join("item.json"), record.to_string()).unwrap();
    fs::write(folder.join("0"), content).unwrap();
}

#[test]
fn a_file_the_installed_version_moved_in_clear_is_still_its_own_file() {
    for edited in [false, true] {
        let (_dir, vault) = vault();
        installed(&vault, true);
        if edited {
            let edit = workspace_core::LockedEdit { title: "Plan".into(), body: "The text.".into(), tags: vec![], version: Some(vault.note("note_old").unwrap().version) };
            vault.save_locked("note_old", P1, edit).unwrap();
        }
        vault.unlock_note("note_old", P1, true).unwrap_or_else(|e| panic!("edited {edited}: {e}"));
        assert_eq!(content(&vault, "note_old"), [("x.locked".to_string(), b"rope".to_vec())], "edited {edited}");
        vault.restore("trash_b").unwrap();
        assert_eq!(content(&vault, "note_old")[1], ("y.locked".to_string(), b"sail".to_vec()), "edited {edited}");
        assert_eq!(said(&vault), "", "edited {edited}");
    }
}

#[test]
fn what_is_not_the_length_of_the_file_is_not_taken_for_it() {
    for content in ["", "ro", "something else"] {
        let (_dir, vault) = vault();
        installed(&vault, true);
        let held = vault.root().join("Attachments/note_old/att_a.locked");
        fs::write(&held, content).unwrap();
        // Saving the note does not seal it as that file either.
        let edit = workspace_core::LockedEdit { title: "Plan".into(), body: "The text.".into(), tags: vec![], version: Some(vault.note("note_old").unwrap().version) };
        vault.save_locked("note_old", P1, edit).unwrap();
        assert_eq!(fs::read_to_string(&held).unwrap(), content);
        let refused = vault.unlock_note("note_old", P1, true).unwrap_err().to_string();
        assert!(refused.contains("could not be opened") && refused.contains("x.locked"), "{content:?}: {refused}");
        assert!(vault.note("note_old").unwrap().locked);
        // The one that belongs there may still arrive.
        fs::write(&held, encrypt_note_body("rope", P1).unwrap()).unwrap();
        vault.unlock_note("note_old", P1, true).unwrap();
        assert_eq!(content_of(&vault), b"rope");
    }
}

fn content_of(vault: &WorkspaceVault) -> Vec<u8> {
    content(vault, "note_old").remove(0).1
}

#[test]
fn a_deleted_file_of_another_length_is_not_opened_as_the_file() {
    let (_dir, vault) = vault();
    installed(&vault, true);
    let held = vault.root().join(".rain/trash/trash_b/0");
    fs::write(&held, "no").unwrap();
    vault.unlock_note("note_old", P1, true).unwrap();
    assert!(vault.restore("trash_b").is_err());
    assert_eq!(fs::read_to_string(&held).unwrap(), "no");
}

#[test]
fn a_file_that_could_not_be_read_at_one_save_is_sealed_at_the_next() {
    let (_dir, vault) = vault();
    installed(&vault, true);
    let held = vault.root().join("Attachments/note_old/att_a.locked");
    let save = || {
        let edit = workspace_core::LockedEdit { title: "Plan".into(), body: "The text.".into(), tags: vec![], version: Some(vault.note("note_old").unwrap().version) };
        vault.save_locked("note_old", P1, edit).unwrap();
    };
    fs::remove_file(&held).unwrap();
    save();
    fs::write(&held, "rope").unwrap();
    save();
    assert!(fs::read_to_string(&held).unwrap().starts_with("rain-lock-v"));
    vault.unlock_note("note_old", P1, true).unwrap();
    assert_eq!(content(&vault, "note_old"), [("x.locked".to_string(), b"rope".to_vec())]);
}

#[test]
fn a_deleted_file_an_earlier_version_left_sealed_comes_back_after_the_next_lock() {
    let (_dir, vault) = vault();
    installed(&vault, false);
    fs::write(vault.root().join("Attachments/note_old/att_a.locked"), encrypt_note_body("rope", P1).unwrap()).unwrap();
    vault.unlock_note("note_old", P1, true).unwrap();
    // As that version left it: sealed under its own name, beside a note that is not locked.
    trash(&vault, "trash_e", "e.txt", "att_e", "Attachments/note_old/e.txt.locked", encrypt_note_body("keel", P1).unwrap().as_bytes());
    assert!(vault.restore("trash_e").is_err());
    vault.lock_note("note_old", P1).unwrap();
    vault.unlock_note("note_old", P1, true).unwrap();
    vault.restore("trash_e").unwrap();
    assert!(content(&vault, "note_old").contains(&("e.txt".to_string(), b"keel".to_vec())), "{:?}", content(&vault, "note_old"));
}

#[test]
fn deleted_files_of_a_note_without_a_record_are_opened_or_named() {
    let (_dir, vault) = vault();
    installed(&vault, false);
    fs::write(vault.root().join("Attachments/note_old/att_a.locked"), encrypt_note_body("rope", P1).unwrap()).unwrap();
    trash(&vault, "trash_c", "c.txt", "att_c", "Attachments/note_old/c.txt.locked", encrypt_note_body("keel", P1).unwrap().as_bytes());
    trash(&vault, "trash_d", "d.txt", "att_d", "Attachments/note_old/d.txt.locked", encrypt_note_body("mast", P2).unwrap().as_bytes());
    vault.unlock_note("note_old", P1, true).unwrap();
    // The one of another passphrase stays, is named, and is never handed out as it is.
    assert!(said(&vault).contains("trash_d"), "{}", said(&vault));
    assert!(vault.restore("trash_d").is_err());
    vault.restore("trash_c").unwrap();
    assert!(content(&vault, "note_old").contains(&("c.txt".to_string(), b"keel".to_vec())), "{:?}", content(&vault, "note_old"));
}

#[test]
fn a_lock_is_not_removed_while_one_of_its_files_cannot_be_opened() {
    let (_dir, vault) = vault();
    let id = note(&vault, "Plan");
    attach(&vault, &id, "a.txt", "rope");
    let locked = vault.lock_note(&id, P1).unwrap();
    let sealed = vault.root().join(&locked.attachments[0].path);
    let good = fs::read(&sealed).unwrap();
    // As while a sync service has only brought half of it.
    fs::write(&sealed, &good[..good.len() / 2]).unwrap();
    let refused = vault.unlock_note(&id, P1, true).unwrap_err().to_string();
    assert!(refused.contains("could not be opened") && refused.contains("a.txt"), "{refused}");
    assert!(vault.note(&id).unwrap().locked);
    fs::write(&sealed, good).unwrap();
    vault.unlock_note(&id, P1, true).unwrap();
    assert_eq!(content(&vault, &id), [("a.txt".to_string(), b"rope".to_vec())]);
}

#[test]
fn locking_a_note_with_a_hand_made_copy_locks_and_returns_that_note() {
    let (_dir, vault) = vault();
    let id = note(&vault, "A plan with a long name");
    let file = attach(&vault, &id, "a.txt", "rope");
    vault.delete_attachment(&id, &file).unwrap();
    let original = path_of(&vault, &id);
    let text: String = fs::read_to_string(&original).unwrap().lines().filter(|l| !l.starts_with("attachments_json")).map(|l| format!("{l}\n")).collect();
    // The copy's name is shorter, so it takes the id once the vault is read again.
    fs::write(original.with_file_name("P.md"), text).unwrap();
    let locked = vault.lock_note(&id, P1).unwrap();
    assert!(locked.locked, "{}", locked.path);
    assert!(!holds(vault.root(), b"rope"), "the deleted file is sealed too");
    assert_eq!(said(&vault), "");
}

#[cfg(unix)]
#[test]
fn an_attachment_that_is_a_link_is_not_read_or_exported() {
    let (dir, vault) = vault();
    let id = note(&vault, "Plan");
    attach(&vault, &id, "a.txt", "rope");
    let note = vault.note(&id).unwrap();
    let file = vault.root().join(&note.attachments[0].path);
    let outside = dir.path().join("private.txt");
    fs::write(&outside, "not of the vault").unwrap();
    fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(&outside, &file).unwrap();
    assert!(vault.read_attachment(&id, &note.attachments[0].id, None).is_err());
    assert!(vault.export_note(&id).is_err());
    fs::remove_file(&file).unwrap();
    let folder = file.parent().unwrap();
    fs::remove_dir(folder).unwrap();
    fs::write(dir.path().join(file.file_name().unwrap()), "not of the vault").unwrap();
    std::os::unix::fs::symlink(dir.path(), folder).unwrap();
    assert!(vault.read_attachment(&id, &note.attachments[0].id, None).is_err());
}

#[test]
fn a_locked_title_is_recognized_however_it_is_written() {
    let (_dir, vault) = vault();
    for title in ["Project Orion Buyout", "Éviction Müller"] {
        let id = note(&vault, title);
        vault.lock_note(&id, P1).unwrap();
    }
    for written in [
        "ÉVICTION MÜLLER",
        "éviction müller",
        "E\u{301}viction Mu\u{308}ller",
        "Éviction\u{a0}Müller",
        "Project  Orion Buyout",
        "**Project Orion** Buyout",
        "[deal](Project%20Orion%20Buyout.md)",
        "Project_Orion_Buyout_v2.pdf",
        "project-orion-buyout.md",
        "Project Orion\nBuyout",
        "Project Or\u{ad}ion Buyout",
    ] {
        let shown = vault.without_locked_titles(&format!("See {written} today"));
        assert!(shown.contains("a locked note") && shown.starts_with("See ") && shown.ends_with(" today"), "{written:?} became {shown:?}");
    }
    for words in ["The projector in Orion", "Projects Orion Buyouts", "Müller was not evicted"] {
        assert_eq!(vault.without_locked_titles(words), words);
    }
}

#[test]
fn a_mark_made_by_an_earlier_version_still_finds_the_exact_title() {
    let (_dir, vault) = vault();
    let id = note(&vault, "Éviction Müller");
    let locked = vault.lock_note(&id, P1).unwrap();
    // As the version before wrote it: ASCII small letters only, spacing as typed.
    let old = "Éviction Müller".to_ascii_lowercase();
    let digest = ring::digest::digest(&ring::digest::SHA256, format!("salt{old}").as_bytes());
    let digest: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let known = serde_json::json!({ locked.id.as_str(): { "titles": [format!("salt:{}:{digest}", old.chars().count())] } });
    fs::write(vault.state_dir().join("locked.json"), known.to_string()).unwrap();
    assert_eq!(vault.without_locked_titles("See Éviction Müller today"), "See a locked note today");
}
