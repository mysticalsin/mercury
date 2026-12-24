//! Mail, Calendar, Contacts, Safari and an Apple Health export. Databases are read from a private
//! copy and files are only ever opened for reading.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek};
use std::path::{Path, PathBuf};

use super::databases::{Columns, Whole, apple_time, iso, one_line, snapshot};
use super::plist::{self, Value};
use rusqlite::Connection;

use super::{CalendarEvent, ConnectorError, ErrorKind, Found, Result, Source, Text};
use crate::files::{Problem, Stamp};
use crate::format::safe_filename;

const MOST_BODY: usize = 200_000;
const MOST_MESSAGE: u64 = 25 * 1024 * 1024;
/// Enough of a message for its headers.
const HEAD: u64 = 16 * 1024;

pub(super) fn handles(id: &str) -> bool {
    matches!(id, "apple_mail" | "apple_calendar" | "contacts" | "safari" | "apple_health")
}

pub(super) fn open(id: &str, name: &str, path: &Path) -> Result<Box<dyn Source>> {
    let database = id != "apple_health";
    // A folder without permission looks like a missing file. Asking for it gives the real reason.
    fs::metadata(path).map_err(|e| ConnectorError::opening(name, path, &e, database))?;
    Ok(match id {
        "apple_mail" => {
            fs::read_dir(path).map_err(|e| ConnectorError::opening(name, path, &e, true))?;
            Box::new(Mailbox { root: path.to_path_buf(), known: BTreeMap::new() })
        }
        "apple_calendar" => Box::new(Whole(calendar(name, path)?)),
        "contacts" => Box::new(Whole(contacts(name, path)?)),
        "safari" => Box::new(Whole(safari(name, path)?)),
        _ => Box::new(Whole(health(name, path)?)),
    })
}

// ---- Mail ----

struct Mailbox {
    root: PathBuf,
    /// Where each message is and which mailbox it is in.
    known: BTreeMap<String, (PathBuf, String)>,
}

/// The message in an `.emlx` file: a line with its length, the message, then Apple's own notes.
fn message(data: &[u8]) -> Option<&[u8]> {
    let end = data.iter().position(|b| *b == b'\n')?;
    let length: usize = std::str::from_utf8(&data[..end]).ok()?.trim().parse().ok()?;
    let rest = &data[end + 1..];
    Some(&rest[..length.min(rest.len())])
}

fn head(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut data = Vec::new();
    fs::File::open(path)?.take(HEAD).read_to_end(&mut data)?;
    Ok(data)
}

/// What junk, trash, drafts and unsent mail are called, without accents: in English, French,
/// Spanish, Portuguese, German, Italian and Dutch.
const UNWANTED: &[&str] = &[
    "junk", "spam", "trash", "deleted", "drafts", "outbox", //
    "indesirable", "pourriel", "corbeille", "brouillon", "supprime", "boite d'envoi",
    "no deseado", "papelera", "borrador", "eliminad", "bandeja de salida",
    "lixo", "lixeira", "rascunho", "excluid", "caixa de saida",
    "unerwunscht", "werbung", "papierkorb", "entwurf", "entwurfe", "geloscht", "postausgang",
    "indesiderata", "cestino", "bozze", "eliminat", "posta in uscita",
    "ongewenst", "prullenmand", "concepten", "verwijderd", "postvak uit",
];

/// Mailboxes a second brain has no use for.
fn unwanted(mailbox: &str) -> bool {
    // The disk may give an accented letter as one sign or as the letter and its accent.
    let name: String = mailbox
        .to_lowercase()
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            '’' => '\'',
            other => other,
        })
        .collect();
    UNWANTED.iter().any(|word| name.contains(word))
}

impl Source for Mailbox {
    fn items(&mut self) -> Result<Found> {
        let mut out = Found::default();
        let mut folders = vec![(self.root.clone(), String::new(), 0)];
        while let Some((folder, mailbox, depth)) = folders.pop() {
            let entries = match fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) => {
                    // What could not be looked at is never taken for deleted.
                    out.problems.push(Problem { path: String::new(), reason: format!("{} could not be read: {error}", folder.display()) });
                    continue;
                }
            };
            for entry in entries.flatten() {
                let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
                let Ok(kind) = entry.file_type() else { continue };
                if kind.is_dir() && depth < 14 {
                    let mailbox = match name.strip_suffix(".mbox") {
                        Some(box_name) if unwanted(box_name) => continue,
                        Some(box_name) => box_name.to_string(),
                        None => mailbox.clone(),
                    };
                    folders.push((path, mailbox, depth + 1));
                } else if kind.is_file() && name.ends_with(".emlx") {
                    let data = match head(&path) {
                        Ok(data) => data,
                        Err(error) => {
                            out.problems.push(Problem { path: String::new(), reason: format!("{} could not be read: {error}", path.display()) });
                            continue;
                        }
                    };
                    let Some(mail) = message(&data).and_then(crate::mime::mail) else { continue };
                    // Without an id the file is the message.
                    let reference = if mail.id.is_empty() { format!("mail:{name}:{}", mail.key()) } else { format!("mail:{}", mail.id) };
                    let size = Stamp::at(&path).map_or(0, |s| s.size);
                    out.items.entry(reference.clone()).or_insert_with(|| format!("{size}"));
                    self.known.entry(reference).or_insert((path, mailbox.clone()));
                }
            }
        }
        Ok(out)
    }

    fn read(&mut self, reference: &str) -> Result<Option<Text>> {
        let Some((path, mailbox)) = self.known.get(reference) else { return Ok(None) };
        if Stamp::at(path).is_some_and(|s| s.size > MOST_MESSAGE) {
            return Err(ConnectorError::failed("This message is larger than 25 MB."));
        }
        let data = fs::read(path)?;
        let Some(mail) = message(&data).and_then(crate::mime::mail) else { return Ok(None) };
        let date = mail.date.map(|d| d.to_rfc3339());
        Ok(Some(Text {
            title: if mail.subject.is_empty() { "Mail without a subject".into() } else { mail.subject.clone() },
            folder: format!("Mail/{}", safe_filename(mailbox, "Mail")),
            body: mail.text().chars().take(MOST_BODY).collect(),
            tags: vec!["mail".into()],
            category: "mail",
            created: date.clone(),
            updated: date,
        }))
    }
}

// ---- Calendar ----

struct Month {
    title: String,
    folder: String,
    events: Vec<(f64, String)>,
}

/// One event as the Mac's calendar database holds it. Times are its own seconds.
struct Entry {
    item: i64,
    title: String,
    start: f64,
    end: f64,
    all_day: bool,
    about: String,
    place: String,
    calendar: i64,
    calendar_name: String,
}

/// Reads every event once, from a private copy. The only reader of this database.
fn entries(name: &str, db: &Connection, mut each: impl FnMut(Entry, &[String])) -> Result<()> {
    let items = Columns::of(db, "CalendarItem")?;
    items.need(name, &["summary", "start_date", "calendar_id"])?;
    Columns::of(db, "Calendar")?.need(name, &["title"])?;
    let place = Columns::of(db, "Location")?.0.contains("title") && items.0.contains("location_id");
    let (place_column, place_join) = if place { ("COALESCE(l.title, '')", "LEFT JOIN Location l ON l.ROWID = i.location_id") } else { ("''", "") };
    let end = items.first("i", &["end_date"], "0");
    let all_day = items.first("i", &["all_day"], "0");
    let about = items.first("i", &["description"], "''");
    let hidden = items.first("i", &["hidden"], "0");

    let people = Columns::of(db, "Participant")?;
    let mut invited: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    if people.0.contains("owner_id") {
        let identity = people.0.contains("identity_id") && Columns::of(db, "Identity")?.0.contains("display_name");
        let (named, join) = if identity { ("COALESCE(d.display_name, '')", "LEFT JOIN Identity d ON d.ROWID = p.identity_id") } else { ("''", "") };
        let email = people.first("p", &["email"], "''");
        let mut find = db.prepare(&format!("SELECT p.owner_id, {named}, {email} FROM Participant p {join} ORDER BY p.ROWID"))?;
        let mut rows = find.query([])?;
        while let Some(row) = rows.next()? {
            let (item, who, address): (i64, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
            let address = address.trim_start_matches("mailto:");
            let person = match (who.is_empty(), address.is_empty()) {
                (false, false) => format!("{who} <{address}>"),
                (false, true) => who,
                _ => address.to_string(),
            };
            let list = invited.entry(item).or_default();
            if !person.is_empty() && !list.contains(&person) {
                list.push(person);
            }
        }
    }

    let mut find = db.prepare(&format!(
        "SELECT i.ROWID, COALESCE(i.summary, ''), i.start_date, {end}, {all_day}, {about}, {place_column}, i.calendar_id, COALESCE(c.title, 'Calendar')
         FROM CalendarItem i JOIN Calendar c ON c.ROWID = i.calendar_id {place_join}
         WHERE i.start_date IS NOT NULL AND {hidden} = 0"
    ))?;
    let mut rows = find.query([])?;
    while let Some(row) = rows.next()? {
        let entry = Entry {
            item: row.get(0)?,
            title: row.get(1)?,
            start: row.get(2)?,
            end: row.get(3)?,
            all_day: row.get::<_, i64>(4)? != 0,
            about: row.get(5)?,
            place: row.get(6)?,
            calendar: row.get(7)?,
            calendar_name: row.get(8)?,
        };
        let people = invited.get(&entry.item).map_or(&[][..], Vec::as_slice);
        each(entry, people);
    }
    Ok(())
}

/// The events that begin between two moments, in Unix milliseconds, also the later times of a
/// meeting that repeats, where the calendar keeps them.
pub(super) fn events_between(name: &str, path: &Path, from: i64, to: i64) -> Result<Vec<CalendarEvent>> {
    let snap = snapshot(name, path)?;
    let db = &snap.db;
    // macOS lists the times of repeating events in a table of their own.
    let mut again: BTreeMap<i64, Vec<f64>> = BTreeMap::new();
    let repeats = Columns::of(db, "OccurrenceCache")?;
    if repeats.0.contains("event_id") && repeats.0.contains("occurrence_date") {
        let mut find = db.prepare("SELECT event_id, occurrence_date FROM OccurrenceCache WHERE occurrence_date IS NOT NULL")?;
        let mut rows = find.query([])?;
        while let Some(row) = rows.next()? {
            again.entry(row.get(0)?).or_default().push(row.get(1)?);
        }
    }
    let mut out: Vec<CalendarEvent> = Vec::new();
    entries(name, db, |entry, people| {
        // A whole day starts at midnight and is not over until the next one.
        let from = if entry.all_day { from - 86_400_000 } else { from };
        let times = std::iter::once(entry.start).chain(again.get(&entry.item).into_iter().flatten().copied());
        let mut taken: Vec<i64> = Vec::new();
        for at in times.filter_map(apple_time).map(|at| at.timestamp_millis()) {
            if (from..=to).contains(&at) && !taken.contains(&at) {
                taken.push(at);
                let title = one_line(&entry.title);
                out.push(CalendarEvent { title, start: at, all_day: entry.all_day, people: people.to_vec() });
            }
        }
    })?;
    Ok(out)
}

fn calendar(name: &str, path: &Path) -> Result<BTreeMap<String, Text>> {
    let snap = snapshot(name, path)?;
    let mut months: BTreeMap<String, Month> = BTreeMap::new();
    entries(name, &snap.db, |Entry { title, start, end, all_day, about, place, calendar, calendar_name, .. }, people| {
        let Some(began) = apple_time(start) else { return };
        let month = began.format("%Y-%m").to_string();
        let when = |raw: f64, pattern: &str| apple_time(raw).map(|t| t.format(pattern).to_string()).unwrap_or_default();
        let mut line = if all_day {
            format!("- {}, all day: {}", when(start, "%Y-%m-%d"), one_line(&title))
        } else {
            let until = if end > start { format!(" to {}", when(end, "%H:%M")) } else { String::new() };
            format!("- {}{until}: {}", when(start, "%Y-%m-%d %H:%M"), one_line(&title))
        };
        if !place.trim().is_empty() {
            line += &format!("\n  Where: {}", one_line(&place));
        }
        if !people.is_empty() {
            line += &format!("\n  People: {}", people.join(", "));
        }
        if !about.trim().is_empty() {
            let short: String = one_line(&about).chars().take(500).collect();
            line += &format!("\n  {short}");
        }
        let entry = months.entry(format!("calendar:{calendar}:{month}")).or_insert_with(|| Month {
            title: format!("{calendar_name}, {month}"),
            folder: format!("Calendar/{}", safe_filename(&calendar_name, "Calendar")),
            events: Vec::new(),
        });
        entry.events.push((start, line));
    })?;
    Ok(months
        .into_iter()
        .map(|(reference, mut month)| {
            month.events.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let body = month.events.iter().map(|e| e.1.as_str()).collect::<Vec<_>>().join("\n");
            let created = month.events.first().and_then(|e| iso(e.0));
            let text = Text { title: month.title, folder: month.folder, body, tags: vec!["calendar".into()], category: "event", created: created.clone(), updated: created };
            (reference, text)
        })
        .collect())
}

// ---- Contacts ----

/// The database of this Mac's own contacts and of each account.
fn address_books(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        return vec![path.to_path_buf()];
    }
    let book = "AddressBook-v22.abcddb";
    let sources = fs::read_dir(path.join("Sources")).into_iter().flatten().flatten().map(|e| e.path().join(book));
    let mut found: Vec<PathBuf> = std::iter::once(path.join(book)).chain(sources).filter(|p| p.is_file()).collect();
    found.sort();
    found
}

fn contacts(name: &str, path: &Path) -> Result<BTreeMap<String, Text>> {
    let books = address_books(path);
    if books.is_empty() {
        fs::read_dir(path).map_err(|e| ConnectorError::opening(name, path, &e, true))?;
        return Err(ConnectorError::new(ErrorKind::Missing, format!("No contacts were found at {}.", path.display())));
    }
    let mut out = BTreeMap::new();
    for book in books {
        let snap = snapshot(name, &book)?;
        let db = &snap.db;
        let records = Columns::of(db, "ZABCDRECORD")?;
        records.need(name, &["ZFIRSTNAME", "ZLASTNAME", "ZUNIQUEID"])?;
        let many = |table: &str, owner: &str, value: &str| -> Result<BTreeMap<i64, Vec<String>>> {
            let columns = Columns::of(db, table)?;
            let mut all: BTreeMap<i64, Vec<String>> = BTreeMap::new();
            if columns.0.contains(owner) && columns.0.contains(value) {
                let mut find = db.prepare(&format!("SELECT {owner}, {value} FROM {table} WHERE {owner} IS NOT NULL AND {value} IS NOT NULL ORDER BY Z_PK"))?;
                let mut rows = find.query([])?;
                while let Some(row) = rows.next()? {
                    all.entry(row.get(0)?).or_default().push(row.get(1)?);
                }
            }
            Ok(all)
        };
        let mails = many("ZABCDEMAILADDRESS", "ZOWNER", "ZADDRESS")?;
        let phones = many("ZABCDPHONENUMBER", "ZOWNER", "ZFULLNUMBER")?;
        let notes = many("ZABCDNOTE", "ZCONTACT", "ZTEXT")?;
        let organisation = records.first("r", &["ZORGANIZATION"], "''");
        let job = records.first("r", &["ZJOBTITLE"], "''");
        let mut find = db.prepare(&format!(
            "SELECT r.Z_PK, COALESCE(r.ZFIRSTNAME, ''), COALESCE(r.ZLASTNAME, ''), {organisation}, {job}, r.ZUNIQUEID FROM ZABCDRECORD r WHERE r.ZUNIQUEID IS NOT NULL"
        ))?;
        let mut rows = find.query([])?;
        while let Some(row) = rows.next()? {
            let key: i64 = row.get(0)?;
            let (first, last, organisation, job, id): (String, String, String, String, String) = (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?);
            let person = one_line(&format!("{first} {last}"));
            let title = if person.is_empty() { one_line(&organisation) } else { person.clone() };
            // Groups and the accounts themselves have neither.
            if title.is_empty() {
                continue;
            }
            let mut body = String::new();
            if !person.is_empty() && !organisation.is_empty() {
                body += &format!("Works at: {}\n", one_line(&organisation));
            }
            if !job.is_empty() {
                body += &format!("Role: {}\n", one_line(&job));
            }
            for (label, values) in [("Mail", mails.get(&key)), ("Phone", phones.get(&key))] {
                for value in values.into_iter().flatten() {
                    body += &format!("{label}: {}\n", one_line(value));
                }
            }
            for note in notes.get(&key).into_iter().flatten().filter(|n| !n.trim().is_empty()) {
                body += &format!("\n{}\n", note.trim());
            }
            let text = Text { title, folder: "Contacts".into(), body, tags: vec!["contact".into()], category: "person", ..Default::default() };
            out.insert(format!("contact:{id}"), text);
        }
    }
    Ok(out)
}

// ---- Safari ----

fn safari(name: &str, path: &Path) -> Result<BTreeMap<String, Text>> {
    let data = fs::read(path).map_err(|e| ConnectorError::opening(name, path, &e, true))?;
    let root = plist::read(&data).ok_or_else(|| ConnectorError::failed(format!("{} is not a bookmarks file Mercury can read.", path.display())))?;
    let mut out = BTreeMap::new();
    bookmarks(&root, "", &mut out, 0);
    Ok(out)
}

fn web(address: &str) -> bool {
    address.starts_with("https://") || address.starts_with("http://")
}

fn page(entry: &Value) -> Option<(String, &str)> {
    let address = entry.text("URLString").filter(|a| web(a))?;
    let title = entry.get("URIDictionary").and_then(|d| d.text("title")).unwrap_or_default();
    Some((if title.trim().is_empty() { address.to_string() } else { one_line(title) }, address))
}

fn bookmarks(folder: &Value, place: &str, out: &mut BTreeMap<String, Text>, depth: usize) {
    if depth > 16 {
        return;
    }
    let mut links = Vec::new();
    for child in folder.list("Children") {
        if child.text("WebBookmarkType") == Some("WebBookmarkTypeList") {
            let name = child.text("Title").unwrap_or("Bookmarks");
            if name == "com.apple.ReadingList" {
                reading(child, out);
                continue;
            }
            let name = match name {
                "BookmarksBar" => "Favourites",
                "BookmarksMenu" => "Bookmarks menu",
                other => other,
            };
            let inner = if place.is_empty() { one_line(name) } else { format!("{place} / {}", one_line(name)) };
            bookmarks(child, &inner, out, depth + 1);
        } else if let Some((title, address)) = page(child) {
            links.push(format!("- {title}: <{address}>"));
        }
    }
    if !links.is_empty() {
        let title = if place.is_empty() { "Bookmarks".to_string() } else { format!("Bookmarks, {place}") };
        let text = Text { title, folder: "Safari".into(), body: links.join("\n"), tags: vec!["bookmarks".into()], category: "link", ..Default::default() };
        out.insert(format!("safari:folder:{place}"), text);
    }
}

fn reading(list: &Value, out: &mut BTreeMap<String, Text>) {
    for entry in list.list("Children") {
        let Some((title, address)) = page(entry) else { continue };
        let preview = entry.get("ReadingList").and_then(|r| r.text("PreviewText")).unwrap_or_default();
        let body = format!("<{address}>\n\n{}\n", preview.trim());
        let text = Text { title, folder: "Safari/Reading list".into(), body, tags: vec!["reading-list".into()], category: "link", ..Default::default() };
        out.insert(format!("safari:read:{address}"), text);
    }
}

// ---- Apple Health ----

/// What the phone and the watch both count. Adding the two would count the same steps twice, so of
/// each day the source that saw the most is taken.
const ADDED: &[&str] = &["StepCount", "DistanceWalkingRunning", "DistanceCycling", "ActiveEnergyBurned", "BasalEnergyBurned", "FlightsClimbed", "AppleExerciseTime"];

#[derive(Default)]
struct Measures {
    unit: String,
    /// Day to source to total.
    sums: BTreeMap<String, BTreeMap<String, f64>>,
    days: BTreeSet<String>,
    count: usize,
    total: f64,
    least: f64,
    most: f64,
}

#[derive(Default)]
struct MonthOfHealth {
    measures: BTreeMap<String, Measures>,
    workouts: BTreeMap<String, (usize, f64)>,
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag[start..].split('"').next()
}

/// `2026-01-05 07:00:00 +0100` in seconds, to measure how long something lasted.
fn seconds(stamp: &str) -> Option<i64> {
    chrono::DateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S %z").ok().map(|t| t.timestamp())
}

fn take(tag: &str, months: &mut BTreeMap<String, MonthOfHealth>) {
    let Some(start) = attribute(tag, "startDate").filter(|s| s.len() >= 10 && s.is_char_boundary(10)) else { return };
    let (month, day) = (start[..7].to_string(), start[..10].to_string());
    let source = attribute(tag, "sourceName").unwrap_or_default().to_string();
    let lasted = attribute(tag, "endDate").and_then(seconds).zip(seconds(start)).map_or(0.0, |(end, start)| (end - start) as f64 / 60.0);
    let month = months.entry(month).or_default();
    if tag.starts_with("<Workout ") {
        let kind = attribute(tag, "workoutActivityType").unwrap_or("Other").trim_start_matches("HKWorkoutActivityType").to_string();
        let minutes = attribute(tag, "duration").and_then(|d| d.parse().ok()).unwrap_or(lasted);
        let entry = month.workouts.entry(kind).or_default();
        *entry = (entry.0 + 1, entry.1 + minutes);
        return;
    }
    let Some(kind) = attribute(tag, "type") else { return };
    let kind = kind.trim_start_matches("HKQuantityTypeIdentifier").trim_start_matches("HKCategoryTypeIdentifier");
    let sleep = kind == "SleepAnalysis";
    let value = if sleep {
        // Time in bed is not time asleep.
        attribute(tag, "value").filter(|v| v.contains("Asleep")).map(|_| lasted / 60.0)
    } else {
        attribute(tag, "value").and_then(|v| v.parse::<f64>().ok())
    };
    let Some(value) = value.filter(|v| v.is_finite()) else { return };
    let measure = month.measures.entry(kind.to_string()).or_default();
    measure.unit = if sleep { "hours".into() } else { attribute(tag, "unit").unwrap_or_default().into() };
    if sleep || ADDED.contains(&kind) {
        *measure.sums.entry(day).or_default().entry(source).or_default() += value;
        return;
    }
    if measure.count == 0 {
        (measure.least, measure.most) = (value, value);
    }
    measure.count += 1;
    measure.total += value;
    measure.least = measure.least.min(value);
    measure.most = measure.most.max(value);
    measure.days.insert(day);
}

/// Reads the export one tag at a time: it can be larger than the memory of the Mac.
fn scan(reader: impl Read, months: &mut BTreeMap<String, MonthOfHealth>) -> std::io::Result<()> {
    let mut reader = BufReader::with_capacity(1 << 16, reader);
    let mut piece = Vec::new();
    loop {
        piece.clear();
        // Every tag ends with `>`, which the values of these tags hold only when written as `&gt;`.
        if reader.by_ref().take(1 << 20).read_until(b'>', &mut piece)? == 0 {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&piece);
        if let Some(at) = text.rfind('<') {
            let tag = &text[at..];
            if tag.starts_with("<Record ") || tag.starts_with("<Workout ") {
                take(tag, months);
            }
        }
    }
}

fn zipped<R: Read + Seek>(file: R, months: &mut BTreeMap<String, MonthOfHealth>) -> Option<()> {
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let name = archive.file_names().find(|n| n.rsplit('/').next() == Some("export.xml"))?.to_string();
    scan(archive.by_name(&name).ok()?, months).ok()
}

fn health(name: &str, path: &Path) -> Result<BTreeMap<String, Text>> {
    let file = fs::File::open(path).map_err(|e| ConnectorError::opening(name, path, &e, false))?;
    let mut months = BTreeMap::new();
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        zipped(file, &mut months).ok_or_else(|| ConnectorError::failed("This ZIP is not an export of the Health app."))?;
    } else {
        scan(file, &mut months)?;
    }
    if months.is_empty() {
        return Err(ConnectorError::failed("No measurements were found. Choose the export.zip or export.xml of the Health app."));
    }
    Ok(months.into_iter().map(|(month, held)| (format!("health:{month}"), summary(&month, held))).collect())
}

fn round(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").map_or(text.clone(), str::to_string)
}

fn summary(month: &str, held: MonthOfHealth) -> Text {
    let mut body = String::new();
    for (kind, measure) in held.measures {
        let unit = &measure.unit;
        if measure.sums.is_empty() {
            let average = measure.total / measure.count.max(1) as f64;
            body += &format!("- {kind}: average {} {unit}, from {} to {}, on {} days\n", round(average), round(measure.least), round(measure.most), measure.days.len());
        } else {
            let days: Vec<f64> = measure.sums.values().map(|sources| sources.values().copied().fold(0.0, f64::max)).collect();
            let total: f64 = days.iter().sum();
            body += &format!("- {kind}: {} {unit} a day on {} days, {} {unit} in all\n", round(total / days.len() as f64), days.len(), round(total));
        }
    }
    for (kind, (count, minutes)) in held.workouts {
        body += &format!("- Workout {kind}: {count} times, {} minutes in all\n", round(minutes));
    }
    body += "\nWhere a phone and a watch both counted, each day takes the source that saw the most.\n";
    Text { title: format!("Health, {month}"), folder: "Health".into(), body, tags: vec!["health".into()], category: "health", ..Default::default() }
}
