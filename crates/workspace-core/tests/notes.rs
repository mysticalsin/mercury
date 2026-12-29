//! Trash, smart folders, templates, older versions and editing a locked note.

use std::fs;
use std::path::Path;

use workspace_core::{
    FormatError, LockedEdit, NoteEdit, SmartFolder, TaskEdit, WorkspaceVault, load_smart_folders, save_smart_folder,
};

const PASS: &str = "a long passphrase";

fn vault() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
    (dir, vault)
}

fn write(vault: &WorkspaceVault, title: &str, body: &str) -> String {
    vault.upsert_note(None, title, body, None, None, vec![]).unwrap().id
}

fn edit(vault: &WorkspaceVault, id: &str, body: &str) {
    vault.save_note(NoteEdit { id: Some(id.into()), body: Some(body.into()), ..Default::default() }).unwrap();
}

/// Every file of the vault and of this computer's state that holds `word`.
fn holding(vault: &WorkspaceVault, word: &str) -> Vec<String> {
    fn walk(dir: &Path, word: &str, found: &mut Vec<String>) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, word, found);
            } else if fs::read(&path).is_ok_and(|c| c.windows(word.len()).any(|w| w == word.as_bytes())) {
                found.push(path.display().to_string());
            }
        }
    }
    let mut found = Vec::new();
    walk(vault.root(), word, &mut found);
    walk(vault.state_dir(), word, &mut found);
    found
}

// ---- A person's own words ----

#[test]
fn a_password_in_a_persons_own_note_stays_through_every_save_and_an_alert_names_the_note() {
    let (dir, vault) = vault();
    // As another editor left it.
    let place = dir.path().join("Notes/Home");
    fs::create_dir_all(&place).unwrap();
    let file = place.join("Router.md");
    fs::write(&file, "---\nid: router01\n---\nWifi password: Quince2024\nGate: 4\n").unwrap();
    let words = || fs::read_to_string(&file).unwrap();

    edit(&vault, "router01", "Wifi password: Quince2024\nGate: 5\n");
    assert!(words().contains("Wifi password: Quince2024\nGate: 5"), "{}", words());
    // An agent reads the password blanked, and writes the whole note back.
    edit(&vault, "router01", "Wifi password: [REDACTED:PASSWORD]\nGate: 6\n");
    assert!(words().contains("Wifi password: Quince2024\nGate: 6"), "{}", words());
    // Somebody who takes the line out still finds it among the earlier forms.
    edit(&vault, "router01", "Gate: 6\n");
    assert!(!words().contains("Quince2024") && !holding(&vault, "Quince2024").is_empty());

    edit(&vault, "router01", "Wifi password: Quince2024\n");
    // What the page Alerts goes by.
    let found = vault.note("router01").unwrap().findings;
    assert_eq!((found.secrets, found.classes), (1, vec!["password".to_string()]));
    let task = vault.save_task(TaskEdit { title: Some("Call".into()), body: Some("The PIN page password: Damson2024".into()), ..Default::default() }).unwrap();
    assert!(task.body.contains("Damson2024"), "{}", task.body);
}

// ---- Trash ----

#[test]
fn a_damaged_trash_record_is_listed_and_can_be_removed_so_notes_lock_again() {
    let (dir, vault) = vault();
    let id = write(&vault, "Plan", "x");
    let broken = dir.path().join(".rain/trash/trash_broken");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("item.json"), "{ not json").unwrap();
    assert!(vault.lock_note(&id, PASS).is_err());

    let listed = vault.list_trash();
    assert_eq!((listed.len(), listed[0].id.as_str(), listed[0].kind.as_str()), (1, "trash_broken", "damaged"));
    assert!(listed[0].problem.as_deref().is_some_and(|why| why.contains("damaged")));
    assert!(vault.restore("trash_broken").is_err());
    vault.purge("trash_broken").unwrap();
    assert!(!broken.exists());
    vault.lock_note(&id, PASS).unwrap();
}

#[test]
fn a_trash_record_that_is_in_the_cloud_is_listed_and_not_removed() {
    let (dir, vault) = vault();
    let away = dir.path().join(".rain/trash/trash_away");
    fs::create_dir_all(&away).unwrap();
    fs::write(away.join(".item.json.icloud"), "stub").unwrap();
    assert_eq!(vault.list_trash()[0].kind, "away");
    assert!(matches!(vault.purge("trash_away"), Err(FormatError::Unavailable(_))));
    assert_eq!(vault.empty_trash().unwrap(), 0);
    assert!(away.join(".item.json.icloud").exists());
}

#[test]
fn emptying_the_trash_removes_damaged_records_too() {
    let (dir, vault) = vault();
    let id = write(&vault, "Plan", "x");
    vault.delete_note(&id).unwrap();
    let broken = dir.path().join(".rain/trash/trash_broken");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("item.json"), "").unwrap();
    assert_eq!(vault.empty_trash().unwrap(), 2);
    assert!(vault.list_trash().is_empty());
}

// ---- Older versions ----

#[test]
fn saving_keeps_the_form_the_note_had_and_restoring_keeps_the_present_one() {
    let (_dir, vault) = vault();
    let id = write(&vault, "Plan", "first");
    assert!(vault.versions(&id).unwrap().is_empty());
    vault.save_note(NoteEdit { id: Some(id.clone()), title: Some("Plan B".into()), body: Some("second".into()), ..Default::default() }).unwrap();
    // Nothing of the text changes, so nothing is kept.
    vault.pin_note(&id, true).unwrap();
    edit(&vault, &id, "second");

    let kept = vault.versions(&id).unwrap();
    assert_eq!((kept.len(), kept[0].title.as_str()), (1, "Plan"));
    assert_eq!(vault.version(&id, &kept[0].id).unwrap().body, "first");

    let back = vault.restore_version(&id, &kept[0].id, None).unwrap();
    assert_eq!((back.title.as_str(), back.body.trim(), back.pinned), ("Plan", "first", true));
    let kept = vault.versions(&id).unwrap();
    assert_eq!((kept.len(), kept[0].title.as_str()), (2, "Plan B"));
    assert_eq!(vault.version(&id, &kept[0].id).unwrap().body, "second");
}

#[test]
fn a_text_written_elsewhere_and_a_ticked_box_are_kept_as_versions() {
    let (dir, vault) = vault();
    let note = vault.upsert_note(None, "Plan", "- [ ] one", None, None, vec![]).unwrap();
    let file = dir.path().join(&note.path);
    fs::write(&file, fs::read_to_string(&file).unwrap().replace("one", "one, from another editor")).unwrap();
    assert_eq!(vault.load_notes().iter().filter(|n| n.id == note.id).count(), 1);
    vault.toggle_note_checkbox(&note.id, 0).unwrap();
    let kept = vault.versions(&note.id).unwrap();
    assert_eq!(vault.version(&note.id, &kept[0].id).unwrap().body, "- [ ] one, from another editor");
}

#[test]
fn versions_are_bounded_in_number_and_size() {
    let (dir, vault) = vault();
    let id = write(&vault, "Plan", "0");
    for n in 1..=35 {
        edit(&vault, &id, &n.to_string());
    }
    let kept = vault.versions(&id).unwrap();
    assert_eq!(kept.len(), 30);
    assert_eq!(vault.version(&id, &kept[0].id).unwrap().body, "34");
    assert_eq!(vault.version(&id, &kept[29].id).unwrap().body, "5");

    let large = |mark: &str| mark.repeat(900 * 1024);
    for mark in ["a", "b", "c", "d"] {
        edit(&vault, &id, &large(mark));
    }
    let kept = vault.versions(&id).unwrap();
    let on_disk: u64 = fs::read_dir(dir.path().join(".rain/versions").join(&id)).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).sum();
    assert!(on_disk <= 2 * 1024 * 1024 && kept.len() >= 2, "{on_disk} {}", kept.len());
    assert_eq!(vault.version(&id, &kept[0].id).unwrap().body, large("c"));
}

#[test]
fn a_version_that_is_in_the_cloud_is_an_error_and_not_an_empty_text() {
    let (dir, vault) = vault();
    let id = write(&vault, "Plan", "first");
    edit(&vault, &id, "second");
    let kept = vault.versions(&id).unwrap();
    let folder = dir.path().join(".rain/versions").join(&id);
    let file = folder.join(format!("{}.md", kept[0].id));
    fs::remove_file(&file).unwrap();
    fs::write(folder.join(format!(".{}.md.icloud", kept[0].id)), "stub").unwrap();
    assert!(matches!(vault.version(&id, &kept[0].id), Err(FormatError::Unavailable(_))));
    assert!(vault.restore_version(&id, &kept[0].id, None).is_err());
    assert_eq!(vault.note(&id).unwrap().body.trim(), "second");
    assert!(vault.version(&id, "../../../x").is_err());
}

#[test]
fn a_locked_note_keeps_no_readable_version_anywhere() {
    let (_dir, vault) = vault();
    let id = write(&vault, "Plan", "quinceplum one");
    edit(&vault, &id, "quinceplum two");
    edit(&vault, &id, "quinceplum three");
    assert!(!holding(&vault, "quinceplum").is_empty());
    vault.lock_note(&id, PASS).unwrap();
    assert_eq!(holding(&vault, "quinceplum"), Vec::<String>::new());
    assert!(vault.versions(&id).unwrap().is_empty());
    assert!(vault.search("quinceplum", 5).is_empty() && vault.for_assistants().search("quinceplum", 5).is_empty());
    let export = vault.export_zip().unwrap();
    assert!(!export.content.windows(10).any(|w| w == b"quinceplum"));
    // Taking the lock off brings the present text back and nothing older.
    vault.unlock_note(&id, PASS, true).unwrap();
    assert!(vault.versions(&id).unwrap().is_empty());
}

#[test]
fn a_version_that_arrives_for_a_locked_note_is_removed_at_the_next_start() {
    let (dir, vault) = vault();
    let id = write(&vault, "Plan", "text");
    vault.lock_note(&id, PASS).unwrap();
    let late = dir.path().join(".rain/versions").join(&id);
    fs::create_dir_all(&late).unwrap();
    fs::write(late.join("1.md"), "quinceplum from another computer").unwrap();
    assert!(vault.versions(&id).unwrap().is_empty() && vault.version(&id, "1").is_err());
    WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
    assert!(!late.exists());
}

#[test]
fn assistants_and_exports_never_get_versions() {
    let (_dir, vault) = vault();
    let id = write(&vault, "Plan", "medlarword");
    edit(&vault, &id, "new text");
    let kept = vault.versions(&id).unwrap();
    assert!(vault.search("medlarword", 5).is_empty());
    let outside = vault.for_assistants();
    assert!(outside.versions(&id).is_err() && outside.version(&id, &kept[0].id).is_err());
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(vault.export_zip().unwrap().content)).unwrap();
    assert!((0..zip.len()).all(|i| !zip.by_index(i).unwrap().name().starts_with(".rain")));
}

#[test]
fn versions_stay_with_a_note_in_the_trash_and_go_when_it_is_deleted_for_good() {
    let (dir, vault) = vault();
    let id = write(&vault, "Plan", "first");
    edit(&vault, &id, "second");
    vault.delete_note(&id).unwrap();
    let item = vault.list_trash().remove(0);
    vault.restore(&item.id).unwrap();
    assert_eq!(vault.versions(&id).unwrap().len(), 1);
    vault.delete_note(&id).unwrap();
    vault.empty_trash().unwrap();
    assert!(!dir.path().join(".rain/versions").join(&id).exists());
}

// ---- Templates ----

#[test]
fn a_note_is_saved_as_a_plain_markdown_template_and_read_back() {
    let (dir, vault) = vault();
    let id = write(&vault, "Monday", "## Agenda\n\n- [ ] Numbers");
    assert_eq!(vault.save_as_template(&id, "Weekly: meeting").unwrap(), "Weekly meeting");
    assert_eq!(fs::read_to_string(dir.path().join("Templates/Weekly meeting.md")).unwrap(), "## Agenda\n\n- [ ] Numbers\n");
    assert_eq!(vault.templates().unwrap(), ["Weekly meeting"]);
    assert_eq!(vault.template("Weekly meeting").unwrap(), "## Agenda\n\n- [ ] Numbers\n");
    assert!(matches!(vault.save_as_template(&id, "weekly meeting"), Err(FormatError::Conflict(_))));
    assert!(vault.save_as_template(&id, "  ").is_err());
    assert!(vault.search("Agenda", 5).iter().all(|hit| hit.id == id), "a template is not a note");

    assert!(vault.delete_template("Weekly meeting").unwrap());
    assert!(vault.templates().unwrap().is_empty());
    let item = vault.list_trash().remove(0);
    assert_eq!(item.kind, "template");
    vault.restore(&item.id).unwrap();
    assert_eq!(vault.templates().unwrap(), ["Weekly meeting"]);
    assert!(vault.template("../Notes/Monday").is_err());
}

#[test]
fn a_template_made_in_another_editor_loses_only_its_front_matter_and_one_in_the_cloud_is_an_error() {
    let (dir, vault) = vault();
    fs::create_dir_all(dir.path().join("Templates")).unwrap();
    fs::write(dir.path().join("Templates/Call.md"), "---\ntags: [x]\n---\n\nWho called\n").unwrap();
    fs::write(dir.path().join("Templates/.Away.md.icloud"), "stub").unwrap();
    assert_eq!(vault.templates().unwrap(), ["Away", "Call"]);
    assert_eq!(vault.template("Call").unwrap(), "Who called\n");
    assert!(matches!(vault.template("Away"), Err(FormatError::Unavailable(_))));
}

#[test]
fn a_locked_note_is_not_made_a_template_and_an_export_holds_templates() {
    let (_dir, vault) = vault();
    let id = write(&vault, "Plan", "text");
    vault.save_as_template(&id, "Plain").unwrap();
    vault.lock_note(&id, PASS).unwrap();
    assert!(vault.save_as_template(&id, "Secret").is_err());
    let (_other, to) = self::vault();
    to.import_zip(&vault.export_zip().unwrap().content).unwrap();
    assert_eq!(to.templates().unwrap(), ["Plain"]);
}

// ---- Smart folders ----

#[test]
fn a_smart_folder_remembers_its_folder_words_and_age() {
    let (dir, _vault) = vault();
    let made = SmartFolder {
        id: "sf_1".into(),
        name: "Old bids".into(),
        icon: "search".into(),
        tags: vec!["bid".into()],
        source_app: None,
        department: None,
        pinned_only: true,
        has_checklist: false,
        folder: Some("Work".into()),
        text: Some("harbour".into()),
        within_days: Some(7),
        older_days: Some(2),
    };
    save_smart_folder(dir.path(), made).unwrap();
    let kept = load_smart_folders(dir.path()).into_iter().find(|f| f.id == "sf_1").unwrap();
    assert_eq!((kept.folder.as_deref(), kept.text.as_deref(), kept.within_days, kept.older_days), (Some("Work"), Some("harbour"), Some(7), Some(2)));
}

// ---- Editing a locked note ----

fn locked_edit(version: &str, title: &str, body: &str) -> LockedEdit {
    LockedEdit { title: title.into(), body: body.into(), tags: vec!["sealedtag".into()], version: Some(version.into()) }
}

#[test]
fn a_locked_note_is_edited_and_stays_locked_with_nothing_readable_on_disk() {
    let (_dir, vault) = vault();
    let id = write(&vault, "Plan", "before");
    vault.add_note_attachment(&id, "a.txt", "text/plain", b"rope").unwrap();
    vault.lock_note(&id, PASS).unwrap();
    let open = vault.unlock_note(&id, PASS, false).unwrap();

    let saved = vault.save_locked(&open.id, PASS, locked_edit(&open.version, "Medlar title", "quinceplum words #inlinetag")).unwrap();
    assert!(saved.locked);
    assert_eq!((saved.title.as_str(), saved.body.as_str()), ("Medlar title", "quinceplum words #inlinetag"));
    for word in ["quinceplum", "Medlar", "sealedtag", "inlinetag", "rope"] {
        assert_eq!(holding(&vault, word), Vec::<String>::new(), "{word}");
    }
    assert!(vault.note(&id).unwrap().locked && vault.versions(&id).unwrap().is_empty());
    assert!(vault.search("quinceplum", 5).is_empty() && vault.for_assistants().note(&id).is_err());

    // A second save from the same window, then the lock is taken off for good.
    vault.save_locked(&id, PASS, locked_edit(&saved.version, "Medlar title", "quinceplum again")).unwrap();
    let plain = vault.unlock_note(&id, PASS, true).unwrap();
    assert_eq!((plain.title.as_str(), plain.body.trim()), ("Medlar title", "quinceplum again"));
    assert!(plain.tags.contains(&"sealedtag".to_string()) && plain.path.ends_with("Medlar title.md"), "{}", plain.path);
    assert_eq!(vault.read_attachment(&id, &plain.attachments[0].id, None).unwrap().1, b"rope");
}

#[test]
fn a_locked_edit_needs_the_passphrase_the_newest_version_and_a_title() {
    let (dir, vault) = vault();
    let id = write(&vault, "Plan", "before");
    vault.lock_note(&id, PASS).unwrap();
    let open = vault.unlock_note(&id, PASS, false).unwrap();
    let file = dir.path().join(&open.path);
    let before = fs::read(&file).unwrap();
    assert!(vault.save_locked(&id, "another passphrase", locked_edit(&open.version, "Plan", "x")).is_err());
    assert!(matches!(vault.save_locked(&id, PASS, locked_edit("0", "Plan", "x")), Err(FormatError::Conflict(_))));
    assert!(vault.save_locked(&id, PASS, locked_edit(&open.version, " ", "x")).is_err());
    assert!(vault.save_locked(&write(&vault, "Open", "y"), PASS, locked_edit("", "Open", "x")).is_err());
    assert_eq!(fs::read(&file).unwrap(), before);
}
