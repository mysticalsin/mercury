//! Writing, moving, copying and attaching to notes.

use super::*;

impl WorkspaceVault {
    /// Renames the file of a note. The caller holds the lock, and `to` is free.
    pub(crate) fn rename_file(&self, note: &mut NoteItem, to: String) -> Result<()> {
        // Locking renames too, and writes nothing into any other file.
        if !note.locked {
            self.keep_ids(note)?;
        }
        let (from, target) = (safe_join(&self.root, &note.path)?, safe_join(&self.root, &to)?);
        fs::create_dir_all(target.parent().expect("a file in a folder"))?;
        places::rename_new(&from, &target)?;
        self.forget(&note.path);
        note.path = to;
        let item = self.reload(&note.path)?;
        let _ = self.index_file(&note.path, Some(&item));
        Ok(())
    }

    /// Writes into the files the ids that a move of `note` would change: its own when the file
    /// does not say it, and those of copies that were told apart from it by their names. A file
    /// that is written for this also gets its dates, which until now were those of the file.
    fn keep_ids(&self, note: &mut NoteItem) -> Result<()> {
        let copy_of = |n: &NoteItem| n.id == format!("{}-{}", note.id, &version_of(n.path.as_bytes())[..6]);
        let found: Vec<Arc<NoteItem>> =
            all!(self.shared.files.lock().expect("vault files"), Note).filter(|n| !n.locked && (n.path == note.path || copy_of(n))).cloned().collect();
        for stored in found {
            let Some(content) = with_id(&stored.raw_markdown, &stored.id, [("created", &stored.created), ("updated", &stored.updated)]) else { continue };
            self.put(&stored.path, &content)?;
            if stored.path == note.path && stored.version == note.version {
                note.version = version_of(content.as_bytes());
            }
        }
        Ok(())
    }

    /// Moves a note's file into the directory of its folder. When that cannot be, it goes into
    /// `Notes`, where the line in the file says which folder it is in.
    pub(super) fn relocate(&self, note: &mut NoteItem) -> Result<()> {
        // One that could not be written afterwards is left as it is, also in its place.
        if places::in_place(&note.path, &note.folder) || (note.locked && note.encrypted_blob.is_none()) {
            return Ok(());
        }
        if places::is_away(&safe_join(&self.root, &note.path)?) {
            return Err(FormatError::Unavailable("This note is still in the cloud, not on this computer, so it was not moved.".into()));
        }
        let dir = places::directory(&self.root, &note.folder).unwrap_or_else(|| places::ROOT.into());
        let was = note.path.clone();
        let Some((old, name)) = was.rsplit_once('/').filter(|(old, _)| *old != dir) else { return Ok(()) };
        let stem = name.rsplit_once('.').map_or(name, |p| p.0);
        self.rename_file(note, places::free(&self.root, &dir, stem, &HashSet::new()))?;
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
    pub(super) fn set_folder(&self, mut note: NoteItem, folder: String) -> Result<NoteItem> {
        note.folder = folder.clone();
        self.relocate(&mut note)?;
        let mut note = self.reread(&note.path)?;
        note.folder = folder;
        note.updated = now();
        self.put_note(&note)
    }

    /// The attachment files that notes other than the one at `rel` refer to, as when a note
    /// was copied in the Finder.
    pub(crate) fn files_of_others(&self, rel: &str) -> HashSet<String> {
        self.load_notes().into_iter().filter(|n| n.path != rel).flat_map(|n| n.attachments).map(|f| f.path).collect()
    }

    pub fn save_note(&self, edit: NoteEdit) -> Result<NoteItem> {
        let _lock = self.lock()?;
        self.save_note_held(edit)
    }

    pub(crate) fn save_note_held(&self, edit: NoteEdit) -> Result<NoteItem> {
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
            note.body = scrub_secrets(&body).redacted_text;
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
        if !note.path.is_empty() && moved {
            self.relocate(&mut note)?;
        }
        if note.path.is_empty() {
            note.path = places::new_note(&self.root, &note.folder, &note.title);
        } else if !old_title.is_empty() && old_title != note.title {
            // Links to the old title keep working.
            let linked = |n: &&Arc<NoteItem>| n.outgoing_links.iter().any(|l| link_name(l).eq_ignore_ascii_case(&old_title));
            let used = {
                let files = self.shared.files.lock().expect("vault files");
                let named = |t: &&Arc<TaskItem>| t.source.as_deref().is_some_and(|s| link_name(s).eq_ignore_ascii_case(&old_title));
                all!(files, Note).find(linked).is_some() || all!(files, Task).find(named).is_some()
            };
            let title = note.title.clone();
            note.aliases.retain(|a| !a.eq_ignore_ascii_case(&title));
            if used && !note.aliases.iter().any(|a| a.eq_ignore_ascii_case(&old_title)) {
                note.aliases.push(old_title);
            }
        }
        self.put_note(&note)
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
        let folder = if note.path.starts_with("Notes/") { note.folder.as_str() } else { places::ROOT };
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
        self.put_note(&note)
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
