//! Strict input checks for local financial snapshots. Nothing is executed as a spreadsheet.
//! Money is an integer count of ten-thousandths, never a floating point number.

use std::collections::HashSet;
use std::ops::{Add, Sub};
use std::sync::LazyLock;

use chrono::{Datelike, Local, NaiveDate, Utc};
use chrono_tz::Tz;
use regex::Regex;

use crate::{Ctx, Entry, Result, settings, valid};

const FIELD_LIMIT: usize = 131_072;

/// A decimal with up to four places. It remembers how many places the input showed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Amount {
    units: i128,
    places: u32,
}

static AMOUNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([0-9]{1,12})(?:\.([0-9]{1,4}))?$").expect("amount"));

impl Amount {
    /// A nonnegative amount as written in a file, or `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let found = AMOUNT.captures(text)?;
        let fraction = found.get(2).map_or("", |part| part.as_str());
        let units = format!("{}{fraction:0<4}", &found[1]).parse().ok()?;
        Some(Self { units, places: fraction.len() as u32 })
    }

    pub fn is_zero(self) -> bool {
        self.units == 0
    }

    pub fn is_positive(self) -> bool {
        self.units > 0
    }

    pub fn units(self) -> i128 {
        self.units
    }

    pub fn abs(self) -> Self {
        Self { units: self.units.abs(), ..self }
    }

    /// The same value times a small whole number.
    pub fn times(self, factor: i128) -> Self {
        Self { units: self.units * factor, ..self }
    }

    fn shown(self, places: u32) -> String {
        let sign = if self.units < 0 { "-" } else { "" };
        let whole = self.units.unsigned_abs();
        let fraction = format!("{:04}", whole % 10_000);
        let dot = if places == 0 { "" } else { "." };
        format!("{sign}{}{dot}{}", whole / 10_000, &fraction[..places as usize])
    }

    /// Exactly the places the inputs had.
    pub fn text(self) -> String {
        self.shown(self.places)
    }

    /// Keeps input precision through four places and shows at least two.
    pub fn money(self) -> String {
        self.shown(self.places.max(2))
    }
}

impl Add for Amount {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self { units: self.units + other.units, places: self.places.max(other.places) }
    }
}

impl Sub for Amount {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self { units: self.units - other.units, places: self.places.max(other.places) }
    }
}

/// Today where the person is.
pub fn today(ctx: &Ctx) -> Result<NaiveDate> {
    let prefs = settings::personal(ctx)?;
    let zone = prefs.get("zone").and_then(|zone| zone.as_str()).unwrap_or("Automatic");
    let now = Utc::now();
    Ok(zone.parse::<Tz>().map_or_else(
        |_| now.with_timezone(&Local).date_naive(),
        |zone| now.with_timezone(&zone).date_naive(),
    ))
}

/// Exactly `YYYY-MM-DD`, or `None`.
pub fn iso_date(text: &str) -> Option<NaiveDate> {
    let shape = text.len() == 10
        && text.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    let date = shape.then(|| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()).flatten()?;
    (date.year() > 0).then_some(date)
}

pub fn calendar_day(text: &str, message: &str) -> Result<NaiveDate> {
    let date = iso_date(text).filter(|date| (1900..=9998).contains(&date.year()));
    date.ok_or_else(|| crate::Error::new(422, message))
}

/// Visible on one line: no control, separator, bidirectional or other invisible characters.
pub(crate) fn printable(text: &str) -> bool {
    text.chars().all(|c| {
        c == ' '
            || !(c.is_control()
                || c.is_whitespace()
                || matches!(c, '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}'
                    | '\u{890}' | '\u{891}' | '\u{8e2}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}'
                    | '\u{e000}'..='\u{f8ff}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}'
                    | '\u{e0000}'..='\u{e007f}' | '\u{f0000}'..='\u{10ffff}'))
    })
}

/// A CSV the person cannot be shown as complete text.
#[derive(Debug, PartialEq)]
pub struct Malformed;

/// Records of a comma separated file, read as strictly as the reference reads them: a closed quote
/// must be followed by a comma or a line end, and a quote left open is refused.
pub struct Csv<'a> {
    rest: std::iter::Peekable<std::str::Chars<'a>>,
    /// Lines read so far. It names the line a record ended on.
    pub line: usize,
}

impl<'a> Csv<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { rest: text.strip_prefix('\u{feff}').unwrap_or(text).chars().peekable(), line: 0 }
    }

    /// Consumes the second half of a `\r\n` pair and counts the line.
    fn newline(&mut self, c: char) {
        if c == '\r' && self.rest.peek() == Some(&'\n') {
            self.rest.next();
        }
        self.line += 1;
    }

    /// The next record, empty for a blank line. `None` at the end of the file.
    pub fn record(&mut self) -> std::result::Result<Option<Vec<String>>, Malformed> {
        let Some(&first) = self.rest.peek() else { return Ok(None) };
        if matches!(first, '\r' | '\n') {
            self.rest.next();
            self.newline(first);
            return Ok(Some(vec![]));
        }
        let (mut fields, mut field, mut length) = (vec![], String::new(), 0);
        let (mut quoted, mut start) = (false, true);
        loop {
            let Some(c) = self.rest.next() else {
                if quoted {
                    return Err(Malformed);
                }
                self.line += 1;
                fields.push(field);
                return Ok(Some(fields));
            };
            let mut keep = |c: char, field: &mut String| {
                length += 1;
                field.push(c);
                if length > FIELD_LIMIT { Err(Malformed) } else { Ok(()) }
            };
            if quoted {
                if c == '"' {
                    match self.rest.peek() {
                        Some('"') => {
                            self.rest.next();
                            keep('"', &mut field)?;
                        }
                        None | Some(',' | '\r' | '\n') => quoted = false,
                        Some(_) => return Err(Malformed),
                    }
                } else {
                    // A line break inside quotes is part of the value.
                    if c == '\n' || (c == '\r' && self.rest.peek() != Some(&'\n')) {
                        self.line += 1;
                    }
                    keep(c, &mut field)?;
                }
                continue;
            }
            match c {
                '"' if start => quoted = true,
                ',' => {
                    fields.push(std::mem::take(&mut field));
                    length = 0;
                    start = true;
                    continue;
                }
                '\r' | '\n' => {
                    self.newline(c);
                    fields.push(field);
                    return Ok(Some(fields));
                }
                _ => keep(c, &mut field)?,
            }
            start = false;
        }
    }
}

/// One checked entry of a snapshot.
#[derive(Clone, Debug)]
pub struct Row {
    columns: Vec<(String, String)>,
    pub amount: Amount,
    pub currency: String,
    pub status: String,
    /// The line of the file.
    pub line: usize,
}

impl Row {
    pub fn text(&self, column: &str) -> &str {
        self.columns.iter().find(|(name, _)| name == column).map_or("", |(_, value)| value)
    }
}

static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$").expect("id"));

/// Every row of the one attached CSV with exactly the columns `fields`, checked in file order and
/// handed to `each`. `id`, `amount`, `currency` and `status` are among the columns.
pub fn records(files: &[Entry], fields: &str, limit: usize, mut each: impl FnMut(Row) -> Result<()>) -> Result<()> {
    valid(!files.is_empty(), &format!("Stripe is disconnected. Attach a CSV with the columns {fields}."))?;
    let complete = files.len() == 1 && files[0].text("name").to_lowercase().ends_with(".csv") && !files[0].has("notice");
    valid(complete, "Attach one complete CSV without truncation.")?;
    let mut reader = Csv::new(files[0].text("text"));
    let broken = |line: usize| {
        crate::Error::new(422, format!("Check the CSV quoting and field lengths around row {line}."))
    };
    let header = reader.record().map_err(|_| broken(reader.line + 1))?.unwrap_or_default();
    let header: Vec<String> = header.iter().map(|key| key.trim().to_lowercase()).collect();
    let mut found: Vec<&str> = header.iter().map(String::as_str).collect();
    let mut wanted: Vec<&str> = fields.split(',').collect();
    found.sort_unstable();
    wanted.sort_unstable();
    valid(found == wanted, &format!("Use these CSV columns once each: {fields}."))?;
    let mut seen = HashSet::new();
    while let Some(values) = reader.record().map_err(|_| broken(reader.line + 1))? {
        if values.is_empty() {
            continue;
        }
        let line = reader.line;
        valid(values.len() == header.len(), &format!("Check the column count on row {line}."))?;
        let columns = header.iter().cloned().zip(values.iter().map(|value| value.trim().to_string())).collect();
        let mut row = Row { columns, amount: Amount::default(), currency: String::new(), status: String::new(), line };
        let id = row.text("id");
        valid(ID.is_match(id), &format!("Use a short ID of letters, numbers, dots, dashes or underscores on row {line}."))?;
        valid(seen.insert(id.to_lowercase()), &format!("Repeated ID on row {line}. Use a single snapshot."))?;
        valid(seen.len() <= limit, &format!("Use at most {limit} entries."))?;
        let plain = row.columns.iter().all(|(_, v)| printable(v) && v.chars().count() <= 120 && !v.contains('`'));
        valid(plain, &format!("Use short, single-line values on row {line}."))?;
        let currency = row.text("currency");
        let three = currency.len() == 3 && currency.bytes().all(|b| b.is_ascii_alphabetic());
        valid(three, &format!("Use a three-letter currency on row {line}."))?;
        row.currency = currency.to_ascii_uppercase();
        row.status = row.text("status").to_lowercase();
        let amount = Amount::parse(row.text("amount"));
        row.amount = amount.ok_or_else(|| {
            let why = format!("Use a nonnegative amount with up to four decimal places on row {line}.");
            crate::Error::new(422, why)
        })?;
        each(row)?;
    }
    valid(!seen.is_empty(), "The CSV has no entries.")
}
