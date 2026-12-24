//! The power goes out at every step of a lock, an unlock, a change of a locked note and the
//! deletion of an attachment.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use crate::format::power;
use crate::{LockedEdit, NoteEdit, WorkspaceVault};

const PASS: &str = "a long passphrase";
/// The title, a tag, two attachment names, their content and the text.
const WORDS: [&str; 7] = ["quinceplum", "hushtag", "wombatname", "platypusname", "ropeword", "sailword", "bodyword"];

fn walk(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        match entry.path() {
            path if path.is_dir() => found.extend(walk(&path)),
            path => found.push(path),
        }
    }
    found
}

/// Two attachments, one of them deleted, a tag, and temporary files that are not Mercury's.
fn fixture(dir: &Path) -> (WorkspaceVault, String, Vec<PathBuf>) {
    let vault = WorkspaceVault::open_or_init(dir, "Test").unwrap();
    let edit = NoteEdit { title: Some("Quinceplum plan".into()), body: Some("The bodyword.".into()), tags: Some(vec!["hushtag".into()]), ..NoteEdit::default() };
    let id = vault.save_note(edit).unwrap().id;
    vault.add_note_attachment(&id, "wombatname.txt", "text/plain", b"ropeword").unwrap();
    let gone = vault.add_note_attachment(&id, "platypusname.txt", "text/plain", b"sailword").unwrap().1.id;
    vault.delete_attachment(&id, &gone).unwrap();
    let foreign: Vec<PathBuf> = ["Notes/.sync.tmp".to_string(), format!("Attachments/{id}/.another.program.tmp")].iter().map(|rel| vault.root().join(rel)).collect();
    foreign.iter().for_each(|path| fs::write(path, "not mine").unwrap());
    (vault, id, foreign)
}

/// Not the note every new vault starts with.
fn ours_note(note: &crate::NoteItem) -> bool {
    note.locked || note.title.starts_with("Quinceplum")
}

/// Stops `run` after every step in turn, starts again and checks what is on the disk.
fn cut_everywhere(name: &str, locked_first: bool, run: impl Fn(&WorkspaceVault, &str), check: impl Fn(&WorkspaceVault, &str, usize)) {
    for steps in 0.. {
        let dir = tempfile::tempdir().unwrap();
        let (vault, id, foreign) = fixture(dir.path());
        if locked_first {
            vault.lock_note(&id, PASS).unwrap();
        }
        power::cut_after(steps);
        let finished = catch_unwind(AssertUnwindSafe(|| run(&vault, &id))).is_ok();
        power::cut_after(usize::MAX);
        vault.restart();
        drop(vault);
        let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
        let at = format!("{name}, step {steps}");
        for path in &foreign {
            assert_eq!(fs::read_to_string(path).ok().as_deref(), Some("not mine"), "{at}: {}", path.display());
        }
        let ours = |path: &PathBuf| !foreign.contains(path);
        let state: Vec<PathBuf> = walk(vault.state_dir());
        let records: Vec<&PathBuf> = state.iter().filter(|p| p.to_string_lossy().contains("locking-")).collect();
        assert!(records.is_empty(), "{at}: {records:?}");

        let notes: Vec<_> = vault.load_notes().into_iter().filter(ours_note).collect();
        assert_eq!(notes.len(), 1, "{at}");
        check(&vault, &notes[0].id, steps);
        if finished {
            assert!(steps > 2, "{name} has no steps");
            return;
        }
        // No readable word of a locked note, unless the warning names the file.
        let note = vault.load_notes().into_iter().find(ours_note).unwrap();
        if note.locked {
            let warned: String = vault.unfinished_locks().into_iter().map(|p| p.reason).collect();
            for path in walk(vault.root()).into_iter().chain(walk(vault.state_dir())).filter(ours) {
                let rel = path.strip_prefix(vault.root()).unwrap_or(&path).to_string_lossy().into_owned();
                let text = format!("{rel}\n{}", String::from_utf8_lossy(&fs::read(&path).unwrap_or_default())).to_lowercase();
                for word in WORDS {
                    assert!(!text.contains(word) || warned.contains(&rel), "{at}: {word} in {rel}, warned: {warned}");
                }
            }
        }
        // A change of a locked note is one write, so what it leaves behind holds only ciphertext.
        if name == "lock" || name == "unlock" {
            let left: Vec<PathBuf> = walk(vault.root()).into_iter().filter(|p| ours(p) && p.extension().is_some_and(|e| e == "tmp")).collect();
            assert!(left.is_empty(), "{at}: {left:?}");
        }
    }
}

/// The text and both attachments are all still there.
fn nothing_lost(vault: &WorkspaceVault, id: &str, at: usize, body: &[&str]) {
    let note = vault.unlock_note(id, PASS, true).unwrap_or_else(|e| panic!("step {at}: {e}"));
    assert!(body.contains(&note.body.trim()), "step {at}: {}", note.body);
    assert!(note.title.starts_with("Quinceplum") && note.tags.contains(&"hushtag".to_string()), "step {at}: {}", note.title);
    for item in vault.list_trash() {
        // One whose file was not moved yet is still on its note.
        let _ = vault.restore(&item.id);
    }
    let note = vault.note(&note.id).unwrap();
    let found: BTreeSet<Vec<u8>> = note.attachments.iter().filter_map(|f| vault.read_attachment(&note.id, &f.id, None).ok()).map(|f| f.1).collect();
    assert_eq!(found, BTreeSet::from([b"ropeword".to_vec(), b"sailword".to_vec()]), "step {at}: {:?}", note.attachments);
}

#[test]
fn a_lock_cut_short_anywhere_loses_nothing_and_leaves_nothing_readable_unsaid() {
    cut_everywhere("lock", false, |vault, id| drop(vault.lock_note(id, PASS).unwrap()), |vault, id, at| {
        // The check below unlocks a copy of the state, so the disk is looked at first.
        let note = vault.note(id).unwrap();
        if note.locked {
            assert_eq!(vault.lock_warning(id), None, "step {at}");
        } else {
            let sealed: Vec<PathBuf> = walk(vault.root()).into_iter().filter(|p| p.extension().is_some_and(|e| e == "locked" || e == "sealed")).collect();
            assert!(sealed.is_empty(), "step {at}: {sealed:?}");
        }
        if !note.locked {
            vault.lock_note(id, PASS).unwrap_or_else(|e| panic!("step {at}: {e}"));
        }
        let copy = copy_of(vault);
        nothing_lost(&copy.1, id, at, &["The bodyword."]);
    });
}

#[test]
fn a_crash_during_an_unlock_is_cleaned_up_or_finished_at_the_next_start() {
    cut_everywhere("unlock", true, |vault, id| drop(vault.unlock_note(id, PASS, true).unwrap()), |vault, id, at| {
        let copy = copy_of(vault);
        nothing_lost(&copy.1, id, at, &["The bodyword."]);
        assert!(vault.unfinished_locks().is_empty(), "step {at}: {:?}", vault.unfinished_locks());
    });
}

#[test]
fn a_change_of_a_locked_note_cut_short_anywhere_keeps_the_old_or_the_new_text() {
    let change = |vault: &WorkspaceVault, id: &str| {
        let edit = LockedEdit { title: "Quinceplum plan two".into(), body: "The new bodyword.".into(), tags: vec!["hushtag".into()], version: Some(vault.note(id).unwrap().version) };
        vault.save_locked(id, PASS, edit).unwrap();
    };
    cut_everywhere("edit", true, change, |vault, id, at| {
        let copy = copy_of(vault);
        nothing_lost(&copy.1, id, at, &["The bodyword.", "The new bodyword."]);
    });
}

#[test]
fn deleting_an_attachment_cut_short_anywhere_leaves_it_on_the_note_or_in_the_trash() {
    let delete = |vault: &WorkspaceVault, id: &str| {
        let file = vault.note(id).unwrap().attachments.remove(0).id;
        vault.delete_attachment(id, &file).unwrap();
    };
    cut_everywhere("delete", false, delete, |vault, id, at| {
        let note = vault.note(id).unwrap();
        // Never a file that is on no note and not in the trash, where a later lock would miss it.
        let named: Vec<PathBuf> = note.attachments.iter().map(|f| vault.root().join(&f.path)).collect();
        for path in walk(&vault.root().join("Attachments")) {
            assert!(named.contains(&path) || path.extension().is_some_and(|e| e == "tmp"), "step {at}: {}", path.display());
        }
        let copy = copy_of(vault);
        nothing_lost(&copy.1, id, at, &["The bodyword."]);
    });
    cut_everywhere("delete", true, delete, |vault, id, at| {
        let copy = copy_of(vault);
        nothing_lost(&copy.1, id, at, &["The bodyword."]);
    });
}

/// The vault as it is, to look into without changing what the checks see.
fn copy_of(vault: &WorkspaceVault) -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let mut made: HashMap<PathBuf, ()> = HashMap::new();
    for path in walk(vault.root()) {
        let to = dir.path().join(path.strip_prefix(vault.root()).unwrap());
        if made.insert(to.parent().unwrap().to_path_buf(), ()).is_none() {
            fs::create_dir_all(to.parent().unwrap()).unwrap();
        }
        fs::copy(&path, to).unwrap();
    }
    // A copy of a folder gets an identity of its own before it is opened.
    crate::state::settle_twin(dir.path(), true).unwrap();
    let copy = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
    (dir, copy)
}
