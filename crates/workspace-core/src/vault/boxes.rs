//! The checkboxes of notes and the meeting actions that have no task file, so that one list of
//! tasks can show, tick and date them where they are written. Nothing is copied: a change is
//! written back into the note or the meeting it came from.

use chrono::NaiveDate;

use super::*;
use crate::meetings::extract_due_hint;

const MARKS: [&str; 5] = ["- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] "];

/// A checkbox of a note.
pub struct NoteBox {
    pub note: String,
    pub title: String,
    pub version: String,
    /// Counted from the top of the note, as [`WorkspaceVault::toggle_checkbox_at`] counts.
    pub place: usize,
    pub done: bool,
    /// The line without its box and its day.
    pub text: String,
    pub due: Option<String>,
    pub updated: String,
}

/// An action of a meeting that no task file was made of.
pub struct LooseAction {
    pub meeting: String,
    pub title: String,
    pub date: String,
    pub version: String,
    pub place: usize,
    pub done: bool,
    pub text: String,
    pub owner: Option<String>,
    pub due: Option<String>,
    pub updated: String,
}

/// Where a day is written in a line: `📅 2026-03-09`, `(due 2026-03-09)` or `due: 2026-03-09`.
fn day_at(line: &str) -> Option<(usize, usize, String)> {
    for (before, after) in [("📅 ", ""), ("📅", ""), ("(due ", ")"), ("due: ", "")] {
        let Some(start) = line.find(before) else { continue };
        let from = start + before.len();
        let Some(day) = line.get(from..from + 10).filter(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok()) else { continue };
        if line[from + 10..].starts_with(after) {
            return Some((start, from + 10 + after.len(), day.to_string()));
        }
    }
    None
}

/// A line without the day written in it.
pub fn without_day(line: &str) -> String {
    match day_at(line) {
        Some((start, end, _)) => format!("{} {}", line[..start].trim_end(), line[end..].trim_start()).trim().to_string(),
        None => line.trim().to_string(),
    }
}

fn check_day(day: &str) -> Result<()> {
    if !day.is_empty() && (day.len() != 10 || NaiveDate::parse_from_str(day, "%Y-%m-%d").is_err()) {
        return invalid("Write the due date as year-month-day, for example 2026-03-09.");
    }
    Ok(())
}

/// The boxes of a text: place, whether ticked, the rest of the line, and whether it is in a code block.
fn boxes(body: &str) -> Vec<(usize, bool, &str, bool)> {
    let mut fenced = false;
    let mut found = Vec::new();
    for line in body.lines() {
        let line = line.trim_start();
        if line.starts_with("```") || line.starts_with("~~~") {
            fenced = !fenced;
        }
        if let Some(mark) = MARKS.iter().find(|m| line.starts_with(*m)) {
            found.push((found.len(), &mark[3..4] != " ", line[mark.len()..].trim_end(), fenced));
        }
    }
    found
}

impl WorkspaceVault {
    /// Every checkbox of every note that is not locked. A box inside a code block is only an example.
    pub fn note_boxes(&self) -> Vec<NoteBox> {
        let files = self.files();
        let mut out = Vec::new();
        for note in all!(files, Note).filter(|n| !n.locked) {
            for (place, done, rest, fenced) in boxes(&note.body) {
                let text = without_day(rest);
                if !fenced && !text.is_empty() {
                    out.push(NoteBox {
                        note: note.id.clone(),
                        title: note.title.clone(),
                        version: note.version.to_string(),
                        place,
                        done,
                        text,
                        due: day_at(rest).map(|d| d.2),
                        updated: note.updated.clone(),
                    });
                }
            }
        }
        out
    }

    /// Ticks, unticks or dates the box at `place`. An empty day takes the day away.
    pub fn set_note_box(&self, id: &str, place: usize, version: &str, done: Option<bool>, due: Option<&str>) -> Result<NoteItem> {
        due.map(check_day).transpose()?;
        self.change_note(id, Some(version), |note| {
            if note.locked {
                return invalid("This note is locked. Unlock it before you edit it.");
            }
            let mut seen = 0;
            let mut body = String::with_capacity(note.body.len() + 16);
            for line in note.body.split_inclusive('\n') {
                let at = line.len() - line.trim_start().len();
                if !MARKS.iter().any(|m| line[at..].starts_with(*m)) {
                    body.push_str(line);
                    continue;
                }
                if seen != place {
                    body.push_str(line);
                } else {
                    let end = &line[line.trim_end().len()..];
                    let mut mark = line[at..at + 6].to_string();
                    if let Some(done) = done {
                        mark.replace_range(3..4, if done { "x" } else { " " });
                    }
                    let mut rest = line[at + 6..].trim_end().to_string();
                    if let Some(day) = due {
                        rest = without_day(&rest);
                        if !day.is_empty() {
                            rest = format!("{rest} 📅 {day}");
                        }
                    }
                    body.extend([&line[..at], &mark, &rest, end]);
                }
                seen += 1;
            }
            if place >= seen {
                return Err(FormatError::Conflict("This checkbox is no longer in the note. Reload the note.".into()));
            }
            note.body = body;
            Ok(())
        })
    }

    /// The actions of meetings that have no task of their own, so that each is listed once.
    pub fn loose_actions(&self) -> Vec<LooseAction> {
        let tasks = self.load_tasks();
        let mut out = Vec::new();
        for meeting in self.load_meetings() {
            for (place, action) in meeting.action_items.iter().enumerate() {
                if tasks.iter().any(|t| super::actions::made_of(t, &meeting, &action.text)) {
                    continue;
                }
                let written = day_at(&action.text).map(|d| d.2);
                out.push(LooseAction {
                    meeting: meeting.id.clone(),
                    title: meeting.title.clone(),
                    date: meeting.date.clone(),
                    version: meeting.version.to_string(),
                    place,
                    done: action.done,
                    text: without_day(&action.text),
                    owner: action.owner.clone(),
                    due: written.or_else(|| action.due.clone().filter(|d| due_date(d).is_some())),
                    updated: meeting.updated.clone(),
                });
            }
        }
        out
    }

    /// The meeting and action that each task file was made of, by the id of the task.
    pub fn filed_actions(&self) -> HashMap<String, (String, String)> {
        let tasks = self.load_tasks();
        let mut out = HashMap::new();
        for meeting in self.load_meetings() {
            for action in &meeting.action_items {
                for task in tasks.iter().filter(|t| super::actions::made_of(t, &meeting, &action.text)) {
                    out.insert(task.id.clone(), (meeting.id.clone(), action.text.clone()));
                }
            }
        }
        out
    }

    /// Ticks, unticks or dates the action at `place` of a meeting.
    pub fn set_action(&self, id: &str, place: usize, version: &str, done: Option<bool>, due: Option<&str>) -> Result<MeetingRecord> {
        due.map(check_day).transpose()?;
        let _lock = self.lock()?;
        let mut meeting = self.meeting(id)?;
        same_version(Some(version), &meeting.version, "meeting")?;
        let action = meeting.action_items.get_mut(place).ok_or_else(|| missing("action"))?;
        action.done = done.unwrap_or(action.done);
        if let Some(day) = due {
            let text = without_day(&action.text);
            // A date among the words is read from them again, so taking the day away would do nothing.
            if day.is_empty() && extract_due_hint(&text).is_some_and(|said| due_date(&said).is_some()) {
                return invalid("The date is part of the words of this action. Change the words in the meeting to take it away.");
            }
            action.text = if day.is_empty() { text } else { format!("{text} (due {day})") };
            action.due = Some(day.to_string()).filter(|d| !d.is_empty());
            action.due_day = None;
        }
        meeting.updated = now();
        self.put_meeting(&meeting)
    }
}
