use std::fs;
use std::sync::Arc;

use workspace_core::{NoteEdit, WorkspaceVault, load_smart_folders, save_smart_folder};

fn empty_vault() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    for note in vault.load_notes() {
        vault.delete_note(&note.id).unwrap();
    }
    vault.empty_trash().unwrap();
    (dir, vault)
}

#[test]
fn overview_and_hindsight_arc_caches_reuse_pointer_and_invalidate_on_mutations() {
    let (_dir, vault) = empty_vault();
    let initial = vault
        .save_note(NoteEdit {
            title: Some("Architecture Plan".into()),
            body: Some("Initial platform architecture notes.".into()),
            folder: Some("Notes".into()),
            ..Default::default()
        })
        .unwrap();

    // Warm overview_arc and hindsight_graph_arc for both human and assistant views.
    let ov1 = vault.overview_arc(false);
    let rev_after_warm = vault.revision();
    let ov2 = vault.overview_arc(false);
    assert!(Arc::ptr_eq(&ov1, &ov2), "warm overview_arc(false) must reuse Arc pointer");

    let hg1 = vault.hindsight_graph_arc();
    let hg2 = vault.hindsight_graph_arc();
    assert!(Arc::ptr_eq(&hg1, &hg2), "warm hindsight_graph_arc() must reuse Arc pointer");

    // Different view keys (connected=true, for_assistants) coexist without thrashing the primary cache.
    let ov_connected = vault.overview_arc(true);
    assert!(!Arc::ptr_eq(&ov1, &ov_connected));
    assert!(Arc::ptr_eq(&ov1, &vault.overview_arc(false)));

    let outside = vault.for_assistants();
    let asst_ov1 = outside.overview_arc(false);
    let asst_ov2 = outside.overview_arc(false);
    assert!(Arc::ptr_eq(&asst_ov1, &asst_ov2));
    assert!(!Arc::ptr_eq(&ov1, &asst_ov1));
    assert!(Arc::ptr_eq(&ov1, &vault.overview_arc(false)));

    // In-memory save_note must invalidate both caches immediately while leaving Files::revision untouched.
    let added = vault
        .save_note(NoteEdit {
            title: Some("Sensitive Roadmap".into()),
            body: Some("Links to [[Architecture Plan]] with cobaltdelta details.".into()),
            folder: Some("Notes".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(vault.revision(), rev_after_warm, "Files::revision must not bump on in-memory save_note");

    let ov3 = vault.overview_arc(false);
    assert!(!Arc::ptr_eq(&ov1, &ov3), "save_note must invalidate overview_arc cache");
    assert!(ov3.notes.iter().any(|n| n.id == added.id));

    let hg3 = vault.hindsight_graph_arc();
    assert!(!Arc::ptr_eq(&hg1, &hg3), "save_note must invalidate hindsight_graph_arc cache");

    // Warm assistant caches with the new note visible, then close the note.
    let asst_before = outside.overview_arc(false);
    let asst_hg_before = outside.hindsight_graph_arc();
    assert!(asst_before.notes.iter().any(|n| n.id == added.id));

    vault.set_note_closed(&added.id, true).unwrap();
    assert_eq!(vault.revision(), rev_after_warm, "Files::revision must not bump on set_note_closed");

    let asst_after = outside.overview_arc(false);
    assert!(!Arc::ptr_eq(&asst_before, &asst_after), "set_note_closed must invalidate assistant overview cache immediately");
    assert!(!asst_after.notes.iter().any(|n| n.id == added.id), "closed note must vanish from assistant overview");
    assert!(asst_after.notes.iter().any(|n| n.id == initial.id));

    let asst_hg_after = outside.hindsight_graph_arc();
    assert!(!Arc::ptr_eq(&asst_hg_before, &asst_hg_after), "set_note_closed must invalidate assistant hindsight cache immediately");
    assert!(!serde_json::to_string(&*asst_hg_after).unwrap().contains("Sensitive Roadmap"));

    // Human view still sees the closed note.
    assert!(vault.overview_arc(false).notes.iter().any(|n| n.id == added.id));

    // reflect_hindsight() invalidates hindsight_graph_arc cache.
    let hg_before_reflect = vault.hindsight_graph_arc();
    vault.reflect_hindsight().unwrap();
    let hg_after_reflect = vault.hindsight_graph_arc();
    assert!(!Arc::ptr_eq(&hg_before_reflect, &hg_after_reflect), "reflect_hindsight must invalidate hindsight cache");

    // External sidecar write (smart_folders.json) invalidates overview_arc via SidecarFingerprint.
    let ov_before_sidecar = vault.overview_arc(false);
    let mut sf = load_smart_folders(vault.root()).remove(0);
    sf.id = "sf_cache_probe".into();
    sf.name = "Cache Probe".into();
    save_smart_folder(vault.root(), sf).unwrap();
    let ov_after_sidecar = vault.overview_arc(false);
    assert!(!Arc::ptr_eq(&ov_before_sidecar, &ov_after_sidecar), "sidecar write must invalidate overview_arc via SidecarFingerprint");
    assert!(ov_after_sidecar.smart_folders.iter().any(|f| f.id == "sf_cache_probe"));

    // External disk diff picked up by look() bumps both Files::revision and cache_epoch.
    let ov_before_ext = vault.overview_arc(false);
    fs::write(vault.root().join("Notes/External.md"), "---\ntitle: \"External\"\n---\n\nArrived from disk.\n").unwrap();
    let new_rev = vault.look();
    assert_ne!(new_rev, rev_after_warm);
    let ov_after_ext = vault.overview_arc(false);
    assert!(!Arc::ptr_eq(&ov_before_ext, &ov_after_ext));
    assert!(ov_after_ext.notes.iter().any(|n| n.title == "External"));

    // Background pre-warm is non-blocking and safe to invoke repeatedly.
    vault.warm_background();
    vault.warm_background();
}

#[test]
fn batched_rename_folder_moves_fifty_notes_preserving_links_closed_and_locked_state() {
    let (_dir, vault) = empty_vault();
    let mut notes = Vec::with_capacity(50);
    for i in 0..50 {
        let body = if i == 0 {
            "Root engineering specification alpha0.".to_string()
        } else if i == 1 {
            "Top secret compensation plan quinceplum42.".to_string()
        } else {
            let prev = if i == 2 { 0 } else { i - 1 };
            format!("Engineering spec {i} builds on [[Spec {prev}]] and [[Eng/Spec {prev}]].")
        };
        let saved = vault
            .save_note(NoteEdit {
                title: Some(format!("Spec {i}")),
                body: Some(body),
                folder: Some("Eng".into()),
                ..Default::default()
            })
            .unwrap();
        notes.push(saved);
    }

    // Ensure the search index is live prior to the batched folder rename.
    vault.sync_index().unwrap();
    assert!(vault.search("Spec 49", 5).iter().any(|hit| hit.path == "Notes/Eng/Spec 49.md"));

    // Close note 0 to assistants and lock note 1 with a passphrase.
    let closed_id = notes[0].id.clone();
    vault.set_note_closed(&closed_id, true).unwrap();
    let locked = vault.lock_note(&notes[1].id, "strong-passphrase-2026").unwrap();
    let locked_id = locked.id.clone();

    let folders = vault.rename_folder("Eng", "Platform").unwrap();
    assert!(folders.iter().any(|f| f == "Platform"), "Platform must exist: {folders:?}");
    assert!(!folders.iter().any(|f| f == "Eng"), "Eng must be gone: {folders:?}");
    assert!(!vault.root().join("Notes/Eng").exists(), "old folder directory should be pruned");

    // Verify all 50 notes moved to Platform.
    let all = vault.load_notes();
    assert_eq!(all.len(), 50);
    assert!(all.iter().all(|n| n.folder == "Platform"), "every note must now be in Platform");
    assert!(all.iter().all(|n| n.path.starts_with("Notes/Platform/")), "every file must live under Notes/Platform/");

    // Closed note 0 stays hidden from assistants and readable by the human.
    let outside = vault.for_assistants();
    assert!(outside.note(&closed_id).is_err(), "closed note must stay hidden from for_assistants()");
    assert!(!outside.load_notes().iter().any(|n| n.id == closed_id));
    assert!(!outside.overview_arc(false).notes.iter().any(|n| n.id == closed_id));
    assert!(outside.search("alpha0", 5).is_empty(), "closed note must not appear in assistant search");
    assert_eq!(vault.note(&closed_id).unwrap().folder, "Platform");

    // Locked note 1 stays locked, unreadable to assistants, and decrypts with its passphrase.
    let moved_locked = vault.note(&locked_id).unwrap();
    assert!(moved_locked.locked);
    assert_eq!(moved_locked.folder, "Platform");
    assert!(outside.note(&locked_id).is_err());
    assert!(vault.search("quinceplum42", 5).is_empty());
    let decrypted = vault.unlock_note(&locked_id, "strong-passphrase-2026", false).unwrap();
    assert!(decrypted.body.contains("quinceplum42"));

    // Wikilinks (both title links and path-qualified links) survived the rename.
    let spec_49 = vault.note(&notes[49].id).unwrap();
    assert!(spec_49.body.contains("[[Spec 48]]"), "title wikilink must remain: {}", spec_49.body);
    assert!(spec_49.body.contains("[[Notes/Platform/Spec 48]]"), "path wikilink must rewrite to Platform: {}", spec_49.body);

    // Search index updated in a single sync and finds Spec 49 at its new path.
    let hits = vault.search("Spec 49", 5);
    assert!(hits.iter().any(|hit| hit.id == notes[49].id && hit.path == "Notes/Platform/Spec 49.md"), "expected Spec 49 in Platform: {hits:?}");
    assert!(hits.iter().all(|hit| !hit.path.starts_with("Notes/Eng/")), "no stale Eng paths in index: {hits:?}");
}
