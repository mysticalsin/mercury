//! A folder as a person already has it: opened as it is, saved without rearranging, renamed with
//! its links, moved and copied without losing what this computer keeps for it.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use workspace_core::privacy::{PrivacySettings, asks_again, remember_cloud_yes, save_privacy_settings};
use workspace_core::{NoteEdit, NoteItem, WorkspaceVault};

const PASS: &str = "a long passphrase";

fn put(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn text(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap()
}

/// Every file below `dir` with its content, Mercury's own `.noura` left out.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(folder) = open.pop() {
        for entry in fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if entry.file_name() != ".noura" {
                    open.push(path);
                }
            } else {
                found.insert(path.strip_prefix(dir).unwrap().to_path_buf(), fs::read(path).unwrap());
            }
        }
    }
    found
}

/// A folder in the shape of an Obsidian vault.
fn obsidian() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, ".obsidian/app.json", r#"{"userIgnoreFilters":["Archive/"]}"#);
    put(root, ".obsidian/workspace.json", "{}");
    put(root, "Home.md", "# Home\n\n[[Plan]] and [[Projects/Plan]].\n");
    put(root, "Projects/Plan.md", "---\naliases: [Roadmap]\ntags:\n  - boat\n---\nThe mainsail is quinceplum.\n");
    put(root, "Projects/Deep/er/Log.md", "Log of the refit, see [[Roadmap]].\n");
    put(root, "Daily/2026-01-05.md", "");
    put(root, "Archive/Old.md", "ignored mulberry\n");
    put(root, "Templates/Daily.md", "a template\n");
    put(root, "Attachments/readme.md", "an attached file\n");
    put(root, "Boards/Map.canvas", r#"{"nodes":[{"type":"text","text":"harbour kumquat"}],"edges":[{"label":"leads"}]}"#);
    put(root, "picture.png", "not really");
    dir
}

#[test]
fn a_folder_from_obsidian_opens_whole_and_is_not_touched() {
    let dir = obsidian();
    let before = files(dir.path());
    let vault = WorkspaceVault::open_or_init(dir.path(), "Mine").unwrap();
    let seen = vault.overview(false);
    let mut paths: Vec<&str> = seen.notes.iter().map(|n| n.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["Daily/2026-01-05.md", "Home.md", "Projects/Deep/er/Log.md", "Projects/Plan.md"]);
    assert!(["Notes", "Daily", "Projects", "Projects/Deep/er"].iter().all(|f| seen.folders.iter().any(|s| s == f)), "{:?}", seen.folders);
    let plan = seen.notes.iter().find(|n| n.path == "Projects/Plan.md").unwrap();
    assert_eq!(vault.note_mentions(&plan.id).unwrap().backlinks.len(), 2);
    assert_eq!(vault.search("quinceplum", 5)[0].path, "Projects/Plan.md");
    let canvas = &vault.search("kumquat", 5)[0];
    assert_eq!((canvas.kind.as_str(), canvas.path.as_str()), ("canvas", "Boards/Map.canvas"));
    assert!(vault.search("mulberry", 5).is_empty());
    assert_eq!(files(dir.path()), before);
}

#[test]
fn a_new_note_goes_to_the_folder_a_person_chose() {
    let dir = obsidian();
    let vault = WorkspaceVault::open_or_init(dir.path(), "Mine").unwrap();
    let save = |title: &str, folder: &str| {
        let edit = NoteEdit { title: Some(title.into()), folder: Some(folder.into()), ..Default::default() };
        vault.save_note(edit).unwrap().path
    };
    assert_eq!(save("Sails", "Projects"), "Projects/Sails.md");
    assert_eq!(save("Loose", "Notes"), "Notes/Loose.md");
    assert_eq!(save("Fresh", "Ideas"), "Notes/Ideas/Fresh.md");
    let home = vault.load_notes().into_iter().find(|n| n.path == "Home.md").unwrap();
    assert_eq!(vault.move_note_folder(&home.id, "Projects").unwrap().path, "Projects/Home.md");
}

fn note_at(vault: &WorkspaceVault, path: &str) -> NoteItem {
    vault.load_notes().into_iter().find(|n| n.path == path).unwrap()
}

const WRITTEN: &str = "---\n# kept by hand\ntitle: 'Plan'   # not Mercury's\ncssclass: wide\ntags: [boat, refit]\n\nrelated: \"[[Home]]\"\ncreated: 2025-01-02\n---\nBody *stays*  as it is.";

#[test]
fn a_save_changes_only_the_lines_that_changed() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "Plan.md", WRITTEN);
    let vault = WorkspaceVault::open_or_init(dir.path(), "Mine").unwrap();
    let id = note_at(&vault, "Plan.md").id;

    vault.pin_note(&id, true).unwrap();
    assert_eq!(text(dir.path(), "Plan.md"), WRITTEN.replace("created: 2025-01-02\n", "created: 2025-01-02\npinned: true\n"));
    vault.pin_note(&id, false).unwrap();
    assert_eq!(text(dir.path(), "Plan.md"), WRITTEN);

    vault.save_note(NoteEdit { id: Some(id.clone()), body: Some("New words.".into()), ..Default::default() }).unwrap();
    assert_eq!(text(dir.path(), "Plan.md"), WRITTEN.replace("Body *stays*  as it is.", "New words.\n"));

    vault.save_note(NoteEdit { id: Some(id), tags: Some(vec!["boat".into()]), ..Default::default() }).unwrap();
    let after = text(dir.path(), "Plan.md");
    assert!(after.contains("title: 'Plan'   # not Mercury's\ncssclass: wide\ntags:\n  - \"boat\"\n\nrelated: \"[[Home]]\"\n"), "{after}");
}

#[test]
fn a_note_without_a_header_gets_none_from_a_save_and_keeps_its_line_endings() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "Plain.md", "one\r\ntwo\r\n");
    put(dir.path(), "Windows.md", "---\r\ntags: [a]\r\n---\r\ntext\r\n");
    let vault = WorkspaceVault::open_or_init(dir.path(), "Mine").unwrap();
    let id = note_at(&vault, "Plain.md").id;
    vault.save_note(NoteEdit { id: Some(id), body: Some("one\nthree\n".into()), ..Default::default() }).unwrap();
    assert_eq!(text(dir.path(), "Plain.md"), "one\r\nthree\r\n");
    vault.pin_note(&note_at(&vault, "Windows.md").id, true).unwrap();
    assert_eq!(text(dir.path(), "Windows.md"), "---\r\ntags: [a]\r\npinned: true\r\n---\r\ntext\r\n");
}

#[test]
fn a_new_title_renames_the_file_and_every_link_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "Old.md", "Itself: [[Old#Top]].\n## Top\n");
    put(root, "a/Links.md", "[[Old]] [[Old#Top]] [[Old|words]] ![[Old]] [[old.md]]\n[md](../Old.md) [root](/Old.md#top)\n`[[Old]]`\n");
    put(root, "Tasks/Call.md", "---\nid: t1\ntitle: Call\nsource: \"Old\"\n---\nSee [[Old]].\n");
    put(root, "Other.md", "[[Older]] stays\n");
    let vault = WorkspaceVault::open_or_init(root, "Mine").unwrap();
    let secret = vault.upsert_note(None, "Secret", "[[Old]]", None, None, vec![]).unwrap();
    vault.lock_note(&secret.id, PASS).unwrap();
    let id = note_at(&vault, "Old.md").id;

    let edit = NoteEdit { id: Some(id.clone()), title: Some("New name".into()), ..Default::default() };
    let (saved, renamed) = vault.save_note_renaming(edit).unwrap();
    let renamed = renamed.unwrap();
    assert_eq!(saved.path, "New name.md");
    assert!(!root.join("Old.md").exists());
    assert_eq!(
        text(root, "a/Links.md"),
        "[[New name]] [[New name#Top]] [[New name|words]] ![[New name]] [[New name.md]]\n[md](../New%20name.md) [root](/New%20name.md#top)\n`[[Old]]`\n"
    );
    assert!(text(root, "New name.md").contains("[[New name#Top]]"));
    assert!(text(root, "Tasks/Call.md").contains("source: \"New name\"\n---\nSee [[New name]]."));
    assert_eq!(text(root, "Other.md"), "[[Older]] stays\n");
    assert_eq!(renamed.links, 10);
    assert_eq!(renamed.locked.len(), 1, "the locked note is named: {renamed:?}");
    assert_eq!(saved.aliases, ["Old"], "so that the link inside the locked note still leads here");
    assert_eq!(saved.id, id);
}

#[test]
fn a_moved_folder_keeps_its_state_and_a_copy_has_to_be_named() {
    let disk = tempfile::tempdir().unwrap();
    let (before, after, copy) = (disk.path().join("Before"), disk.path().join("After"), disk.path().join("Copy"));
    let vault = WorkspaceVault::open_or_init(&before, "Mine").unwrap();
    let state = vault.state_dir().to_path_buf();
    fs::write(state.join("approved_addresses.txt"), "https://kept.example\n").unwrap();
    allow_cloud(&before);
    drop(vault);
    fs::rename(&before, &after).unwrap();
    let vault = WorkspaceVault::open_or_init(&after, "Mine").unwrap();
    assert_eq!(vault.state_dir(), state);
    assert_eq!(text(&state, "approved_addresses.txt"), "https://kept.example\n");
    // It may as well be a copy, opened while the first folder is on an unplugged drive.
    assert!(asks_again(&after), "cloud models are asked about again at another place");

    fs::create_dir_all(copy.join(".noura")).unwrap();
    fs::copy(after.join(".noura/workspace.yaml"), copy.join(".noura/workspace.yaml")).unwrap();
    assert!(WorkspaceVault::open_or_init(&copy, "Mine").is_err());
    assert_eq!(workspace_core::state::twin_of(&copy), Some(after.clone()));
    workspace_core::state::settle_twin(&copy, true).unwrap();
    assert_ne!(WorkspaceVault::open_or_init(&copy, "Mine").unwrap().state_dir(), state);
    assert_eq!(WorkspaceVault::open_or_init(&after, "Mine").unwrap().state_dir(), state);
}

fn allow_cloud(root: &Path) {
    save_privacy_settings(root, PrivacySettings { model_mode: "cloud_enabled".into(), ..Default::default() }).unwrap();
    remember_cloud_yes(root, true).unwrap();
}

#[test]
fn state_as_the_version_before_left_it_keeps_its_locks() {
    let disk = tempfile::tempdir().unwrap();
    let root = disk.path().join("Mine");
    let vault = WorkspaceVault::open_or_init(&root, "Mine").unwrap();
    let note = vault.upsert_note(None, "Secret", "quinceplum", None, None, vec![]).unwrap();
    vault.lock_note(&note.id, PASS).unwrap();
    allow_cloud(&root);
    let id_dir = vault.state_dir().to_path_buf();
    drop(vault);
    // Today's version keeps all of it under a name made from the path, and knows no list of paths.
    let real = fs::canonicalize(&root).unwrap();
    let old = id_dir.with_file_name(workspace_core::format::version_of(real.to_string_lossy().as_bytes()));
    fs::rename(&id_dir, &old).unwrap();
    fs::remove_file(old.join("paths.txt")).unwrap();
    let kept: Vec<_> = fs::read_dir(&old).unwrap().flatten().map(|e| e.file_name()).collect();

    let vault = WorkspaceVault::open_or_init(&root, "Mine").unwrap();
    assert_eq!(vault.state_dir(), id_dir);
    assert!(!old.exists(), "moved, not copied");
    assert!(kept.iter().all(|name| id_dir.join(name).exists()), "{kept:?}");
    let name = old.file_name().unwrap().to_string_lossy().into_owned();
    assert!(workspace_core::state::former_names(&root).contains(&name));
    assert!(!asks_again(&root), "the update asks nothing again");
    assert!(vault.note(&note.id).unwrap().locked);
    assert!(vault.unlock_note(&note.id, PASS, false).unwrap().body.contains("quinceplum"));
}

#[test]
fn what_another_editor_writes_is_found_at_the_next_look() {
    let dir = obsidian();
    let vault = WorkspaceVault::open_or_init(dir.path(), "Mine").unwrap();
    let first = vault.look();
    assert_eq!(vault.look(), first, "nothing changed");
    put(dir.path(), "Projects/Added.md", "a fresh tamarillo\n");
    assert_ne!(vault.look(), first);
    assert_eq!(vault.search("tamarillo", 5).len(), 1);
    fs::remove_file(dir.path().join("Projects/Added.md")).unwrap();
    vault.look();
    assert!(vault.search("tamarillo", 5).is_empty());
}

#[test]
fn an_export_holds_the_notes_wherever_they_are_kept() {
    let dir = obsidian();
    let vault = WorkspaceVault::open_or_init(dir.path(), "Mine").unwrap();
    let zip = vault.export_zip().unwrap().content;
    let other = tempfile::tempdir().unwrap();
    let second = WorkspaceVault::open_or_init(other.path().join("new"), "New").unwrap();
    second.import_zip(&zip).unwrap();
    for rel in ["Home.md", "Projects/Deep/er/Log.md", "Boards/Map.canvas"] {
        assert!(other.path().join("new").join(rel).is_file(), "{rel}");
    }
}

fn retitle(vault: &WorkspaceVault, path: &str, title: &str) -> (NoteItem, workspace_core::Renamed) {
    let edit = NoteEdit { id: Some(note_at(vault, path).id), title: Some(title.into()), ..Default::default() };
    let (saved, renamed) = vault.save_note_renaming(edit).unwrap();
    (saved, renamed.unwrap())
}

#[test]
fn a_title_that_no_link_can_hold_still_leaves_every_link_working() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "Old.md", "x\n");
    put(root, "A.md", "[[Old]] [[Old#Top]] [x](Old.md)\n");
    let vault = WorkspaceVault::open_or_init(root, "Mine").unwrap();
    let (saved, _) = retitle(&vault, "Old.md", "C# [draft] ^1");
    assert_eq!(saved.title, "C# [draft] ^1");
    assert_eq!(saved.path, "C draft 1.md");
    assert_eq!(text(root, "A.md"), "[[C draft 1|C# draft ^1]] [[C draft 1#Top|C# draft ^1]] [x](C%20draft%201.md)\n");
    assert_eq!(vault.note_mentions(&saved.id).unwrap().backlinks.len(), 1);
}

#[test]
fn a_link_in_a_file_that_cannot_be_read_keeps_the_old_name_working() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "Old.md", "x\n");
    put(root, "Away.md", "[[Old]]\n");
    let vault = WorkspaceVault::open_or_init(root, "Mine").unwrap();
    vault.load_notes();
    // The cloud service took the content away and left its marker.
    fs::rename(root.join("Away.md"), root.join(".Away.md.icloud")).unwrap();
    let (saved, renamed) = retitle(&vault, "Old.md", "New");
    assert_eq!(renamed.failed, ["Away.md"]);
    assert_eq!(saved.aliases, ["Old"]);

    // One that could never be read is not known to hold a link, so the old name is kept too.
    fs::remove_file(root.join(".Away.md.icloud")).unwrap();
    fs::write(root.join("Broken.md"), [0xff, 0xfe, 0x00]).unwrap();
    let (saved, _) = retitle(&vault, "New.md", "Newer");
    assert!(saved.aliases.iter().any(|a| a == "New"), "{:?}", saved.aliases);
}

#[test]
fn a_new_title_changes_only_the_header_of_a_task() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "Old.md", "x\n");
    put(root, "Tasks/Call.md", "---\r\nid: t1\r\ntitle: Call\r\nsource: Old\r\n---\r\nsource: the call with Ann, page 3\r\n");
    let vault = WorkspaceVault::open_or_init(root, "Mine").unwrap();
    retitle(&vault, "Old.md", "New");
    assert_eq!(
        text(root, "Tasks/Call.md"),
        "---\r\nid: t1\r\ntitle: Call\r\nsource: \"New\"\r\n---\r\nsource: the call with Ann, page 3\r\n"
    );
}

#[test]
fn a_new_title_is_followed_by_the_cards_of_a_canvas() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "Projects/Plan.md", "x\n");
    let canvas = "{\n\t\"nodes\":[\n\t\t{\"type\":\"file\",\"file\":\"Projects/Plan.md\"},\n\t\t{\"type\":\"text\",\"text\":\"see [[Plan]]\"},\n\t\t{\"type\":\"file\",\"file\":\"Projects/Plan.png\"}\n\t],\n\t\"edges\":[{\"label\":\"Projects/Plan.md\"}]\n}";
    put(root, "Map.canvas", canvas);
    let vault = WorkspaceVault::open_or_init(root, "Mine").unwrap();
    let (_, renamed) = retitle(&vault, "Projects/Plan.md", "Route");
    let expected = canvas.replacen("\"Projects/Plan.md\"", "\"Projects/Route.md\"", 1).replace("[[Plan]]", "[[Route]]");
    assert_eq!(text(root, "Map.canvas"), expected);
    assert_eq!(renamed.links, 2);
}

#[test]
fn only_the_letter_case_of_a_folder_at_the_top_can_change() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "Projects/Plan.md", "x\n");
    let vault = WorkspaceVault::open_or_init(dir.path(), "Mine").unwrap();
    let folders = vault.rename_folder("Projects", "projects").unwrap();
    assert!(folders.iter().any(|f| f == "projects") && !folders.iter().any(|f| f == "Projects"), "{folders:?}");
    let names: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(names.iter().any(|n| n == "projects"), "{names:?}");
    assert_eq!(note_at(&vault, "projects/Plan.md").folder, "projects");
}

#[test]
fn a_note_shows_the_pictures_it_names_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    put(&root, "Projects/Kiln/Plan.md", "![[kiln.png]]\n");
    put(&root, "Projects/Kiln/near.png", "near");
    put(&root, "Pictures/2026/kiln.PNG", "deep");
    put(&root, "Pictures/kiln.png", "high");
    put(&root, "Pictures/page.svg", "<svg/>");
    put(&root, ".obsidian/icon.png", "hidden");
    put(dir.path(), "outside.png", "outside");
    std::os::unix::fs::symlink(dir.path().join("outside.png"), root.join("Pictures/link.png")).unwrap();
    let vault = WorkspaceVault::open_or_init(&root, "Mine").unwrap();
    let id = note_at(&vault, "Projects/Kiln/Plan.md").id;
    let shown = |name: &str| vault.picture(&id, name).map(|(_, mime, content)| (mime, String::from_utf8(content).unwrap()));
    // By its name alone it is the one closest to the top, as in Obsidian.
    assert_eq!(shown("kiln.png").unwrap(), ("image/png", "high".into()));
    assert_eq!(shown("near.png").unwrap().1, "near");
    assert_eq!(shown("2026/kiln.png").unwrap().1, "deep");
    assert_eq!(shown("../../Pictures/2026/kiln.png").unwrap().1, "deep");
    for name in ["", "../../../outside.png", "/outside.png", "link.png", ".obsidian/icon.png", "icon.png", "page.svg", "Plan.md", "iln.png"] {
        assert!(shown(name).is_err(), "{name}");
    }
}
