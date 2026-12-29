//! Writes a page or a new document as a Word, Excel, PowerPoint or PDF file.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::error::{Error, Result};

mod formula;
pub(crate) mod make;
mod markdown;
mod pdf;
mod web;
pub use web::{style_source, web_page};
mod sheet;
mod slides;
mod word;

pub(crate) use sheet::{Sheet, workbook};

/// The first line of every part of an Office file.
const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
/// Where the relationship and content type names of Office files start.
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
const LINK: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const OFFICE: &str = "application/vnd.openxmlformats-officedocument";

/// An Office file from its parts. Parts that start with `<` get the XML line, others go in as they are.
fn zipped(parts: Vec<(String, Vec<u8>)>) -> Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    for (name, content) in parts {
        zip.start_file(name, SimpleFileOptions::default()).map_err(failed)?;
        if content.first() == Some(&b'<') {
            zip.write_all(HEAD.as_bytes()).map_err(failed)?;
        }
        zip.write_all(&content).map_err(failed)?;
    }
    Ok(zip.finish().map_err(failed)?.into_inner())
}

/// The list of what each part is. `overrides` pairs a part with its type without the common start.
fn content_types(defaults: &[(&str, &str)], overrides: &[(String, String)]) -> (String, Vec<u8>) {
    let mut out = format!(
        "<Types xmlns=\"{PACKAGE}/content-types\"><Default Extension=\"rels\" \
         ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>"
    );
    for (ending, kind) in defaults {
        let _ = write!(out, "<Default Extension=\"{ending}\" ContentType=\"{kind}\"/>");
    }
    for (part, kind) in overrides {
        let _ = write!(out, "<Override PartName=\"/{part}\" ContentType=\"{OFFICE}.{kind}+xml\"/>");
    }
    ("[Content_Types].xml".into(), (out + "</Types>").into_bytes())
}

/// The relationships of one part, numbered from `rId1` in the order given.
fn relations(name: &str, links: &[(&str, String)]) -> (String, Vec<u8>) {
    let mut out = format!("<Relationships xmlns=\"{PACKAGE}/relationships\">");
    for (index, (kind, target)) in links.iter().enumerate() {
        let id = index + 1;
        let _ = write!(out, "<Relationship Id=\"rId{id}\" Type=\"{LINK}/{kind}\" Target=\"{}\"/>", xml(target));
    }
    (name.into(), (out + "</Relationships>").into_bytes())
}

fn failed<E>(_: E) -> Error {
    Error::new(500, "This file could not be prepared.")
}

/// Text that is safe inside XML. Control characters have no form there, so they are left out.
fn xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\t' => out += "    ",
            '\0'..='\x1f' | '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// A text as it is written, one paragraph for each line.
pub fn word(title: &str, text: &str) -> Result<Vec<u8>> {
    word::plain(title, text)
}

/// The same as a PDF.
pub fn pdf(title: &str, text: &str) -> Result<Vec<u8>> {
    pdf::plain(title, text)
}

/// The blocks of a page as it is shown: without the line that makes it slides, and without a first
/// heading that only says the title again.
fn page_blocks(title: &str, text: &str) -> Vec<markdown::Block> {
    let text = match text.split_once('\n') {
        Some((first, rest)) if matches!(first.trim_end(), "#!slides" | "#!play") => rest,
        _ => text,
    };
    let mut blocks = markdown::blocks(text);
    let repeated = matches!(blocks.first(), Some(markdown::Block::Heading(_, runs))
        if runs.iter().map(|run| run.text.as_str()).collect::<String>().to_lowercase() == title.trim().to_lowercase());
    if repeated {
        blocks.remove(0);
    }
    blocks
}

/// A page as a Word document: its headings, lists and tables.
pub(crate) fn page_word(title: &str, text: &str) -> Result<Vec<u8>> {
    word::rich(title, &page_blocks(title, text))
}

/// A page as a PDF, made from the same blocks.
pub(crate) fn page_pdf(title: &str, text: &str) -> Result<Vec<u8>> {
    pdf::rich(title, &page_blocks(title, text))
}
