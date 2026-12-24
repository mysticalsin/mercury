//! The pictures of the folder that a note shows: `![[kiln.png]]` or `![](../Pictures/kiln.png)`.

use super::{Result, WorkspaceVault, missing};
use crate::files::{Reader, list};
use crate::format::FormatError;
use crate::places::key;

/// What may be shown in a window. Anything else could run as a page.
const KINDS: [(&str, &str); 5] = [(".png", "image/png"), (".jpg", "image/jpeg"), (".jpeg", "image/jpeg"), (".gif", "image/gif"), (".webp", "image/webp")];
const ENDINGS: [&str; 5] = [".png", ".jpg", ".jpeg", ".gif", ".webp"];
const LARGEST: u64 = 50 * 1024 * 1024;

/// The path `name` means when it is written in a file of the folder `dir`.
fn from(dir: &str, name: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()?),
            _ => parts.push(part),
        }
    }
    Some(key(&parts.join("/")))
}

impl WorkspaceVault {
    /// The picture that the note `id` calls `name`: by its path from the note or from the top of
    /// the folder, else, as in Obsidian, by the end of its path anywhere. Hidden folders and
    /// files that a link leads to outside are not looked at.
    pub fn picture(&self, id: &str, name: &str) -> Result<(String, &'static str, Vec<u8>)> {
        let note = self.note(id)?;
        let dir = note.path.rsplit_once('/').map_or("", |p| p.0);
        let paths = [from(dir, name), from("", name)];
        let end = format!("/{}", paths[1].as_deref().unwrap_or_default());
        let mut found = list(self.root(), &[""], &ENDINGS, &mut Reader::default()).files;
        found.sort_by_key(|(rel, _)| {
            let rel = key(rel);
            (paths.iter().position(|p| p.as_deref() == Some(&rel)).unwrap_or(paths.len()), rel.matches('/').count(), rel)
        });
        let hit = found.into_iter().find(|(rel, _)| {
            let rel = key(rel);
            paths.iter().any(|p| p.as_deref() == Some(&rel)) || (end.len() > 1 && rel.ends_with(&end))
        });
        let (rel, stamp) = hit.ok_or_else(|| missing("picture"))?;
        if stamp.size > LARGEST {
            return Err(FormatError::Validation("This picture is larger than 50 MB, so it is not shown here.".into()));
        }
        let mime = KINDS.iter().find(|(ending, _)| rel.to_ascii_lowercase().ends_with(ending)).map_or("application/octet-stream", |kind| kind.1);
        let content = self.read_file(&rel, "picture")?;
        Ok((rel.rsplit('/').next().unwrap_or(&rel).into(), mime, content))
    }
}
