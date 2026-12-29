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

/// What a meeting can be written up as. A file of the same name in `Templates/Meetings/` takes its
/// place, and any other file there is one more to choose.
const MEETINGS: [(&str, &str); 6] = [
    ("General", include_str!("meeting_templates/general.md")),
    ("One to one", include_str!("meeting_templates/one-to-one.md")),
    ("Client call", include_str!("meeting_templates/client-call.md")),
    ("Interview", include_str!("meeting_templates/interview.md")),
    ("Short daily", include_str!("meeting_templates/short-daily.md")),
    ("Steering", include_str!("meeting_templates/steering.md")),
];

const OWN_MEETINGS: &str = "Templates/Meetings";

impl WorkspaceVault {
    /// The names a meeting can be written up as, those Mercury brings first.
    pub fn meeting_templates(&self) -> Vec<String> {
        let mut names: Vec<String> = MEETINGS.iter().map(|(name, _)| name.to_string()).collect();
        let listing = list(self.root(), &[OWN_MEETINGS], &[".md"], &mut Reader::default());
        let mut own: Vec<String> = listing
            .files
            .into_iter()
            .filter_map(|file| Some(file.0.strip_prefix(OWN_MEETINGS)?.strip_prefix('/')?.strip_suffix(".md")?.to_string()))
            .filter(|name| file_of(name).is_ok() && !names.contains(name))
            .collect();
        own.sort_by_key(|name| name.to_lowercase());
        names.extend(own);
        names
    }

    /// The text of one of them. The person's own file wins.
    pub fn meeting_template(&self, name: &str) -> Result<String> {
        file_of(name)?;
        match self.read_text(&format!("{OWN_MEETINGS}/{name}.md")) {
            Ok(raw) => Ok(split_frontmatter(&raw).1),
            Err(FormatError::NotFound(_)) => MEETINGS.iter().find(|(known, _)| *known == name).map(|(_, text)| text.to_string()).ok_or_else(gone),
            Err(other) => Err(other),
        }
    }
}
