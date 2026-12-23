//! A note, a task and a copy stay the same thing when they are renamed, moved, copied or removed.

use std::fs;

use workspace_core::{CreateMeetingInput, NoteEdit, NoteItem, SourceText, TaskEdit, WorkspaceVault, account_items, save_account_items, split_frontmatter};

fn vault() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    (dir, vault)
}

fn note(vault: &WorkspaceVault, title: &str, folder: &str, body: &str) -> NoteItem {
    let edit = NoteEdit { title: Some(title.into()), body: Some(body.into()), folder: Some(folder.into()), ..Default::default() };
    vault.save_note(edit).unwrap()
}

fn titled(vault: &WorkspaceVault, title: &str) -> Vec<NoteItem> {
    vault.load_notes().into_iter().filter(|n| n.title == title).collect()
}

/// A file written by hand, without an id.
fn drop_file(vault: &WorkspaceVault, path: &str, text: &str) -> NoteItem {
    let file = vault.root().join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
    vault.load_notes().into_iter().find(|n| n.path == path).unwrap()
}

fn received(vault: &WorkspaceVault, stamp: &str, body: &str) {
    let text = SourceText { title: "Offer".into(), folder: "Gmail".into(), body: body.into(), tags: vec![], category: "email", created: None, updated: None };
    save_account_items(vault, "gmail", "Gmail", vec![("m1".into(), stamp.into(), text)], &[]).unwrap();
}

#[test]
fn a_copy_the_person_deleted_stays_deleted_when_the_item_changes() {
    let (_dir, vault) = vault();
    received(&vault, "1", "Signed");
    assert!(vault.delete_note(&titled(&vault, "Offer")[0].id).unwrap());
    received(&vault, "2", "Signed twice");
    received(&vault, "3", "Signed three times");
    assert!(titled(&vault, "Offer").is_empty());
}

#[test]
fn a_change_at_the_source_goes_to_the_copy_and_never_to_a_copy_made_in_the_finder() {
    let (_dir, vault) = vault();
    received(&vault, "1", "Signed");
    let ours = titled(&vault, "Offer").remove(0);
    let other = ours.path.replace(".md", " copy.md");
    fs::copy(vault.root().join(&ours.path), vault.root().join(&other)).unwrap();
    // The original is the newer file, so the copy is listed after it.
    let text = fs::read_to_string(vault.root().join(&ours.path)).unwrap();
    fs::write(vault.root().join(&ours.path), text.replace("updated: ", "updated: 2999")).unwrap();
    received(&vault, "2", "Signed twice");
    let body = |path: &str| fs::read_to_string(vault.root().join(path)).unwrap();
    assert!(body(&ours.path).contains("Signed twice"));
    assert!(!body(&other).contains("Signed twice"));
}

#[test]
fn a_task_keeps_its_note_when_the_note_is_renamed() {
    let (_dir, vault) = vault();
    let plan = note(&vault, "Plan", "Notes", "text");
    let task = vault.save_task(TaskEdit { title: Some("Call".into()), source: Some("[[Plan]]".into()), ..Default::default() }).unwrap();
    vault.save_note(NoteEdit { id: Some(plan.id.clone()), title: Some("Roadmap".into()), ..Default::default() }).unwrap();
    let graph = vault.overview(false).graph;
    let (from, to) = (format!("task:{}", task.id), format!("note:{}", plan.id));
    assert!(graph.edges.iter().any(|e| e.from == from && e.to == to), "{:?}", graph.edges);
}

#[test]
fn a_link_to_a_shared_title_leads_to_the_note_beside_it_then_the_oldest_on_every_screen() {
    let (_dir, vault) = vault();
    let first = note(&vault, "Plan", "Notes", "old");
    std::thread::sleep(std::time::Duration::from_millis(5));
    let second = note(&vault, "Plan", "Work", "new");
    let beside = note(&vault, "Log", "Work", "See [[Plan]]");
    let away = note(&vault, "Diary", "Else", "See [[Plan]]");
    let overview = vault.overview(false);
    let leads = |from: &NoteItem, to: &NoteItem| {
        let (from, to) = (format!("note:{}", from.id), format!("note:{}", to.id));
        overview.graph.edges.iter().any(|e| e.from == from && e.to == to)
    };
    assert!(leads(&beside, &second) && !leads(&beside, &first), "{:?}", overview.graph.edges);
    assert!(leads(&away, &first) && !leads(&away, &second));
    let hindsight = vault.hindsight_graph();
    assert!(hindsight.edges.iter().any(|e| e.from == format!("note:{}", beside.id) && e.to == format!("note:{}", second.id)));
    let back = |of: &NoteItem| vault.note_mentions(&of.id).unwrap().backlinks.into_iter().map(|b| b.title).collect::<Vec<_>>();
    assert_eq!((back(&first), back(&second)), (vec!["Diary".to_string()], vec!["Log".to_string()]));
}

#[test]
fn reading_writes_nothing_and_a_move_keeps_the_id() {
    let (_dir, vault) = vault();
    let found = drop_file(&vault, "Notes/Work/Plan.md", "---\ntags: [a]\n---\n\nBy hand.\n");
    assert_eq!(fs::read_to_string(vault.root().join("Notes/Work/Plan.md")).unwrap(), "---\ntags: [a]\n---\n\nBy hand.\n");
    // A file of that name is in the way, so the move also renames it.
    drop_file(&vault, "Notes/Else/Plan.md", "---\nid: taken\n---\n\nTaken.\n");
    let moved = vault.move_note_folder(&found.id, "Else").unwrap();
    assert_eq!((moved.id.as_str(), moved.path.as_str()), (found.id.as_str(), "Notes/Else/Plan 2.md"));
    let (settings, body) = split_frontmatter(&moved.raw_markdown);
    assert_eq!((settings.contains_key("id"), body.trim()), (true, "By hand."));
}

#[test]
fn a_move_keeps_the_dates_of_a_note_written_elsewhere() {
    let (_dir, vault) = vault();
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    let written = |path: &str, text: &str| {
        let found = drop_file(&vault, path, text);
        fs::File::options().write(true).open(vault.root().join(path)).unwrap().set_modified(old).unwrap();
        drop(found);
        WorkspaceVault::open_or_init(vault.root(), "Test").unwrap().load_notes().into_iter().find(|n| n.path == path).unwrap()
    };
    let moved = written("Notes/Plan.md", "By hand.\n");
    let tidied = written("Notes/Log.md", "---\nfolder: Work\ncreated:\n---\n\nBy hand too.\n");
    assert!(moved.created.starts_with("2020-09-13"), "{}", moved.created);
    let vault = WorkspaceVault::open_or_init(vault.root(), "Test").unwrap();
    assert_eq!(vault.move_note_folder(&moved.id, "Else").unwrap().created, moved.created);
    let plan = vault.tidy_plan();
    assert_eq!(vault.tidy_move(&plan.moves).unwrap().moved.len(), 1);
    let after = vault.note(&tidied.id).unwrap();
    assert_eq!((after.created, after.updated), (tidied.created, tidied.updated));
}

#[test]
fn a_copy_restored_from_the_trash_gets_what_changed_meanwhile() {
    let (_dir, vault) = vault();
    received(&vault, "1", "Signed");
    assert!(vault.delete_note(&titled(&vault, "Offer")[0].id).unwrap());
    received(&vault, "2", "Signed twice");
    // What an account is told it has sent: still the old one, so that it sends the item again.
    assert_eq!(account_items(&vault, "gmail")["m1"], "1");
    vault.restore(&vault.list_trash()[0].id).unwrap();
    received(&vault, "2", "Signed twice");
    assert_eq!(titled(&vault, "Offer")[0].body.trim(), "Signed twice");
}

#[test]
fn a_copy_that_was_never_saved_keeps_its_id_when_it_or_its_original_is_moved() {
    let (_dir, vault) = vault();
    let original = note(&vault, "Route", "Notes", "north");
    fs::copy(vault.root().join(&original.path), vault.root().join("Notes/Route c.md")).unwrap();
    let copy = vault.load_notes().into_iter().find(|n| n.path == "Notes/Route c.md").unwrap();
    assert_ne!(copy.id, original.id);
    // The move renames the original to a name as long as the copy's.
    drop_file(&vault, "Notes/Work/Route.md", "---\nid: taken\n---\n\nAnother route.\n");
    assert_eq!(vault.move_note_folder(&original.id, "Work").unwrap().id, original.id);
    assert_eq!(vault.note(&copy.id).unwrap().body.trim(), "north");
    assert_eq!(vault.move_note_folder(&copy.id, "Else").unwrap().id, copy.id);
}

#[test]
fn renaming_a_meeting_keeps_its_older_tasks_linked() {
    let (_dir, vault) = vault();
    let input: CreateMeetingInput = serde_json::from_value(serde_json::json!({ "title": "Sync", "transcript": "Action: Send the plan", "date": "2026-01-05" })).unwrap();
    let meeting = vault.create_meeting(input).unwrap();
    // As an earlier version wrote it.
    let task = vault
        .save_task(TaskEdit { title: Some("Send the plan".into()), source: Some("[[Sync]]".into()), tags: Some(vec!["meeting-action".into()]), ..Default::default() })
        .unwrap();
    vault.update_meeting(&meeting.id, serde_json::from_value(serde_json::json!({ "title": "Weekly" })).unwrap()).unwrap();
    assert_eq!(vault.task(&task.id).unwrap().source.as_deref(), Some("[[Weekly]]"));
    // A new title on the task, then done: its action is ticked all the same.
    vault.save_task(TaskEdit { id: Some(task.id.clone()), title: Some("Send it".into()), ..Default::default() }).unwrap();
    vault.save_task(TaskEdit { id: Some(task.id.clone()), status: Some("done".into()), ..Default::default() }).unwrap();
    assert!(vault.meeting(&meeting.id).unwrap().action_items[0].done);
}
