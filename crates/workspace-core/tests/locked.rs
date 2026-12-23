//! A locked note says nothing about itself on disk (A06 in docs/rebuild/ACCEPTANCE.md).

use std::fs;
use std::path::{Path, PathBuf};

use workspace_core::{NoteEdit, SourceText, WorkspaceVault, save_account_items};

const PASSPHRASE: &str = "a long passphrase";
/// One word each for the title, the typed tag, the attachment names, the file content and the text.
const WORDS: [&str; 6] = ["quinceplum", "hushtag", "wombatfile", "platypusfile", "insidefile", "bodyword"];

fn files(folder: &Path) -> Vec<PathBuf> {
    let mut open = vec![folder.to_path_buf()];
    let mut found = Vec::new();
    while let Some(path) = open.pop() {
        if path.is_dir() {
            open.extend(fs::read_dir(path).unwrap().flatten().map(|e| e.path()));
        } else {
            found.push(path);
        }
    }
    found
}

/// Every name and content under the vault and under the state of this computer.
fn assert_unreadable(vault: &WorkspaceVault) {
    for path in [vault.root(), vault.state_dir()].into_iter().flat_map(files) {
        let name = path.to_string_lossy().to_lowercase();
        let content = String::from_utf8_lossy(&fs::read(&path).unwrap()).to_lowercase();
        for word in WORDS {
            assert!(!name.contains(word), "{word} in the name {}", path.display());
            assert!(!content.contains(word), "{word} inside {}", path.display());
        }
    }
}

#[test]
fn a_locked_note_hides_its_title_tags_and_file_names_and_gets_them_back() {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
    let text = SourceText {
        title: "Quinceplum salary".into(),
        folder: "Work".into(),
        body: "The bodyword.".into(),
        tags: vec!["hushtag".into()],
        category: "note",
        created: None,
        updated: None,
    };
    // A synced note: the app's own name for it holds the title too.
    save_account_items(&vault, "files", "Files", vec![("/x/Quinceplum salary.txt".into(), "1".into(), text)], &[]).unwrap();
    let note = vault.load_notes().into_iter().find(|n| n.title == "Quinceplum salary").unwrap();
    let (_, kept) = vault.add_note_attachment(&note.id, "wombatfile.txt", "text/plain", b"insidefile one").unwrap();
    let (_, gone) = vault.add_note_attachment(&note.id, "platypusfile.txt", "text/plain", b"insidefile two").unwrap();
    vault.delete_attachment(&note.id, &gone.id).unwrap();
    let before = vault.note(&note.id).unwrap();
    fs::write(vault.root().join("Notes/Work/.Quinceplum salary.md.0123456789abcdef0123456789abcdef.tmp"), "bodyword").unwrap();
    vault.sync_index().unwrap();

    let locked = vault.lock_note(&note.id, PASSPHRASE).unwrap();
    assert_unreadable(&vault);
    assert!(locked.locked && locked.title == "Locked note" && locked.tags.is_empty());
    assert!(locked.path.starts_with("Notes/Work/Locked "), "{}", locked.path);
    assert!(vault.load_notes().iter().any(|n| n.id == note.id && n.locked), "still there, as a locked note");
    let sent = serde_json::to_string(&vault.overview(true)).unwrap().to_lowercase();
    assert!(WORDS.iter().all(|word| !sent.contains(word)), "{sent}");

    // Syncing again neither shows the title again nor makes a second note.
    let again = SourceText { title: "Quinceplum salary".into(), folder: "Work".into(), body: "The bodyword.".into(), tags: vec![], category: "note", created: None, updated: None };
    save_account_items(&vault, "files", "Files", vec![("/x/Quinceplum salary.txt".into(), "2".into(), again)], &[]).unwrap();
    assert_unreadable(&vault);
    assert_eq!(vault.load_notes().len(), 2);

    // Another program renames the file, as a sync service or Obsidian may.
    let renamed = vault.root().join("Notes/Work/Kept elsewhere.md");
    fs::rename(vault.root().join(&locked.path), &renamed).unwrap();
    let read = vault.unlock_note(&note.id, PASSPHRASE, false).unwrap();
    assert_eq!((read.title.as_str(), read.body.trim()), ("Quinceplum salary", "The bodyword."));
    assert_eq!(read.attachments[0].name, "wombatfile.txt");
    assert_eq!(vault.read_attachment(&note.id, &kept.id, Some(PASSPHRASE)).unwrap().0.name, "wombatfile.txt");
    assert_unreadable(&vault);

    let open = vault.unlock_note(&note.id, PASSPHRASE, true).unwrap();
    assert_eq!((open.title.as_str(), &open.tags, &open.source_ref), ("Quinceplum salary", &before.tags, &before.source_ref));
    assert_eq!(open.path, "Notes/Work/Quinceplum salary.md");
    assert_eq!(serde_json::to_value(&open.attachments).unwrap(), serde_json::to_value(&before.attachments).unwrap());
    assert_eq!(vault.read_attachment(&note.id, &kept.id, None).unwrap().1, b"insidefile one");
}

#[test]
fn a_note_locked_before_is_sealed_the_next_time_its_passphrase_is_given() {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
    // As earlier versions wrote it: only the text is encrypted.
    let blob = workspace_core::encrypt_note_body("The bodyword.", PASSPHRASE).unwrap();
    let old = format!("---\nid: \"note_old\"\ntitle: \"Quinceplum\"\ntags:\n  - \"hushtag\"\nlocked: true\nencrypted_blob: \"{blob}\"\n---\n\n[Locked Note]\n");
    fs::write(vault.root().join("Notes/Quinceplum.md"), old).unwrap();
    assert!(vault.note("note_old").unwrap().locked);
    assert!(vault.unlock_note("note_old", "not the passphrase", false).is_err());
    assert_eq!(vault.note("note_old").unwrap().title, "Quinceplum");
    assert_eq!(vault.unlock_note("note_old", PASSPHRASE, false).unwrap().title, "Quinceplum");
    assert_unreadable(&vault);
    assert_eq!(vault.unlock_note("note_old", PASSPHRASE, true).unwrap().path, "Notes/Quinceplum.md");
}

#[test]
fn a_note_with_no_id_of_its_own_does_not_keep_its_title_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
    fs::write(vault.root().join("Notes/Quinceplum.md"), "The bodyword.\n").unwrap();
    vault.sync_index().unwrap();
    let locked = vault.lock_note("quinceplum", PASSPHRASE).unwrap();
    assert_unreadable(&vault);
    let open = vault.unlock_note(&locked.id, PASSPHRASE, true).unwrap();
    assert_eq!((open.id.as_str(), open.path.as_str()), ("quinceplum", "Notes/Quinceplum.md"));
}

#[test]
fn saving_after_a_lock_and_unlock_keeps_the_file_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
    let note = vault.save_note(NoteEdit { title: Some("Plan".into()), ..Default::default() }).unwrap();
    vault.lock_note(&note.id, PASSPHRASE).unwrap();
    vault.pin_note(&note.id, true).unwrap();
    assert!(vault.unlock_note(&note.id, PASSPHRASE, true).unwrap().pinned);
}
