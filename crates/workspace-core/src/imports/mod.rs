//! Bringing an old second brain along from local exports. First a list of what will
//! come and what is already there, then the import, then one Undo for all of it.

mod archives;
mod chats;
mod evernote;
mod pages;

use std::collections::{HashMap, HashSet};
use std::fs;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::format::FormatError;
use crate::reading::Why;
use crate::{NoteEdit, WorkspaceVault};

type Result<T> = std::result::Result<T, FormatError>;

/// The largest file taken in one go.
pub const MOST_BYTES: usize = 100 * 1024 * 1024;
const MOST_UNPACKED: u64 = 400 * 1024 * 1024;
const MOST_ENTRIES: usize = 10_000;
const MOST_ATTACHMENT: usize = 10 * 1024 * 1024;
/// How many titles a list shows.
const SHOWN: usize = 200;

/// One file that was handed over. `path` is its name, or its place in a folder that was picked.
pub struct File {
    pub path: String,
    pub data: Vec<u8>,
}

/// One note to be.
#[derive(Default)]
struct Item {
    /// The same every time the same thing is brought in.
    key: String,
    title: String,
    folder: String,
    body: String,
    category: &'static str,
    tags: Vec<String>,
    aliases: Vec<String>,
    created: Option<String>,
    updated: Option<String>,
    files: Vec<(String, Vec<u8>)>,
}

/// What was read out of the files.
#[derive(Default)]
struct Found {
    media: Vec<String>,
    kind: &'static str,
    items: Vec<Item>,
    /// One sentence for each thing that stays behind.
    skipped: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<String>,
    pub kind: &'static str,
    pub new_count: usize,
    pub already_count: usize,
    /// The first titles of what will come.
    pub titles: Vec<String>,
    pub skipped: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Imported {
    pub id: String,
    pub added: usize,
    pub already: usize,
    pub skipped: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub kind: String,
    pub at: String,
    /// Each note with the state it was left in.
    notes: Vec<(String, String)>,
    pub count: usize,
}

#[derive(Debug, Serialize)]
pub struct Undone {
    pub removed: usize,
    /// Notes changed since they came in. They stay.
    pub kept: usize,
}

fn invalid<T>(why: &str) -> Result<T> {
    Err(FormatError::Validation(why.into()))
}

fn ending(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// The files of a ZIP. A path that could lead elsewhere refuses the whole of it.
fn unzip(data: &[u8], total: &mut u64) -> Result<Vec<File>> {
    // Unpacked in a second process. The size a ZIP claims is not believed.
    let left = MOST_UNPACKED - *total;
    let inside = crate::reading::unzip(data, MOST_ENTRIES, left, left).map_err(|why| {
        FormatError::Validation(match why {
            Why::Damaged => "This ZIP could not be opened.",
            Why::Password => "A file in this ZIP is damaged or locked with a password.",
            Why::TooMany => "This ZIP holds more than 10,000 files.",
            Why::TooLarge => "Unzipped, this is larger than 400 MB.",
            why => why.sentence(),
        }
        .into())
    })?;
    let mut files = Vec::new();
    for (path, data) in inside {
        let odd = path.starts_with('/') || path.contains('\\') || path.contains('\0') || path.split('/').any(|p| p == ".." || p.ends_with(':'));
        if odd {
            return invalid("This ZIP holds a path that leads outside it, so none of it was read.");
        }
        if crate::reading::hidden_in_zip(&path) {
            continue;
        }
        *total += data.len() as u64;
        files.push(File { path, data });
    }
    Ok(files)
}

/// Opens ZIPs, also a ZIP of ZIPs as Notion makes for large workspaces.
fn opened(files: Vec<File>) -> Result<Vec<Vec<File>>> {
    if files.iter().map(|f| f.data.len()).sum::<usize>() > MOST_BYTES {
        return invalid("This is larger than 100 MB. Bring it in smaller parts.");
    }
    let mut total = 0;
    // Keep ZIP boundaries so media names stay with the chat that supplied them.
    let mut out = vec![Vec::new()];
    for file in files {
        if ending(&file.path) != "zip" {
            out[0].push(file);
            continue;
        }
        let inside = unzip(&file.data, &mut total)?;
        let parts = !inside.is_empty() && inside.iter().all(|f| ending(&f.path) == "zip");
        if parts {
            for part in inside {
                out.push(unzip(&part.data, &mut total)?);
            }
        } else {
            out.push(inside);
        }
    }
    Ok(out)
}

/// Whether something below what was picked is hidden, as a trash folder is.
fn is_hidden(path: &str) -> bool {
    path.split('/').skip(1).any(|part| part.starts_with('.'))
}

fn read(files: Vec<File>) -> Result<Found> {
    let mut groups = opened(files)?;
    let mut hidden = 0;
    for files in &mut groups {
        let all = files.len();
        files.retain(|file| !is_hidden(&file.path));
        hidden += all - files.len();
    }
    let mut found = read_shown(groups)?;
    if hidden > 0 {
        found.skipped.push(format!("{hidden} files in hidden places, such as a trash folder, were left out."));
    }
    Ok(found)
}

fn read_shown(groups: Vec<Vec<File>>) -> Result<Found> {
    let legacy = groups.iter().flatten().any(|f| {
        matches!(ending(&f.path).as_str(), "md" | "markdown" | "enex") || f.path.rsplit('/').next() == Some("conversations.json")
    });
    if !legacy && let Some(found) = archives::read(&groups)? {
        return Ok(found);
    }
    let mut files: Vec<_> = groups.into_iter().flatten().collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    if let Some(chats) = chats::read(&files)? {
        return Ok(chats);
    }
    if files.iter().any(|f| ending(&f.path) == "enex") {
        return evernote::read(&files);
    }
    if files.iter().any(|f| matches!(ending(&f.path).as_str(), "md" | "markdown")) {
        return Ok(pages::read(&files));
    }
    invalid("No export was found here. Mercury reads ChatGPT and Claude exports, Notion ZIPs, Evernote, Markdown, WhatsApp chats, podcast OPML and social archives.")
}

/// A title of one line that is not too long.
fn title(text: &str, otherwise: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    let line = line.trim_start_matches(['#', '-', '*', ' ']).split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = line.chars().take(100).collect();
    if cut.is_empty() { otherwise.to_string() } else { cut }
}

/// A folder under `Imported`, with names a vault takes.
fn folder(parts: &[&str]) -> String {
    let mut out = String::from("Imported");
    for part in parts {
        let part: String = part.chars().filter(|c| !c.is_control() && !matches!(c, '/' | '\\')).take(40).collect();
        let part = part.trim().trim_start_matches('.').trim();
        if part.is_empty() || out.len() + part.len() > 110 {
            continue;
        }
        out = format!("{out}/{part}");
    }
    out
}

fn source(kind: &str) -> String {
    // A mixed selection and the same files picked separately share a deduplication namespace.
    if matches!(kind, "WhatsApp" | "Podcast OPML" | "Social archives" | "Mixed archives") {
        return "import_archives".into();
    }
    format!("import_{}", kind.to_ascii_lowercase())
}

fn hash(text: &str) -> String {
    crate::embed::sha256_hex(text.as_bytes())[..32].to_string()
}

impl WorkspaceVault {
    /// The keys of what was already brought in from this kind of export.
    fn brought(&self, kind: &str) -> HashSet<String> {
        let app = source(kind);
        self.load_notes().into_iter().filter(|n| n.source_app.as_deref() == Some(&app)).filter_map(|n| n.source_ref).collect()
    }

    /// Whether this item is here already, also as a note that was locked since. It is noted.
    fn has(here: &mut HashSet<String>, key: &str) -> bool {
        // A locked note keeps only a digest of the key.
        here.contains(&crate::connectors::hidden_ref(key)) || !here.insert(key.to_string())
    }

    /// What an import of these files would do. Nothing is written.
    pub fn import_preview(&self, files: Vec<File>) -> Result<Listed> {
        let found = read(files)?;
        let mut here = self.brought(found.kind);
        let mut listed = Listed { media: found.media, kind: found.kind, new_count: 0, already_count: 0, titles: Vec::new(), skipped: found.skipped };
        for item in found.items {
            if Self::has(&mut here, &item.key) {
                listed.already_count += 1;
                continue;
            }
            listed.new_count += 1;
            if listed.titles.len() < SHOWN {
                listed.titles.push(item.title);
            }
        }
        Ok(listed)
    }

    /// Brings in what is not here yet, and remembers it so that all of it can be undone.
    pub fn import_run(&self, files: Vec<File>) -> Result<Imported> {
        let found = read(files)?;
        let app = source(found.kind);
        let mut here = self.brought(found.kind);
        let id = Uuid::new_v4().simple().to_string();
        let mut run = Run { id: id.clone(), kind: found.kind.into(), at: chrono::Utc::now().to_rfc3339(), notes: Vec::new(), count: 0 };
        let mut report = Imported { id, added: 0, already: 0, skipped: found.skipped };
        for item in found.items {
            if Self::has(&mut here, &item.key) {
                report.already += 1;
                continue;
            }
            let saved = self.save_note(NoteEdit {
                title: Some(item.title.clone()),
                body: Some(item.body),
                category: Some(item.category.to_string()),
                tags: Some(item.tags),
                folder: Some(item.folder),
                source_app: Some(app.clone()),
                source_ref: Some(item.key),
                created: item.created,
                updated: item.updated,
                ..Default::default()
            });
            let mut note = match saved {
                Ok(note) => note,
                Err(error) => {
                    report.skipped.push(format!("{}: {error}", item.title));
                    continue;
                }
            };
            for (name, data) in item.files {
                if data.is_empty() || data.len() > MOST_ATTACHMENT {
                    report.skipped.push(format!("{name}, in {}, is empty or larger than 10 MB and was left out.", note.title));
                    continue;
                }
                match self.add_note_attachment(&note.id, &name, "application/octet-stream", &data) {
                    Ok((changed, _)) => note = changed,
                    Err(error) => report.skipped.push(format!("{name}: {error}")),
                }
            }
            if !item.aliases.is_empty() {
                match self.name_also(&note, item.aliases) {
                    Ok(changed) => note = changed,
                    Err(error) => report.skipped.push(format!("The other names of {} were left out: {error}", note.title)),
                }
            }
            run.notes.push((note.id, note.version));
            report.added += 1;
            // Written as it goes, so that what a stop leaves half done can still be undone.
            run.count = run.notes.len();
            self.keep_run(&run)?;
        }
        self.sync_index()?;
        Ok(report)
    }

    /// Gives an imported note the other names it had.
    fn name_also(&self, note: &crate::NoteItem, aliases: Vec<String>) -> Result<crate::NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(&note.id)?;
        note.aliases = aliases;
        self.put_note(&note)
    }

    fn run_file(&self, id: &str) -> Result<std::path::PathBuf> {
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return invalid("This import is not known.");
        }
        Ok(self.state_dir().join("imports").join(format!("{id}.json")))
    }

    fn keep_run(&self, run: &Run) -> Result<()> {
        let path = self.run_file(&run.id)?;
        let text = serde_json::to_string(run).map_err(|e| FormatError::Validation(e.to_string()))?;
        let write = || -> std::io::Result<()> {
            fs::create_dir_all(path.parent().expect("a folder"))?;
            let part = path.with_extension("part");
            fs::write(&part, &text)?;
            fs::rename(part, &path)
        };
        write().map_err(|e| FormatError::Validation(format!("The import could not be noted: {e}")))
    }

    /// The imports that can still be undone, the newest first.
    pub fn import_runs(&self) -> Vec<Run> {
        let folder = self.state_dir().join("imports");
        let mut runs: Vec<Run> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| serde_json::from_str(&fs::read_to_string(e.path()).ok()?).ok())
            .collect();
        runs.sort_by(|a, b| b.at.cmp(&a.at));
        runs
    }

    /// Removes what one import made. A note the person changed since stays.
    pub fn import_undo(&self, id: &str) -> Result<Undone> {
        let path = self.run_file(id)?;
        let run: Option<Run> = fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str(&text).ok());
        let Some(run) = run else { return invalid("This import is not known.") };
        let notes: HashMap<String, crate::NoteItem> = self.load_notes().into_iter().map(|n| (n.id.clone(), n)).collect();
        let mark = format!("undo of an import {id}");
        let mut undone = Undone { removed: 0, kept: 0 };
        let mut folders = HashSet::new();
        for (note_id, version) in &run.notes {
            let Some(note) = notes.get(note_id) else { continue };
            if note.locked || note.version != *version {
                undone.kept += 1;
                continue;
            }
            folders.extend(note.attachments.iter().map(|f| f.path.clone()));
            folders.insert(note.path.clone());
            if self.trash_note(note_id, &mark)? {
                undone.removed += 1;
            }
        }
        for item in self.list_trash().into_iter().filter(|item| item.deleted_by == mark) {
            self.purge(&item.id)?;
        }
        // Folders that are empty now came with the import.
        for file in folders {
            let mut at = self.root().join(&file);
            while at.pop() && at != self.root() {
                let _ = fs::remove_file(at.join(".DS_Store"));
                if fs::remove_dir(&at).is_err() {
                    break;
                }
            }
        }
        let _ = fs::remove_file(path);
        self.sync_index()?;
        Ok(undone)
    }
}
