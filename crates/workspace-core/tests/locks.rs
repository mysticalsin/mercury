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

#[test]
fn locking_two_copies_of_a_note_keeps_the_attachment_of_each() {
    let (_dir, vault) = vault();
    let id = note(&vault, "Plan");
    attach(&vault, &id, "a.txt", "rope");
    let original = path_of(&vault, &id);
    fs::copy(&original, original.with_file_name("Plan copied by hand.md")).unwrap();
    vault.sync_index().unwrap();
    let both = |vault: &WorkspaceVault| vault.load_notes().into_iter().filter(|n| !n.attachments.is_empty()).map(|n| n.id).collect::<Vec<_>>();
    for (passphrase, locked) in [(P1, 0), (P2, 1)] {
        let next = vault.load_notes().into_iter().find(|n| !n.locked && !n.attachments.is_empty()).unwrap();
        // The attachment is also the other note's until that one is locked too.
        let done = vault.lock_note(&next.id, passphrase);
        assert!(done.is_ok() || locked == 0, "{done:?}");
    }
    assert_eq!(both(&vault).len(), 2);
    for id in both(&vault) {
        let note = vault.note(&id).unwrap();
        let read = [P1, P2].iter().find_map(|p| vault.read_attachment(&id, &note.attachments[0].id, Some(p)).ok());
        assert_eq!(read.map(|r| r.1), Some(b"rope".to_vec()), "{}", note.path);
    }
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
