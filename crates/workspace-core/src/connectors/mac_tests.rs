//! Small invented data of the Mac, made here. Nothing on this computer is opened.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::{ConnectorUpdateInput, calendar_events, disconnect_connector, list_connectors, sync_connector, update_connector};
use crate::format::NoteItem;
use crate::vault::WorkspaceVault;

struct Setup {
    dir: tempfile::TempDir,
    vault: WorkspaceVault,
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    Setup { dir, vault }
}

impl Setup {
    fn copies(&self, id: &str) -> Vec<NoteItem> {
        let mut copies: Vec<NoteItem> = self.vault.load_notes().into_iter().filter(|n| n.source_app.as_deref() == Some(id)).collect();
        copies.sort_by(|a, b| a.title.cmp(&b.title));
        copies
    }

    /// Syncs twice, checks that the source is unchanged and that the second time adds nothing,
    /// then disconnects and removes the copies.
    fn as_the_other_sources(&self, id: &str, path: &Path, files: &[PathBuf], notes: usize) {
        let bytes = || files.iter().map(|f| fs::read(f).unwrap()).collect::<Vec<_>>();
        let before = bytes();
        let report = sync_connector(&self.vault, id, path.to_str()).unwrap();
        assert_eq!(report.added, notes, "{report:?}");
        let again = sync_connector(&self.vault, id, path.to_str()).unwrap();
        assert_eq!((again.added, again.updated, again.removed_stale), (0, 0, 0), "{again:?}");
        assert_eq!(self.copies(id).len(), notes);
        assert!(bytes() == before, "the source changed");
        let listed = list_connectors(&self.vault).into_iter().find(|c| c.id == id).unwrap();
        assert!(listed.enabled && listed.read_only && listed.synced_count == notes);
        update_connector(&self.vault, id, ConnectorUpdateInput { paused: Some(true), ..Default::default() }).unwrap();
        assert!(sync_connector(&self.vault, id, path.to_str()).is_err());
        assert_eq!(disconnect_connector(&self.vault, id, true).unwrap(), notes);
        assert!(self.copies(id).is_empty());
        assert!(!list_connectors(&self.vault).into_iter().find(|c| c.id == id).unwrap().enabled);
    }
}

fn database(path: &Path, schema: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    Connection::open(path).unwrap().execute_batch(schema).unwrap();
}

fn emlx(path: &Path, id: &str, subject: &str, body: &str) {
    let message = format!("Message-ID: <{id}@example.invalid>\r\nFrom: Nina Sand <nina@example.invalid>\r\nDate: Mon, 5 Jan 2026 14:30:00 +0100\r\nSubject: {subject}\r\n\r\n{body}\r\n");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("{}\n{message}<?xml version=\"1.0\"?><plist/>", message.len())).unwrap();
}

#[test]
fn mail_is_copied_once_without_junk() {
    let s = setup();
    let mail = s.dir.path().join("Mail");
    let inbox = mail.join("V10/A/INBOX.mbox/B/Data/Messages/1.emlx");
    let archive = mail.join("V10/A/Archive.mbox/C/Data/Messages/7.emlx");
    let junk = mail.join("V10/A/Junk.mbox/D/Data/Messages/2.emlx");
    emlx(&inbox, "one", "Harbour dues", "Paid in spring.");
    emlx(&archive, "one", "Harbour dues", "Paid in spring.");
    emlx(&junk, "two", "Win a boat", "no");
    sync_connector(&s.vault, "apple_mail", mail.to_str()).unwrap();
    let note = s.copies("apple_mail").remove(0);
    assert!(note.title == "Harbour dues" && note.folder.starts_with("Mail/"), "{note:?}");
    assert!(note.body.contains("From: Nina Sand <nina@example.invalid>") && note.body.contains("Paid in spring."), "{}", note.body);
    assert!(note.created.starts_with("2026-01-05"));
    disconnect_connector(&s.vault, "apple_mail", true).unwrap();
    s.as_the_other_sources("apple_mail", &mail, &[inbox, archive, junk], 1);
}

#[test]
fn a_calendar_gives_a_note_for_each_month_with_people_and_places() {
    let s = setup();
    let path = s.dir.path().join("Calendar.sqlitedb");
    // 2026-01-05 12:00 UTC in seconds since 2001.
    database(
        &path,
        "CREATE TABLE Calendar(ROWID INTEGER PRIMARY KEY, title TEXT);
         CREATE TABLE CalendarItem(ROWID INTEGER PRIMARY KEY, summary TEXT, description TEXT, start_date REAL, end_date REAL, all_day INTEGER, calendar_id INTEGER, location_id INTEGER);
         CREATE TABLE Location(ROWID INTEGER PRIMARY KEY, title TEXT);
         CREATE TABLE Participant(ROWID INTEGER PRIMARY KEY, owner_id INTEGER, identity_id INTEGER, email TEXT);
         CREATE TABLE Identity(ROWID INTEGER PRIMARY KEY, display_name TEXT);
         INSERT INTO Calendar VALUES (1, 'Boat');
         INSERT INTO Location VALUES (3, 'Pier four');
         INSERT INTO CalendarItem VALUES (1, 'Mooring review', 'Bring the chart', 789307200, 789310800, 0, 1, 3);
         INSERT INTO CalendarItem VALUES (2, 'Low water', NULL, 792000000, 792000000, 1, 1, NULL);
         INSERT INTO Identity VALUES (5, 'Omar Reef');
         INSERT INTO Participant VALUES (1, 1, 5, 'mailto:omar@example.invalid');",
    );
    sync_connector(&s.vault, "apple_calendar", path.to_str()).unwrap();
    let january = s.copies("apple_calendar").remove(0);
    assert_eq!(january.title, "Boat, 2026-01");
    for part in ["Mooring review", "Where: Pier four", "People: Omar Reef <omar@example.invalid>", "Bring the chart"] {
        assert!(january.body.contains(part), "{part} in {}", january.body);
    }
    disconnect_connector(&s.vault, "apple_calendar", true).unwrap();
    s.as_the_other_sources("apple_calendar", &path, std::slice::from_ref(&path), 2);
}

#[test]
fn the_calendar_says_what_comes_up_only_while_it_is_connected_and_is_left_as_it_was() {
    let s = setup();
    let path = s.dir.path().join("Calendar.sqlitedb");
    // 2026-01-05 12:00 UTC, as this database and as the rest of Mercury count it.
    let (then, now) = (789_307_200, 1_767_614_400_000_i64);
    // A whole day begins at midnight, here as on the Mac. Apple counts from 2001.
    let day = chrono::DateTime::from_timestamp_millis(now).unwrap().with_timezone(&chrono::Local).date_naive();
    let midnight = day.and_hms_opt(0, 0, 0).unwrap().and_local_timezone(chrono::Local).earliest().unwrap().timestamp();
    let (today, yesterday) = (midnight - 978_307_200, midnight - 978_307_200 - 86_400);
    database(
        &path,
        &format!(
            "CREATE TABLE Calendar(ROWID INTEGER PRIMARY KEY, title TEXT);
             CREATE TABLE CalendarItem(ROWID INTEGER PRIMARY KEY, summary TEXT, start_date REAL, calendar_id INTEGER, hidden INTEGER, all_day INTEGER);
             CREATE TABLE Participant(ROWID INTEGER PRIMARY KEY, owner_id INTEGER, email TEXT);
             CREATE TABLE OccurrenceCache(event_id INTEGER, occurrence_date REAL);
             INSERT INTO Calendar VALUES (1, 'Boat');
             INSERT INTO CalendarItem VALUES (1, 'Tide talk', {then} + 3600, 1, 0, 0);
             INSERT INTO CalendarItem VALUES (2, 'Weekly', {then} - 1209600, 1, 0, 0);
             INSERT INTO CalendarItem VALUES (3, 'Gone', {then} + 3600, 1, 1, 0);
             INSERT INTO CalendarItem VALUES (4, 'Long past', {then} - 86400, 1, 0, 0);
             INSERT INTO CalendarItem VALUES (5, 'Regatta', {today}, 1, 0, 1);
             INSERT INTO CalendarItem VALUES (6, 'Fair', {yesterday}, 1, 0, 1);
             INSERT INTO OccurrenceCache VALUES (2, {then} - 1209600);
             INSERT INTO OccurrenceCache VALUES (2, {then} + 7200);
             INSERT INTO Participant VALUES (1, 1, 'mailto:omar@example.invalid');"
        ),
    );
    let before = fs::read(&path).unwrap();
    // Not connected: nothing on this computer is opened.
    assert!(calendar_events(&s.vault, now - 3_600_000, now + 86_400_000).is_none());

    let set = |enabled, paused| {
        let input = ConnectorUpdateInput { enabled: Some(enabled), paused: Some(paused), custom_path: Some(path.to_str().unwrap().into()), ..Default::default() };
        update_connector(&s.vault, "apple_calendar", input).unwrap();
    };
    set(true, false);
    let coming = crate::brief::upcoming(&s.vault, true, now);
    assert!(coming.mac && coming.problem.is_empty(), "{coming:?}");
    let found: Vec<_> = coming.events.iter().map(|e| (e.title.as_str(), e.start - now)).collect();
    assert_eq!(found, [("Regatta", midnight * 1000 - now), ("Tide talk", 3_600_000), ("Weekly", 7_200_000)]);
    assert_eq!(coming.events[1].invited, ["omar@example.invalid"]);
    // A server's copy of the vault does not look at any Mac.
    assert!(crate::brief::upcoming(&s.vault, false, now).events.is_empty());

    set(true, true);
    assert!(calendar_events(&s.vault, now - 3_600_000, now + 86_400_000).is_none());
    assert_eq!(fs::read(&path).unwrap(), before, "the calendar changed");
    assert!(s.copies("apple_calendar").is_empty(), "looking ahead copies nothing");
}

#[test]
fn contacts_of_every_account_are_one_note_each() {
    let s = setup();
    let folder = s.dir.path().join("AddressBook");
    let schema = |first: &str, id: &str| {
        format!(
            "CREATE TABLE ZABCDRECORD(Z_PK INTEGER PRIMARY KEY, ZFIRSTNAME TEXT, ZLASTNAME TEXT, ZORGANIZATION TEXT, ZJOBTITLE TEXT, ZUNIQUEID TEXT);
             CREATE TABLE ZABCDEMAILADDRESS(Z_PK INTEGER PRIMARY KEY, ZOWNER INTEGER, ZADDRESS TEXT);
             CREATE TABLE ZABCDPHONENUMBER(Z_PK INTEGER PRIMARY KEY, ZOWNER INTEGER, ZFULLNUMBER TEXT);
             CREATE TABLE ZABCDNOTE(Z_PK INTEGER PRIMARY KEY, ZCONTACT INTEGER, ZTEXT TEXT);
             INSERT INTO ZABCDRECORD VALUES (1, '{first}', 'Sand', 'Sail Loft', 'Maker', '{id}');
             INSERT INTO ZABCDRECORD VALUES (2, NULL, NULL, NULL, NULL, 'group');
             INSERT INTO ZABCDEMAILADDRESS VALUES (1, 1, '{first}@example.invalid');
             INSERT INTO ZABCDPHONENUMBER VALUES (1, 1, '+00 555 0100');
             INSERT INTO ZABCDNOTE VALUES (1, 1, 'Likes tide tables');"
        )
    };
    let own = folder.join("AddressBook-v22.abcddb");
    let account = folder.join("Sources/X/AddressBook-v22.abcddb");
    database(&own, &schema("Nina", "p1"));
    database(&account, &schema("Omar", "p2"));
    sync_connector(&s.vault, "contacts", folder.to_str()).unwrap();
    let nina = s.copies("contacts").remove(0);
    assert_eq!(nina.title, "Nina Sand");
    for part in ["Works at: Sail Loft", "Role: Maker", "Mail: Nina@example.invalid", "Phone: +00 555 0100", "Likes tide tables"] {
        assert!(nina.body.contains(part), "{part} in {}", nina.body);
    }
    disconnect_connector(&s.vault, "contacts", true).unwrap();
    s.as_the_other_sources("contacts", &folder, &[own, account], 2);
}

enum Plist {
    Text(&'static str),
    List(Vec<Plist>),
    Map(Vec<(&'static str, Plist)>),
}

/// Writes a binary property list, as Safari does.
fn plist(root: Plist) -> Vec<u8> {
    fn add(value: Plist, objects: &mut Vec<Vec<u8>>) -> usize {
        let at = objects.len();
        objects.push(Vec::new());
        let head = |kind: u8, count: usize| if count < 15 { vec![kind << 4 | count as u8] } else { vec![kind << 4 | 15, 0x11, (count >> 8) as u8, count as u8] };
        let refs = |ids: Vec<usize>| ids.into_iter().flat_map(|id| (id as u16).to_be_bytes()).collect::<Vec<_>>();
        let bytes = match value {
            Plist::Text(text) => [head(5, text.len()), text.as_bytes().to_vec()].concat(),
            Plist::List(list) => {
                let count = list.len();
                let ids = list.into_iter().map(|v| add(v, objects)).collect();
                [head(10, count), refs(ids)].concat()
            }
            Plist::Map(map) => {
                let count = map.len();
                let (mut keys, mut values) = (Vec::new(), Vec::new());
                for (key, value) in map {
                    keys.push(add(Plist::Text(key), objects));
                    values.push(add(value, objects));
                }
                [head(13, count), refs(keys), refs(values)].concat()
            }
        };
        objects[at] = bytes;
        at
    }
    let mut objects = Vec::new();
    add(root, &mut objects);
    let mut out = b"bplist00".to_vec();
    let mut offsets = Vec::new();
    for object in &objects {
        offsets.extend((out.len() as u32).to_be_bytes());
        out.extend(object);
    }
    let table = out.len() as u64;
    out.extend(offsets);
    out.extend([0, 0, 0, 0, 0, 0, 4, 2]);
    for number in [objects.len() as u64, 0, table] {
        out.extend(number.to_be_bytes());
    }
    out
}

fn leaf(title: &'static str, address: &'static str, preview: Option<&'static str>) -> Plist {
    let mut map = vec![("WebBookmarkType", Plist::Text("WebBookmarkTypeLeaf")), ("URLString", Plist::Text(address)), ("URIDictionary", Plist::Map(vec![("title", Plist::Text(title))]))];
    if let Some(preview) = preview {
        map.push(("ReadingList", Plist::Map(vec![("PreviewText", Plist::Text(preview))])));
    }
    Plist::Map(map)
}

fn list(title: &'static str, children: Vec<Plist>) -> Plist {
    Plist::Map(vec![("WebBookmarkType", Plist::Text("WebBookmarkTypeList")), ("Title", Plist::Text(title)), ("Children", Plist::List(children))])
}

#[test]
fn safari_gives_its_reading_list_and_bookmarks() {
    let s = setup();
    let path = s.dir.path().join("Bookmarks.plist");
    let bookmarks = list(
        "",
        vec![
            list("BookmarksBar", vec![leaf("Tides", "https://example.org/tides", None), leaf("Script", "javascript:alert(1)", None)]),
            list("com.apple.ReadingList", vec![leaf("Knots", "https://example.org/knots", Some("How to tie a bowline"))]),
        ],
    );
    fs::write(&path, plist(bookmarks)).unwrap();
    sync_connector(&s.vault, "safari", path.to_str()).unwrap();
    let copies = s.copies("safari");
    assert_eq!(copies.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["Bookmarks, Favourites", "Knots"]);
    assert_eq!(copies[0].body.trim(), "- Tides: <https://example.org/tides>");
    assert!(copies[1].body.contains("How to tie a bowline"));
    disconnect_connector(&s.vault, "safari", true).unwrap();
    s.as_the_other_sources("safari", &path, std::slice::from_ref(&path), 2);

    fs::write(&path, b"bplist00 damaged").unwrap();
    update_connector(&s.vault, "safari", ConnectorUpdateInput { paused: Some(false), ..Default::default() }).unwrap();
    assert!(sync_connector(&s.vault, "safari", path.to_str()).is_err());
}

#[test]
fn a_health_export_gives_a_summary_for_each_month() {
    let s = setup();
    let record = |kind: &str, source: &str, day: &str, value: &str, unit: &str| {
        format!(" <Record type=\"HKQuantityTypeIdentifier{kind}\" sourceName=\"{source}\" unit=\"{unit}\" startDate=\"{day} 07:00:00 +0100\" endDate=\"{day} 07:30:00 +0100\" value=\"{value}\"/>\n")
    };
    let xml = format!(
        "<?xml version=\"1.0\"?>\n<HealthData>\n{}{}{}{}{} <Workout workoutActivityType=\"HKWorkoutActivityTypeRowing\" duration=\"42\" startDate=\"2026-01-06 07:00:00 +0100\">\n </Workout>\n</HealthData>\n",
        record("StepCount", "Phone", "2026-01-05", "4000", "count"),
        record("StepCount", "Watch", "2026-01-05", "5000", "count"),
        record("StepCount", "Watch", "2026-01-06", "3000", "count"),
        record("HeartRate", "Watch", "2026-01-05", "60", "count/min"),
        record("HeartRate", "Watch", "2026-02-01", "70", "count/min"),
    );
    let path = s.dir.path().join("export.xml");
    fs::write(&path, xml).unwrap();
    sync_connector(&s.vault, "apple_health", path.to_str()).unwrap();
    let january = s.copies("apple_health").remove(0);
    assert_eq!(january.title, "Health, 2026-01");
    for part in ["StepCount: 4000 count a day on 2 days, 8000 count in all", "HeartRate: average 60 count/min", "Workout Rowing: 1 times, 42 minutes in all"] {
        assert!(january.body.contains(part), "{part} in {}", january.body);
    }
    disconnect_connector(&s.vault, "apple_health", true).unwrap();
    s.as_the_other_sources("apple_health", &path, std::slice::from_ref(&path), 2);
}

#[test]
fn junk_trash_and_drafts_are_left_out_under_their_names_in_other_languages() {
    let s = setup();
    let mail = s.dir.path().join("Mail");
    emlx(&mail.join("V10/A/INBOX.mbox/1.emlx"), "kept", "Harbour dues", "Paid.");
    // The last two are written with their accents apart, as the disk may hand them over.
    let left = ["Corbeille", "Courrier indésirable", "Brouillons", "Éléments supprimés", "Papelera", "Lixeira", "Borradores", "Gelöschte Objekte", "Entwürfe", "Bozze", "Cestino", "Prullenmand", "Boi\u{302}te d’envoi", "E\u{301}le\u{301}ments supprime\u{301}s"];
    for (n, mailbox) in left.iter().enumerate() {
        emlx(&mail.join(format!("V10/A/{mailbox}.mbox/1.emlx")), &format!("left{n}"), &format!("Left {mailbox}"), "no");
    }
    sync_connector(&s.vault, "apple_mail", mail.to_str()).unwrap();
    let titles: Vec<String> = s.copies("apple_mail").into_iter().map(|n| n.title).collect();
    assert_eq!(titles, ["Harbour dues"]);
}

#[cfg(unix)]
#[test]
fn a_message_that_cannot_be_read_for_a_moment_keeps_its_copy() {
    use std::os::unix::fs::PermissionsExt;
    let s = setup();
    let mail = s.dir.path().join("Mail");
    let message = mail.join("V10/A/INBOX.mbox/1.emlx");
    emlx(&message, "one", "Harbour dues", "Paid.");
    emlx(&mail.join("V10/A/INBOX.mbox/2.emlx"), "two", "Mooring", "Booked.");
    let shut = mail.join("V10/A/Archive.mbox");
    emlx(&shut.join("3.emlx"), "three", "Old tides", "Noted.");
    sync_connector(&s.vault, "apple_mail", mail.to_str()).unwrap();
    fs::set_permissions(&message, fs::Permissions::from_mode(0o000)).unwrap();
    let one = sync_connector(&s.vault, "apple_mail", mail.to_str());
    fs::set_permissions(&message, fs::Permissions::from_mode(0o644)).unwrap();
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();
    let folder = sync_connector(&s.vault, "apple_mail", mail.to_str());
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!((one.unwrap().removed_stale, folder.unwrap().removed_stale), (0, 0));
    assert_eq!(s.copies("apple_mail").len(), 3);
}
