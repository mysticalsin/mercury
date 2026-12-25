//! Anything goes in: words, mail, calendar files, ZIPs, documents, pictures and web pages. All
//! people and places here are invented.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;

use crew_core::capture::{self, FOLDER};
use crew_core::{Config, Store, actions, workspaces};
use workspace_core::WorkspaceVault;

fn vault() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    (dir, vault)
}

fn found(vault: &WorkspaceVault, word: &str) -> Vec<String> {
    vault.search(word, 10).into_iter().map(|hit| hit.title).collect()
}

fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const MAIL: &[u8] = b"Message-ID: <tide-1@example.invalid>\r\nFrom: =?utf-8?B?TmnDsWEgU2FuZA==?= <nina@example.invalid>\r\nTo: Omar Reef <omar@example.invalid>\r\nDate: Mon, 5 Jan 2026 14:30:00 +0100\r\nSubject: =?utf-8?Q?Harbour_dues_=C3=BCber_January?=\r\nContent-Type: multipart/mixed; boundary=xx\r\n\r\n--xx\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nThe quinceplum crates arrive on Friday=\r\n at noon.\r\n--xx\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"manifest.pdf\"\r\n\r\nx\r\n--xx--\r\n";

#[test]
fn words_land_in_the_inbox_and_are_found() {
    let (_dir, vault) = vault();
    let saved = capture::text(&vault, "", "Ring the chandler about the kelpwax\nbefore noon", "").unwrap();
    assert_eq!(saved.message, "Saved, and searchable.");
    let note = vault.note(&saved.notes[0].id).unwrap();
    assert_eq!((note.folder.as_str(), note.title.as_str()), (FOLDER, "Ring the chandler about the kelpwax"));
    assert_eq!(found(&vault, "kelpwax"), [note.title]);
    let elsewhere = capture::text(&vault, "Named", "Sail maker", "Harbour").unwrap();
    assert_eq!(vault.note(&elsewhere.notes[0].id).unwrap().folder, "Harbour");
    assert!(capture::text(&vault, "", "  ", "").is_err());
}

#[test]
fn the_same_mail_twice_is_one_entry_with_people_and_date() {
    let (_dir, vault) = vault();
    let first = capture::file(&vault, "dues.eml", MAIL, "").unwrap();
    let note = vault.note(&first.notes[0].id).unwrap();
    assert_eq!(note.title, "Harbour dues über January");
    for part in ["From: Niña Sand <nina@example.invalid>", "To: Omar Reef <omar@example.invalid>", "Date: 2026-01-05 14:30 +01:00", "crates arrive on Friday at noon.", "manifest.pdf"] {
        assert!(note.body.contains(part), "{part} in {}", note.body);
    }
    assert!(note.created.starts_with("2026-01-05"), "{}", note.created);
    assert_eq!(found(&vault, "quinceplum"), std::slice::from_ref(&note.title));
    // Saved again under another name.
    let again = capture::file(&vault, "copy of dues.eml", MAIL, "").unwrap();
    assert_eq!((again.notes.len(), again.already), (0, 1));
    assert_eq!(again.message, "This was saved before, so nothing was added.");
    assert_eq!(vault.load_notes().iter().filter(|n| n.category == "mail").count(), 1);
}

#[test]
fn a_calendar_file_gives_one_note_for_each_event() {
    let (_dir, vault) = vault();
    let ics = b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:e1@example.invalid\r\nSUMMARY:Mooring review\r\nDTSTART:20260105T143000Z\r\nLOCATION:Pier 4\\, hut\r\nORGANIZER;CN=Nina Sand:mailto:nina@example.invalid\r\nATTENDEE;CN=\"Reef, Omar\";ROLE=REQ:mailto:omar@example.inva\r\n lid\r\nBEGIN:VALARM\r\nDESCRIPTION:klaxon\r\nEND:VALARM\r\nDESCRIPTION:Bring the\\nchart\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:e2@example.invalid\r\nSUMMARY:Low water\r\nDTSTART;VALUE=DATE:20260106\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let saved = capture::file(&vault, "week.ics", ics, "").unwrap();
    assert_eq!(saved.message, "2 notes saved, and searchable.");
    let body = vault.note(&saved.notes[0].id).unwrap().body;
    for part in ["Starts: 2026-01-05 14:30 UTC", "Where: Pier 4, hut", "Organized by: Nina Sand <nina@example.invalid>", "People: Reef, Omar <omar@example.invalid>", "Bring the\nchart"] {
        assert!(body.contains(part), "{part} in {body}");
    }
    assert!(!body.contains("klaxon"), "{body}");
    assert!(vault.note(&saved.notes[1].id).unwrap().body.contains("Starts: 2026-01-06"));
    assert_eq!(capture::file(&vault, "week.ics", ics, "").unwrap().already, 2);
}

#[test]
fn a_zip_is_opened_within_the_limits() {
    let (_dir, vault) = vault();
    let inner = zipped(&[("x.txt", b"deep")]);
    let zip = zipped(&[("notes/a.txt", b"The samphire is in."), ("b.doc", b"old"), ("in.zip", &inner), ("__MACOSX/c.txt", b"junk"), (".hidden.txt", b"junk")]);
    let saved = capture::file(&vault, "bundle.zip", &zip, "").unwrap();
    assert_eq!(saved.notes.len(), 1, "{saved:?}");
    assert_eq!(saved.refused, ["b.doc: Old Word files are not read. Save it as a .docx file.", "in.zip: A ZIP inside a ZIP is not opened."]);
    assert_eq!(found(&vault, "samphire"), ["a"]);

    let many: Vec<String> = (0..201).map(|n| format!("{n}.txt")).collect();
    let many: Vec<(&str, &[u8])> = many.iter().map(|n| (n.as_str(), b"one".as_slice())).collect();
    let before = vault.load_notes().len();
    let refused = capture::file(&vault, "many.zip", &zipped(&many), "").unwrap_err();
    assert!(refused.message.contains("200 files"), "{}", refused.message);
    let huge = vec![b'a'; capture::MOST_FILE];
    let names: Vec<String> = (0..11).map(|n| format!("{n}.txt")).collect();
    let bomb: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), huge.as_slice())).collect();
    let refused = capture::file(&vault, "bomb.zip", &zipped(&bomb), "").unwrap_err();
    assert!(refused.message.contains("100 MB"), "{}", refused.message);
    assert_eq!(vault.load_notes().len(), before);
}

#[test]
fn files_that_cannot_be_read_say_what_to_save_them_as() {
    let (_dir, vault) = vault();
    for (name, says) in [("a.doc", ".docx"), ("a.xls", ".xlsx"), ("a.ppt", ".pptx"), ("a.msg", ".eml")] {
        let saved = capture::file(&vault, name, b"old", "").unwrap();
        assert!(saved.notes.is_empty() && saved.message.contains(says), "{name}: {}", saved.message);
    }
    let unknown = capture::file(&vault, "a.bin", &[0, 1, 2], "").unwrap();
    assert_eq!(unknown.message, "Nothing was saved. a.bin: Mercury cannot read this kind of file.");
}

fn eye(data: &[u8], pdf: bool) -> Option<String> {
    // Stands in for the reader of the Mac: the words are behind a mark in the file.
    let text = String::from_utf8_lossy(data);
    let at = text.find("SEEN:")?;
    Some(format!("{}{}", &text[at + 5..], if pdf { " page" } else { "" }))
}

#[test]
fn pictures_and_scanned_pages_are_found_by_a_word_in_them() {
    workspace_core::words::set_eye(eye);
    let (_dir, vault) = vault();
    let saved = capture::file(&vault, "sign.png", b"\x89PNG SEEN:fathometer", "").unwrap();
    let note = vault.note(&saved.notes[0].id).unwrap();
    assert_eq!((note.attachments.len(), note.attachments[0].name.as_str()), (1, "sign.png"));
    assert_eq!(found(&vault, "fathometer"), ["sign"]);
    // Not a PDF with text of its own, so it is looked at.
    capture::file(&vault, "scan.pdf", b"%PDF SEEN:windlass", "").unwrap();
    assert_eq!(found(&vault, "windlass"), ["scan"]);
    let blank = capture::file(&vault, "blank.png", b"\x89PNG nothing", "").unwrap();
    assert!(blank.message.contains("No words could be read"), "{}", blank.message);
}

#[test]
fn attachments_are_found_and_those_of_a_locked_note_are_not() {
    let (_dir, vault) = vault();
    let open = capture::text(&vault, "Open one", "see file", "").unwrap().notes.remove(0);
    let shut = capture::text(&vault, "Shut one", "see file", "").unwrap().notes.remove(0);
    vault.add_note_attachment(&open.id, "a.txt", "text/plain", b"bowline").unwrap();
    vault.add_note_attachment(&shut.id, "b.txt", "text/plain", b"sheetbend").unwrap();
    vault.sync_index().unwrap();
    assert_eq!(found(&vault, "bowline"), ["Open one"]);
    assert_eq!(found(&vault, "sheetbend"), ["Shut one"]);
    vault.lock_note(&shut.id, "a long passphrase for tests").unwrap();
    vault.sync_index().unwrap();
    assert!(found(&vault, "sheetbend").is_empty());
}

/// A small web server of our own: `/tides` is a page, `/members` refuses.
fn site() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 2048];
            let read = stream.read(&mut request).unwrap_or(0);
            let tides = request[..read].starts_with(b"GET /tides ");
            let (status, body) = if tides {
                ("200 OK", "<html><head><title>Tide tables</title></head><body><p>Springs run at perigee.</p></body></html>")
            } else {
                ("403 Forbidden", "no")
            };
            let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    origin
}

fn link(vault: &WorkspaceVault, address: &str) -> String {
    let body = format!("<{address}>\n");
    vault.upsert_note_full(None, "Link: here", &body, Some("link"), None, vec![], Some(FOLDER), None, Some("web_link"), Some(address)).unwrap().id
}

#[tokio::test]
async fn a_kept_link_keeps_the_page_and_a_refused_page_keeps_the_link_and_says_why() {
    let (_dir, vault) = vault();
    let origin = site();
    let config = Arc::new(Config { sites: vec![origin.clone()], vault: Some(vault.root().to_path_buf()), ..Config::default() });
    let id = link(&vault, &format!("{origin}/tides"));
    let page = capture::read_page(config.clone(), vault.clone(), &id).await.unwrap();
    assert!(page.read, "{}", page.why);
    assert_eq!(page.note.title, "Tide tables");
    let today = chrono::Local::now().format("%Y-%m-%d");
    assert!(page.note.body.contains(&format!("## The page, read on {today}")) && page.note.body.contains("Springs run at perigee."), "{}", page.note.body);
    assert_eq!(found(&vault, "perigee"), ["Tide tables"]);

    let id = link(&vault, &format!("{origin}/members"));
    let page = capture::read_page(config, vault.clone(), &id).await.unwrap();
    assert!(!page.read);
    assert_eq!(page.why, "The website returned HTTP 403.");
    assert!(page.note.body.contains(&format!("<{origin}/members>")) && page.note.body.contains("returned HTTP 403"), "{}", page.note.body);
}

const RSS: &str = "<?xml version=\"1.0\"?><rss version=\"2.0\"><channel><title>Harbour news</title><item><title>Dredging &amp; buoys</title><link>https://example.org/dredging</link><guid>n1</guid><pubDate>Mon, 05 Jan 2026 14:30:00 +0100</pubDate><description><![CDATA[<p>The <b>fairway</b> is closed.</p>]]></description></item></channel></rss>";
const ATOM: &str = "<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>Sail loft</title><entry><id>a1</id><title>New canvas</title><link href=\"https://example.org/canvas\"/><updated>2026-01-06T09:00:00Z</updated><summary>Flax is back.</summary></entry></feed>";

#[tokio::test]
async fn feeds_are_read_once_and_noted_like_the_other_sources() {
    let (_dir, vault) = vault();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 2048];
            let read = stream.read(&mut request).unwrap_or(0);
            let body = if request[..read].starts_with(b"GET /rss ") { RSS } else { ATOM };
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    let config = Arc::new(Config { sites: vec![origin.clone()], vault: Some(vault.root().to_path_buf()), ..Config::default() });
    let watched_folders = Some(vec![format!("{origin}/rss"), format!("{origin}/atom")]);
    workspace_core::update_connector(&vault, "feeds", workspace_core::ConnectorUpdateInput { watched_folders, ..Default::default() }).unwrap();
    let report = crew_core::feeds::sync(config.clone(), vault.clone(), true).await.unwrap();
    assert_eq!(report.added, 2, "{report:?}");
    let note = vault.load_notes().into_iter().find(|n| n.title == "Dredging & buoys").unwrap();
    assert_eq!((note.folder.as_str(), note.created.as_str()), ("Feeds/Harbour news", "2026-01-05T14:30:00+01:00"));
    assert!(note.body.contains("<https://example.org/dredging>") && note.body.contains("The fairway is closed."), "{}", note.body);
    assert_eq!(found(&vault, "flax"), ["New canvas"]);
    let again = crew_core::feeds::sync(config, vault.clone(), true).await.unwrap();
    assert_eq!((again.added, again.updated, again.unchanged), (0, 0, 2));
    let listed = workspace_core::list_connectors(&vault).into_iter().find(|c| c.id == "feeds").unwrap();
    assert!(listed.enabled && listed.synced_count == 2 && listed.last_synced_at.is_some());
    assert_eq!(workspace_core::disconnect_connector(&vault, "feeds", true).unwrap(), 2);
}

#[test]
fn keys_in_attached_files_and_first_lines_are_not_searchable() {
    let (_dir, vault) = vault();
    let key = "ghp_Zq7Lm2Xv9Kp4Rt6Wy8Bn3Cd5Fg1Hj0Ts2Ua4";
    let part = "Zq7Lm2Xv9Kp4Rt6Wy8Bn3Cd5Fg1Hj0Ts2Ua4";
    let mail = format!("Message-ID: <key@example.invalid>\r\nFrom: nina@example.invalid\r\nSubject: The key\r\nX-Token: {key}\r\n\r\nUse {key} for the winch.\r\n");
    capture::file(&vault, "key.eml", mail.as_bytes(), "").unwrap();
    capture::file(&vault, "keys.csv", format!("name,value\nwinch,{key}\n").as_bytes(), "").unwrap();
    let typed = capture::text(&vault, "", &format!("{key}\nfor the winch"), "").unwrap();
    let note = vault.note(&typed.notes[0].id).unwrap();
    assert!(!note.title.contains(part) && !note.path.contains(part), "{} at {}", note.title, note.path);
    vault.sync_index().unwrap();
    assert!(found(&vault, part).is_empty(), "{:?}", found(&vault, part));
}

/// Under On-device only, one yes covers one address. Private addresses are used, which are refused
/// after the yes without anything being looked up or sent.
#[tokio::test]
async fn with_on_device_only_every_feed_gets_its_turn() {
    const PERSON: &str = "owner@example.invalid";
    let (dir, vault) = vault();
    let store = Store::open(dir.path().join("workspace.sqlite"), Arc::new(Config::default())).unwrap();
    store.write(|db| workspaces::introduce(db, PERSON)).unwrap();
    actions::follow(vault.root(), store.path(), PERSON);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 2048];
            let _ = stream.read(&mut request);
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{RSS}", RSS.len());
        }
    });
    let watch = |addresses: &[&str]| {
        let watched_folders = Some(addresses.iter().map(|a| a.to_string()).collect());
        workspace_core::update_connector(&vault, "feeds", workspace_core::ConnectorUpdateInput { watched_folders, ..Default::default() }).unwrap();
    };
    let (first, second) = ("https://10.0.0.1/rss", "https://10.0.0.2/rss");
    let config = Arc::new(Config { vault: Some(vault.root().to_path_buf()), ..Config::default() });
    let press = |config: Arc<Config>, yes: Option<&str>| {
        guard::policy::by_hand(yes.map(str::to_string), crew_core::feeds::sync(config, vault.clone(), true))
    };
    let asked = |refused: Vec<guard::policy::Refused>| refused.into_iter().filter_map(|r| r.ask).next();

    watch(&[first, second]);
    let (done, refused) = press(config.clone(), None).await;
    assert!(done.is_err());
    assert_eq!(asked(refused).as_deref(), Some(first));
    let (done, _) = press(config.clone(), Some(first)).await;
    assert!(done.unwrap_err().message.contains("private network"), "the allowed address is the one that is tried");
    let (_, refused) = press(config, None).await;
    assert_eq!(asked(refused).as_deref(), Some(second));

    // What can be read is read, and the rest is named.
    let local = format!("{origin}/rss");
    watch(&[&local, second]);
    let config = Arc::new(Config { sites: vec![origin.clone(), "https://10.0.0.2".into()], vault: Some(vault.root().to_path_buf()), ..Config::default() });
    let report = press(config, None).await.0.unwrap();
    assert_eq!((report.added, report.skipped), (1, 1), "{report:?}");
    assert!(report.message.contains("1 feed was not read"), "{}", report.message);

    // The record says what happened: every read that was noted did start.
    let filter = actions::Filter { limit: Some(100), ..Default::default() };
    let rows = store.read(|db| actions::list(db, PERSON, &filter)).unwrap()["entries"].as_array().unwrap().clone();
    assert!(rows.iter().any(|row| row["destination"] == "10.0.0.1" && row["outcome"] == "started"), "{rows:?}");
    assert!(rows.iter().all(|row| row["outcome"] != "refused by the setting"), "{rows:?}");
}

#[tokio::test]
async fn a_feed_read_waits_for_a_sync_that_is_running() {
    let (_dir, vault) = vault();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 2048];
            let _ = stream.read(&mut request);
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{RSS}", RSS.len());
        }
    });
    let watched_folders = Some(vec![format!("{origin}/rss")]);
    workspace_core::update_connector(&vault, "feeds", workspace_core::ConnectorUpdateInput { watched_folders, ..Default::default() }).unwrap();
    let held = std::fs::File::options().create(true).truncate(false).write(true).open(vault.state_dir().join("connectors.lock")).unwrap();
    held.lock().unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        held.unlock().unwrap();
    });
    let config = Arc::new(Config { sites: vec![origin], vault: Some(vault.root().to_path_buf()), ..Config::default() });
    let report = crew_core::feeds::sync(config, vault.clone(), true).await.unwrap();
    release.join().unwrap();
    assert_eq!(report.added, 1);
}
