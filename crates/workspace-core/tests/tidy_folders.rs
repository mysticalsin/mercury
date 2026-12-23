//! End-to-end integration tests for Step 3 Tidy Folders (`docs/rebuild/FOLDERS.md`).

use std::fs;
use std::io::{Cursor, Write};

use workspace_core::{FormatError, NoteEdit, SourceText, WorkspaceVault, places, save_account_items};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn open_clean_vault() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path(), "TidyTest").unwrap();
    let _ = vault.delete_note("note_welcome");
    let _ = vault.empty_trash();
    (dir, vault)
}

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut out);
    for (name, content) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(content).unwrap();
    }
    zip.finish().unwrap();
    out.into_inner()
}

#[test]
fn write_sync_and_zip_land_in_their_folders_and_reimport_makes_no_duplicate() {
    let (dir, vault) = open_clean_vault();

    // 1. Direct write into nested folder and root folder.
    let nested = vault
        .save_note(NoteEdit {
            title: Some("Roadmap".into()),
            body: Some("Q4 milestones".into()),
            folder: Some("Work/Plans".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(nested.path, "Notes/Work/Plans/Roadmap.md");
    assert_eq!(nested.folder, "Work/Plans");
    assert!(dir.path().join("Notes/Work/Plans/Roadmap.md").exists());

    let root_note = vault
        .save_note(NoteEdit {
            title: Some("Inbox Note".into()),
            body: Some("General note".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(root_note.path, "Notes/Inbox Note.md");

    // 2. Connector / account sync lands in Notes/<App>/<folder>/<Title>.md and re-syncing makes no duplicate.
    let synced_item = || {
        vec![(
            "an_1".to_string(),
            "synced body".to_string(),
            SourceText {
                title: "Field Spec".into(),
                folder: "Apple Notes/Work/Specs".into(),
                body: "synced body".into(),
                category: "note",
                tags: vec!["apple-notes".into()],
                created: None,
                updated: None,
            },
        )]
    };
    let first_sync = save_account_items(&vault, "apple_notes", "Apple Notes", synced_item(), &[]).unwrap();
    assert_eq!(first_sync.added, 1);
    assert!(dir.path().join("Notes/Apple Notes/Work/Specs/Field Spec.md").exists());

    let second_sync = save_account_items(&vault, "apple_notes", "Apple Notes", synced_item(), &[]).unwrap();
    assert_eq!((second_sync.added, second_sync.updated), (0, 0));
    let matching: Vec<_> = vault
        .load_notes()
        .into_iter()
        .filter(|n| n.source_ref.as_deref() == Some("an_1"))
        .collect();
    assert_eq!(matching.len(), 1, "re-syncing must not duplicate notes");
    assert_eq!(matching[0].path, "Notes/Apple Notes/Work/Specs/Field Spec.md");

    // 3. Zip import places legacy flat notes with `folder:` into their subfolder AND subfolder notes directly,
    // and importing the same zip a second time makes zero duplicates.
    let zip = zip_of(&[
        (
            "Notes/LegacySpec.md",
            b"---\nid: note_zip_legacy\ntitle: LegacySpec\nfolder: Product/Specs\n---\n\nZip legacy text\n",
        ),
        (
            "Notes/Design/Mock.md",
            b"---\nid: note_zip_sub\ntitle: Mock\nfolder: Design\n---\n\nZip design text\n",
        ),
    ]);
    let first_zip = vault.import_zip(&zip).unwrap();
    assert_eq!(first_zip.imported_files, 2);
    assert!(dir.path().join("Notes/Product/Specs/LegacySpec.md").exists());
    assert!(dir.path().join("Notes/Design/Mock.md").exists());

    let second_zip = vault.import_zip(&zip).unwrap();
    assert_eq!((second_zip.imported_files, second_zip.unchanged_files), (0, 2));
}

#[test]
fn crash_between_rename_and_frontmatter_write_loses_nothing_and_disk_wins() {
    let (dir, vault) = open_clean_vault();
    let note = vault
        .save_note(NoteEdit {
            title: Some("Launch".into()),
            body: Some("Critical launch notes".into()),
            folder: Some("Inbox".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(note.path, "Notes/Inbox/Launch.md");

    // Simulate a crash right after moving the file on disk, BEFORE frontmatter `folder: "Inbox"` is rewritten.
    places::move_note_file(dir.path(), "Notes/Inbox/Launch.md", "Notes/Work/Plans/Launch.md").unwrap();
    let raw_after_crash = fs::read_to_string(dir.path().join("Notes/Work/Plans/Launch.md")).unwrap();
    assert!(
        raw_after_crash.contains("folder: \"Inbox\"") || raw_after_crash.contains("folder: Inbox"),
        "frontmatter intentionally still says Inbox: {raw_after_crash}"
    );

    // Reopen a fresh WorkspaceVault (fresh process after crash): disk wins and nothing is lost.
    let reopened = WorkspaceVault::open_or_init(dir.path(), "TidyTest").unwrap();
    let loaded = reopened.note(&note.id).unwrap();
    assert_eq!(loaded.path, "Notes/Work/Plans/Launch.md");
    assert_eq!(loaded.folder, "Work/Plans", "Rule 4: disk wins for notes in subfolders");
    assert_eq!(loaded.body.trim(), "Critical launch notes");
}

#[test]
fn links_search_versions_attachments_and_trash_survive_moves_and_folder_ops() {
    let (dir, vault) = open_clean_vault();
    let target = vault
        .save_note(NoteEdit {
            title: Some("Harbour".into()),
            body: Some("Unique anchor keyword: kelpbridge".into()),
            folder: Some("Work/Plans".into()),
            ..Default::default()
        })
        .unwrap();
    let (target, att) = vault
        .add_note_attachment(&target.id, "chart.txt", "text/plain", b"nautical chart bytes")
        .unwrap();
    let linker = vault
        .save_note(NoteEdit {
            title: Some("Captain Log".into()),
            body: Some("Check [[Harbour]] before departure.".into()),
            folder: Some("Logs".into()),
            ..Default::default()
        })
        .unwrap();
    vault.sync_index().unwrap();
    assert_eq!(vault.search("kelpbridge", 5)[0].path, "Notes/Work/Plans/Harbour.md");

    // Drop Finder's .DS_Store inside the old directory to verify Rule 3 pruning.
    fs::write(dir.path().join("Notes/Work/Plans/.DS_Store"), b"finder").unwrap();
    fs::write(dir.path().join("Notes/Work/.DS_Store"), b"finder").unwrap();

    // Move note to another folder.
    let old_version = target.version.clone();
    let moved = vault.move_note_folder(&target.id, "Operations/Active").unwrap();
    assert_eq!(moved.path, "Notes/Operations/Active/Harbour.md");
    assert_eq!(moved.folder, "Operations/Active");
    assert!(!dir.path().join("Notes/Work").exists(), "emptied folders with only .DS_Store must be pruned");

    // Version check survives move: stale version rejected, current version accepted.
    assert!(matches!(
        vault.save_note(NoteEdit {
            id: Some(moved.id.clone()),
            body: Some("stale edit".into()),
            version: Some(old_version),
            ..Default::default()
        }),
        Err(FormatError::Conflict(_))
    ));

    // Search, backlinks, and attachments all survive move.
    let hits = vault.search("kelpbridge", 5);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, "Notes/Operations/Active/Harbour.md");
    let mentions = vault.note_mentions(&moved.id).unwrap();
    assert_eq!(mentions.backlinks.len(), 1);
    assert_eq!(mentions.backlinks[0].note_id, linker.id);
    assert_eq!(vault.read_attachment(&moved.id, &att.id, None).unwrap().1, b"nautical chart bytes");

    // Rename folder moves the file on disk and prunes the old tree.
    vault.rename_folder("Operations", "Field").unwrap();
    let renamed = vault.note(&moved.id).unwrap();
    assert_eq!(renamed.path, "Notes/Field/Active/Harbour.md");
    assert_eq!(renamed.folder, "Field/Active");
    assert!(!dir.path().join("Notes/Operations").exists());
    assert_eq!(vault.search("kelpbridge", 5)[0].path, "Notes/Field/Active/Harbour.md");

    // Trash & restore survive the moved path and prune/recreate cleanly.
    fs::write(dir.path().join("Notes/Field/Active/.DS_Store"), b"finder").unwrap();
    assert!(vault.delete_note(&renamed.id).unwrap());
    assert!(!dir.path().join("Notes/Field").exists(), "deleting last note prunes empty dirs");
    assert!(vault.search("kelpbridge", 5).is_empty());

    let trashed = vault.list_trash().remove(0);
    let restored = vault.restore(&trashed.id).unwrap();
    assert_eq!(restored.path, "Notes/Field/Active/Harbour.md");
    assert_eq!(vault.read_attachment(&renamed.id, &att.id, None).unwrap().1, b"nautical chart bytes");
    assert_eq!(vault.search("kelpbridge", 5)[0].path, "Notes/Field/Active/Harbour.md");
}

#[cfg(unix)]
#[test]
fn symlinks_and_parent_traversal_cannot_leave_the_vault() {
    use std::os::unix::fs::symlink;
    let (dir, vault) = open_clean_vault();
    let outside = tempfile::tempdir().unwrap();
    symlink(outside.path(), dir.path().join("Notes/Escape")).unwrap();

    // Parent traversal and hidden folders are refused.
    assert!(vault.create_folder("../outside").is_err());
    assert!(vault.create_folder("Work/../outside").is_err());
    assert!(vault.create_folder("Work/.hidden").is_err());
    assert!(
        vault
            .save_note(NoteEdit {
                title: Some("Bad".into()),
                body: Some("x".into()),
                folder: Some("../outside".into()),
                ..Default::default()
            })
            .is_err()
    );

    // Writing or moving into a symlinked folder under Notes/ is refused.
    assert!(
        vault
            .save_note(NoteEdit {
                title: Some("Leaked".into()),
                body: Some("secret".into()),
                folder: Some("Escape".into()),
                ..Default::default()
            })
            .is_err()
    );
    let safe = vault
        .save_note(NoteEdit { title: Some("Safe".into()), body: Some("ok".into()), ..Default::default() })
        .unwrap();
    assert!(vault.move_note_folder(&safe.id, "Escape").is_err());

    // Zip import into a symlinked folder under Notes/ is refused too.
    let evil_zip = zip_of(&[("Notes/Escape/pwn.md", b"---\ntitle: Pwn\n---\n\nno")]);
    let zip_report = vault.import_zip(&evil_zip).unwrap();
    assert_eq!(zip_report.imported_files, 0);
    assert!(fs::read_dir(outside.path()).unwrap().next().is_none(), "nothing may be written outside the vault");
}

#[test]
fn existing_untidied_notes_stay_put_until_tidy_and_undo_restores_them() {
    let (dir, vault) = open_clean_vault();
    // Simulate two untidied legacy notes sitting directly in Notes/ with `folder:` in frontmatter,
    // plus one cloud-evicted .icloud placeholder.
    fs::write(
        dir.path().join("Notes/Alpha.md"),
        "---\nid: note_alpha\ntitle: Alpha\nfolder: Work/Specs\n---\n\nUnique tidywordalpha\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("Notes/Beta.md"),
        "---\nid: note_beta\ntitle: Beta\nfolder: Work/Specs\n---\n\nUnique tidywordbeta\n",
    )
    .unwrap();
    fs::write(dir.path().join("Notes/.CloudAway.md.icloud"), "placeholder").unwrap();

    // Rule 7: editing an untidied note's body without changing folder leaves it in Notes/Alpha.md.
    let edited = vault
        .save_note(NoteEdit {
            id: Some("note_alpha".into()),
            body: Some("Unique tidywordalpha updated".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(edited.path, "Notes/Alpha.md");
    assert_eq!(edited.folder, "Work/Specs");

    // Preview does not move anything.
    let plan = vault.preview_tidy_folders();
    assert_eq!(plan.moves.len(), 2);
    assert!(dir.path().join("Notes/Alpha.md").exists());
    assert!(dir.path().join("Notes/Beta.md").exists());

    // Apply moves both into Notes/Work/Specs/ and updates search.
    let report = vault.apply_tidy_folders().unwrap();
    assert_eq!(report.moved.len(), 2);
    assert!(dir.path().join("Notes/Work/Specs/Alpha.md").exists());
    assert!(dir.path().join("Notes/Work/Specs/Beta.md").exists());
    assert!(!dir.path().join("Notes/Alpha.md").exists());
    assert_eq!(vault.search("tidywordalpha", 5)[0].path, "Notes/Work/Specs/Alpha.md");
    assert!(vault.preview_tidy_folders().moves.is_empty(), "tidy is idempotent");

    // User moves Beta externally before clicking Undo: Alpha restores cleanly, Beta is skipped safely.
    fs::rename(
        dir.path().join("Notes/Work/Specs/Beta.md"),
        dir.path().join("Notes/BetaManual.md"),
    )
    .unwrap();
    let undone = vault.undo_tidy_folders(&report.moved).unwrap();
    assert_eq!(undone.moved.len(), 1);
    assert_eq!(undone.moved[0].to, "Notes/Alpha.md");
    assert_eq!(undone.skipped.len(), 1);
    assert!(dir.path().join("Notes/Alpha.md").exists());
    assert!(!dir.path().join("Notes/Work").exists(), "emptied tidy folders pruned on undo");
    assert_eq!(vault.search("tidywordalpha", 5)[0].path, "Notes/Alpha.md");
}
