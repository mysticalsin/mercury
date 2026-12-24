//! Keeping anything that is handed over: words, a file or a web page. Nobody is asked where it
//! goes: it lands in the Inbox unless a folder is named, and can be found straight away.

use std::io::{Cursor, Read};
use std::sync::Arc;

use chrono::Local;
use serde::Serialize;
use workspace_core::defense::scrub_secrets;
use workspace_core::{NoteEdit, NoteItem, WorkspaceVault, ics, mime, words};

use crate::actions::{self, Act};
use crate::error::{Error, Result, valid};
use crate::store::Config;
use crate::{extract, office, web};

pub const FOLDER: &str = "Inbox";
/// The largest file that is kept, which is what a note can hold.
pub const MOST_FILE: usize = 10 * 1024 * 1024;
/// The largest ZIP that is opened.
pub const MOST_ZIP: usize = 25 * 1024 * 1024;
const MOST_INSIDE: usize = 200;
const MOST_UNPACKED: u64 = 100 * 1024 * 1024;

#[derive(Debug, Default, Serialize)]
pub struct Kept {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Saved {
    pub notes: Vec<Kept>,
    /// Things that were here before, so nothing new was made of them.
    pub already: usize,
    /// One sentence for each thing that was not kept.
    pub refused: Vec<String>,
    /// Kept things in which no words could be read.
    pub wordless: usize,
    pub message: String,
}

/// What became of reading the page of a kept link.
#[derive(Debug, Serialize)]
pub struct PageRead {
    pub read: bool,
    /// Why the page was not read. The link is kept either way.
    pub why: String,
    pub note: NoteItem,
}

/// Lends search the reader of office files.
pub fn register() {
    words::set_office(|data, ending| office::text(data, ending, 200_000).ok());
}

fn vault_error(error: impl std::fmt::Display) -> Error {
    Error::new(422, error.to_string())
}

fn folder_or_inbox(folder: &str) -> &str {
    if folder.trim().is_empty() { FOLDER } else { folder.trim() }
}

/// A title of one line that is not too long.
fn title_of(text: &str, otherwise: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    let line = line.trim_start_matches(['#', '-', '*', ' ']).split_whitespace().collect::<Vec<_>>().join(" ");
    // Before the cut, so that a key is still whole. Titles also name the file.
    let line = scrub_secrets(&line).redacted_text;
    let cut: String = line.chars().take(80).collect();
    if cut.is_empty() { otherwise.to_string() } else { cut }
}

struct New<'a> {
    title: String,
    body: String,
    category: &'a str,
    folder: &'a str,
    source: &'a str,
    reference: Option<String>,
    created: Option<String>,
}

fn add(vault: &WorkspaceVault, new: New) -> Result<NoteItem> {
    vault
        .save_note(NoteEdit {
            title: Some(new.title),
            body: Some(new.body),
            category: Some(new.category.into()),
            tags: Some(vec!["capture".into()]),
            folder: Some(new.folder.into()),
            source_app: Some(new.source.into()),
            source_ref: new.reference,
            created: new.created,
            ..Default::default()
        })
        .map_err(vault_error)
}

impl Saved {
    fn kept(&mut self, vault: &WorkspaceVault, note: &NoteItem) -> Result<()> {
        vault.searchable(&note.id).map_err(vault_error)?;
        self.notes.push(Kept { id: note.id.clone(), title: note.title.clone() });
        Ok(())
    }

    fn told(mut self) -> Self {
        let mut said = match self.notes.len() {
            0 if self.already > 0 => "This was saved before, so nothing was added.".to_string(),
            0 => "Nothing was saved.".into(),
            1 => "Saved, and searchable.".into(),
            many => format!("{many} notes saved, and searchable."),
        };
        if self.wordless > 0 {
            said += " No words could be read in some of it, so search finds that by its name.";
        }
        if self.already > 0 && !self.notes.is_empty() {
            said += " The rest was saved before.";
        }
        if let Some(first) = self.refused.first() {
            said += &format!(" {first}");
            if self.refused.len() > 1 {
                said += &format!(" {} more files were left out.", self.refused.len() - 1);
            }
        }
        self.message = said;
        self
    }
}

/// Keeps words that were typed, pasted or spoken.
pub fn text(vault: &WorkspaceVault, title: &str, text: &str, folder: &str) -> Result<Saved> {
    let body = text.trim();
    valid(!body.is_empty(), "There is nothing to save yet.")?;
    valid(body.len() <= MOST_FILE, "This text is too long. Add it as a file.")?;
    let title = title_of(title, &title_of(body, "Captured note"));
    let note = add(vault, New { title, body: body.into(), category: "note", folder: folder_or_inbox(folder), source: "capture", reference: None, created: None })?;
    let mut saved = Saved::default();
    saved.kept(vault, &note)?;
    Ok(saved.told())
}

/// Keeps one file: a mail, a calendar file, a ZIP of files, a document or a picture.
pub fn file(vault: &WorkspaceVault, name: &str, data: &[u8], folder: &str) -> Result<Saved> {
    register();
    let name = extract::filename(name)?;
    valid(!data.is_empty(), "This file is empty.")?;
    let mut saved = Saved::default();
    if extract::extension(&name) == "zip" {
        unzip(vault, &mut saved, data, folder_or_inbox(folder))?;
    } else {
        one(vault, &mut saved, &name, data, folder_or_inbox(folder))?;
    }
    Ok(saved.told())
}

fn save_as(ending: &str) -> Option<&'static str> {
    if ending == "msg" {
        return Some("Outlook .msg files are not read. Save the message as an .eml file.");
    }
    extract::save_as(ending).filter(|_| ending != "zip")
}

/// Keeps one file that is not a ZIP. What is not kept is said in `saved`, so that the other files
/// of a ZIP still come in.
fn one(vault: &WorkspaceVault, saved: &mut Saved, name: &str, data: &[u8], folder: &str) -> Result<()> {
    let ending = extract::extension(name);
    if let Some(why) = save_as(&ending) {
        saved.refused.push(format!("{name}: {why}"));
        return Ok(());
    }
    if data.len() > MOST_FILE {
        saved.refused.push(format!("{name} is larger than 10 MB, which is the most a note can hold."));
        return Ok(());
    }
    match ending.as_str() {
        "eml" => return mail(vault, saved, name, data, folder),
        "ics" => return calendar(vault, saved, name, data, folder),
        _ => {}
    }
    let found = words::of(data, &ending);
    let readable = found.is_some()
        || words::is_picture(&ending)
        || matches!(ending.as_str(), "pdf" | "docx" | "xlsx" | "pptx" | "odt" | "rtf" | "html" | "htm" | "txt" | "md" | "csv");
    let found = found.or_else(|| ending.is_empty().then(|| std::str::from_utf8(data).ok().filter(|t| !t.contains('\0')).map(str::to_string)).flatten());
    if !readable && found.is_none() {
        saved.refused.push(format!("{name}: Mercury cannot read this kind of file."));
        return Ok(());
    }
    let reference = format!("file:{}", workspace_core::embed::sha256_hex(data));
    if vault.note_from("capture", &reference).is_some() {
        saved.already += 1;
        return Ok(());
    }
    if found.is_none() {
        saved.wordless += 1;
    }
    let plain = matches!(ending.as_str(), "txt" | "md" | "");
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let body = match &found {
        Some(words) if plain => words.clone(),
        Some(words) => format!("From the file {name}.\n\n{words}\n"),
        None => format!("From the file {name}. No words could be read in it.\n"),
    };
    let new = New { title: title_of(stem, name), body, category: "document", folder, source: "capture", reference: Some(reference), created: None };
    let note = add(vault, new)?;
    // Text is already in the note. Everything else is kept as it came.
    let note = if plain {
        note
    } else {
        vault.add_note_attachment(&note.id, name, mime_of(&ending), data).map_err(vault_error)?.0
    };
    saved.kept(vault, &note)
}

fn mime_of(ending: &str) -> &'static str {
    match ending {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "tif" | "tiff" => "image/tiff",
        "pdf" => "application/pdf",
        "eml" => "message/rfc822",
        "ics" => "text/calendar",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        _ => "application/octet-stream",
    }
}

fn mail(vault: &WorkspaceVault, saved: &mut Saved, name: &str, data: &[u8], folder: &str) -> Result<()> {
    let Some(mail) = mime::mail(data) else {
        saved.refused.push(format!("{name}: This is not a mail message."));
        return Ok(());
    };
    let reference = mail.key();
    if vault.note_from("mail_file", &reference).is_some() {
        saved.already += 1;
        return Ok(());
    }
    let title = title_of(&mail.subject, "Mail without a subject");
    let created = mail.date.map(|date| date.to_rfc3339());
    let new = New { title, body: mail.text(), category: "mail", folder, source: "mail_file", reference: Some(reference), created };
    let note = add(vault, new)?;
    // The original holds the attached files.
    let note = vault.add_note_attachment(&note.id, name, mime_of("eml"), data).map_err(vault_error)?.0;
    saved.kept(vault, &note)
}

fn calendar(vault: &WorkspaceVault, saved: &mut Saved, name: &str, data: &[u8], folder: &str) -> Result<()> {
    let events = ics::events(&String::from_utf8_lossy(data));
    if events.is_empty() {
        saved.refused.push(format!("{name}: No events were found in this calendar file."));
        return Ok(());
    }
    for event in events {
        let reference = event.key();
        if vault.note_from("calendar_file", &reference).is_some() {
            saved.already += 1;
            continue;
        }
        let title = title_of(&event.title, "Event without a title");
        let new = New { title, body: event.text(), category: "event", folder, source: "calendar_file", reference: Some(reference), created: None };
        let note = add(vault, new)?;
        saved.kept(vault, &note)?;
    }
    Ok(())
}

fn unzip(vault: &WorkspaceVault, saved: &mut Saved, data: &[u8], folder: &str) -> Result<()> {
    valid(data.len() <= MOST_ZIP, "This ZIP is larger than 25 MB. Unzip it and add the files inside.")?;
    let unreadable = |_| Error::new(422, "This ZIP could not be opened.");
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(unreadable)?;
    valid(archive.len() <= MOST_INSIDE, "This ZIP holds more than 200 files. Unzip it and add the folders you need.")?;
    let mut inside = Vec::new();
    let mut total = 0;
    // Everything is measured before anything is saved. The sizes a ZIP claims are not believed.
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(unreadable)?;
        let path = entry.name().replace('\\', "/");
        if entry.is_dir() || path.split('/').any(|part| part.starts_with('.') || part == "__MACOSX") {
            continue;
        }
        let name = path.rsplit('/').next().unwrap_or_default().to_string();
        let mut bytes = Vec::new();
        entry.take(MOST_FILE as u64 + 1).read_to_end(&mut bytes).map_err(|_| Error::new(422, "A file in this ZIP is damaged or locked with a password."))?;
        total += bytes.len() as u64;
        valid(total <= MOST_UNPACKED, "Unzipped, this is larger than 100 MB. Unzip it and add the folders you need.")?;
        inside.push((name, bytes));
    }
    for (name, bytes) in inside {
        match extract::filename(&name) {
            Ok(name) if extract::extension(&name) == "zip" => saved.refused.push(format!("{name}: A ZIP inside a ZIP is not opened.")),
            Ok(name) if !bytes.is_empty() => one(vault, saved, &name, &bytes, folder)?,
            _ => saved.refused.push(format!("{name}: This file is empty or has a name Mercury cannot keep.")),
        }
    }
    Ok(())
}

/// The heading under which the page of a kept link is written.
const PAGE: &str = "## The page, read on ";
const UNREAD: &str = "## The page was not read";

/// Reads the page of a kept link and writes its title and text into the note. `vault` holds the
/// privacy setting too. A setting that needs a yes comes back as the error it is, so that the
/// person can be asked.
pub async fn read_page(config: Arc<Config>, vault: WorkspaceVault, id: &str) -> Result<PageRead> {
    let note = vault.note(id).map_err(vault_error)?;
    valid(!note.locked, "This note is locked.")?;
    let address = note.source_ref.clone().filter(|_| note.source_app.as_deref() == Some("web_link"));
    let address = address.ok_or_else(|| Error::new(422, "This note is not a saved link."))?;
    let root = config.root().unwrap_or_else(|| vault.root().to_path_buf());
    guard::policy::outbound(Some(&root), &address, true).map_err(|refused| Error::new(403, refused.message))?;
    let act = Act { kind: "web read", destination: &address, outcome: "started", decision: "by hand", ..Act::default() };
    actions::outside(&root, &act)?;
    let read = web::fetch_by_hand(&config, &address).await;
    let day = Local::now().format("%Y-%m-%d");
    // What an earlier try wrote is replaced.
    let link = [PAGE, UNREAD].iter().filter_map(|mark| note.body.find(mark)).min().map_or(note.body.as_str(), |at| &note.body[..at]).trim_end();
    let (body, title, why) = match read {
        Ok(page) => {
            let cut = if page.truncated { "\n\n(The text stops here: a page is kept up to 250,000 characters.)" } else { "" };
            let body = format!("{link}\n\n{PAGE}{day}\n\n{}{cut}\n", page.text.trim());
            let named = note.title.starts_with("Link: ") && !page.title.trim().is_empty();
            (body, named.then(|| title_of(&page.title, &note.title)), String::new())
        }
        Err(failure) => {
            let why = Error::from(failure).message;
            (format!("{link}\n\n{UNREAD}\n\n{why}\n"), None, why)
        }
    };
    let edit = NoteEdit { id: Some(note.id.clone()), title, body: Some(body), version: Some(note.version.clone()), ..Default::default() };
    let saved = vault.save_note(edit).map_err(vault_error)?;
    vault.searchable(&saved.id).map_err(vault_error)?;
    Ok(PageRead { read: why.is_empty(), why, note: saved })
}
