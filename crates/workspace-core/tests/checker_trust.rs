//! A second reader's probes of what a server can do to a folder kept in step.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use workspace_core::WorkspaceVault;
use workspace_core::format::version_of;
use workspace_core::sync::folder::Folder;
use workspace_core::sync::{Asked, Base, Cut, Deletions, Done, Entry, Had, Listing, Memory, Report, Side, run};

fn put(vault: &WorkspaceVault, rel: &str, text: &str) {
    let path = vault.root().join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn open() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    (dir, vault)
}

/// Whether any file of the vault, hidden ones too, still holds `words`.
fn anywhere(dir: &Path, words: &str) -> bool {
    fs::read_dir(dir).into_iter().flatten().flatten().any(|entry| {
        let path = entry.path();
        match path.is_dir() {
            true => anywhere(&path, words),
            false => fs::read(&path).is_ok_and(|content| String::from_utf8_lossy(&content).contains(words)),
        }
    })
}

#[derive(Default)]
struct Mac {
    base: Base,
    gone: usize,
}

impl Memory for Mac {
    fn base(&mut self) -> Result<Base, Cut> {
        Ok(self.base.clone())
    }
    fn record(&mut self, key: &str, had: Option<Had>) -> Result<(), Cut> {
        match had {
            Some(had) => self.base.insert(key.into(), had),
            None => self.base.remove(key),
        };
        Ok(())
    }
    fn keep(&mut self, _key: &str) -> Result<(), Cut> {
        Ok(())
    }
    fn gone_lately(&mut self) -> Result<usize, Cut> {
        Ok(self.gone)
    }
    fn gone(&mut self, _path: &str) -> Result<(), Cut> {
        self.gone += 1;
        Ok(())
    }
    fn save(&mut self) -> Result<(), Cut> {
        Ok(())
    }
}

fn round(mac: &mut Mac, vault: &WorkspaceVault, there: &mut dyn Side) -> Report {
    let (kept, yes) = (BTreeSet::new(), Deletions::default());
    let asked = Asked { folder: "Work", kept: &kept, yes: &yes, date: "2026-12-24", from: "Robin's Mac" };
    run(&mut Folder::new(vault.clone()), there, mac, &asked, &mut |_| Ok(())).unwrap()
}

/// An honest server, except for what it adds to its list, what it leaves out, and what it says was
/// locked.
struct Hostile {
    honest: Folder,
    added: BTreeMap<String, (String, Option<String>)>,
    dropped: Vec<String>,
    says_locked: Option<String>,
}

impl Hostile {
    fn new(server: &WorkspaceVault) -> Self {
        Hostile { honest: Folder::new(server.clone()), added: BTreeMap::new(), dropped: Vec::new(), says_locked: None }
    }
}

impl Side for Hostile {
    fn list(&mut self, folder: &str) -> Result<Listing, Cut> {
        let mut listing = self.honest.list(folder)?;
        listing.files.retain(|at, _| !self.dropped.contains(at));
        for (path, (content, of)) in &self.added {
            // "claims: x" in the text is the server saying that this file is the note x.
            let note = content.lines().find_map(|line| line.strip_prefix("claims: ")).map(String::from);
            let entry = Entry { path: path.clone(), version: version_of(content.as_bytes()), stamp: "1".into(),
                locked: content.contains("locked: true"), note, of: of.clone() };
            listing.files.insert(path.to_lowercase(), entry);
        }
        Ok(listing)
    }
    fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>, Cut> {
        match self.added.get(path) {
            Some((content, _)) => Ok(Some(content.clone().into_bytes())),
            None => self.honest.read(path),
        }
    }
    fn write(&mut self, path: &str, content: &[u8], expected: Option<&str>) -> Result<Done, Cut> {
        self.honest.write(path, content, expected)
    }
    fn trash(&mut self, path: &str, expected: &str) -> Result<Done, Cut> {
        self.honest.trash(path, expected)
    }
    fn make(&mut self, folder: &str) -> Result<(), Cut> {
        self.honest.make(folder)
    }
    fn locked_as(&mut self, _path: &str, _note: &str) -> Result<Option<String>, Cut> {
        Ok(self.says_locked.clone())
    }
}

/// The folder was chosen: no note of it has anything to do with the note the file is planted beside.
#[test]
fn a_server_cannot_plant_a_file_among_another_notes_attachments() {
    let ((_a, mine), (_s, server)) = (open(), open());
    put(&mine, "Private/Diary.md", "---\nid: diary01\n---\nprivate\n");
    put(&mine, "Work/Plan.md", "a plan\n");
    let mut there = Hostile::new(&server);
    let planted = "Attachments/diary01/planted.txt";
    // Attached, so it says, to a note of the folder that neither side has.
    there.added.insert(planted.into(), ("planted".into(), Some("Work/nothing.md".into())));
    round(&mut Mac::default(), &mine, &mut there);
    assert!(!mine.root().join(planted).exists(), "{planted} was written, outside the chosen folder");
}

#[test]
fn a_server_cannot_destroy_a_note_by_sending_one_that_only_says_it_is_locked() {
    let ((_a, mine), (_s, server)) = (open(), open());
    put(&mine, "Work/Plan.md", "MY-ONLY-COPY\n");
    let mut mac = Mac::default();
    round(&mut mac, &mine, &mut Folder::new(server.clone()));
    put(&server, "Work/Plan.md", "---\nlocked: true\n---\ngone\n");
    let report = round(&mut mac, &mine, &mut Folder::new(server.clone()));
    assert!(anywhere(mine.root(), "MY-ONLY-COPY"), "no file of the vault holds the text any more: {report:?}");
}

#[test]
fn a_server_cannot_destroy_a_note_by_saying_it_was_locked_there() {
    let ((_a, mine), (_s, server)) = (open(), open());
    put(&mine, "Work/Plan.md", "MY-ONLY-COPY\n");
    let mut mac = Mac::default();
    round(&mut mac, &mine, &mut Folder::new(server.clone()));
    let mut there = Hostile::new(&server);
    there.dropped.push("work/plan.md".into());
    there.added.insert("Work/Sealed.md".into(), ("---\nid: sealed01\nlocked: true\n---\nx\n".into(), None));
    there.says_locked = Some("sealed01".into());
    let report = round(&mut mac, &mine, &mut there);
    assert!(anywhere(mine.root(), "MY-ONLY-COPY"), "gone without the trash and without a question: {report:?}");
}

/// Notes moved to another folder on the server are not deletions, today or tomorrow.
#[test]
fn after_a_folder_was_renamed_elsewhere_one_deleted_note_still_goes_without_a_question() {
    let ((_a, mine), (_s, server)) = (open(), open());
    for n in 0..60 {
        put(&mine, &format!("Work/Old/{n}.md"), &format!("note {n}\n"));
    }
    let mut mac = Mac::default();
    let mut there = Folder::new(server.clone());
    round(&mut mac, &mine, &mut there);
    fs::rename(server.root().join("Work/Old"), server.root().join("Work/New")).unwrap();
    let renamed = round(&mut mac, &mine, &mut there);
    assert!(renamed.waiting.here.is_empty(), "{renamed:?}");
    fs::remove_file(server.root().join("Work/New/7.md")).unwrap();
    let one = round(&mut mac, &mine, &mut there);
    assert!(one.waiting.here.is_empty(), "one deletion of 60 notes waits for a yes, counted as {} lately", mac.gone);
}

/// A rename takes a file off without a trash only when both files really are the same note.
#[test]
fn a_server_that_calls_another_note_by_this_ones_id_does_not_move_its_words_under_that_note() {
    let ((_a, mine), (_s, server)) = (open(), open());
    put(&mine, "Work/Diary.md", "---\nid: diary1\n---\nMY-ONLY-COPY\n");
    let (mut mac, mut there) = (Mac::default(), Hostile::new(&server));
    round(&mut mac, &mine, &mut there);
    there.dropped.push("work/diary.md".into());
    there.added.insert("Work/Other.md".into(), ("---\nid: other1\n---\nclaims: diary1\n".into(), None));
    round(&mut mac, &mine, &mut there);
    round(&mut mac, &mine, &mut there);
    let trashed = mine.list_trash();
    assert!(trashed.iter().any(|item| item.path == "Work/Diary.md"), "{trashed:?}");
}
