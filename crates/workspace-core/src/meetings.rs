//! Halos Pro Meeting Notes & Transcript Intelligence Engine.
//! Persists structured meetings as plain Markdown files under `Meetings/*.md`
//! and deterministically extracts Summary, Attendees, Decisions, Action Items,
//! Risks, and Enterprise Ontology candidates from live dictation or transcripts.

use std::fs;
use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::defense::scrub_secrets;
use crate::format::{
    FormatError, atomic_write, fm_str, fm_str_list, safe_filename, safe_join, split_frontmatter,
};
use crate::slugify;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingActionItem {
    pub text: String,
    pub owner: Option<String>,
    pub due: Option<String>,
    pub done: bool,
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
    pub duration_minutes: u32,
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

/// Deterministically extracts structured intelligence from raw meeting transcripts or notes.
pub fn analyze_transcript(
    title: &str,
    raw_transcript: &str,
    explicit_attendees: &[String],
) -> (
    String,
    Vec<String>,
    Vec<String>,
    Vec<MeetingActionItem>,
    Vec<String>,
    Vec<MeetingOntologyCandidate>,
) {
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
        let stripped = line
            .trim_start_matches("- [ ] ")
            .trim_start_matches("- [x] ")
            .trim_start_matches("- ")
            .trim_start_matches("* ")
            .trim();
        let lower = stripped.to_ascii_lowercase();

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
            let owner = extract_owner(&body);
            let due = extract_due_hint(&body);
            if !body.is_empty() {
                actions.push(MeetingActionItem {
                    text: body,
                    owner,
                    due,
                    done,
                });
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

    let summary = if !decisions.is_empty() || !actions.is_empty() {
        let mut parts = Vec::new();
        parts.push(format!(
            "{title}: captured {} decision(s), {} action item(s), and {} risk(s)",
            decisions.len(),
            actions.len(),
            risks.len()
        ));
        if let Some(first_dec) = decisions.first() {
            parts.push(format!("Key decision: {first_dec}"));
        } else if let Some(first_prose) = prose_lines.first() {
            parts.push(first_prose.chars().take(180).collect());
        }
        parts.join(". ")
    } else if !prose_lines.is_empty() {
        prose_lines
            .iter()
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(260)
            .collect()
    } else {
        format!("Meeting record captured for {title}.")
    };

    (summary, attendees, decisions, actions, risks, candidates)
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

fn render_meeting_markdown(m: &MeetingRecord) -> String {
    let esc = |s: &str| serde_json::to_string(&s.replace(['\r', '\n'], " ")).unwrap_or_else(|_| "\"\"".into());
    let mut out = String::from("---\n");
    out.push_str(&format!("id: {}\n", esc(&m.id)));
    out.push_str("type: \"meeting\"\n");
    out.push_str(&format!("title: {}\n", esc(&m.title)));
    out.push_str(&format!("date: {}\n", esc(&m.date)));
    out.push_str(&format!("duration_minutes: {}\n", m.duration_minutes));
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
    out.push_str("---\n\n");
    out.push_str(&format!("# {}\n\n", m.title));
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
    out.push_str("## Transcript\n\n");
    out.push_str(m.transcript.trim());
    out.push('\n');
    out
}

pub fn load_meetings(vault_root: &Path) -> Vec<MeetingRecord> {
    let dir = vault_root.join("Meetings");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) != Some("md") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&p) else {
            continue;
        };
        let rel = p
            .strip_prefix(vault_root)
            .unwrap_or(&p)
            .to_string_lossy()
            .replace('\\', "/");
        let (fm, body) = split_frontmatter(&raw);
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Meeting")
            .to_string();
        let title = fm_str(&fm, "title").unwrap_or_else(|| stem.clone());
        let id = fm_str(&fm, "id").unwrap_or_else(|| format!("mtg_{}", slugify(&stem)));
        let now = Utc::now().to_rfc3339();
        let date = fm_str(&fm, "date").unwrap_or_else(|| now[..10].to_string());
        let duration_minutes = fm_str(&fm, "duration_minutes")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(30);
        let department = fm_str(&fm, "department");
        let pushed_to = fm_str(&fm, "pushed_to");
        let fm_attendees = fm_str_list(&fm, "attendees");
        let created = fm_str(&fm, "created").unwrap_or_else(|| now.clone());
        let updated = fm_str(&fm, "updated").unwrap_or_else(|| created.clone());

        let transcript = body
            .split_once("## Transcript")
            .map(|(_, rest)| rest.trim().to_string())
            .unwrap_or_else(|| body.trim().to_string());

        let (calc_summary, attendees, decisions, action_items, risks, ontology_candidates) =
            analyze_transcript(&title, &transcript, &fm_attendees);
        let summary = fm_str(&fm, "summary").unwrap_or(calc_summary);

        out.push(MeetingRecord {
            id,
            path: rel,
            title,
            date,
            duration_minutes,
            department,
            attendees,
            summary,
            decisions,
            action_items,
            risks,
            ontology_candidates,
            transcript,
            pushed_to,
            created,
            updated,
        });
    }
    out.sort_by(|a, b| b.updated.cmp(&a.updated));
    out
}

pub fn create_meeting(
    vault_root: &Path,
    input: CreateMeetingInput,
) -> Result<MeetingRecord, FormatError> {
    let clean_title = input.title.trim();
    if clean_title.is_empty() {
        return Err(FormatError::Validation("meeting title cannot be empty".into()));
    }
    if input.transcript.trim().is_empty() {
        return Err(FormatError::Validation("meeting transcript cannot be empty".into()));
    }
    let clean_transcript = scrub_secrets(&input.transcript).redacted_text;
    let (summary, attendees, decisions, action_items, risks, ontology_candidates) =
        analyze_transcript(clean_title, &clean_transcript, &input.attendees);
    let now = Utc::now().to_rfc3339();
    let date = input
        .date
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| now[..10].to_string());
    let id = format!("mtg_{}", &Uuid::new_v4().simple().to_string()[..8]);
    let fname = safe_filename(&format!("{date} {clean_title}"), "Meeting");
    let rel = format!("Meetings/{fname}.md");

    let record = MeetingRecord {
        id: id.clone(),
        path: rel.clone(),
        title: clean_title.to_string(),
        date,
        duration_minutes: input.duration_minutes.unwrap_or(30),
        department: input.department.filter(|s| !s.trim().is_empty()),
        attendees,
        summary,
        decisions,
        action_items,
        risks,
        ontology_candidates,
        transcript: clean_transcript,
        pushed_to: None,
        created: now.clone(),
        updated: now,
    };
    let md = render_meeting_markdown(&record);
    let abs = safe_join(vault_root, &rel)?;
    atomic_write(&abs, md.as_bytes())?;
    Ok(record)
}

pub fn delete_meeting(vault_root: &Path, id: &str) -> Result<bool, FormatError> {
    let Some(m) = load_meetings(vault_root).into_iter().find(|x| x.id == id) else {
        return Ok(false);
    };
    let abs = safe_join(vault_root, &m.path)?;
    if abs.exists() {
        fs::remove_file(abs)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn extracts_decisions_actions_risks_and_ontology_from_transcript() {
        let dir = tempdir().unwrap();
        let transcript = "\
Attendees: Claire Martin, Marc Dupont
Account: Solara Wind BV
Claire Martin: Let's finalize the DORA compliance addendum before Friday.
Decision: Standardize 48-hour incident SLA across all EU grid bids.
Action: @claire will prepare the redline addendum by 2026-12-28.
Risk: Delay in German legal review could slip Q1 signing.
";
        let rec = create_meeting(
            dir.path(),
            CreateMeetingInput {
                title: "Solara Wind Bid Review".into(),
                transcript: transcript.into(),
                attendees: vec![],
                department: Some("Bid & Pre-sales".into()),
                duration_minutes: Some(45),
                date: Some("2026-12-20".into()),
            },
        )
        .unwrap();

        assert_eq!(rec.attendees.len(), 2);
        assert_eq!(rec.decisions.len(), 1);
        assert_eq!(rec.action_items.len(), 1);
        assert_eq!(rec.action_items[0].owner.as_deref(), Some("claire"));
        assert_eq!(rec.action_items[0].due.as_deref(), Some("2026-12-28"));
        assert_eq!(rec.risks.len(), 1);
        assert!(rec.ontology_candidates.len() >= 3);

        let reloaded = load_meetings(dir.path());
        assert_eq!(reloaded.len(), 1);
        assert_eq!(reloaded[0].id, rec.id);
    }
}
