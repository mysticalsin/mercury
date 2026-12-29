//! Reads the events of an `.ics` calendar file: when, where and who.

/// The most events taken from one file.
pub const MOST_EVENTS: usize = 500;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Event {
    pub uid: String,
    pub title: String,
    /// `2026-01-05` or `2026-01-05 14:30`, with the zone the file names.
    pub start: String,
    pub end: String,
    pub place: String,
    pub about: String,
    pub organizer: String,
    pub people: Vec<String>,
    pub repeats: bool,
    pub cancelled: bool,
}

impl Event {
    /// The same for the same event, also when the file is saved twice.
    pub fn key(&self) -> String {
        if self.uid.is_empty() {
            crate::embed::sha256_hex(format!("{}\n{}\n{}", self.title, self.start, self.end).as_bytes())[..32].to_string()
        } else {
            self.uid.clone()
        }
    }

    pub fn text(&self) -> String {
        let line = |label: &str, value: &str| if value.is_empty() { String::new() } else { format!("{label}: {value}\n") };
        let mut out = [
            line("Starts", &self.start),
            line("Ends", &self.end),
            line("Where", &self.place),
            line("Organized by", &self.organizer),
            line("People", &self.people.join(", ")),
        ]
        .concat();
        if self.repeats {
            out += "Repeats: yes. The date above is the first one.\n";
        }
        if self.cancelled {
            out += "Cancelled.\n";
        }
        if !self.about.is_empty() {
            out += &format!("\n{}\n", self.about);
        }
        out
    }
}

fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out.trim().to_string()
}

/// `20260105T143000Z`, `20260105T143000` with a zone, or `20260105`.
fn moment(value: &str, parameters: &str) -> String {
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    if digits.len() < 8 {
        return String::new();
    }
    let mut out = format!("{}-{}-{}", &digits[..4], &digits[4..6], &digits[6..8]);
    if value.contains('T') && digits.len() >= 12 {
        out += &format!(" {}:{}", &digits[8..10], &digits[10..12]);
        if value.ends_with('Z') {
            out += " UTC";
        } else if let Some(zone) = parameters.split(';').find_map(|p| p.strip_prefix("TZID=")) {
            out += &format!(" {}", zone.trim_matches('"'));
        }
    }
    out
}

/// A name and address from an `ORGANIZER` or `ATTENDEE` line.
fn person(parameters: &str, value: &str) -> String {
    let name = parameters.split(';').find_map(|p| p.strip_prefix("CN=")).map(|n| n.trim_matches('"').to_string()).unwrap_or_default();
    let address = value.strip_prefix("mailto:").or_else(|| value.strip_prefix("MAILTO:")).unwrap_or("");
    match (name.is_empty() || name == address, address.is_empty()) {
        (true, false) => address.to_string(),
        (false, false) => format!("{name} <{address}>"),
        _ => name,
    }
}

pub fn events(text: &str) -> Vec<Event> {
    // A long line goes on in the next one, which starts with a space.
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        match (line.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(more), Some(last)) => last.push_str(more),
            _ => lines.push(line.to_string()),
        }
    }
    let mut out = Vec::new();
    let mut current: Option<Event> = None;
    // Alarms inside an event have their own lines.
    let mut inner = 0usize;
    for line in lines {
        let line = line.trim_end();
        if line.eq_ignore_ascii_case("BEGIN:VEVENT") {
            current = Some(Event::default());
            inner = 0;
            continue;
        }
        let Some(event) = current.as_mut() else { continue };
        if line.eq_ignore_ascii_case("END:VEVENT") {
            let event = current.take().expect("an open event");
            if (!event.title.is_empty() || !event.start.is_empty()) && out.len() < MOST_EVENTS {
                out.push(event);
            }
            continue;
        }
        if line.starts_with("BEGIN:") {
            inner += 1;
        } else if line.starts_with("END:") {
            inner = inner.saturating_sub(1);
        }
        if inner > 0 {
            continue;
        }
        // The value starts at the first colon outside quotes.
        let mut quoted = false;
        let Some(colon) = line.char_indices().find(|&(_, c)| {
            quoted ^= c == '"';
            c == ':' && !quoted
        }) else {
            continue;
        };
        let (name, value) = (&line[..colon.0], &line[colon.0 + 1..]);
        let (name, parameters) = name.split_once(';').unwrap_or((name, ""));
        match name.to_ascii_uppercase().as_str() {
            "UID" => event.uid = value.trim().to_string(),
            "SUMMARY" => event.title = unescape(value).replace('\n', " "),
            "LOCATION" => event.place = unescape(value).replace('\n', ", "),
            "DESCRIPTION" => event.about = unescape(value),
            "DTSTART" => event.start = moment(value, parameters),
            "DTEND" => event.end = moment(value, parameters),
            "ORGANIZER" => event.organizer = person(parameters, value),
            "ATTENDEE" => event.people.push(person(parameters, value)),
            "RRULE" => event.repeats = true,
            "STATUS" => event.cancelled = value.eq_ignore_ascii_case("CANCELLED"),
            // One changed date of a repeating event is an event of its own.
            "RECURRENCE-ID" => event.uid = format!("{}#{}", event.uid, value.trim()),
            _ => {}
        }
    }
    out
}
