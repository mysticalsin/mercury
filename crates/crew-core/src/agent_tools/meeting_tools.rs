//! `list_meetings` and `read_meeting`: the person's meetings, under the same rule as their notes.
//! A locked meeting is not among those the vault reads, so neither tool can reach one.

use serde_json::Value;
use workspace_core::{MeetingRecord, WorkspaceVault};

use super::{part, text};
use crate::{Error, Result};

/// Meetings in one answer.
const LISTED: usize = 40;

fn speakers(meeting: &MeetingRecord) -> impl Iterator<Item = &str> {
    meeting.transcript.lines().filter_map(|line| {
        let said = workspace_core::transcript::unstamp(line).map_or(line, |(_, said)| said);
        said.split_once(": ").map(|(name, _)| name)
    })
}

fn wanted(meeting: &MeetingRecord, input: &Value) -> bool {
    let asked = |key: &str| input[key].as_str().map(|v| v.trim().to_lowercase()).filter(|v| !v.is_empty());
    let holds = |name: &str, part: &str| name.to_lowercase().contains(part);
    let owners = meeting.action_items.iter().filter_map(|a| a.owner.as_deref());
    asked("person").is_none_or(|p| meeting.attendees.iter().map(String::as_str).chain(owners).any(|n| holds(n, &p)))
        && asked("day").is_none_or(|day| meeting.date.starts_with(&day))
        && asked("series").is_none_or(|s| meeting.series.as_deref().is_some_and(|name| holds(name, &s)))
        && asked("speaker").is_none_or(|s| speakers(meeting).any(|name| holds(name, &s)))
}

pub(super) fn list(vault: &WorkspaceVault, input: &Value) -> Result<(String, Vec<String>)> {
    let mut meetings = vault.load_meetings();
    meetings.retain(|meeting| wanted(meeting, input));
    meetings.sort_by(|a, b| (&b.date, &b.created).cmp(&(&a.date, &a.created)));
    let more = meetings.len().saturating_sub(LISTED);
    meetings.truncate(LISTED);
    let line = |m: &MeetingRecord| {
        let open = m.action_items.iter().filter(|a| !a.done).count();
        let series = m.series.as_ref().map(|name| format!(" · series {name}")).unwrap_or_default();
        format!("{} · {} · {}{series} · {} · {open} open actions", m.id, m.date, m.title, m.attendees.join(", "))
    };
    let mut lines: Vec<String> = meetings.iter().map(line).collect();
    if more > 0 {
        lines.push(format!("{more} more meetings match. Narrow the list."));
    }
    let said = if lines.is_empty() { "No meetings.".into() } else { lines.join("\n") };
    Ok((said, meetings.into_iter().map(|m| m.id).collect()))
}

pub(super) fn read(vault: &WorkspaceVault, input: &Value) -> Result<(String, Vec<String>)> {
    let id = text(input, "id")?;
    let meeting = vault.load_meetings().into_iter().find(|meeting| meeting.id == id);
    let m = meeting.ok_or_else(|| Error::new(404, "There is no meeting with this id that can be read."))?;
    let actions = m.action_items.iter().map(|a| format!("[{}] {}", if a.done { "x" } else { " " }, a.text));
    let lists = [("Decisions", m.decisions.clone()), ("Actions", actions.collect()), ("Risks", m.risks.clone())];
    let mut body = String::new();
    for (name, lines) in lists.into_iter().filter(|(_, lines)| !lines.is_empty()) {
        body += &format!("{name}:\n{}\n\n", lines.join("\n"));
    }
    body += &format!("Transcript:\n{}", m.transcript);
    let head = format!("{} · {} · {}", m.title, m.date, m.attendees.join(", "));
    Ok((format!("{head}\n\n{}", part(&body, input)?), vec![m.id]))
}
