//! Apps that keep their data in SQLite: Notes, Messages, Reminders, Things, WhatsApp and
//! Podcasts. Each database is copied with its write-ahead log and only the copy is opened.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDate, SecondsFormat, TimeZone, Utc};
use flate2::read::GzDecoder;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use super::{ConnectorError, ErrorKind, Found, Result, Source, Text};
use crate::embed::sha256_hex;
use crate::files::{Problem, Stamp};
use crate::format::safe_filename;

/// Seconds between 1970 and 2001, where Apple counts from.
const APPLE_EPOCH: i64 = 978_307_200;
const TRASH: i64 = 1;
const COPY_TRIES: u32 = 5;

pub(super) struct Snapshot {
    pub(super) db: Connection,
    /// Removed with everything in it when the snapshot is dropped.
    #[cfg_attr(not(test), expect(dead_code))]
    pub(super) dir: tempfile::TempDir,
}

fn wal(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push("-wal");
    name.into()
}

/// Identifies the content of a database, or of every database in a folder.
pub(super) fn state_of(path: &Path) -> String {
    let files = if path.is_dir() { stores(path).unwrap_or_default() } else { vec![path.to_path_buf()] };
    let one = |file: &PathBuf| {
        let part = |p: &Path| Stamp::at(p).map_or_else(|| "none".into(), |s| format!("{}:{}:{}", s.modified, s.size, s.inode));
        format!("{}+{}", part(file), part(&wal(file)))
    };
    files.iter().map(one).collect::<Vec<_>>().join(",")
}

/// Copies a database into a private folder. The app may write meanwhile, so the copy is made
/// again until nothing changed under it.
pub(super) fn snapshot(app: &str, path: &Path) -> Result<Snapshot> {
    let opening = |e: io::Error| ConnectorError::opening(app, path, &e, true);
    let mut private = tempfile::Builder::new();
    private.prefix("mercury-");
    #[cfg(unix)]
    private.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
    let dir = private.tempdir()?;
    let copy = dir.path().join("copy.sqlite");
    let mut steady = false;
    for _ in 0..COPY_TRIES {
        let before = state_of(path);
        fs::copy(path, &copy).map_err(opening)?;
        let _ = fs::remove_file(wal(&copy));
        match fs::copy(wal(path), wal(&copy)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(opening(e)),
            _ => {}
        }
        steady = state_of(path) == before;
        if steady {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let db = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    if !steady {
        let sound: rusqlite::Result<String> = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0));
        if sound.as_deref() != Ok("ok") {
            return Err(ConnectorError::new(ErrorKind::Busy, format!("{app} is writing a lot right now. Try again in a minute.")));
        }
    }
    let known: rusqlite::Result<i64> = db.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0));
    known.map_err(|_| ConnectorError::failed(format!("{} is not a database of {app}.", path.display())))?;
    Ok(Snapshot { db, dir })
}

fn stores(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> = fs::read_dir(folder)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "sqlite") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Data-")))
        .collect();
    out.sort();
    Ok(out)
}

pub(super) fn open(id: &str, name: &str, path: &Path, chats: &[String]) -> Result<Box<dyn Source>> {
    let chats: Vec<String> = chats.iter().map(|c| c.to_lowercase()).collect();
    // A folder without permission looks like a missing file. Asking for it gives the real reason.
    fs::metadata(path).map_err(|e| ConnectorError::opening(name, path, &e, true))?;
    Ok(match id {
        "apple_notes" => Box::new(Notes::open(snapshot(name, path)?)?),
        "imessage" => Box::new(Messages { snap: snapshot(name, path)?, chats }),
        "whatsapp" => Box::new(WhatsApp { snap: snapshot(name, path)?, chats }),
        "apple_reminders" => {
            let files = if path.is_dir() { stores(path).map_err(|e| ConnectorError::opening(name, path, &e, true))? } else { vec![path.to_path_buf()] };
            if files.is_empty() {
                return Err(ConnectorError::new(ErrorKind::Missing, format!("No reminders were found at {}.", path.display())));
            }
            let mut lists = BTreeMap::new();
            for file in files {
                reminders(&snapshot(name, &file)?.db, &mut lists)?;
            }
            Box::new(Whole(lists))
        }
        "things3" => Box::new(Whole(things(&snapshot(name, path)?.db)?)),
        "apple_podcasts" => Box::new(Whole(podcasts(&snapshot(name, path)?.db)?)),
        other => return Err(ConnectorError::failed(format!("{other} is not a database."))),
    })
}

/// Small sources are read whole, and compared by the text they give.
pub(super) struct Whole(pub(super) BTreeMap<String, Text>);

impl Source for Whole {
    fn items(&mut self) -> Result<Found> {
        let stamp = |t: &Text| sha256_hex(format!("{}\n{}", t.title, t.body).as_bytes())[..16].to_string();
        Ok(Found { items: self.0.iter().map(|(reference, text)| (reference.clone(), stamp(text))).collect(), ..Default::default() })
    }

    fn read(&mut self, reference: &str) -> Result<Option<Text>> {
        Ok(self.0.remove(reference))
    }
}

/// Column names differ between versions of an app.
pub(super) struct Columns(pub(super) HashSet<String>);

impl Columns {
    pub(super) fn of(db: &Connection, table: &str) -> Result<Self> {
        let names = db.prepare("SELECT name FROM pragma_table_info(?1)")?.query_map([table], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(Self(names))
    }

    /// The first of these columns that has a value, or `other`.
    pub(super) fn first(&self, table: &str, names: &[&str], other: &str) -> String {
        let known: Vec<String> = names.iter().filter(|n| self.0.contains(**n)).map(|n| format!("{table}.{n}")).collect();
        if known.is_empty() { other.into() } else { format!("COALESCE({}, {other})", known.join(", ")) }
    }

    pub(super) fn need(&self, app: &str, names: &[&str]) -> Result<()> {
        match names.iter().find(|n| !self.0.contains(**n)) {
            Some(name) => Err(ConnectorError::failed(format!("This version of {app} stores its data in a form Mercury does not know yet ({name} is missing)."))),
            None => Ok(()),
        }
    }
}

pub(super) fn apple_time(raw: f64) -> Option<DateTime<Local>> {
    // Messages counts nanoseconds since macOS 10.13, everything else counts seconds.
    let seconds = if raw.abs() > 1e12 { raw / 1e9 } else { raw };
    (raw != 0.0).then(|| Local.timestamp_opt(seconds.floor() as i64 + APPLE_EPOCH, 0).single()).flatten()
}

pub(super) fn iso(raw: f64) -> Option<String> {
    apple_time(raw).map(|t| t.with_timezone(&Utc).to_rfc3339_opts(SecondsFormat::Secs, true))
}

pub(super) fn minute(raw: f64) -> String {
    apple_time(raw).map(|t| t.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_else(|| "no date".into())
}

pub(super) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---- Apple Notes ----

struct Notes {
    snap: Snapshot,
    changed: String,
    created: String,
}

impl Notes {
    fn open(snap: Snapshot) -> Result<Self> {
        let columns = Columns::of(&snap.db, "ZICCLOUDSYNCINGOBJECT")?;
        columns.need("Notes", &["ZTITLE1", "ZTITLE2", "ZFOLDER", "ZIDENTIFIER", "ZMARKEDFORDELETION", "ZISPASSWORDPROTECTED"])?;
        Ok(Self {
            snap,
            changed: columns.first("n", &["ZMODIFICATIONDATE1", "ZMODIFICATIONDATE"], "0"),
            created: columns.first("n", &["ZCREATIONDATE3", "ZCREATIONDATE1", "ZCREATIONDATE"], "0"),
        })
    }

    /// `Parent/Folder`, or `None` in Recently Deleted.
    fn folders(&self) -> Result<HashMap<i64, Option<String>>> {
        let columns = Columns::of(&self.snap.db, "ZICCLOUDSYNCINGOBJECT")?;
        let (parent, kind) = (columns.first("f", &["ZPARENT"], "0"), columns.first("f", &["ZFOLDERTYPE"], "0"));
        let mut find = self.snap.db.prepare(&format!(
            "SELECT f.Z_PK, f.ZTITLE2, {parent}, {kind}, COALESCE(f.ZIDENTIFIER, '') FROM ZICCLOUDSYNCINGOBJECT f WHERE f.ZTITLE2 IS NOT NULL"
        ))?;
        let rows = find.query_map([], |r| Ok((r.get::<_, i64>(0)?, (r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, String>(4)?))))?;
        let rows: HashMap<i64, (String, i64, i64, String)> = rows.collect::<rusqlite::Result<_>>()?;
        let path = |start: i64| {
            let (mut parts, mut at) = (Vec::new(), start);
            while let Some((title, parent, kind, identifier)) = rows.get(&at).filter(|_| parts.len() < 12) {
                if *kind == TRASH || identifier.starts_with("TrashFolder") {
                    return None;
                }
                parts.push(safe_filename(title, "Notes"));
                at = *parent;
            }
            parts.reverse();
            Some(parts.join("/"))
        };
        Ok(rows.keys().map(|id| (*id, path(*id))).collect())
    }
}

impl Source for Notes {
    fn items(&mut self) -> Result<Found> {
        let folders = self.folders()?;
        let mut find = self.snap.db.prepare(&format!(
            "SELECT n.ZIDENTIFIER, COALESCE(n.ZFOLDER, 0), {}, n.Z_OPT, COALESCE(n.ZISPASSWORDPROTECTED, 0), d.ZDATA IS NULL
             FROM ZICCLOUDSYNCINGOBJECT n LEFT JOIN ZICNOTEDATA d ON d.ZNOTE = n.Z_PK
             WHERE n.ZIDENTIFIER IS NOT NULL AND COALESCE(n.ZMARKEDFORDELETION, 0) = 0
               AND (d.Z_PK IS NOT NULL OR n.ZTITLE1 IS NOT NULL AND n.ZFOLDER IS NOT NULL)",
            self.changed
        ))?;
        let mut rows = find.query([])?;
        let mut out = Found::default();
        while let Some(row) = rows.next()? {
            let (id, folder): (String, i64) = (row.get(0)?, row.get(1)?);
            let reference = format!("apple-note:{id}");
            let place = match folders.get(&folder) {
                Some(None) => continue,
                Some(Some(place)) => place.as_str(),
                None => "",
            };
            if row.get::<_, i64>(4)? != 0 {
                out.locked += 1;
            } else if row.get(5)? {
                out.problems.push(Problem { path: reference, reason: "This note has not been downloaded from iCloud to this Mac yet.".into() });
            } else {
                out.items.insert(reference, format!("{}:{}:{place}", row.get::<_, f64>(2)?, row.get::<_, i64>(3)?));
            }
        }
        Ok(out)
    }

    fn read(&mut self, reference: &str) -> Result<Option<Text>> {
        let id = reference.trim_start_matches("apple-note:");
        let query = format!(
            "SELECT COALESCE(n.ZTITLE1, ''), COALESCE(n.ZFOLDER, 0), {}, {}, d.ZDATA FROM ZICCLOUDSYNCINGOBJECT n JOIN ZICNOTEDATA d ON d.ZNOTE = n.Z_PK WHERE n.ZIDENTIFIER = ?1",
            self.created, self.changed
        );
        let row = self.snap.db.query_row(&query, [id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, f64>(2)?, r.get::<_, f64>(3)?, r.get::<_, Vec<u8>>(4)?)))?;
        let (title, folder, created, changed, data) = row;
        let hashtags = Columns::of(&self.snap.db, "ZICCLOUDSYNCINGOBJECT")?.0.contains("ZALTTEXT");
        let inline = |attachment: &str| -> Option<String> {
            let find = "SELECT ZALTTEXT FROM ZICCLOUDSYNCINGOBJECT WHERE ZIDENTIFIER = ?1 AND ZALTTEXT IS NOT NULL";
            hashtags.then(|| self.snap.db.query_row(find, [attachment], |r| r.get(0)).optional().ok().flatten()).flatten()
        };
        let body = note_markdown(&data, inline).ok_or_else(|| ConnectorError::failed("The text of this note could not be decoded."))?;
        let first = body.lines().map(|l| l.trim_start_matches(['#', ' ']).trim()).find(|l| !l.is_empty()).unwrap_or_default();
        let title = if title.trim().is_empty() { first.chars().take(80).collect() } else { title.trim().to_string() };
        if title.is_empty() {
            return Ok(None);
        }
        // The first line of an Apple note is its title.
        let body = if first == title { body.trim_start().split_once('\n').map_or("", |b| b.1).trim().to_string() } else { body };
        let place = self.folders()?.remove(&folder).flatten().unwrap_or_default();
        Ok(Some(Text {
            title,
            folder: format!("Apple Notes/{place}").trim_end_matches('/').into(),
            body,
            tags: vec!["apple-notes".into()],
            category: "apple-note",
            created: iso(created),
            updated: iso(changed),
        }))
    }
}

/// The text of a `ZDATA` blob from Apple Notes as Markdown.
pub fn decode_apple_notes_zdata(raw: &[u8]) -> Option<String> {
    note_markdown(raw, |_| None)
}

/// A note is a gzipped protobuf: document (2), note (3), then its text (2) and the runs (5)
/// that style it. Run lengths count UTF-16 units.
fn note_markdown(raw: &[u8], inline: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut data = Vec::new();
    if raw.starts_with(&[0x1f, 0x8b]) { GzDecoder::new(raw).take(64 << 20).read_to_end(&mut data).ok()? } else { data.extend(raw); 0 };
    let note = Fields(&data).message(2)?;
    let note = Fields(note).message(3)?;
    let text: Vec<u16> = std::str::from_utf8(Fields(note).message(2)?).ok()?.encode_utf16().collect();

    let mut lines: Vec<(String, Style)> = vec![Default::default()];
    let mut at = 0;
    for (_, run) in Fields(note).filter(|(field, _)| *field == 5) {
        let Value::Bytes(run) = run else { continue };
        let length = Fields(run).number(1).unwrap_or(0) as usize;
        let piece = String::from_utf16_lossy(text.get(at..(at + length).min(text.len())).unwrap_or_default());
        at += length;
        let style = Fields(run).message(2).map(Style::of).unwrap_or_default();
        let link = Fields(run).message(9).and_then(|l| std::str::from_utf8(l).ok()).filter(|l| !l.is_empty());
        let piece = match Fields(run).message(12) {
            Some(info) => {
                let part = |field| Fields(info).message(field).and_then(|b| std::str::from_utf8(b).ok()).unwrap_or_default();
                let shown = inline(part(1)).unwrap_or_else(|| if part(2).contains("table") { "(table in Apple Notes)".into() } else { "(attachment in Apple Notes)".into() });
                piece.replace('\u{fffc}', &shown)
            }
            None => piece,
        };
        for (i, part) in piece.split('\n').enumerate() {
            if i > 0 {
                lines.push(Default::default());
            }
            let line = lines.last_mut().expect("a line");
            match link {
                Some(link) if !part.trim().is_empty() && part.trim() != link => line.0 += &format!("[{}]({link})", part.trim()),
                _ => line.0 += part,
            }
            // The run that ends a line also styles it, so an empty rest must not reset it.
            if !part.is_empty() || i + 1 < piece.split('\n').count() {
                line.1 = style;
            }
        }
    }
    if at == 0 {
        return Some(String::from_utf16_lossy(&text).trim().to_string());
    }
    let mut out = String::new();
    let mut number = 0;
    for (line, style) in lines {
        number = if style.kind == 102 { number + 1 } else { 0 };
        let indent = "  ".repeat(style.indent.min(8) as usize);
        let before = match style.kind {
            _ if line.trim().is_empty() => String::new(),
            0 => "# ".into(),
            1 => "## ".into(),
            2 => "### ".into(),
            4 => "    ".into(),
            100 | 101 => format!("{indent}- "),
            102 => format!("{indent}{number}. "),
            103 => format!("{indent}- [{}] ", if style.done { 'x' } else { ' ' }),
            _ => String::new(),
        };
        out += &format!("{before}{}\n", line.trim_end().replace(['\u{2028}', '\u{fffc}'], " "));
    }
    Some(out.trim().to_string())
}

#[derive(Clone, Copy)]
struct Style {
    kind: i64,
    indent: i64,
    done: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self { kind: -1, indent: 0, done: false }
    }
}

impl Style {
    fn of(data: &[u8]) -> Self {
        let done = Fields(data).message(5).and_then(|c| Fields(c).number(2)) == Some(1);
        // A title is style 0 and is written out. No number at all is plain text.
        Self { kind: Fields(data).number(1).map_or(-1, |k| k as i32 as i64), indent: Fields(data).number(4).unwrap_or(0) as i64, done }
    }
}

/// The fields of a protobuf message, as far as they can be read.
#[derive(Clone, Copy)]
struct Fields<'a>(&'a [u8]);

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

impl<'a> Fields<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let (byte, rest) = self.0.split_first()?;
            self.0 = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }

    fn message(mut self, wanted: u64) -> Option<&'a [u8]> {
        self.find_map(|(field, value)| match value {
            Value::Bytes(data) if field == wanted => Some(data),
            _ => None,
        })
    }

    fn number(mut self, wanted: u64) -> Option<u64> {
        self.find_map(|(field, value)| match value {
            Value::Number(n) if field == wanted => Some(n),
            _ => None,
        })
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = (u64, Value<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        let key = self.varint()?;
        let value = match key & 7 {
            0 => Value::Number(self.varint()?),
            1 => Value::Bytes(self.take(8)?),
            2 => {
                let length = usize::try_from(self.varint()?).ok()?;
                Value::Bytes(self.take(length)?)
            }
            5 => Value::Bytes(self.take(4)?),
            _ => return None,
        };
        Some((key >> 3, value))
    }
}

// ---- Messages ----

struct Messages {
    snap: Snapshot,
    /// Lower case parts of the names to copy. Empty copies every chat.
    chats: Vec<String>,
}

fn chosen(chats: &[String], names: &[&str]) -> bool {
    chats.is_empty() || chats.iter().any(|wanted| names.iter().any(|n| n.to_lowercase().contains(wanted)))
}

/// `imessage:chat:2026-01` as chat and month.
fn chat_and_month<'a>(reference: &'a str, app: &str) -> (&'a str, &'a str) {
    let rest = reference.strip_prefix(app).and_then(|r| r.strip_prefix(':')).unwrap_or(reference);
    rest.rsplit_once(':').unwrap_or((rest, ""))
}

fn conversation(app: &str, chat: &str, month: &str, lines: Vec<String>, last: f64) -> Option<Text> {
    (!lines.is_empty()).then(|| Text {
        title: format!("{app} with {chat}, {month}"),
        folder: app.into(),
        body: lines.join("\n"),
        tags: vec!["messages".into()],
        category: "messages",
        created: None,
        updated: iso(last),
    })
}

const MESSAGE_MONTH: &str = "strftime('%Y-%m', (CASE WHEN m.date > 1000000000000 THEN m.date / 1000000000 ELSE m.date END) + 978307200, 'unixepoch', 'localtime')";

impl Source for Messages {
    fn items(&mut self) -> Result<Found> {
        let columns = Columns::of(&self.snap.db, "message")?;
        columns.need("Messages", &["text", "handle_id", "date", "is_from_me"])?;
        let changed = [columns.first("m", &["date_edited"], "0"), columns.first("m", &["date_retracted"], "0")];
        let mut find = self.snap.db.prepare(&format!(
            "SELECT c.chat_identifier, COALESCE(max(c.display_name), ''), {MESSAGE_MONTH}, count(*), max(m.ROWID), max({}), max({})
             FROM chat_message_join j JOIN message m ON m.ROWID = j.message_id JOIN chat c ON c.ROWID = j.chat_id
             WHERE c.chat_identifier IS NOT NULL AND m.date > 0 GROUP BY 1, 3",
            changed[0], changed[1]
        ))?;
        let mut rows = find.query([])?;
        let mut out = Found::default();
        while let Some(row) = rows.next()? {
            let (chat, name, month): (String, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
            if chosen(&self.chats, &[&chat, &name]) {
                let stamp: [i64; 4] = [row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?];
                out.items.insert(format!("imessage:{chat}:{month}"), format!("{name}:{stamp:?}"));
            }
        }
        Ok(out)
    }

    fn read(&mut self, reference: &str) -> Result<Option<Text>> {
        let (chat, month) = chat_and_month(reference, "imessage");
        let columns = Columns::of(&self.snap.db, "message")?;
        let (rich, reaction, event, taken) = (
            columns.first("m", &["attributedBody"], "NULL"),
            columns.first("m", &["associated_message_type"], "0"),
            columns.first("m", &["item_type"], "0"),
            columns.first("m", &["date_retracted"], "0"),
        );
        let mut find = self.snap.db.prepare(&format!(
            "SELECT m.text, {rich}, m.is_from_me, COALESCE(h.id, ''), m.date, COALESCE(c.display_name, '')
             FROM chat_message_join j JOIN message m ON m.ROWID = j.message_id JOIN chat c ON c.ROWID = j.chat_id LEFT JOIN handle h ON h.ROWID = m.handle_id
             WHERE c.chat_identifier = ?1 AND m.date > 0 AND {MESSAGE_MONTH} = ?2 AND {reaction} NOT BETWEEN 2000 AND 3999 AND {event} = 0 AND {taken} = 0
             GROUP BY m.ROWID ORDER BY m.date, m.ROWID"
        ))?;
        let mut rows = find.query([chat, month])?;
        let (mut lines, mut name, mut last) = (Vec::new(), String::new(), 0.0);
        while let Some(row) = rows.next()? {
            let plain: Option<String> = row.get(0)?;
            let text = plain.filter(|t| !t.trim().is_empty()).or_else(|| row.get_ref(1).ok()?.as_blob().ok().and_then(attributed_text)).unwrap_or_default();
            let text = one_line(&text.replace('\u{fffc}', " (attachment) "));
            if text.is_empty() {
                continue;
            }
            let who = if row.get::<_, i64>(2)? == 1 { "Me".to_string() } else { row.get::<_, String>(3)? };
            let who = if who.is_empty() { chat.to_string() } else { who };
            last = row.get::<_, i64>(4)? as f64;
            name = row.get(5)?;
            lines.push(format!("- [{}] **{who}**: {text}", minute(last)));
        }
        Ok(conversation("Messages", if name.is_empty() { chat } else { &name }, month, lines, last))
    }
}

/// Since macOS 13 most messages keep their text only in an archived attributed string. The
/// text follows the class name NSString, after a `+` and its length.
fn attributed_text(data: &[u8]) -> Option<String> {
    let after = data.windows(8).position(|w| w == b"NSString")? + 8;
    let rest = data.get(after..)?;
    let plus = rest.iter().take(16).position(|b| *b == b'+')?;
    let rest = rest.get(plus + 1..)?;
    let (length, start): (usize, usize) = match *rest.first()? {
        0x81 => (u16::from_le_bytes(rest.get(1..3)?.try_into().ok()?) as usize, 3),
        0x82 => (u32::from_le_bytes(rest.get(1..5)?.try_into().ok()?) as usize, 5),
        short => (short as usize, 1),
    };
    std::str::from_utf8(rest.get(start..start.checked_add(length)?)?).ok().map(str::to_string)
}

// ---- WhatsApp ----

struct WhatsApp {
    snap: Snapshot,
    chats: Vec<String>,
}

const WHATSAPP_MONTH: &str = "strftime('%Y-%m', m.ZMESSAGEDATE + 978307200, 'unixepoch', 'localtime')";

impl Source for WhatsApp {
    fn items(&mut self) -> Result<Found> {
        let columns = Columns::of(&self.snap.db, "ZWACHATSESSION")?;
        columns.need("WhatsApp", &["ZCONTACTJID", "ZPARTNERNAME"])?;
        let removed = columns.first("s", &["ZREMOVED"], "0");
        let mut find = self.snap.db.prepare(&format!(
            "SELECT s.ZCONTACTJID, COALESCE(max(s.ZPARTNERNAME), ''), {WHATSAPP_MONTH}, count(*), max(m.Z_PK), sum(m.Z_OPT)
             FROM ZWAMESSAGE m JOIN ZWACHATSESSION s ON s.Z_PK = m.ZCHATSESSION
             WHERE s.ZCONTACTJID IS NOT NULL AND s.ZCONTACTJID NOT LIKE '%@status' AND s.ZCONTACTJID <> 'status@broadcast'
               AND {removed} = 0 AND m.ZMESSAGEDATE > 0 GROUP BY 1, 3"
        ))?;
        let mut rows = find.query([])?;
        let mut out = Found::default();
        while let Some(row) = rows.next()? {
            let (chat, name, month): (String, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
            if chosen(&self.chats, &[&chat, &name]) {
                let stamp: [i64; 3] = [row.get(3)?, row.get(4)?, row.get(5)?];
                out.items.insert(format!("whatsapp:{chat}:{month}"), format!("{name}:{stamp:?}"));
            }
        }
        Ok(out)
    }

    fn read(&mut self, reference: &str) -> Result<Option<Text>> {
        let (chat, month) = chat_and_month(reference, "whatsapp");
        let member = Columns::of(&self.snap.db, "ZWAGROUPMEMBER")?.first("g", &["ZCONTACTNAME", "ZFIRSTNAME", "ZMEMBERJID"], "''");
        let mut find = self.snap.db.prepare(&format!(
            "SELECT COALESCE(m.ZTEXT, ''), COALESCE(m.ZISFROMME, 0), m.ZMESSAGEDATE, COALESCE(s.ZPARTNERNAME, ''), {member}, m.ZGROUPMEMBER IS NOT NULL
             FROM ZWAMESSAGE m JOIN ZWACHATSESSION s ON s.Z_PK = m.ZCHATSESSION LEFT JOIN ZWAGROUPMEMBER g ON g.Z_PK = m.ZGROUPMEMBER
             WHERE s.ZCONTACTJID = ?1 AND m.ZMESSAGEDATE > 0 AND {WHATSAPP_MONTH} = ?2 ORDER BY m.ZMESSAGEDATE, m.Z_PK"
        ))?;
        let mut rows = find.query([chat, month])?;
        let (mut lines, mut name, mut last) = (Vec::new(), String::new(), 0.0);
        while let Some(row) = rows.next()? {
            let text = one_line(&row.get::<_, String>(0)?);
            if text.is_empty() {
                continue;
            }
            last = row.get(2)?;
            name = row.get(3)?;
            let number = |jid: &str| jid.split('@').next().unwrap_or(jid).to_string();
            let who = match (row.get::<_, i64>(1)?, row.get(5)?) {
                (1, _) => "Me".to_string(),
                (_, true) => number(&row.get::<_, String>(4)?),
                _ if name.is_empty() => number(chat),
                _ => name.clone(),
            };
            lines.push(format!("- [{}] **{who}**: {text}", minute(last)));
        }
        let shown = if name.is_empty() { chat.split('@').next().unwrap_or(chat) } else { &name };
        Ok(conversation("WhatsApp", shown, month, lines, last))
    }
}

// ---- Reminders ----

fn reminders(db: &Connection, out: &mut BTreeMap<String, Text>) -> Result<()> {
    let columns = Columns::of(db, "ZREMCDREMINDER")?;
    if columns.0.is_empty() {
        return Err(ConnectorError::failed("Copying reminders needs macOS 13 or newer."));
    }
    columns.need("Reminders", &["ZTITLE", "ZLIST", "ZCOMPLETED"])?;
    let mut lists = db.prepare("SELECT Z_PK, COALESCE(ZNAME, 'Reminders'), COALESCE(ZCKIDENTIFIER, Z_PK) FROM ZREMCDBASELIST WHERE COALESCE(ZMARKEDFORDELETION, 0) = 0")?;
    let lists = lists.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get_ref(2)?.as_str().map(str::to_string).unwrap_or_default())))?;
    let mut find = db.prepare(&format!(
        "SELECT r.Z_PK, COALESCE(r.ZTITLE, ''), COALESCE(r.ZNOTES, ''), COALESCE(r.ZCOMPLETED, 0), {}, {}, {}, {}
         FROM ZREMCDREMINDER r WHERE r.ZLIST = ?1 AND COALESCE(r.ZMARKEDFORDELETION, 0) = 0 ORDER BY 4, r.Z_PK",
        columns.first("r", &["ZDUEDATE"], "0"),
        columns.first("r", &["ZALLDAY"], "0"),
        columns.first("r", &["ZPRIORITY"], "0"),
        columns.first("r", &["ZPARENTREMINDER"], "0"),
    ))?;
    for list in lists {
        let (key, name, identifier) = list?;
        let mut lines: Vec<(i64, i64, String)> = Vec::new();
        let mut rows = find.query([key])?;
        while let Some(row) = rows.next()? {
            let (title, notes): (String, String) = (one_line(&row.get::<_, String>(1)?), one_line(&row.get::<_, String>(2)?));
            let mut line = format!("- [{}] {title}", if row.get::<_, i64>(3)? != 0 { 'x' } else { ' ' });
            if let Some(due) = apple_time(row.get(4)?) {
                line += &format!(" (due {})", due.format(if row.get::<_, i64>(5)? != 0 { "%Y-%m-%d" } else { "%Y-%m-%d %H:%M" }));
            }
            line += match row.get::<_, i64>(6)? {
                1..=4 => " [high]",
                5 => " [medium]",
                6..=9 => " [low]",
                _ => "",
            };
            if !notes.is_empty() {
                line += &format!(": {notes}");
            }
            lines.push((row.get(0)?, row.get(7)?, line));
        }
        let mut body = String::new();
        let ids: HashSet<i64> = lines.iter().map(|l| l.0).collect();
        for (id, _, line) in lines.iter().filter(|l| !ids.contains(&l.1)) {
            body += &format!("{line}\n");
            for (.., sub) in lines.iter().filter(|l| l.1 == *id) {
                body += &format!("  {sub}\n");
            }
        }
        out.insert(
            format!("reminders:{}", if identifier.is_empty() { key.to_string() } else { identifier }),
            Text {
                title: name,
                folder: "Reminders".into(),
                body: if body.is_empty() { "No reminders in this list.".into() } else { body },
                tags: vec!["reminders".into()],
                category: "reminders",
                ..Default::default()
            },
        );
    }
    Ok(())
}

// ---- Things ----

/// Things packs a day into one number: year, month and day in their own bits.
fn things_day(raw: i64) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt((raw >> 16) as i32, (raw >> 12 & 0xf) as u32, (raw >> 7 & 0x1f) as u32).filter(|_| raw > 0)
}

fn things(db: &Connection) -> Result<BTreeMap<String, Text>> {
    let columns = Columns::of(db, "TMTask")?;
    columns.need("Things", &["uuid", "title", "type", "status", "start", "area", "project"])?;
    let (heading, start, deadline, order) = (
        columns.first("t", &["heading", "actionGroup"], "NULL"),
        columns.first("t", &["startDate"], "0"),
        columns.first("t", &["deadline", "dueDate"], "0"),
        if columns.0.contains("index") { "t.\"index\"" } else { "0" },
    );
    let mut steps: HashMap<String, Vec<String>> = HashMap::new();
    if !Columns::of(db, "TMChecklistItem")?.0.is_empty() {
        let mut find = db.prepare("SELECT task, COALESCE(title, ''), COALESCE(status, 0) FROM TMChecklistItem WHERE task IS NOT NULL ORDER BY \"index\"")?;
        for row in find.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))? {
            let (task, title, status) = row?;
            steps.entry(task).or_default().push(format!("  - [{}] {}", if status == 3 { 'x' } else { ' ' }, one_line(&title)));
        }
    }
    let mut out: BTreeMap<String, Text> = BTreeMap::new();
    let page = |title: &str, folder: &str, body: String| Text { title: title.into(), folder: folder.into(), body, tags: vec!["things".into()], category: "tasks", ..Default::default() };
    // Projects and areas are pages, also when they are empty.
    let mut find = db.prepare("SELECT uuid, COALESCE(title, ''), COALESCE(notes, '') FROM TMTask WHERE type = 1 AND COALESCE(trashed, 0) = 0 AND COALESCE(status, 0) <> 2")?;
    for row in find.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))? {
        let (uuid, title, notes) = row?;
        let notes = if notes.trim().is_empty() { String::new() } else { format!("{}\n\n", notes.trim()) };
        out.insert(format!("things3:{uuid}"), page(if title.is_empty() { "Untitled project" } else { &title }, "Things/Projects", notes));
    }
    let mut find = db.prepare("SELECT uuid, COALESCE(title, '') FROM TMArea")?;
    for row in find.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (uuid, title) = row?;
        out.insert(format!("things3:{uuid}"), page(if title.is_empty() { "Untitled area" } else { &title }, "Things/Areas", String::new()));
    }
    let mut find = db.prepare(&format!(
        "SELECT t.uuid, COALESCE(t.title, ''), COALESCE(t.notes, ''), COALESCE(t.status, 0), COALESCE(t.start, 0), {start}, {deadline}, COALESCE(t.project, h.project, t.area), COALESCE(h.title, '')
         FROM TMTask t LEFT JOIN TMTask h ON h.uuid = {heading}
         WHERE t.type = 0 AND COALESCE(t.trashed, 0) = 0 AND COALESCE(t.status, 0) IN (0, 3) ORDER BY COALESCE(t.status, 0), COALESCE(h.title, ''), {order}, t.uuid"
    ))?;
    let mut rows = find.query([])?;
    let mut heads: HashMap<String, String> = HashMap::new();
    while let Some(row) = rows.next()? {
        let (uuid, title, notes): (String, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
        let done = row.get::<_, i64>(3)? == 3;
        let day = |i| row.get::<_, f64>(i).ok().and_then(|raw| things_day(raw as i64));
        let mut line = format!("- [{}] {}", if done { 'x' } else { ' ' }, one_line(&title));
        if let Some(due) = day(6) {
            line += &format!(" (due {due})");
        } else if let Some(start) = day(5) {
            line += &format!(" (from {start})");
        }
        if !notes.trim().is_empty() {
            line += &format!(": {}", one_line(&notes));
        }
        let (loose, name) = if row.get::<_, i64>(4)? == 0 { ("things3:inbox", "Inbox") } else { ("things3:none", "Without a project") };
        let place = row.get::<_, Option<String>>(7)?.map_or_else(|| loose.to_string(), |p| format!("things3:{p}"));
        if !out.contains_key(&place) {
            if place != loose {
                // The project was deleted or cancelled, and its to-dos went with it.
                continue;
            }
            out.insert(place.clone(), page(name, "Things", String::new()));
        }
        let text = out.get_mut(&place).expect("just added");
        let head: String = row.get(8)?;
        if !done && !head.is_empty() && heads.get(&place) != Some(&head) {
            text.body += &format!("\n## {}\n\n", one_line(&head));
            heads.insert(place, head);
        }
        text.body += &format!("{line}\n");
        for step in steps.get(&uuid).into_iter().flatten() {
            text.body += &format!("{step}\n");
        }
    }
    for text in out.values_mut().filter(|t| t.body.trim().is_empty()) {
        text.body = "No to-dos here.".into();
    }
    Ok(out)
}

// ---- Podcasts ----

fn podcasts(db: &Connection) -> Result<BTreeMap<String, Text>> {
    let columns = Columns::of(db, "ZMTPODCAST")?;
    columns.need("Podcasts", &["ZTITLE", "ZSUBSCRIBED"])?;
    let mut out = BTreeMap::new();
    let page = |title: String, body: String| Text { title, folder: "Podcasts".into(), body, tags: vec!["podcasts".into()], category: "podcasts", ..Default::default() };
    let author = columns.first("p", &["ZAUTHOR"], "''");
    let mut find = db.prepare(&format!("SELECT p.ZTITLE, {author} FROM ZMTPODCAST p WHERE p.ZTITLE IS NOT NULL AND p.ZSUBSCRIBED = 1 ORDER BY p.ZTITLE COLLATE NOCASE, p.Z_PK"))?;
    let shows = find.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if !shows.is_empty() {
        let line = |(title, author): &(String, String)| if author.trim().is_empty() { format!("- {title}") } else { format!("- {title}, {author}") };
        out.insert("podcasts:followed".into(), page("Podcasts I follow".into(), shows.iter().map(line).collect::<Vec<_>>().join("\n")));
    }
    let columns = Columns::of(db, "ZMTEPISODE")?;
    columns.need("Podcasts", &["ZTITLE", "ZLASTDATEPLAYED"])?;
    let (head, length) = (columns.first("e", &["ZPLAYHEAD"], "0"), columns.first("e", &["ZDURATION"], "0"));
    let mut find = db.prepare(&format!(
        "SELECT COALESCE(e.ZTITLE, 'Untitled episode'), COALESCE(p.ZTITLE, ''), e.ZLASTDATEPLAYED, {head}, {length}
         FROM ZMTEPISODE e LEFT JOIN ZMTPODCAST p ON p.Z_PK = e.ZPODCAST WHERE e.ZLASTDATEPLAYED > 0 ORDER BY e.ZLASTDATEPLAYED, e.Z_PK"
    ))?;
    let mut months: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut rows = find.query(params![])?;
    while let Some(row) = rows.next()? {
        let played: f64 = row.get(2)?;
        let Some(when) = apple_time(played) else { continue };
        let (head, length): (f64, f64) = (row.get(3)?, row.get(4)?);
        let show: String = row.get(1)?;
        let show = if show.is_empty() { show } else { format!(", {show}") };
        // The app sets the play position back to 0 when an episode is finished.
        let share = if length > 0.0 && head > 0.0 { format!(" ({:.0}% played)", (head / length * 100.0).clamp(0.0, 100.0)) } else { String::new() };
        months.entry(when.format("%Y-%m").to_string()).or_default().push(format!("- [{}] {}{show}{share}", minute(played), row.get::<_, String>(0)?));
    }
    for (month, lines) in months {
        out.insert(format!("podcasts:{month}"), page(format!("Podcasts played in {month}"), lines.join("\n")));
    }
    Ok(out)
}
