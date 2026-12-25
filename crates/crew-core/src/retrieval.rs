//! One search over everything that is known: the Brain's records and the person's own notes, tasks
//! and meetings. Every caller has already dropped what its reader may not use, so nothing else is
//! ever ranked, counted or quoted. Ask, the search field, the agents' tools, `/search` and the
//! tools for other programs all come here.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;
use serde::Serialize;
use serde_json::{Map, Value, json};
use workspace_core::transcript::minute_at;
use workspace_core::MeetingRecord;
use workspace_core::embed::{self, Model};
use workspace_core::search::fold;
use workspace_core::{SearchHit, WorkspaceVault};

use crate::entry::clip;
use crate::{Ctx, Entry, Result, Store, brain, recall, settings, store::now, workspaces};

/// Said when nothing is good enough.
pub const NOT_FOUND: &str = "I did not find this.";
/// Put behind a sentence of a model that names no passage.
pub const UNSOURCED: &str = "(not from your sources)";
/// The same nearness note search asks of a passage.
const NEAR: f32 = 0.35;
/// How much of the question's weight a passage must hold, when it holds less than half of its words.
const ENOUGH: f64 = 0.45;
/// The most different words of a question that are looked for. Each one is matched against every
/// passage.
const MOST_WORDS: usize = 200;
/// Notes the index is asked for before they are ranked.
const CANDIDATES: usize = 40;

const COMMON: &str = "to do a an for on that of the is are or this please find it in my and how who we our me about \
    what know can tell where with at be why when would you which any show research write draft create prepare \
    information list search brief from much many does did has have had was were will could should there their them \
    they its his her whom whose been get got give some us your not no yes if by as these those than then so does \
    say says said need hand hi hello hey thanks thank summarise summarize summary explain bonjour salut merci \
    le la les un une des du de et est sont quel quelle quels quelles qui que quoi quand comment combien pour avec \
    sur dans au aux ce cette ces mon ma mes notre nos votre vos leur leurs il elle on nous vous je tu son sa ses se \
    ne pas plus en qu avons avez ont ete etre avoir doit fait faire dit";

/// Written with a capital wherever they stand, so they are no name a source has to know.
const NO_NAME: &str = "mercury monday tuesday wednesday thursday friday saturday sunday january february march april may \
    june july august september october november december";

/// Where something comes from. Your own words come before copies, your company's website before both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Yours,
    Website,
    Copy,
}

/// One thing that can be found, from any store.
#[derive(Clone, Debug)]
pub struct Source {
    /// `knowledge`, or what the note index calls it: `note`, `task`, `meeting`, ...
    pub store: String,
    pub id: String,
    pub version: Value,
    pub title: String,
    /// Other words that name it. A match here counts double, like one in the title.
    pub labels: String,
    pub text: String,
    /// The file of a note; empty for a record.
    pub path: String,
    /// When it was said or last changed, in milliseconds.
    pub date: i64,
    /// `workspace`, `private:<address>`, `room:<id>`, `agent:<id>` or `yours`.
    pub readers: String,
    pub origin: Origin,
    /// Stored vectors of the parts of this version. Without them they are made when needed.
    pub vectors: Option<Vec<u8>>,
}

/// A passage that answers, and where it stands. `start` and `end` count characters of the text.
#[derive(Clone, Debug, Serialize)]
pub struct Hit {
    pub store: String,
    pub id: String,
    pub version: Value,
    pub title: String,
    pub passage: String,
    pub start: usize,
    pub end: usize,
    pub stated_on: i64,
    pub audience: String,
    pub origin: Origin,
    pub path: String,
    pub score: f64,
    /// Where in a meeting the passage was said, as `41:10`.
    pub minute: Option<String>,
}

impl Hit {
    /// As a citation is kept and shown.
    pub fn view(&self) -> Value {
        let mut out = json!({"store": self.store, "id": self.id, "version": self.version, "title": self.title,
            "excerpt": self.passage, "start": self.start, "end": self.end, "date": self.stated_on,
            "readers": self.audience});
        if let Some(minute) = &self.minute {
            out["minute"] = minute.clone().into();
        }
        if self.origin == Origin::Website {
            out["from"] = "your website".into();
        }
        out
    }
}

/// How much words, meaning, age and origin count. 1 is the usual weight and 0 leaves one out.
#[derive(Clone, Copy, Debug)]
pub struct Weights {
    pub words: f64,
    pub meaning: f64,
    pub age: f64,
    pub origin: f64,
}

impl Default for Weights {
    fn default() -> Self {
        Self { words: 1.0, meaning: 1.0, age: 1.0, origin: 1.0 }
    }
}

impl Weights {
    /// From the person's own settings, which are percent.
    pub fn of(prefs: &Map<String, Value>) -> Self {
        let one = |key: &str| prefs.get(key).and_then(Value::as_f64).map_or(1.0, |percent| percent / 100.0);
        Self { words: one("searchWords"), meaning: one("searchMeaning"), age: one("searchAge"), origin: one("searchOrigin") }
    }

    pub fn mine(ctx: &Ctx) -> Self {
        settings::personal(ctx).map(|prefs| Self::of(&prefs)).unwrap_or_default()
    }

    /// The same for a caller that has the database and no workspace.
    pub fn stored(db: &Connection, person: &str) -> Self {
        let text = db.query_row("SELECT prefs FROM accounts WHERE address=?", [person], |r| r.get::<_, String>(0));
        text.ok().and_then(|text| serde_json::from_str(&text).ok()).map(|prefs| Self::of(&prefs)).unwrap_or_default()
    }
}

struct Term {
    raw: String,
    stem: String,
    /// Written with a capital inside the question, or a number: a name the answer must know.
    name: bool,
}

/// A word without its most usual endings, so that "prices" finds "price" and "companies" "company".
fn stem(word: &str) -> String {
    let mut out = word.to_string();
    // The plural goes first, so that "promises", "promised" and "promise" end up alike.
    if out.len() > 3 && out.ends_with(['s', 'x']) && !out.ends_with("ss") {
        out.pop();
    }
    for end in ["ing", "ed", "al"] {
        if out.len() > end.len() + 3 && out.ends_with(end) {
            out.truncate(out.len() - end.len());
        }
    }
    if out.len() > 3 && out.ends_with('e') {
        out.pop();
    }
    if out.len() > 3 && out.ends_with('y') {
        out.pop();
        out.push('i');
    }
    out
}

fn split(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty())
}

fn stems(text: &str) -> HashSet<String> {
    // Each word is folded once, however often a long note says it.
    let words: HashSet<&str> = split(text).collect();
    words.into_iter().map(|word| stem(&fold(word))).collect()
}

/// The words of a question that say what it is about.
fn terms(query: &str) -> Vec<Term> {
    words_of(query, false)
}

/// Whether `text` may answer the question: one that names someone or something is answered only by
/// what holds one of those names.
pub fn may_answer(query: &str, text: &str) -> bool {
    let (terms, words) = (asked(query).0, stems(text));
    !terms.iter().any(|term| term.name) || terms.iter().any(|term| term.name && holds(&words, term, false))
}

/// The words to look for. A question made of common words alone is looked for as it stands, and the
/// second value says so: such words are only good enough in a heading, or in a search field.
fn asked(query: &str) -> (Vec<Term>, bool) {
    let telling = terms(query);
    if telling.is_empty() { (words_of(query, true), true) } else { (telling, false) }
}

fn words_of(query: &str, common_too: bool) -> Vec<Term> {
    let common: HashSet<&str> = COMMON.split_whitespace().collect();
    let no_name: HashSet<&str> = NO_NAME.split_whitespace().collect();
    let mut out: Vec<Term> = Vec::new();
    let mut had = HashSet::new();
    let mut before = String::new();
    for word in split(query) {
        let raw = fold(word);
        // The word after a greeting is whoever is greeted.
        let greeted = matches!(before.as_str(), "hi" | "hello" | "hey" | "bonjour" | "salut");
        let at = word.as_ptr() as usize - query.as_ptr() as usize;
        let last = query[..at].chars().rev().find(|c| c.is_alphanumeric() || matches!(c, '.' | '!' | '?' | '\n'));
        // A capital that only opens a sentence says nothing about the word.
        let opens = !last.is_some_and(char::is_alphanumeric);
        let capital = word.chars().next().is_some_and(|c| c.is_uppercase() || c.is_ascii_digit());
        let name = capital && !opens && !greeted && !no_name.contains(raw.as_str());
        before.clone_from(&raw);
        if raw.chars().count() < 2 || !common_too && common.contains(raw.as_str()) || !had.insert(raw.clone()) {
            continue;
        }
        out.push(Term { stem: stem(&raw), raw, name });
    }
    if out.len() > MOST_WORDS {
        shorten(query, &had, &mut out);
    }
    out
}

/// Keeps [`MOST_WORDS`] of them, in their order: the last different words of the text, where a
/// question typed under a pasted text stands, and then its first ones.
fn shorten(query: &str, had: &HashSet<String>, words: &mut Vec<Term>) {
    let mut end = HashSet::new();
    for word in query.rsplit(|c: char| !c.is_alphanumeric()) {
        if end.len() == MOST_WORDS / 2 {
            break;
        }
        let raw = fold(word);
        if had.contains(&raw) {
            end.insert(raw);
        }
    }
    let mut room = MOST_WORDS - end.len();
    words.retain(|term| {
        end.contains(&term.raw) || room > 0 && {
            room -= 1;
            true
        }
    });
}

/// One letter added, left out, changed or swapped with the next.
pub(crate) fn close(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (x, y) = (&a[same..], &b[same..]);
    let tail = |x: &[char], y: &[char], cut: usize, other: usize| x.len() >= cut && y.len() >= other && x[cut..] == y[other..];
    let swapped = x.len() > 1 && y.len() > 1 && x[0] == y[1] && x[1] == y[0] && x[2..] == y[2..];
    a.len().min(b.len()) >= 4 && (tail(x, y, 1, 1) || tail(x, y, 1, 0) || tail(x, y, 0, 1) || swapped)
}

/// Whether `words` answer to `term`. `typing` lets the last word be unfinished.
fn holds(words: &HashSet<String>, term: &Term, typing: bool) -> bool {
    let open = term.raw.chars().count() >= if typing { 2 } else { 5 };
    words.contains(&term.stem) || open && words.iter().any(|word| word.starts_with(&term.stem))
}

/// A heading also answers to a name that is spelled nearly right.
fn names(heading: &HashSet<String>, term: &Term, typing: bool) -> bool {
    holds(heading, term, typing) || term.stem.len() >= 5 && heading.iter().any(|word| close(word, &term.stem))
}

/// Sentences and lines of a text, as byte ranges.
pub(crate) fn pieces(text: &str) -> Vec<(usize, usize)> {
    let (mut out, mut start) = (Vec::new(), 0);
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let next = chars.peek().map(|(_, next)| *next);
        let stop = c == '\n' || matches!(c, '.' | '!' | '?') && next.is_none_or(char::is_whitespace);
        if stop {
            out.push((start, at + if c == '\n' { 0 } else { c.len_utf8() }));
            start = at + c.len_utf8();
        }
    }
    out.push((start, text.len()));
    out.retain(|(from, to)| !text[*from..*to].trim().is_empty());
    for (from, to) in &mut out {
        let inner = text[*from..*to].trim_start();
        *from = *to - inner.len();
        *to = *from + inner.trim_end().len();
    }
    out
}

/// Up to three pieces from `at`, not past an empty line.
fn window(text: &str, pieces: &[(usize, usize)], at: usize) -> (usize, usize) {
    let Some(&(from, mut to)) = pieces.get(at) else { return (0, 0) };
    for &(next, end) in pieces.iter().skip(at + 1).take(2) {
        if text[to..next].matches('\n').count() > 1 || end - from > 1200 {
            break;
        }
        to = end;
    }
    (from, to)
}

/// The byte range of one part of [`embed::passages`], which are runs of 110 words.
fn part(text: &str, number: usize) -> (usize, usize) {
    const WORDS: usize = 110;
    let base = text.as_ptr() as usize;
    let mut words = text.split_whitespace().skip(number * WORDS).take(WORDS).peekable();
    let Some(first) = words.peek().map(|word| word.as_ptr() as usize - base) else { return (0, 0) };
    let last = words.last().map_or(first, |word| word.as_ptr() as usize - base + word.len());
    (first, last)
}

/// How near the nearest part of a source is, and which part that is.
fn nearest(source: &Source, model: &Model, wanted: &[i8]) -> Option<(f32, usize)> {
    let made = || {
        let parts = embed::passages(&source.title, &source.text).into_iter();
        parts.flat_map(|part| model.encode(&part).unwrap_or_else(|| vec![0; model.width()])).map(|v| v as u8).collect()
    };
    let stored: Vec<u8> = source.vectors.clone().unwrap_or_else(made);
    let parts = stored.chunks_exact(wanted.len()).enumerate().map(|(at, part)| {
        let part: Vec<i8> = part.iter().map(|value| *value as i8).collect();
        (embed::similarity(wanted, &part), at)
    });
    parts.max_by(|a, b| a.0.total_cmp(&b.0)).filter(|(near, _)| *near >= NEAR)
}

struct Found<'a> {
    source: &'a Source,
    span: (usize, usize),
    words: f64,
    near: Option<f32>,
}

/// The sources that are good enough for the question, best first. Nothing is good enough for a
/// question no passage holds enough of, or that names something no source knows. `typing` is for a
/// search field, where the last word may be unfinished. No words at all find everything.
pub fn rank(sources: &[Source], model: Option<&Model>, query: &str, weights: Weights, typing: bool, limit: usize) -> Vec<Hit> {
    let (terms, weak) = asked(query);
    let everything = split(query).next().is_none();
    let read: Vec<(HashSet<String>, HashSet<String>)> =
        sources.iter().map(|s| (stems(&format!("{} {}", s.title, s.labels)), stems(&s.text))).collect();
    // A word few sources have says more than one most of them have.
    let mut unknown = false;
    let rare: Vec<f64> = terms
        .iter()
        .enumerate()
        .map(|(at, term)| {
            let typing = typing && at + 1 == terms.len();
            let have = read.iter().filter(|(head, body)| holds(body, term, typing) || names(head, term, typing)).count();
            unknown |= have == 0 && term.name;
            (1.0 + sources.len() as f64 / (have as f64).max(0.5)).ln()
        })
        .collect();
    let all: f64 = rare.iter().sum();
    let wanted = model.and_then(|model| Some((model, model.encode(query)?)));
    let mut found = Vec::new();
    let named = terms.iter().any(|term| term.name);
    for (source, (head, body)) in sources.iter().zip(&read) {
        // What answers a question that names someone or something holds one of those names itself.
        if named && !terms.iter().any(|term| term.name && (holds(body, term, typing) || names(head, term, typing))) {
            continue;
        }
        let text = source.text.as_str();
        let pieces = pieces(text);
        let weight = |span: (usize, usize)| -> Vec<bool> {
            let words = stems(&text[span.0..span.1]);
            terms.iter().enumerate().map(|(at, term)| holds(&words, term, typing && at + 1 == terms.len())).collect()
        };
        let sum = |held: &[bool]| held.iter().zip(&rare).filter(|(held, _)| **held).map(|(_, rare)| rare).sum::<f64>();
        let mut best = (0.0, 0);
        for (at, piece) in pieces.iter().enumerate() {
            let score = sum(&weight(*piece));
            if score > best.0 {
                best = (score, at);
                // Nothing later can hold more than every word, and a long note has many lines.
                if score >= all {
                    break;
                }
            }
        }
        let mut span = window(text, &pieces, best.1);
        let inside = weight(span);
        let heading: Vec<bool> =
            terms.iter().enumerate().map(|(at, term)| names(head, term, typing && at + 1 == terms.len())).collect();
        let held: Vec<bool> = inside.iter().zip(&heading).map(|(a, b)| *a || *b).collect();
        let count = held.iter().filter(|held| **held).count();
        let answers = !unknown
            && count > 0
            && match weak {
                true => count == terms.len() && (typing || heading.iter().all(|held| *held)),
                false => count * 2 >= terms.len() || sum(&held) >= all * ENOUGH,
            };
        let enough = everything || answers;
        let words = if enough { sum(&inside) + 2.0 * sum(&heading) } else { 0.0 };
        let near = wanted.as_ref().and_then(|(model, wanted)| nearest(source, model, wanted));
        if !enough && near.is_none() {
            continue;
        }
        if !enough && let Some((_, number)) = near {
            span = part(text, number);
        }
        found.push(Found { source, span, words, near: near.map(|(near, _)| near) });
    }
    let most = found.iter().map(|f| f.words).fold(0.0, f64::max);
    let today = now();
    let mut ranked: Vec<(bool, f64, Found)> = found
        .into_iter()
        .map(|f| {
            let words = if most > 0.0 { f.words / most } else { 0.0 };
            // A page that only brushes the question does not outrank a real answer.
            let website = f.source.origin == Origin::Website && (f.near.is_some() || f.words > 0.0 && words >= 0.5);
            let from = match f.source.origin {
                Origin::Website if website => 1.0,
                Origin::Yours => 0.15,
                _ => 0.0,
            };
            let days = (today - f.source.date).max(0) as f64 / 86_400_000.0;
            let age = 0.1 / (1.0 + days / 180.0);
            let score = weights.words * words
                + weights.meaning * f64::from(f.near.unwrap_or(0.0))
                + weights.age * age
                + weights.origin * from;
            (website && weights.origin >= 1.0, score, f)
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then(b.2.source.date.cmp(&a.2.source.date)).then(a.2.source.id.cmp(&b.2.source.id))
    });
    let hits = ranked.into_iter().take(limit).map(|(_, score, f)| {
        let (from, to) = f.span;
        let passage = clip(&f.source.text[from..to], 1200);
        let start = f.source.text[..from].chars().count();
        Hit {
            store: f.source.store.clone(),
            id: f.source.id.clone(),
            version: f.source.version.clone(),
            title: f.source.title.clone(),
            end: start + passage.chars().count(),
            passage,
            start,
            stated_on: f.source.date,
            audience: f.source.readers.clone(),
            origin: f.source.origin,
            path: f.source.path.clone(),
            score,
            minute: (f.source.store == "meeting").then(|| minute_at(&f.source.text, start)).flatten(),
        }
    });
    hits.collect()
}

pub(crate) fn millis(date: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(date)
        .map(|at| at.timestamp_millis())
        .or_else(|_| {
            let day = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d");
            day.map(|day| day.and_time(chrono::NaiveTime::MIN).and_utc().timestamp_millis())
        })
        .unwrap_or(0)
}

/// One meeting in stretches, so that a question about it alone can name several minutes. The first
/// holds what the note says about it, the others the transcript.
pub fn meeting_parts(m: &MeetingRecord) -> Vec<Source> {
    const STRETCH: usize = 900;
    let actions: Vec<&str> = m.action_items.iter().map(|a| a.text.as_str()).collect();
    let noted = [m.summary.clone(), m.decisions.join("\n"), actions.join("\n"), m.risks.join("\n")];
    let mut texts = vec![noted.into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n")];
    let mut said = String::new();
    for line in m.transcript.lines().filter(|line| !line.trim().is_empty()) {
        if said.len() + line.len() > STRETCH && !said.is_empty() {
            texts.push(std::mem::take(&mut said));
        }
        said += line;
        said.push('\n');
    }
    texts.push(said);
    let date = millis(&m.date);
    let source = |text: String| {
        let title = m.title.clone();
        source_of_file("meeting", m.id.clone(), title, text.trim_end().into(), m.path.clone(), date, json!(m.version))
    };
    texts.into_iter().filter(|text| !text.is_empty()).map(source).collect()
}

/// What the person's own files hold about these words. Locked notes are never among them. It reads
/// files and may index them first, so call it outside a transaction where that can be done.
pub fn notes(vault: &WorkspaceVault, query: &str) -> Vec<Source> {
    let vault = vault.without_locked();
    let (wanted, _) = asked(query);
    if wanted.is_empty() {
        return Vec::new();
    }
    let raw: Vec<&str> = wanted.iter().map(|term| term.raw.as_str()).collect();
    let hits = vault.search_all(&raw.join(" "), CANDIDATES).results;
    let mut out = Vec::new();
    for hit in hits {
        let found = match hit.kind.as_str() {
            // The words of its files belong to what a note says.
            "note" => vault.note(&hit.id).ok().map(|n| {
                let text = n.body.clone() + &vault.attached_words(&n);
                (n.title, text, millis(&n.updated), json!(n.updated))
            }),
            "task" => vault.task(&hit.id).ok().map(|t| (t.title, t.body, millis(&t.updated), json!(t.version))),
            "meeting" => vault.meeting(&hit.id).ok().map(|m| {
                let text = m.search_text();
                (m.title, text, millis(&m.date), json!(m.version))
            }),
            _ => Some((hit.title.clone(), hit.snippet.clone(), 0, Value::Null)),
        };
        if let Some((title, text, date, version)) = found {
            // The index's tags: tags and other names of a note, who a task is for, who attended.
            let mut source = source_of_file(&hit.kind, hit.id, title, text, hit.path, date, version);
            source.labels = hit.tags.join(" ");
            out.push(source);
        }
    }
    // The index knows no misspelled names, so a thin result looks at the titles as well.
    if out.len() < 3 {
        for note in vault.load_notes() {
            let heading = stems(&note.title);
            let near = wanted.iter().any(|t| t.stem.len() >= 5 && heading.iter().any(|w| close(w, &t.stem)));
            if near && !note.locked && !out.iter().any(|s| s.id == note.id) {
                let date = millis(&note.updated);
                let version = json!(note.updated);
                let mut source = source_of_file("note", note.id, note.title, note.body, note.path, date, version);
                source.labels = [note.tags, note.aliases].concat().join(" ");
                out.push(source);
            }
        }
    }
    out
}

fn source_of_file(store: &str, id: String, title: String, text: String, path: String, date: i64, version: Value) -> Source {
    let labels = String::new();
    let readers = "yours".into();
    Source { store: store.into(), id, version, title, labels, text, path, date, readers, origin: Origin::Yours, vectors: None }
}

/// The records of one workspace this reader may use. `agent` is empty for the person themself.
/// `folders` includes files from connected folders.
pub fn knowledge(ctx: &Ctx, agent: &str, room: Option<&Entry>, folders: bool) -> Result<Vec<Source>> {
    recall::sources(ctx, &brain::allowed(ctx, agent, room, folders)?)
}

/// The notebook a run may quote: the person's own, in their private chat with their own agent.
pub(crate) fn own_notes(ctx: &Ctx, job: &Entry, agent: &Entry) -> Option<WorkspaceVault> {
    let own = agent.owner == ctx.actor && job.owner == ctx.actor && !job.has("room") && job.scope == "private";
    let vault = ctx.config.vault_of(job).filter(|_| own && ctx.config.notes_of(&ctx.actor).is_some());
    // What may not be read by agents does not exist from here on, whatever is done with the vault.
    vault.map(|vault| vault.for_assistants())
}

#[derive(Debug)]
pub struct Answered {
    pub hits: Vec<Hit>,
    /// Whether meaning was looked at, or words alone.
    pub meaning: bool,
}

/// Everything `person` may know: the records of one workspace of theirs, or of all of them, and the
/// files of `vault`. Ordered by the person's own weights.
pub fn gather(store: &Store, person: &str, workspace: Option<&str>, vault: Option<&WorkspaceVault>, query: &str) -> Result<(Vec<Source>, Weights)> {
    let mut theirs: Vec<String> = match workspace {
        Some(one) => vec![one.to_string()],
        None => {
            let session = store.read(|db| workspaces::session(db, person))?;
            let listed = session["workspaces"].as_array().into_iter().flatten();
            listed.filter_map(|w| w["id"].as_str().map(String::from)).collect()
        }
    };
    theirs.dedup();
    let (mut sources, mut weights) = (Vec::new(), Weights::default());
    for wid in theirs {
        store.view(&wid, person, |ctx| {
            weights = Weights::mine(ctx);
            sources.extend(knowledge(ctx, "", None, true)?);
            Ok(())
        })?;
    }
    sources.extend(vault.map(|vault| notes(vault, query)).unwrap_or_default());
    Ok((sources, weights))
}

/// The one function that answers a question for one person over both stores, with its sources.
/// No hit means [`NOT_FOUND`].
pub fn find(store: &Store, person: &str, workspace: Option<&str>, query: &str, limit: usize) -> Result<Answered> {
    let vault = store.config.notes_of(person);
    let (sources, weights) = gather(store, person, workspace, vault.as_ref(), query)?;
    let model = recall::model(&store.config);
    let hits = rank(&sources, model.as_deref(), query, weights, false, limit);
    Ok(Answered { hits, meaning: model.is_some() })
}

/// Marks every sentence of a model's answer that names none of the `count` passages it was given.
pub fn mark_unsourced(text: &str, count: usize) -> String {
    let cited = |sentence: &str| {
        sentence.split('[').skip(1).any(|rest| {
            // One number, or several as in [1, 2] and [1-3].
            let inside = rest.split(']').next().unwrap_or("");
            inside.split([',', ';', '-', '–']).all(|n| n.trim().parse::<usize>().is_ok_and(|n| n >= 1 && n <= count))
        })
    };
    let mut lines = Vec::new();
    let mut code = false;
    for line in text.lines() {
        code ^= line.trim_start().starts_with("```");
        if code || line.trim_start().starts_with(['#', '`', '|']) {
            lines.push(line.to_string());
            continue;
        }
        // A sentence ends at a mark and a space; numbers that follow the mark belong to it.
        let mut sentences: Vec<String> = Vec::new();
        let mut current = String::new();
        let mut rest = line.chars().peekable();
        while let Some(c) = rest.next() {
            current.push(c);
            if matches!(c, '.' | '!' | '?') && rest.peek().is_none_or(|n| n.is_whitespace()) {
                sentences.push(std::mem::take(&mut current));
            }
        }
        sentences.push(current);
        let mut joined: Vec<String> = Vec::new();
        for mut sentence in sentences {
            while let Some(last) = joined.last_mut()
                && sentence.trim_start().starts_with('[')
                && let Some(end) = sentence.find(']')
            {
                last.push_str(&sentence[..=end]);
                sentence.drain(..=end);
            }
            joined.push(sentence);
        }
        for sentence in &mut joined {
            // Words that only announce what follows say nothing by themselves.
            if split(sentence).count() >= 4 && !cited(sentence) && !sentence.trim_end().ends_with(':') {
                let kept = sentence.trim_end().len();
                sentence.insert_str(kept, &format!(" {UNSOURCED}"));
            }
        }
        lines.push(joined.concat());
    }
    lines.join("\n")
}

/// Hits as search results are listed: a file as the note index shows it, with the passage and its
/// place, and a record of the Brain in the same shape.
pub fn listed(hits: &[Hit], files: &[SearchHit]) -> Vec<Value> {
    let one = |hit: &Hit| {
        let file = files.iter().find(|file| file.id == hit.id && file.kind == hit.store);
        let mut view = match file {
            Some(file) => json!(file),
            None => json!({"kind": hit.store, "id": hit.id, "path": hit.path, "title": hit.title,
                "snippet": hit.passage, "score": hit.score, "tags": []}),
        };
        view["passage"] = hit.passage.clone().into();
        view["start"] = hit.start.into();
        view["end"] = hit.end.into();
        view
    };
    hits.iter().map(one).collect()
}

/// The words of a note that other things can be related by.
pub fn related_query(title: &str, tags: &[String]) -> String {
    format!("{title} {}", tags.join(" "))
}

/// Everything that shares words with this question, for "related" lists: no floor on how much.
pub fn related(sources: &[Source], model: Option<&Model>, query: &str, weights: Weights, not: &str, limit: usize) -> Vec<Hit> {
    let wanted = terms(query);
    let mut seen = HashMap::new();
    for term in &wanted {
        for hit in rank(sources, model, &term.raw, weights, false, sources.len()) {
            if hit.id != not {
                seen.entry(hit.id.clone()).or_insert((0.0, hit)).0 += 1.0;
            }
        }
    }
    let mut out: Vec<(f64, Hit)> = seen.into_values().collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.score.total_cmp(&a.1.score)).then(a.1.id.cmp(&b.1.id)));
    out.into_iter().take(limit).map(|(_, hit)| hit).collect()
}
