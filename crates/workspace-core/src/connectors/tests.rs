//! Databases with the tables and columns the apps use today, as far as Mercury reads them,
//! written the way the apps write them: in write-ahead mode, with the app still open.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use chrono::{Local, TimeZone};
use flate2::Compression;
use flate2::write::GzEncoder;
use rusqlite::{Connection, params};
use tempfile::TempDir;

use super::*;

struct Setup {
    _dir: TempDir,
    data: PathBuf,
    vault: WorkspaceVault,
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    Setup { data, vault, _dir: dir }
}

#[test]
fn a_program_started_during_a_sync_does_not_hold_up_the_next_one() {
    let s = setup();
    let lock = alone(&s.vault).unwrap();
    assert!(alone(&s.vault).is_err_and(|e| e.kind == ErrorKind::Busy));
    // What a program that is just being started has of it.
    let copy = lock.0.try_clone().unwrap();
    drop(lock);
    assert!(alone(&s.vault).is_ok());
    drop(copy);
}

impl Setup {
    /// Reads one source. What the other app wrote is the same afterwards, byte for byte.
    fn sync(&self, id: &str, path: &Path) -> SyncConnectorReport {
        let before = bytes_below(&self.data);
        let report = sync_connector(&self.vault, id, Some(path.to_str().unwrap())).unwrap();
        assert!(bytes_below(&self.data) == before, "reading {id} changed the original");
        report
    }

    fn copies(&self, id: &str) -> Vec<NoteItem> {
        let mut notes: Vec<_> = self.vault.load_notes().into_iter().filter(|n| n.source_app.as_deref() == Some(id)).collect();
        notes.sort_by(|a, b| a.title.cmp(&b.title));
        notes
    }

    fn copy(&self, id: &str, title: &str) -> NoteItem {
        self.copies(id).into_iter().find(|n| n.title == title).unwrap_or_else(|| panic!("no {title} in {:?}", self.copies(id).iter().map(|n| &n.title).collect::<Vec<_>>()))
    }
}

/// Every file below a folder with its bytes; `None` for one that may not be opened.
fn bytes_below(folder: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) { all.extend(bytes_below(&path)) } else { all.insert(path.clone(), fs::read(&path).ok()); }
    }
    all
}

/// `added, updated, unchanged, removed`
fn counts(report: &SyncConnectorReport) -> [usize; 4] {
    [report.added, report.updated, report.unchanged, report.removed_stale]
}

/// The app's own connection. It stays open, so new rows are in the write-ahead log.
fn app(path: &Path, schema: &str) -> Connection {
    let db = Connection::open(path).unwrap();
    db.execute_batch(&format!("PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0; {schema}")).unwrap();
    db
}

/// Seconds since 2001 for a local time.
fn apple(year: i32, month: u32, day: u32, hour: u32) -> f64 {
    (Local.with_ymd_and_hms(year, month, day, hour, 0, 0).unwrap().timestamp() - 978_307_200) as f64
}

fn bytes_of(path: &Path) -> Vec<Vec<u8>> {
    ["", "-wal", "-shm"].iter().map(|end| fs::read(format!("{}{end}", path.display())).unwrap_or_default()).collect()
}

// ---- Apple Notes ----

fn varint(mut n: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
    out
}

fn number(field: u64, n: u64) -> Vec<u8> {
    [varint(field << 3), varint(n)].concat()
}

fn bytes(field: u64, data: &[u8]) -> Vec<u8> {
    [varint(field << 3 | 2), varint(data.len() as u64), data.to_vec()].concat()
}

/// Pieces of text with the fields that style them.
fn zdata(runs: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let text: String = runs.iter().map(|r| r.0).collect();
    let mut note = bytes(2, text.as_bytes());
    for (piece, style) in runs {
        note.extend(bytes(5, &[number(1, piece.encode_utf16().count() as u64), style.clone()].concat()));
    }
    let document = bytes(2, &[number(1, 0), number(2, 0), bytes(3, &note)].concat());
    let mut zip = GzEncoder::new(Vec::new(), Compression::default());
    zip.write_all(&[number(1, 0), document].concat()).unwrap();
    zip.finish().unwrap()
}

fn style(kind: u64) -> Vec<u8> {
    bytes(2, &number(1, kind))
}

fn plain(title: &str, body: &str) -> Vec<u8> {
    zdata(&[(&format!("{title}\n"), style(0)), (body, vec![])])
}

const NOTES: &str = "
    CREATE TABLE Z_PRIMARYKEY (Z_ENT INTEGER PRIMARY KEY, Z_NAME VARCHAR, Z_SUPER INTEGER, Z_MAX INTEGER);
    CREATE TABLE ZICCLOUDSYNCINGOBJECT (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZCRYPTOITERATIONCOUNT INTEGER,
        ZISPASSWORDPROTECTED INTEGER, ZMARKEDFORDELETION INTEGER, ZMINIMUMSUPPORTEDNOTESVERSION INTEGER, ZNEEDSINITIALFETCHFROMCLOUD INTEGER,
        ZACCOUNT INTEGER, ZACCOUNT2 INTEGER, ZACCOUNT7 INTEGER, ZISPINNED INTEGER, ZNOTEDATA INTEGER, ZFOLDER INTEGER, ZFOLDERTYPE INTEGER,
        ZPARENT INTEGER, ZCREATIONDATE1 TIMESTAMP, ZMODIFICATIONDATE1 TIMESTAMP, ZCREATIONDATE3 TIMESTAMP, ZSNIPPET VARCHAR,
        ZTITLE1 VARCHAR, ZTITLE2 VARCHAR, ZIDENTIFIER VARCHAR, ZTYPEUTI1 VARCHAR, ZALTTEXT VARCHAR);
    CREATE TABLE ZICNOTEDATA (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZNOTE INTEGER, ZCRYPTOINITIALIZATIONVECTOR BLOB, ZCRYPTOTAG BLOB, ZDATA BLOB);
    INSERT INTO ZICCLOUDSYNCINGOBJECT (Z_PK, Z_ENT, Z_OPT, ZTITLE2, ZIDENTIFIER, ZFOLDERTYPE, ZPARENT) VALUES
        (1, 15, 1, 'Notes', 'DefaultFolder-CloudKit', 0, NULL), (2, 15, 1, 'Boats', 'F-2', 0, NULL), (3, 15, 1, 'Sails', 'F-3', 0, 2),
        (4, 15, 1, 'Recently Deleted', 'TrashFolder-CloudKit', 1, NULL);";

fn add_note(db: &Connection, pk: i64, folder: i64, title: &str, data: Option<Vec<u8>>, when: f64) {
    db.execute(
        "INSERT INTO ZICCLOUDSYNCINGOBJECT (Z_PK, Z_ENT, Z_OPT, ZTITLE1, ZFOLDER, ZIDENTIFIER, ZCREATIONDATE3, ZMODIFICATIONDATE1, ZMARKEDFORDELETION, ZISPASSWORDPROTECTED, ZNOTEDATA)
         VALUES (?1, 12, 1, ?2, ?3, ?4, ?5, ?5, 0, 0, ?1)",
        params![pk, title, folder, format!("N-{pk}"), when],
    )
    .unwrap();
    db.execute("INSERT INTO ZICNOTEDATA (Z_PK, Z_ENT, Z_OPT, ZNOTE, ZDATA) VALUES (?1, 19, 1, ?1, ?2)", params![pk, data]).unwrap();
}

fn edit_note(db: &Connection, pk: i64, data: Vec<u8>, when: f64) {
    db.execute("UPDATE ZICNOTEDATA SET ZDATA = ?2, Z_OPT = Z_OPT + 1 WHERE Z_PK = ?1", params![pk, data]).unwrap();
    db.execute("UPDATE ZICCLOUDSYNCINGOBJECT SET ZMODIFICATIONDATE1 = ?2, Z_OPT = Z_OPT + 1 WHERE Z_PK = ?1", params![pk, when]).unwrap();
}

#[test]
fn apple_notes_full_incremental_edited_deleted_and_locked() {
    let s = setup();
    let path = s.data.join("NoteStore.sqlite");
    let db = app(&path, NOTES);
    let day = apple(2026, 1, 5, 9);
    add_note(&db, 11, 3, "Rigging", Some(plain("Rigging", "New ropes")), day);
    add_note(&db, 12, 1, "Shopping", Some(plain("Shopping", "Paint")), day);
    add_note(&db, 13, 1, "Secret", Some(vec![1, 2, 3]), day);
    db.execute("UPDATE ZICCLOUDSYNCINGOBJECT SET ZISPASSWORDPROTECTED = 1 WHERE Z_PK = 13", []).unwrap();
    add_note(&db, 14, 4, "Thrown away", Some(plain("Thrown away", "x")), day);
    add_note(&db, 15, 1, "Still in iCloud", None, day);
    let before = bytes_of(&path);

    let report = s.sync("apple_notes", &path);
    assert_eq!((counts(&report), report.locked, report.problems.len()), ([2, 0, 0, 0], 1, 1), "{report:?}");
    assert_eq!(report.message, "2 added, 0 updated, 0 removed. 1 locked note was not read. 1 item was skipped.");
    assert_eq!(bytes_of(&path), before, "the app's files are never touched");
    let rigging = s.copy("apple_notes", "Rigging");
    assert_eq!((rigging.folder.as_str(), rigging.body.trim()), ("Apple Notes/Boats/Sails", "New ropes"));
    assert!(!s.vault.load_notes().iter().any(|n| n.title == "Secret"));

    // Nothing but the changed note is written again.
    let untouched = fs::metadata(s.vault.root().join(&rigging.path)).unwrap().modified().unwrap();
    edit_note(&db, 12, plain("Shopping", "Paint and brushes"), day + 60.0);
    db.execute("UPDATE ZICNOTEDATA SET ZDATA = ?1 WHERE Z_PK = 15", [plain("Still in iCloud", "here now")]).unwrap();
    assert_eq!(counts(&s.sync("apple_notes", &path)), [1, 1, 1, 0]);
    assert_eq!(s.copy("apple_notes", "Shopping").body.trim(), "Paint and brushes");
    assert_eq!(fs::metadata(s.vault.root().join(&rigging.path)).unwrap().modified().unwrap(), untouched);
    let quiet = s.sync("apple_notes", &path);
    assert_eq!((counts(&quiet), quiet.message.as_str()), ([0, 0, 3, 0], "Nothing changed in Apple Notes."));

    // Deleted in Notes: first to its trash, later for good.
    db.execute("UPDATE ZICCLOUDSYNCINGOBJECT SET ZFOLDER = 4, Z_OPT = Z_OPT + 1 WHERE Z_PK = 11", []).unwrap();
    db.execute("DELETE FROM ZICCLOUDSYNCINGOBJECT WHERE Z_PK = 15", []).unwrap();
    assert_eq!(counts(&s.sync("apple_notes", &path)), [0, 0, 1, 2]);
    let trash = s.vault.list_trash();
    assert_eq!(trash.len(), 2);
    assert!(trash.iter().all(|t| t.deleted_by == "Apple Notes"));

    // Locked in Notes later: the copy goes too, and nothing of the new content is read.
    db.execute("UPDATE ZICCLOUDSYNCINGOBJECT SET ZISPASSWORDPROTECTED = 1, Z_OPT = Z_OPT + 1 WHERE Z_PK = 12", []).unwrap();
    add_note(&db, 16, 1, "Another", Some(plain("Another", "x")), day);
    assert_eq!(counts(&s.sync("apple_notes", &path)), [1, 0, 0, 1]);
    assert_eq!(s.copies("apple_notes").len(), 1);
}

#[test]
fn apple_notes_styles_become_markdown() {
    let item = |done: u64, indent: u64| bytes(2, &[number(1, 103), number(4, indent), bytes(5, &[bytes(1, b"id"), number(2, done)].concat())].concat());
    let data = zdata(&[
        ("Trip 🚢\n", style(0)),
        ("Before\n", style(1)),
        ("pack\n", item(1, 0)),
        ("socks\n", item(0, 1)),
        ("one\n", style(102)),
        ("two\n", style(102)),
        ("See ", vec![]),
        ("the site", bytes(9, b"https://example.com/a")),
        (" and \u{fffc}", bytes(12, &[bytes(1, b"TAG-1"), bytes(2, b"com.apple.notes.inlinetextattachment.hashtag")].concat())),
        ("\n\u{fffc}", bytes(12, &[bytes(1, b"T"), bytes(2, b"com.apple.notes.table")].concat())),
    ]);
    let text = "# Trip 🚢\n## Before\n- [x] pack\n  - [ ] socks\n1. one\n2. two\nSee [the site](https://example.com/a) and (attachment in Apple Notes)\n(table in Apple Notes)";
    assert_eq!(decode_apple_notes_zdata(&data).unwrap(), text);

    let s = setup();
    let path = s.data.join("NoteStore.sqlite");
    let db = app(&path, NOTES);
    add_note(&db, 11, 1, "Trip 🚢", Some(data), apple(2026, 1, 5, 9));
    db.execute("INSERT INTO ZICCLOUDSYNCINGOBJECT (Z_PK, ZIDENTIFIER, ZALTTEXT) VALUES (50, 'TAG-1', '#sailing')", []).unwrap();
    s.sync("apple_notes", &path);
    let note = s.copy("apple_notes", "Trip 🚢");
    assert!(note.body.contains("and #sailing\n") && note.tags.contains(&"sailing".to_string()), "{}", note.body);
    assert!(note.created.starts_with("2026-01-05T"));
}

// ---- Messages ----

const MESSAGES: &str = "
    CREATE TABLE handle (ROWID INTEGER PRIMARY KEY AUTOINCREMENT UNIQUE, id TEXT NOT NULL, country TEXT, service TEXT NOT NULL, uncanonicalized_id TEXT, person_centric_id TEXT);
    CREATE TABLE chat (ROWID INTEGER PRIMARY KEY AUTOINCREMENT, guid TEXT UNIQUE NOT NULL, style INTEGER, state INTEGER, account_id TEXT, properties BLOB, chat_identifier TEXT,
        service_name TEXT, room_name TEXT, account_login TEXT, is_archived INTEGER DEFAULT 0, last_addressed_handle TEXT, display_name TEXT, group_id TEXT, is_filtered INTEGER DEFAULT 0);
    CREATE TABLE message (ROWID INTEGER PRIMARY KEY AUTOINCREMENT, guid TEXT UNIQUE NOT NULL, text TEXT, replace INTEGER DEFAULT 0, service_center TEXT, handle_id INTEGER DEFAULT 0,
        subject TEXT, country TEXT, attributedBody BLOB, version INTEGER DEFAULT 0, type INTEGER DEFAULT 0, service TEXT, account TEXT, error INTEGER DEFAULT 0, date INTEGER,
        date_read INTEGER, date_delivered INTEGER, is_from_me INTEGER DEFAULT 0, item_type INTEGER DEFAULT 0, cache_has_attachments INTEGER DEFAULT 0,
        associated_message_guid TEXT, associated_message_type INTEGER DEFAULT 0, thread_originator_guid TEXT, date_retracted INTEGER DEFAULT 0, date_edited INTEGER DEFAULT 0);
    CREATE TABLE chat_message_join (chat_id INTEGER, message_id INTEGER, message_date INTEGER DEFAULT 0, PRIMARY KEY (chat_id, message_id));
    CREATE TABLE chat_handle_join (chat_id INTEGER, handle_id INTEGER, UNIQUE(chat_id, handle_id));
    INSERT INTO handle (ROWID, id, service) VALUES (1, '+15550001', 'iMessage'), (2, 'sam@example.com', 'iMessage');
    INSERT INTO chat (ROWID, guid, style, chat_identifier, service_name, display_name) VALUES
        (1, 'iMessage;-;+15550001', 45, '+15550001', 'iMessage', ''), (2, 'iMessage;+;chat900', 43, 'chat900', 'iMessage', 'Crew: north'),
        (3, 'SMS;-;+15550001', 45, '+15550001', 'SMS', '');";

/// An `NSAttributedString` as the system archives it.
fn attributed(text: &str) -> Vec<u8> {
    let mut out = b"\x04\x0bstreamtyped\x81\xe8\x03\x84\x01@\x84\x84\x84\x12NSAttributedString\x00\x84\x84\x08NSObject\x00\x85\x92\x84\x84\x84\x08NSString\x01\x94\x84\x01+".to_vec();
    match text.len() {
        n if n < 0x80 => out.push(n as u8),
        n => {
            out.push(0x81);
            out.extend((n as u16).to_le_bytes());
        }
    }
    out.extend(text.as_bytes());
    out.extend(b"\x86\x84\x02iI\x01\x05\x92\x84\x84\x84\x0cNSDictionary\x00");
    out
}

fn message(db: &Connection, chat: i64, from: Option<i64>, text: Option<&str>, rich: Option<Vec<u8>>, when: f64) -> i64 {
    let id: i64 = db.query_row("SELECT COALESCE(max(ROWID), 0) + 1 FROM message", [], |r| r.get(0)).unwrap();
    let date = when as i64 * 1_000_000_000;
    db.execute(
        "INSERT INTO message (guid, text, attributedBody, handle_id, date, is_from_me, service) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'iMessage')",
        params![format!("G-{id}"), text, rich, from.unwrap_or(0), date, from.is_none()],
    )
    .unwrap();
    db.execute("INSERT INTO chat_message_join VALUES (?1, ?2, ?3)", params![chat, id, date]).unwrap();
    id
}

#[test]
fn messages_full_incremental_edited_deleted_and_chosen() {
    let s = setup();
    let path = s.data.join("chat.db");
    let db = app(&path, MESSAGES);
    let day = apple(2026, 1, 14, 12);
    message(&db, 1, Some(1), Some("Is the boat ready?"), None, day);
    let long = "Yes, all of it. ".repeat(20);
    let mine = message(&db, 1, None, None, Some(attributed(&long)), day + 60.0);
    message(&db, 3, Some(1), Some("Sent as a text message"), None, day + 90.0);
    let reaction = message(&db, 1, Some(1), Some("Loved \u{201c}Yes\u{201d}"), None, day + 120.0);
    db.execute("UPDATE message SET associated_message_type = 2000 WHERE ROWID = ?1", [reaction]).unwrap();
    message(&db, 2, Some(2), Some("Meet at\nnoon"), None, day);
    message(&db, 2, Some(1), Some("\u{fffc}"), None, apple(2026, 2, 14, 12));

    assert_eq!(counts(&s.sync("imessage", &path)), [3, 0, 0, 0]);
    let chat = s.copy("imessage", "Messages with +15550001, 2026-01");
    let lines: Vec<&str> = chat.body.trim().lines().collect();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(lines[0], "- [2026-01-14 12:00] **+15550001**: Is the boat ready?");
    assert_eq!(lines[1], format!("- [2026-01-14 12:01] **Me**: {}", long.trim()));
    let crew = s.copy("imessage", "Messages with Crew: north, 2026-01");
    assert_eq!(crew.body.trim(), "- [2026-01-14 12:00] **sam@example.com**: Meet at noon");
    assert!(s.copy("imessage", "Messages with Crew: north, 2026-02").body.contains("(attachment)"));

    // One new message, one edited and one taken back.
    message(&db, 2, None, Some("See you"), None, apple(2026, 2, 15, 12));
    assert_eq!(counts(&s.sync("imessage", &path)), [0, 1, 2, 0]);
    db.execute("UPDATE message SET attributedBody = ?2, date_edited = ?3 WHERE ROWID = ?1", params![mine, attributed("Nearly"), (day as i64 + 600) * 1_000_000_000]).unwrap();
    db.execute("UPDATE message SET text = NULL, date_retracted = 1 WHERE text = 'Is the boat ready?'", []).unwrap();
    assert_eq!(counts(&s.sync("imessage", &path)), [0, 1, 2, 0]);
    let body = s.copy("imessage", "Messages with +15550001, 2026-01").body;
    assert!(body.contains("**Me**: Nearly") && !body.contains("ready"), "{body}");

    // A deleted conversation, then a choice of chats.
    db.execute_batch("DELETE FROM chat_message_join WHERE message_id = 6; DELETE FROM chat_message_join WHERE message_id = 7;").unwrap();
    assert_eq!(counts(&s.sync("imessage", &path)), [0, 0, 2, 1]);
    update_connector(&s.vault, "imessage", ConnectorUpdateInput { selected_chats: Some(vec![" crew ".into()]), ..Default::default() }).unwrap();
    assert_eq!(counts(&s.sync("imessage", &path)), [0, 0, 1, 1]);
    assert_eq!(s.copies("imessage").len(), 1);
}

// ---- Reminders ----

const REMINDERS: &str = "
    CREATE TABLE ZREMCDBASELIST (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZMARKEDFORDELETION INTEGER, ZISGROUP INTEGER, ZACCOUNT INTEGER, ZNAME VARCHAR, ZCKIDENTIFIER VARCHAR);
    CREATE TABLE ZREMCDREMINDER (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZALLDAY INTEGER, ZCOMPLETED INTEGER, ZFLAGGED INTEGER, ZMARKEDFORDELETION INTEGER,
        ZPRIORITY INTEGER, ZLIST INTEGER, ZPARENTREMINDER INTEGER, ZCOMPLETIONDATE TIMESTAMP, ZCREATIONDATE TIMESTAMP, ZDUEDATE TIMESTAMP, ZLASTMODIFIEDDATE TIMESTAMP,
        ZTITLE VARCHAR, ZNOTES VARCHAR, ZCKIDENTIFIER VARCHAR);";

#[test]
fn reminders_full_incremental_edited_and_deleted() {
    let s = setup();
    let db = app(&s.data.join("Data-1111.sqlite"), REMINDERS);
    let local = app(&s.data.join("Data-local.sqlite"), REMINDERS);
    db.execute_batch(&format!(
        "INSERT INTO ZREMCDBASELIST (Z_PK, Z_OPT, ZMARKEDFORDELETION, ZNAME, ZCKIDENTIFIER) VALUES (1, 1, 0, 'Boat', 'L-1'), (2, 1, 0, 'Home', 'L-2'), (3, 1, 1, 'Old', 'L-3');
         INSERT INTO ZREMCDREMINDER (Z_PK, Z_OPT, ZLIST, ZTITLE, ZCOMPLETED, ZPRIORITY, ZDUEDATE, ZALLDAY, ZNOTES, ZPARENTREMINDER, ZMARKEDFORDELETION) VALUES
            (1, 1, 1, 'Paint hull', 0, 1, {}, 1, 'two coats', NULL, 0), (2, 1, 1, 'Buy brushes', 0, 0, {}, 0, NULL, 1, 0),
            (3, 1, 1, 'Sand deck', 1, 5, NULL, 0, NULL, NULL, 0), (4, 1, 1, 'Gone', 0, 0, NULL, 0, NULL, NULL, 1);",
        apple(2026, 1, 20, 0),
        apple(2026, 1, 19, 9)
    ))
    .unwrap();
    local.execute("INSERT INTO ZREMCDBASELIST (Z_PK, Z_OPT, ZNAME, ZCKIDENTIFIER) VALUES (1, 1, 'On this Mac', 'L-9')", []).unwrap();

    assert_eq!(counts(&s.sync("apple_reminders", &s.data)), [3, 0, 0, 0]);
    let expected = "- [ ] Paint hull (due 2026-01-20) [high]: two coats\n  - [ ] Buy brushes (due 2026-01-19 09:00)\n- [x] Sand deck [medium]";
    assert_eq!(s.copy("apple_reminders", "Boat").body.trim(), expected);
    db.execute("UPDATE ZREMCDREMINDER SET ZCOMPLETED = 1, Z_OPT = 2 WHERE Z_PK = 1", []).unwrap();
    assert_eq!(counts(&s.sync("apple_reminders", &s.data)), [0, 1, 2, 0]);
    assert!(s.copy("apple_reminders", "Boat").body.contains("- [x] Paint hull"));
    db.execute("UPDATE ZREMCDBASELIST SET ZMARKEDFORDELETION = 1 WHERE Z_PK = 2", []).unwrap();
    assert_eq!(counts(&s.sync("apple_reminders", &s.data)), [0, 0, 2, 1]);
}

// ---- Things ----

const THINGS: &str = "
    CREATE TABLE TMArea (uuid TEXT PRIMARY KEY, title TEXT, visible INTEGER, \"index\" INTEGER, cachedTags BLOB, experimental BLOB);
    CREATE TABLE TMTag (uuid TEXT PRIMARY KEY, title TEXT, shortcut TEXT, usedDate REAL, parent TEXT, \"index\" INTEGER, experimental BLOB);
    CREATE TABLE TMTask (uuid TEXT PRIMARY KEY, leavesTombstone INTEGER, creationDate REAL, userModificationDate REAL, type INTEGER, status INTEGER, stopDate REAL, trashed INTEGER,
        title TEXT, notes TEXT, notesSync INTEGER, cachedTags BLOB, start INTEGER, startDate INTEGER, startBucket INTEGER, reminderTime INTEGER, lastReminderInteractionDate REAL,
        deadline INTEGER, deadlineSuppressionDate INTEGER, t2_deadlineOffset INTEGER, \"index\" INTEGER, todayIndex INTEGER, todayIndexReferenceDate INTEGER, area TEXT, project TEXT,
        heading TEXT, contact TEXT, untrashedLeafActionsCount INTEGER, openUntrashedLeafActionsCount INTEGER, checklistItemsCount INTEGER, openChecklistItemsCount INTEGER);
    CREATE TABLE TMChecklistItem (uuid TEXT PRIMARY KEY, userModificationDate REAL, creationDate REAL, title TEXT, status INTEGER, stopDate REAL, \"index\" INTEGER, task TEXT);
    INSERT INTO TMArea (uuid, title, \"index\") VALUES ('A1', 'Family', 0);
    INSERT INTO TMTask (uuid, type, status, trashed, title, start, startDate, deadline, \"index\", area, project, heading, notes) VALUES
        ('P1', 1, 0, 0, 'Refit', 1, NULL, NULL, 0, 'A1', NULL, NULL, 'Before summer'), ('H1', 2, 0, 0, 'Hull', 1, NULL, NULL, 0, NULL, 'P1', NULL, NULL),
        ('T1', 0, 0, 0, 'Paint', 1, 132800384, 132800640, 2, NULL, NULL, 'H1', NULL), ('T2', 0, 3, 0, 'Order paint', 1, NULL, NULL, 1, NULL, 'P1', NULL, NULL),
        ('T3', 0, 0, 0, 'Call the yard', 0, NULL, NULL, 0, NULL, NULL, NULL, NULL), ('T4', 0, 0, 0, 'Birthday', 1, NULL, NULL, 0, 'A1', NULL, NULL, 'cake'),
        ('T5', 0, 0, 1, 'Thrown away', 0, NULL, NULL, 0, NULL, NULL, NULL, NULL), ('T6', 0, 2, 0, 'Cancelled', 0, NULL, NULL, 0, NULL, NULL, NULL, NULL);
    INSERT INTO TMChecklistItem (uuid, title, status, \"index\", task) VALUES ('C1', 'Primer', 3, 0, 'T1'), ('C2', 'Top coat', 0, 1, 'T1');";

#[test]
fn things_full_incremental_edited_and_deleted() {
    let s = setup();
    let path = s.data.join("main.sqlite");
    let db = app(&path, THINGS);
    // 2026-03-09 and 2026-03-11, packed the way Things packs a day.
    let packed = |y: i64, m: i64, d: i64| y << 16 | m << 12 | d << 7;
    db.execute("UPDATE TMTask SET startDate = ?1, deadline = ?2 WHERE uuid = 'T1'", [packed(2026, 3, 9), packed(2026, 3, 11)]).unwrap();
    assert_eq!(counts(&s.sync("things3", &path)), [3, 0, 0, 0]);
    let refit = s.copy("things3", "Refit");
    assert_eq!(refit.folder, "Things/Projects");
    assert_eq!(refit.body.trim(), "Before summer\n\n\n## Hull\n\n- [ ] Paint (due 2026-03-11)\n  - [x] Primer\n  - [ ] Top coat\n- [x] Order paint");
    assert_eq!(s.copy("things3", "Inbox").body.trim(), "- [ ] Call the yard");
    assert_eq!(s.copy("things3", "Family").body.trim(), "- [ ] Birthday: cake");
    db.execute("UPDATE TMTask SET status = 3 WHERE uuid = 'T3'", []).unwrap();
    assert_eq!(counts(&s.sync("things3", &path)), [0, 1, 2, 0]);
    db.execute("UPDATE TMTask SET trashed = 1 WHERE uuid = 'P1'", []).unwrap();
    assert_eq!(counts(&s.sync("things3", &path)), [0, 0, 2, 1], "a deleted project takes its to-dos with it");
}

// ---- WhatsApp ----

const WHATSAPP: &str = "
    CREATE TABLE ZWACHATSESSION (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZARCHIVED INTEGER, ZHIDDEN INTEGER, ZMESSAGECOUNTER INTEGER, ZREMOVED INTEGER, ZSESSIONTYPE INTEGER,
        ZUNREADCOUNT INTEGER, ZGROUPINFO INTEGER, ZLASTMESSAGE INTEGER, ZLASTMESSAGEDATE TIMESTAMP, ZCONTACTJID VARCHAR, ZPARTNERNAME VARCHAR);
    CREATE TABLE ZWAGROUPMEMBER (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZISACTIVE INTEGER, ZISADMIN INTEGER, ZCHATSESSION INTEGER, ZCONTACTNAME VARCHAR, ZFIRSTNAME VARCHAR, ZMEMBERJID VARCHAR);
    CREATE TABLE ZWAMESSAGE (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZGROUPEVENTTYPE INTEGER, ZISFROMME INTEGER, ZMESSAGESTATUS INTEGER, ZMESSAGETYPE INTEGER, ZSTARRED INTEGER,
        ZCHATSESSION INTEGER, ZGROUPMEMBER INTEGER, ZMEDIAITEM INTEGER, ZPARENTMESSAGE INTEGER, ZMESSAGEDATE TIMESTAMP, ZSENTDATE TIMESTAMP, ZFROMJID VARCHAR, ZPUSHNAME VARCHAR,
        ZSTANZAID VARCHAR, ZTEXT VARCHAR, ZTOJID VARCHAR);
    INSERT INTO ZWACHATSESSION (Z_PK, Z_OPT, ZSESSIONTYPE, ZREMOVED, ZCONTACTJID, ZPARTNERNAME) VALUES (1, 1, 0, 0, '15550001@s.whatsapp.net', 'Sam'),
        (2, 1, 1, 0, '15550001-900@g.us', 'Crew'), (3, 1, 3, 0, 'status@broadcast', 'Status');
    INSERT INTO ZWAGROUPMEMBER (Z_PK, Z_OPT, ZCHATSESSION, ZCONTACTNAME, ZMEMBERJID) VALUES (1, 1, 2, 'Kim', '15550002@s.whatsapp.net'), (2, 1, 2, NULL, '15550003@s.whatsapp.net');";

#[test]
fn whatsapp_full_incremental_edited_and_deleted() {
    let s = setup();
    let path = s.data.join("ChatStorage.sqlite");
    let db = app(&path, WHATSAPP);
    let add = |pk: i64, chat: i64, mine: bool, member: Option<i64>, text: Option<&str>, when: f64| {
        db.execute("INSERT INTO ZWAMESSAGE (Z_PK, Z_OPT, ZCHATSESSION, ZISFROMME, ZGROUPMEMBER, ZTEXT, ZMESSAGEDATE, ZMESSAGETYPE) VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6, 0)", params![pk, chat, mine, member, text, when]).unwrap()
    };
    let day = apple(2026, 1, 14, 12);
    add(1, 1, false, None, Some("Hello"), day);
    add(2, 1, true, None, Some("Hi"), day + 60.0);
    add(3, 2, false, Some(1), Some("Tide is low"), day);
    add(4, 2, false, Some(2), Some("Again"), day + 60.0);
    add(5, 2, false, Some(2), None, day + 70.0);
    add(6, 3, false, None, Some("a status"), day);
    assert_eq!(counts(&s.sync("whatsapp", &path)), [2, 0, 0, 0]);
    assert_eq!(s.copy("whatsapp", "WhatsApp with Sam, 2026-01").body.trim(), "- [2026-01-14 12:00] **Sam**: Hello\n- [2026-01-14 12:01] **Me**: Hi");
    assert_eq!(s.copy("whatsapp", "WhatsApp with Crew, 2026-01").body.trim(), "- [2026-01-14 12:00] **Kim**: Tide is low\n- [2026-01-14 12:01] **15550003**: Again");
    db.execute("UPDATE ZWAMESSAGE SET ZTEXT = 'Tide is high', Z_OPT = 2 WHERE Z_PK = 3", []).unwrap();
    assert_eq!(counts(&s.sync("whatsapp", &path)), [0, 1, 1, 0]);
    assert!(s.copy("whatsapp", "WhatsApp with Crew, 2026-01").body.contains("Tide is high"));
    db.execute("DELETE FROM ZWAMESSAGE WHERE ZCHATSESSION = 1", []).unwrap();
    assert_eq!(counts(&s.sync("whatsapp", &path)), [0, 0, 1, 1]);
}

#[test]
fn a_restored_copy_is_brought_up_to_date_though_the_database_did_not_change_again() {
    let s = setup();
    let path = s.data.join("ChatStorage.sqlite");
    let db = app(&path, WHATSAPP);
    db.execute("INSERT INTO ZWAMESSAGE (Z_PK, Z_OPT, ZCHATSESSION, ZISFROMME, ZTEXT, ZMESSAGEDATE, ZMESSAGETYPE) VALUES (1, 1, 1, 0, 'Hello', ?1, 0)", [apple(2026, 1, 14, 12)]).unwrap();
    s.sync("whatsapp", &path);
    assert!(s.vault.delete_note(&s.copies("whatsapp")[0].id).unwrap());
    db.execute("UPDATE ZWAMESSAGE SET ZTEXT = 'Tide is high', Z_OPT = 2 WHERE Z_PK = 1", []).unwrap();
    s.sync("whatsapp", &path);
    assert!(s.copies("whatsapp").is_empty());
    s.vault.restore(&s.vault.list_trash()[0].id).unwrap();
    s.sync("whatsapp", &path);
    assert!(s.copies("whatsapp")[0].body.contains("Tide is high"));
}

// ---- Podcasts ----

const PODCASTS: &str = "
    CREATE TABLE ZMTPODCAST (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZSUBSCRIBED INTEGER, ZLASTDATEPLAYED TIMESTAMP, ZAUTHOR VARCHAR, ZFEEDURL VARCHAR, ZTITLE VARCHAR, ZUUID VARCHAR);
    CREATE TABLE ZMTEPISODE (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZPLAYCOUNT INTEGER, ZPLAYSTATE INTEGER, ZHASBEENPLAYED INTEGER, ZPODCAST INTEGER, ZDURATION FLOAT,
        ZLASTDATEPLAYED TIMESTAMP, ZPLAYHEAD FLOAT, ZPUBDATE TIMESTAMP, ZTITLE VARCHAR, ZUUID VARCHAR);
    INSERT INTO ZMTPODCAST (Z_PK, Z_OPT, ZSUBSCRIBED, ZTITLE, ZAUTHOR) VALUES (1, 1, 1, 'Sea stories', 'Kim'), (2, 1, 0, 'Not followed', 'x'), (3, 1, 1, 'Almanac', '');";

#[test]
fn podcasts_full_incremental_edited_and_deleted() {
    let s = setup();
    let path = s.data.join("MTLibrary.sqlite");
    let db = app(&path, PODCASTS);
    let add = |pk: i64, head: f64, length: Option<f64>, when: Option<f64>| {
        db.execute("INSERT INTO ZMTEPISODE (Z_PK, Z_OPT, ZPODCAST, ZTITLE, ZPLAYHEAD, ZDURATION, ZLASTDATEPLAYED) VALUES (?1, 1, 1, ?2, ?3, ?4, ?5)", params![pk, format!("Part {pk}"), head, length, when]).unwrap()
    };
    add(1, 300.0, Some(1200.0), Some(apple(2026, 1, 14, 8)));
    add(2, 0.0, None, Some(apple(2026, 2, 14, 8)));
    add(3, 0.0, Some(100.0), None);
    assert_eq!(counts(&s.sync("apple_podcasts", &path)), [3, 0, 0, 0]);
    assert_eq!(s.copy("apple_podcasts", "Podcasts I follow").body.trim(), "- Almanac\n- Sea stories, Kim");
    assert_eq!(s.copy("apple_podcasts", "Podcasts played in 2026-01").body.trim(), "- [2026-01-14 08:00] Part 1, Sea stories (25% played)");
    assert_eq!(s.copy("apple_podcasts", "Podcasts played in 2026-02").body.trim(), "- [2026-02-14 08:00] Part 2, Sea stories", "no invented share");
    db.execute("UPDATE ZMTEPISODE SET ZPLAYHEAD = 600 WHERE Z_PK = 1", []).unwrap();
    assert_eq!(counts(&s.sync("apple_podcasts", &path)), [0, 1, 2, 0]);
    db.execute("DELETE FROM ZMTEPISODE WHERE Z_PK = 2", []).unwrap();
    assert_eq!(counts(&s.sync("apple_podcasts", &path)), [0, 0, 2, 1]);
}

// ---- Folders ----

fn put(path: PathBuf, content: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

#[test]
fn obsidian_full_incremental_edited_and_deleted() {
    let s = setup();
    let root = s.data.join("Ship log");
    put(root.join("Plan.md"), "---\ntags: [boat, \"#refit\"]\naliases: [Plan B]\n---\nSee [[2026-01-05]] #wood\n");
    put(root.join("Daily/2026-01-05.md"), "Rain all day");
    put(root.join(".obsidian/app.json"), "{}");
    put(root.join(".trash/Old.md"), "old");
    put(root.join("Empty.md"), "");
    let report = s.sync("obsidian", &root);
    assert_eq!((counts(&report), report.skipped), ([2, 0, 0, 0], 1), "{report:?}");
    let plan = s.copy("obsidian", "Plan");
    assert_eq!((plan.folder.as_str(), plan.body.trim()), ("Obsidian/Ship log", "See [[2026-01-05]] #wood"));
    assert_eq!(plan.tags, ["obsidian", "boat", "refit", "wood"]);
    assert_eq!(s.copy("obsidian", "2026-01-05").folder, "Obsidian/Ship log/Daily");

    put(root.join("Plan.md"), "New text");
    fs::rename(root.join("Daily/2026-01-05.md"), root.join("Daily/.2026-01-05.md.icloud")).unwrap();
    let report = s.sync("obsidian", &root);
    assert_eq!(counts(&report), [0, 1, 1, 0], "a file that is only in the cloud was not deleted: {report:?}");
    assert!(report.problems[0].path.ends_with("Daily/2026-01-05.md"));
    fs::remove_file(root.join("Daily/.2026-01-05.md.icloud")).unwrap();
    assert_eq!(counts(&s.sync("obsidian", &root)), [0, 0, 2, 1]);

    // The account was signed out and the folder is empty.
    fs::remove_dir_all(&root).unwrap();
    fs::create_dir(&root).unwrap();
    let report = s.sync("obsidian", &root);
    assert_eq!((counts(&report), s.copies("obsidian").len()), ([0, 0, 0, 0], 1));
    assert!(report.problems[0].reason.starts_with("Obsidian is empty now. Your 1 copy"));
}

#[test]
fn folders_give_the_text_of_each_kind_of_file() {
    let s = setup();
    let root = s.data.join("Papers");
    put(root.join("a/readme.md"), "# Hi\ntext");
    put(root.join("list.csv"), "a,b\n1,2\n");
    put(root.join("wide.txt"), [0xff, 0xfe, b'H', 0, b'i', 0]);
    put(root.join("doc.rtf"), r"{\rtf1\ansi{\fonttbl{\f0 Helvetica;}}{\colortbl;\red0\green0\blue0;}\f0 Caf\'e9 \u8364 ?5\par second {\b bold}{\*\generator X;}}");
    put(root.join("page.html"), "<html><head><title>T</title><style>p{}</style></head><body><h1>Head &amp; tail</h1><p>One<br>two</p><ul><li>x</li></ul><script>no()</script></body></html>");
    put(root.join("doc.pdf"), include_bytes!("fixtures/hello.pdf"));
    put(root.join("broken.pdf"), "%PDF-1.4 nothing");
    put(root.join("photo.jpg"), [0u8; 10]);
    put(root.join("node_modules/x/readme.md"), "generated");
    put(s.vault.root().join("Notes/Own.md"), "mine");
    let setup = ConnectorUpdateInput { watched_folders: Some(vec![root.display().to_string(), s.vault.root().display().to_string()]), ..Default::default() };
    update_connector(&s.vault, "local_folders", setup).unwrap();
    let report = sync_connector(&s.vault, "local_folders", None).unwrap();
    assert_eq!((report.added, report.skipped), (6, 1), "{report:?}");
    assert_eq!(report.problems[0].reason, "The text of this PDF could not be read. It may be protected or damaged.");
    let body = |title: &str| s.copy("local_folders", title).body.trim().to_string();
    assert_eq!(body("wide"), "Hi");
    assert_eq!(body("doc"), "Café €5\nsecond bold", "of the RTF file, the PDF is a second note");
    assert_eq!(body("page"), "Head & tail\nOne\ntwo\n- x");
    assert_eq!(body("list"), "```csv\na,b\n1,2\n```");
    assert!(s.copies("local_folders").iter().any(|n| n.body.contains("Hello from a PDF")));
    assert_eq!(s.copy("local_folders", "readme").folder, "Folders/Papers/a");
}

// ---- What every connector shares ----

#[test]
fn a_missing_permission_names_the_switch() {
    let s = setup();
    let closed = s.data.join("closed");
    put(closed.join("NoteStore.sqlite"), "x");
    fs::set_permissions(closed.join("NoteStore.sqlite"), fs::Permissions::from_mode(0o000)).unwrap();
    // Root may read everything, so the reason is also checked from the error alone.
    let denied = io::Error::from(io::ErrorKind::PermissionDenied);
    let error = match sync_connector(&s.vault, "apple_notes", closed.join("NoteStore.sqlite").to_str()) {
        Err(e) if e.kind == ErrorKind::Permission => {
            let shown = list_connectors(&s.vault).into_iter().find(|c| c.id == "apple_notes").unwrap();
            assert_eq!((shown.last_error, shown.settings_path), (Some(e.message.clone()), e.settings_path.clone()));
            e
        }
        _ => ConnectorError::opening("Apple Notes", Path::new("x"), &denied, true),
    };
    assert_eq!(error.message, "macOS does not let Mercury read Apple Notes yet. Open System Settings > Privacy & Security > Full Disk Access, turn on Mercury, then sync again.");
    assert!(error.settings_url.unwrap().ends_with("Privacy_AllFiles"));
    let folder = ConnectorError::opening("Folders", Path::new("x"), &denied, false);
    assert_eq!(folder.settings_path.as_deref(), Some("System Settings > Privacy & Security > Files and Folders"));

    let missing = sync_connector(&s.vault, "whatsapp", s.data.join("none.sqlite").to_str()).unwrap_err();
    assert_eq!(missing.kind, ErrorKind::Missing);
    put(s.data.join("other.sqlite"), "not a database at all, but long enough to be looked at by SQLite as one maybe");
    assert_eq!(sync_connector(&s.vault, "whatsapp", s.data.join("other.sqlite").to_str()).unwrap_err().kind, ErrorKind::Failed);
    assert_eq!(sync_connector(&s.vault, "nothing", None).unwrap_err().kind, ErrorKind::Missing);
}

#[test]
fn a_person_can_edit_delete_lock_and_move_copies() {
    let s = setup();
    let root = s.data.join("Log");
    for name in ["Edited", "Deleted", "Locked", "Moved"] {
        put(root.join(format!("{name}.md")), "first");
    }
    s.sync("obsidian", &root);
    let id = |title: &str| s.copy("obsidian", title).id;
    s.vault.save_note(NoteEdit { id: Some(id("Edited")), body: Some("my own words".into()), ..Default::default() }).unwrap();
    s.vault.delete_note(&id("Deleted")).unwrap();
    let locked = id("Locked");
    s.vault.lock_note(&locked, "a long passphrase").unwrap();
    s.vault.move_note_folder(&id("Moved"), "Mine").unwrap();
    assert_eq!(counts(&s.sync("obsidian", &root)), [0, 0, 4, 0], "a deleted copy stays deleted");

    for name in ["Edited", "Locked", "Moved"] {
        put(root.join(format!("{name}.md")), "second text");
    }
    s.sync("obsidian", &root);
    assert_eq!(s.copy("obsidian", "Edited").body.trim(), "second text");
    let kept = s.vault.load_notes().into_iter().find(|n| n.title == "Edited (your edits)").unwrap();
    assert_eq!((kept.body.trim(), kept.source_app), ("my own words", None));
    let moved = s.copy("obsidian", "Moved");
    assert_eq!((moved.folder.as_str(), moved.body.trim()), ("Mine", "second text"));
    assert!(s.vault.unlock_note(&locked, "a long passphrase", false).unwrap().body.contains("first"));
    assert_eq!(s.copies("obsidian").len(), 3, "no second copy of the locked one");
}

#[test]
fn the_wal_is_read_and_other_vaults_start_from_the_beginning() {
    let s = setup();
    let path = s.data.join("MTLibrary.sqlite");
    let db = app(&path, PODCASTS);
    assert!(fs::metadata(path.with_extension("sqlite-wal")).unwrap().len() > 0);
    assert!(!String::from_utf8_lossy(&fs::read(&path).unwrap()).contains("Sea stories"), "the row is only in the log");
    assert_eq!(s.sync("apple_podcasts", &path).added, 1);
    drop(db);
    let snapshot = databases::snapshot("Podcasts", &path).unwrap();
    let copy = snapshot.dir.path().to_path_buf();
    assert_eq!(fs::metadata(&copy).unwrap().permissions().mode() & 0o777, 0o700, "only this person can read the copy");
    drop(snapshot);
    assert!(!copy.exists());

    // Another vault at the same place.
    fs::remove_dir_all(s.vault.root()).unwrap();
    fs::create_dir(s.vault.root()).unwrap();
    let again = WorkspaceVault::open_or_init(s.vault.root(), "New").unwrap();
    assert_eq!(sync_connector(&again, "apple_podcasts", path.to_str()).unwrap().added, 1);
}

#[test]
fn disconnecting_can_keep_or_remove_the_copies() {
    let s = setup();
    let path = s.data.join("MTLibrary.sqlite");
    let _db = app(&path, PODCASTS);
    s.sync("apple_podcasts", &path);
    let shown = || list_connectors(&s.vault).into_iter().find(|c| c.id == "apple_podcasts").unwrap();
    assert!(shown().enabled && shown().synced_count == 1 && shown().detected_on_disk);
    assert_eq!(disconnect_connector(&s.vault, "apple_podcasts", false).unwrap(), 0);
    assert!(!shown().enabled && shown().synced_count == 1);
    assert_eq!(counts(&s.sync("apple_podcasts", &path)), [0, 0, 1, 0], "connecting again finds the copies");
    update_connector(&s.vault, "apple_podcasts", ConnectorUpdateInput { paused: Some(true), ..Default::default() }).unwrap();
    assert_eq!(sync_connector(&s.vault, "apple_podcasts", None).unwrap_err().kind, ErrorKind::Paused);
    assert_eq!(disconnect_connector(&s.vault, "apple_podcasts", true).unwrap(), 1);
    assert_eq!((shown().synced_count, s.vault.list_trash().len()), (0, 1));
}

#[test]
fn a_file_changed_during_the_sync_is_read_next_time() {
    let s = setup();
    let root = s.data.join("Log");
    put(root.join("One.md"), "a");
    s.sync("obsidian", &root);
    let path = root.join("One.md");
    put(path.clone(), "b");
    fs::File::options().write(true).open(&path).unwrap().set_modified(SystemTime::now() + Duration::from_secs(5)).unwrap();
    assert_eq!(s.sync("obsidian", &root).updated, 1);
}

#[test]
fn a_note_without_its_text_was_not_deleted() {
    let s = setup();
    let path = s.data.join("NoteStore.sqlite");
    let db = app(&path, NOTES);
    let day = apple(2026, 1, 5, 9);
    add_note(&db, 11, 1, "Rigging", Some(plain("Rigging", "New ropes")), day);
    add_note(&db, 12, 1, "Shopping", Some(plain("Shopping", "Paint")), day);
    s.sync("apple_notes", &path);
    // Notes fetches the text from iCloud again and has only the entry until then.
    db.execute("DELETE FROM ZICNOTEDATA WHERE ZNOTE = 11", []).unwrap();
    db.execute("UPDATE ZICCLOUDSYNCINGOBJECT SET Z_OPT = Z_OPT + 1 WHERE Z_PK = 11", []).unwrap();
    let report = s.sync("apple_notes", &path);
    assert_eq!((counts(&report), report.problems.len(), s.copies("apple_notes").len()), ([0, 0, 1, 0], 1, 2), "{report:?}");
}

#[test]
fn edits_survive_disconnecting() {
    let s = setup();
    let root = s.data.join("Log");
    put(root.join("One.md"), "first");
    s.sync("obsidian", &root);
    s.vault.save_note(NoteEdit { id: Some(s.copy("obsidian", "One").id), body: Some("my own words".into()), ..Default::default() }).unwrap();
    disconnect_connector(&s.vault, "obsidian", false).unwrap();
    put(root.join("One.md"), "second text");
    s.sync("obsidian", &root);
    assert_eq!(s.copy("obsidian", "One").body.trim(), "second text");
    assert!(s.vault.load_notes().iter().any(|n| n.title == "One (your edits)" && n.body.trim() == "my own words"));
}

#[test]
fn a_title_chosen_by_a_person_stays() {
    let s = setup();
    let root = s.data.join("Log");
    put(root.join("One.md"), "first");
    s.sync("obsidian", &root);
    let rename = |title: &str| s.vault.save_note(NoteEdit { id: Some(s.copies("obsidian")[0].id.clone()), title: Some(title.into()), ..Default::default() }).unwrap();
    rename("Mine");
    for text in ["second", "third"] {
        put(root.join("One.md"), text);
        assert_eq!(s.sync("obsidian", &root).updated, 1);
        assert_eq!(s.copy("obsidian", "Mine").body.trim(), text);
    }
    assert_eq!(s.copies("obsidian").len(), 1);
    // A title nobody changed follows the app.
    rename("One");
    put(root.join("One.md"), "---\ntitle: Two\n---\nfourth");
    s.sync("obsidian", &root);
    assert_eq!(s.copy("obsidian", "Two").body.trim(), "fourth");
}

#[test]
fn one_empty_folder_of_several_keeps_its_copies() {
    let s = setup();
    let (home, away) = (s.data.join("Home"), s.data.join("Away"));
    for path in [home.join("a.txt"), home.join("b.txt"), away.join("c.txt"), away.join("in/d.txt")] {
        put(path, "text");
    }
    let folders = Some(vec![home.display().to_string(), away.display().to_string()]);
    update_connector(&s.vault, "local_folders", ConnectorUpdateInput { watched_folders: folders, ..Default::default() }).unwrap();
    let sync = || sync_connector(&s.vault, "local_folders", None).unwrap();
    assert_eq!(sync().added, 4);
    // One disk was unmounted. At the same time a file was deleted in the other folder.
    fs::remove_dir_all(&away).unwrap();
    fs::create_dir(&away).unwrap();
    fs::remove_file(home.join("b.txt")).unwrap();
    let report = sync();
    assert_eq!((report.removed_stale, s.copies("local_folders").len()), (1, 3), "{report:?}");
    assert!(report.problems[0].reason.contains("is empty now") && report.problems[0].path.ends_with("Away"), "{report:?}");
}

#[test]
fn an_unreadable_vault_file_never_leads_to_a_second_copy() {
    let s = setup();
    let root = s.data.join("Log");
    put(root.join("One.md"), "first");
    put(root.join("Two.md"), "first");
    s.sync("obsidian", &root);

    // The manifest says which vault the progress belongs to.
    let manifest = s.vault.root().join(".noura/workspace.yaml");
    let known = fs::read(&manifest).unwrap();
    fs::write(&manifest, [0xff, 0xfe]).unwrap();
    assert!(sync_connector(&s.vault, "obsidian", None).is_err());
    fs::write(&manifest, known).unwrap();

    let copy = s.vault.root().join(s.copy("obsidian", "One").path);
    let kept = fs::read(&copy).unwrap();
    fs::write(&copy, [0xff, 0xfe]).unwrap();
    s.vault.restart();
    put(root.join("One.md"), "second");
    put(root.join("Two.md"), "second");
    let report = s.sync("obsidian", &root);
    assert_eq!((counts(&report), report.skipped), ([0, 1, 0, 0], 1), "{report:?}");
    fs::write(&copy, kept).unwrap();
    assert_eq!(counts(&s.sync("obsidian", &root)), [0, 1, 1, 0], "{:?}", s.copies("obsidian"));
    assert_eq!(s.copies("obsidian").len(), 2);
}

#[test]
fn an_edit_made_during_the_sync_is_not_overwritten() {
    let s = setup();
    let root = s.data.join("Log");
    put(root.join("One.md"), "first");
    s.sync("obsidian", &root);
    let before = s.copy("obsidian", "One");
    s.vault.save_note(NoteEdit { id: Some(before.id.clone()), body: Some("typed just now".into()), ..Default::default() }).unwrap();
    let text = Text { title: "One".into(), body: "second".into(), ..Default::default() };
    assert!(matches!(save(&s.vault, "obsidian", "obsidian:Log/One.md", text, Some(&before), false), Err(FormatError::Conflict(_))));
    assert_eq!(s.copy("obsidian", "One").body.trim(), "typed just now");
}

#[test]
fn a_second_computer_with_the_same_vault_keeps_edits_and_copies() {
    let s = setup();
    let (first, second) = (s.data.join("first/Log"), s.data.join("second/Log"));
    for (root, own) in [(&first, "Here"), (&second, "There")] {
        put(root.join("One.md"), "text");
        put(root.join("Two.md"), "text");
        put(root.join(format!("{own}.md")), "text");
    }
    s.sync("obsidian", &first);
    let edit = |title: &str, to: Option<&str>, body: Option<&str>| s.vault.save_note(NoteEdit { id: Some(s.copy("obsidian", title).id), title: to.map(String::from), body: body.map(String::from), ..Default::default() }).unwrap();
    edit("One", None, Some("my own words"));
    edit("Two", Some("Mine"), None);
    // The other computer has the vault through a cloud folder, and knows nothing of this sync.
    fs::remove_file(progress_file(&s.vault, "obsidian")).unwrap();
    put(second.join("One.md"), "newer");
    put(second.join("Two.md"), "newer");
    let report = s.sync("obsidian", &second);
    assert_eq!(counts(&report), [1, 2, 0, 0], "{report:?}");
    let mut titles: Vec<String> = s.vault.load_notes().into_iter().filter(|n| n.body.contains("newer") || n.body.contains("own words") || n.title.contains("ere")).map(|n| n.title).collect();
    titles.sort();
    assert_eq!(titles, ["Here", "Mine", "One", "One (your edits)", "There"]);
    // The first computer reads the same newer text and has nothing to add.
    fs::remove_file(progress_file(&s.vault, "obsidian")).unwrap();
    assert_eq!(counts(&s.sync("obsidian", &second)), [0, 0, 3, 0]);
}

#[test]
fn choices_that_cannot_be_read_stop_a_sync() {
    let s = setup();
    let root = s.data.join("Log");
    put(root.join("One.md"), "first");
    s.sync("obsidian", &root);
    let file = s.vault.state_dir().join("connectors.json");
    fs::write(&file, "[{\"id\": \"obsid").unwrap();
    assert!(sync_connector(&s.vault, "obsidian", root.to_str()).unwrap_err().message.contains("damaged"));
    assert!(update_connector(&s.vault, "obsidian", Default::default()).is_err() && disconnect_connector(&s.vault, "obsidian", true).is_err());
    assert_eq!((fs::read_to_string(&file).unwrap().as_str(), s.copies("obsidian").len()), ("[{\"id\": \"obsid", 1));
}

#[test]
fn one_item_that_cannot_be_saved_does_not_lose_the_others() {
    let s = setup();
    let item = |id: &str, body: &str| (format!("x:{id}"), body.to_string(), Text { title: id.into(), folder: "X".into(), body: body.into(), category: "email", ..Default::default() });
    let send = |body: &str| save_account_items(&s.vault, "x", "X", vec![item("a", body), item("b", body)], &[]);
    assert_eq!(send("first").unwrap().added, 2);
    let path = s.vault.root().join(s.copy("x", "a").path);
    let kept = fs::read(&path).unwrap();
    fs::write(&path, [0xff, 0xfe]).unwrap();
    assert!(send("second").is_err());
    assert_eq!(s.copy("x", "b").body.trim(), "second");
    assert_eq!(account_items(&s.vault, "x"), BTreeMap::from([("x:a".into(), "first".into()), ("x:b".into(), "second".into())]));
    fs::write(&path, kept).unwrap();
    assert_eq!(send("second").unwrap().updated, 1);
}

#[test]
fn a_sync_that_read_its_progress_before_a_lock_does_not_write_the_name_back() {
    let s = setup();
    let root = s.data.join("Log");
    put(root.join("Quinceplum.md"), "first");
    s.sync("obsidian", &root);
    let stale = load_progress(&s.vault, "obsidian").unwrap();
    assert!(stale.items.keys().any(|reference| reference.contains("Quinceplum")));
    s.vault.lock_note(&s.copy("obsidian", "Quinceplum").id, "a long passphrase").unwrap();
    save_progress(&s.vault, "obsidian", &stale).unwrap();
    let kept = fs::read_to_string(progress_file(&s.vault, "obsidian")).unwrap();
    assert!(!kept.contains("Quinceplum"), "{kept}");
}

#[test]
fn sync_progress_that_cannot_be_read_is_reported_and_not_taken_for_none() {
    let s = setup();
    let root = s.data.join("Log");
    put(root.join("Plan.md"), "first");
    s.sync("obsidian", &root);
    let file = progress_file(&s.vault, "obsidian");
    let kept = fs::read(&file).unwrap();
    for broken in ["damaged", "a folder"] {
        fs::remove_file(&file).unwrap();
        match broken {
            "damaged" => fs::write(&file, "{ not").unwrap(),
            _ => fs::create_dir(&file).unwrap(),
        }
        assert!(load_progress(&s.vault, "obsidian").is_err(), "{broken}");
        assert!(sync_connector(&s.vault, "obsidian", root.to_str()).is_err(), "{broken}");
        match broken {
            "damaged" => fs::write(&file, &kept).unwrap(),
            _ => {
                fs::remove_dir(&file).unwrap();
                fs::write(&file, &kept).unwrap();
            }
        }
    }
    fs::remove_file(&file).unwrap();
    assert!(load_progress(&s.vault, "obsidian").is_ok());
}

#[test]
fn kept_copies_are_counted_listed_without_locked_ones_and_trashed_only_as_chosen() {
    let s = setup();
    let save = |title: &str, source: Option<&str>| {
        let edit = NoteEdit {
            title: Some(title.into()),
            body: Some("x".into()),
            source_app: source.map(Into::into),
            source_ref: Some(title.into()),
            ..Default::default()
        };
        s.vault.save_note(edit).unwrap().id
    };
    let (plan, secret) = (save("Plan", Some("gdrive")), save("Secret", Some("gdrive")));
    let (other, mine) = (save("Other", Some("notion")), save("Mine", None));
    s.vault.lock_note(&secret, "correct horse battery staple").unwrap();

    assert_eq!(source_copy_counts(&s.vault).get("gdrive"), Some(&2));
    let listed: Vec<String> = source_copies(&s.vault, "gdrive").into_iter().map(|copy| copy.title).collect();
    assert_eq!(listed, ["Plan"]);
    let chosen = [plan, secret.clone(), other.clone(), mine.clone()];
    assert_eq!(trash_source_copies(&s.vault, "gdrive", &chosen, "test").unwrap(), 1);
    let left: Vec<String> = s.vault.load_notes().into_iter().map(|note| note.id).collect();
    for kept in [&secret, &other, &mine] {
        assert!(left.contains(kept), "{left:?}");
    }
    assert!(source_copies(&s.vault, "gdrive").is_empty());
}

#[test]
fn what_was_forgotten_does_not_come_back_with_the_next_copy() {
    let s = setup();
    let root = s.data.join("Log");
    put(root.join("One.md"), "Claire Dubois signs.\nRent is due.");
    put(root.join("Two.md"), "Nothing about her.");
    s.sync("obsidian", &root);
    let term = crate::Term::new("claire dubois").unwrap();
    let copy = s.copy("obsidian", "One");
    let (places, locked) = s.vault.places_of(&term);
    assert_eq!((places.len(), places[0].kind, locked), (1, "copy", 0), "{places:?}");
    s.vault.keep_mark(&term.mark()).unwrap();
    s.vault.forget_place(&places[0].key, &term).unwrap();
    assert_eq!(s.vault.note(&copy.id).unwrap().body.trim(), "Rent is due.");
    put(root.join("One.md"), "Claire Dubois signs again.\nRent is paid.");
    put(root.join("Claire Dubois.md"), "A page about her.");
    s.sync("obsidian", &root);
    assert_eq!(s.copy("obsidian", "One").body.trim(), "Rent is paid.");
    assert_eq!(s.copies("obsidian").len(), 2, "{:?}", s.copies("obsidian"));
    assert!(s.vault.places_of(&term).0.is_empty());
}

#[test]
fn a_copy_that_was_left_unticked_keeps_its_lines() {
    let s = setup();
    let root = s.data.join("Log");
    put(root.join("One.md"), "Claire Dubois signs.\nRent is due.");
    s.sync("obsidian", &root);
    let term = crate::Term::new("claire dubois").unwrap();
    let copy = s.copy("obsidian", "One");
    let mut mark = term.mark();
    mark.kept = vec![copy.id.clone()];
    s.vault.keep_mark(&mark).unwrap();
    put(root.join("One.md"), "Claire Dubois signs again.\nRent is paid.");
    s.sync("obsidian", &root);
    assert_eq!(s.copy("obsidian", "One").body.trim(), "Claire Dubois signs again.\nRent is paid.");
}
