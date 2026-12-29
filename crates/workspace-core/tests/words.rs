//! The words of attached files: read once, kept for programs that cannot read them, and gone with a
//! lock. A test program is the whole process, so no test here may rely on a reader being absent.

use std::sync::Mutex;

use workspace_core::{NoteEdit, WorkspaceVault, words};

static LOOKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn eye(data: &[u8], _pdf: bool) -> Option<String> {
    let text = String::from_utf8_lossy(data).into_owned();
    let seen = text.split_once("SEEN:").map(|(_, seen)| seen.to_string())?;
    LOOKED.lock().unwrap().push(seen.clone());
    Some(seen)
}

fn looked(word: &str) -> usize {
    LOOKED.lock().unwrap().iter().filter(|seen| *seen == word).count()
}

fn vault() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    (dir, vault)
}

fn with_file(vault: &WorkspaceVault, title: &str, name: &str, data: &[u8]) -> String {
    let edit = NoteEdit { title: Some(title.into()), body: Some("see file".into()), ..Default::default() };
    let note = vault.save_note(edit).unwrap();
    vault.add_note_attachment(&note.id, name, "application/octet-stream", data).unwrap();
    note.id
}

fn found(vault: &WorkspaceVault, word: &str) -> usize {
    vault.search(word, 10).len()
}

fn change(vault: &WorkspaceVault, id: &str, body: &str, title: Option<&str>) {
    let note = vault.note(id).unwrap();
    let edit = NoteEdit { id: Some(note.id), body: Some(body.into()), title: title.map(Into::into), version: Some(note.version), ..Default::default() };
    vault.save_note(edit).unwrap();
}

#[test]
fn a_save_does_not_read_an_unchanged_file_again() {
    words::set_eye(eye);
    let (_dir, vault) = vault();
    vault.sync_index().unwrap();
    let id = with_file(&vault, "Scan", "scan.png", b"SEEN:capstan");
    vault.sync_index().unwrap();
    assert_eq!((looked("capstan"), found(&vault, "capstan")), (1, 1));
    change(&vault, &id, "typed some more", None);
    change(&vault, &id, "typed some more again", Some("Scan renamed"));
    vault.sync_index().unwrap();
    assert_eq!((looked("capstan"), found(&vault, "capstan")), (1, 1));
}

/// Run by the test below in a process of its own, which lends no reader.
#[test]
#[ignore]
fn another_program() {
    let Some(root) = std::env::var_os("WORDS_TEST_VAULT") else { return };
    let vault = WorkspaceVault::open_or_init(root, "Test").unwrap();
    for note in vault.load_notes() {
        change(&vault, &note.id, "changed by a program that cannot see", None);
    }
    vault.sync_index().unwrap();
}

#[test]
fn a_program_without_a_reader_keeps_the_words() {
    words::set_eye(eye);
    let (_dir, vault) = vault();
    vault.sync_index().unwrap();
    with_file(&vault, "Sign", "sign.png", b"SEEN:fairlead");
    vault.sync_index().unwrap();
    let other = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "another_program", "--ignored"])
        .env("WORDS_TEST_VAULT", vault.root())
        .status()
        .unwrap();
    assert!(other.success());
    assert_eq!(found(&vault, "fairlead"), 1);
    vault.sync_index().unwrap();
    assert_eq!((looked("fairlead"), found(&vault, "fairlead")), (1, 1));
}

#[test]
fn office_words_arrive_once_a_reader_is_there() {
    let (_dir, vault) = vault();
    with_file(&vault, "Manifest", "crates.docx", b"gunwale");
    vault.sync_index().unwrap();
    assert_eq!(found(&vault, "gunwale"), 0);
    words::set_office(|data, _| String::from_utf8(data.to_vec()).map_err(|_| workspace_core::reading::Why::Damaged));
    vault.sync_index().unwrap();
    assert_eq!(found(&vault, "gunwale"), 1);
}

#[test]
fn the_words_of_a_locked_notes_file_leave_the_index_files() {
    words::set_eye(eye);
    let (_dir, vault) = vault();
    vault.sync_index().unwrap();
    let id = with_file(&vault, "Shut", "shut.png", b"SEEN:binnacle");
    vault.sync_index().unwrap();
    let kept = || {
        let read = |end: &str| std::fs::read(vault.state_dir().join(format!("search.db{end}"))).unwrap_or_default();
        String::from_utf8_lossy(&[read(""), read("-wal")].concat()).to_lowercase()
    };
    assert!(kept().contains("binnacle"));
    vault.lock_note(&id, "a long passphrase for tests").unwrap();
    vault.sync_index().unwrap();
    assert!(!kept().contains("binnacl"));
}

#[test]
fn an_update_of_mercury_reads_again_only_what_could_not_be_read() {
    words::set_eye(eye);
    let (_dir, vault) = vault();
    vault.sync_index().unwrap();
    with_file(&vault, "Photo", "photo.png", b"SEEN:halyard");
    with_file(&vault, "Broken", "broken.pdf", b"%PDF-1.5 cut off here");
    vault.sync_index().unwrap();
    assert_eq!(looked("halyard"), 1);

    // As the index is found after an update: what names this version names an older one.
    let version = env!("CARGO_PKG_VERSION");
    let index = rusqlite::Connection::open(vault.state_dir().join("search.db")).unwrap();
    index.execute("UPDATE attached SET stamp = replace(stamp, ?1, '0.0.0 ')", [format!("{version} ")]).unwrap();
    index.execute("UPDATE docs SET version = 'older'", []).unwrap();
    vault.sync_index().unwrap();

    assert_eq!((looked("halyard"), found(&vault, "halyard")), (1, 1), "words read before are kept");
    let old: i64 = index.query_row("SELECT count(*) FROM attached WHERE stamp LIKE '0.0.0 %'", [], |r| r.get(0)).unwrap();
    assert_eq!(old, 0, "the file that could not be read is tried again");
}

#[test]
fn nothing_is_said_against_a_pdf_that_the_mac_can_still_read() {
    words::set_eye(eye);
    assert_eq!(words::problem(b"SEEN:sextant", "odd.pdf"), None);
    let why = words::problem(b"nothing to see", "odd.pdf");
    assert!(why.is_some_and(|why| why.contains("damaged")), "{why:?}");
}
