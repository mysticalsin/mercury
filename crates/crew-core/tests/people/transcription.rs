//! Text read from a picture is a suggestion. Only what a person saves goes to review. The reading
//! program here is a stand-in, so real text recognition is not covered.

use std::io::Cursor;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crew_core::extract::{Purpose, inspect};
use crew_core::library::{self, Audience};
use crew_core::transcription::{self, Request};
use crew_core::{Config, Entry, Result, brain};
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, config, denied, edit};

/// A program that records what it was given and prints `LAKE VIEW`.
pub fn reader(folder: &Path) -> PathBuf {
    let path = folder.join("reader");
    let at = folder.display();
    let script = format!(
        "#!/bin/sh\ncat > '{at}/seen.png'\nenv > '{at}/env'\necho \"$@\" > '{at}/args'\nprintf ' LAKE VIEW\\000\\n'\n"
    );
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    path
}

/// A transparent picture, wider than the reader ever receives.
pub fn picture() -> Vec<u8> {
    let image = RgbaImage::from_pixel(3000, 30, Rgba([0, 0, 0, 0]));
    let mut data = Cursor::new(Vec::new());
    image.write_to(&mut data, ImageFormat::Png).unwrap();
    data.into_inner()
}

struct Scan {
    case: Case,
    folder: tempfile::TempDir,
}

impl Scan {
    fn new(reader_at: impl FnOnce(&Path) -> PathBuf) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let program = reader_at(folder.path());
        let case = Case::with(Config { text_reader: Some(program), ..config() });
        case.join(OTHER, "member");
        Self { case, folder }
    }

    /// The pending entry, and the versions a window would pin.
    fn add(&self, scope: &str, name: &str, data: &[u8]) -> (Entry, Value) {
        let details = inspect(name, data, Purpose::Brain).unwrap();
        let entry = self.case.open(OWNER, |ctx| {
            let audience = Audience { scope: scope.into(), room: String::new(), agent: String::new() };
            let file = library::store_upload(ctx, &audience, name, data, &details, Value::Null)?;
            let new = brain::Add {
                scope: scope.into(),
                area: "Business".into(),
                kind: brain::SourceType::File,
                artifact: file.id,
                ..brain::Add::default()
            };
            brain::add(ctx, new, None)
        });
        let entry = entry.unwrap();
        let source = self.case.get(entry.text("source"));
        let file = self.case.get(source.text("artifact"));
        let pins = edit(&entry, json!({"sourceVersion": source.version, "fileVersion": file.version}));
        (entry, pins)
    }

    fn read(&self, actor: &str, pins: &Value, index: usize) -> Result<Value> {
        let mut data = pins.clone();
        data["index"] = index.into();
        let p: Request = serde_json::from_value(data).unwrap();
        let (file, raw) = self.case.open(actor, |ctx| transcription::original(ctx, p.pins()))?;
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(transcription::suggest(&self.case.store.config, file, raw, p.index()))
    }

    fn save(&self, actor: &str, pins: &Value, text: &str) -> Result<Value> {
        let mut data = pins.clone();
        data["text"] = text.into();
        self.case.try_act("brain.transcribe", actor, data)
    }
}

fn found(scan: &Scan, word: &str) -> Vec<Value> {
    scan.case.open(OWNER, |ctx| brain::search(ctx, word, &scan.case.lead.id, None, 5, true)).unwrap()
}

#[test]
fn a_gif_says_what_to_do_instead() {
    let scan = Scan::new(reader);
    let (_, pins) = scan.add("private", "scan.gif", b"GIF89a\x01\0\x01\0\0\0\0;");
    let refusal = scan.read(OWNER, &pins, 0).unwrap_err();
    assert!(refusal.message.contains("PNG or JPEG copy"), "{}", refusal.message);
}

#[test]
fn a_reading_changes_nothing_and_saved_text_waits_for_review_with_its_author() {
    let scan = Scan::new(reader);
    let (entry, pins) = scan.add("private", "Meet.png", &picture());
    let reading = scan.read(OWNER, &pins, 0).unwrap();
    assert_eq!((reading["text"].as_str(), reading["count"].as_i64()), (Some("LAKE VIEW"), Some(1)));
    assert_eq!((&reading["animated"], &reading["clipped"]), (&json!(false), &json!(false)));
    let seen = image::open(scan.folder.path().join("seen.png")).unwrap().into_rgb8();
    assert_eq!((seen.width(), seen.height()), (2400, 24));
    assert_eq!(seen.get_pixel(0, 0).0, [255, 255, 255], "transparency is read on white");
    let args = std::fs::read_to_string(scan.folder.path().join("args")).unwrap();
    assert_eq!(args.trim(), "stdin stdout -l eng --psm 6");
    let settings = std::fs::read_to_string(scan.folder.path().join("env")).unwrap();
    assert!(settings.contains("OMP_THREAD_LIMIT=1") && std::env::var("CARGO_MANIFEST_DIR").is_ok());
    assert!(!settings.contains("CARGO_"), "{settings}");
    assert_eq!(denied(422, scan.read(OWNER, &pins, 1)), "Choose the first image.");
    assert_eq!(scan.case.get(&entry.id).text("text"), "");
    denied(404, scan.read(OTHER, &pins, 0));

    let saved = scan.save(OWNER, &pins, "Page 2\nLAKE VIEW\nCorrected location").unwrap();
    assert_eq!((saved["state"].as_str(), saved["inferred"].as_bool()), (Some("pending"), Some(true)));
    assert!(found(&scan, "LAKE").is_empty());
    let source = scan.case.get(saved["source"].as_str().unwrap());
    assert_eq!((source.text("transcriber"), source.text("original")), (OWNER, saved["text"].as_str().unwrap()));
    let file = scan.case.get(source.text("artifact"));
    assert_eq!(file.text("text"), "");
    assert_eq!(scan.case.open(OWNER, |ctx| library::content(ctx, &file.id)).unwrap(), picture());
    let entry = scan.case.get(&entry.id);
    scan.case.act("brain.review", edit(&entry, json!({"decision": "approved"})));
    assert_eq!(found(&scan, "Corrected")[0]["id"], entry.id.as_str());
    denied(409, scan.save(OWNER, &pins, "Replacement"));
}

#[test]
fn members_cannot_read_or_add_text_and_a_withdrawn_source_stops_both() {
    let scan = Scan::new(reader);
    let (entry, mut pins) = scan.add("workspace", "Meet.png", &picture());
    denied(403, scan.read(OTHER, &pins, 0));
    denied(403, scan.save(OTHER, &pins, "Inject text"));
    let source = scan.case.get(entry.text("source"));
    scan.case.act("source.toggle", edit(&source, json!({"enabled": false})));
    denied(409, scan.read(OWNER, &pins, 0));
    denied(409, scan.save(OWNER, &pins, "Updated"));
    pins["sourceVersion"] = (source.version + 1).into();
    assert_eq!(denied(422, scan.read(OWNER, &pins, 0)), "Choose an enabled, unread file in To review.");
}

#[test]
fn without_a_reader_text_can_be_typed_and_a_renamed_file_must_be_reopened() {
    let scan = Scan::new(|folder| folder.join("not-installed"));
    let (entry, mut pins) = scan.add("private", "Meet.png", &picture());
    assert_eq!(
        denied(503, scan.read(OWNER, &pins, 0)),
        "No local text reader is available. Add a description manually."
    );
    denied(422, scan.read(OWNER, &pins, 1));
    let file = scan.case.get(scan.case.get(entry.text("source")).text("artifact"));
    let renamed = scan.case.act("artifact.edit", edit(&file, json!({"name": "Logo"})));
    denied(409, scan.read(OWNER, &pins, 0));
    denied(409, scan.save(OWNER, &pins, "Typed"));
    pins["fileVersion"] = renamed["version"].clone();
    denied(422, scan.save(OWNER, &pins, "   "));
    denied(422, scan.save(OWNER, &pins, "a\u{0}b"));
    assert_eq!(scan.save(OWNER, &pins, "Typed").unwrap()["text"], "Typed");
}

#[test]
fn a_damaged_picture_and_a_pdf_are_refused_without_starting_the_reader() {
    let scan = Scan::new(reader);
    let (entry, pins) = scan.add("private", "Meet.png", &picture());
    let file = scan.case.get(scan.case.get(entry.text("source")).text("artifact"));
    let sql = "UPDATE binaries SET content=x'89504e470d0a1a0a00' WHERE entry=?";
    scan.case.store.write(|db| Ok(db.execute(sql, [&file.id])?)).unwrap();
    assert_eq!(denied(422, scan.read(OWNER, &pins, 0)), "This image could not be read. Add a description manually.");
    let (_, pins) = scan.add("private", "Map.pdf", b"%PDF-1.4 not really a map");
    assert_eq!(denied(503, scan.read(OWNER, &pins, 0)), "PDF rendering is unavailable on this computer.");
    assert!(!scan.folder.path().join("seen.png").exists());
}
