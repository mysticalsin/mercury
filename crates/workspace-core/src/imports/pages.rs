//! A folder of Markdown, also the Notion export, which is one with long codes in its names.
//! The tree of pages becomes folders, and links between pages stay links.

use std::collections::{HashMap, HashSet};

use super::{File, Found, Item, ending, folder, hash, title};
use crate::format::{fm_str, fm_str_list, split_frontmatter};

/// A name without the 32 characters Notion puts behind it, and those characters.
fn coded(name: &str) -> (&str, Option<&str>) {
    let cut = name.len().checked_sub(33).filter(|at| name.is_char_boundary(*at));
    match cut.map(|at| (&name[..at], &name[at..])) {
        Some((plain, code)) if code.starts_with(' ') && code[1..].bytes().all(|b| b.is_ascii_hexdigit()) => (plain, Some(&code[1..])),
        _ => (name, None),
    }
}

fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// `%20` and the like back into what they stand for.
fn decoded(link: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut rest = link.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let hex = [rest.next()?, rest.next()?];
            bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

/// Where a link in the page at `from` leads, as a path inside the export.
fn target(from: &str, link: &str) -> Option<String> {
    if link.contains("://") || link.starts_with(['#', '/']) || link.starts_with("mailto:") {
        return None;
    }
    let link = decoded(link.split(['#', '?']).next()?)?;
    let mut parts: Vec<&str> = split(from).0.split('/').filter(|p| !p.is_empty()).collect();
    for part in link.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// Rewrites `[words](path)` to a link between notes, and takes along the pictures a page shows.
fn linked(path: &str, body: &str, pages: &HashMap<&str, String>, others: &HashMap<&str, &File>, taken: &mut Vec<(String, Vec<u8>)>, used: &mut HashSet<String>) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some(at) = rest.find("](") {
        let Some(open) = rest[..at].rfind('[') else {
            out += &rest[..at + 2];
            rest = &rest[at + 2..];
            continue;
        };
        // A path may hold brackets of its own, as a title can.
        let mut deep = 0;
        let close = rest[at + 2..].char_indices().find(|&(_, c)| match c {
            '(' => {
                deep += 1;
                false
            }
            ')' if deep > 0 => {
                deep -= 1;
                false
            }
            ')' | '\n' => true,
            _ => false,
        });
        let Some((end, ')')) = close else {
            out += &rest[..at + 2];
            rest = &rest[at + 2..];
            continue;
        };
        let (words, link) = (&rest[open + 1..at], &rest[at + 2..at + 2 + end]);
        let picture = rest[..open].ends_with('!');
        let before = if picture { &rest[..open - 1] } else { &rest[..open] };
        let found = target(path, link);
        let whole = &rest[before.len()..at + 3 + end];
        out += before;
        match found.as_deref() {
            Some(found) if pages.contains_key(found) => {
                let name = &pages[found];
                if words.is_empty() || words == name {
                    out += &format!("[[{name}]]");
                } else {
                    out += &format!("[[{name}|{}]]", words.replace(['[', ']', '|'], " "));
                }
            }
            Some(found) if others.contains_key(found) => {
                let name = split(found).1.to_string();
                if used.insert(found.to_string()) {
                    taken.push((name.clone(), others[found].data.clone()));
                }
                out += &format!("(attached: {name})");
            }
            _ => out += whole,
        }
        rest = &rest[at + 3 + end..];
    }
    out + rest
}

/// The body without the block of settings some tools put first.
fn without_settings(body: &str) -> &str {
    let Some(rest) = body.strip_prefix("---\n").or_else(|| body.strip_prefix("---\r\n")) else { return body };
    rest.find("\n---").map_or(body, |end| rest[end + 4..].trim_start_matches(['-', '\r', '\n']))
}

pub(super) fn read(files: &[File]) -> Found {
    let is_page = |path: &str| matches!(ending(path).as_str(), "md" | "markdown");
    let notion = files.iter().any(|f| is_page(&f.path) && coded(stem(split(&f.path).1)).1.is_some());
    let kind = if notion { "Notion" } else { "Markdown" };
    let mut found = Found { kind, ..Found::default() };
    // One folder around everything is the export itself.
    let first = files.first().and_then(|f| f.path.split_once('/')).map(|(top, _)| format!("{top}/"));
    let wrapper = first.filter(|top| files.iter().all(|f| f.path.starts_with(top.as_str()))).unwrap_or_default();

    let pages: HashMap<&str, String> = files
        .iter()
        .filter(|f| is_page(&f.path) || ending(&f.path) == "csv")
        .map(|f| (f.path.as_str(), title(coded(stem(split(&f.path).1)).0, "Page without a title")))
        .collect();
    let others: HashMap<&str, &File> = files.iter().filter(|f| !pages.contains_key(f.path.as_str())).map(|f| (f.path.as_str(), f)).collect();
    let mut used = HashSet::new();
    for file in files.iter().filter(|f| pages.contains_key(f.path.as_str())) {
        let name = &pages[file.path.as_str()];
        let Ok(text) = std::str::from_utf8(&file.data) else {
            found.skipped.push(format!("{name} is not text and was left out."));
            continue;
        };
        let whole = text.trim_start_matches('\u{feff}');
        let header = split_frontmatter(whole).0;
        let text = without_settings(whole);
        let mut attached = Vec::new();
        let mut body = if is_page(&file.path) { linked(&file.path, text, &pages, &others, &mut attached, &mut used) } else { text.to_string() };
        // The first heading only repeats the title.
        if let Some(rest) = body.strip_prefix("# ").and_then(|b| b.split_once('\n').or(Some((b, ""))))
            && rest.0.trim() == name
        {
            body = rest.1.trim_start().to_string();
        }
        let inside = file.path.strip_prefix(&wrapper).unwrap_or(&file.path);
        let tree: Vec<&str> = split(inside).0.split('/').map(|part| coded(part).0).collect();
        let parts: Vec<&str> = std::iter::once(kind).chain(tree).collect();
        let code = coded(stem(split(&file.path).1)).1;
        // A database comes as a CSV with the code of its page.
        let table = ending(&file.path) == "csv";
        found.items.push(Item {
            key: match code {
                Some(code) => format!("{code}{}", if table { ".csv" } else { "" }),
                None => hash(&format!("{inside}\n{text}")),
            },
            title: name.clone(),
            folder: folder(&parts),
            body,
            category: "note",
            files: attached,
            tags: fm_str_list(&header, "tags").iter().map(|tag| tag.trim_start_matches('#').to_string()).collect(),
            aliases: fm_str_list(&header, "aliases"),
            created: fm_str(&header, "created"),
            updated: fm_str(&header, "updated").or_else(|| fm_str(&header, "modified")),
        });
    }
    let left = others.keys().filter(|path| !used.contains(**path)).count();
    if left > 0 {
        found.skipped.push(format!("{left} files that no page shows were left out."));
    }
    found
}
