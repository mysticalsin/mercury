//! Saving one approved new file into a connected folder.

use crate::jobs_base;

use std::fs;
use std::io::Read;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use crew_core::{Config, Entry, folder_io, folder_sync, now};
use jobs_base::{Crew, rev, status};
use serde_json::{Value, json};

struct Saving {
    crew: Crew,
    _disk: tempfile::TempDir,
    root: PathBuf,
    folder: Entry,
}

impl std::ops::Deref for Saving {
    type Target = Crew;
    fn deref(&self) -> &Crew {
        &self.crew
    }
}

fn setup_with(enabled: bool) -> Saving {
    let disk = tempfile::tempdir().unwrap();
    let root = disk.path().join("out");
    fs::create_dir(&root).unwrap();
    let mut config = Config::default();
    config.folders.insert("Board".into(), root.clone());
    if enabled {
        config.save_folders.push("Board".into());
    }
    config.user = jobs_base::OWNER.into();
    let crew = Crew::with(config);
    let data = json!({"name": "Board", "binding": folder_io::binding(&root).unwrap(), "rules": {"/": true}});
    let folder = crew.entry(crew.act("folder.connect", data));
    Saving { crew, _disk: disk, root, folder }
}

fn setup() -> Saving {
    setup_with(true)
}

impl Saving {
    fn ask(&self, prompt: &str) -> Entry {
        let job = self.send(prompt);
        self.settle(&job)
    }

    fn asked_to_save(&self, name: &str, text: &str) -> Entry {
        let job = self.ask(&format!("/save Board | {name} | {text}"));
        assert_eq!((job.text("status"), job.text("wait")), ("waiting", "approval"), "{}", job.text("result"));
        job
    }

    fn approved(&self, job: &Entry) -> Entry {
        self.respond(job, "approve", json!({})).unwrap();
        self.settle(job)
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.root.join(name)).unwrap()
    }

    fn entries(&self) -> usize {
        fs::read_dir(&self.root).unwrap().count()
    }
}

#[test]
fn a_new_file_is_only_created_after_an_answer_an_edit_and_an_approval() {
    let f = setup();
    let job = f.ask("/save Board | notes.txt");
    assert_eq!((job.text("wait"), job.text("question")), ("question", "What text should the new file contain?"));
    assert!(!job.has("folderTarget"));
    f.respond(&job, "answer", json!({"text": "First draft"})).unwrap();
    let job = f.settle(&job);
    assert_eq!(job.text("question"), "Create notes.txt in Board?");
    assert_eq!(job.get("proposal")["text"], "First draft");
    assert_eq!(f.entries(), 0);
    let other = json!({"name": "other.txt", "text": "x"});
    assert_eq!(status(f.respond(&job, "edit", other)), 422);
    f.respond(&job, "edit", json!({"name": "notes.txt", "text": "Final words"})).unwrap();
    let job = f.get(&job);
    assert_eq!(job.text("question"), "Create notes.txt in Board?");
    let done = f.approved(&job);
    assert_eq!(done.text("status"), "completed", "{}", done.text("result"));
    assert_eq!(done.text("result"), "Created notes.txt in Board. The next sync checks it for review.");
    assert_eq!(f.read("notes.txt"), "Final words");
    assert_eq!(f.entries(), 1);
}

#[test]
fn denying_leaves_nothing_and_just_do_it_still_asks() {
    let f = setup();
    f.change(&f.lead, json!({"permission": "Just do it"}));
    let job = f.asked_to_save("notes.txt", "Hello");
    f.respond(&job, "deny", json!({})).unwrap();
    assert_eq!(f.get(&job).text("status"), "denied");
    assert_eq!(f.entries(), 0);
}

#[test]
fn the_receipt_links_the_synced_copy_to_its_job_and_it_waits_for_review() {
    let f = setup();
    let job = f.approved(&f.asked_to_save("notes.txt", "Hello board"));
    assert_eq!(job.get("fileResult")["bytes"], 11);
    let folder = f.get(&f.folder);
    assert_eq!(folder.items("saved")[0]["path"], "notes.txt");
    assert!(folder_sync::step(&f.store, now()).unwrap());
    let file = f.items("artifact").remove(0);
    assert_eq!((file.text("job"), file.text("maker")), (job.id.as_str(), f.lead.id.as_str()));
    assert_eq!(f.get(&job).text("output"), file.id);
    assert_eq!(f.items("knowledge")[0].text("state"), "pending");
}

#[test]
fn names_that_leave_the_folder_or_hide_are_refused_and_nothing_is_overwritten() {
    let f = setup();
    for name in [
        "../else.txt",
        "/tmp/else.md",
        "folder/test.txt",
        "test.exe",
        ".hidden.md",
        "auth-token.txt",
        "bad:name.txt",
        "test.log",
    ] {
        let job = f.ask(&format!("/save Board | {name} | text"));
        assert_eq!(job.text("status"), "failed", "{name}");
    }
    assert_eq!(f.entries(), 0);
    let outside = f.root.parent().unwrap().join("outside.txt");
    fs::write(&outside, "keep").unwrap();
    symlink(&outside, f.root.join("link.txt")).unwrap();
    fs::write(f.root.join("taken.txt"), "mine").unwrap();
    for name in ["link.txt", "taken.txt"] {
        let done = f.approved(&f.asked_to_save(name, "replacement"));
        assert_eq!(done.text("result"), "A file with this name already exists. It was not overwritten.", "{name}");
        assert!(!done.has("unconfirmed"));
    }
    assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");
    assert_eq!(f.read("taken.txt"), "mine");
    assert_eq!(f.entries(), 2);
}

#[test]
fn saving_needs_the_operator_switch_a_selected_file_and_a_private_request() {
    let off = setup_with(false);
    let job = off.ask("/save Board | notes.txt | text");
    assert!(job.text("result").contains("local operator"), "{}", job.text("result"));

    let f = setup();
    let chosen = json!({"rules": {"only.txt": true}});
    f.act("folder.choose", rev(&f.folder, chosen)).unwrap();
    assert!(f.ask("/save Board | notes.txt | text").text("result").starts_with("Select this file"));
    assert!(f.ask("/save Elsewhere | only.txt | text").text("result").starts_with("Choose a connected folder"));
    f.change(&f.lead, json!({"tools": ["Brain"]}));
    assert!(f.ask("/save Board | only.txt | text").text("result").contains("Artifacts"));
    assert!(f.ask("/help").text("result").contains("/save"));
    let (shared, _) = f.hire("Scribe", json!({"shared": true}));
    let (_, thread) = f.room(&[&shared]);
    let job = f.send_with("/save Board | only.txt | text", json!({"thread": thread.id}));
    assert!(f.settle(&job).text("result").starts_with("Use your own private agent"));
    assert_eq!(f.entries(), 0);
}

#[test]
fn permissions_and_the_folder_are_checked_again_when_approved_and_when_written() {
    let f = setup();
    let job = f.asked_to_save("notes.txt", "text");
    let paused = json!({"mode": "pause"});
    f.act("folder.control", rev(&f.get(&f.folder), paused)).unwrap();
    assert_eq!(status(f.respond(&job, "approve", json!({}))), 409);
    f.act("folder.control", rev(&f.get(&f.folder), json!({"mode": "resume"}))).unwrap();
    assert_eq!(status(f.respond(&job, "approve", json!({}))), 409);

    let job = f.asked_to_save("later.txt", "text");
    f.respond(&job, "approve", json!({})).unwrap();
    f.change(&f.lead, json!({"tools": []}));
    assert_eq!(f.settle(&job).text("status"), "failed");

    f.change(&f.lead, json!({"tools": ["Artifacts"]}));
    let job = f.asked_to_save("moved.txt", "text");
    f.respond(&job, "approve", json!({})).unwrap();
    fs::rename(&f.root, f.root.with_extension("old")).unwrap();
    fs::create_dir(&f.root).unwrap();
    let done = f.settle(&job);
    assert_eq!(done.text("result"), folder_io::UNAVAILABLE);
    assert_eq!(f.entries(), 0);
}

#[test]
fn word_pdf_and_text_files_are_written_complete() {
    let f = setup();
    for name in ["plan.docx", "plan.pdf", "plan.md"] {
        let done = f.approved(&f.asked_to_save(name, "Budget review"));
        assert_eq!(done.text("status"), "completed", "{}", done.text("result"));
    }
    let mut head = [0; 4];
    fs::File::open(f.root.join("plan.pdf")).unwrap().read_exact(&mut head).unwrap();
    assert_eq!(&head, b"%PDF");
    fs::File::open(f.root.join("plan.docx")).unwrap().read_exact(&mut head).unwrap();
    assert_eq!(&head[..2], b"PK");
    assert_eq!(f.read("plan.md"), "Budget review");
    let done = f.approved(&f.asked_to_save("symbols.pdf", "Snow \u{2603}"));
    let why = done.text("result");
    assert!(why.contains("\u{2603}") && why.contains("Word"), "{why}");
    assert_eq!(f.entries(), 3);
}

#[test]
fn a_document_saved_to_a_folder_reads_as_a_document() {
    let f = setup();
    let done = f.approved(&f.asked_to_save("report.docx", "# Report\n\n**Budget** review"));
    assert_eq!(done.text("status"), "completed", "{}", done.text("result"));
    let data = fs::read(f.root.join("report.docx")).unwrap();
    let text = crew_core::extract::inspect("report.docx", &data, crew_core::extract::Purpose::Library).unwrap().text;
    assert!(text.contains("Budget review") && !text.contains('#') && !text.contains("**"), "{text}");
}

#[test]
fn a_restart_during_the_write_is_never_replayed() {
    let mut f = setup();
    let job = f.asked_to_save("once.txt", "only once");
    f.respond(&job, "approve", json!({})).unwrap();
    f.tick();
    f.tick();
    assert!(f.get(&job).has("writing"));
    f.crew.restart();
    let done = f.settle(&job);
    assert_eq!((done.text("status"), done.text("decision")), ("failed", "unconfirmed"));
    assert!(done.has("unconfirmed") && done.text("result").starts_with("The app stopped"));
    let retry = f.act("job.retry", json!({"id": done.id}));
    assert_eq!(status(retry), 422);
    // A real restart ends the writer. Here it goes on, and for a moment its file has two names.
    let once = (0..200).any(|_| f.entries() <= 1 || {
        std::thread::sleep(std::time::Duration::from_millis(25));
        false
    });
    assert!(once);
}

#[test]
fn stopping_during_the_write_cannot_be_retried() {
    let f = setup();
    let job = f.asked_to_save("once.txt", "only once");
    f.respond(&job, "approve", json!({})).unwrap();
    f.tick();
    f.tick();
    let running = f.get(&job);
    let stopped: Value = f.act("job.stop", rev(&running, json!({}))).unwrap();
    assert_eq!(stopped["unconfirmed"], true);
    assert!(stopped["result"].as_str().unwrap().contains("may already have been created"));
}
