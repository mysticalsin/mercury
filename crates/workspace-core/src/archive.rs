//! Export to a zip file and import from one. The archive holds every file of the folder, so it
//! also opens in Rain Enterprise and in any text editor.

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::defense::scrub_secrets;
use crate::files::{Problem, ReadError, Reader, list};
use crate::format::{FormatError, NoteItem, atomic_create, fm_str, safe_join, split_frontmatter};
use crate::places;
use crate::transcript;
use crate::vault::{WorkspaceVault, parse_note};

/// The choices a person made about their folder. They travel with it, and an import only ever adds
/// to them. Settings, tokens and rules never travel: an archive must never change them.
const CHOICES: [&str; 3] = [".rain/closed.json", ".rain/smart_folders.json", ".rain/folders.json"];
/// What an export says about itself, which an import leaves alone.
const LEFT_OUT: &str = "What is not in this export.txt";
const UNREADABLE: &str = "Not exported.txt";
const STAYS: &str = "An export of the vault holds every file of the folder, your smart folders and which folders and notes \
are closed to agents.\n\nNot in it: settings, API keys and connected apps, the Trash, earlier versions of notes, the list of who \
read what, hidden files, and your agents with their chats and Brain. A full backup, under Settings, keeps those.\n";
/// Mercury's own folders, where a header may say which folder a note is in.
const FOLDERS: &[&str] = &["Notes", "Memory", "Tasks", "Meetings", "Orbs", "Skills", "Views", "Templates", "Attachments"];
const TEXT: &[&str] = &[".md", ".yaml", ".yml", ".json", ".canvas"];
const MOST_BYTES: usize = 200 * 1024 * 1024;
const MOST_UNPACKED: u64 = 1024 * 1024 * 1024;
const MOST_ENTRIES: usize = 100_000;
const MOST_TEXT: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ZipImportReport {
    pub imported_files: usize,
    /// Files that are already here with the same content.
    pub unchanged_files: usize,
    pub skipped_files: usize,
    pub scrubbed_secrets: usize,
    pub paths: Vec<String>,
    /// What was skipped or saved under another name, and why.
    pub problems: Vec<Problem>,
}

/// One file ready to be saved by the person.
#[derive(Debug, Clone)]
pub struct Export {
    pub filename: String,
    pub mime: &'static str,
    pub content: Vec<u8>,
    pub problems: Vec<Problem>,
}

fn broken(error: impl std::fmt::Display) -> FormatError {
    FormatError::Validation(format!("This zip file could not be read: {error}"))
}

fn is_text(path: &str) -> bool {
    path.starts_with(".rain/meetings/") || !path.starts_with("Attachments/") && TEXT.iter().any(|e| path.to_lowercase().ends_with(e))
}

/// The files beside the meetings of an archive. No other hidden path is taken.
fn beside_meetings(zip: &mut ZipArchive<Cursor<&[u8]>>) -> Result<Vec<String>, FormatError> {
    let mut files = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(broken)?;
        let name = entry.name().replace('\\', "/");
        let visible = !name.split('/').any(|part| part.starts_with('.'));
        // A sealed meeting goes along as it is.
        let sealed = name.strip_prefix(crate::meetings::lock::FOLDER).and_then(|n| n.strip_prefix('/')?.strip_suffix(".lock"));
        if sealed.is_some_and(|id| transcript::file_of(id).is_some()) {
            files.push(name);
        } else if visible && name.starts_with("Meetings/") && name.to_lowercase().ends_with(".md") {
            let mut text = Vec::new();
            entry.take(MOST_TEXT).read_to_end(&mut text).map_err(broken)?;
            let id = fm_str(&split_frontmatter(&String::from_utf8_lossy(&text)).0, "id");
            files.extend(id.and_then(|id| transcript::file_of(&id)));
        }
    }
    Ok(files)
}

pub fn unpacked(content: Vec<u8>) -> Result<(Vec<u8>, usize), FormatError> {
    let text = String::from_utf8(content).map_err(|_| FormatError::Validation("This file is not UTF-8 text.".into()))?;
    // Encrypted text can spell the start of a key by chance, and one changed letter loses the note.
    let fields = split_frontmatter(&text).0;
    if fields.contains_key("locked") && (fields.contains_key("encrypted_blob") || fields.contains_key("sealed_meta")) {
        return Ok((text.into_bytes(), 0));
    }
    let clean = scrub_secrets(&text);
    Ok((clean.redacted_text.into_bytes(), clean.redacted_count))
}

impl WorkspaceVault {
    /// Adds the files of an archive. A file that is here with other content is kept, and the
    /// one from the archive is saved next to it.
    pub fn import_zip(&self, bytes: &[u8]) -> Result<ZipImportReport, FormatError> {
        if bytes.len() > MOST_BYTES {
            return Err(FormatError::Validation("This zip file is larger than 200 MB.".into()));
        }
        let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(broken)?;
        if zip.len() > MOST_ENTRIES {
            return Err(FormatError::Validation("This zip file holds more than 100,000 files.".into()));
        }
        let beside = beside_meetings(&mut zip)?;
        let mut report = ZipImportReport::default();
        let mut left = MOST_UNPACKED;
        let mut reader = Reader::default();
        let lock = self.lock()?;
        // Before any file arrives, so that nothing is open to agents meanwhile.
        let chosen = self.take_choices(&mut zip, &mut report)?;
        // The notes that arrive, by the id each says.
        let mut arrived: Vec<(String, String)> = Vec::new();
        // What is here already, wherever it has been moved since.
        let here: HashMap<String, (String, serde_json::Value)> = self.load_notes().into_iter().map(|n| (n.id.clone(), (n.path.clone(), content_of(&n)))).collect();
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(broken)?;
            let name = entry.name().replace('\\', "/");
            if entry.is_dir() || name.ends_with('/') {
                continue;
            }
            let mut skip = |reason: &str| report.problems.push(Problem { path: name.clone(), reason: reason.into() });
            let hidden = name.split('/').any(|part| part.starts_with('.'));
            if name == ".noura/workspace.yaml" || [LEFT_OUT, UNREADABLE].contains(&name.as_str()) || CHOICES.contains(&name.as_str()) {
                continue;
            }
            let of_a_meeting = beside.contains(&name);
            if !of_a_meeting && hidden {
                skip("Not a vault file.");
                continue;
            }
            if safe_join(self.root(), &name).is_err() || of_a_meeting && self.inside(&name).is_err() {
                skip("This path is not allowed.");
                continue;
            }
            // Each file is held in memory, so a small ZIP may not make one larger than a ZIP may be.
            let most = if is_text(&name) { MOST_TEXT } else { MOST_BYTES as u64 };
            let mut content = Vec::new();
            (&mut entry).take(most.min(left) + 1).read_to_end(&mut content).map_err(broken)?;
            if content.len() as u64 > left {
                return Err(FormatError::Validation("This zip file unpacks to more than 1 GB. The files before this point were imported.".into()));
            }
            if content.len() as u64 > most {
                skip(if is_text(&name) { "This text file is larger than 5 MB." } else { "This file is larger than 200 MB." });
                continue;
            }
            left -= content.len() as u64;
            if is_text(&name) {
                match unpacked(content) {
                    Ok((clean, removed)) => {
                        content = clean;
                        report.scrubbed_secrets += removed;
                    }
                    Err(e) => {
                        skip(&e.to_string());
                        continue;
                    }
                }
            }
            let top = name.split('/').next().unwrap_or_default();
            let is_note = (top == "Notes" || !FOLDERS.contains(&top)) && name.to_lowercase().ends_with(".md");
            let fields = if is_note { split_frontmatter(&String::from_utf8_lossy(&content)).0 } else { Default::default() };
            let id = fm_str(&fields, "id");
            let Some(name) = place(self.root(), &name, fm_str(&fields, "folder")) else {
                skip("A link or a file is where its folder would be.");
                continue;
            };
            // The same note, moved since it came from here.
            if let Some((path, known)) = id.as_ref().and_then(|id| here.get(id))
                && *path != name
                && *known == content_of(&parse_note(&name, "", &String::from_utf8_lossy(&content), Default::default))
            {
                report.unchanged_files += 1;
                continue;
            }
            // A second file of one meeting would belong to no note.
            if of_a_meeting && self.root().join(&name).exists() && reader.read(&self.root().join(&name)).ok().as_ref() != Some(&content) {
                skip("This meeting is here with other lines, which are kept.");
                continue;
            }
            // The first of `Plan.md`, `Plan 2.md`, ... that is free, unless one of them is this file.
            let found = numbered(&name).map(|path| (reader.read(&self.root().join(&path)), path)).find(|(found, _)| match found {
                Ok(found) => *found == content,
                Err(why) => *why == ReadError::Gone,
            });
            let (found, free) = found.expect("an endless range");
            if found.is_ok() {
                report.unchanged_files += 1;
                continue;
            }
            if free != name {
                skip(&format!("A different file with this name is here. The one from the archive is saved as {free}."));
            }
            atomic_create(&safe_join(self.root(), &free)?, &content)?;
            arrived.extend(id.map(|id| (id, free.clone())));
            report.paths.push(free);
            report.imported_files += 1;
        }
        // Once more, now that the folders are here to be told apart on the disk.
        if let Some(closed) = chosen {
            self.merge_closed(&closed)?;
        }
        self.close_imported(&arrived)?;
        report.skipped_files = report.problems.iter().filter(|p| !report.paths.iter().any(|path| p.reason.contains(path.as_str()))).count();
        drop(lock);
        self.sync_index()?;
        Ok(report)
    }

    /// Adds the choices of an archive to those made here. Returns its list of what is closed.
    fn take_choices(&self, zip: &mut ZipArchive<Cursor<&[u8]>>, report: &mut ZipImportReport) -> Result<Option<Vec<u8>>, FormatError> {
        let mut closed = None;
        for name in CHOICES {
            let Ok(entry) = zip.by_name(name) else { continue };
            let mut content = Vec::new();
            entry.take(MOST_TEXT).read_to_end(&mut content).map_err(broken)?;
            let taken = match name {
                ".rain/closed.json" => self.merge_closed(&content).map(|()| closed = Some(content.clone())),
                ".rain/smart_folders.json" => crate::gateway::merge_smart_folders(self.root(), &content).map_err(FormatError::Validation),
                _ => self.merge_folders(&content),
            };
            if let Err(why) = taken {
                report.problems.push(Problem { path: name.into(), reason: format!("This list was not taken over. Make the choices again. {why}") });
            }
        }
        Ok(closed)
    }

    /// The whole vault as a zip file. Files that cannot be read are listed, not written empty.
    pub fn export_zip(&self) -> Result<Export, FormatError> {
        let mut reader = Reader::default();
        let mut listing = list(self.root(), &[""], &[""], &mut reader);
        // The export writes these two itself. Ones left from an unzipped export would be there twice.
        listing.files.retain(|(path, _)| path != LEFT_OUT && path != UNREADABLE);
        let mut problems = listing.problems;
        let mut out = Cursor::new(Vec::new());
        let mut zip = ZipWriter::new(&mut out);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let failed = |e: zip::result::ZipError| FormatError::Validation(format!("The export could not be written: {e}"));
        let beside = self.load_meetings().into_iter().filter_map(|m| transcript::file_of(&m.id));
        let sealed = self.locked_meetings().into_iter().filter_map(|m| crate::meetings::lock::file_of(&m.id));
        let beside = beside.chain(sealed);
        let beside: Vec<String> = beside.filter(|path| self.inside(path).is_ok_and(|file| file.is_file())).collect();
        let own = CHOICES.iter().chain([&".noura/workspace.yaml"]).map(|path| path.to_string());
        let paths = listing.files.into_iter().map(|(path, _)| path).chain(beside).chain(own);
        for path in paths {
            let mut content = match reader.read(&self.root().join(&path)) {
                Ok(content) => content,
                Err(ReadError::Gone) => continue,
                Err(ReadError::Skipped(reason)) => {
                    problems.push(Problem { path, reason });
                    continue;
                }
            };
            if is_text(&path) {
                match unpacked(content) {
                    Ok((clean, _)) => content = clean,
                    Err(e) => {
                        problems.push(Problem { path, reason: e.to_string() });
                        continue;
                    }
                }
            }
            zip.start_file(&path, options).map_err(failed)?;
            zip.write_all(&content)?;
        }
        if !problems.is_empty() {
            let list: Vec<String> = problems.iter().map(|p| format!("{}: {}", p.path, p.reason)).collect();
            zip.start_file(UNREADABLE, options).map_err(failed)?;
            zip.write_all(list.join("\n").as_bytes())?;
        }
        zip.start_file(LEFT_OUT, options).map_err(failed)?;
        zip.write_all(STAYS.as_bytes())?;
        zip.finish().map_err(failed)?;
        Ok(Export { filename: "mercury-vault.zip".into(), mime: "application/zip", content: out.into_inner(), problems })
    }

    /// One note as a Markdown file, or as a zip file with its attachments. A locked note is
    /// exported as the encrypted file it is.
    pub fn export_note(&self, id: &str) -> Result<Export, FormatError> {
        let note: NoteItem = self.note(id)?;
        let raw = Reader::default().text(&self.root().join(&note.path)).map_err(|e| match e {
            ReadError::Gone => FormatError::NotFound("This note no longer exists.".into()),
            ReadError::Skipped(reason) => FormatError::Unavailable(reason),
        })?;
        let name = Path::new(&note.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if note.locked || note.attachments.is_empty() {
            return Ok(Export { filename: name, mime: "text/markdown; charset=utf-8", content: raw.into_bytes(), problems: vec![] });
        }
        let mut out = Cursor::new(Vec::new());
        let mut zip = ZipWriter::new(&mut out);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let failed = |e: zip::result::ZipError| FormatError::Validation(format!("The export could not be written: {e}"));
        zip.start_file(&name, options).map_err(failed)?;
        zip.write_all(raw.as_bytes())?;
        for file in &note.attachments {
            let (file, content) = self.read_attachment(id, &file.id, None)?;
            zip.start_file(&file.path, options).map_err(failed)?;
            zip.write_all(&content)?;
        }
        zip.finish().map_err(failed)?;
        Ok(Export { filename: format!("{}.zip", name.trim_end_matches(".md")), mime: "application/zip", content: out.into_inner(), problems: vec![] })
    }
}

/// What a person wrote into a note. Its place and its times say nothing about that, and moving
/// a note rewrites them.
fn content_of(note: &NoteItem) -> serde_json::Value {
    serde_json::json!([
        note.title, note.body.trim(), note.tags, note.aliases, note.category, note.department, note.author,
        note.pinned, note.locked, note.encrypted_blob, note.attachments, note.extra,
    ])
}

/// Where a file of an archive goes: the directories that are here, spelled as they are, and
/// for a note directly in `Notes` the directory of its folder. `None` when a link is in the way.
fn place(root: &Path, name: &str, folder: Option<String>) -> Option<String> {
    let mut parts: Vec<&str> = name.split('/').collect();
    let file = parts.pop()?;
    let Some(top) = parts.first().copied() else { return Some(file.to_string()) };
    let dir = match folder {
        Some(folder) if top == "Notes" && parts.len() == 1 => places::directory(root, &folder).unwrap_or_else(|| top.into()),
        _ => places::spelled(root, top.into(), &parts[1..])?,
    };
    // A file that is here under another spelling of its name is that file.
    let wanted = places::key(file);
    let there = std::fs::read_dir(root.join(&dir)).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
    let file = there.into_iter().find(|n| places::key(n) == wanted).unwrap_or_else(|| file.to_string());
    Some(format!("{dir}/{file}"))
}

/// `Notes/Plan.md`, `Notes/Plan 2.md` and so on.
fn numbered(name: &str) -> impl Iterator<Item = String> + '_ {
    let (stem, ending) = name.rsplit_once('.').filter(|(stem, _)| !stem.ends_with('/')).unwrap_or((name, ""));
    let dot = if ending.is_empty() { "" } else { "." };
    std::iter::once(name.to_string()).chain((2..).map(move |n| format!("{stem} {n}{dot}{ending}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::atomic_write;
    use std::fs;

    fn vault() -> (tempfile::TempDir, WorkspaceVault) {
        let dir = tempfile::tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
        (dir, vault)
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        let mut zip = ZipWriter::new(&mut out);
        for (name, content) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(content).unwrap();
        }
        zip.finish().unwrap();
        out.into_inner()
    }

    #[test]
    fn one_file_of_an_archive_is_not_unpacked_past_the_size_an_archive_may_have() {
        let (dir, vault) = vault();
        let mut out = Cursor::new(Vec::new());
        let mut zip = ZipWriter::new(&mut out);
        let quick = SimpleFileOptions::default().compression_level(Some(1));
        zip.start_file("Attachments/flat.bin", quick).unwrap();
        let nothing = vec![0; 1024 * 1024];
        (0..=MOST_BYTES / nothing.len()).for_each(|_| zip.write_all(&nothing).unwrap());
        zip.start_file("Notes/Plan.md", quick).unwrap();
        zip.write_all(b"the plan").unwrap();
        zip.finish().unwrap();
        let archive = out.into_inner();
        assert!(archive.len() < MOST_BYTES / 50);

        let report = vault.import_zip(&archive).unwrap();
        assert_eq!(report.paths, ["Notes/Plan.md"]);
        assert_eq!(report.problems[0].reason, "This file is larger than 200 MB.");
        assert!(!dir.path().join("Attachments/flat.bin").exists());
    }

    #[test]
    fn a_vault_moves_to_another_computer_whole() {
        let (_a, from) = vault();
        let note = from.upsert_note(None, "Plan", "Body with key ghp_1234567890abcdefghij", None, None, vec!["x".into()]).unwrap();
        from.add_note_attachment(&note.id, "pic.png", "image/png", &[0, 159, 146, 150]).unwrap();
        let secret = from.upsert_note(None, "Secret", "hidden words", None, None, vec![]).unwrap();
        from.lock_note(&secret.id, "a long passphrase").unwrap();
        from.save_task(crate::TaskEdit { title: Some("Call".into()), ..Default::default() }).unwrap();
        let meeting = serde_json::json!({ "title": "Sync", "transcript": "[00:01] You: Shall we ship?" });
        let meeting = from.create_meeting(serde_json::from_value(meeting).unwrap()).unwrap();
        atomic_write(&from.root().join(".rain/privacy.json"), b"{}").unwrap();
        atomic_write(&from.root().join(".rain/meetings/orphan.jsonl"), b"{}").unwrap();
        let export = from.export_zip().unwrap();
        assert!(export.problems.is_empty());
        let names: Vec<String> = { ZipArchive::new(Cursor::new(&export.content)).unwrap().file_names().map(str::to_string).collect() };
        let hidden: Vec<&String> = names.iter().filter(|n| n.starts_with(".rain")).collect();
        assert_eq!(hidden, [&format!(".rain/meetings/{}.jsonl", meeting.id)], "{names:?}");

        let (_b, to) = vault();
        let report = to.import_zip(&export.content).unwrap();
        assert_eq!((report.imported_files, report.skipped_files), (7, 0), "{report:?}");
        assert_eq!(to.spoken(&meeting.id).unwrap().lines, from.spoken(&meeting.id).unwrap().lines);
        let moved = to.note(&note.id).unwrap();
        assert_eq!(to.read_attachment(&moved.id, &moved.attachments[0].id, None).unwrap().1, [0, 159, 146, 150]);
        assert!(!moved.body.contains("ghp_"));
        assert!(to.unlock_note(&secret.id, "a long passphrase", false).unwrap().body.contains("hidden words"));
        assert_eq!(to.search("Plan", 5)[0].id, note.id);
        assert_eq!(to.import_zip(&export.content).unwrap().imported_files, 0, "a second import changes nothing");
    }

    #[test]
    fn an_archive_cannot_change_settings_or_overwrite_notes() {
        let (dir, vault) = vault();
        let before = fs::read(dir.path().join("Notes/Welcome to Mercury.md")).unwrap();
        let manifest = fs::read(dir.path().join(".noura/workspace.yaml")).unwrap();
        let zip = zip_of(&[
            (".rain/privacy.json", b"{}"),
            (".noura/workspace.yaml", b"id: other"),
            ("Notes/../../out.md", b"x"),
            ("Notes/.hidden.md", b"x"),
            ("script.sh", b"x"),
            (".rain/meetings/mtg_absent.jsonl", b"{}"),
            (".rain/meetings/mtg_here.json", b"{}"),
            (".rain/meetings/sub/mtg_here.jsonl", b"{}"),
            ("Meetings/Here.md", b"---\nid: \"mtg_here\"\n---\nhello"),
            (".rain/meetings/mtg_here.jsonl", b"{\"meta\":{\"source\":\"mic\"}}\n"),
            ("Notes/Welcome to Mercury.md", b"other text"),
            ("Notes/New.md", b"new text"),
        ]);
        let report = vault.import_zip(&zip).unwrap();
        assert_eq!(report.paths, ["script.sh", "Meetings/Here.md", ".rain/meetings/mtg_here.jsonl", "Notes/Welcome to Mercury 2.md", "Notes/New.md"]);
        assert_eq!((report.imported_files, report.skipped_files), (5, 6), "{report:?}");
        assert_eq!(fs::read(dir.path().join("Notes/Welcome to Mercury.md")).unwrap(), before);
        assert_eq!(fs::read(dir.path().join(".noura/workspace.yaml")).unwrap(), manifest);
        assert!(!dir.path().join(".rain/privacy.json").exists() && !dir.path().parent().unwrap().join("out.md").exists());
        assert!(vault.import_zip(b"not a zip").is_err());
    }

    #[test]
    fn an_import_does_not_take_the_place_of_a_file_it_cannot_read() {
        let (dir, vault) = vault();
        let marker = dir.path().join("Notes/.Plan.md.icloud");
        fs::write(&marker, "x").unwrap();
        let report = vault.import_zip(&zip_of(&[("Notes/Plan.md", b"from the archive")])).unwrap();
        assert_eq!(report.paths, ["Notes/Plan 2.md"]);
        assert!(marker.exists() && !dir.path().join("Notes/Plan.md").exists());
    }

    #[test]
    fn an_unreadable_file_is_listed_and_not_exported_empty() {
        let (dir, vault) = vault();
        fs::write(dir.path().join("Notes/.Away.md.icloud"), "x").unwrap();
        let export = vault.export_zip().unwrap();
        assert_eq!(export.problems.len(), 1);
        let mut zip = ZipArchive::new(Cursor::new(export.content)).unwrap();
        assert!(zip.by_name("Notes/Away.md").is_err());
        assert!(zip.by_name("Not exported.txt").is_ok());
    }

    #[test]
    fn one_note_can_be_exported() {
        let (_dir, vault) = vault();
        let note = vault.upsert_note(None, "Plan", "text", None, None, vec![]).unwrap();
        let export = vault.export_note(&note.id).unwrap();
        assert_eq!((export.filename.as_str(), export.mime), ("Plan.md", "text/markdown; charset=utf-8"));
        assert!(String::from_utf8(export.content).unwrap().trim_end().ends_with("text"));
        vault.add_note_attachment(&note.id, "a.txt", "text/plain", b"file").unwrap();
        let export = vault.export_note(&note.id).unwrap();
        assert_eq!((export.filename.as_str(), ZipArchive::new(Cursor::new(export.content)).unwrap().len()), ("Plan.zip", 2));
        vault.lock_note(&note.id, "a long passphrase").unwrap();
        let locked = String::from_utf8(vault.export_note(&note.id).unwrap().content).unwrap();
        assert!(locked.contains("rain-lock-v2:") && !locked.contains("text\n"));
    }
}
