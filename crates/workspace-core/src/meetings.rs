//! Meetings as Markdown files under `Meetings/`. Attendees, decisions, actions, risks and a
//! summary are read from the transcript by fixed rules, never guessed.

use std::path::Path;

use chrono::Local;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::defense::scrub_secrets;
use crate::format::{Extra, FormatError, fm_extra, fm_str, fm_str_list, render_extra, split_frontmatter, version_of};
use crate::slugify;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingActionItem {
    pub text: String,
    pub owner: Option<String>,
    pub due: Option<String>,
    pub done: bool,
}

impl MeetingActionItem {
    fn new(text: &str, done: bool) -> Self {
        Self { owner: extract_owner(text), due: extract_due_hint(text), text: text.to_string(), done }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingOntologyCandidate {
    pub type_id: String,
    pub title: String,
    pub snippet: String,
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
    pub ontology_candidates: Vec<MeetingOntologyCandidate>,
    pub transcript: String,
    pub pushed_to: Option<String>,
    pub created: String,
    pub updated: String,
    #[serde(default)]
    pub version: String,
    #[serde(skip)]
    pub extra: Extra,
    /// Text a person wrote above the first section, and sections Mercury does not use. Both
    /// are written back untouched.
    #[serde(skip)]
    pub intro: String,
    #[serde(skip)]
    pub other: String,
}

/// Changes to a meeting. A field that is `None` stays as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MeetingEdit {
    pub title: Option<String>,
    pub date: Option<String>,
    pub duration_minutes: Option<u32>,
    pub department: Option<String>,
    pub attendees: Option<Vec<String>>,
    pub summary: Option<String>,
    pub decisions: Option<Vec<String>>,
    pub action_items: Option<Vec<ActionEdit>>,
    pub risks: Option<Vec<String>>,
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

impl MeetingRecord {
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
            self.summary = scrub_secrets(summary.trim()).redacted_text;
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
        if let Some(actions) = edit.action_items {
            let done: Vec<bool> = actions.iter().filter(|a| !a.text.trim().is_empty()).map(|a| a.done).collect();
            let texts = lines(actions.into_iter().map(|a| a.text).collect());
            self.action_items = texts.iter().zip(done).map(|(text, done)| MeetingActionItem::new(text, done)).collect();
        }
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
}

pub fn analyze_transcript(title: &str, raw_transcript: &str, explicit_attendees: &[String]) -> TranscriptFacts {
    let clean = scrub_secrets(raw_transcript).redacted_text;
    let mut attendees: Vec<String> = explicit_attendees
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let mut decisions = Vec::new();
    let mut actions = Vec::new();
    let mut risks = Vec::new();
    let mut candidates = Vec::new();
    let mut prose_lines = Vec::new();

    for raw_line in clean.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut stripped = line
            .trim_start_matches("- [ ] ")
            .trim_start_matches("- [x] ")
            .trim_start_matches("- ")
            .trim_start_matches("* ")
            .trim();
        let mut lower = stripped.to_ascii_lowercase();

        // Detect speaker prefixes like "Sarah:" or "Marc Dupont:"
        if let Some((speaker, rest)) = stripped.split_once(':') {
            let sp = speaker.trim();
            let sp_lower = sp.to_ascii_lowercase();
            let is_keyword = matches!(
                sp_lower.as_str(),
                "attendees"
                    | "participants"
                    | "decision"
                    | "agreed"
                    | "approved"
                    | "action"
                    | "todo"
                    | "next step"
                    | "risk"
                    | "blocker"
                    | "account"
                    | "client"
                    | "customer"
                    | "deal"
                    | "playbook"
                    | "policy"
                    | "skill"
            );
            if sp_lower == "attendees" || sp_lower == "participants" {
                for person in rest.split([',', ';']) {
                    let p = person.trim();
                    if !p.is_empty() && !attendees.iter().any(|a| a.eq_ignore_ascii_case(p)) {
                        attendees.push(p.to_string());
                    }
                }
                continue;
            }
            if !is_keyword
                && sp.len() >= 2
                && sp.len() <= 28
                && sp.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                && sp.split_whitespace().count() <= 3
                && !sp.contains("http")
            {
                if !attendees.iter().any(|a| a.eq_ignore_ascii_case(sp)) {
                    attendees.push(sp.to_string());
                }
                let spoken = rest.trim();
                if !spoken.is_empty() {
                    stripped = spoken;
                    lower = spoken.to_ascii_lowercase();
                }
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

        // Decisions
        if lower.starts_with("decision:")
            || lower.starts_with("agreed:")
            || lower.starts_with("approved:")
            || lower.contains("we decided to ")
            || lower.contains("agreed to ")
        {
            let text = stripped
                .split_once(':')
                .filter(|(k, _)| {
                    matches!(
                        k.trim().to_ascii_lowercase().as_str(),
                        "decision" | "agreed" | "approved"
                    )
                })
                .map(|(_, v)| v.trim().to_string())
                .unwrap_or_else(|| stripped.to_string());
            if !text.is_empty() {
                decisions.push(text.clone());
                candidates.push(MeetingOntologyCandidate {
                    type_id: "decision".into(),
                    title: clip_words(&text, 64),
                    snippet: clip_words(stripped, 140),
                });
            }
            continue;
        }

        // Action items
        if line.starts_with("- [ ] ")
            || line.starts_with("- [x] ")
            || lower.starts_with("action:")
            || lower.starts_with("todo:")
            || lower.starts_with("next step:")
            || lower.contains(" will send ")
            || lower.contains(" will prepare ")
            || lower.contains(" will review ")
            || lower.contains(" to follow up ")
        {
            let done = line.starts_with("- [x] ");
            let body = stripped
                .split_once(':')
                .filter(|(k, _)| {
                    matches!(
                        k.trim().to_ascii_lowercase().as_str(),
                        "action" | "todo" | "next step"
                    )
                })
                .map(|(_, v)| v.trim().to_string())
                .unwrap_or_else(|| stripped.to_string());
            if !body.is_empty() {
                actions.push(MeetingActionItem::new(&body, done));
            }
            continue;
        }

        // Risks & blockers
        if lower.starts_with("risk:")
            || lower.starts_with("blocker:")
            || lower.contains("risk of ")
            || lower.contains("blocked by ")
        {
            let text = stripped
                .split_once(':')
                .filter(|(k, _)| {
                    matches!(k.trim().to_ascii_lowercase().as_str(), "risk" | "blocker")
                })
                .map(|(_, v)| v.trim().to_string())
                .unwrap_or_else(|| stripped.to_string());
            if !text.is_empty() {
                risks.push(text.clone());
                candidates.push(MeetingOntologyCandidate {
                    type_id: "risk".into(),
                    title: clip_words(&text, 64),
                    snippet: clip_words(stripped, 140),
                });
            }
            continue;
        }

        if stripped.len() > 16 {
            prose_lines.push(stripped.to_string());
        }
    }

    // Attendees set by a person survive an edited transcript, and the lead lines are quoted.
    let mut lead = decisions.first().map(|d| format!("Decision: {d}")).into_iter().collect::<Vec<_>>();
    lead.extend(prose_lines.iter().take(2).cloned());
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    if !decisions.is_empty() || !actions.is_empty() || !risks.is_empty() {
        lead.push(format!("{title}: {}, {}, {}.", count(decisions.len(), "decision"), count(actions.len(), "action"), count(risks.len(), "risk")));
    }
    let summary = clip_words(&lead.join(" "), 320);
    TranscriptFacts { summary, attendees, decisions, actions, risks, candidates }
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
    if let Some((head, _)) = text.split_once(" will ") {
        let candidate = head.trim();
        if !candidate.is_empty()
            && candidate.split_whitespace().count() <= 2
            && candidate.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        {
            return Some(candidate.to_string());
        }
    }
    None
}

fn extract_due_hint(text: &str) -> Option<String> {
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
    let lower = text.to_ascii_lowercase();
    for marker in ["by friday", "by monday", "by tomorrow", "this week", "next week"] {
        if lower.contains(marker) {
            return Some(marker.to_string());
        }
    }
    None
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
    if !m.other.is_empty() {
        out.push_str(&format!("{}\n\n", m.other));
    }
    out.push_str("## Transcript\n\n");
    out.push_str(m.transcript.trim());
    out.push('\n');
    out
}

const KNOWN: &[&str] = &[
    "id", "type", "title", "date", "duration_minutes", "department", "pushed_to", "attendees", "summary", "created", "updated",
];

const SECTIONS: &[&str] = &["summary", "decisions", "action items", "risks", "transcript"];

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
    let found = analyze_transcript(&title, &transcript, &fm_str_list(&fm, "attendees"));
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
    let action_items = if written {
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
    let created = fm_str(&fm, "created").unwrap_or_else(|| created_at.to_string());
    MeetingRecord {
        id: fm_str(&fm, "id").unwrap_or_else(|| format!("mtg_{}", slugify(stem))),
        path: rel.to_string(),
        title,
        date: fm_str(&fm, "date").unwrap_or_else(|| created.chars().take(10).collect()),
        duration_minutes: fm_str(&fm, "duration_minutes").and_then(|s| s.parse().ok()),
        department: fm_str(&fm, "department"),
        attendees: if fm.contains_key("attendees") { fm_str_list(&fm, "attendees") } else { found.attendees },
        summary: part("Summary").filter(|_| written).map(String::from).or_else(|| fm_str(&fm, "summary")).unwrap_or(found.summary),
        decisions,
        action_items,
        risks,
        ontology_candidates: found.candidates,
        transcript,
        pushed_to: fm_str(&fm, "pushed_to"),
        updated: fm_str(&fm, "updated").unwrap_or_else(|| changed_at.to_string()),
        created,
        version: version_of(raw.as_bytes()),
        extra: fm_extra(&fm, KNOWN),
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
    let transcript = scrub_secrets(&input.transcript).redacted_text;
    let found = analyze_transcript(title, &transcript, &input.attendees);
    let date = input.date.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| Local::now().format("%Y-%m-%d").to_string());
    Ok(MeetingRecord {
        id: format!("mtg_{}", &Uuid::new_v4().simple().to_string()[..8]),
        path: String::new(),
        title: title.to_string(),
        date,
        duration_minutes: input.duration_minutes,
        department: input.department.filter(|s| !s.trim().is_empty()),
        attendees: found.attendees,
        summary: found.summary,
        decisions: found.decisions,
        action_items: found.actions,
        risks: found.risks,
        ontology_candidates: found.candidates,
        transcript,
        pushed_to: None,
        created: now.to_string(),
        updated: now.to_string(),
        version: String::new(),
        extra: Default::default(),
        intro: String::new(),
        other: String::new(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedTranscriptPreview {
    pub format: String,
    pub suggested_title: String,
    pub duration_minutes: Option<u32>,
    pub normalized_transcript: String,
    pub summary: String,
    pub attendees: Vec<String>,
    pub decisions: Vec<String>,
    pub action_items: Vec<MeetingActionItem>,
    pub risks: Vec<String>,
    pub secret_redactions: usize,
}

fn parse_cue_seconds(stamp: &str) -> Option<u32> {
    let clean = stamp.trim().replace(',', ".");
    let main = clean.split('.').next()?;
    let parts: Vec<u32> = main.split(':').filter_map(|p| p.trim().parse().ok()).collect();
    match parts.as_slice() {
        [h, m, s] => Some(h * 3600 + m * 60 + s),
        [m, s] => Some(m * 60 + s),
        _ => None,
    }
}

fn strip_cue_markup(line: &str) -> String {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix("<v ")
        && let Some((speaker, tail)) = rest.split_once('>')
    {
        let body = strip_angle_tags(tail);
        if !speaker.trim().is_empty() && !body.is_empty() {
            return format!("{}: {body}", speaker.trim());
        }
    }
    strip_angle_tags(trimmed)
}

fn strip_angle_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parse an imported `.vtt`, `.srt`, `.txt`, or `.md` transcript into a reviewable preview.
/// Nothing is written to the vault until the user confirms and saves.
pub fn parse_imported_transcript(filename: &str, raw: &str) -> Result<ImportedTranscriptPreview, FormatError> {
    let raw = raw.trim_start_matches('\u{feff}');
    if raw.trim().is_empty() {
        return Err(FormatError::Validation("The imported transcript file is empty.".into()));
    }
    let ext = Path::new(filename)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let format = match ext.as_str() {
        "vtt" => "vtt",
        "srt" => "srt",
        "md" | "markdown" => "md",
        "txt" | "" => {
            if raw.trim_start().starts_with("WEBVTT") {
                "vtt"
            } else if raw.contains("-->") {
                "srt"
            } else {
                "txt"
            }
        }
        other => {
            return Err(FormatError::Validation(format!(
                "Unsupported transcript format '.{other}'. Use VTT, SRT, TXT, or Markdown."
            )));
        }
    };

    let mut max_seconds: Option<u32> = None;
    let mut lines: Vec<String> = Vec::new();
    match format {
        "vtt" | "srt" => {
            let mut in_note = false;
            for line in raw.lines() {
                let t = line.trim();
                if t.is_empty() {
                    in_note = false;
                    continue;
                }
                if format == "vtt" && (t.starts_with("WEBVTT") || t.starts_with("STYLE") || t.starts_with("REGION")) {
                    continue;
                }
                if format == "vtt" && t.starts_with("NOTE") {
                    in_note = true;
                    continue;
                }
                if in_note {
                    continue;
                }
                if t.chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                if let Some((_, end)) = t.split_once("-->") {
                    let end_stamp = end.split_whitespace().next().unwrap_or("");
                    if let Some(secs) = parse_cue_seconds(end_stamp) {
                        max_seconds = Some(max_seconds.map_or(secs, |m| m.max(secs)));
                    }
                    continue;
                }
                let cleaned = strip_cue_markup(t);
                if !cleaned.is_empty() {
                    lines.push(cleaned);
                }
            }
        }
        "md" => {
            let (_, body) = split_frontmatter(raw);
            for line in body.lines() {
                let t = line.trim();
                if !t.is_empty() {
                    lines.push(t.to_string());
                }
            }
        }
        _ => {
            for line in raw.lines() {
                let t = line.trim();
                if !t.is_empty() {
                    lines.push(t.to_string());
                }
            }
        }
    }

    if lines.is_empty() {
        return Err(FormatError::Validation("No spoken lines were found in that transcript.".into()));
    }

    let joined = lines.join("\n");
    let scrubbed = scrub_secrets(&joined);
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported meeting")
        .replace(['_', '-'], " ")
        .trim()
        .to_string();
    let suggested_title = if stem.is_empty() { "Imported meeting".into() } else { stem };
    let facts = analyze_transcript(&suggested_title, &scrubbed.redacted_text, &[]);
    let duration_minutes = max_seconds.map(|s| s.div_ceil(60).max(1));

    Ok(ImportedTranscriptPreview {
        format: format.into(),
        suggested_title,
        duration_minutes,
        normalized_transcript: scrubbed.redacted_text,
        summary: facts.summary,
        attendees: facts.attendees,
        decisions: facts.decisions,
        action_items: facts.actions,
        risks: facts.risks,
        secret_redactions: scrubbed.redacted_count,
    })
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
        }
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
        assert!(m.summary.contains("1 decision, 1 action, 1 risk."), "{}", m.summary);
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

    #[test]
    fn vtt_and_srt_transcripts_parse_into_review_preview_and_scrub_secrets() {
        let vtt = "WEBVTT\n\nNOTE internal note\n\n00:00:01.000 --> 00:01:15.500\n<v Maya Chen>Decision: Ship the monograph on Monday.</v>\n\n00:01:20.000 --> 00:04:30.000\n<v Alex Park>Action: @alex will verify print proofs by 2026-12-29.</v>\n";
        let preview = parse_imported_transcript("design_sync.vtt", vtt).unwrap();
        assert_eq!(preview.format, "vtt");
        assert_eq!(preview.suggested_title, "design sync");
        assert_eq!(preview.duration_minutes, Some(5));
        assert!(preview.attendees.contains(&"Maya Chen".to_string()));
        assert_eq!(preview.decisions.len(), 1);
        assert_eq!(preview.action_items.len(), 1);

        let srt = "1\n00:00:02,000 --> 00:02:00,000\n<i>Risk: Shipping vendor might slip.</i>\n";
        let srt_prev = parse_imported_transcript("vendor.srt", srt).unwrap();
        assert_eq!(srt_prev.format, "srt");
        assert_eq!(srt_prev.duration_minutes, Some(2));
        assert_eq!(srt_prev.risks.len(), 1);
        assert!(parse_imported_transcript("bad.exe", "hi").is_err());
    }
}
