//! Folders of files: Obsidian vaults and folders a person chose.

use std::collections::BTreeMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use chrono::{DateTime, SecondsFormat, Utc};

use super::{ConnectorError, Found, Result, Source, Text};
use crate::files::{Problem, ReadError, Reader, Stamp, list};
use crate::format::{fm_str, fm_str_list, safe_filename, split_frontmatter};

const MOST_BYTES: u64 = 25 * 1024 * 1024;
const MOST_TEXT: usize = 2 * 1024 * 1024;
const NOTES: &[&str] = &[".md"];
const FILES: &[&str] = &[".md", ".markdown", ".txt", ".csv", ".tsv", ".json", ".rtf", ".html", ".htm", ".pdf"];
/// Folders of generated files.
const GENERATED: &[&str] = &["node_modules", "target", "__pycache__", "venv"];

struct Folders {
    app: String,
    obsidian: bool,
    /// The start of every reference to a file in it, and the folder.
    roots: Vec<(String, PathBuf)>,
    /// The vault itself, whose files must not be copied into it.
    vault: PathBuf,
    reader: Reader,
    known: BTreeMap<String, (PathBuf, Stamp)>,
}

pub(super) fn open(id: &str, name: &str, paths: &[PathBuf], vault: &Path) -> Result<Box<dyn Source>> {
    let obsidian = id == "obsidian";
    let mut roots: Vec<(String, PathBuf)> = Vec::new();
    for path in paths {
        let canonical = fs::canonicalize(path).map_err(|e| ConnectorError::opening(name, path, &e, false))?;
        if let Some(reason) = crate::tenant::is_blocked_host_path(&canonical) {
            return Err(ConnectorError::failed(reason));
        }
        fs::read_dir(&canonical).map_err(|e| ConnectorError::opening(name, path, &e, false))?;
        let key = if obsidian { format!("obsidian:{}", folder_name(path)) } else { format!("local:{}", path.display()) };
        if roots.iter().all(|(_, known)| known != path) {
            let same = roots.iter().filter(|(k, _)| *k == key || k.starts_with(&format!("{key} "))).count();
            roots.push((if same == 0 { key } else { format!("{key} {}", same + 1) }, path.clone()));
        }
    }
    let vault = fs::canonicalize(vault).unwrap_or_else(|_| vault.to_path_buf());
    Ok(Box::new(Folders { app: name.into(), obsidian, roots, vault, reader: Reader::default(), known: BTreeMap::new() }))
}

fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(|| "Files".into(), |n| safe_filename(&n.to_string_lossy(), "Files"))
}

impl Source for Folders {
    fn items(&mut self) -> Result<Found> {
        let mut out = Found::default();
        for (key, root) in &self.roots {
            let listing = list(root, &[""], if self.obsidian { NOTES } else { FILES }, &mut self.reader);
            let place = |rel: &str| if rel.is_empty() { key.clone() } else { format!("{key}/{rel}") };
            out.problems.extend(listing.problems.into_iter().map(|p| Problem { path: place(&p.path), reason: p.reason }));
            if listing.files.is_empty() {
                out.empty.push(key.clone());
            }
            let real = fs::canonicalize(root).unwrap_or_else(|_| root.clone());
            for (rel, stamp) in listing.files {
                if real.join(&rel).starts_with(&self.vault) || rel.split('/').any(|part| GENERATED.contains(&part)) {
                    continue;
                }
                if stamp.size > MOST_BYTES {
                    out.problems.push(Problem { path: place(&rel), reason: "This file is larger than 25 MB.".into() });
                    continue;
                }
                out.items.insert(place(&rel), format!("{}:{}:{}", stamp.modified, stamp.size, stamp.inode));
                self.known.insert(place(&rel), (root.join(&rel), stamp));
            }
        }
        Ok(out)
    }

    fn read(&mut self, reference: &str) -> Result<Option<Text>> {
        let Some((path, stamp)) = self.known.get(reference) else { return Ok(None) };
        let bytes = self.reader.read(path).map_err(|e| match e {
            ReadError::Gone => ConnectorError::failed("This file was moved while it was being read."),
            ReadError::Skipped(reason) => ConnectorError::failed(reason),
        })?;
        let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let raw = if ending == "pdf" { pdf_text(&bytes)? } else { decode(&bytes)? };
        let mut tags = vec![if self.obsidian { "obsidian".to_string() } else { ending.clone() }];
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut title = stem;
        let mut body = match ending.as_str() {
            "rtf" => strip_rtf(&raw),
            "html" | "htm" => html_text(&raw),
            "md" | "markdown" => {
                let (front, body) = split_frontmatter(&raw);
                tags.extend(fm_str_list(&front, "tags").into_iter().map(|t| t.trim_start_matches('#').to_string()));
                title = fm_str(&front, "title").filter(|t| !t.trim().is_empty()).unwrap_or(title);
                body.to_string()
            }
            "csv" | "tsv" | "json" => format!("```{ending}\n{}\n```", raw.trim()),
            _ => raw,
        };
        if body.trim().is_empty() || body.trim() == format!("```{ending}\n\n```") {
            return Ok(None);
        }
        if body.len() > MOST_TEXT {
            let end = (0..=MOST_TEXT).rev().find(|i| body.is_char_boundary(*i)).unwrap_or(0);
            body.truncate(end);
            body += "\n\n(The rest of this file is too long to copy.)";
        }
        let (key, root) = self.roots.iter().rev().find(|(key, _)| reference.strip_prefix(key.as_str()).is_some_and(|r| r.starts_with('/'))).expect("a known folder");
        let inside = path.strip_prefix(root).ok().and_then(Path::parent).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
        let top = if self.obsidian { key.trim_start_matches("obsidian:").to_string() } else { folder_name(root) };
        let folder: Vec<String> = [self.app.as_str(), &top].into_iter().chain(inside.split('/')).filter(|p| !p.is_empty()).map(|p| safe_filename(p, "Files")).collect();
        Ok(Some(Text {
            title,
            folder: folder.join("/"),
            body,
            tags,
            category: if self.obsidian { "obsidian" } else { "file" },
            created: None,
            updated: DateTime::<Utc>::from_timestamp_nanos(stamp.modified).to_rfc3339_opts(SecondsFormat::Secs, true).into(),
        }))
    }
}

/// UTF-8, or UTF-16 with its mark as Windows programs write it.
fn decode(bytes: &[u8]) -> Result<String> {
    let wide = |from: fn([u8; 2]) -> u16| String::from_utf16(&bytes[2..].as_chunks::<2>().0.iter().map(|&b| from(b)).collect::<Vec<_>>()).ok();
    let text = match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => std::str::from_utf8(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)).ok().map(str::to_string),
    };
    text.filter(|t| !t.contains('\0')).ok_or_else(|| ConnectorError::failed("This file is not text."))
}

/// The text of a PDF. Scanned pages have none.
pub fn pdf_text(bytes: &[u8]) -> Result<String> {
    // The PDF reader panics on some damaged files.
    let read = catch_unwind(AssertUnwindSafe(|| pdf_extract::extract_text_from_mem(bytes)));
    match read {
        Ok(Ok(text)) => Ok(text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n")),
        _ => Err(ConnectorError::failed("The text of this PDF could not be read. It may be protected or damaged.")),
    }
}

/// The text of the first `pages` pages of a PDF, a little over `limit` bytes at most.
pub fn pdf_start(bytes: &[u8], pages: u32, limit: usize) -> Result<String> {
    // The PDF reader panics on some damaged files.
    let read = catch_unwind(AssertUnwindSafe(|| -> std::result::Result<String, pdf_extract::OutputError> {
        let mut document = pdf_extract::Document::load_mem(bytes)?;
        if document.is_encrypted() {
            document.decrypt("")?;
        }
        let mut text = String::new();
        for page in 1..=pages.min(document.get_pages().len() as u32) {
            if text.len() > limit {
                break;
            }
            pdf_extract::output_doc_page(&document, &mut pdf_extract::PlainTextOutput::new(&mut text), page)?;
        }
        Ok(text)
    }));
    match read {
        Ok(Ok(text)) => Ok(text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n")),
        _ => Err(ConnectorError::failed("The text of this PDF could not be read. It may be protected or damaged.")),
    }
}

/// The text of an RTF document.
pub fn strip_rtf(input: &str) -> String {
    /// Groups that hold fonts, colours and other settings instead of text.
    const SETTINGS: &[&str] = &["fonttbl", "colortbl", "stylesheet", "info", "pict", "expandedcolortbl", "listtable", "listoverridetable", "header", "footer", "generator"];
    let mut out = String::with_capacity(input.len());
    let mut hidden = vec![false];
    let mut skip = 0usize;
    let mut fallback = vec![1usize];
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        let show = !hidden.last().copied().unwrap_or(false);
        match c {
            '{' => {
                hidden.push(!show);
                fallback.push(*fallback.last().unwrap_or(&1));
            }
            // A damaged file can close more groups than it opened.
            '}' if hidden.len() > 1 => {
                hidden.pop();
                fallback.pop();
            }
            '}' => {}
            '\r' | '\n' => {}
            '\\' => match chars.peek().copied() {
                Some(c @ ('\\' | '{' | '}')) => {
                    chars.next();
                    if show {
                        out.push(c);
                    }
                }
                Some('\r' | '\n') => {
                    chars.next();
                    if show {
                        out.push('\n');
                    }
                }
                Some('*') => {
                    chars.next();
                    if let Some(last) = hidden.last_mut() {
                        *last = true;
                    }
                }
                Some('\'') => {
                    chars.next();
                    let code: String = chars.by_ref().take(2).collect();
                    if skip > 0 {
                        skip -= 1;
                    } else if show {
                        out.extend(u8::from_str_radix(&code, 16).ok().map(windows_1252));
                    }
                }
                Some(c) if c.is_ascii_alphabetic() => {
                    let mut word = String::new();
                    while let Some(c) = chars.next_if(char::is_ascii_alphabetic) {
                        word.push(c);
                    }
                    let mut number = String::new();
                    while let Some(c) = chars.next_if(|c| c.is_ascii_digit() || *c == '-') {
                        number.push(c);
                    }
                    chars.next_if_eq(&' ');
                    match word.as_str() {
                        _ if SETTINGS.contains(&word.as_str()) => *hidden.last_mut().expect("a group") = true,
                        "uc" => *fallback.last_mut().expect("a group") = number.parse().unwrap_or(1),
                        "u" if show => {
                            let code = number.parse::<i32>().unwrap_or(0).rem_euclid(65_536) as u32;
                            out.extend(char::from_u32(code));
                            skip = *fallback.last().unwrap_or(&1);
                        }
                        "par" | "line" | "row" if show => out.push('\n'),
                        "tab" | "cell" if show => out.push('\t'),
                        "emdash" | "endash" if show => out.push('-'),
                        "bullet" if show => out.push('•'),
                        "lquote" | "rquote" if show => out.push('\''),
                        "ldblquote" | "rdblquote" if show => out.push('"'),
                        _ => {}
                    }
                }
                Some('~') => {
                    chars.next();
                    if show {
                        out.push(' ');
                    }
                }
                _ => drop(chars.next()),
            },
            _ if skip > 0 => skip -= 1,
            c if show => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn windows_1252(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    if (0x80..0xa0).contains(&byte) { HIGH[usize::from(byte - 0x80)] } else { char::from(byte) }
}

/// The visible text of an HTML page, one line for each block.
pub fn html_text(input: &str) -> String {
    const BLOCKS: &[&str] = &["p", "div", "br", "li", "tr", "h1", "h2", "h3", "h4", "h5", "h6", "section", "article", "blockquote", "pre", "table", "ul", "ol"];
    let mut out = String::new();
    let mut rest = input;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let Some(end) = rest.find('>') else { break };
        let tag = rest[..end].trim_start_matches('/');
        let name = tag.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or_default().to_ascii_lowercase();
        let opens = !rest.starts_with('/');
        rest = &rest[end + 1..];
        if opens && matches!(name.as_str(), "script" | "style" | "head" | "svg" | "template") {
            let close = format!("</{name}");
            let found = rest.as_bytes().windows(close.len()).position(|w| w.eq_ignore_ascii_case(close.as_bytes()));
            rest = found.map_or("", |at| &rest[at..]);
        } else if BLOCKS.contains(&name.as_str()) {
            out.push('\n');
            if opens && name == "li" {
                out.push_str("- ");
            }
        }
    }
    out.push_str(rest);
    let text = entities(&out);
    text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty() && l != "-").collect::<Vec<_>>().join("\n")
}

fn entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        let known = end.and_then(|end| {
            let name = &rest[1..end];
            Some(match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = number.strip_prefix(['x', 'X']).map_or_else(|| number.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok());
                    char::from_u32(code?)?
                }
            })
        });
        match (known, end) {
            (Some(c), Some(end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}
