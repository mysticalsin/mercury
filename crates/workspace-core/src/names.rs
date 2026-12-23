//! Which note a link leads to. Every screen goes by this one rule.

use std::collections::HashMap;

use crate::format::NoteItem;
use crate::vault::link_name;

/// Notes by the id, the title and the former titles a link can name them with.
pub struct NoteNames<'a>(HashMap<String, Vec<(u8, &'a NoteItem)>>);

impl<'a> NoteNames<'a> {
    pub fn of(notes: impl IntoIterator<Item = &'a NoteItem>) -> Self {
        let mut names: HashMap<String, Vec<(u8, &NoteItem)>> = HashMap::new();
        for note in notes {
            let all = [(0, &note.id), (1, &note.title)].into_iter().chain(note.aliases.iter().map(|a| (2, a)));
            for (rank, name) in all {
                names.entry(name.to_lowercase()).or_default().push((rank, note));
            }
        }
        Self(names)
    }

    /// The note a link in a note of `folder` leads to: the one with that id, else one with that
    /// title, else one that had it. Of several, one in the same folder, then the oldest.
    pub fn find(&self, link: &str, folder: &str) -> Option<&'a NoteItem> {
        let found = self.0.get(&link_name(link).to_lowercase())?;
        found.iter().min_by_key(|(rank, n)| (*rank, n.folder != folder, &n.created, &n.path)).map(|f| f.1)
    }
}
