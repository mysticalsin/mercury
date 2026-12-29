//! The words in a file, so that a picture, a scanned page or a document that is kept can be found.
//! Text and PDF pages are read here. Office files and pictures need a reader that a program lends:
//! only the Mac app has one for pictures, Apple's own.

use std::sync::OnceLock;

use crate::connectors::documents;
use crate::reading::Why;

/// Reads a picture, or with `true` the pages of a scanned PDF.
pub type Eye = fn(&[u8], bool) -> Option<String>;
/// Reads a Word, Excel, PowerPoint or OpenDocument file, named by its ending.
pub type Office = fn(&[u8], &str) -> Result<String, Why>;

static EYE: OnceLock<Eye> = OnceLock::new();
static OFFICE: OnceLock<Office> = OnceLock::new();

/// The most characters taken from one file.
const MOST: usize = 200_000;
const PICTURES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "heic", "tif", "tiff", "bmp"];

pub fn set_eye(eye: Eye) {
    let _ = EYE.set(eye);
}

pub fn set_office(reader: Office) {
    let _ = OFFICE.set(reader);
}

/// Whether pictures and scanned pages can be read here.
pub fn can_see() -> bool {
    EYE.get().is_some()
}

pub fn is_picture(ending: &str) -> bool {
    PICTURES.contains(&ending)
}

fn some(text: String) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(MOST).collect())
}

/// The words seen in a picture or on scanned pages.
pub fn seen(data: &[u8], pdf: bool) -> Option<String> {
    EYE.get().and_then(|eye| eye(data, pdf)).and_then(some)
}

/// Whether [`of`] has everything it needs for a file with this ending. A PDF with text of its own
/// needs nothing, a scanned one needs the eye.
pub fn can_read(ending: &str) -> bool {
    match ending {
        "docx" | "xlsx" | "pptx" | "odt" => OFFICE.get().is_some(),
        "pdf" => can_see(),
        picture if is_picture(picture) => can_see(),
        _ => true,
    }
}

/// The words of a file with this ending, or `None` when it has none that can be read here.
pub fn of(data: &[u8], ending: &str) -> Option<String> {
    read(data, ending).ok().flatten()
}

/// What to tell about a document that could not be read, when it is added.
pub fn problem(data: &[u8], name: &str) -> Option<&'static str> {
    let ending = name.rsplit_once('.').map(|(_, ending)| ending.to_ascii_lowercase()).unwrap_or_default();
    // Pictures are left to the index: looking at one takes a while.
    let why = match ending.as_str() {
        // The Mac may still read a PDF that this reader calls damaged.
        "pdf" => match documents::pdf_start(data, 150, MOST * 4).err() {
            Some(Why::Damaged) => read(data, &ending).err(),
            why => why,
        },
        "docx" | "xlsx" | "pptx" | "odt" => OFFICE.get().and_then(|office| office(data, &ending).err()),
        _ => None,
    };
    why.map(Why::sentence)
}

/// Like [`of`], and says why a file could not be read.
pub fn read(data: &[u8], ending: &str) -> Result<Option<String>, Why> {
    let text = |bytes: &[u8]| std::str::from_utf8(bytes).ok().filter(|t| !t.contains('\0')).map(|t| t.trim_start_matches('\u{feff}').to_string());
    Ok(match ending {
        // Scanned pages have no text of their own.
        "pdf" => match documents::pdf_start(data, 150, MOST * 4) {
            Ok(text) => some(text).or_else(|| seen(data, true)),
            // What this reader does not understand the Mac may still. A file that stopped the
            // reader, filled it or asks for a password is never handed on.
            Err(Why::Damaged) => Some(seen(data, true).ok_or(Why::Damaged)?),
            Err(why) => return Err(why),
        },
        "rtf" => some(documents::strip_rtf(&String::from_utf8_lossy(data))),
        "html" | "htm" => text(data).map(|t| documents::html_text(&t)).and_then(some),
        "txt" | "md" | "csv" | "tsv" | "json" | "yaml" | "yml" | "xml" | "log" | "ics" => text(data).and_then(some),
        // The message, not its headers and encoded parts.
        "eml" => crate::mime::mail(data).map(|mail| mail.text()).and_then(some),
        "docx" | "xlsx" | "pptx" | "odt" => match OFFICE.get() {
            Some(office) => some(office(data, ending)?),
            None => None,
        },
        picture if is_picture(picture) => seen(data, false),
        _ => None,
    })
}
