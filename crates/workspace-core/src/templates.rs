//! Templates are plain Markdown files in `Templates/`. A new note can start from one, and any
//! editor can write them.

use crate::files::{Reader, list};
use crate::format::*;
use crate::places;
use crate::vault::{WorkspaceVault, taken};

pub(crate) const FOLDER: &str = "Templates";

type Result<T> = std::result::Result<T, FormatError>;

fn gone() -> FormatError {
    FormatError::NotFound("This template no longer exists.".into())
}

/// Where a template is. A name that could lead anywhere else is refused.
fn file_of(name: &str) -> Result<String> {
    if safe_filename(name, "") != name || name.is_empty() {
        return Err(gone());
    }
    Ok(format!("{FOLDER}/{name}.md"))
}

impl WorkspaceVault {
    /// The names of the templates. One that is still in the cloud is named too.
    pub fn templates(&self) -> Result<Vec<String>> {
        self.present()?;
        let listing = list(self.root(), &[FOLDER], &[".md"], &mut Reader::default());
        let paths = listing.files.into_iter().map(|f| f.0).chain(listing.problems.into_iter().map(|p| p.path));
        let name = |path: String| {
            let name = path.strip_prefix(FOLDER)?.strip_prefix('/')?.strip_suffix(".md")?;
            file_of(name).ok().map(|_| name.to_string())
        };
        let mut names: Vec<String> = paths.filter_map(name).collect();
        names.sort_by_key(|n| n.to_lowercase());
        Ok(names)
    }

    /// The text of a template. Front matter that another editor added is not part of it.
    pub fn template(&self, name: &str) -> Result<String> {
        let raw = self.read_text(&file_of(name)?).map_err(|e| match e {
            FormatError::NotFound(_) => gone(),
            other => other,
        })?;
        Ok(split_frontmatter(&raw).1)
    }

    /// Writes the text of a note as a new template and returns its name.
    pub fn save_as_template(&self, note: &str, name: &str) -> Result<String> {
        let _lock = self.lock()?;
        let note = self.note(note)?;
        if note.locked {
            return Err(FormatError::Validation("This note is locked. Unlock it before you make a template of it.".into()));
        }
        let name = safe_filename(name.trim(), "");
        if name.is_empty() {
            return Err(FormatError::Validation("Give the template a name.".into()));
        }
        if self.templates()?.iter().any(|known| places::key(known) == places::key(&name)) || taken(&self.root().join(file_of(&name)?)) {
            return Err(FormatError::Conflict("A template with this name is already here. Choose another name.".into()));
        }
        atomic_create(&safe_join(self.root(), &file_of(&name)?)?, format!("{}\n", note.body.trim_end()).as_bytes())?;
        Ok(name)
    }
}
