//! Meetings as Markdown files under `Meetings/`. Attendees, decisions, actions, risks and a
//! summary are read from the transcript by fixed rules, never guessed.

use std::path::Path;

use chrono::Local;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::defense::scrub_secrets;
use crate::format::{Extra, FormatError, fm_extra, fm_str, fm_str_list, render_extra, split_frontmatter, version_of};
use crate::slugify;
use crate::transcript::{self, is_name, speaker_of, unstamp};

pub mod lock;
pub mod minutes;
pub mod series;
mod rules;
pub mod words;
use rules::Kind;

/// Marks a note whose whole text stands where a transcript would, as one written by hand does.
/// It is written back with the note, so that the mark stays when the note is rewritten.
const BY_HAND: &str = "no_transcript_section";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingActionItem {
    pub text: String,
    pub owner: Option<String>,
    pub due: Option<String>,
    /// The day `due` means, counted from the day of the meeting, while nobody has written it down.
    /// It is shown for the person to confirm.
    #[serde(default)]
    pub due_day: Option<String>,
    pub done: bool,
}

impl MeetingActionItem {
    fn new(text: &str, done: bool) -> Self {
        Self { owner: extract_owner(text), due: extract_due_hint(text), due_day: None, text: text.to_string(), done }
    }
}

/// Gives an action that names nobody to the attendee it begins with: "Jonas to update the plan".
/// Only somebody who was there counts, so "Email to the client" names nobody.
fn named(actions: &mut [MeetingActionItem], attendees: &[String]) {
    for action in actions.iter_mut().filter(|a| a.owner.is_none()) {
        let said = rules::lower(&action.text);
        let begins = |name: &str| !name.is_empty() && said.strip_prefix(&rules::lower(name)).is_some_and(|rest| rest.starts_with(' '));
        let found = attendees.iter().find(|a| begins(a)).or_else(|| attendees.iter().find(|a| begins(a.split(' ').next().unwrap_or(""))));
        action.owner = found.cloned();
    }
}

/// Counts every phrase such as "by Friday" from the day of the meeting.
fn dated(actions: &mut [MeetingActionItem], date: &str) {
    let day = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok();
    for action in actions {
        let found = day.zip(action.due.as_deref()).and_then(|(day, said)| rules::day_of(said, day));
        action.due_day = found.map(|found| found.to_string());
    }
}

/// "I will" or "we will" with no name is a promise of the voice that said it.
fn promised(actions: &mut [MeetingActionItem], transcript: &str) {
    for action in actions.iter_mut().filter(|action| action.owner.is_none()) {
        let (named, text) = transcript::speaker_of(&action.text);
        if !rules::promises(text) {
            continue;
        }
        let said = || {
            let wanted = rules::lower(text);
            let line = transcript.lines().map(|line| unstamp(line).map_or(line, |(_, said)| said));
            line.filter(|line| rules::lower(line).contains(&wanted)).find_map(|line| transcript::speaker_of(line).0)
        };
        let voice = named.or_else(said).filter(|who| *who != "Others" && !who.starts_with("Speaker "));
        action.owner = voice.map(String::from);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingOntologyCandidate {
    pub type_id: String,
    pub title: String,
    pub snippet: String,
}

/// A section of the meeting's template, as it stands on the note.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateSection {
    pub title: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingRecord {
    pub id: String,
    pub path: String,
    pub title: String,
    pub date: String,
    /// Unknown unless it was recorded or entered.
    pub duration_minutes: Option<u32>,
    pub department: Option<String>,
    pub attendees: Vec<String>,
    pub summary: String,
    pub decisions: Vec<String>,
    pub action_items: Vec<MeetingActionItem>,
    pub risks: Vec<String>,
    /// Open questions.
    #[serde(default)]
    pub questions: Vec<String>,
    pub ontology_candidates: Vec<MeetingOntologyCandidate>,
    pub transcript: String,
    pub pushed_to: Option<String>,
    pub created: String,
    pub updated: String,
    #[serde(default)]
    pub version: String,
    #[serde(skip)]
    pub extra: Extra,
    /// The model that wrote what is on the note. None for Mercury's own rules and for the person.
    #[serde(default)]
    pub written_by: Option<String>,
    /// What the meeting was written up as, and the sections that came from it.
    #[serde(default)]
    pub template: Option<String>,
    #[serde(skip)]
    pub sections: Vec<String>,
    /// What those sections hold now, to be shown. The note is where they are kept.
    #[serde(default)]
    pub template_sections: Vec<TemplateSection>,
    /// Text a person wrote above the first section, and sections Mercury does not use. Both
    /// are written back untouched.
    #[serde(skip)]
    pub intro: String,
    #[serde(skip)]
    pub other: String,
    /// The meetings that repeat with this one, worked out when all are read.
    #[serde(default)]
    pub series: Option<String>,
}

impl MeetingRecord {
    /// Only such a transcript can be removed without taking a person's own text with it.
    pub fn has_transcript(&self) -> bool {
        !self.extra.contains_key(BY_HAND)
    }

    /// Everything said or written in this meeting, as searches read it.
    pub fn search_text(&self) -> String {
        let actions: Vec<&str> = self.action_items.iter().map(|a| a.text.as_str()).collect();
        let lists = [self.decisions.join("\n"), self.risks.join("\n"), actions.join("\n")];
        // A transcript with times comes first, so that a passage found in it can name its minute.
        let timed = self.transcript.lines().any(|line| unstamp(line).is_some());
        let (first, last) = if timed { (Some(&self.transcript), None) } else { (None, Some(&self.transcript)) };
        let parts = first.into_iter().chain([&self.intro, &self.summary]).chain(&lists).chain([&self.other]).chain(last);
        parts.filter(|part| !part.is_empty()).map(String::as_str).collect::<Vec<_>>().join("\n\n")
    }
}

/// Changes to a meeting. A field that is `None` stays as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MeetingEdit {
    pub title: Option<String>,
    /// The series the person puts this meeting in: empty to leave it to Mercury, `-` for none.
    pub series: Option<String>,
    pub date: Option<String>,
    pub duration_minutes: Option<u32>,
    pub department: Option<String>,
    pub attendees: Option<Vec<String>>,
    pub summary: Option<String>,
    pub decisions: Option<Vec<String>>,
    pub action_items: Option<Vec<ActionEdit>>,
    pub risks: Option<Vec<String>>,
    pub questions: Option<Vec<String>>,
    /// Points of the agenda that were not covered. They become open questions that stay when a
    /// model's minutes are accepted.
    pub still_open: Option<Vec<String>>,
    pub transcript: Option<String>,
    /// The version this edit was made from.
    pub version: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ActionEdit {
    pub text: String,
    #[serde(default)]
    pub done: bool,
}

impl From<ActionEdit> for MeetingActionItem {
    fn from(edit: ActionEdit) -> Self {
        Self::new(&edit.text, edit.done)
    }
}

impl MeetingRecord {
    /// The questions that are on the note because the agenda's point was not covered.
    pub(crate) fn agenda_questions(&self) -> Vec<String> {
        let kept = fm_str_list(&self.extra, STILL_OPEN);
        self.questions.iter().filter(|q| kept.iter().any(|point| same_words(point, q))).cloned().collect()
    }

    pub(crate) fn apply(&mut self, edit: MeetingEdit) -> Result<(), FormatError> {
        let lines = |items: Vec<String>| -> Vec<String> {
            items.iter().map(|i| scrub_secrets(&i.split_whitespace().collect::<Vec<_>>().join(" ")).redacted_text).filter(|i| !i.is_empty()).collect()
        };
        if let Some(title) = edit.title {
            if title.trim().is_empty() {
                return Err(FormatError::Validation("Give the meeting a title.".into()));
            }
            self.title = title.trim().to_string();
        }
        if let Some(series) = edit.series {
            let series = series.split_whitespace().collect::<Vec<_>>().join(" ");
            match series.is_empty() {
                true => self.extra.remove("series"),
                false => self.extra.insert("series".into(), serde_yaml_ng::Value::String(series)),
            };
        }
        if let Some(date) = edit.date {
            let date = date.trim();
            if chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err() {
                return Err(FormatError::Validation("Write the date as year-month-day, for example 2026-03-09.".into()));
            }
            self.date = date.to_string();
        }
        if let Some(transcript) = edit.transcript {
            self.transcript = scrub_secrets(&transcript).redacted_text;
        }
        self.duration_minutes = edit.duration_minutes.or(self.duration_minutes);
        if let Some(department) = edit.department {
            self.department = Some(department.trim().to_string()).filter(|d| !d.is_empty());
        }
        if let Some(summary) = edit.summary {
            let before = self.summary.clone();
            self.summary = scrub_secrets(summary.trim()).redacted_text;
            // Words a person changed are no longer the model's.
            if self.summary != before {
                self.written_by = None;
            }
        }
        if let Some(attendees) = edit.attendees {
            self.attendees = lines(attendees);
        }
        if let Some(decisions) = edit.decisions {
            self.decisions = lines(decisions);
        }
        if let Some(risks) = edit.risks {
            self.risks = lines(risks);
        }
        if let Some(questions) = edit.questions {
            self.questions = lines(questions);
        }
        if let Some(points) = edit.still_open {
            let points = lines(points);
            for point in &points {
                if !self.questions.iter().any(|q| same_words(q, point)) {
                    self.questions.push(point.clone());
                }
            }
            self.extra.insert(STILL_OPEN.into(), points.into());
        }
        if let Some(actions) = edit.action_items {
            let done: Vec<bool> = actions.iter().filter(|a| !a.text.trim().is_empty()).map(|a| a.done).collect();
            let texts = lines(actions.into_iter().map(|a| a.text).collect());
            self.action_items = texts.iter().zip(done).map(|(text, done)| MeetingActionItem::new(text, done)).collect();
        }
        dated(&mut self.action_items, &self.date);
        named(&mut self.action_items, &self.attendees);
        promised(&mut self.action_items, &self.transcript);
        Ok(())
    }
}

/// What the fixed rules find in a transcript.
#[derive(Debug, Default)]
pub struct TranscriptFacts {
    pub summary: String,
    pub attendees: Vec<String>,
    pub decisions: Vec<String>,
    pub actions: Vec<MeetingActionItem>,
    pub risks: Vec<String>,
    pub questions: Vec<String>,
    pub candidates: Vec<MeetingOntologyCandidate>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateMeetingInput {
    pub title: String,
    pub transcript: String,
    #[serde(default)]
    pub attendees: Vec<String>,
    #[serde(default)]
    pub department: Option<String>,
    #[serde(default)]
    pub duration_minutes: Option<u32>,
    #[serde(default)]
    pub date: Option<String>,
    /// The recording this note is made from.
    #[serde(default)]
    pub recording: Option<String>,
}

pub fn analyze_transcript(raw_transcript: &str, explicit_attendees: &[String]) -> TranscriptFacts {
    let clean = scrub_secrets(raw_transcript).redacted_text;
    let mut attendees: Vec<String> = explicit_attendees
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let mut decisions = Vec::new();
    let mut actions = Vec::new();
    let mut risks = Vec::new();
    let mut questions = Vec::new();
    let mut candidates = Vec::new();
    let mut prose_lines = Vec::new();
    // The last question, and how many sentences ago it was asked.
    let mut asked: Option<(usize, String)> = None;

    for raw_line in clean.lines().flat_map(labelled) {
        let line = raw_line.trim();
        // When it was said is no part of what was said.
        let line = unstamp(line).map_or(line, |(_, said)| said);
        // A line in brackets is Mercury's own word about the recording.
        if line.is_empty() || line.starts_with('#') || (line.starts_with('(') && line.ends_with(')')) {
            continue;
        }
        let stripped = line
            .trim_start_matches("- [ ] ")
            .trim_start_matches("- [x] ")
            .trim_start_matches("- ")
            .trim_start_matches("* ")
            .trim();
        // The recorder writes who spoke as "You" or "Others". Neither is a name, and what follows
        // is what was said.
        let said = ["You: ", "Others: "].iter().find_map(|who| stripped.strip_prefix(who)).map(str::trim);
        let stripped = said.unwrap_or(stripped);

        // Detect speaker prefixes like "Sarah:" or "Marc Dupont:"
        if said.is_none()
            && let Some((speaker, rest)) = stripped.split_once(':')
        {
            let sp = speaker.trim();
            let sp_lower = sp.to_ascii_lowercase();
            if rules::label(stripped).is_some_and(|(kind, _)| kind == Kind::Attendees) {
                for person in rest.split([',', ';']) {
                    let p = person.trim();
                    if !p.is_empty() && !attendees.iter().any(|a| a.eq_ignore_ascii_case(p)) {
                        attendees.push(p.to_string());
                    }
                }
                continue;
            }
            if rules::label(stripped).is_none()
                && is_name(sp)
                // "Monday 10:00" is a time, not somebody called "Monday 10".
                && !(sp.ends_with(|c: char| c.is_ascii_digit()) && rest.starts_with(|c: char| c.is_ascii_digit()))
                && !sp.strip_prefix("Speaker ").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
                && !attendees.iter().any(|a| a.eq_ignore_ascii_case(sp))
            {
                attendees.push(sp.to_string());
            }

            if matches!(sp_lower.as_str(), "account" | "client" | "customer" | "deal") {
                let val = rest.trim();
                if !val.is_empty() {
                    candidates.push(MeetingOntologyCandidate {
                        type_id: if sp_lower == "deal" { "deal" } else { "account" }.into(),
                        title: val.chars().take(80).collect(),
                        snippet: stripped.chars().take(160).collect(),
                    });
                }
            } else if matches!(sp_lower.as_str(), "playbook" | "policy" | "skill") {
                let val = rest.trim();
                if !val.is_empty() {
                    candidates.push(MeetingOntologyCandidate {
                        type_id: sp_lower,
                        title: val.chars().take(80).collect(),
                        snippet: stripped.chars().take(160).collect(),
                    });
                }
            }
        }

        // What another person said keeps their name. A label after it still counts.
        let after = stripped.split_once(": ").filter(|(name, _)| is_name(name)).map(|(_, rest)| rest.trim());
        let stripped = after.filter(|rest| rules::labelled_at(rest)).unwrap_or(stripped);
        let (kind, text) = match rules::label(stripped) {
            Some((kind, rest)) => (Some(kind), rest.to_string()),
            None => (None, stripped.to_string()),
        };
        let candidate = |type_id: &str, title: &str, snippet: &str| MeetingOntologyCandidate {
            type_id: type_id.into(),
            title: clip_words(title, 64),
            snippet: clip_words(snippet, 140),
        };

        let ticked = line.starts_with("- [x] ");
        if ticked || line.starts_with("- [ ] ") || kind == Some(Kind::Action) {
            if !text.is_empty() {
                actions.push(MeetingActionItem::new(&text, ticked));
            }
            continue;
        }
        if let Some(kind) = kind {
            match kind {
                _ if text.is_empty() => {}
                Kind::Decision => {
                    candidates.push(candidate("decision", &text, stripped));
                    decisions.push(text);
                }
                Kind::Risk => {
                    candidates.push(candidate("risk", &text, stripped));
                    risks.push(text);
                }
                Kind::Question => questions.push(text),
                Kind::Attendees | Kind::Action => {}
            }
            continue;
        }

        // Said in plain words, and each sentence stands for itself.
        let (who, said) = speaker_of(stripped);
        let named = |said: &str| who.map_or_else(|| said.to_string(), |who| format!("{who}: {said}"));
        let mut sentences = rules::sentences(said).into_iter();
        while let Some(sentence) = sentences.next() {
            let bare = rules::bare(sentence);
            asked = asked.map(|(ago, question)| (ago + 1, question));
            if sentence.ends_with('?') {
                asked = Some((0, named(&bare)));
                continue;
            }
            let announced = rules::deciding(sentence).map(|rest| if rest.is_empty() { sentences.next().unwrap_or_default() } else { rest });
            let decided = announced.map(rules::bare).or_else(|| rules::decided(sentence).then(|| bare.clone()));
            if let Some(decided) = decided {
                if !decided.is_empty() {
                    candidates.push(candidate("decision", &decided, stripped));
                    decisions.push(named(&decided));
                }
            } else if rules::acting(sentence) {
                actions.push(MeetingActionItem::new(&named(&bare), false));
            } else if rules::risky(sentence) {
                candidates.push(candidate("risk", &bare, stripped));
                risks.push(named(&bare));
            } else if rules::left_open(sentence) {
                questions.extend(asked.take().filter(|(ago, _)| *ago <= 4).map(|(_, question)| question));
            } else if bare.len() > 16 && !rules::polite(&bare) {
                prose_lines.push(named(&bare));
            }
        }
    }

    // Attendees set by a person survive an edited transcript, and the lead lines are quoted.
    // The title and the counts stand beside the summary already.
    let mut lead: Vec<String> = decisions.first().cloned().into_iter().collect();
    lead.extend(prose_lines.iter().take(3).cloned());
    let summary = clip_words(&lead.join(" "), 320);
    TranscriptFacts { summary, attendees, decisions, actions, risks, questions, candidates }
}

fn clip_words(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let mut out = String::new();
    for word in trimmed.split_whitespace() {
        let next_len = out.chars().count() + word.chars().count() + usize::from(!out.is_empty());
        if next_len + 1 > max_chars {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    if out.is_empty() {
        let cut: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{cut}…")
    } else {
        format!("{out}…")
    }
}

fn extract_owner(text: &str) -> Option<String> {
    if let Some((named, _)) = text.split_once("(owner: ").and_then(|(_, rest)| rest.split_once(')')) {
        return Some(named.trim().to_string());
    }
    if let Some(idx) = text.find('@') {
        let rest = &text[idx + 1..];
        let token: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-' || *c == '.')
            .collect();
        if !token.is_empty() {
            return Some(token);
        }
    }
    rules::owner(text)
}

pub(crate) fn extract_due_hint(text: &str) -> Option<String> {
    for token in text.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-');
        if cleaned.len() == 10
            && cleaned.as_bytes()[4] == b'-'
            && cleaned.as_bytes()[7] == b'-'
            && cleaned[..4].chars().all(|c| c.is_ascii_digit())
        {
            return Some(cleaned.to_string());
        }
    }
    rules::due_phrase(text)
}

pub(crate) fn render_meeting_markdown(m: &MeetingRecord) -> String {
    let esc = |s: &str| serde_json::to_string(&s.replace(['\r', '\n'], " ")).unwrap_or_else(|_| "\"\"".into());
    let mut out = String::from("---\n");
    out.push_str(&format!("id: {}\n", esc(&m.id)));
    out.push_str("type: \"meeting\"\n");
    out.push_str(&format!("title: {}\n", esc(&m.title)));
    out.push_str(&format!("date: {}\n", esc(&m.date)));
    if let Some(minutes) = m.duration_minutes {
        out.push_str(&format!("duration_minutes: {minutes}\n"));
    }
    if let Some(dept) = &m.department {
        out.push_str(&format!("department: {}\n", esc(dept)));
    }
    if let Some(pushed) = &m.pushed_to {
        out.push_str(&format!("pushed_to: {}\n", esc(pushed)));
    }
    if m.attendees.is_empty() {
        out.push_str("attendees: []\n");
    } else {
        out.push_str("attendees:\n");
        for a in &m.attendees {
            out.push_str(&format!("  - {}\n", esc(a)));
        }
    }
    out.push_str(&format!("summary: {}\n", esc(&m.summary)));
    if let Some(model) = &m.written_by {
        out.push_str(&format!("written_by: {}\n", esc(model)));
    }
    if let Some(template) = &m.template {
        out.push_str(&format!("template: {}\n", esc(template)));
    }
    if !m.sections.is_empty() {
        out.push_str("template_sections:\n");
        for section in &m.sections {
            out.push_str(&format!("  - {}\n", esc(section)));
        }
    }
    out.push_str(&format!("created: {}\n", esc(&m.created)));
    out.push_str(&format!("updated: {}\n", esc(&m.updated)));
    out.push_str(&render_extra(&m.extra));
    out.push_str("---\n\n");
    out.push_str(&format!("# {}\n\n", m.title));
    if !m.intro.is_empty() {
        out.push_str(&format!("{}\n\n", m.intro));
    }
    out.push_str("## Summary\n\n");
    out.push_str(&m.summary);
    out.push_str("\n\n");
    if !m.decisions.is_empty() {
        out.push_str("## Decisions\n");
        for d in &m.decisions {
            out.push_str(&format!("- Decision: {d}\n"));
        }
        out.push('\n');
    }
    if !m.action_items.is_empty() {
        out.push_str("## Action Items\n");
        for a in &m.action_items {
            let box_mark = if a.done { "x" } else { " " };
            out.push_str(&format!("- [{box_mark}] {}\n", a.text));
        }
        out.push('\n');
    }
    if !m.risks.is_empty() {
        out.push_str("## Risks\n");
        for r in &m.risks {
            out.push_str(&format!("- Risk: {r}\n"));
        }
        out.push('\n');
    }
    if !m.questions.is_empty() {
        out.push_str("## Questions\n");
        for q in &m.questions {
            out.push_str(&format!("- Question: {q}\n"));
        }
        out.push('\n');
    }
    if !m.other.is_empty() {
        out.push_str(&format!("{}\n\n", m.other));
    }
    out.push_str("## Transcript\n\n");
    out.push_str(m.transcript.trim());
    out.push('\n');
    out
}

/// Where the note keeps which of its questions came from the agenda.
const STILL_OPEN: &str = "still_open";

pub(crate) fn same_words(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

const KNOWN: &[&str] = &[
    "id", "type", "title", "date", "duration_minutes", "department", "pushed_to", "attendees", "summary", "created", "updated",
    "written_by", "template", "template_sections",
];

const SECTIONS: &[&str] = &["summary", "decisions", "action items", "risks", "questions", "transcript"];

/// The text of a line in a list, with or without its mark.
fn item(line: &str) -> &str {
    let line = line.trim();
    let numbered = line.split_once(". ").filter(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let marked = || ["- ", "* ", "+ "].iter().find_map(|mark| line.strip_prefix(mark));
    numbered.map(|(_, text)| text).or_else(marked).unwrap_or(line).trim()
}

/// Reads a meeting file. Sections that Mercury wrote, or a person edited, win over a fresh
/// analysis of the transcript, so a ticked action stays ticked.
pub(crate) fn parse_meeting(rel: &str, raw: &str, created_at: &str, changed_at: &str) -> MeetingRecord {
    let (fm, body) = split_frontmatter(raw);
    let stem = Path::new(rel).file_stem().and_then(|s| s.to_str()).unwrap_or("Meeting");
    let title = fm_str(&fm, "title").unwrap_or_else(|| stem.to_string());
    let parts = sections(&body);
    let part = |name: &str| parts.iter().find(|p| p.0.eq_ignore_ascii_case(name)).map(|p| p.1.trim());
    let transcript = part("Transcript").unwrap_or(body.trim()).to_string();
    let found = analyze_transcript(&transcript, &fm_str_list(&fm, "attendees"));
    let written = part("Transcript").is_some();
    let list = |name: &str, label: &str, found: Vec<String>| {
        if !written {
            return found;
        }
        let items = part(name).unwrap_or("").lines().map(item);
        items.map(|l| l.strip_prefix(label).unwrap_or(l).trim().to_string()).filter(|l| !l.is_empty()).collect()
    };
    let decisions = list("Decisions", "Decision:", found.decisions);
    let risks = list("Risks", "Risk:", found.risks);
    let questions = list("Questions", "Question:", found.questions);
    let mut action_items: Vec<MeetingActionItem> = if written {
        let lines = part("Action Items").unwrap_or("").lines().map(item).filter(|l| !l.is_empty());
        lines
            .map(|l| match l.strip_prefix("[x] ").or_else(|| l.strip_prefix("[X] ")) {
                Some(text) => MeetingActionItem::new(text.trim(), true),
                None => MeetingActionItem::new(l.strip_prefix("[ ] ").unwrap_or(l).trim(), false),
            })
            .collect()
    } else {
        found.actions
    };
    let (mut intro, mut other) = (String::new(), Vec::new());
    if written {
        let first = if body.starts_with("## ") { 0 } else { body.find("\n## ").unwrap_or(0) };
        let above = body[..first].trim();
        let below = above.strip_prefix("# ").and_then(|t| t.strip_prefix(title.as_str())).filter(|rest| rest.is_empty() || rest.starts_with('\n'));
        intro = below.unwrap_or(above).trim().to_string();
        let mut seen: Vec<String> = Vec::new();
        for (name, text) in &parts {
            let known = name.to_lowercase();
            if !SECTIONS.contains(&known.as_str()) || seen.contains(&known) {
                other.push(format!("## {name}\n{}", text.trim_end()));
            }
            seen.push(known);
        }
    }
    let names = fm_str_list(&fm, "template_sections");
    let template_sections = parts
        .iter()
        .filter(|(name, _)| written && names.iter().any(|known| known.eq_ignore_ascii_case(name)))
        .map(|(name, text)| TemplateSection {
            title: (*name).to_string(),
            lines: text.lines().map(item).filter(|line| !line.is_empty()).map(String::from).collect(),
        })
        .collect();
    let created = fm_str(&fm, "created").unwrap_or_else(|| created_at.to_string());
    let date = fm_str(&fm, "date").unwrap_or_else(|| created.chars().take(10).collect());
    dated(&mut action_items, &date);
    let attendees = if fm.contains_key("attendees") { fm_str_list(&fm, "attendees") } else { found.attendees };
    named(&mut action_items, &attendees);
    promised(&mut action_items, &transcript);
    let mut extra = fm_extra(&fm, KNOWN);
    if !written && !body.trim().is_empty() {
        extra.insert(BY_HAND.into(), serde_yaml_ng::Value::Bool(true));
    }
    MeetingRecord {
        series: None,
        id: fm_str(&fm, "id").unwrap_or_else(|| format!("mtg_{}", slugify(stem))),
        path: rel.to_string(),
        title,
        date,
        duration_minutes: fm_str(&fm, "duration_minutes").and_then(|s| s.parse().ok()),
        department: fm_str(&fm, "department"),
        attendees,
        summary: part("Summary").filter(|_| written).map(String::from).or_else(|| fm_str(&fm, "summary")).unwrap_or(found.summary),
        decisions,
        action_items,
        risks,
        questions,
        ontology_candidates: found.candidates,
        transcript,
        pushed_to: fm_str(&fm, "pushed_to"),
        updated: fm_str(&fm, "updated").unwrap_or_else(|| changed_at.to_string()),
        created,
        version: version_of(raw.as_bytes()),
        written_by: fm_str(&fm, "written_by"),
        template: fm_str(&fm, "template"),
        sections: names,
        template_sections,
        extra,
        intro,
        other: other.join("\n\n"),
    }
}

/// The `## Heading` sections of a Markdown body.
fn sections(body: &str) -> Vec<(&str, &str)> {
    let mut out: Vec<(&str, &str)> = Vec::new();
    let mut at = 0;
    let mut open: Option<(&str, usize)> = None;
    for line in body.split_inclusive('\n') {
        // The transcript is last and may contain headings of its own.
        let inside_transcript = open.is_some_and(|o| o.0.eq_ignore_ascii_case("Transcript"));
        if let Some(name) = line.strip_prefix("## ").filter(|_| !inside_transcript) {
            if let Some((name, from)) = open {
                out.push((name, &body[from..at]));
            }
            open = Some((name.trim(), at + line.len()));
        }
        at += line.len();
    }
    if let Some((name, from)) = open {
        out.push((name, &body[from..]));
    }
    out
}

/// Builds a meeting from its transcript. Nothing is written yet.
pub(crate) fn new_meeting(input: CreateMeetingInput, now: &str) -> Result<MeetingRecord, FormatError> {
    let title = input.title.trim();
    if title.is_empty() {
        return Err(FormatError::Validation("Give the meeting a title.".into()));
    }
    if input.transcript.trim().is_empty() {
        return Err(FormatError::Validation("The meeting has no transcript or notes yet.".into()));
    }
    let mut attendees = input.attendees.clone();
    let mut minutes = input.duration_minutes;
    let mut said = input.transcript.clone();
    // A file of another tool is written as this note's own lines. Its speakers are people of the meeting.
    if let Some(read) = transcript::read(&said) {
        let speakers = read.lines.iter().filter_map(|line| line.speaker.clone());
        for name in read.attendees.iter().cloned().chain(speakers) {
            let nobody = matches!(name.as_str(), "You" | "Others") || name.starts_with("Speaker ");
            if !nobody && !attendees.iter().any(|a| a.eq_ignore_ascii_case(&name)) {
                attendees.push(name);
            }
        }
        let last = read.lines.iter().filter_map(|line| line.end.or(line.start)).fold(0.0, f64::max);
        minutes = minutes.or_else(|| (last >= 30.0).then(|| (last / 60.0).round().max(1.0) as u32));
        said = transcript::write(&read.lines);
    }
    let transcript = scrub_secrets(&said).redacted_text;
    let mut found = analyze_transcript(&transcript, &attendees);
    let date = input.date.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| Local::now().format("%Y-%m-%d").to_string());
    dated(&mut found.actions, &date);
    named(&mut found.actions, &found.attendees);
    promised(&mut found.actions, &transcript);
    Ok(MeetingRecord {
        series: None,
        id: format!("mtg_{}", &Uuid::new_v4().simple().to_string()[..8]),
        path: String::new(),
        title: title.to_string(),
        date,
        duration_minutes: minutes,
        department: input.department.filter(|s| !s.trim().is_empty()),
        attendees: found.attendees,
        summary: found.summary,
        decisions: found.decisions,
        action_items: found.actions,
        risks: found.risks,
        questions: found.questions,
        ontology_candidates: found.candidates,
        transcript,
        pushed_to: None,
        created: now.to_string(),
        updated: now.to_string(),
        version: String::new(),
        written_by: None,
        template: None,
        sections: vec![],
        template_sections: vec![],
        extra: Default::default(),
        intro: String::new(),
        other: String::new(),
    })
}

/// A line in parts, each from the label that starts it. A label counts only where a sentence begins.
/// The labels are those of the rules, in any case.
fn labelled(line: &str) -> Vec<&str> {
    let starts = |at: &usize| {
        let before = line[..*at].trim_end();
        before.len() < *at && before.ends_with(['.', '!', '?', ';', '…']) && rules::labelled_at(&line[*at..])
    };
    let mut parts = Vec::new();
    let mut from = 0;
    for at in line.char_indices().map(|(at, _)| at).filter(starts) {
        parts.push(&line[from..at]);
        from = at;
    }
    parts.push(&line[from..]);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRANSCRIPT: &str = "\
Attendees: Ada Moreau, Ben Ito
Account: Northwind
Ada Moreau: Let's settle the support addendum before Friday.
Decision: Offer a 48-hour incident response.
Action: @ada will prepare the redline by 2026-12-28.
Risk: The legal review could slip.
";

    fn input(transcript: &str) -> CreateMeetingInput {
        CreateMeetingInput {
            title: "Contract review".into(),
            transcript: transcript.into(),
            attendees: vec![],
            department: Some("Sales".into()),
            duration_minutes: None,
            date: Some("2026-12-20".into()),
            recording: None,
        }
    }

    /// The recorder writes who spoke as "You" or "Others". Neither is a name.
    #[test]
    fn recorded_speakers_are_not_people() {
        let said = "You: I will send the deck by 2026-12-28.\nOthers: Decision: Ship on Monday.\n\
            Others: The plan is: Marc will review the draft.\nYou: Action: Lea will book the room.\n";
        let m = new_meeting(input(said), "2026-12-20T10:00:00Z").unwrap();
        assert!(m.attendees.is_empty(), "{:?}", m.attendees);
        assert_eq!(m.decisions, ["Ship on Monday."]);
        let owners: Vec<_> = m.action_items.iter().map(|a| a.owner.as_deref()).collect();
        // What the person said they will do is theirs.
        assert_eq!(owners, [Some("You"), Some("Marc"), Some("Lea")]);
        assert_eq!(m.action_items[0].text, "I will send the deck by 2026-12-28.");
    }

    #[test]
    fn several_labels_on_one_line_are_several_facts() {
        let said = "Decision: ship the beta on 2027-01-15. Action: @mira will write the notes by 2027-01-10. Risk: late icons.\n\
            We talked about the Action: label, and it stays in this sentence.";
        let m = new_meeting(input(said), "2026-12-20T10:00:00Z").unwrap();
        assert_eq!(m.decisions, ["ship the beta on 2027-01-15."]);
        let actions: Vec<_> = m.action_items.iter().map(|a| (a.owner.as_deref(), a.due.as_deref())).collect();
        assert_eq!(actions, [(Some("mira"), Some("2027-01-10"))]);
        assert_eq!(m.risks, ["late icons."]);
    }

    #[test]
    fn a_label_begins_an_entry_inside_a_paragraph_however_it_is_typed() {
        let said = "Decision: a. Action: b. Risk: c.";
        let m = new_meeting(input(said), "2026-12-20T10:00:00Z").unwrap();
        assert_eq!((m.decisions, m.action_items.len(), m.risks), (vec!["a.".to_string()], 1, vec!["c.".to_string()]));
        let typed = "decision: Ship it. ACTION: Mira writes the notes. À faire\u{a0}: call Ben. Risque : late icons… risk: none.";
        let m = new_meeting(input(typed), "2026-12-20T10:00:00Z").unwrap();
        assert_eq!((m.decisions.len(), m.action_items.len(), m.risks.len()), (1, 2, 2), "{:?}", m.action_items);
    }

    #[test]
    fn a_paragraph_of_a_recording_gives_one_entry_for_each_label() {
        let m = new_meeting(input("[00:05] You: Decision: a. Action: b. Risk: c."), "2026-12-20T10:00:00Z").unwrap();
        assert_eq!((m.decisions.len(), m.action_items.len(), m.risks.len()), (1, 1, 1), "{:?} {:?} {:?}", m.decisions, m.action_items, m.risks);
    }

    #[test]
    fn facts_come_from_the_transcript() {
        let m = new_meeting(input(TRANSCRIPT), "2026-12-20T10:00:00Z").unwrap();
        assert_eq!(m.attendees, ["Ada Moreau", "Ben Ito"]);
        assert_eq!(m.decisions, ["Offer a 48-hour incident response."]);
        assert_eq!(m.action_items[0].owner.as_deref(), Some("ada"));
        assert_eq!(m.action_items[0].due.as_deref(), Some("2026-12-28"));
        assert_eq!(m.risks.len(), 1);
        assert_eq!(m.duration_minutes, None, "an unknown length is not guessed");
        assert!(!m.summary.contains("Decision:") && !m.summary.contains("1 decision"), "{}", m.summary);
        assert!(new_meeting(input("  "), "").is_err());
    }

    #[test]
    fn a_saved_meeting_reads_back_with_its_edits() {
        let mut m = new_meeting(input(TRANSCRIPT), "2026-12-20T10:00:00Z").unwrap();
        m.path = "Meetings/x.md".into();
        m.apply(MeetingEdit {
            action_items: Some(vec![ActionEdit { text: "Send the redline".into(), done: true }]),
            decisions: Some(vec![]),
            summary: Some("Short.".into()),
            ..Default::default()
        })
        .unwrap();
        m.extra.insert("room".into(), "B2".into());
        let raw = render_meeting_markdown(&m);
        let back = parse_meeting("Meetings/x.md", &raw, "", "");
        assert!(back.action_items[0].done && back.action_items.len() == 1);
        assert!(back.decisions.is_empty(), "a removed decision does not come back from the transcript");
        assert_eq!((back.summary.as_str(), back.risks.len()), ("Short.", 1));
        assert_eq!(render_meeting_markdown(&back), raw);
        assert!(m.apply(MeetingEdit { date: Some("soon".into()), ..Default::default() }).is_err());
    }

    #[test]
    fn what_a_person_writes_into_the_file_is_kept() {
        let mut m = new_meeting(input(TRANSCRIPT), "2026-12-20T10:00:00Z").unwrap();
        m.path = "Meetings/x.md".into();
        let raw = render_meeting_markdown(&m)
            .replace("# Contract review\n", "# Contract review\n\nHeld on the boat.\n")
            .replace(&format!("## Summary\n\n{}", m.summary), "## Summary\n\nFirst line.\n\nSecond line.")
            .replace("- Decision: Offer", "* Lunch is at noon\n- Decision: Offer")
            .replace("- [ ] @ada", "- Book the room\n1. Call Ben\n- [ ] @ada")
            .replace("## Transcript", "## Open questions\n\nWho signs?\n\n### Later\n- Pricing\n\n## Transcript");
        let back = parse_meeting("Meetings/x.md", &raw, "", "");
        assert_eq!(back.summary, "First line.\n\nSecond line.");
        assert_eq!(back.decisions, ["Lunch is at noon", "Offer a 48-hour incident response."]);
        assert_eq!(back.action_items.iter().map(|a| a.text.as_str()).collect::<Vec<_>>(), ["Book the room", "Call Ben", "@ada will prepare the redline by 2026-12-28."]);
        let saved = render_meeting_markdown(&back);
        for kept in ["Held on the boat.", "## Open questions\n\nWho signs?\n\n### Later\n- Pricing", "Second line."] {
            assert!(saved.contains(kept), "{kept} is not in {saved}");
        }
        let again = parse_meeting("Meetings/x.md", &saved, "", "");
        assert_eq!(render_meeting_markdown(&again), saved, "saving again changes nothing");
        assert_eq!(again.transcript, back.transcript);

        m.apply(MeetingEdit { summary: Some(String::new()), ..Default::default() }).unwrap();
        assert_eq!(parse_meeting("Meetings/x.md", &render_meeting_markdown(&m), "", "").summary, "", "a summary that was cleared stays empty");
    }
}
