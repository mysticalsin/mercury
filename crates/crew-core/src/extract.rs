//! Reads the text of a chosen file on this computer, within limits. Uploaded pages and code stay text.

use std::io::Cursor;
use std::path::Path;

use image::{ImageFormat, ImageReader};
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::connectors::documents;
use workspace_core::reading::Why;

use crate::entry::clip;
use crate::{Error, Result, office, valid};

pub const TEXT_LIMIT: usize = 250_000;
const MB: f64 = 1_000_000.0;
const DOCUMENTS: &[&str] = &["pdf", "docx", "pptx", "xlsx", "pages", "doc", "ppt", "xls", "odt", "rtf"];
const TEXT: &[&str] = &[
    "csv", "tsv", "md", "txt", "json", "yaml", "yml", "html", "htm", "xml", "svg", "css", "js", "ts", "jsx", "tsx",
    "cpp", "h", "c", "go", "py", "rb", "java", "swift", "sql", "sh", "rs", "log", "toml", "ini", "scala", "kt", "lua",
    "php", "vue", "svelte", "patch", "tex",
];

/// Where a file is going. Each place has its own size limit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    Chat,
    Brain,
    #[default]
    Library,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub text: String,
    pub notice: String,
    /// Why the words of a document could not be read. The notice says it.
    pub unreadable: Option<Why>,
    pub format: String,
    pub mime: String,
    pub size: usize,
    /// `Images`, `Audio`, `Video`, `Documents`, `Text and code` or `Other`.
    pub kind: String,
}

impl Details {
    /// The fields an artifact stores.
    pub fn fields(&self) -> Value {
        json!({"text": self.text, "notice": self.notice, "fileFormat": self.format, "mime": self.mime,
            "size": self.size, "type": self.kind})
    }
}

pub fn filename(name: &str) -> Result<String> {
    let clean = name.trim();
    let safe = !clean.is_empty()
        && clean.chars().count() <= 180
        && clean != "."
        && clean != ".."
        && !name.chars().any(|c| matches!(c, '/' | '\\' | '\0'..='\x1f' | '\x7f'));
    valid(safe, "Use a simple file name without folders.")?;
    Ok(clean.to_string())
}

const UNKNOWN: &str =
    "Mercury does not know this kind of file. It only keeps it: no agent reads it, and nothing here opens or runs it.";

/// A text kind whose words can be read. A file without an ending counts when it really is text.
fn readable(extension: &str, data: &[u8]) -> bool {
    if extension.is_empty() {
        return std::str::from_utf8(data).is_ok_and(|text| !text.contains('\0'));
    }
    TEXT.contains(&extension)
}

/// Lowercase, without the dot. Empty when the name has none.
pub fn extension(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn image_type(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

fn media_type(extension: &str) -> Option<(&'static str, &'static str)> {
    Some(match extension {
        "mp3" => ("Audio", "audio/mpeg"),
        "m4a" => ("Audio", "audio/mp4"),
        "wav" => ("Audio", "audio/wav"),
        "ogg" => ("Audio", "audio/ogg"),
        "flac" => ("Audio", "audio/flac"),
        "aac" => ("Audio", "audio/aac"),
        "mp4" | "m4v" => ("Video", "video/mp4"),
        "webm" => ("Video", "video/webm"),
        "mov" => ("Video", "video/quicktime"),
        "ogv" => ("Video", "video/ogg"),
        _ => return None,
    })
}

/// The real type of a picture whose contents can be decoded.
fn read_image(data: &[u8]) -> Result<&'static str> {
    const LARGE: &str = "Use an image under 32 megapixels.";
    let refused = || Error::new(422, "This image can’t be decoded. Try a smaller PNG, JPEG, GIF, or WebP.");
    let fits = |width: u32, height: u32| (1..=32_000_000).contains(&(u64::from(width) * u64::from(height)));
    if let [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', w0, w1, h0, h1, _, _, _, ..] = data {
        let (width, height) = (u16::from_le_bytes([*w0, *w1]), u16::from_le_bytes([*h0, *h1]));
        valid(fits(width.into(), height.into()), LARGE)?;
        return Ok("image/gif");
    }
    let open = || ImageReader::new(Cursor::new(data)).with_guessed_format().map_err(|_| refused());
    let mime = match open()?.format() {
        Some(ImageFormat::Png) => "image/png",
        Some(ImageFormat::Jpeg) => "image/jpeg",
        Some(ImageFormat::WebP) => "image/webp",
        _ => return Err(refused()),
    };
    // The size is read from the header first, so a small file cannot unpack into gigabytes.
    let (width, height) = open()?.into_dimensions().map_err(|_| refused())?;
    valid(fits(width, height), LARGE)?;
    open()?.decode().map_err(|_| refused())?;
    Ok(mime)
}

fn document(data: &[u8], extension: &str) -> std::result::Result<String, Why> {
    let pdf = |data: &[u8]| documents::pdf_start(data, 150, TEXT_LIMIT * 4);
    match extension {
        "pdf" => pdf(data),
        "docx" | "xlsx" | "pptx" | "odt" => office::read(data, extension, TEXT_LIMIT),
        "pages" => office::quick_look(data)?.map_or_else(|| Ok(String::new()), |preview| pdf(&preview)),
        "rtf" => Ok(documents::strip_rtf(&String::from_utf8_lossy(data))),
        _ => Ok(String::new()),
    }
}

/// The most megabytes a file may have. Pictures have lower limits, because a model receives them whole.
fn limit(purpose: Purpose, image: bool) -> f64 {
    match (purpose, image) {
        (Purpose::Chat, true) => 5.0,
        (Purpose::Brain, true) => 3.75,
        (Purpose::Chat, false) => 10.0,
        (Purpose::Brain, false) => 50.0,
        (Purpose::Library, _) => 100.0,
    }
}

/// Why the Brain cannot read a format, with what to do about it.
pub fn save_as(format: &str) -> Option<&'static str> {
    Some(match format {
        "doc" => "Old Word files are not read. Save it as a .docx file.",
        "xls" => "Old Excel files are not read. Save it as an .xlsx file.",
        "ppt" => "Old PowerPoint files are not read. Save it as a .pptx file.",
        "zip" => "ZIP files are not read. Unzip it and add the documents inside.",
        _ => return None,
    })
}

pub fn inspect(name: &str, data: &[u8], purpose: Purpose) -> Result<Details> {
    let format = extension(&filename(name)?);
    if let Some(why) = save_as(&format).filter(|_| purpose == Purpose::Brain) {
        return Err(Error::new(422, why));
    }
    let image = image_type(&format);
    let limit = limit(purpose, image.is_some());
    valid(!data.is_empty() && data.len() as f64 <= limit * MB, &format!("Choose a nonempty file up to {limit} MB."))?;
    let mut found =
        Details { mime: "application/octet-stream".into(), size: data.len(), format: format.clone(), ..Details::default() };
    if let Some(expected) = image {
        let mime = read_image(data)?;
        valid(mime == expected, "Check the image extension.")?;
        (found.kind, found.mime) = ("Images".into(), mime.into());
    } else if let Some((kind, mime)) = media_type(&format) {
        valid(purpose != Purpose::Brain, "Add a document, note or image to the Brain.")?;
        (found.kind, found.mime) = (kind.into(), mime.into());
    } else if DOCUMENTS.contains(&format.as_str()) {
        found.kind = "Documents".into();
        if format == "pdf" {
            found.mime = "application/pdf".into();
        }
        match document(data, &format) {
            Ok(text) => found.text = text.trim().into(),
            Err(why) => (found.notice, found.unreadable) = (why.sentence().into(), Some(why)),
        }
    } else if purpose == Purpose::Library && !readable(&format, data) {
        // Kept and downloaded, and never opened, run or read.
        found.kind = "Other".into();
        found.notice = UNKNOWN.into();
    } else if format.is_empty() || TEXT.contains(&format.as_str()) {
        let text = std::str::from_utf8(data).map_err(|_| Error::new(422, "Use UTF-8 text."))?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        valid(!text.contains('\0'), "Use a plain text file.")?;
        let page = matches!(format.as_str(), "html" | "htm") && purpose == Purpose::Brain;
        found.text = if page { documents::html_text(text) } else { text.into() };
        (found.kind, found.mime) = ("Text and code".into(), "text/plain".into());
    } else {
        return Err(Error::new(422, "This file type is unavailable."));
    }
    if found.text.chars().count() > TEXT_LIMIT {
        found.text = clip(&found.text, TEXT_LIMIT);
        found.notice = "Only the first 250,000 characters are searchable.".into();
    }
    if found.kind == "Documents" && found.text.is_empty() && found.unreadable.is_none() {
        found.notice = "No readable text. Download the file or add a note.".into();
    }
    Ok(found)
}
