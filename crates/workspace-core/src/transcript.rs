//! What was said and when. Readers for the transcripts other tools write, the `[03:12] Name: text`
//! lines of a meeting note, and the file beside the note, `.rain/meetings/<id>.jsonl`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Where the file beside a meeting note is, relative to the vault.
pub(crate) const FOLDER: &str = ".rain/meetings";

/// The file beside the note of the meeting `id`. None for an id that could name another place.
pub(crate) fn file_of(id: &str) -> Option<String> {
    let plain = !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-');
    plain.then(|| format!("{FOLDER}/{id}.jsonl"))
}

/// One thing that was said. Times are seconds from the start.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Said {
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub speaker: Option<String>,
    pub text: String,
}

/// What a transcript of another tool holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    /// `vtt` or `import`.
    pub source: &'static str,
    /// People the file lists without their saying anything.
    pub attendees: Vec<String>,
    pub lines: Vec<Said>,
}

/// `3:12`, `00:03:12.500` or `0:0:3,120` as seconds.
fn seconds(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let mut total = 0.0;
    for (at, part) in parts.iter().enumerate() {
        let part = if at + 1 == parts.len() { part.replace(',', ".") } else { part.to_string() };
        let digits = part.split('.').next().unwrap_or_default();
        if digits.is_empty() || digits.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            return None;
        }
        total = total * 60.0 + part.parse::<f64>().ok()?;
    }
    Some(total)
}

/// `[03:12]` or `[1:03:12]`.
pub fn stamp(seconds: f64) -> String {
    let all = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    if hours > 0 { format!("[{hours}:{minutes:02}:{seconds:02}]") } else { format!("[{minutes:02}:{seconds:02}]") }
}

/// The minute of the line in which character `at` of `text` stands, or of the line before it that
/// last gave one in the same paragraph.
pub fn minute_at(text: &str, at: usize) -> Option<String> {
    let byte = text.char_indices().nth(at).map_or(text.len(), |(byte, _)| byte);
    let to = text[byte..].find('\n').map_or(text.len(), |end| byte + end);
    let above = text[..to].lines().rev().take_while(|line| !line.trim().is_empty());
    let (seconds, _) = above.into_iter().find_map(unstamp)?;
    Some(stamp(seconds as f64).trim_matches(['[', ']']).to_string())
}

/// The time a line of a note starts with, and what follows it.
pub fn unstamp(line: &str) -> Option<(u64, &str)> {
    let (time, rest) = line.strip_prefix('[')?.split_once(']')?;
    if time.contains(['.', ',']) {
        return None;
    }
    Some((seconds(time)? as u64, rest.trim_start()))
}

/// Words that start a line without naming a person.
const NOT_NAMES: &[&str] = &[
    "attendees", "participants", "présents", "decision", "décision", "agreed", "approved", "action", "todo", "next step",
    "à faire", "risk", "risque", "blocker", "blocage", "question", "open question", "account", "client", "customer", "deal",
    "playbook", "policy", "skill", "note", "http", "https",
];

/// Whether this reads as the name of a person.
pub(crate) fn is_name(text: &str) -> bool {
    let text = text.trim();
    (2..=40).contains(&text.chars().count())
        && text.chars().next().is_some_and(char::is_uppercase)
        && text.split_whitespace().count() <= 4
        && !text.ends_with(['.', '!', '?', ','])
        && !text.contains(['[', ']', '<', '>', '/'])
        && !NOT_NAMES.contains(&text.to_lowercase().as_str())
}

/// `Name: text` in two, when the line begins with a name.
pub(crate) fn speaker_of(line: &str) -> (Option<&str>, &str) {
    match line.split_once(": ") {
        Some((name, text)) if is_name(name) => (Some(name.trim()), text.trim()),
        _ => (None, line),
    }
}

/// The lines of a note.
pub fn write(lines: &[Said]) -> String {
    let line = |said: &Said| {
        let mut out = said.start.map(|at| format!("{} ", stamp(at))).unwrap_or_default();
        if let Some(who) = &said.speaker {
            out.push_str(who);
            out.push_str(": ");
        }
        out.push_str(&said.text.split_whitespace().collect::<Vec<_>>().join(" "));
        out
    };
    lines.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// Takes the tags of a cue out, and tells who a voice tag names.
fn untag(text: &str) -> (Option<String>, String) {
    let (mut who, mut out, mut rest) = (None, String::new(), text);
    while let Some(open) = rest.find('<') {
        let Some(close) = rest[open..].find('>').map(|at| at + open) else { break };
        out.push_str(&rest[..open]);
        let tag = &rest[open + 1..close];
        // `<v.loud John Smith>` names who speaks.
        if tag == "v" || tag.starts_with("v ") || tag.starts_with("v.") {
            who = who.or_else(|| tag.split_once(' ').map(|(_, name)| name.trim().to_string()).filter(|n| !n.is_empty()));
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    let out = out.replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").replace("&amp;", "&");
    (who, out.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The two times of `00:00:01.000 --> 00:00:04.000 align:start`. Every tool writes parts of a
/// second, a person who types "10:00 --> 11:00" does not.
fn timing(line: &str) -> Option<(f64, f64)> {
    let (from, to) = line.split_once("-->")?;
    let time = |text: &str| text.contains(['.', ',']).then(|| seconds(text)).flatten();
    Some((time(from)?, time(to.split_whitespace().next()?)?))
}

/// WebVTT, SRT and the older Teams text, which all give each stretch a line with two times.
fn cues(lines: &[&str]) -> Option<Vec<Said>> {
    let number = |line: &str| !line.is_empty() && line.bytes().all(|b| b.is_ascii_digit());
    let web = lines.first().is_some_and(|l| l.starts_with("WEBVTT"));
    // Without cue numbers or a header, a name has a line of its own under the times.
    let named_below = !web && !lines.iter().any(|l| number(l));
    let mut out = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let Some((start, end)) = timing(lines[at]) else {
            // Only WebVTT has other things between its cues. Elsewhere they are somebody's words,
            // and the text is kept as it is.
            let cue_number = number(lines[at]) && lines.get(at + 1).is_some_and(|next| timing(next).is_some());
            if !web && !lines[at].is_empty() && !cue_number {
                return None;
            }
            at += 1;
            continue;
        };
        at += 1;
        let mut text = Vec::new();
        while at < lines.len() && !lines[at].is_empty() && timing(lines[at]).is_none() {
            // The number of the next cue, when no empty line came before it.
            if !(number(lines[at]) && lines.get(at + 1).is_some_and(|next| timing(next).is_some())) {
                text.push(lines[at]);
            }
            at += 1;
        }
        let mut speaker = None;
        if named_below && text.len() > 1 && is_name(text[0]) {
            speaker = Some(text.remove(0).to_string());
        }
        let (voice, text) = untag(&text.join(" "));
        let (named, said) = speaker_of(&text);
        let speaker = speaker.or(voice).or_else(|| named.map(String::from));
        let said = if named.is_some() && speaker.as_deref() == named { said } else { &text };
        if !said.is_empty() {
            out.push(Said { start: Some(start), end: Some(end), speaker, text: said.to_string() });
        }
    }
    (!out.is_empty()).then_some(out)
}

/// `[Jane Doe] 00:00:05` as Zoom writes it, or `Jane Doe   0:05` as Teams does, above the words.
fn heading(line: &str) -> Option<(&str, f64)> {
    let (name, time) = line.rsplit_once([' ', '\t'])?;
    // Both tools set the time well apart from the name, or the name in brackets. "Lunch 12:00" is neither.
    if !name.ends_with([' ', '\t', ']']) && !line[name.len()..].starts_with('\t') {
        return None;
    }
    let name = name.trim();
    let name = name.strip_prefix('[').and_then(|n| n.strip_suffix(']')).unwrap_or(name);
    // "Lunch at" is no name: every word of one starts with a capital, save the small ones.
    let small = ["de", "da", "del", "der", "di", "la", "le", "van", "von"];
    let proper = name.split_whitespace().all(|w| !w.starts_with(char::is_lowercase) || small.contains(&w));
    Some((name, seconds(time)?)).filter(|(name, _)| proper && is_name(name))
}

fn headed(lines: &[&str]) -> Option<Vec<Said>> {
    let mut out: Vec<Said> = Vec::new();
    for line in lines.iter().filter(|l| !l.is_empty()) {
        if let Some((name, at)) = heading(line) {
            out.push(Said { start: Some(at), end: Some(at), speaker: Some(name.to_string()), text: String::new() });
        } else if let Some(said) = out.last_mut().filter(|said| said.start.is_some()) {
            said.text = format!("{} {line}", said.text).trim().to_string();
        } else {
            // What stands above the first speaker stays, without a time.
            out.push(Said { text: line.to_string(), ..Said::default() });
        }
    }
    // One line that happens to end in a time is not a transcript, and neither is a list of times.
    if out.iter().filter(|said| said.start.is_some()).count() < 2 || out.iter().any(|said| said.text.is_empty()) {
        return None;
    }
    // The time of day, not the time into the meeting.
    let first = out.iter().find_map(|said| said.start).unwrap_or_default();
    if first >= 4.0 * 3600.0 {
        for said in &mut out {
            said.start = said.start.map(|at| (at - first).max(0.0));
            said.end = said.start;
        }
    }
    Some(out)
}

/// Google Meet: a time on a line of its own, then `Name: words` lines.
fn timed_blocks(lines: &[&str]) -> Option<Read> {
    let lone = |line: &str| (line.matches(':').count() == 2 && !line.contains(' ')).then(|| seconds(line)).flatten();
    let first = lines.iter().position(|l| lone(l).is_some())?;
    // Only under the heading Meet writes: a title, "Attendees", their names and "Transcript".
    let header: Vec<&str> = lines[..first].iter().copied().filter(|l| !l.is_empty()).collect();
    let listed = header.iter().position(|l| l.eq_ignore_ascii_case("Attendees")).filter(|at| *at <= 1)?;
    let (last, names) = header[listed + 1..].split_last()?;
    if !last.eq_ignore_ascii_case("Transcript") {
        return None;
    }
    let names = names.iter().flat_map(|l| l.split(',')).map(str::trim).filter(|n| is_name(n));
    let attendees = names.map(String::from).collect();
    let (mut out, mut at) = (Vec::new(), None);
    let mut named = 0;
    for line in lines[first..].iter().filter(|l| !l.is_empty()) {
        if let Some(time) = lone(line) {
            at = Some(time);
            continue;
        }
        // The closing line is left out. What follows it stays, without a time.
        let ended = line.strip_prefix("Meeting ended after ").or_else(|| line.strip_prefix("Transcription ended after "));
        if ended.and_then(|rest| rest.split_whitespace().next()).and_then(seconds).is_some() {
            at = None;
            continue;
        }
        let (speaker, text) = speaker_of(line);
        named += usize::from(speaker.is_some());
        out.push(Said { start: at, end: at, speaker: speaker.map(String::from), text: text.to_string() });
    }
    (named > 0).then_some(Read { source: "import", attendees, lines: out })
}

/// Reads a transcript another tool wrote. None for anything else, which is kept as it is.
pub fn read(text: &str) -> Option<Read> {
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().map(str::trim).collect();
    let web = lines.first().is_some_and(|l| l.starts_with("WEBVTT"));
    let read = |source, lines| Read { source, attendees: vec![], lines };
    if let Some(lines) = cues(&lines) {
        return Some(read(if web { "vtt" } else { "import" }, lines));
    }
    // A note's own lines are not another tool's.
    if lines.iter().any(|l| unstamp(l).is_some()) {
        return None;
    }
    headed(&lines).map(|lines| read("import", lines)).or_else(|| timed_blocks(&lines))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Meta {
    /// `mic`, `import`, `vtt` or `call`.
    pub source: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub language: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent_at: Option<String>,
    /// Minutes a model wrote that the person has not looked at yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<crate::meetings::minutes::Draft>,
    /// From the id in a line to the name shown.
    #[serde(default)]
    pub speakers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub start: f64,
    pub end: f64,
    /// Empty when nobody is named.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub speaker: String,
    pub text: String,
}

#[derive(Serialize, Deserialize)]
struct First {
    meta: Meta,
}

/// The file beside a meeting note.
#[derive(Debug, Clone, Default)]
pub struct Spoken {
    pub meta: Meta,
    pub lines: Vec<Line>,
}

impl Spoken {
    fn id_of(&mut self, name: &str) -> String {
        if let Some((id, _)) = self.meta.speakers.iter().find(|(_, known)| *known == name) {
            return id.clone();
        }
        let id = (1..).map(|n| format!("s{n}")).find(|id| !self.meta.speakers.contains_key(id)).expect("a free id");
        self.meta.speakers.insert(id.clone(), name.to_string());
        id
    }

    /// What a transcript of another tool says, with the exact start and end it gives each line.
    pub(crate) fn of(text: &str) -> Self {
        let mut spoken = Self { meta: Meta { source: "import".into(), ..Default::default() }, lines: vec![] };
        if let Some(read) = read(text) {
            spoken.meta.source = read.source.into();
            for said in read.lines {
                let speaker = said.speaker.map(|name| spoken.id_of(&name)).unwrap_or_default();
                let start = said.start.unwrap_or_default();
                spoken.lines.push(Line { start, end: said.end.unwrap_or(start), speaker, text: said.text });
            }
        }
        spoken
    }

    /// Makes the lines those of the note's transcript. A line that keeps its time keeps the exact
    /// start and end it had.
    pub(crate) fn follow(&mut self, transcript: &str) {
        let mut before = std::mem::take(&mut self.lines);
        for line in transcript.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let Some((at, rest)) = unstamp(line) else {
                match self.lines.last_mut() {
                    Some(last) => last.text = format!("{} {line}", last.text),
                    None => self.lines.push(Line { start: 0.0, end: 0.0, speaker: String::new(), text: line.into() }),
                }
                continue;
            };
            let known = self.meta.speakers.values().find(|name| rest.strip_prefix(name.as_str()).is_some_and(|r| r.starts_with(": ")));
            let (name, text) = match known {
                Some(name) => (Some(name.clone()), rest[name.len() + 2..].trim()),
                None => {
                    let (name, text) = speaker_of(rest);
                    (name.map(String::from), text)
                }
            };
            let speaker = name.map(|name| self.id_of(&name)).unwrap_or_default();
            let same = |old: &Line| old.start as u64 == at;
            let found = before.iter().position(|old| same(old) && old.speaker == speaker).or_else(|| before.iter().position(same));
            let (start, end) = found.map(|i| before.remove(i)).map_or((at as f64, at as f64), |old| (old.start, old.end));
            self.lines.push(Line { start, end, speaker, text: text.to_string() });
        }
        // A transcript without times names nobody line by line, so no name of before is kept.
        if !Self::timed(transcript) {
            self.meta.speakers.clear();
        }
    }

    /// Whether any line of a transcript says when it was said.
    pub(crate) fn timed(transcript: &str) -> bool {
        transcript.lines().any(|line| unstamp(line.trim()).is_some())
    }

    pub fn render(&self) -> String {
        let first = serde_json::to_string(&First { meta: self.meta.clone() });
        let lines = self.lines.iter().map(serde_json::to_string);
        std::iter::once(first).chain(lines).filter_map(Result::ok).map(|line| line + "\n").collect()
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let meta = serde_json::from_str::<First>(lines.next()?).ok()?.meta;
        Some(Self { meta, lines: lines.filter_map(|line| serde_json::from_str(line).ok()).collect() })
    }
}
