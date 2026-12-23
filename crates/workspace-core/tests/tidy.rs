//! "Tidy folders": preview, move and undo.

use std::fs;

use workspace_core::WorkspaceVault;

fn older(vault: &WorkspaceVault, name: &str, id: &str) {
    let text = format!("---\nid: \"{id}\"\nfolder: \"Work\"\n---\n\nAbout {name}\n");
    fs::write(vault.root().join(format!("Notes/{name}.md")), text).unwrap();
}

fn read(vault: &WorkspaceVault, rel: &str) -> String {
    fs::read_to_string(vault.root().join(rel)).unwrap()
}

#[test]
fn a_preview_changes_nothing_and_a_move_can_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
    older(&vault, "Plan", "note_a");
    fs::create_dir(vault.root().join("Notes/Work")).unwrap();
    fs::write(vault.root().join("Notes/Work/plan.md"), "---\nid: \"note_b\"\n---\n\nThe other one\n").unwrap();
    let before = read(&vault, "Notes/Plan.md");

    let plan = vault.tidy_plan();
    assert_eq!(plan.moves.len(), 1, "{plan:?}");
    assert_eq!((plan.moves[0].from.as_str(), plan.moves[0].to.as_str()), ("Notes/Plan.md", "Notes/Work/Plan 2.md"));
    assert_eq!(read(&vault, "Notes/Plan.md"), before);
    assert!(!plan.can_undo);

    let done = vault.tidy_move(&plan.moves).unwrap();
    assert_eq!((done.moved, done.skipped.len()), (plan.moves, 0));
    assert_eq!(read(&vault, "Notes/Work/Plan 2.md"), before, "the file is moved, not rewritten");
    assert!(read(&vault, "Notes/Work/plan.md").contains("The other one"));
    assert!(vault.tidy_plan().moves.is_empty() && vault.tidy_plan().can_undo);
    assert_eq!(vault.note("note_a").unwrap().folder, "Work");

    assert_eq!(vault.tidy_undo().unwrap().moved.len(), 1);
    assert_eq!(read(&vault, "Notes/Plan.md"), before);
    assert!(!vault.tidy_plan().can_undo);
}

#[test]
fn what_changed_in_between_is_left_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
    for (name, id) in [("One", "note_1"), ("Two", "note_2"), ("Three", "note_3")] {
        older(&vault, name, id);
    }
    let plan = vault.tidy_plan();
    fs::rename(vault.root().join("Notes/One.md"), vault.root().join("Notes/Renamed.md")).unwrap();
    fs::create_dir_all(vault.root().join("Notes/Work")).unwrap();
    fs::write(vault.root().join("Notes/Work/Two.md"), "Someone else's file").unwrap();
    let done = vault.tidy_move(&plan.moves).unwrap();
    assert_eq!((done.moved.len(), done.skipped.len()), (1, 2), "{done:?}");
    assert_eq!(read(&vault, "Notes/Work/Two.md"), "Someone else's file");
    assert!(read(&vault, "Notes/Two.md").contains("About Two"));
    assert!(read(&vault, "Notes/Renamed.md").contains("About One"));

    // The old name is taken by the time of the undo.
    older(&vault, "Three", "note_new");
    let back = vault.tidy_undo().unwrap();
    assert_eq!((back.moved.len(), back.skipped.len()), (0, 1), "{back:?}");
    assert!(read(&vault, "Notes/Work/Three.md").contains("About Three"));
    assert!(vault.tidy_plan().can_undo, "it can be tried again");
}

#[cfg(unix)]
#[test]
fn a_linked_folder_is_skipped_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    older(&vault, "Plan", "note_a");
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), vault.root().join("Notes/Work")).unwrap();
    let plan = vault.tidy_plan();
    assert!(plan.moves.is_empty() && plan.skipped.len() == 1, "{plan:?}");
}
