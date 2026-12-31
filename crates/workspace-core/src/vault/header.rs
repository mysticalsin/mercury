//! Saving a note changes only the lines at its top that changed. What another editor wrote there
//! keeps its order, its comments and its quoting, and Mercury adds nothing a file already says.

use super::parsing::parse_note;
use crate::format::{NoteItem, render_note_markdown, split_frontmatter};
use crate::links::extract_inline_tags;
use crate::places;

/// One setting with the lines that belong to it, and the comments above it.
struct Block {
    key: String,
    above: String,
    lines: String,
}

/// A file cut at the end of its settings.
struct Parts<'a> {
    header: bool,
    blocks: Vec<Block>,
    below: String,
    rest: &'a str,
}

fn key_of(line: &str) -> Option<String> {
    if line.starts_with([' ', '\t', '#', '-', '\r', '\n']) {
        return None;
    }
    let quoted = line.chars().next().filter(|c| matches!(c, '"' | '\''));
    let key = match quoted {
        Some(quote) => line[1..].split_once(quote)?.0,
        None => line.split_once(':')?.0.trim_end(),
    };
    Some(key.to_string())
}

fn cut(raw: &str) -> Parts<'_> {
    let none = Parts { header: false, blocks: Vec::new(), below: String::new(), rest: raw };
    let mut lines = raw.split_inclusive('\n');
    let Some(first) = lines.next().filter(|line| line.trim_end() == "---") else { return none };
    let mut at = first.len();
    let (mut blocks, mut loose) = (Vec::<Block>::new(), String::new());
    for line in lines {
        if line.trim_end() == "---" {
            // Settings that cannot be read are text to Mercury, and stay what they are.
            if serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&raw[first.len()..at]).is_ok_and(|v| v.is_mapping() || v.is_null()) {
                return Parts { header: true, blocks, below: loose, rest: &raw[at + line.len()..] };
            }
            return none;
        }
        at += line.len();
        let belongs = line.starts_with([' ', '\t', '-']) && !line.trim().is_empty();
        if let Some(key) = key_of(line) {
            blocks.push(Block { key, above: std::mem::take(&mut loose), lines: line.to_string() });
        } else if let Some(block) = blocks.last_mut().filter(|_| belongs) {
            block.lines += &std::mem::take(&mut loose);
            block.lines += line;
        } else {
            loose += line;
        }
    }
    none
}

/// The comment behind a value on one line.
fn comment(line: &str) -> Option<&str> {
    let line = line.trim_end();
    let mut quote = None;
    let mut before = ' ';
    for (at, c) in line.char_indices() {
        match quote {
            Some(open) if c == open && before != '\\' => quote = None,
            Some(_) => {}
            // A quote opens a value only where a value can start.
            None if matches!(c, '"' | '\'') && matches!(before, ' ' | '[' | ',' | '{') => quote = Some(c),
            None if c == '#' && before.is_whitespace() => return Some(line[..at].trim_end()).map(|value| &line[value.len()..]),
            None => {}
        }
        before = c;
    }
    None
}

/// What Mercury would write for the file as it is.
fn as_written(found: &str, path: &str) -> Option<NoteItem> {
    let stem = stem(path);
    let mut note = parse_note(path, stem, found, Default::default);
    if note.locked {
        return None;
    }
    let inline = extract_inline_tags(&note.body);
    note.tags.retain(|t| !inline.iter().any(|i| i.eq_ignore_ascii_case(t)));
    Some(note)
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |p| p.0)
}

fn says(raw: &str, path: &str) -> impl PartialEq + use<> {
    let n = parse_note(path, stem(path), raw, Default::default);
    (n.recallable(), n.title, n.folder, n.category, n.tags, n.aliases, n.pinned, (n.department, n.author, n.attachments.len(), n.body.trim().to_string()))
}

/// `raw` with its line about the folder saying `folder`, when it says another one.
pub(super) fn in_folder(raw: &str, folder: &str) -> Option<String> {
    let (mark, raw) = raw.strip_prefix('\u{feff}').map_or(("", raw), |rest| ("\u{feff}", rest));
    let written = crate::format::fm_str(&split_frontmatter(raw).0, "folder")?;
    let parts = cut(raw);
    if !parts.header || places::folder(&written) == folder {
        return None;
    }
    let end = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let mut header = String::new();
    for block in &parts.blocks {
        header += &block.above;
        match block.key == "folder" {
            true => header += &format!("folder: {}{end}", serde_json::Value::from(folder)),
            false => header += &block.lines,
        }
    }
    Some(format!("{mark}---{end}{header}{}---{end}{}", parts.below, parts.rest))
}

/// `rendered`, a file of the Brain as Mercury writes it, with every setting of `found` that is not
/// one of `own` kept where it was. In a file that had no `mark` of Mercury's yet, a setting of the
/// person's under one of those names is kept as `your-` and the name.
pub(crate) fn keep_others(found: &str, rendered: &str, mark: &str, own: &[&str]) -> String {
    let found = found.strip_prefix('\u{feff}').unwrap_or(found);
    let (old, new) = (cut(found), cut(rendered));
    if !old.header {
        return rendered.to_string();
    }
    let has = |blocks: &[Block], key: &str| blocks.iter().any(|b| b.key == key);
    let ours = has(&old.blocks, mark);
    let owned = |key: &str| key == mark || own.contains(&key);
    let mut header = String::new();
    for block in &old.blocks {
        header += &block.above;
        if !owned(&block.key) {
            header += &block.lines;
        } else if ours {
            header += new.blocks.iter().find(|b| b.key == block.key).map_or("", |b| b.lines.as_str());
        } else {
            let mut name = format!("your-{}", block.key);
            while has(&old.blocks, &name) {
                name = format!("your-{name}");
            }
            header += &block.lines.replacen(&block.key, &name, 1);
        }
    }
    for block in &new.blocks {
        if !ours || !has(&old.blocks, &block.key) {
            header += &block.lines;
        }
    }
    header += &old.below;
    format!("---\n{header}---\n{}", new.rest)
}

/// `rendered`, the file as Mercury writes it, laid out like `found`, the file that is there.
pub(super) fn keep(found: &[u8], rendered: String, note: &NoteItem) -> String {
    let Ok(found) = std::str::from_utf8(found) else { return rendered };
    let (mark, found) = found.strip_prefix('\u{feff}').map_or(("", found), |rest| ("\u{feff}", rest));
    let Some(before) = as_written(found, &note.path) else { return rendered };
    let before = render_note_markdown(&before);
    let (old, was, new) = (cut(found), cut(&before), cut(&rendered));
    let end = if found.contains("\r\n") { "\r\n" } else { "\n" };
    let line_ends = |text: &str| text.replace('\n', end);
    let find = |blocks: &[Block], key: &str| blocks.iter().find(|b| b.key == key).map(|b| b.lines.clone());
    let changed = |key: &str| find(&was.blocks, key) != find(&new.blocks, key);

    let mut header = String::new();
    for block in &old.blocks {
        header += &block.above;
        if !changed(&block.key) {
            header += &block.lines;
        } else if let Some(mut lines) = find(&new.blocks, &block.key) {
            if let Some(said) = comment(&block.lines).filter(|_| block.lines.lines().count() == 1 && lines.lines().count() == 1) {
                lines = format!("{}{said}\n", lines.trim_end());
            }
            header += &line_ends(&lines);
        }
    }
    for block in &new.blocks {
        let key = block.key.as_str();
        // What the place and the name of the file, or its times, already say is not written in.
        let known = matches!(key, "created" | "updated")
            || key == "title" && note.title == stem(&note.path)
            || key == "folder" && note.folder == places::folder_of(&note.path, None);
        if !known && changed(key) && find(&old.blocks, key).is_none() {
            header += &line_ends(&block.lines);
        }
    }
    header += &old.below;

    let body = |raw: &str| split_frontmatter(raw).1;
    let has_header = old.header || !header.is_empty();
    let mut out = String::from(mark);
    if has_header {
        out += &format!("---{end}{header}---{end}");
    }
    if body(&before) == body(&rendered) {
        if has_header && !old.header {
            out += end;
        }
        out += old.rest;
    } else {
        if has_header && (!old.header || old.rest.starts_with(['\n', '\r'])) {
            out += end;
        }
        out += &line_ends(&body(&rendered));
    }
    // A file that would be read differently than what was meant is written Mercury's way.
    if says(&out, &note.path) == says(&rendered, &note.path) { out } else { rendered }
}
