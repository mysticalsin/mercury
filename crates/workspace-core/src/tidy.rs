//! "Tidy folders": moves the notes of an older vault into the directories of their folders,
//! after a person has seen where each one goes, and back again.

use std::collections::HashSet;
use std::fs;

use serde::{Deserialize, Serialize};

use crate::files::{Problem, settings};
use crate::format::{FormatError, NoteItem, atomic_write, safe_join};
use crate::vault::{WorkspaceVault, taken};
use crate::places;

/// The last move, kept on this computer so that it can be undone.
const JOURNAL: &str = "tidy.json";

type Result<T> = std::result::Result<T, FormatError>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TidyMove {
    pub id: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyPlan {
    pub moves: Vec<TidyMove>,
    pub skipped: Vec<Problem>,
    pub can_undo: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct TidyResult {
    pub moved: Vec<TidyMove>,
    pub skipped: Vec<Problem>,
}

fn skip(path: &str, reason: &str) -> Problem {
    Problem { path: path.into(), reason: reason.into() }
}

fn parent(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |p| p.0)
}

impl WorkspaceVault {
    /// Which notes are not in their folder, and where each would go. Nothing changes.
    pub fn tidy_plan(&self) -> TidyPlan {
        let mut plan = TidyPlan { can_undo: !self.journal().is_empty(), ..Default::default() };
        let mut claimed = HashSet::new();
        let mut notes = self.load_notes();
        notes.sort_by(|a, b| a.path.cmp(&b.path));
        let problems = self.problems();
        for note in notes.iter().filter(|n| !places::in_place(&n.path, &n.folder)) {
            if places::is_away(&self.root().join(&note.path)) || problems.iter().any(|p| p.path == note.path) {
                plan.skipped.push(skip(&note.path, "This file is in the cloud, not on this computer."));
                continue;
            }
            let Some(dir) = places::directory(self.root(), &note.folder) else {
                plan.skipped.push(skip(&note.path, "A link or a file is where its folder would be."));
                continue;
            };
            if dir == parent(&note.path) {
                continue;
            }
            let name = note.path.rsplit_once('/').map_or(note.path.as_str(), |p| p.1);
            let stem = name.rsplit_once('.').map_or(name, |p| p.0);
            let to = places::free(self.root(), &dir, stem, &claimed);
            claimed.insert(places::key(&to));
            plan.moves.push(TidyMove { id: note.id.clone(), from: note.path.clone(), to });
        }
        plan
    }

    /// Moves the notes of a plan a person has seen. One that changed since stays where it is.
    pub fn tidy_move(&self, seen: &[TidyMove]) -> Result<TidyResult> {
        let _lock = self.lock()?;
        let plan = self.tidy_plan();
        let mut done = TidyResult { skipped: plan.skipped, ..Default::default() };
        let mut ready = Vec::new();
        for wanted in seen {
            match plan.moves.iter().find(|m| *m == wanted) {
                Some(found) => ready.push(found.clone()),
                None => done.skipped.push(skip(&wanted.from, "This note changed after the list was made.")),
            }
        }
        if ready.is_empty() {
            return Ok(done);
        }
        // Written first, so that a move cut short can still be undone.
        self.save_journal(&ready)?;
        for step in ready {
            match self.rename_note(&step.id, &step.from, &step.to) {
                Ok(()) => done.moved.push(step),
                Err(e) => done.skipped.push(skip(&step.from, &e.to_string())),
            }
        }
        self.save_journal(&done.moved)?;
        Ok(done)
    }

    /// Puts back what is still where the last move put it.
    pub fn tidy_undo(&self) -> Result<TidyResult> {
        let _lock = self.lock()?;
        let mut done = TidyResult::default();
        let mut left = Vec::new();
        for step in self.journal() {
            match self.rename_note(&step.id, &step.to, &step.from) {
                Ok(()) => {
                    places::prune(self.root(), parent(&step.to));
                    done.moved.push(TidyMove { id: step.id, from: step.to, to: step.from });
                }
                Err(e) => {
                    done.skipped.push(skip(&step.to, &e.to_string()));
                    left.push(step);
                }
            }
        }
        self.save_journal(&left)?;
        Ok(done)
    }

    /// Renames the file of the note `id` from `from`, when it is still there and `to` is free.
    fn rename_note(&self, id: &str, from: &str, to: &str) -> Result<()> {
        let changed = |why: &str| Err(FormatError::Conflict(why.into()));
        let mut note: NoteItem = match self.note(id) {
            Ok(note) if note.path == from => note,
            _ => return changed("This note was moved or removed since."),
        };
        if places::is_away(&safe_join(self.root(), from)?) {
            return changed("This file is in the cloud, not on this computer.");
        }
        let linked = parent(to).split('/').skip(1).collect::<Vec<_>>();
        if places::spelled(self.root(), places::ROOT.into(), &linked).is_none() {
            return changed("A link or a file is where its folder would be.");
        }
        if taken(&safe_join(self.root(), to)?) {
            return changed("Another file has that name now.");
        }
        self.rename_file(&mut note, to.to_string())
    }

    fn journal(&self) -> Vec<TidyMove> {
        settings(&self.state_dir().join(JOURNAL)).ok().flatten().unwrap_or_default()
    }

    fn save_journal(&self, moves: &[TidyMove]) -> Result<()> {
        let path = self.state_dir().join(JOURNAL);
        if moves.is_empty() {
            let _ = fs::remove_file(path);
            return Ok(());
        }
        atomic_write(&path, &serde_json::to_vec(moves).map_err(|e| FormatError::Validation(e.to_string()))?)
    }

    /// Takes notes out of the journal, whose old file names may be their titles.
    pub(crate) fn forget_tidy(&self, ids: &[&str]) {
        let mut moves = self.journal();
        moves.retain(|m| !ids.contains(&m.id.as_str()));
        let _ = self.save_journal(&moves);
    }
}
