use super::*;

const DAY: &str = "2026-01-05T09:00:00Z";

pub(crate) fn note(id: &str, title: &str, body: &str) -> NoteItem {
    let raw = format!("---\nid: {id:?}\ntitle: {title:?}\n---\n\n{body}");
    parse_note(&format!("Notes/{title}.md"), title, &raw, || (DAY.into(), DAY.into()))
}

pub(crate) fn task(id: &str, status: &str, due: Option<&str>) -> TaskItem {
    let due = due.map(|d| format!("due: \"{d}\"\n")).unwrap_or_default();
    let raw = format!("---\nid: {id:?}\ntitle: \"Task {id}\"\nstatus: {status}\n{due}---\n");
    parse_task(&format!("Tasks/{id}.md"), id, &raw, || (DAY.into(), DAY.into()))
}

pub(crate) fn meeting(id: &str, title: &str, transcript: &str) -> MeetingRecord {
    meetings::parse_meeting(&format!("Meetings/{id}.md"), &format!("---\nid: {id:?}\ntitle: {title:?}\n---\n{transcript}"), DAY, DAY)
}

fn open(dir: &tempfile::TempDir) -> WorkspaceVault {
    let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
    vault.delete_note("note_welcome").unwrap();
    vault.empty_trash().unwrap();
    vault
}

fn vault() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = open(&dir);
    (dir, vault)
}

fn write(vault: &WorkspaceVault, title: &str, body: &str) -> NoteItem {
    vault.upsert_note(None, title, body, None, None, vec![]).unwrap()
}

fn text(vault: &WorkspaceVault, rel: &str) -> String {
    fs::read_to_string(vault.root().join(rel)).unwrap()
}

#[test]
fn two_notes_with_one_title_are_two_files() {
    let (_dir, vault) = vault();
    let (a, b) = (write(&vault, "Plan", "first"), write(&vault, "Plan", "second"));
    assert_eq!((a.path.as_str(), b.path.as_str()), ("Notes/Plan.md", "Notes/Plan 2.md"));
    assert_eq!(vault.note(&a.id).unwrap().body.trim(), "first");
    let task = |title: &str| vault.save_task(TaskEdit { title: Some(title.into()), ..Default::default() }).unwrap();
    assert_ne!(task("Call").path, task("Call").path);
    let input = || CreateMeetingInput { title: "Sync".into(), transcript: "hello".into(), attendees: vec![], department: None, duration_minutes: None, date: Some("2026-01-05".into()) };
    assert_ne!(vault.create_meeting(input()).unwrap().path, vault.create_meeting(input()).unwrap().path);
    assert_eq!(vault.load_meetings().len(), 2);
}

#[test]
fn saving_twice_changes_nothing_but_the_time() {
    let (_dir, vault) = vault();
    fs::write(vault.root().join("Notes/Mine.md"), "---\ntitle: Mine\ncssclass: wide\nrating: 4\ntype: person\ntags: [a]\n---\nHello #inline\n").unwrap();
    let id = vault.load_notes()[0].id.clone();
    let strip = |raw: String| raw.lines().filter(|l| !l.starts_with("updated")).collect::<Vec<_>>().join("\n");
    vault.pin_note(&id, true).unwrap();
    let once = strip(text(&vault, "Notes/Mine.md"));
    vault.pin_note(&id, true).unwrap();
    assert_eq!(strip(text(&vault, "Notes/Mine.md")), once);
    assert!(once.contains("cssclass: wide") && once.contains("rating: 4") && once.contains("type: person"), "{once}");
    assert!(!once.contains("inline\"") && once.ends_with("Hello #inline"), "a hashtag stays in the text only");
    assert_eq!(vault.note(&id).unwrap().tags, ["a", "inline"]);
}

#[test]
fn missing_dates_come_from_the_file() {
    let (_dir, vault) = vault();
    let path = vault.root().join("Notes/Old.md");
    fs::write(&path, "Old").unwrap();
    let then = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    fs::File::options().write(true).open(&path).unwrap().set_modified(then).unwrap();
    assert!(vault.load_notes()[0].updated.starts_with("2020-09-13T"));
}

#[test]
fn a_second_window_cannot_overwrite_a_newer_edit() {
    let (_dir, vault) = vault();
    let first = write(&vault, "Plan", "one");
    let edit = |body: &str, version: &str| vault.save_note(NoteEdit { id: Some(first.id.clone()), body: Some(body.into()), version: Some(version.into()), ..Default::default() });
    let second = edit("two", &first.version).unwrap();
    assert_ne!(first.version, second.version);
    assert!(matches!(edit("three", &first.version), Err(FormatError::Conflict(_))));
    assert_eq!(vault.note(&first.id).unwrap().body.trim(), "two");
    // A change made by another program counts too.
    let path = vault.root().join(&second.path);
    fs::write(&path, text(&vault, &second.path).replace("two", "outside")).unwrap();
    assert!(matches!(edit("four", &second.version), Err(FormatError::Conflict(_))));
    assert!(edit("four", "").is_ok());

    let task = vault.save_task(TaskEdit { title: Some("T".into()), ..Default::default() }).unwrap();
    let done = |version: &str| vault.save_task(TaskEdit { id: Some(task.id.clone()), status: Some("done".into()), version: Some(version.into()), ..Default::default() });
    done(&task.version).unwrap();
    assert!(matches!(done(&task.version), Err(FormatError::Conflict(_))));
    assert!(matches!(vault.save_task(TaskEdit { id: Some("gone".into()), ..Default::default() }), Err(FormatError::NotFound(_))));
}

#[test]
fn edits_from_many_threads_are_all_kept() {
    let (_dir, vault) = vault();
    let note = write(&vault, "List", &"- [ ] x\n".repeat(8));
    std::thread::scope(|scope| {
        for place in 0..8 {
            let (vault, id) = (vault.clone(), note.id.clone());
            scope.spawn(move || vault.toggle_note_checkbox(&id, place).unwrap());
        }
    });
    assert_eq!(vault.note(&note.id).unwrap().body.matches("- [x] x").count(), 8);
    assert!(matches!(vault.toggle_note_checkbox(&note.id, 8), Err(FormatError::Conflict(_))));
}

#[test]
fn a_locked_note_is_nowhere_but_in_its_cipher_text() {
    let (_dir, vault) = vault();
    let note = write(&vault, "Salary letter", "The figure is quinceplum #hushtag");
    let (note, file) = vault.add_note_attachment(&note.id, "table.txt", "text/plain", b"attached quinceplum").unwrap();
    vault.sync_index().unwrap();
    assert_eq!(vault.search("quinceplum", 5).len(), 1);
    let locked = vault.lock_note(&note.id, "long passphrase").unwrap();
    assert!(locked.locked && locked.raw_markdown.is_empty() && locked.tags.is_empty());

    assert!(vault.search("quinceplum", 5).is_empty() && vault.search("salary", 5).is_empty() && vault.search("hushtag", 5).is_empty());
    vault.sync_index().unwrap();
    assert!(vault.search("salary letter", 5).is_empty(), "a full sync does not bring it back");
    for folder in [vault.root(), vault.state_dir()] {
        let mut open = vec![folder.to_path_buf()];
        while let Some(path) = open.pop() {
            if path.is_dir() {
                open.extend(fs::read_dir(path).unwrap().flatten().map(|e| e.path()));
            } else {
                let content = String::from_utf8_lossy(&fs::read(&path).unwrap()).to_lowercase();
                assert!(!content.contains("quinceplum") && !content.contains("hushtag"), "{}", path.display());
            }
        }
    }
    assert!(serde_json::to_string(&locked).unwrap().find("rain-lock").is_none(), "the cipher text is not sent out either");
    let outside = vault.for_assistants();
    assert!(outside.load_notes().iter().all(|n| !n.locked) && outside.note(&note.id).is_err());
    assert!(!serde_json::to_string(&outside.overview(true)).unwrap().contains("Salary letter"));
    assert!(!serde_json::to_string(&outside.hindsight_graph()).unwrap().contains("Salary letter"));

    assert!(vault.read_attachment(&note.id, &file.id, None).is_err());
    assert!(vault.read_attachment(&note.id, &file.id, Some("wrong")).is_err());
    assert_eq!(vault.read_attachment(&note.id, &file.id, Some("long passphrase")).unwrap().1, b"attached quinceplum");
    assert!(vault.unlock_note(&note.id, "wrong", false).is_err());
    assert!(vault.unlock_note(&note.id, "long passphrase", false).unwrap().body.contains("quinceplum"));
    assert!(vault.note(&note.id).unwrap().locked, "reading it does not unlock the file");
    vault.unlock_note(&note.id, "long passphrase", true).unwrap();
    assert_eq!(vault.read_attachment(&note.id, &file.id, None).unwrap().1, b"attached quinceplum");
    assert_eq!(vault.search("quinceplum", 5).len(), 1);
}

#[test]
fn deleted_items_can_be_restored_or_removed_for_good() {
    let (_dir, vault) = vault();
    let note = write(&vault, "Plan", "body words");
    let (note, file) = vault.add_note_attachment(&note.id, "a b.txt", "text/plain", b"file").unwrap();
    assert!(vault.delete_note(&note.id).unwrap());
    assert!(!vault.delete_note(&note.id).unwrap());
    assert!(vault.load_notes().is_empty() && !vault.root().join(&file.path).exists());
    assert!(vault.search("words", 5).is_empty());

    // The name was taken in the meantime.
    write(&vault, "Plan", "other");
    let item = vault.list_trash().remove(0);
    assert_eq!((item.kind.as_str(), item.title.as_str(), item.deleted_by.as_str()), ("note", "Plan", "you"));
    assert_eq!(vault.restore(&item.id).unwrap().path, "Notes/Plan 2.md");
    assert_eq!(vault.read_attachment(&note.id, &file.id, None).unwrap().1, b"file");
    assert_eq!(vault.search("words", 5).len(), 1);
    assert!(vault.list_trash().is_empty() && matches!(vault.restore(&item.id), Err(FormatError::NotFound(_))));

    let left = vault.delete_attachment(&note.id, &file.id).unwrap();
    assert!(left.attachments.is_empty());
    let item = vault.list_trash().remove(0);
    vault.restore(&item.id).unwrap();
    assert_eq!(vault.note(&note.id).unwrap().attachments.len(), 1);

    // A file that is only in the cloud cannot be moved, and must not look deleted.
    let (here, marker) = (vault.root().join("Notes/Plan 2.md"), vault.root().join("Notes/.Plan 2.md.icloud"));
    fs::rename(&here, &marker).unwrap();
    assert!(matches!(vault.delete_note(&note.id), Err(FormatError::Unavailable(_))));
    assert!(vault.list_trash().is_empty());
    fs::rename(&marker, &here).unwrap();

    let task = vault.save_task(TaskEdit { title: Some("Call".into()), ..Default::default() }).unwrap();
    vault.delete_task(&task.id).unwrap();
    vault.delete_note(&note.id).unwrap();
    assert_eq!(vault.empty_trash().unwrap(), 2);
    assert!(vault.load_tasks().is_empty() && vault.list_trash().is_empty());
}

#[test]
fn folders_can_be_made_renamed_and_deleted() {
    let (_dir, vault) = vault();
    assert_eq!(vault.create_folder("Work/Bids").unwrap(), ["Notes", "Work/Bids"]);
    let note = write(&vault, "Plan", "x");
    let secret = write(&vault, "Secret", "y");
    vault.move_note_folder(&note.id, "Work/Bids").unwrap();
    vault.move_note_folder(&secret.id, "Work").unwrap();
    vault.lock_note(&secret.id, "passphrase").unwrap();
    assert_eq!(vault.rename_folder("Work", "Office").unwrap(), ["Notes", "Office", "Office/Bids"]);
    assert_eq!(vault.note(&note.id).unwrap().folder, "Office/Bids");
    assert!(matches!(vault.rename_folder("Office", "notes"), Err(FormatError::Conflict(_))));
    assert!(matches!(vault.rename_folder("Nowhere", "x"), Err(FormatError::NotFound(_))));
    assert!(vault.delete_folder("Notes").is_err() && vault.create_folder("../up").is_err());
    assert_eq!(vault.delete_folder("Office").unwrap(), ["Notes"]);
    assert_eq!((vault.note(&note.id).unwrap().folder.as_str(), vault.load_notes().len()), ("Notes", 2));
    assert!(vault.unlock_note(&secret.id, "passphrase", false).unwrap().body.contains('y'));
}

#[test]
fn a_copy_is_independent() {
    let (_dir, vault) = vault();
    let note = vault.save_note(NoteEdit { title: Some("Plan".into()), body: Some("x".into()), source_app: Some("apple_notes".into()), source_ref: Some("1".into()), ..Default::default() }).unwrap();
    let (note, file) = vault.add_note_attachment(&note.id, "a.txt", "text/plain", b"file").unwrap();
    let copy = vault.duplicate_note(&note.id).unwrap();
    assert_eq!((copy.title.as_str(), copy.source_ref.as_deref()), ("Plan copy", None));
    assert_eq!(vault.duplicate_note(&note.id).unwrap().title, "Plan copy 2");
    vault.delete_note(&note.id).unwrap();
    assert_eq!(vault.read_attachment(&copy.id, &file.id, None).unwrap().1, b"file");
    // A file copied in the Finder has the same id inside.
    fs::copy(vault.root().join(&copy.path), vault.root().join("Notes/Zz.md")).unwrap();
    let ids: HashSet<String> = vault.load_notes().into_iter().map(|n| n.id).collect();
    assert_eq!(ids.len(), 3);
}

#[test]
fn links_survive_a_new_title() {
    let (_dir, vault) = vault();
    let target = write(&vault, "Harbour", "x");
    let source = write(&vault, "Log", "See [[Harbour|the port]]. Later harbour again.");
    let save = |id: &str, title: &str| vault.save_note(NoteEdit { id: Some(id.into()), title: Some(title.into()), ..Default::default() }).unwrap();
    assert_eq!(save(&target.id, "Port plan").aliases, ["Harbour"]);
    assert!(save(&source.id, "Diary").aliases.is_empty(), "nothing linked to the old title");
    assert_eq!(vault.note_mentions(&target.id).unwrap().backlinks[0].note_id, source.id);

    let other = write(&vault, "Other", "The port plan matters.");
    assert_eq!(vault.note_mentions(&target.id).unwrap().unlinked.len(), 1);
    assert_eq!(vault.link_mention(&other.id, &target.id).unwrap(), "port plan");
    assert!(vault.note(&other.id).unwrap().body.contains("[[Port plan]]"));
    assert!(matches!(vault.link_mention(&other.id, &target.id), Err(FormatError::Conflict(_))));
}

#[test]
fn task_fields_can_be_cleared_and_are_checked() {
    let (_dir, vault) = vault();
    let task = vault.save_task(TaskEdit { title: Some("Call".into()), due: Some("2026-02-01".into()), tags: Some(vec!["a".into()]), ..Default::default() }).unwrap();
    let edit = |change: TaskEdit| vault.save_task(TaskEdit { id: Some(task.id.clone()), ..change });
    assert_eq!(edit(TaskEdit { status: Some("done".into()), ..Default::default() }).unwrap().due.as_deref(), Some("2026-02-01"));
    assert_eq!(edit(TaskEdit { due: Some("".into()), ..Default::default() }).unwrap().due, None);
    assert!(edit(TaskEdit { due: Some("friday".into()), ..Default::default() }).is_err());
    assert!(edit(TaskEdit { status: Some("later".into()), ..Default::default() }).is_err());
    assert_eq!(edit(TaskEdit { title: Some("Ring".into()), ..Default::default() }).unwrap().body, "# Ring");
}

#[cfg(unix)]
#[test]
fn a_vault_reached_through_a_link_is_not_started_again_while_it_is_away() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("drive")).unwrap();
    std::os::unix::fs::symlink(dir.path().join("drive"), dir.path().join("link")).unwrap();
    let root = dir.path().join("link/Vault");
    WorkspaceVault::open_or_init(&root, "x").unwrap();
    fs::rename(&root, dir.path().join("away")).unwrap();
    assert!(matches!(WorkspaceVault::open_or_init(&root, "x"), Err(FormatError::Unavailable(_))));
    assert!(!root.exists());
}

#[test]
fn files_that_cannot_be_read_are_reported_and_never_lost() {
    let (_dir, vault) = vault();
    let note = write(&vault, "Plan", "walnutword");
    vault.sync_index().unwrap();
    // The cloud service took the content away and left its marker.
    let (path, stub) = (vault.root().join(&note.path), vault.root().join("Notes/.Plan.md.icloud"));
    fs::rename(&path, &stub).unwrap();
    fs::write(vault.root().join("Notes/Broken.md"), [0xff, 0xfe, 0x00]).unwrap();
    assert_eq!(vault.load_notes().len(), 1, "the last known text is still there");
    let problems = vault.problems();
    assert_eq!(problems.iter().map(|p| p.path.as_str()).collect::<Vec<_>>(), ["Notes/Plan.md", "Notes/Broken.md"]);
    assert_eq!(vault.sync_index().unwrap().removed, 0);
    fs::rename(&stub, &path).unwrap();
    fs::remove_file(vault.root().join("Notes/Broken.md")).unwrap();
    assert!(vault.problems().is_empty());

    // The whole folder went away, as when a cloud account signs out.
    let away = vault.root().with_extension("away");
    fs::rename(vault.root(), &away).unwrap();
    assert_eq!(vault.sync_index().unwrap().removed, 0);
    assert!(matches!(WorkspaceVault::open_or_init(vault.root(), "x"), Err(FormatError::Unavailable(_))));
    fs::rename(&away, vault.root()).unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(vault.sync_index().unwrap().removed, 1);
}

#[test]
fn search_follows_changes_made_outside() {
    let (_dir, vault) = vault();
    let note = write(&vault, "Plan", "walnutword");
    assert_eq!(vault.search("walnutword", 5).len(), 1);
    let path = vault.root().join(&note.path);
    fs::write(&path, text(&vault, &note.path).replace("walnutword", "cedarword")).unwrap();
    assert!(vault.search("walnutword", 5).is_empty(), "a hit is checked against its file");
    assert_eq!(vault.search("cedarword", 5).len(), 1);
    fs::remove_file(path).unwrap();
    assert!(vault.search("cedarword", 5).is_empty());
    assert!(!vault.root().join(".rain/index.db").exists() && !vault.state_dir().starts_with(vault.root()));
}

const UNREADABLE: [u8; 3] = [0xff, 0xfe, 0x00];

#[test]
fn a_newer_file_that_cannot_be_read_is_not_overwritten() {
    let (_dir, vault) = vault();
    let note = write(&vault, "Plan", "one");
    let task = vault.save_task(TaskEdit { title: Some("Call".into()), ..Default::default() }).unwrap();
    let input = CreateMeetingInput { title: "Sync".into(), transcript: "hello".into(), attendees: vec![], department: None, duration_minutes: None, date: None };
    let meeting = vault.create_meeting(input).unwrap();
    vault.put_file("Orbs/Watch/Memory.md", "# Watch memory").unwrap();
    for path in [&note.path, &task.path, &meeting.path, "Orbs/Watch/Memory.md"] {
        fs::write(vault.root().join(path), UNREADABLE).unwrap();
    }
    let away = |failed: bool, path: &str| {
        assert!(failed && fs::read(vault.root().join(path)).unwrap() == UNREADABLE, "{path}");
    };
    let edit = NoteEdit { id: Some(note.id.clone()), body: Some("two".into()), version: Some(note.version.clone()), ..Default::default() };
    away(matches!(vault.save_note(edit.clone()), Err(FormatError::Unavailable(_))), &note.path);
    away(matches!(vault.pin_note(&note.id, true), Err(FormatError::Unavailable(_))), &note.path);
    away(matches!(vault.lock_note(&note.id, "long passphrase"), Err(FormatError::Unavailable(_))), &note.path);
    let done = TaskEdit { id: Some(task.id.clone()), status: Some("done".into()), version: Some(task.version.clone()), ..Default::default() };
    away(matches!(vault.save_task(done), Err(FormatError::Unavailable(_))), &task.path);
    let shorter = MeetingEdit { summary: Some("x".into()), version: Some(meeting.version.clone()), ..Default::default() };
    away(matches!(vault.update_meeting(&meeting.id, shorter), Err(FormatError::Unavailable(_))), &meeting.path);
    away(matches!(vault.put_file("Orbs/Watch/Memory.md", "new"), Err(FormatError::Unavailable(_))), "Orbs/Watch/Memory.md");

    // iCloud keeps the newer text in the cloud and leaves only its marker here.
    fs::rename(vault.root().join(&note.path), vault.root().join("Notes/.Plan.md.icloud")).unwrap();
    assert!(matches!(vault.save_note(edit), Err(FormatError::Unavailable(_))));
    assert_eq!(write(&vault, "Plan", "another").path, "Notes/Plan 2.md", "the name is still taken");
}

#[test]
fn settings_that_cannot_be_read_are_not_replaced() {
    let (_dir, vault) = vault();
    let path = vault.root().join(".rain/folders.json");
    vault.create_folder("Work").unwrap();
    for damaged in [&b"[\"Work\", \"Ho"[..], &UNREADABLE] {
        fs::write(&path, damaged).unwrap();
        assert!(vault.create_folder("Home").is_err() && vault.rename_folder("Work", "Office").is_err() && vault.delete_folder("Work").is_err());
        assert_eq!(fs::read(&path).unwrap(), damaged);
    }
    fs::remove_file(&path).unwrap();
    assert_eq!(vault.create_folder("Home").unwrap(), ["Home", "Notes"]);
}

#[test]
fn a_file_that_cannot_be_read_stays_in_search_but_not_for_assistants() {
    let (_dir, vault) = vault();
    let note = write(&vault, "Plan", "walnutword");
    assert_eq!(vault.search("walnutword", 5).len(), 1);
    fs::write(vault.root().join(&note.path), UNREADABLE).unwrap();
    assert_eq!(vault.search("walnutword", 5).len(), 1);
    assert!(vault.for_assistants().search("walnutword", 5).is_empty(), "it may be locked by now");
    assert_eq!(vault.search("walnutword", 5).len(), 1);
}

#[test]
fn search_goes_by_words_as_soon_as_the_model_is_gone() {
    let (_dir, vault) = vault();
    vault.sync_index().unwrap();
    vault.shared.index.use_model(crate::embed::tests::tiny());
    write(&vault, "Gym", "gym");
    assert_eq!(vault.search_all("gym", 5).engine, "hybrid");
    vault.remove_search_model().unwrap();
    assert_eq!((vault.search_engine(), vault.search_all("gym", 5).engine.as_str()), ("keyword", "keyword"));
}

#[test]
fn nothing_is_written_while_the_vault_is_away() {
    let dir = tempfile::tempdir().unwrap();
    let (here, away) = (dir.path().join("vault"), dir.path().join("away"));
    let vault = WorkspaceVault::open_or_init(&here, "Test").unwrap();
    let note = vault.save_note(NoteEdit { title: Some("Plan".into()), body: Some("one".into()), ..Default::default() }).unwrap();
    fs::rename(&here, &away).unwrap();
    for empty_folder in [false, true] {
        if empty_folder {
            fs::create_dir(&here).unwrap();
        }
        let saved = vault.save_note(NoteEdit { title: Some("New".into()), body: Some("two".into()), ..Default::default() });
        assert!(matches!(saved, Err(FormatError::Unavailable(_))), "{saved:?}");
        assert!(matches!(vault.create_folder("Work"), Err(FormatError::Unavailable(_))));
        assert!(matches!(vault.put_file("Skills/a.md", "a"), Err(FormatError::Unavailable(_))));
        assert!(!here.join("Notes").exists() && !here.join(".rain").exists());
    }
    fs::remove_dir(&here).unwrap();
    fs::rename(&away, &here).unwrap();
    assert_eq!(vault.note(&note.id).unwrap().body, "one\n");
}

#[test]
fn assistants_do_not_get_the_old_text_of_a_file_that_cannot_be_read() {
    let (_dir, vault) = vault();
    let (plan, trip) = (write(&vault, "Plan", "walnutword"), write(&vault, "Trip", "x"));
    let outside = vault.for_assistants();
    assert_eq!(outside.load_notes().len(), 2);
    fs::write(vault.root().join(&plan.path), UNREADABLE).unwrap();
    assert_eq!(vault.note(&plan.id).unwrap().body.trim(), "walnutword");
    assert!(outside.note(&plan.id).is_err(), "it may be locked by now");
    assert_eq!(outside.load_notes().iter().map(|n| &n.id).collect::<Vec<_>>(), [&trip.id]);
    assert_eq!(vault.load_notes().len(), 2);
}

#[test]
fn a_note_whose_attachment_is_gone_can_be_locked() {
    let (_dir, vault) = vault();
    let note = write(&vault, "Salary letter", "quinceplum");
    let (_, gone) = vault.add_note_attachment(&note.id, "gone.txt", "text/plain", b"x").unwrap();
    let (_, kept) = vault.add_note_attachment(&note.id, "kept.txt", "text/plain", b"plumquince").unwrap();
    fs::remove_file(vault.root().join(&gone.path)).unwrap();
    let locked = vault.lock_note(&note.id, "long passphrase").unwrap();
    assert!(locked.locked && !text(&vault, &note.path).contains("quinceplum") && !vault.root().join(&kept.path).exists());
    assert_eq!(vault.read_attachment(&note.id, &kept.id, Some("long passphrase")).unwrap().1, b"plumquince");
    assert_eq!(vault.unlock_note(&note.id, "long passphrase", true).unwrap().body.trim(), "quinceplum");
}

#[test]
fn a_note_locked_elsewhere_is_not_found_by_a_fresh_start() {
    let (_dir, vault) = vault();
    let note = write(&vault, "Salary letter", "quinceplum");
    assert_eq!(vault.search("quinceplum", 5).len(), 1);
    // Mercury starts again. Meanwhile the note was locked on another computer.
    vault.restart();
    *vault.shared.index.synced.lock().unwrap() = Some(std::time::Instant::now());
    fs::write(vault.root().join(&note.path), format!("---\nid: {:?}\ntitle: \"Salary letter\"\nlocked: true\nencrypted_blob: \"x\"\n---\n\n[Locked]\n", note.id)).unwrap();
    assert!(vault.for_assistants().search("quinceplum", 5).is_empty());
    assert!(vault.search("salary", 5).is_empty());
}

#[test]
fn a_copy_made_outside_gets_the_new_id() {
    let (_dir, vault) = vault();
    let note = write(&vault, "Plan", "mine");
    for copy in ["Notes/Plan 2.md", "Notes/Plan-DESKTOP.md", "Notes/Plan copy.md"] {
        fs::copy(vault.root().join(&note.path), vault.root().join(copy)).unwrap();
    }
    assert_eq!(vault.load_notes().len(), 4);
    assert_eq!(vault.note(&note.id).unwrap().path, "Notes/Plan.md");
    fs::write(vault.root().join("Notes/Plan 2.md"), text(&vault, "Notes/Plan 2.md").replace("mine", "copied")).unwrap();
    assert_eq!(vault.search("mine copied", 5).len(), 4);
    let edit = NoteEdit { id: Some(note.id.clone()), body: Some("edited".into()), version: Some(note.version.clone()), ..Default::default() };
    assert_eq!(vault.save_note(edit).unwrap().path, "Notes/Plan.md");
    assert!(text(&vault, "Notes/Plan 2.md").contains("copied"));
}

#[test]
fn a_locked_note_without_its_cipher_text_is_left_alone() {
    let (_dir, vault) = vault();
    let raw = "---\nid: odd\nfolder: Work\nlocked: true\n---\nOnly here in plain text\n";
    fs::write(vault.root().join("Notes/Odd.md"), raw).unwrap();
    assert!(vault.pin_note("odd", true).is_err() && vault.move_note_folder("odd", "x").is_err() && vault.mark_note_pushed("odd", "x").is_err());
    assert!(vault.rename_folder("Work", "Office").is_err());
    assert_eq!(text(&vault, "Notes/Odd.md"), raw);
}

#[test]
fn an_attachment_is_a_file_of_the_attachment_folder() {
    let (_dir, vault) = vault();
    let other = write(&vault, "Other", "keep me");
    let list = serde_json::json!([{ "id": "a", "name": "a", "path": other.path, "mime": "", "size_bytes": 1 }]).to_string();
    fs::write(vault.root().join("Notes/Odd.md"), format!("---\nid: odd\nattachments_json: {}\n---\nText\n", serde_json::Value::from(list))).unwrap();
    vault.lock_note("odd", "long passphrase").unwrap();
    vault.delete_note("odd").unwrap();
    assert_eq!(vault.note(&other.id).unwrap().body.trim(), "keep me");
}

#[test]
fn locking_a_note_also_seals_its_files_in_the_trash() {
    let (_dir, vault) = vault();
    let note = write(&vault, "Salary letter", "x");
    let (_, file) = vault.add_note_attachment(&note.id, "table.txt", "text/plain", b"quinceplum").unwrap();
    vault.delete_attachment(&note.id, &file.id).unwrap();
    vault.lock_note(&note.id, "long passphrase").unwrap();
    let item = vault.list_trash().remove(0);
    let kept = fs::read(vault.root().join(".rain/trash").join(&item.id).join("0")).unwrap();
    assert!(!String::from_utf8_lossy(&kept).contains("quinceplum"));
    vault.restore(&item.id).unwrap();
    assert_eq!(vault.read_attachment(&note.id, &file.id, Some("long passphrase")).unwrap().1, b"quinceplum");
}

#[test]
fn trash_only_touches_its_own_folders() {
    let (_dir, vault) = vault();
    let note = write(&vault, "Plan", "x");
    let folder = vault.root().join(".rain/trash/odd");
    fs::create_dir_all(&folder).unwrap();
    let item = serde_json::json!({ "id": "../../Notes", "kind": "note", "title": "Odd", "path": "Notes/Odd.md", "deletedAt": "", "deletedBy": "you", "files": [] });
    fs::write(folder.join("item.json"), item.to_string()).unwrap();
    assert!(vault.purge("../../Notes").is_err() && vault.restore("../../Notes").is_err());
    vault.empty_trash().unwrap();
    assert!(vault.note(&note.id).is_ok());
}

#[test]
fn automations_do_not_tell_assistants_about_locked_notes() {
    let (_dir, vault) = vault();
    let note = write(&vault, "Salary letter", "x");
    vault.put_file("Orbs/Watch/Watch.md", "---\nid: orb_w\nname: Watch\n---\nLook").unwrap();
    vault.put_file("Orbs/Watch/Memory.md", "# Watch memory\n\n- Changed: [[Salary letter]].\n").unwrap();
    vault.put_file("Orbs/Watch/Runs/2026-01-05/run_1.md", "---\nid: run_1\norb_id: orb_w\n---\n\nChanged: [[Salary letter]].\n").unwrap();
    let seen = |vault: &WorkspaceVault| serde_json::to_string(&vault.load_orbs()).unwrap().matches("Salary letter").count();
    assert_eq!(seen(&vault.for_assistants()), 2);
    vault.lock_note(&note.id, "long passphrase").unwrap();
    assert_eq!((seen(&vault), seen(&vault.for_assistants())), (2, 0));
}

#[test]
fn tasks_made_by_automations_do_not_name_locked_notes_to_assistants() {
    let (_dir, vault) = vault();
    let note = write(&vault, "Salary letter", "x");
    let task = TaskEdit {
        title: Some("Link \"plan\" in Salary letter to Plan".into()),
        body: Some("The title [[Plan]] is in the text of [[Salary letter]] without a link.".into()),
        source: Some("[[Salary letter]]".into()),
        orb: Some("orb_w".into()),
        ..Default::default()
    };
    let made = vault.save_task(task).unwrap();
    vault.save_task(TaskEdit { title: Some("My words about the salary letters".into()), ..Default::default() }).unwrap();
    vault.lock_note(&note.id, "long passphrase").unwrap();
    let outside = vault.for_assistants();
    let done = |vault: &WorkspaceVault| vault.save_task(TaskEdit { id: Some(made.id.clone()), status: Some("done".into()), ..Default::default() }).unwrap();
    let named = |vault: &WorkspaceVault| {
        let seen = serde_json::json!([done(vault), vault.load_tasks(), vault.task(&made.id).unwrap(), vault.search("link plan", 5), vault.generate_genui("link plan", "test", None), vault.overview(false)]);
        // The task a person wrote is theirs to tell.
        seen.to_string().to_lowercase().replace("salary letters", "").matches("salary letter").count()
    };
    assert!(named(&vault) > 10);
    assert_eq!(named(&outside), 0);
    assert!(vault.task(&made.id).unwrap().title.contains("Salary letter"), "the file keeps its words");
}
