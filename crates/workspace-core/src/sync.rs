//! Folders that are kept the same on several Macs and a server. Each Mac talks to the server alone.
//! What happens to a file is one function, [`decide`], of three things: what both had the last time,
//! what is here now and what is there now. No clock is asked. A round is [`run`]; it can be cut off
//! between any two steps and started again, and it overwrites a file only with the file it expects
//! to replace.

pub mod folder;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::format::{safe_filename, version_of};
use crate::places;

/// What one file of one side looks like. Equal versions are equal bytes.
pub type Version = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Both sides hold the same, or neither holds anything.
    Same,
    Send,
    Take,
    TrashHere,
    TrashThere,
    /// Both changed it: the server keeps its copy, and ours is saved beside it.
    Both,
}

/// The one rule. An edit wins over a deletion, so that no text is lost. A file written or moved
/// there since both last held it counts as edited even with the same words: it is not the file the
/// other side changed or deleted, so it is neither replaced without a copy nor thrown away.
pub fn decide(had: Option<&Had>, mine: Option<&Entry>, theirs: Option<&Entry>) -> Step {
    let same_file = |stamp: &str, entry: Option<&Entry>| entry.is_none_or(|e| e.stamp == stamp);
    let remade = had.map(|h| (!same_file(&h.here, mine), !same_file(&h.there, theirs))).unwrap_or_default();
    match by_words(had.map(|h| h.version.as_str()), mine.map(|m| m.version.as_str()), theirs.map(|t| t.version.as_str())) {
        Step::TrashHere if remade.0 => Step::Send,
        Step::TrashThere if remade.1 => Step::Take,
        Step::Take if remade.0 && mine.is_some() => Step::Both,
        Step::Send if remade.1 && theirs.is_some() => Step::Both,
        step => step,
    }
}

fn by_words(had: Option<&str>, mine: Option<&str>, theirs: Option<&str>) -> Step {
    if mine == theirs {
        Step::Same
    } else if theirs == had {
        // Only this side changed.
        if mine.is_some() { Step::Send } else { Step::TrashThere }
    } else if mine == had {
        if theirs.is_some() { Step::Take } else { Step::TrashHere }
    } else if mine.is_none() {
        Step::Take
    } else if theirs.is_none() {
        Step::Send
    } else {
        Step::Both
    }
}

/// A step that would delete this many of a folder's files waits for a yes: more than twenty, and
/// more than a quarter of what the folder held. What was deleted here without a question in the
/// last day counts with it, so that a server cannot empty a folder a few files at a time.
pub fn too_many(deleted: usize, held: usize) -> bool {
    deleted > 20 && deleted * 4 > held
}

/// What two names that a Mac takes for one have in common: capitals, and the way an accent is
/// written.
pub fn key(path: &str) -> String {
    places::key(path)
}

/// Whether `key` is `one` or lies under it.
fn under(key: &str, one: &str) -> bool {
    key.strip_prefix(one).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// As this side spells it.
    pub path: String,
    pub version: Version,
    /// Tells one writing of the file from another with the same words.
    #[serde(default)]
    pub stamp: String,
    #[serde(default)]
    pub locked: bool,
    /// The id a note says it has; a locked one keeps the id it was locked under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The key of the note this file is attached to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
}

/// One side's folder, by key.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Listing {
    /// False when the folder is not there, as with a disk that is not plugged in.
    pub there: bool,
    pub files: BTreeMap<String, Entry>,
    /// Keys of files and folders that could not be looked at, with why. Nothing is done to them,
    /// and they are not taken for deleted.
    #[serde(default)]
    pub unknown: BTreeMap<String, String>,
}

/// What both sides held the last time they agreed about a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Had {
    pub path: String,
    pub version: Version,
    /// The stamp of the file on this Mac and on the server.
    #[serde(default)]
    pub here: String,
    #[serde(default)]
    pub there: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// How the server spells the name, when that is not as `path` does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theirs: Option<String>,
}

impl Had {
    /// Both sides hold these words, in the files with these stamps.
    fn agreed(path: &str, theirs: &str, entry: &Entry, here: &str, there: &str) -> Self {
        let theirs = (theirs != path).then(|| theirs.into());
        Self { path: path.into(), version: entry.version.clone(), here: here.into(), there: there.into(), of: entry.of.clone(), theirs }
    }
}

pub type Base = BTreeMap<String, Had>;

/// The other side cannot be reached, or this one cannot go on. The round stops here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cut(pub String);

/// What became of one change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Done {
    /// Made, with the stamp of the file that is there now.
    Done(String),
    /// The file was not the one expected. The next round looks again.
    Changed,
    /// This one file cannot be written. The others go on.
    Refused(String),
}

pub trait Side {
    fn list(&mut self, folder: &str) -> Result<Listing, Cut>;
    fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>, Cut>;
    /// Writes when the file is as `expected` says: `None`, not there.
    fn write(&mut self, path: &str, content: &[u8], expected: Option<&str>) -> Result<Done, Cut>;
    /// Moves the file to the trash when it still is as `expected` says.
    fn trash(&mut self, path: &str, expected: &str) -> Result<Done, Cut>;
    fn make(&mut self, folder: &str) -> Result<(), Cut>;
    /// The lock id of a locked note on this side that was the open note `note` at `path`.
    fn locked_as(&mut self, _path: &str, _note: &str) -> Result<Option<String>, Cut> {
        Ok(None)
    }
    /// Takes out of the other side's list the attachments that belong, on this side, to a note
    /// outside `folder`.
    fn leave_others_files(&mut self, _listing: &mut Listing, _folder: &str) {}
    /// Changes the capitals or accents in a file's name, when it is as `expected` says.
    fn rename(&mut self, _from: &str, _to: &str, _expected: &str) -> Result<Done, Cut> {
        Ok(Done::Refused("A change of capitals or accents cannot be made on this side.".into()))
    }
    /// Removes a file that was renamed on the other side, when it is as `expected` says. Its words
    /// are at `to` by now, so no trash gets a copy.
    fn moved(&mut self, path: &str, expected: &str, _to: &str) -> Result<Done, Cut> {
        self.trash(path, expected)
    }
    /// Saves a copy of this side's own words under a new name.
    fn copy(&mut self, path: &str, content: &[u8]) -> Result<Done, Cut> {
        self.write(path, content, None)
    }
    /// Removes for good a file whose words are now in the locked note `locked`, which has to be
    /// here: a trash would keep them in the open. `note` is the id the open note had.
    fn close(&mut self, path: &str, expected: &str, _note: &str, _locked: &str) -> Result<Done, Cut> {
        self.trash(path, expected)
    }
}

/// What a Mac remembers about one folder between rounds.
pub trait Memory {
    fn base(&mut self) -> Result<Base, Cut>;
    /// Losing the last few of these in a crash costs a second copy at the worst, never a text.
    fn record(&mut self, key: &str, had: Option<Had>) -> Result<(), Cut>;
    /// Keeps a file on this Mac from now on. It has to be stored before this returns.
    fn keep(&mut self, key: &str) -> Result<(), Cut>;
    /// How many files were deleted on this Mac without a question in the last day.
    fn gone_lately(&mut self) -> Result<usize, Cut> {
        Ok(0)
    }
    /// One more was deleted here.
    fn gone(&mut self, _path: &str) -> Result<(), Cut> {
        Ok(())
    }
    /// Stores what was recorded so far, before it returns.
    fn save(&mut self) -> Result<(), Cut>;
}

/// Deletions by path: the ones that wait for a yes, or the ones a person said yes to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deletions {
    /// Would be deleted on this Mac.
    pub here: BTreeSet<String>,
    /// Would be deleted on the server.
    pub there: BTreeSet<String>,
    /// Open files of this Mac that a lock made elsewhere would remove for good. Only a yes for
    /// exactly these does it: the other side's word alone never takes open text away.
    #[serde(default)]
    pub locked: BTreeSet<String>,
}

impl Deletions {
    pub fn is_empty(&self) -> bool {
        self.here.is_empty() && self.there.is_empty() && self.locked.is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct Change {
    pub key: String,
    pub step: Step,
    pub here: Option<Entry>,
    pub there: Option<Entry>,
    pub had: Option<Had>,
    /// One side changed capitals or accents in the name. `here` and `there` spell it as it will be.
    pub rename: Option<Rename>,
    /// For a deletion that is a rename: the key and the name under which the file arrives.
    pub moved_to: Option<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct Rename {
    /// Whether the server's file is the one to rename.
    pub there: bool,
    pub from: String,
}

#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub changes: Vec<Change>,
    pub waiting: Deletions,
    /// Keys of files that stay on this Mac from now on, because sending them would put the words of
    /// a note that was locked elsewhere in the open.
    pub stays: Vec<String>,
    /// Files left alone, and why.
    pub skipped: BTreeMap<String, String>,
    /// Why nothing at all is done.
    pub stopped: Option<String>,
    /// Files that are kept although a deletion seemed to be theirs.
    pub anew: Vec<String>,
    /// Deletions on this Mac that go without a question, by path. A rename is none of them.
    pub unasked: BTreeSet<String>,
}

impl Plan {
    pub fn count(&self, step: Step) -> usize {
        self.changes.iter().filter(|change| change.step == step).count()
    }

    /// Names that change on the server while the words stay as they are.
    pub fn renamed_there(&self) -> usize {
        self.changes.iter().filter(|c| c.step == Step::Same && c.rename.as_ref().is_some_and(|r| r.there)).count()
    }
}

pub const GONE_HERE: &str = "This folder is not there on this Mac, so nothing is changed or deleted. Is a disk not plugged in? If you emptied it on purpose, make the folder again.";
pub const GONE_THERE: &str = "This folder is not there on the server, so nothing is changed or deleted. If it was emptied on purpose, make the folder again there.";

/// The keys of `kept`, and of the files that are attached to a kept note.
fn left_out(kept: &BTreeSet<String>, key: &str, of: Option<&str>, unknown: &[&BTreeMap<String, String>]) -> bool {
    let matches = |one: &str| under(key, one) || of.is_some_and(|of| under(of, one));
    kept.iter().any(|one| matches(one)) || unknown.iter().any(|list| list.keys().any(|one| matches(one)))
}

/// What a round would do, before [`hold`] takes out what has to be asked. `kept` are the keys that
/// stay on this Mac.
fn plan(base: &Base, here: &Listing, there: &Listing, kept: &BTreeSet<String>) -> Plan {
    let mut plan = Plan::default();
    if !(base.is_empty() || here.there && there.there) {
        plan.stopped = Some(if here.there { GONE_THERE } else { GONE_HERE }.into());
        return plan;
    }
    let unknown = [&here.unknown, &there.unknown];
    for listing in unknown {
        plan.skipped.extend(listing.clone());
    }
    let keys: BTreeSet<&String> = base.keys().chain(here.files.keys()).chain(there.files.keys()).collect();
    for key in keys {
        let (had, mine, theirs) = (base.get(key), here.files.get(key), there.files.get(key));
        let of = mine.and_then(|m| m.of.as_deref()).or(theirs.and_then(|t| t.of.as_deref())).or(had.and_then(|h| h.of.as_deref()));
        if left_out(kept, key, of, &unknown) {
            continue;
        }
        let step = decide(had, mine, theirs);
        // Nothing to write down either.
        let known = match (had, mine, theirs) {
            (Some(had), Some(mine), Some(theirs)) => *had == Had::agreed(&mine.path, &theirs.path, mine, &mine.stamp, &theirs.stamp),
            (had, mine, _) => had.is_none() && mine.is_none(),
        };
        let (mut mine, mut theirs) = (mine.cloned(), theirs.cloned());
        let rename = respelled(had, mine.as_mut(), theirs.as_mut());
        if step == Step::Same && known && rename.is_none() {
            continue;
        }
        plan.changes.push(Change { key: key.clone(), step, here: mine, there: theirs, had: had.cloned(), rename, moved_to: None });
    }
    stay(&mut plan, base, here, there);
    plan.anew = both_ways(&mut plan);
    moves(&mut plan);
    plan
}

/// A name whose capitals or accents one side changed since both agreed is changed on the other side
/// too. When both did, the server's stays.
fn respelled(had: Option<&Had>, mine: Option<&mut Entry>, theirs: Option<&mut Entry>) -> Option<Rename> {
    let (had, mine, theirs) = (had?, mine?, theirs?);
    if mine.path == theirs.path || mine.of.is_some() {
        return None;
    }
    if theirs.path != *had.theirs.as_ref().unwrap_or(&had.path) {
        Some(Rename { there: false, from: std::mem::replace(&mut mine.path, theirs.path.clone()) })
    } else if mine.path != had.path {
        Some(Rename { there: true, from: std::mem::replace(&mut theirs.path, mine.path.clone()) })
    } else {
        None
    }
}

/// Whether `new` is the note `old` under another name. An id that is only made from the name says
/// nothing of that: any note so named has it.
fn same_note(old: &Entry, new: &Entry) -> bool {
    let name = |path: &str| crate::slugify(std::path::Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or_default());
    old.locked == new.locked && old.note == new.note && old.note.as_ref().is_some_and(|id| *id != name(&old.path))
}

/// A file that is deleted on one side while the same words, or the same note, arrive under another
/// name was renamed. Each arrival answers for one deletion.
fn moves(plan: &mut Plan) {
    let mut taken = BTreeSet::new();
    for by_note in [false, true] {
        for at in 0..plan.changes.len() {
            let change = &plan.changes[at];
            let (arrives, old) = match change.step {
                Step::TrashHere => (Step::Take, &change.here),
                Step::TrashThere => (Step::Send, &change.there),
                _ => continue,
            };
            let Some(old) = old.as_ref().filter(|_| change.moved_to.is_none()) else { continue };
            let found = plan.changes.iter().find_map(|c| {
                let new = if arrives == Step::Take { &c.there } else { &c.here };
                let new = new.as_ref().filter(|_| (c.step == arrives || c.step == Step::Same) && c.had.is_none())?;
                let same = if by_note { same_note(old, new) } else { new.version == old.version };
                (same && !taken.contains(&(arrives == Step::Take, c.key.clone()))).then(|| (c.key.clone(), new.path.clone()))
            });
            if let Some(found) = found {
                taken.insert((arrives == Step::Take, found.0.clone()));
                plan.changes[at].moved_to = Some(found);
            }
        }
    }
}

/// An edit of a note that was deleted on the server would send it back. When the deletion was a
/// lock, which renames the file, the open words stay on this Mac instead. It is taken for a lock
/// when a locked note there has the same id, or when a locked note has just arrived that is not
/// the lock of another note open here. A person can send what was held back by mistake.
fn stay(plan: &mut Plan, base: &Base, here: &Listing, there: &Listing) {
    let locked: BTreeSet<&str> = there.files.values().filter(|e| e.locked).filter_map(|e| e.note.as_deref()).collect();
    let open: BTreeSet<&str> = here.files.values().filter(|e| !e.locked).filter_map(|e| e.note.as_deref()).collect();
    let unexplained = |e: &Entry| e.note.as_deref().is_none_or(|id| !open.contains(id));
    let arriving = there.files.iter().any(|(key, e)| e.locked && !base.contains_key(key) && unexplained(e));
    let mut stays = Vec::new();
    plan.changes.retain(|change| {
        let edited_and_gone = change.step == Step::Send && change.had.is_some() && change.there.is_none();
        let opens = change.here.as_ref().is_some_and(|mine| {
            !mine.locked
                && (mine.note.is_some() || mine.of.is_some())
                && (arriving || mine.note.as_deref().is_some_and(|id| locked.contains(id)))
        });
        if edited_and_gone && opens {
            stays.push(change.key.clone());
        }
        !(edited_and_gone && opens)
    });
    plan.stays = stays;
}

/// A file is not thrown away on one side in a round that also takes its words off the other side,
/// by a deletion or by replacing them. That is what files renamed there and back between two rounds
/// look like, so the file stays and is sent or fetched again. Returns those files: what was known
/// of them is forgotten before anything is done, so that a round cut off half way keeps them too.
fn both_ways(plan: &mut Plan) -> Vec<String> {
    let words = |entry: &Option<Entry>| entry.as_ref().map(|e| e.version.clone());
    let leaving = |trash: Step, replace: Step| -> BTreeSet<Version> {
        plan.changes
            .iter()
            .filter_map(|c| {
                let side = if matches!(trash, Step::TrashHere) { &c.here } else { &c.there };
                (c.step == trash || c.step == replace).then(|| words(side)).flatten()
            })
            .collect()
    };
    let (from_here, from_there) = (leaving(Step::TrashHere, Step::Take), leaving(Step::TrashThere, Step::Send));
    let mut anew = Vec::new();
    for change in &mut plan.changes {
        match change.step {
            Step::TrashHere if words(&change.here).is_some_and(|v| from_there.contains(&v)) => change.step = Step::Send,
            Step::TrashThere if words(&change.there).is_some_and(|v| from_here.contains(&v)) => change.step = Step::Take,
            _ => continue,
        }
        anew.push(change.key.clone());
    }
    anew
}

/// Notes that are replaced by their locked form in this round, by key: here (`true`) and on the
/// server.
fn locking(plan: &Plan) -> (BTreeSet<String>, BTreeSet<String>) {
    let turned = |step: Step| {
        let locks = |c: &&Change| {
            let (open, sealed) = if step == Step::Take { (&c.here, &c.there) } else { (&c.there, &c.here) };
            c.step == step && open.as_ref().is_some_and(|e| !e.locked) && sealed.as_ref().is_some_and(|e| e.locked)
        };
        plan.changes.iter().filter(locks).map(|c| c.key.clone()).collect()
    };
    (turned(Step::Take), turned(Step::Send))
}

/// Takes the deletions out of the plan when there are too many of them. A file that was renamed is
/// not a deletion, and neither is one that a lock takes: that has a question of its own.
/// `lately` is how many files were deleted here without a question in the last day.
fn hold(plan: &mut Plan, closing: &Closing, held: usize, yes: &Deletions, lately: usize) {
    let (locked_here, locked_there) = locking(plan);
    for (deletes, locked, here) in [(Step::TrashHere, &locked_here, true), (Step::TrashThere, &locked_there, false)] {
        let agreed = if here { &yes.here } else { &yes.there };
        let mut deleted = BTreeSet::new();
        for change in plan.changes.iter().filter(|c| c.step == deletes && c.moved_to.is_none() && !closing.contains_key(&c.key)) {
            let Some(had) = &change.had else { continue };
            let with_a_lock = had.of.as_ref().is_some_and(|of| closing.contains_key(of) || locked.contains(of));
            if !(with_a_lock || agreed.contains(&had.path) || here && yes.locked.contains(&had.path)) {
                deleted.insert(had.path.clone());
            }
        }
        let before = if here { lately } else { 0 };
        if !too_many(deleted.len() + before, held + before) {
            if here {
                plan.unasked = deleted;
            }
            continue;
        }
        plan.changes.retain(|c| c.step != deletes || !c.had.as_ref().is_some_and(|had| deleted.contains(&had.path)));
        if here {
            plan.waiting.here = deleted;
        } else {
            plan.waiting.there = deleted;
        }
    }
}

pub struct Asked<'a> {
    pub folder: &'a str,
    pub kept: &'a BTreeSet<String>,
    pub yes: &'a Deletions,
    /// For the name of a copy: today, and whose it is.
    pub date: &'a str,
    pub from: &'a str,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Report {
    pub sent: usize,
    pub taken: usize,
    pub trashed_here: usize,
    pub trashed_there: usize,
    /// The copies saved beside a file that both sides changed.
    pub copies: Vec<String>,
    pub waiting: Deletions,
    pub skipped: BTreeMap<String, String>,
    pub stopped: Option<String>,
    /// Changes that found another file than expected, for the next round.
    pub again: usize,
}

impl Report {
    /// Nothing is left to do.
    pub fn in_step(&self) -> bool {
        self.again == 0 && self.waiting.is_empty() && self.skipped.is_empty() && self.stopped.is_none()
    }
}

const OUTSIDE: &str = "The server named this file although it is not in the chosen folder, so it is left alone.";

/// What the other side lists for the chosen folder, under the keys this Mac gives the names. It is
/// another computer's word: only a file in that folder, or one attached to a note in it, counts,
/// and never one of Mercury's own folders or a hidden file.
fn within(far: Listing, folder: &str) -> Listing {
    let (top, attached) = (key(folder), key("Attachments"));
    let unknown = far.unknown.into_iter().map(|(at, why)| (key(&at), why)).collect();
    let mut listing = Listing { there: far.there, unknown, ..Listing::default() };
    // Where the own files of each listed note of the folder are.
    let notes = far.files.values().filter(|e| e.of.is_none() && under(&key(&e.path), &top));
    let own: BTreeMap<String, String> = notes.filter_map(|e| Some((key(&e.path), folder::own_files(e.note.as_deref()?)))).collect();
    for mut entry in far.files.into_values() {
        let at = key(&entry.path);
        entry.of = entry.of.map(|of| key(&of));
        let belongs = match &entry.of {
            Some(of) => under(&at, &attached) && own.get(of).is_some_and(|dir| at.starts_with(dir.as_str())),
            None => under(&at, &top),
        };
        if belongs && folder::carried(&entry.path) {
            listing.files.insert(at, entry);
        } else {
            listing.unknown.insert(at, OUTSIDE.into());
        }
    }
    listing
}

/// One round between this Mac and the server. `before` sees the plan before anything is done, and
/// can stop it.
pub fn run(
    here: &mut dyn Side,
    there: &mut dyn Side,
    memory: &mut dyn Memory,
    asked: &Asked,
    before: &mut dyn FnMut(&Plan) -> Result<(), Cut>,
) -> Result<Report, Cut> {
    run_with_progress(here, there, memory, asked, before, &mut |_, _| {})
}

/// Same as [`run`], calling `on_progress(done, total)` before the first change and after each one.
pub fn run_with_progress(
    here: &mut dyn Side,
    there: &mut dyn Side,
    memory: &mut dyn Memory,
    asked: &Asked,
    before: &mut dyn FnMut(&Plan) -> Result<(), Cut>,
    on_progress: &mut dyn FnMut(usize, usize),
) -> Result<Report, Cut> {
    let base = memory.base()?;
    let (mut mine, mut theirs) = (here.list(asked.folder)?, within(there.list(asked.folder)?, asked.folder));
    here.leave_others_files(&mut theirs, asked.folder);
    // A folder that is new on a side is made there. One that was there before and is gone is not.
    if base.is_empty() {
        if !mine.there {
            here.make(asked.folder)?;
            mine.there = true;
        }
        if !theirs.there {
            there.make(asked.folder)?;
            theirs.there = true;
        }
    }
    let mut plan = plan(&base, &mine, &theirs, asked.kept);
    let closing = closings(here, there, &mut plan)?;
    hold(&mut plan, &closing, base.len(), asked.yes, memory.gone_lately()?);
    before(&plan)?;
    // What a locked note needs arrives before the note; nothing is deleted before the rest arrived.
    plan.changes.sort_by_key(|c| (matches!(c.step, Step::TrashHere | Step::TrashThere), !c.key.starts_with("attachments/")));
    let mut report = Report {
        waiting: plan.waiting.clone(),
        skipped: plan.skipped.clone(),
        stopped: plan.stopped.clone(),
        ..Report::default()
    };
    for key in &plan.stays {
        memory.keep(key)?;
    }
    for key in &plan.anew {
        memory.record(key, None)?;
    }
    if !plan.anew.is_empty() {
        memory.save()?;
    }
    // Names a deletion is still coming to, now or after a yes. No copy is saved under one of them,
    // or the deletion would take the copy along.
    let trashes = plan.changes.iter().filter(|c| matches!(c.step, Step::TrashHere | Step::TrashThere));
    let doomed: BTreeSet<String> =
        trashes.map(|c| c.key.clone()).chain(plan.waiting.here.iter().chain(&plan.waiting.there).map(|path| key(path))).collect();
    let listed = Listed { theirs: &theirs, doomed, unasked: &plan.unasked, locking: locking(&plan).0 };
    // Keys of files that are on both sides by now.
    let mut arrived = BTreeSet::new();
    let total = plan.changes.len();
    on_progress(0, total);
    for (done, change) in plan.changes.iter().enumerate() {
        apply(here, there, memory, asked, &listed, &closing, change, &mut arrived, &mut report)?;
        on_progress(done + 1, total);
    }
    Ok(report)
}

/// By the key of an open note that a lock took away: the id it had and the id it is locked under.
type Closing = BTreeMap<String, (String, String)>;

/// A lock renames a note and seals its files, which looks like deletions. The side that no longer
/// has the open form is asked whether it locked it. What it did is closed and not trashed, and an
/// edit of it stays on this Mac.
fn closings(here: &mut dyn Side, there: &mut dyn Side, plan: &mut Plan) -> Result<Closing, Cut> {
    let mut closing = Closing::new();
    let mut stays: BTreeSet<String> = plan.stays.iter().cloned().collect();
    for change in &plan.changes {
        let (lost, open, deleted): (&mut dyn Side, _, _) = match change.step {
            Step::TrashHere => (&mut *there, &change.here, true),
            Step::TrashThere => (&mut *here, &change.there, true),
            Step::Send if change.had.is_some() && change.there.is_none() => (&mut *there, &change.here, false),
            _ => continue,
        };
        let Some(open) = open.as_ref().filter(|e| !e.locked && e.of.is_none()) else { continue };
        let Some(note) = open.note.as_deref() else { continue };
        let Some(locked) = lost.locked_as(&open.path, note)? else { continue };
        if deleted {
            closing.insert(change.key.clone(), (note.to_string(), locked));
        } else {
            stays.insert(change.key.clone());
        }
    }
    // An edited attachment of such a note holds its words too.
    plan.changes.retain(|change| {
        let of = change.here.as_ref().and_then(|e| e.of.as_ref());
        let held = stays.contains(&change.key)
            || change.step == Step::Send && change.there.is_none() && of.is_some_and(|of| stays.contains(of) || closing.contains_key(of));
        if held && !plan.stays.contains(&change.key) {
            plan.stays.push(change.key.clone());
        }
        !held
    });
    Ok(closing)
}

/// What a change needs to know about the rest of the round.
struct Listed<'a> {
    theirs: &'a Listing,
    doomed: BTreeSet<String>,
    unasked: &'a BTreeSet<String>,
    locking: BTreeSet<String>,
}

/// The content of a file, when it still is what the listing said.
fn still(side: &mut dyn Side, entry: &Entry) -> Result<Option<Vec<u8>>, Cut> {
    Ok(side.read(&entry.path)?.filter(|content| version_of(content) == entry.version))
}

/// The stamp of the file, when the change was made.
fn done(done: Done, path: &str, report: &mut Report) -> Option<String> {
    match done {
        Done::Done(stamp) => return Some(stamp),
        Done::Changed => report.again += 1,
        Done::Refused(why) => {
            report.skipped.insert(path.to_string(), why);
        }
    }
    None
}

/// Whether taking `content` would put a locked note over the open one here, and so remove its words
/// on the other side's word. That waits for a yes, which the report asks for. What the content says
/// counts, not what the list said of it.
fn waits(asked: &Asked, mine: &Entry, theirs: &Entry, content: &[u8], report: &mut Report) -> bool {
    let waits = !mine.locked && folder::says_locked(&theirs.path, content) && !asked.yes.locked.contains(&mine.path);
    if waits {
        report.waiting.locked.insert(mine.path.clone());
    }
    waits
}

#[expect(clippy::too_many_arguments)]
fn apply(
    here: &mut dyn Side,
    there: &mut dyn Side,
    memory: &mut dyn Memory,
    asked: &Asked,
    listed: &Listed,
    closing: &Closing,
    change: &Change,
    arrived: &mut BTreeSet<String>,
    report: &mut Report,
) -> Result<(), Cut> {
    let key = change.key.as_str();
    let of = change.here.as_ref().or(change.there.as_ref()).and_then(|e| e.of.as_ref());
    let closed = closing.get(key).or_else(|| of.and_then(|of| closing.get(of)));
    let moved = change.moved_to.as_ref().filter(|_| closed.is_none());
    // A renamed file is removed only once it is there under its new name.
    if moved.is_some_and(|(to, _)| !arrived.contains(to)) {
        report.again += 1;
        return Ok(());
    }
    let remove = |side: &mut dyn Side, file: &Entry| match (closed, moved) {
        (Some((note, locked)), _) => side.close(&file.path, &file.version, note, locked),
        (None, Some((_, to))) => side.moved(&file.path, &file.version, to),
        (None, None) => side.trash(&file.path, &file.version),
    };
    if let (Some(rename), Some(mine), Some(theirs)) = (&change.rename, &change.here, &change.there) {
        let (side, file): (&mut dyn Side, _) = if rename.there { (&mut *there, theirs) } else { (&mut *here, mine) };
        if done(side.rename(&rename.from, &file.path, &file.version)?, &file.path, report).is_none() {
            return Ok(());
        }
        match change.step {
            Step::Same if rename.there => report.sent += 1,
            Step::Same => report.taken += 1,
            _ => {}
        }
    }
    match (change.step, &change.here, &change.there) {
        (Step::Same, Some(mine), Some(theirs)) => {
            memory.record(key, Some(Had::agreed(&mine.path, &theirs.path, mine, &mine.stamp, &theirs.stamp)))?;
            arrived.insert(key.into());
        }
        (Step::Send, Some(mine), theirs) => {
            let Some(content) = still(here, mine)? else {
                report.again += 1;
                return Ok(());
            };
            let to = theirs.as_ref().map_or(&mine.path, |t| &t.path);
            if let Some(stamp) = done(there.write(to, &content, theirs.as_ref().map(|t| t.version.as_str()))?, &mine.path, report) {
                report.sent += 1;
                memory.record(key, Some(Had::agreed(&mine.path, to, mine, &mine.stamp, &stamp)))?;
                arrived.insert(key.into());
            }
        }
        (Step::Take, mine, Some(theirs)) => {
            let Some(content) = still(there, theirs)? else {
                report.again += 1;
                return Ok(());
            };
            if mine.as_ref().is_some_and(|mine| waits(asked, mine, theirs, &content, report)) {
                return Ok(());
            }
            let to = mine.as_ref().map_or(&theirs.path, |m| &m.path);
            if let Some(stamp) = done(here.write(to, &content, mine.as_ref().map(|m| m.version.as_str()))?, to, report) {
                report.taken += 1;
                memory.record(key, Some(Had::agreed(to, &theirs.path, theirs, &stamp, &theirs.stamp)))?;
                arrived.insert(key.into());
            }
        }
        (Step::TrashHere, Some(mine), _) => {
            // What a lock takes is gone for good, and the files of a note that waits wait with it.
            let with_note = of.is_some_and(|of| report.waiting.locked.iter().any(|held| places::key(held) == *of));
            if (closed.is_some() || with_note) && !asked.yes.locked.contains(&mine.path) {
                report.waiting.locked.insert(mine.path.clone());
                return Ok(());
            }
            // A file of a note that is replaced by its locked form goes with that, not to a trash.
            if closed.is_none() && of.is_some_and(|of| listed.locking.contains(of)) && !asked.yes.locked.contains(&mine.path) {
                report.again += 1;
                return Ok(());
            }
            if done(remove(here, mine)?, &mine.path, report).is_some() {
                report.trashed_here += 1;
                if change.had.as_ref().is_some_and(|had| listed.unasked.contains(&had.path)) {
                    memory.gone(&mine.path)?;
                }
                memory.record(key, None)?;
            }
        }
        (Step::TrashThere, _, Some(theirs)) => {
            if done(remove(there, theirs)?, &theirs.path, report).is_some() {
                report.trashed_there += 1;
                memory.record(key, None)?;
            }
        }
        (Step::Both, Some(mine), Some(theirs)) => both(here, there, memory, asked, listed, mine, theirs, report)?,
        // Gone on both sides.
        _ => memory.record(key, None)?,
    }
    Ok(())
}

/// The name of the copy of `path`: `Plan (from My Mac, 2026-12-24).md`.
pub fn beside(path: &str, from: &str, date: &str, n: usize) -> String {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => (stem, format!(".{ending}")),
        _ => (name, String::new()),
    };
    let mut end = stem.len().min(150);
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    let more = if n > 1 { format!(" {n}") } else { String::new() };
    let from: String = safe_filename(from, "another computer").chars().take(30).collect();
    places::join(folder, &format!("{} (from {from}, {date}{more}){ending}", &stem[..end]))
}

/// Saves our copy beside the server's, then takes the server's. Cut off anywhere and run again, it
/// finds the copy it made and goes on.
#[expect(clippy::too_many_arguments)]
fn both(
    here: &mut dyn Side,
    there: &mut dyn Side,
    memory: &mut dyn Memory,
    asked: &Asked,
    listed: &Listed,
    mine: &Entry,
    theirs: &Entry,
    report: &mut Report,
) -> Result<(), Cut> {
    let (Some(ours), Some(content)) = (still(here, mine)?, still(there, theirs)?) else {
        report.again += 1;
        return Ok(());
    };
    if waits(asked, mine, theirs, &content, report) {
        return Ok(());
    }
    // A locked note's title and text never leave in the open: the copy of one side of it stays here.
    let stays = mine.locked || theirs.locked;
    for n in 1..100 {
        let copy = beside(&mine.path, asked.from, asked.date, n);
        let at = key(&copy);
        let server = listed.theirs.files.get(&at);
        if listed.doomed.contains(&at) || server.is_some_and(|known| known.version != mine.version) {
            continue;
        }
        // The stamp of the copy on this Mac, when it was made just now.
        let mut made = None;
        match here.read(&copy)? {
            Some(found) if found != ours => continue,
            Some(_) => {}
            None => {
                if stays {
                    memory.keep(&at)?;
                }
                made = done(here.copy(&copy, &ours)?, &copy, report);
                if made.is_none() {
                    return Ok(());
                }
            }
        }
        if stays {
            memory.keep(&at)?;
        } else {
            let sent = match server {
                Some(known) => Some(known.stamp.clone()),
                None => done(there.write(&copy, &ours, None)?, &copy, report),
            };
            // A copy left from a round that was cut off is written down by the next one.
            if let (Some(made), Some(sent)) = (&made, sent) {
                memory.record(&at, Some(Had::agreed(&copy, &copy, mine, made, &sent)))?;
            }
        }
        report.copies.push(copy);
        if let Some(stamp) = done(here.write(&mine.path, &content, Some(&mine.version))?, &mine.path, report) {
            report.taken += 1;
            memory.record(&key(&mine.path), Some(Had::agreed(&mine.path, &theirs.path, theirs, &stamp, &theirs.stamp)))?;
        }
        return Ok(());
    }
    report.skipped.insert(mine.path.clone(), "There are too many copies of this file beside it.".into());
    Ok(())
}
