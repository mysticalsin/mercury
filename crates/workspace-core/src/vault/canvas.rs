//! What is in the folder beside the notes Mercury writes: which files of it are read at all, and
//! the text of canvas files, which search finds and nothing changes.

use std::path::Path;

use crate::files::Reader;
use crate::format::version_of;
use crate::places;

pub(super) struct CanvasItem {
    pub(super) id: String,
    pub(super) path: String,
    pub(super) title: String,
    pub(super) text: String,
    pub(super) version: String,
}

/// The words on a canvas: its cards, the names of its groups and lines, and its links.
pub(super) fn parse(rel: &str, stem: &str, raw: &str) -> Option<CanvasItem> {
    if rel.split('/').count() > 1 && places::own(rel.split('/').next()?).is_some() {
        return None;
    }
    let canvas: serde_json::Value = serde_json::from_str(raw).ok()?;
    let parts = ["nodes", "edges"].into_iter().filter_map(|list| canvas[list].as_array()).flatten();
    let words: Vec<&str> = parts.flat_map(|part| ["text", "label", "url"].into_iter().filter_map(|key| part[key].as_str())).collect();
    Some(CanvasItem {
        id: format!("canvas_{}", version_of(rel.as_bytes())),
        path: rel.into(),
        title: stem.into(),
        text: words.join("\n"),
        version: version_of(raw.as_bytes()),
    })
}

/// The paths Obsidian is told to ignore. A pattern written between slashes is not read.
pub(super) fn ignored(root: &Path, reader: &mut Reader) -> Vec<String> {
    let Ok(text) = reader.text(&root.join(".obsidian/app.json")) else { return Vec::new() };
    let settings: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let filters = settings["userIgnoreFilters"].as_array().into_iter().flatten().filter_map(|f| f.as_str());
    filters.filter(|f| !f.is_empty() && !(f.len() > 1 && f.starts_with('/') && f.ends_with('/'))).map(places::key).collect()
}

/// Whether a file is read. What Obsidian ignores is left out, but never Mercury's own folders.
pub(super) fn read_here(rel: &str, ignored: &[String]) -> bool {
    let top = rel.split_once('/').map(|p| p.0);
    match top.and_then(places::own) {
        Some("Templates" | "Attachments") => false,
        Some(_) => true,
        None => ignored.is_empty() || !ignored.iter().any(|filter| places::key(rel).starts_with(filter)),
    }
}
