//! Evernote's `.enex` files: one note each, with the files that are attached to it.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{NaiveDateTime, SecondsFormat};

use super::{File, Found, Item, ending, folder, hash, invalid, title};
use crate::connectors::documents::html_text;
use super::Result;

/// What stands between the next `<name ...>` and its `</name>`, and what follows. An export of
/// Evernote never puts an element inside one of the same name.
fn element<'a>(xml: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    let open = format!("<{name}");
    let mut from = 0;
    loop {
        let at = from + xml[from..].find(&open)?;
        let after = &xml[at + open.len()..];
        if !after.starts_with(['>', ' ', '\n', '\r', '\t', '/']) {
            from = at + open.len();
            continue;
        }
        let start = at + open.len() + after.find('>')? + 1;
        if xml[..start].ends_with("/>") {
            return Some(("", &xml[start..]));
        }
        let close = format!("</{name}>");
        // The closing tag is looked for outside sections of plain characters.
        let mut end = start;
        loop {
            let rest = &xml[end..];
            let found = rest.find(&close)?;
            match rest[..found].find("<![CDATA[") {
                Some(section) => end += section + rest[section..].find("]]>")? + 3,
                None => {
                    end += found;
                    return Some((&xml[start..end], &xml[end + close.len()..]));
                }
            }
        }
    }
}

/// The text of an element, with its plain sections and the five entities of XML.
fn text(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    let entities = |part: &str| part.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
    while let Some(at) = rest.find("<![CDATA[") {
        out += &entities(&rest[..at]);
        let section = &rest[at + 9..];
        let end = section.find("]]>").unwrap_or(section.len());
        out += &section[..end];
        rest = section.get(end + 3..).unwrap_or("");
    }
    out + &entities(rest)
}

fn field(note: &str, name: &str) -> String {
    element(note, name).map(|(value, _)| text(value).trim().to_string()).unwrap_or_default()
}

/// `20260105T143000Z`.
fn moment(value: &str) -> Option<String> {
    let time = NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%SZ").ok()?;
    Some(time.and_utc().to_rfc3339_opts(SecondsFormat::Secs, true))
}

/// The note's own markup as words. Boxes to tick stay boxes to tick.
fn words(content: &str) -> String {
    let ticked = content.replace("<en-todo checked=\"true\"/>", "[x] ").replace("<en-todo checked=\"false\"/>", "[ ] ").replace("<en-todo/>", "[ ] ");
    html_text(&ticked)
}

pub(super) fn read(files: &[File]) -> Result<Found> {
    let mut found = Found { kind: "Evernote", ..Found::default() };
    for file in files.iter().filter(|f| ending(&f.path) == "enex") {
        let Ok(xml) = std::str::from_utf8(&file.data) else { return invalid("This .enex file is not readable. Export it again.") };
        if !xml.contains("<en-export") {
            return invalid("This .enex file is not an export of Evernote.");
        }
        let name = file.path.rsplit('/').next().unwrap_or_default();
        let book = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        let mut rest = xml;
        while let Some((note, after)) = element(rest, "note") {
            rest = after;
            let content = field(note, "content");
            let heading = title(&field(note, "title"), "Note without a title");
            let created = field(note, "created");
            let mut tags = Vec::new();
            let mut more = note;
            while let Some((tag, after)) = element(more, "tag") {
                tags.push(text(tag).trim().to_string());
                more = after;
            }
            let mut attached = Vec::new();
            let mut more = note;
            while let Some((resource, after)) = element(more, "resource") {
                more = after;
                let data: String = field(resource, "data").split_whitespace().collect();
                let Ok(data) = STANDARD.decode(data) else {
                    found.skipped.push(format!("A file attached to {heading} is damaged and was left out."));
                    continue;
                };
                let mut name = field(resource, "file-name");
                if name.is_empty() {
                    let kind = field(resource, "mime");
                    let kind = kind.rsplit('/').next().filter(|k| k.chars().all(|c| c.is_ascii_alphanumeric()));
                    name = format!("attached {}.{}", attached.len() + 1, kind.unwrap_or("bin"));
                }
                attached.push((name, data));
            }
            found.items.push(Item {
                key: hash(&format!("{heading}\n{created}\n{content}")),
                title: heading,
                folder: folder(&["Evernote", book]),
                body: words(&content),
                category: "note",
                tags,
                created: moment(&created),
                updated: moment(&field(note, "updated")),
                files: attached,
                ..Item::default()
            });
        }
    }
    Ok(found)
}
