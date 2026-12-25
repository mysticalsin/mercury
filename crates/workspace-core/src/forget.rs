//! "Forget about ...": where a name or a phrase stands in the person's own files, taking it out for
//! good, and the salted mark that is all that stays of it, so that a connected app cannot bring it
//! back.

use std::fs;

use ring::digest::{SHA256, digest};
use serde::Serialize;

use crate::format::{FormatError, atomic_write};
use crate::meetings::{ActionEdit, MeetingEdit};
use crate::transcript;
use crate::search::fold;
use crate::vault::{NoteEdit, TaskEdit, WorkspaceVault};

/// Where the marks of a vault are kept. It goes with the folder, so that another computer knows them.
const MARKS: &str = ".rain/forgotten";

type Result<T> = std::result::Result<T, FormatError>;

fn words(text: &str) -> Vec<String> {
    fold(text).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// What the person asked to forget, as words. Capitals, accents and punctuation do not count.
#[derive(Clone, Debug)]
pub struct Term(Vec<Vec<String>>);

impl Term {
    /// Nothing for a term that is so short that it would take out half of everything.
    pub fn new(text: &str) -> Option<Self> {
        let words = words(text);
        (words.iter().map(|w| w.chars().count()).sum::<usize>() >= 3).then_some(Self(vec![words]))
    }

    /// Another spelling of the same name, looked for and forgotten with it.
    pub fn also(&mut self, name: &str) {
        self.0.extend(Self::new(name).into_iter().flat_map(|term| term.0));
    }

    pub fn found_in(&self, text: &str) -> bool {
        let all = words(text);
        self.0.iter().any(|phrase| all.windows(phrase.len()).any(|run| run == phrase))
    }

    pub fn mark(&self) -> Mark {
        mark(&self.0[0])
    }

    /// A mark for every spelling.
    pub fn marks(&self) -> Vec<Mark> {
        self.0.iter().map(|phrase| mark(phrase)).collect()
    }

    /// The text without the lines that hold the term.
    pub fn strip(&self, text: &str) -> String {
        let mut lengths: Vec<usize> = self.0.iter().map(Vec::len).collect();
        lengths.sort_unstable();
        lengths.dedup();
        strip(text, &lengths, |run| self.0.iter().any(|phrase| phrase == run))
    }
}

/// Takes out every line that a run of words which `holds` stands on, also a run that goes from one
/// line into the next. The other lines stay as they are.
fn strip(text: &str, lengths: &[usize], holds: impl Fn(&[String]) -> bool) -> String {
    let mut lines: Vec<&str> = text.split('\n').collect();
    loop {
        let (mut all, mut at) = (Vec::new(), Vec::new());
        for (n, line) in lines.iter().enumerate() {
            for word in words(line) {
                all.push(word);
                at.push(n);
            }
        }
        let mut gone = vec![false; lines.len()];
        for &length in lengths {
            for (first, run) in all.windows(length).enumerate() {
                if holds(run) {
                    gone[at[first]..=at[first + length - 1]].fill(true);
                }
            }
        }
        if !gone.contains(&true) {
            return lines.join("\n");
        }
        let mut gone = gone.into_iter();
        lines.retain(|_| gone.next() != Some(true));
    }
}

fn hashed(salt: &str, phrase: &str) -> String {
    let sum = digest(&SHA256, format!("{salt}\n{phrase}").as_bytes());
    sum.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn mark(phrase: &[String]) -> Mark {
    let salt = uuid::Uuid::new_v4().simple().to_string();
    let hash = hashed(&salt, &phrase.join(" "));
    Mark { salt, words: phrase.len(), hash, kept: Vec::new() }
}

/// All that stays of a forgotten term.
#[derive(Clone, Debug)]
pub struct Mark {
    salt: String,
    words: usize,
    hash: String,
    /// What the person left unticked: the ids of items and copies this mark never touches.
    pub kept: Vec<String>,
}

impl Mark {
    pub fn line(&self) -> String {
        let mut line = format!("{} {} {}", self.salt, self.words, self.hash);
        for id in &self.kept {
            line.push(' ');
            line.push_str(id);
        }
        line
    }

    pub fn parse(line: &str) -> Option<Self> {
        let mut parts = line.split_whitespace();
        let (salt, count, hash) = (parts.next()?, parts.next()?.parse().ok()?, parts.next()?);
        let kept = parts.map(String::from).collect();
        (count > 0).then(|| Self { salt: salt.into(), words: count, hash: hash.into(), kept })
    }

    fn is(&self, run: &[String]) -> bool {
        run.len() == self.words && hashed(&self.salt, &run.join(" ")) == self.hash
    }
}

#[derive(Clone, Debug, Default)]
pub struct Marks(pub Vec<Mark>);

impl Marks {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The marks that hold for one item: not those under which the person left it as it is.
    pub fn for_ref(&self, id: &str) -> Self {
        Self(self.0.iter().filter(|mark| !mark.kept.iter().any(|kept| kept == id)).cloned().collect())
    }

    pub fn found_in(&self, text: &str) -> bool {
        if self.is_empty() {
            return false;
        }
        let words = words(text);
        self.0.iter().any(|mark| words.windows(mark.words).any(|run| mark.is(run)))
    }

    pub fn strip(&self, text: &str) -> String {
        if !self.found_in(text) {
            return text.to_string();
        }
        let mut lengths: Vec<usize> = self.0.iter().map(|mark| mark.words).collect();
        lengths.sort_unstable();
        lengths.dedup();
        strip(text, &lengths, |run| self.0.iter().any(|mark| mark.is(run)))
    }
}

/// One place of the person's files where the term stands.
#[derive(Clone, Debug, Serialize)]
pub struct Place {
    /// What [`WorkspaceVault::forget_place`] takes.
    pub key: String,
    /// `note`, `copy`, `versions`, `task`, `meeting`, `file` or `trash`.
    pub kind: &'static str,
    pub title: String,
    /// What ticking it does.
    pub detail: String,
}

fn place(key: String, kind: &'static str, title: &str, detail: &str) -> Place {
    Place { key, kind, title: title.into(), detail: detail.into() }
}

const WHOLE: &str = "Deleted for good, with its earlier versions.";
const LINES: &str = "The lines that name it are taken out, and earlier versions are deleted.";

impl WorkspaceVault {
    /// The marks kept in this folder.
    pub fn forgotten(&self) -> Marks {
        let text = fs::read_to_string(self.root().join(MARKS)).unwrap_or_default();
        Marks(text.lines().filter_map(Mark::parse).collect())
    }

    pub fn keep_mark(&self, mark: &Mark) -> Result<()> {
        let _lock = self.lock()?;
        let path = self.root().join(MARKS);
        let mut text = fs::read_to_string(&path).unwrap_or_default();
        text.push_str(&mark.line());
        text.push('\n');
        atomic_write(&path, text.as_bytes())?;
        Ok(())
    }

    /// Every place of this folder that holds the term, and how many locked notes were not looked
    /// into. A locked note is never named.
    pub fn places_of(&self, term: &Term) -> (Vec<Place>, usize) {
        let mut out = Vec::new();
        let mut locked = 0;
        for note in self.load_notes() {
            if note.locked {
                locked += 1;
                continue;
            }
            let heading = term.found_in(&note.title) || note.aliases.iter().any(|a| term.found_in(a));
            let named = heading || term.found_in(&note.body) || note.tags.iter().any(|t| term.found_in(t));
            let kind = if note.source_app.is_some() { "copy" } else { "note" };
            if named {
                out.push(place(format!("note:{}", note.id), kind, &note.title, if heading { WHOLE } else { LINES }));
            }
            for file in note.attachments.iter().filter(|file| term.found_in(&file.name)) {
                out.push(place(format!("file:{}/{}", note.id, file.id), "file", &file.name, WHOLE));
            }
            let old = self.versions(&note.id).unwrap_or_default();
            let older = old.iter().any(|v| {
                self.version(&note.id, &v.id).is_ok_and(|v| term.found_in(&v.title) || term.found_in(&v.body))
            });
            if older && !named {
                out.push(place(format!("versions:{}", note.id), "versions", &note.title, "All its earlier versions are deleted."));
            }
        }
        for task in self.load_tasks() {
            let heading = term.found_in(&task.title);
            if heading || term.found_in(&task.body) || task.assignee.as_deref().is_some_and(|a| term.found_in(a)) {
                let detail = if heading { "Deleted for good." } else { "The name and the lines that hold it are taken out." };
                out.push(place(format!("task:{}", task.id), "task", &task.title, detail));
            }
        }
        for meeting in self.load_meetings() {
            let heading = term.found_in(&meeting.title);
            let attended = meeting.attendees.iter().any(|a| term.found_in(a));
            if heading || attended || term.found_in(&meeting.search_text()) || term.found_in(&meeting.transcript) {
                let detail = if heading { "Deleted for good." } else { "The name and the lines that hold it are taken out." };
                out.push(place(format!("meeting:{}", meeting.id), "meeting", &meeting.title, detail));
            }
        }
        for item in self.list_trash() {
            let folder = self.root().join(".rain/trash").join(&item.id);
            let inside = || {
                let files = fs::read_dir(&folder).into_iter().flatten().flatten();
                files
                    .filter(|f| f.file_name() != "item.json" && f.metadata().is_ok_and(|m| m.len() < 2_000_000))
                    .any(|f| fs::read_to_string(f.path()).is_ok_and(|text| term.found_in(&text)))
            };
            // A locked note in the trash has a neutral title and sealed files.
            if term.found_in(&item.title) || inside() {
                out.push(place(format!("trash:{}", item.id), "trash", &item.title, "Removed from the trash for good."));
            }
        }
        (out, locked)
    }

    /// Takes the term out of one place, for good.
    pub fn forget_place(&self, key: &str, term: &Term) -> Result<()> {
        let gone = || FormatError::NotFound("This place is no longer there.".into());
        let (kind, id) = key.split_once(':').ok_or_else(gone)?;
        match kind {
            "note" => self.forget_in_note(id, term),
            "versions" => Ok(self.drop_versions(id)?),
            "task" => self.forget_in_task(id, term),
            "meeting" => self.forget_in_meeting(id, term),
            "trash" => self.purge(id),
            "file" => {
                let (note, file) = id.split_once('/').ok_or_else(gone)?;
                self.delete_attachment(note, file)?;
                for item in self.list_trash().into_iter().filter(|item| item.holds(note, file)) {
                    self.purge(&item.id)?;
                }
                Ok(self.drop_versions(note)?)
            }
            _ => Err(gone()),
        }
    }

    fn forget_in_note(&self, id: &str, term: &Term) -> Result<()> {
        let note = self.note(id)?;
        if term.found_in(&note.title) || note.aliases.iter().any(|a| term.found_in(a)) {
            self.delete_note(id)?;
            for item in self.list_trash().into_iter().filter(|item| item.deleted_note() == Some(id)) {
                self.purge(&item.id)?;
            }
            return Ok(());
        }
        let tags = note.tags.iter().filter(|t| !term.found_in(t)).cloned().collect();
        self.save_note(NoteEdit {
            id: Some(id.into()),
            body: Some(term.strip(&note.body)),
            tags: Some(tags),
            // A copy stays a copy that nobody edited, so the next sync does not set it aside.
            source_title: note.source_app.is_some().then(|| note.title.clone()),
            version: Some(note.version),
            ..Default::default()
        })?;
        Ok(self.drop_versions(id)?)
    }

    fn forget_in_task(&self, id: &str, term: &Term) -> Result<()> {
        let task = self.task(id)?;
        if term.found_in(&task.title) {
            self.delete_task(id)?;
            for item in self.list_trash().into_iter().filter(|item| item.kind == "task" && item.path == task.path) {
                self.purge(&item.id)?;
            }
            return Ok(());
        }
        let named = task.assignee.as_deref().is_some_and(|a| term.found_in(a));
        self.save_task(TaskEdit {
            id: Some(id.into()),
            body: Some(term.strip(&task.body)),
            assignee: named.then(String::new),
            version: Some(task.version),
            ..Default::default()
        })?;
        Ok(())
    }

    fn forget_in_meeting(&self, id: &str, term: &Term) -> Result<()> {
        let meeting = self.meeting(id)?;
        if term.found_in(&meeting.title) {
            self.delete_meeting(id)?;
            for item in self.list_trash().into_iter().filter(|item| item.kind == "meeting" && item.path == meeting.path) {
                self.purge(&item.id)?;
            }
            return Ok(());
        }
        let kept = |lines: &[String]| Some(lines.iter().filter(|l| !term.found_in(l)).cloned().collect::<Vec<_>>());
        let actions = meeting.action_items.iter().filter(|a| {
            !term.found_in(&a.text) && !a.owner.as_deref().is_some_and(|o| term.found_in(o))
        });
        self.update_meeting(id, MeetingEdit {
            attendees: kept(&meeting.attendees),
            summary: Some(term.strip(&meeting.summary)),
            decisions: kept(&meeting.decisions),
            action_items: Some(actions.map(|a| ActionEdit { text: a.text.clone(), done: a.done }).collect()),
            risks: kept(&meeting.risks),
            questions: kept(&meeting.questions),
            transcript: Some(term.strip(&meeting.transcript)),
            version: Some(meeting.version.clone()),
            ..Default::default()
        })?;
        self.forget_around_meeting(id, term)
    }

    /// What no edit of a meeting reaches: the words above the first section, sections of other names,
    /// and what is kept beside the note. Then it is read again, so that nothing is called forgotten
    /// that is still there.
    fn forget_around_meeting(&self, id: &str, term: &Term) -> Result<()> {
        let _lock = self.lock()?;
        let mut meeting = self.meeting(id)?;
        meeting.intro = term.strip(&meeting.intro);
        meeting.other = term.strip(&meeting.other);
        meeting.sections.retain(|title| !term.found_in(title));
        let saved = self.put_meeting(&meeting)?;
        let mut beside = String::new();
        if let (Some(mut spoken), Some(rel)) = (self.spoken(id), transcript::file_of(id)) {
            spoken.meta.draft = spoken.meta.draft.filter(|d| !serde_json::to_string(d).is_ok_and(|d| term.found_in(&d)));
            spoken.meta.speakers.retain(|_, name| !term.found_in(name));
            for line in &mut spoken.lines {
                line.text = term.strip(&line.text);
            }
            spoken.lines.retain(|line| !line.text.trim().is_empty());
            beside = spoken.render();
            atomic_write(&self.inside(&rel)?, beside.as_bytes())?;
        }
        let parts = [saved.search_text(), saved.attendees.join("\n"), saved.sections.join("\n"), beside];
        if parts.iter().any(|part| term.found_in(part)) {
            let why = "It still stands in this meeting, in a place Mercury cannot rewrite. Open it and take it out.";
            return Err(FormatError::Validation(why.into()));
        }
        Ok(())
    }
}
