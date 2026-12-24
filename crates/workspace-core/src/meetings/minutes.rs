//! Minutes a model wrote, checked against what was said. Nothing a model says reaches a note unless
//! its words are found in the transcript and the person accepted it.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{ActionEdit, MeetingActionItem, MeetingRecord, extract_due_hint, rules};
use crate::defense::scrub_secrets;
use crate::transcript::{speaker_of, stamp, unstamp};

/// One thing the model found, with where the transcript says it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Point {
    pub text: String,
    /// `03:12`, from the line it was found on. None for a transcript without times.
    pub at: Option<String>,
    /// The line of the transcript it was found on.
    pub quote: String,
    pub owner: Option<String>,
    /// The day, counted from the words of that line.
    pub due: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Section {
    pub title: String,
    pub points: Vec<Point>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Minutes {
    pub summary: Vec<Point>,
    pub sections: Vec<Section>,
    pub decisions: Vec<Point>,
    pub actions: Vec<Point>,
    pub questions: Vec<Point>,
    pub risks: Vec<Point>,
}

/// What waits for the person to look at, kept beside the note.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Draft {
    /// The label of the model that wrote it.
    pub model: String,
    pub template: String,
    pub minutes: Minutes,
    /// Entries left out because the transcript does not say them.
    pub dropped: usize,
    /// Why there are no minutes.
    pub problem: String,
    /// The meeting was longer than what was read.
    pub cut: bool,
}

/// What the person kept on the review sheet, as changed by them.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Reviewed {
    pub summary: Vec<Point>,
    pub sections: Vec<Section>,
    pub decisions: Vec<Point>,
    pub actions: Vec<Point>,
    pub questions: Vec<Point>,
    pub risks: Vec<Point>,
    /// Make tasks of the actions too.
    pub to_tasks: bool,
    /// The version of the note the sheet was made from.
    pub version: Option<String>,
}

/// Cuts a transcript into pieces of at most `size` characters, at the ends of lines where it can.
pub fn pieces(transcript: &str, size: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut piece = String::new();
    let mut length = 0;
    for mut line in transcript.lines().map(str::trim).filter(|l| !l.is_empty()) {
        while !line.is_empty() {
            // A paragraph without line ends is cut at a space.
            let end = match line.char_indices().nth(size) {
                Some((at, _)) => line[..at].rfind(' ').filter(|at| *at > 0).unwrap_or(at),
                None => line.len(),
            };
            let (part, rest) = line.split_at(end);
            let chars = part.chars().count();
            if length > 0 && length + chars + 1 > size {
                out.push(std::mem::take(&mut piece));
                length = 0;
            }
            if length > 0 {
                piece.push('\n');
            }
            piece.push_str(part);
            length += chars + 1;
            line = rest.trim_start();
        }
    }
    if !piece.is_empty() {
        out.push(piece);
    }
    out
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Enough of a word to know it again when its ending changed.
fn stem(word: &str) -> String {
    word.chars().take(5).collect()
}

struct Line {
    at: Option<u64>,
    speaker: Option<String>,
    said: String,
}

struct Transcript {
    lines: Vec<Line>,
    /// Every word said, with the line it is on.
    words: Vec<(String, usize)>,
}

impl Transcript {
    fn of(text: &str) -> Self {
        let mut lines = Vec::new();
        for raw in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let (at, rest) = unstamp(raw).map_or((None, raw), |(at, rest)| (Some(at), rest));
            // A line in brackets is Mercury's own word about the recording.
            if (rest.starts_with('(') && rest.ends_with(')')) || (rest.starts_with('[') && rest.ends_with(']')) {
                continue;
            }
            let (speaker, said) = speaker_of(rest);
            lines.push(Line { at, speaker: speaker.map(String::from), said: said.to_string() });
        }
        let found = lines.iter().enumerate().flat_map(|(n, line)| words(&line.said).into_iter().map(move |w| (w, n)));
        let words = found.collect();
        Self { lines, words }
    }

    /// The first and last line on which these words are said, one after the other.
    fn find(&self, quote: &str) -> Option<(usize, usize)> {
        let wanted = words(quote);
        // Two words can be anywhere. A shorter quote has to be a whole line.
        let whole = |line: &Line| words(&line.said) == wanted;
        if wanted.is_empty() || (wanted.len() < 3 && !self.lines.iter().any(whole)) {
            return None;
        }
        let found = self.words.windows(wanted.len()).find(|w| w.iter().map(|w| &w.0).eq(wanted.iter()))?;
        Some((found.first()?.1, found.last()?.1))
    }

    /// What is said on these lines and two to each side, names included.
    fn around(&self, from: usize, to: usize) -> Vec<String> {
        let lines = &self.lines[from.saturating_sub(2)..(to + 3).min(self.lines.len())];
        lines.iter().flat_map(|l| words(&format!("{} {}", l.speaker.as_deref().unwrap_or(""), l.said))).collect()
    }
}

/// Whether the words of an entry are the words said there: half of those that carry meaning.
fn said_there(text: &str, around: &[String]) -> bool {
    let known: Vec<String> = around.iter().map(|w| stem(w)).collect();
    let all = words(text);
    let long: Vec<&String> = all.iter().filter(|w| w.chars().count() >= 4).collect();
    let found = |w: &&String| known.contains(&stem(w));
    if long.is_empty() {
        return !all.is_empty() && all.iter().all(|w| known.contains(&stem(w)));
    }
    long.iter().filter(|w| found(w)).count() * 2 >= long.len()
}

fn one_line(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = scrub_secrets(&text).redacted_text;
    text.chars().take(300).collect()
}

/// A name, when somebody there is called that.
fn owner_of(asked: &str, transcript: &Transcript, from: usize, to: usize) -> Option<String> {
    let name = one_line(asked);
    let speaker = transcript.lines[from].speaker.clone();
    let nobody = |name: &str| matches!(name, "You" | "Others") || name.starts_with("Speaker ");
    if matches!(name.to_lowercase().as_str(), "i" | "me" | "je" | "moi") {
        return speaker.filter(|name| !nobody(name));
    }
    let around = transcript.around(from, to);
    let parts = words(&name);
    let there = !parts.is_empty() && parts.len() <= 4 && parts.iter().all(|w| around.contains(w));
    let named = there && !nobody(&name) && name.chars().next().is_some_and(char::is_uppercase);
    let ruled = || rules::owner(&transcript.lines[from].said);
    if named { Some(name) } else { ruled() }
}

/// Keeps what the transcript says and counts what it does not. `raw` is one answer of the model.
fn check(entry: &Value, transcript: &Transcript, date: Option<NaiveDate>, dropped: &mut usize) -> Option<Point> {
    let text = one_line(entry["text"].as_str().unwrap_or(""));
    if text.is_empty() {
        return None;
    }
    let found = transcript.find(entry["quote"].as_str().unwrap_or(""));
    let Some((from, to)) = found.filter(|(from, to)| said_there(&text, &transcript.around(*from, *to))) else {
        *dropped += 1;
        return None;
    };
    let quoted: Vec<&str> = transcript.lines[from..=to].iter().map(|l| l.said.as_str()).collect();
    let quoted = quoted.join(" ");
    // The day is counted from the words said, never taken from the model.
    let due = date.and_then(|date| {
        let said = extract_due_hint(&quoted)?;
        NaiveDate::parse_from_str(&said, "%Y-%m-%d").ok().or_else(|| rules::day_of(&said, date))
    });
    let at = transcript.lines[from].at.map(|at| stamp(at as f64).trim_matches(['[', ']']).to_string());
    let line = &transcript.lines[from];
    let quote = line.speaker.as_ref().map_or_else(|| line.said.clone(), |who| format!("{who}: {}", line.said));
    let owner = owner_of(entry["owner"].as_str().unwrap_or(""), transcript, from, to);
    Some(Point { text, at, quote, owner, due: due.map(|day| day.to_string()) })
}

/// One answer of a model, checked against the transcript it was given. None for an answer that is not
/// the JSON that was asked for.
pub fn read(reply: &str, transcript: &str, date: &str) -> Option<(Minutes, usize)> {
    let (from, to) = (reply.find('{')?, reply.rfind('}')?);
    let answer: Value = serde_json::from_str(reply.get(from..=to)?).ok()?;
    let transcript = Transcript::of(transcript);
    let date = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok();
    let mut dropped = 0;
    let mut list = |entries: &Value| -> Vec<Point> {
        let entries = entries.as_array().into_iter().flatten().take(60);
        entries.filter_map(|entry| check(entry, &transcript, date, &mut dropped)).collect()
    };
    let mut minutes = Minutes {
        summary: list(&answer["summary"]),
        decisions: list(&answer["decisions"]),
        actions: list(&answer["actions"]),
        questions: list(&answer["questions"]),
        risks: list(&answer["risks"]),
        sections: vec![],
    };
    for section in answer["sections"].as_array().into_iter().flatten().take(12) {
        let title = one_line(section["title"].as_str().unwrap_or("")).trim_matches('#').trim().to_string();
        let points = list(&section["points"]);
        if !title.is_empty() && !points.is_empty() {
            minutes.sections.push(Section { title, points });
        }
    }
    Some((minutes, dropped))
}

impl Minutes {
    /// Adds what a later piece of the same meeting gave. A thing said twice is kept once.
    pub fn add(&mut self, more: Minutes) {
        let join = |into: &mut Vec<Point>, from: Vec<Point>| {
            for point in from {
                if !into.iter().any(|known| words(&known.text) == words(&point.text)) {
                    into.push(point);
                }
            }
        };
        join(&mut self.summary, more.summary);
        join(&mut self.decisions, more.decisions);
        join(&mut self.actions, more.actions);
        join(&mut self.questions, more.questions);
        join(&mut self.risks, more.risks);
        for section in more.sections {
            match self.sections.iter_mut().find(|known| known.title.eq_ignore_ascii_case(&section.title)) {
                Some(known) => join(&mut known.points, section.points),
                None => self.sections.push(section),
            }
        }
    }
}

/// The line of a note: the words, who does it, by when, and the minute it was said.
fn written(point: &Point, action: bool) -> String {
    let mut line = one_line(&point.text);
    if line.is_empty() {
        return line;
    }
    if action {
        let owner = point.owner.as_deref().map(one_line).filter(|o| !o.is_empty());
        if let Some(owner) = owner.filter(|o| rules::owner(&line).as_deref() != Some(o)) {
            line = format!("{line} (owner: {})", owner.replace([')', '('], ""));
        }
        let due = point.due.as_deref().filter(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok());
        if let Some(due) = due.filter(|d| !line.contains(*d)) {
            line = format!("{line} (due {due})");
        }
    }
    let at = point.at.as_deref().filter(|at| at.chars().all(|c| c.is_ascii_digit() || c == ':') && !at.is_empty());
    match at {
        Some(at) => format!("{line} [{at}]"),
        None => line,
    }
}

/// The title of a task made of an action: the words, without what has a field of its own.
pub(crate) fn task_title(action: &str) -> String {
    let mut title = action.trim();
    if let Some((head, tail)) = title.rsplit_once(" [")
        && tail.strip_suffix(']').is_some_and(|at| at.chars().all(|c| c.is_ascii_digit() || c == ':'))
    {
        title = head;
    }
    for mark in [" (due ", " (owner: "] {
        if let Some((head, tail)) = title.rsplit_once(mark)
            && tail.ends_with(')')
        {
            title = head;
        }
    }
    title.to_string()
}

/// The `## ` sections of a text, and what stands above the first.
fn split_sections(text: &str) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), String::new())];
    for line in text.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            out.push((title.trim().to_string(), String::new()));
        }
        let part = &mut out.last_mut().expect("one").1;
        part.push_str(line);
        part.push('\n');
    }
    out
}

/// The minute at the end of a line of a note.
fn minute(line: &str) -> Option<&str> {
    let (_, tail) = line.rsplit_once(" [")?;
    tail.strip_suffix(']').filter(|at| !at.is_empty() && at.chars().all(|c| c.is_ascii_digit() || c == ':'))
}

/// Whether an action on the note is the accepted one, given as its new line and where it was found.
type Same<'a> = &'a dyn Fn(&str, &str, &Point) -> bool;

/// For each accepted action, the one on the note it is another wording of: the same line, the same
/// words, the same minute, or words that stand in the line it was found on.
fn same_as(known: &[MeetingActionItem], accepted: &[(String, &Point)]) -> Vec<Option<usize>> {
    let named = |text: &str| words(&task_title(text));
    let tests: [Same; 4] = [
        &|old, new, _| old == new,
        &|old, new, _| named(old) == named(new),
        &|old, new, _| minute(old).is_some() && minute(old) == minute(new),
        &|old, _, point| {
            let old = named(old);
            old.len() > 1 && words(&point.quote).windows(old.len()).any(|said| said == old.as_slice())
        },
    ];
    let mut found = vec![None; accepted.len()];
    for test in tests {
        for (at, (new, point)) in accepted.iter().enumerate() {
            if found[at].is_none() {
                found[at] = (0..known.len()).find(|old| !found.contains(&Some(*old)) && test(&known[*old].text, new, point));
            }
        }
    }
    found
}

impl MeetingRecord {
    /// Puts what the person accepted on the note. A part with nothing kept stays as it is. Returns the
    /// actions that have new words now, as they were and as they are, for their tasks.
    pub(crate) fn accept(&mut self, reviewed: &Reviewed, model: &str, template: &str) -> Vec<(String, String)> {
        let mut reworded = Vec::new();
        let lines = |points: &[Point], action| -> Vec<String> { points.iter().map(|p| written(p, action)).filter(|l| !l.is_empty()).collect() };
        let summary = reviewed.summary.iter().map(|p| one_line(&p.text)).filter(|t| !t.is_empty()).collect::<Vec<_>>();
        if !summary.is_empty() {
            self.summary = summary.join(" ");
            self.written_by = Some(model.to_string()).filter(|m| !m.is_empty());
        }
        // A model does not know the agenda, so what was left open is not its to drop.
        let open = self.agenda_questions();
        for (list, points) in [(&mut self.decisions, &reviewed.decisions), (&mut self.risks, &reviewed.risks), (&mut self.questions, &reviewed.questions)] {
            let kept = lines(points, false);
            if !kept.is_empty() {
                *list = kept;
                self.written_by = Some(model.to_string()).filter(|m| !m.is_empty());
            }
        }
        for point in open {
            if !self.questions.iter().any(|q| super::same_words(q, &point)) {
                self.questions.push(point);
            }
        }
        let actions: Vec<(String, &Point)> = reviewed.actions.iter().map(|p| (written(p, true), p)).filter(|a| !a.0.is_empty()).collect();
        if !actions.is_empty() {
            let same = same_as(&self.action_items, &actions);
            // What was ticked stays on the note, once.
            let mut kept: Vec<MeetingActionItem> =
                self.action_items.iter().enumerate().filter(|(at, a)| a.done && !same.contains(&Some(*at))).map(|(_, a)| a.clone()).collect();
            for ((text, _), old) in actions.into_iter().zip(same) {
                let old = old.map(|at| &self.action_items[at]);
                reworded.extend(old.filter(|old| old.text != text).map(|old| (old.text.clone(), text.clone())));
                kept.push(MeetingActionItem::from(ActionEdit { done: old.is_some_and(|old| old.done), text }));
            }
            self.action_items = kept;
            super::dated(&mut self.action_items, &self.date);
            self.written_by = Some(model.to_string()).filter(|m| !m.is_empty());
        }
        let sections: Vec<(String, String)> = reviewed
            .sections
            .iter()
            .filter_map(|section| {
                let title = one_line(&section.title).replace('#', "");
                let points = lines(&section.points, false);
                let taken = super::SECTIONS.contains(&title.trim().to_lowercase().as_str());
                let body = points.iter().map(|p| format!("- {p}\n")).collect::<String>();
                (!title.trim().is_empty() && !taken && !points.is_empty()).then(|| (title.trim().to_string(), format!("## {}\n{body}", title.trim())))
            })
            .collect();
        if !sections.is_empty() {
            // Those written last time are replaced, and a section of the person's own stays.
            let replaced = |name: &str| self.sections.iter().chain(sections.iter().map(|s| &s.0)).any(|t| t.eq_ignore_ascii_case(name));
            let own = split_sections(&self.other).into_iter().filter(|(name, _)| !replaced(name)).map(|(_, text)| text);
            let all: Vec<String> = own.chain(sections.iter().map(|s| s.1.clone())).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
            self.other = all.join("\n\n");
            self.sections = sections.into_iter().map(|s| s.0).collect();
            self.written_by = Some(model.to_string()).filter(|m| !m.is_empty());
        }
        if !template.is_empty() {
            self.template = Some(template.to_string());
        }
        reworded
    }
}

/// Meetings that repeat have the same title, apart from dates and numbers. Empty for one that has no
/// name of its own.
pub fn series(title: &str) -> String {
    let letters = title.to_lowercase();
    let name = letters.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    // What a recording is called when nobody named it.
    if name == "meeting" { String::new() } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = "[00:05] Ada Moreau: We agreed to ship the beta on Monday.\n\
        [00:40] Ben Ito: I will send the release notes by Friday.\n\
        [01:10] Ada Moreau: The risk is that the icons arrive late.";

    fn answer(decisions: &str, actions: &str) -> String {
        format!(r#"Here it is: {{"decisions": {decisions}, "actions": {actions}}}"#)
    }

    #[test]
    fn what_the_transcript_says_is_kept_with_its_minute_and_the_rest_is_dropped() {
        let decisions = r#"[{"text": "Ship the beta on Monday", "quote": "agreed to ship the beta on Monday"},
            {"text": "Hire two more engineers", "quote": "we will hire two engineers"},
            {"text": "Cancel the whole project tomorrow", "quote": "I will send the release notes"}]"#;
        let actions = r#"[{"text": "Send the release notes", "owner": "I", "due": "2030-01-01", "quote": "send the release notes by Friday"}]"#;
        let (minutes, dropped) = read(&answer(decisions, actions), SAID, "2026-12-21").unwrap();
        assert_eq!(dropped, 2, "{minutes:?}");
        assert_eq!(minutes.decisions.len(), 1);
        assert_eq!(minutes.decisions[0].at.as_deref(), Some("00:05"));
        let action = &minutes.actions[0];
        assert_eq!((action.owner.as_deref(), action.due.as_deref(), action.at.as_deref()), (Some("Ben Ito"), Some("2026-12-25"), Some("00:40")));
        assert!(read("I could not do it.", SAID, "2026-12-21").is_none());
    }

    #[test]
    fn a_long_transcript_is_cut_at_lines_and_nothing_is_lost() {
        let long = ["one two three four"; 10].join("\n") + "\n" + &"word ".repeat(30);
        let cut = pieces(&long, 60);
        assert!(cut.len() > 3 && cut.iter().all(|p| p.chars().count() <= 60), "{cut:?}");
        assert_eq!(words(&cut.join(" ")), words(&long));
    }

    #[test]
    fn a_task_is_named_without_what_has_its_own_field() {
        assert_eq!(task_title("Send the notes (owner: Ben Ito) (due 2026-12-25) [00:40]"), "Send the notes");
        assert_eq!(task_title("Look at the plan [draft]"), "Look at the plan [draft]");
        assert_eq!(series("Weekly sync 2026-12-21 #4"), series("Weekly Sync 2027-01-04 #6"));
    }
}
