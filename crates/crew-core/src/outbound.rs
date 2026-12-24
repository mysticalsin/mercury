//! What a file or a line holds, looked at before it leaves this computer.

use std::borrow::Cow;
use std::io::{Cursor, Read};
use std::sync::LazyLock;

use regex::Regex;
use zip::ZipArchive;

/// The most text of one file that is looked through, and the most that is unpacked for it.
const MOST_TEXT: usize = 40_000_000;
const MOST_UNPACKED: u64 = 200_000_000;
/// Files inside files, such as a sheet inside a document.
const DEEPEST: usize = 2;
/// Shorter pieces of readable bytes in a file that is not text are chance.
const RUN: usize = 16;

/// What could be read in a file that goes whole.
#[derive(Debug, Default)]
pub struct Inside {
    pub text: String,
    /// The file is a zip, as Office files are, and its parts were unpacked.
    pub packed: bool,
    /// Something in it could not be looked into.
    pub unread: bool,
}

impl Inside {
    fn add(&mut self, text: &str) {
        if self.text.len() + text.len() > MOST_TEXT {
            self.unread = true;
        } else if !text.is_empty() {
            self.text += text;
            // So that nothing is read as going on from one part into the next.
            self.text += "\n.\n";
        }
    }
}

/// Everything of a file that can be read: of a zip each part, with comments and properties.
pub fn inside(data: &[u8]) -> Inside {
    let mut found = Inside::default();
    if data.starts_with(b"PK") {
        unzip(data, 0, &mut { MOST_UNPACKED }, &mut found);
    } else if let Some(text) = plain(data) {
        // A PDF can read as text from end to end and still keep its words packed.
        found.unread = data.starts_with(b"%PDF");
        found.add(&text);
    } else {
        found.unread = true;
        found.add(&runs(data));
    }
    found
}

/// The text of bytes that are one: UTF-8, or UTF-16 that says so with its first two bytes, as Office
/// parts and files saved as "Unicode" may be.
fn plain(data: &[u8]) -> Option<Cow<'_, str>> {
    let wide = |unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = data[2..].chunks_exact(2).map(|two| unit([two[0], two[1]])).collect();
        String::from_utf16(&units).ok().map(Cow::Owned)
    };
    let text = match data {
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        _ => std::str::from_utf8(data).ok().map(Cow::Borrowed),
    };
    text.filter(|text| !text.contains('\0'))
}

/// Pictures and fonts, and what a spreadsheet keeps about a printer: the page says that pictures are
/// not looked into, and the others hold no words of the person's.
fn wordless(name: &str) -> bool {
    const ENDINGS: &[&str] = &["png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "emf", "wmf", "webp", "ttf", "otf", "odttf", "fntdata"];
    let name = name.to_ascii_lowercase();
    name.contains("/printersettings") || name.rsplit_once('.').is_some_and(|(_, ending)| ENDINGS.contains(&ending))
}

/// With `&amp;` and the like read, also inside a tag, where a sheet keeps its name.
fn unescaped(xml: &str) -> Cow<'_, str> {
    quick_xml::escape::unescape(xml).unwrap_or(Cow::Borrowed(xml))
}

/// The readable stretches of bytes that are not text, such as the properties of a PDF.
fn runs(data: &[u8]) -> String {
    let text = String::from_utf8_lossy(data);
    let unreadable = |c: char| c == '\u{FFFD}' || c.is_control() && !matches!(c, '\n' | '\r' | '\t');
    text.split(unreadable).filter(|run| run.len() >= RUN).collect::<Vec<_>>().join("\n.\n")
}

fn unzip(data: &[u8], depth: usize, left: &mut u64, found: &mut Inside) {
    let Ok(mut zip) = ZipArchive::new(Cursor::new(data)) else {
        found.unread = true;
        found.add(&runs(data));
        return;
    };
    found.packed = true;
    found.add(&String::from_utf8_lossy(zip.comment()));
    for at in 0..zip.len() {
        // A part with a password of its own cannot be opened.
        let Ok(mut entry) = zip.by_index(at) else {
            found.unread = true;
            continue;
        };
        found.add(entry.name());
        found.add(entry.comment());
        let mut part = Vec::new();
        let read = (&mut entry).take(*left + 1).read_to_end(&mut part);
        if read.is_err() || part.len() as u64 > *left {
            found.unread = true;
            continue;
        }
        *left -= part.len() as u64;
        if part.starts_with(b"PK\x03\x04") {
            if depth < DEEPEST {
                unzip(&part, depth + 1, left, found);
            } else {
                found.unread = true;
            }
        } else if let Some(text) = plain(&part) {
            // Some programs put a mark of the encoding before the first tag.
            if text.trim_start_matches('\u{feff}').trim_start().starts_with('<') {
                found.add(&unescaped(&text));
                found.add(&words(&text));
            } else {
                found.add(&text);
            }
        } else {
            found.unread |= !wordless(entry.name());
            found.add(&runs(&part));
        }
    }
}

/// The words of an XML part as a reader sees them: the runs of a word joined, paragraphs and cells
/// apart.
fn words(xml: &str) -> String {
    let (mut out, mut rest) = (String::new(), xml);
    while let Some(at) = rest.find('<') {
        out += &rest[..at];
        let end = rest[at..].find('>').map_or(rest.len(), |end| at + end + 1);
        let tag = rest[at + 1..end].trim_end_matches(['>', '/']);
        let name = tag.trim_start_matches('/').split_whitespace().next().unwrap_or("");
        let name = name.rsplit(':').next().unwrap_or("");
        let apart = matches!(name, "tab" | "br" | "cr" | "s" | "line-break")
            || tag.starts_with('/') && matches!(name, "p" | "si" | "c" | "tc" | "tr" | "row" | "h" | "li" | "div" | "td");
        if apart {
            out.push(' ');
        }
        rest = &rest[end..];
    }
    out += rest;
    unescaped(&out).into_owned()
}

/// Whether a line looks as if it gives away a password or a key that has no shape of its own. Such a
/// line is only left unticked before it is sent: what a person typed is never rewritten.
pub fn looks_secret(line: &str) -> bool {
    static ASSIGNED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?i)(password|passwd|passphrase|pwd|senha|contraseña|mot de passe|secret|secret[_-]?access[_-]?key|api[_ -]?key|access[_-]?key|token)["']?\s*[:=]\s*["']?[^\s"'\[][^\s"']{5,}["']?[,;]?\s*$"#,
        )
        .expect("assignment pattern")
    });
    static BEARER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\bbearer\s+([a-z0-9._~+/=-]{16,})").expect("bearer pattern"));
    let bearer = || BEARER.captures_iter(line).any(|found| found[1].bytes().any(|b| b.is_ascii_digit()));
    ASSIGNED.is_match(line) || bearer()
}
