//! Writing, moving, copying and attaching to notes.

use super::*;
use crate::links::rename_links;

/// What a change of a note's title did to the links that led to it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Renamed {
    /// How many links were written anew.
    pub links: usize,
    /// Locked notes, which cannot be looked into. A link in one still leads here by the old name.
    pub locked: Vec<String>,
    /// Files with such a link that could not be written.
    pub failed: Vec<String>,
}

impl WorkspaceVault {
    /// Renames the file of a note. The caller holds the lock, and `to` is free.
    pub(crate) fn rename_file(&self, note: &mut NoteItem, to: String) -> Result<()> {
        self.rename_file_inner(note, to, true)
    }

    fn rename_file_inner(&self, note: &mut NoteItem, to: String, index: bool) -> Result<()> {
        // Locking renames too, and writes nothing into any other file.
        if !note.locked {
            self.keep_ids_inner(note, index)?;
        }
        let (from, target) = (safe_join(&self.root, &note.path)?, safe_join(&self.root, &to)?);
        fs::create_dir_all(target.parent().expect("a file in a folder"))?;
        places::rename_new(&from, &target)?;
        if !note.attachments.is_empty() {
            let _ = self.shared.index.move_attached(&note.path, &to);
        }
        self.forget_inner(&note.path, index);
        self.closed_moved(&note.id, &note.path, &to)?;
        note.path = to;
        let item = self.reload(&note.path)?;
        if index {
            let _ = self.index_file(&note.path, Some(&item));
        }
        Ok(())
    }

    /// Writes into the files the ids that a move of `note` would change: its own when the file
    /// does not say it, and those of copies that were told apart from it by their names. A file
    /// that is written for this also gets its dates, which until now were those of the file.
    pub(crate) fn keep_ids(&self, note: &mut NoteItem) -> Result<()> {
        self.keep_ids_inner(note, true)
    }

    fn keep_ids_inner(&self, note: &mut NoteItem, index: bool) -> Result<()> {
        let copy_of = |n: &NoteItem| n.id == format!("{}-{}", note.id, &version_of(n.path.as_bytes())[..6]);
        let found: Vec<Arc<NoteItem>> =
            all!(self.shared.files.lock().expect("vault files"), Note).filter(|n| !n.locked && (n.path == note.path || copy_of(n))).cloned().collect();
        for stored in found {
            let Some(content) = with_id(&stored.raw_markdown, &stored.id, [("created", &stored.created), ("updated", &stored.updated)]) else { continue };
            self.put_inner(&stored.path, &content, None, index)?;
            if stored.path == note.path && stored.version == note.version {
                note.version = version_of(content.as_bytes());
            }
        }
        Ok(())
    }

    /// Moves a note's file into the directory of its folder. When that cannot be, it goes into
    /// `Notes`, where the line in the file says which folder it is in.
    pub(super) fn relocate(&self, note: &mut NoteItem) -> Result<()> {
        self.relocate_inner(note, true)
    }

    fn relocate_inner(&self, note: &mut NoteItem, index: bool) -> Result<()> {
        // One that could not be written afterwards is left as it is, also in its place.
        if places::in_place(&note.path, &note.folder) || (note.locked && note.encrypted_blob.is_none()) {
            return Ok(());
        }
        if places::is_away(&safe_join(&self.root, &note.path)?) {
            return Err(FormatError::Unavailable("This note is still in the cloud, not on this computer, so it was not moved.".into()));
        }
        let was = note.path.clone();
        let dir = places::directory_of_move(&self.root, &note.folder, &was).unwrap_or_else(|| places::ROOT.into());
        let (old, name) = was.rsplit_once('/').unwrap_or(("", &was));
        if old == dir {
            return Ok(());
        }
        let stem = name.rsplit_once('.').map_or(name, |p| p.0);
        self.rename_file_inner(note, places::free(&self.root, &dir, stem, &HashSet::new()), index)?;
        places::prune(&self.root, old);
        Ok(())
    }

    /// The note of a file as it is now.
    pub(crate) fn reread(&self, rel: &str) -> Result<NoteItem> {
        match self.reload(rel)? {
            Item::Note(note) => Ok((*note).clone()),
            _ => Err(missing("note")),
        }
    }

    /// Moves a note into a folder. Only its folder changes: the file is read again after the
    /// rename, so that a text written meanwhile is kept.
    pub(super) fn set_folder(&self, note: NoteItem, folder: String) -> Result<NoteItem> {
        self.set_folder_inner(note, folder, true)
    }

    /// Moves a note into a folder without updating the search index per note.
    /// The caller holds the vault write lock and performs a single `sync_index()` after the batch.
    pub(super) fn set_folder_batched(&self, note: NoteItem, folder: String) -> Result<NoteItem> {
        self.set_folder_inner(note, folder, false)
    }

    fn set_folder_inner(&self, mut note: NoteItem, folder: String, index: bool) -> Result<NoteItem> {
        note.folder = folder.clone();
        self.relocate_inner(&mut note, index)?;
        let mut note = self.reread(&note.path)?;
        note.folder = folder;
        note.updated = now();
        let saved = self.put_note_inner(&note, None, index)?;
        // A file that says its folder says the one it is in now.
        match header::in_folder(&self.read_text(&saved.path)?, &saved.folder) {
            Some(text) => {
                self.put_inner(&saved.path, &text, None, index)?;
                self.reread(&saved.path)
            }
            None => Ok(saved),
        }
    }

    /// The attachment files that notes other than the one at `rel` refer to, as when a note
    /// was copied in the Finder.
    pub(crate) fn files_of_others(&self, rel: &str) -> HashSet<String> {
        // All of them: a note that the one looking may not read still holds its files.
        self.files().notes().into_iter().filter(|n| n.path != rel).flat_map(|n| n.attachments).map(|f| f.path).collect()
    }

    pub fn save_note(&self, edit: NoteEdit) -> Result<NoteItem> {
        Ok(self.save_note_renaming(edit)?.0)
    }

    /// `save_note`, saying what a new title did to the links.
    pub fn save_note_renaming(&self, edit: NoteEdit) -> Result<(NoteItem, Option<Renamed>)> {
        let _lock = self.lock()?;
        self.save_note_naming(edit)
    }

    pub(crate) fn save_note_held(&self, edit: NoteEdit) -> Result<NoteItem> {
        Ok(self.save_note_naming(edit)?.0)
    }

    fn save_note_naming(&self, edit: NoteEdit) -> Result<(NoteItem, Option<Renamed>)> {
        let clean = |s: String| Some(s.trim().to_string()).filter(|s| !s.is_empty());
        let stamp = now();
        let mut note = match &edit.id {
            Some(id) => {
                let note = self.note(id)?;
                if note.locked {
                    return invalid("This note is locked. Unlock it before you edit it.");
                }
                same_version(edit.version.as_deref(), &note.version, "note")?;
                note
            }
            None => NoteItem {
                id: new_id("note"),
                path: String::new(),
                title: String::new(),
                folder: "Notes".into(),
                category: "note".into(),
                tags: Vec::new(),
                aliases: Vec::new(),
                department: None,
                author: None,
                pinned: false,
                locked: false,
                encrypted_blob: None,
                sealed_meta: None,
                title_marks: Vec::new(),
                source_app: None,
                source_ref: None,
                source_copy: None,
                attachments: Vec::new(),
                pushed_to: None,
                created: edit.created.clone().unwrap_or_else(|| stamp.clone()),
                updated: String::new(),
                body: String::new(),
                raw_markdown: String::new(),
                word_count: 0,
                outgoing_links: Vec::new(),
                findings: Default::default(),
                version: String::new(),
                properties: Default::default(),
                extra: Extra::new(),
            },
        };
        let old_title = note.title.clone();
        if let Some(title) = edit.title {
            note.title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        if note.title.is_empty() {
            return invalid("Give the note a title.");
        }
        if let Some(body) = edit.body {
            note.body = scrub_keys(&with_passwords_of(&note.body, &body)).redacted_text;
        }
        let mut moved = false;
        // A save that names the folder the note is in moves nothing, however long its name is.
        if let Some(folder) = edit.folder.and_then(clean).filter(|folder| *folder != note.folder) {
            let folder = folder_name(&folder)?;
            moved = places::key(&folder) != places::key(&note.folder);
            note.folder = folder;
        }
        note.category = edit.category.and_then(clean).unwrap_or(note.category);
        note.department = edit.department.map_or(note.department, clean);
        note.tags = edit.tags.unwrap_or(note.tags);
        note.pinned = edit.pinned.unwrap_or(note.pinned);
        note.source_app = edit.source_app.and_then(clean).or(note.source_app);
        note.source_ref = edit.source_ref.and_then(clean).or(note.source_ref);
        note.source_copy = edit.source_title.map(|title| copy_mark(&note.body, &title)).or(note.source_copy);
        note.updated = edit.updated.unwrap_or(stamp);
        if self.closed_here().is_some_and(|closed| closed.folder(&note.folder)) {
            return invalid("Agents may not read this folder, so nothing was added to it.");
        }
        let renaming = !note.path.is_empty() && !old_title.is_empty() && old_title != note.title;
        // Who the links of the vault lead to is settled before anything changes its name.
        let before = if renaming { all!(self.files(), Note).cloned().collect::<Vec<_>>() } else { Vec::new() };
        let was = note.path.clone();
        if !note.path.is_empty() && moved {
            self.relocate(&mut note)?;
        }
        if note.path.is_empty() {
            note.path = places::new_note(&self.root, &note.folder, &note.title);
        } else if renaming {
            self.rename_to_title(&mut note)?;
        }
        if !renaming {
            return Ok((self.put_note(&note)?, None));
        }
        let title = note.title.clone();
        note.aliases.retain(|a| !a.eq_ignore_ascii_case(&title));
        let locked: Vec<String> = before.iter().filter(|n| n.locked && n.id != note.id).map(|n| n.title.clone()).collect();
        let saved = self.put_note(&note)?;
        let mut renamed = self.relink(&before, &was, &old_title, &saved);
        // A link that could not be written anew, or not be looked at, still finds the note.
        let unseen = !self.shared.files.lock().expect("vault files").problems.is_empty();
        let saved = if (locked.is_empty() && renamed.failed.is_empty() && !unseen) || saved.aliases.iter().any(|a| a.eq_ignore_ascii_case(&old_title)) {
            self.reread(&saved.path)?
        } else {
            let mut saved = self.reread(&saved.path)?;
            saved.aliases.push(old_title);
            self.put_note(&saved)?
        };
        // Programs outside Mercury do not learn that there are locked notes.
        renamed.locked = if self.is_for_assistants() { Vec::new() } else { locked };
        if let Some(closed) = self.closed_here() {
            renamed.failed.retain(|path| !closed.file(path));
        }
        Ok((saved, Some(renamed)))
    }

    /// Gives the file of a note the name of its title. The caller holds the lock.
    fn rename_to_title(&self, note: &mut NoteItem) -> Result<()> {
        let (dir, name) = note.path.rsplit_once('/').unwrap_or(("", &note.path));
        let (old, stem) = (name.rsplit_once('.').map_or(name, |p| p.0), places::note_stem(&note.title));
        if old == stem {
            return Ok(());
        }
        // A Mac takes `plan.md` and `Plan.md` for one file, so only its spelling changes.
        let to = if places::key(old) == places::key(&stem) {
            places::join(dir, &format!("{stem}.md"))
        } else {
            places::free(&self.root, dir, &stem, &HashSet::new())
        };
        if places::key(&to) != places::key(&note.path) {
            return self.rename_file(note, to);
        }
        self.keep_ids(note)?;
        fs::rename(safe_join(&self.root, &note.path)?, safe_join(&self.root, &to)?)?;
        self.forget(&note.path);
        note.path = to;
        self.reload(&note.path).map(drop)
    }

    /// Writes anew every link that led to the note when it was at `was` under `old_title`.
    fn relink(&self, before: &[Arc<NoteItem>], was: &str, old_title: &str, note: &NoteItem) -> Renamed {
        let names = crate::NoteNames::of(before.iter().map(|n| &**n));
        let stem = note.path.rsplit('/').next().and_then(|name| name.rsplit_once('.')).map_or(note.title.as_str(), |p| p.0);
        let new_path = note.path.strip_suffix(".md").unwrap_or(&note.path);
        let old_stem = was.rsplit('/').next().and_then(|name| name.rsplit_once('.')).map_or(was, |p| p.0);
        // The files that hold text a person links from. Locked notes are not among them.
        let paths: Vec<(String, String)> = {
            let files = self.shared.files.lock().expect("vault files");
            let held = files.items.iter().filter_map(|(rel, (_, item))| match item {
                Item::Note(n) if !n.locked => Some((rel.clone(), n.folder.clone())),
                Item::Task(_) | Item::Meeting(_) | Item::Canvas(_) => Some((rel.clone(), String::new())),
                _ => None,
            });
            held.collect()
        };
        let old_names: Vec<&str> = before.iter().map(|n| n.path.as_str()).collect();
        let mut renamed = Renamed::default();
        for (rel, folder) in paths {
            let Ok(raw) = self.read_text(&rel) else {
                renamed.failed.push(rel);
                continue;
            };
            let folder = if rel == note.path { note.folder.as_str() } else { &folder };
            let wiki = |name: &str| {
                let target = names.find(name, folder).filter(|n| n.id == note.id || n.path == was)?;
                // Another name of the note still leads to it, so the words stay as they were written.
                let said = name.to_lowercase();
                if note.aliases.iter().any(|alias| alias.to_lowercase() == said)
                    && said != old_title.to_lowercase()
                    && said != old_stem.to_lowercase()
                {
                    return None;
                }
                // A link by the id still works. In a file without a header the id is made from
                // the name, and there the link is by name.
                if name.eq_ignore_ascii_case(&target.id) && !name.eq_ignore_ascii_case(old_title) && !name.eq_ignore_ascii_case(old_stem) {
                    return None;
                }
                let ending = if name.to_lowercase().ends_with(".md") { ".md" } else { "" };
                Some(if name.contains('/') && !new_path.contains(places::LINK_BREAKERS) {
                    (format!("{new_path}{ending}"), None)
                } else {
                    (format!("{stem}{ending}"), Some(note.title.replace(['[', ']', '|'], "")).filter(|title| title != stem))
                })
            };
            let address = |address: &str| new_target(address, if rel == note.path { was } else { &rel }, was, &note.path, &old_names);
            let (text, mut count) = if rel.ends_with(".canvas") {
                canvas::rename(&raw, wiki, |file| (file == was).then(|| note.path.clone()), address)
            } else {
                rename_links(&raw, wiki, address)
            };
            // A task may name its note in its settings without brackets.
            let mut text = text;
            if rel.starts_with("Tasks/") {
                let (settings, _) = split_frontmatter(&text);
                if fm_str(&settings, "source").is_some_and(|source| source.eq_ignore_ascii_case(old_title)) {
                    // Only the line between the two marks. The text below them is the person's.
                    let mut marks = 0;
                    let lines = text.split_inclusive('\n').map(|line| {
                        marks += usize::from(line.trim_end() == "---");
                        match marks == 1 && line.starts_with("source:") {
                            true => format!("source: {}{}", serde_json::Value::from(note.title.as_str()), &line[line.trim_end_matches(['\r', '\n']).len()..]),
                            false => line.to_string(),
                        }
                    });
                    text = lines.collect();
                    count += 1;
                }
            }
            if count == 0 {
                continue;
            }
            match self.put(&rel, &text) {
                Ok(()) => renamed.links += count,
                Err(_) => renamed.failed.push(rel),
            }
        }
        renamed
    }

    /// Writes anew the links that name the place of a note that moved with its folder, given the
    /// notes as they were. A link by a title, another name or an id stays as it was written.
    /// Does not update the search index per file; the caller runs a single `sync_index()`.
    pub(super) fn relink_moved_batched(&self, before: &[NoteItem]) -> bool {
        let (now, paths): (HashMap<String, String>, Vec<(String, String)>) = {
            let files = self.shared.files.lock().expect("vault files");
            let now = self.notes_in(&files).into_iter().map(|n| (n.id, n.path)).collect();
            let held = files.items.iter().filter_map(|(rel, (_, item))| match item {
                Item::Note(n) if !n.locked => Some((rel.clone(), n.folder.clone())),
                Item::Task(_) | Item::Meeting(_) | Item::Canvas(_) => Some((rel.clone(), String::new())),
                _ => None,
            });
            (now, held.collect())
        };
        let moved: HashMap<&str, (&str, &str)> = before
            .iter()
            .filter_map(|n| now.get(&n.id).filter(|path| **path != n.path).map(|path| (n.id.as_str(), (n.path.as_str(), path.as_str()))))
            .collect();
        if moved.is_empty() {
            return false;
        }
        let names = crate::NoteNames::of(before);
        let old: Vec<&str> = before.iter().map(|n| n.path.as_str()).collect();
        let mut changed = false;
        for (rel, folder) in paths {
            let Ok(raw) = self.read_text(&rel) else { continue };
            let wiki = |name: &str| {
                let target = names.find(name, &folder).filter(|_| name.contains('/'))?;
                let (_, path) = moved.get(target.id.as_str())?;
                let path = path.strip_suffix(".md").unwrap_or(path);
                let ending = if name.to_lowercase().ends_with(".md") { ".md" } else { "" };
                (!path.contains(places::LINK_BREAKERS)).then(|| (format!("{path}{ending}"), None))
            };
            // Files that moved together still find each other by where they lie beside one another.
            let beside = moved.values().any(|(_, path)| *path == rel);
            let address = |address: &str| moved.values().filter(|_| !beside).find_map(|(was, path)| new_target(address, &rel, was, path, &old));
            let (text, count) = match rel.ends_with(".canvas") {
                true => canvas::rename(&raw, wiki, |file| moved.values().find(|(was, _)| *was == file).map(|(_, path)| path.to_string()), address),
                false => rename_links(&raw, wiki, address),
            };
            // One that cannot be written keeps its old words; the note is still in its folder.
            if count > 0 && self.put_inner(&rel, &text, None, false).is_ok() {
                changed = true;
            }
        }
        changed
    }

    /// Creates or replaces a note's title, text and tags.
    pub fn upsert_note(&self, id: Option<&str>, title: &str, body: &str, category: Option<&str>, department: Option<&str>, tags: Vec<String>) -> Result<NoteItem> {
        self.upsert_note_full(id, title, body, category, department, tags, None, None, None, None)
    }

    /// Like [`Self::save_note`]. An `id` that no longer exists makes a new note.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_note_full(
        &self,
        id: Option<&str>,
        title: &str,
        body: &str,
        category: Option<&str>,
        department: Option<&str>,
        tags: Vec<String>,
        folder: Option<&str>,
        pinned: Option<bool>,
        source_app: Option<&str>,
        source_ref: Option<&str>,
    ) -> Result<NoteItem> {
        self.save_note(NoteEdit {
            id: id.filter(|id| self.note(id).is_ok()).map(String::from),
            title: Some(title.into()),
            body: Some(body.into()),
            category: category.map(String::from),
            department: department.map(String::from).filter(|d| !d.trim().is_empty()),
            tags: Some(tags),
            folder: folder.map(String::from),
            pinned,
            source_app: source_app.map(String::from),
            source_ref: source_ref.map(String::from),
            ..Default::default()
        })
    }

    /// Changes something other than a locked note's text.
    pub(super) fn change_note(&self, id: &str, version: Option<&str>, change: impl FnOnce(&mut NoteItem) -> Result<()>) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(id)?;
        same_version(version, &note.version, "note")?;
        self.unchanged(&note.path)?;
        change(&mut note)?;
        note.updated = now();
        self.put_note(&note)
    }

    pub fn exclude_from_recall(&self, id: &str, excluded: bool, version: Option<&str>) -> Result<NoteItem> {
        self.change_note(id, version, |note| {
            if note.locked {
                return invalid("Unlock this note before changing Recall.");
            }
            if excluded {
                note.extra.insert("exclude_from_recall".into(), serde_yaml_ng::Value::Bool(true));
            } else {
                note.extra.remove("exclude_from_recall");
            }
            Ok(())
        })
    }

    pub fn pin_note(&self, id: &str, pinned: bool) -> Result<NoteItem> {
        self.change_note(id, None, |note| {
            note.pinned = pinned;
            Ok(())
        })
    }

    pub fn move_note_folder(&self, id: &str, folder: &str) -> Result<NoteItem> {
        // A folder that is there may have a name that could not be typed here.
        let folder = if self.list_folders().iter().any(|f| f == folder) { folder.to_string() } else { folder_name(folder)? };
        let _lock = self.lock()?;
        self.set_folder(self.note(id)?, folder)
    }

    /// Ticks or unticks the checkbox at `place`, counted from the top of the note.
    pub fn toggle_note_checkbox(&self, id: &str, place: usize) -> Result<NoteItem> {
        self.toggle_checkbox_at(id, place, None)
    }

    pub fn toggle_checkbox_at(&self, id: &str, place: usize, version: Option<&str>) -> Result<NoteItem> {
        self.change_note(id, version, |note| {
            if note.locked {
                return invalid("This note is locked. Unlock it before you edit it.");
            }
            let mut seen = 0;
            let mut body = String::with_capacity(note.body.len());
            for line in note.body.split_inclusive('\n') {
                let at = line.len() - line.trim_start().len();
                let mark = ["- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] "].iter().find(|m| line[at..].starts_with(*m));
                match mark {
                    Some(mark) => {
                        let ticked = if &mark[3..4] == " " { "x" } else { " " };
                        if seen == place {
                            body.extend([&line[..at + 3], ticked, &line[at + 4..]]);
                        } else {
                            body.push_str(line);
                        }
                        seen += 1;
                    }
                    None => body.push_str(line),
                }
            }
            if place >= seen {
                return Err(FormatError::Conflict("This checkbox is no longer in the note. Reload the note.".into()));
            }
            note.body = body;
            Ok(())
        })
    }

    /// A copy with its own attachments. It is not tied to the app the original came from.
    pub fn duplicate_note(&self, id: &str) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(id)?;
        if note.locked {
            return invalid("This note is locked. Unlock it before you make a copy.");
        }
        note.version.clear();
        let titles: HashSet<String> = all!(self.shared.files.lock().expect("vault files"), Note).map(|n| n.title.to_lowercase()).collect();
        let base = format!("{} copy", note.title);
        let title = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} {n}"))).find(|t| !titles.contains(&t.to_lowercase()));
        note.id = new_id("note");
        note.title = title.expect("an endless range");
        note.aliases.clear();
        note.pinned = false;
        note.source_app = None;
        note.source_ref = None;
        note.source_copy = None;
        note.pushed_to = None;
        note.created = now();
        note.updated = note.created.clone();
        let folder = if note.path.starts_with("Memory/") { places::ROOT } else { note.folder.as_str() };
        note.path = places::new_note(&self.root, folder, &note.title);
        for file in &mut note.attachments {
            // Refuses a link before the copy below would follow it.
            self.read_unlinked(&file.path)?;
            let from = safe_join(&self.root, &file.path)?;
            let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            file.path = format!("Attachments/{}/{name}", safe_filename(&note.id, "note"));
            let to = safe_join(&self.root, &file.path)?;
            fs::create_dir_all(to.parent().expect("a file in a folder"))?;
            fs::copy(from, to)?;
        }
        let copy = self.put_note(&note)?;
        self.closed_copy(id, &copy)?;
        Ok(copy)
    }

    // ---- Attachments ----

    /// Stores a file next to a note.
    pub fn add_note_attachment(&self, id: &str, filename: &str, mime: &str, content: &[u8]) -> Result<(NoteItem, NoteAttachment)> {
        if content.is_empty() || content.len() > 10 * 1024 * 1024 {
            return invalid("An attachment must be between 1 byte and 10 MB.");
        }
        let given = Path::new(filename);
        let ending = given.extension().and_then(|e| e.to_str()).filter(|e| e.len() <= 10 && e.chars().all(|c| c.is_ascii_alphanumeric()));
        let stem = given.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let name = match ending {
            Some(ending) => format!("{}.{ending}", safe_filename(&stem, "attachment")),
            None => safe_filename(filename, "attachment"),
        };
        let file_id = new_id("att");
        let file = NoteAttachment {
            path: format!("Attachments/{}/{file_id}-{name}", safe_filename(id, "note")),
            id: file_id,
            name,
            mime: mime.to_string(),
            size_bytes: content.len() as u64,
        };
        let added = file.clone();
        let note = self.change_note(id, None, move |note| {
            if note.locked {
                return invalid("This note is locked. Unlock it before you attach files.");
            }
            atomic_write(&safe_join(&self.root, &file.path)?, content)?;
            note.attachments.push(file);
            Ok(())
        })?;
        Ok((note, added))
    }
}

/// The text of a note file with `id` written into it, and with `dates` where it has none.
/// `None` when the file says the id already, or begins with settings that cannot be read.
fn with_id(raw: &str, id: &str, dates: [(&str, &str); 2]) -> Option<String> {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let (settings, _) = split_frontmatter(raw);
    if fm_str(&settings, "id").as_deref() == Some(id) {
        return None;
    }
    let line = |key: &str, value: &str| format!("{key}: {}\n", serde_json::Value::from(value));
    let missing = dates.into_iter().filter(|(key, value)| !value.is_empty() && settings.get(*key).is_none_or(|v| v.is_null()));
    let wanted: Vec<(&str, String)> = std::iter::once(("id", id)).chain(missing).map(|(key, value)| (key, line(key, value))).collect();
    if !raw.starts_with("---") {
        let lines: String = wanted.iter().map(|w| w.1.as_str()).collect();
        return Some(format!("---\n{lines}---\n\n{raw}"));
    }
    if settings.is_empty() {
        return None;
    }
    let mut lines: Vec<&str> = raw.split_inclusive('\n').collect();
    for (key, line) in wanted.iter().rev() {
        let end = 1 + lines.iter().skip(1).position(|l| l.trim_end() == "---")?;
        match lines[1..end].iter().position(|l| l.strip_prefix(*key).is_some_and(|rest| rest.starts_with(':'))) {
            Some(at) => lines[1 + at] = line,
            None => lines.insert(1, line),
        }
    }
    Some(lines.concat())
}

/// The new address for a Markdown link in the file at `from`, when it led to the file that was at
/// `was` and is now at `now`. It is written the way the old one was: beside the linking file, from
/// the top of the vault, or by the name of the file alone.
fn new_target(address: &str, from: &str, was: &str, now: &str, others: &[&str]) -> Option<String> {
    if !address.to_lowercase().ends_with(".md") {
        return None;
    }
    let dir: Vec<&str> = from.split('/').rev().skip(1).collect::<Vec<_>>().into_iter().rev().collect();
    let mut beside = dir.clone();
    for part in address.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                beside.pop()?;
            }
            part => beside.push(part),
        }
    }
    let same = |a: &str, b: &str| places::key(a) == places::key(b);
    if !address.starts_with('/') && same(&beside.join("/"), was) {
        let target: Vec<&str> = now.split('/').collect();
        let shared = dir.iter().zip(&target).take_while(|(a, b)| a == b).count();
        let up = std::iter::repeat_n("..", dir.len() - shared);
        return Some(up.chain(target[shared..].iter().copied()).collect::<Vec<_>>().join("/"));
    }
    if same(address.trim_start_matches('/'), was) {
        return Some(if address.starts_with('/') { format!("/{now}") } else { now.into() });
    }
    let name = |path: &str| places::key(path.rsplit('/').next().unwrap_or(path));
    let only = others.iter().filter(|other| name(other) == name(was)).count() == 1;
    (!address.contains('/') && only && name(was) == places::key(address)).then(|| now.rsplit('/').next().unwrap_or(now).into())
}
