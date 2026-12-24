//! What is known before a meeting, by rules alone: what comes up in the calendars, earlier meetings
//! with the same people or in the same series, and notes about them. An invitation is a hint: it
//! says who was asked, never who spoke.

use std::collections::HashSet;

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde::Serialize;

use crate::connectors::calendar_events;
use crate::meetings::minutes::series;
use crate::search::fold;
use crate::format::NoteItem;
use crate::vault::WorkspaceVault;

/// How far ahead the list of what comes up reaches.
const AHEAD: i64 = 14 * 24 * 60 * 60 * 1000;
/// A meeting that began this long ago may still be the one the person is about to join.
const JUST_BEGUN: i64 = 60 * 60 * 1000;
const EVENTS: usize = 20;
const EARLIER: usize = 5;
const NOTES: usize = 5;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Upcoming {
    pub title: String,
    /// Unix milliseconds.
    pub start: i64,
    pub all_day: bool,
    /// Who was invited.
    pub invited: Vec<String>,
    /// Which calendar said so.
    pub from: String,
    /// The note that is the copy of the event, when there is one.
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Coming {
    pub events: Vec<Upcoming>,
    /// Whether the calendar of the Mac is connected.
    pub mac: bool,
    /// Why the calendar of the Mac could not be read.
    pub problem: String,
}

/// "Claire Dubois <claire@acme.com>" is Claire Dubois. An address stays an address.
pub fn written_name(written: &str) -> String {
    let name = written.split(['<', '(']).next().unwrap_or("").trim().trim_matches('"');
    let name = if name.is_empty() { written.trim().trim_matches(['<', '>']) } else { name };
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether two names may mean one person: the same, or one of them only the first name of the other.
pub fn same_person(a: &str, b: &str) -> bool {
    let words = |name: &str| fold(&written_name(name)).split_whitespace().map(String::from).collect::<Vec<_>>();
    let (a, b) = (words(a), words(b));
    let first = |short: &[String], full: &[String]| matches!(short, [only] if full.first() == Some(only));
    !a.is_empty() && !b.is_empty() && (a == b || first(&a, &b) || first(&b, &a))
}

/// "2026-01-05 14:30 (UTC+02:00)", "2026-01-05 14:30 UTC", "2026-01-05 14:30 Europe/Paris" or
/// "2026-01-05", as Unix milliseconds, and whether it is a whole day. A zone given only by its name
/// is read as the time of this computer.
fn moment(written: &str) -> Option<(i64, bool)> {
    let written = written.trim();
    let local = |at: NaiveDateTime| Local.from_local_datetime(&at).earliest().map(|at| at.timestamp_millis());
    if let Ok(day) = NaiveDate::parse_from_str(written, "%Y-%m-%d") {
        return Some((local(day.and_hms_opt(0, 0, 0)?)?, true));
    }
    let (date, rest) = (written.get(..16)?, written.get(16..)?.trim());
    let at = NaiveDateTime::parse_from_str(date, "%Y-%m-%d %H:%M").ok()?;
    if rest == "UTC" {
        return Some((Utc.from_utc_datetime(&at).timestamp_millis(), false));
    }
    if let Some(offset) = rest.strip_prefix("(UTC").and_then(|rest| rest.strip_suffix(')')) {
        let zoned = DateTime::parse_from_str(&format!("{date} {offset}"), "%Y-%m-%d %H:%M %:z").ok()?;
        return Some((zoned.timestamp_millis(), false));
    }
    Some((local(at)?, false))
}

/// One fact line of a note that is the copy of an event: `Starts: ...`, also in bold.
fn fact<'a>(body: &'a str, names: &[&str]) -> Option<&'a str> {
    body.lines().take(8).find_map(|line| {
        let line = line.trim().trim_start_matches("**");
        names.iter().find_map(|name| {
            let rest = line.strip_prefix(name)?.strip_prefix(':')?;
            Some(rest.trim_start_matches("**").trim())
        })
    })
}

/// Events that connected calendars and calendar files put into the notes.
fn copied(vault: &WorkspaceVault) -> Vec<Upcoming> {
    let notes = vault.load_notes().into_iter();
    notes
        .filter(|note| matches!(note.category.as_str(), "calendar" | "event"))
        .filter_map(|note| {
            let app = note.source_app.as_deref()?;
            let (start, all_day) = moment(fact(&note.body, &["Starts"])?)?;
            if note.body.lines().any(|line| line.trim() == "Cancelled.") {
                return None;
            }
            let invited = fact(&note.body, &["With", "People"]).unwrap_or("");
            let invited = invited.split(", ").map(written_name).filter(|name| !name.is_empty()).collect();
            let from = match app {
                "google_calendar" => "Google Calendar",
                "outlook" | "outlook_calendar" => "Outlook Calendar",
                "calendar_file" => "A calendar file",
                _ => "A connected calendar",
            };
            Some(Upcoming { title: note.title, start, all_day, invited, from: from.into(), note: Some(note.id) })
        })
        .collect()
}

/// What comes up in the next two weeks. `mac` says whether this is the person's own computer, whose
/// calendar may then be read when they connected it.
pub fn upcoming(vault: &WorkspaceVault, mac: bool, now: i64) -> Coming {
    let vault = vault.for_assistants();
    let (mut events, mut problem, mut connected) = (copied(&vault), String::new(), false);
    if mac
        && let Some(found) = calendar_events(&vault, now - JUST_BEGUN, now + AHEAD)
    {
        connected = true;
        match found {
            Ok(found) => events.extend(found.into_iter().map(|event| Upcoming {
                title: event.title,
                start: event.start,
                all_day: event.all_day,
                invited: event.people.iter().map(|p| written_name(p)).collect(),
                from: "Apple Calendar".into(),
                note: None,
            })),
            Err(why) => problem = why.message,
        }
    }
    let today = Local.timestamp_millis_opt(now).single().map(|at| at.date_naive());
    events.retain(|event| {
        // A whole day counts until it is over.
        let day = Local.timestamp_millis_opt(event.start).single().map(|at| at.date_naive());
        let ahead = if event.all_day { day >= today } else { event.start >= now - JUST_BEGUN };
        ahead && event.start <= now + AHEAD
    });
    // The Mac's calendar and a connected account often hold the same event.
    events.sort_by(|a, b| (a.start, &a.title, a.from != "Apple Calendar").cmp(&(b.start, &b.title, b.from != "Apple Calendar")));
    events.dedup_by(|b, a| a.start == b.start && fold(&a.title) == fold(&b.title));
    events.truncate(EVENTS);
    Coming { events, mac: connected, problem }
}

#[derive(Debug, Clone, Serialize)]
pub struct Earlier {
    pub id: String,
    pub title: String,
    pub date: String,
    /// `series` or `people`.
    pub why: &'static str,
}

/// Earlier meetings of the same series, or with one of these people. The newest first.
pub fn earlier(vault: &WorkspaceVault, title: &str, people: &[String]) -> Vec<Earlier> {
    let wanted = series(title);
    let mut found: Vec<(String, Earlier)> = vault
        .for_assistants()
        .load_meetings()
        .into_iter()
        .filter_map(|meeting| {
            let why = if !wanted.is_empty() && series(&meeting.title) == wanted {
                "series"
            } else if meeting.attendees.iter().any(|a| people.iter().any(|p| same_person(a, p))) {
                "people"
            } else {
                return None;
            };
            Some((meeting.created, Earlier { id: meeting.id, title: meeting.title, date: meeting.date, why }))
        })
        .collect();
    found.sort_by(|a, b| (&b.1.date, &b.0).cmp(&(&a.1.date, &a.0)));
    found.into_iter().take(EARLIER).map(|(_, meeting)| meeting).collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct Related {
    pub id: String,
    pub title: String,
}

/// The words that make a note one about this meeting.
fn about(title: &str, people: &[String]) -> HashSet<String> {
    let mut words: HashSet<String> = people.iter().map(|p| fold(&written_name(p))).filter(|p| p.contains(' ')).collect();
    let series = fold(&series(title));
    if series.contains(' ') {
        words.insert(series);
    }
    words
}

fn names(note: &NoteItem, words: &HashSet<String>) -> bool {
    if matches!(note.category.as_str(), "calendar" | "event") {
        return false;
    }
    let text = fold(&format!("{}\n{}", note.title, note.body));
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    words.iter().any(|word| text.contains(word.as_str()))
}

/// Notes that name one of these people in full, or are about the series. A first name alone names
/// too many, and the copy of an event says nothing the calendar did not.
pub fn related_notes(vault: &WorkspaceVault, title: &str, people: &[String]) -> Vec<Related> {
    let words = about(title, people);
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<_> = vault.for_assistants().load_notes().into_iter().filter(|note| names(note, &words)).collect();
    found.sort_by(|a, b| b.updated.cmp(&a.updated));
    found.into_iter().take(NOTES).map(|note| Related { id: note.id, title: note.title }).collect()
}

/// The notes about this meeting that are closed to agents, by id. They are counted, never named.
pub fn closed_notes(vault: &WorkspaceVault, title: &str, people: &[String]) -> Vec<String> {
    let words = about(title, people);
    let closed = vault.closed_ids();
    let shut = |id: &str| closed.as_ref().is_none_or(|closed| closed.contains(id));
    let notes = vault.load_notes().into_iter();
    notes.filter(|note| !note.locked && shut(&note.id) && names(note, &words)).map(|note| note.id).collect()
}
