//! The backup of a server: what is in it comes back, on the same server and on another one, and what
//! was deleted stays deleted. All identities and keys are synthetic.

use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crew_core::account_removal::{self, Confirmation};
use crew_core::keep::server;
use crew_core::sign_in::{Accounts, Joining};
use crew_core::{Config, Result, Store};
use guard::secrets::{open_under, seal_under};
use serde_json::json;
use workspace_core::WorkspaceVault;

const FIRST: &str = "first-server-secret-0123456789abcdef";
const SECOND: &str = "second-server-secret-0123456789abcdef";
const OWNER: &str = "owner@example.invalid";
const PAT: &str = "pat@example.invalid";
const PASSWORD: &str = "correct horse battery";
const MODEL_KEY: &str = "model-key-synthetic-123";
const NOW: i64 = 1_800_000_000_000;
const DAY: i64 = 86_400_000;

fn open(data: &Path) -> Arc<Store> {
    Store::open(data.join("workspace.sqlite"), Arc::new(Config::default())).unwrap()
}

fn accounts(store: &Arc<Store>) -> Accounts {
    Accounts::with_rounds(store.clone(), NonZeroU32::new(10).unwrap())
}

fn text(store: &Arc<Store>, sql: &str) -> String {
    store.read(|db| Ok(db.query_row(sql, [], |r| r.get(0))?)).unwrap()
}

fn number(store: &Arc<Store>, sql: &str) -> i64 {
    store.read(|db| Ok(db.query_row(sql, [], |r| r.get(0))?)).unwrap()
}

fn change(store: &Arc<Store>, sql: &str) {
    store.write(|db| Ok(db.execute_batch(sql)?)).unwrap();
}

fn instance(store: &Arc<Store>, address: &str) -> String {
    text(store, &format!("SELECT instance FROM accounts WHERE address='{address}'"))
}

fn notes_of(data: &Path, store: &Arc<Store>, address: &str) -> WorkspaceVault {
    let folder = data.join("people").join(instance(store, address)).join("notes");
    WorkspaceVault::open_or_init(folder, "Notes").unwrap()
}

/// A server with an owner and one more person, notes of both, a model key and a secret in the
/// database.
fn filled() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let store = open(data);
    let accounts = accounts(&store);
    let code = accounts.owner_code(NOW).unwrap();
    accounts.use_code(&code, Joining { address: OWNER, name: "Robin", password: PASSWORD }, "Laptop", NOW).unwrap();
    let code = accounts.link_code(PAT, NOW).unwrap();
    accounts.use_code(&code, Joining { password: PASSWORD, ..Joining::default() }, "Phone", NOW).unwrap();
    notes_of(data, &store, OWNER).put_file("Plans.md", "---\nid: \"note_plans\"\ntype: \"note\"\ntitle: \"Plans\"\n---\nOpen the second office.\n").unwrap();
    notes_of(data, &store, PAT).put_file("Pat.md", "# Pat\nOnly Pat reads this.\n").unwrap();
    fs::create_dir_all(data.join("company/.rain")).unwrap();
    let sealed = seal_under(FIRST, MODEL_KEY).unwrap();
    fs::write(data.join("company/.rain/providers.json"), json!({"providers": [{"name": "Ours", "key": sealed}]}).to_string()).unwrap();
    let hooks = seal_under(FIRST, "hook-secret").unwrap();
    change(&store, &format!("INSERT INTO server_settings VALUES('outside_hooks','{hooks}')"));
    dir
}

fn model_key(data: &Path, master: &str) -> String {
    let file = fs::read(data.join("company/.rain/providers.json")).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&file).unwrap();
    open_under(data, master, value["providers"][0]["key"].as_str().unwrap()).unwrap()
}

/// Every note below `people/`, with its words.
fn all_notes(data: &Path) -> Vec<String> {
    fn walk(folder: &Path, found: &mut Vec<String>) {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            match path.is_dir() {
                true => walk(&path, found),
                false if path.extension().is_some_and(|e| e == "md") => found.push(fs::read_to_string(path).unwrap()),
                false => {}
            }
        }
    }
    let mut found = Vec::new();
    walk(&data.join("people"), &mut found);
    found.sort();
    found
}

fn file_of(data: &Path) -> (PathBuf, String) {
    let key = server::show_key(data, FIRST, false, NOW).unwrap();
    let newest = server::newest(data).unwrap().unwrap();
    (server::file_of(data, &newest.name).unwrap(), key)
}

fn empty(data: &Path) {
    for name in ["workspace.sqlite", "workspace.sqlite-wal", "workspace.sqlite-shm"] {
        let _ = fs::remove_file(data.join(name));
    }
    for name in ["company", "people"] {
        fs::remove_dir_all(data.join(name)).unwrap();
    }
}

#[track_caller]
fn refusal<T>(result: Result<T>) -> String {
    result.err().expect("a refusal").message
}

#[test]
fn after_everything_is_deleted_a_restore_brings_the_same_content_and_people_sign_in_again() {
    let dir = filled();
    let data = dir.path();
    let notes = all_notes(data);
    let made = server::make(data, FIRST, NOW).unwrap();
    assert_eq!((made.counts.people, made.size > 0, made.sha256.len()), (2, true, 64));
    server::verify(data, FIRST, None, NOW).unwrap();
    let (file, key) = file_of(data);
    // Nothing of it can be read without the key.
    let raw = fs::read(&file).unwrap();
    assert!(!raw.windows(MODEL_KEY.len()).any(|w| w == MODEL_KEY.as_bytes()));

    empty(data);
    let restored = server::prepare(data, FIRST, &file, &key, NOW).unwrap();
    assert_eq!((restored.counts, restored.deleted), (made.counts, 0));
    assert!(server::apply(data).unwrap());
    assert_eq!(all_notes(data), notes);
    assert_eq!(model_key(data, FIRST), MODEL_KEY);
    let store = open(data);
    assert_eq!(number(&store, "SELECT COUNT(*) FROM sessions"), 0);
    assert_eq!(number(&store, "SELECT COUNT(*) FROM join_codes"), 0);
    accounts(&store).sign_in(PAT, PASSWORD, None, "Laptop", NOW).unwrap();
}

#[test]
fn another_server_with_another_secret_opens_the_backup_with_the_model_keys() {
    let dir = filled();
    server::make(dir.path(), FIRST, NOW).unwrap();
    let (file, key) = file_of(dir.path());

    let other = tempfile::tempdir().unwrap();
    server::prepare(other.path(), SECOND, &file, &key.to_lowercase().replace('-', " "), NOW).unwrap();
    assert!(server::apply(other.path()).unwrap());
    assert_eq!(model_key(other.path(), SECOND), MODEL_KEY);
    let store = open(other.path());
    let hooks = text(&store, "SELECT value FROM server_settings WHERE key='outside_hooks'");
    assert_eq!(open_under(other.path(), SECOND, &hooks).unwrap(), "hook-secret");
    assert_eq!(all_notes(other.path()), all_notes(dir.path()));
}

#[test]
fn a_wrong_key_and_a_cut_off_file_are_refused_and_change_nothing() {
    let dir = filled();
    let data = dir.path();
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);
    let wrong = "0000-0000-0000-0000-0000-0000-0000-0000";
    assert_eq!(refusal(server::prepare(data, FIRST, &file, wrong, NOW)), "That backup key does not open this backup.");
    let whole = fs::read(&file).unwrap();
    let cut = data.join("cut.mercurybackup");
    fs::write(&cut, &whole[..whole.len() - 7]).unwrap();
    assert!(refusal(server::prepare(data, FIRST, &cut, &key, NOW)).contains("damaged"));
    fs::write(&cut, b"not a backup at all").unwrap();
    assert!(refusal(server::prepare(data, FIRST, &cut, &key, NOW)).contains("not a backup"));
    assert!(!data.join("restore.next").exists());
    assert!(!server::apply(data).unwrap());
}

#[test]
fn a_person_a_note_and_a_workspace_that_were_deleted_stay_deleted() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    let vault = notes_of(data, &store, OWNER);
    let plans = vault.load_notes().into_iter().find(|n| n.body.contains("second office")).unwrap();
    change(&store, &format!(
        "INSERT INTO workspaces(id,name,created) VALUES('w1','Old project',1); \
         INSERT INTO members(workspace,address,role) VALUES('w1','{OWNER}','owner')"
    ));
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);
    let pat = instance(&store, PAT);

    assert!(vault.delete_note(&plans.id).unwrap());
    vault.empty_trash().unwrap();
    change(&store, "DELETE FROM workspaces WHERE id='w1'");
    store
        .write(|db| {
            let review = account_removal::preview(db, PAT)?;
            let confirmed: Confirmation = serde_json::from_value(json!({"email": PAT, "review": review}))?;
            account_removal::remove(db, &Arc::new(Config::default()), PAT, &confirmed)
        })
        .unwrap();
    store.release();
    drop(store);

    let restored = server::prepare(data, FIRST, &file, &key, NOW + DAY).unwrap();
    assert!(restored.deleted > 0, "{restored:?}");
    assert!(server::apply(data).unwrap());
    let store = open(data);
    assert_eq!(number(&store, &format!("SELECT COUNT(*) FROM accounts WHERE address='{PAT}'")), 0);
    assert_eq!(number(&store, "SELECT COUNT(*) FROM workspaces WHERE id='w1'"), 0);
    assert!(!data.join("people").join(pat).exists());
    let notes = all_notes(data);
    assert!(!notes.iter().any(|n| n.contains("Only Pat") || n.contains("second office")), "{notes:?}");
    // What was there before the restore is kept beside it.
    assert!(data.join("before-restore").is_dir());
}

#[test]
fn a_backup_while_somebody_writes_holds_a_whole_database() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    let stop = Arc::new(AtomicBool::new(false));
    let writer = {
        let (store, stop) = (store.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut n = 0;
            while !stop.load(Ordering::Relaxed) {
                change(&store, &format!("INSERT INTO server_settings VALUES('w{n}','x')"));
                n += 1;
            }
            n
        })
    };
    let made = server::make(data, FIRST, NOW);
    let checked = server::verify(data, FIRST, None, NOW);
    stop.store(true, Ordering::Relaxed);
    assert!(writer.join().unwrap() > 0);
    assert_eq!(made.unwrap().counts, checked.unwrap());
}

#[test]
fn a_full_disk_makes_no_backup_and_the_earlier_one_stays() {
    let dir = filled();
    let data = dir.path();
    let first = server::make(data, FIRST, NOW).unwrap();
    let why = refusal(server::make_with_room(data, FIRST, NOW + DAY, Some(1_000)));
    assert!(why.starts_with("There is not enough free room"), "{why}");
    assert_eq!(server::newest(data).unwrap().unwrap().name, first.name);
    assert_eq!(server::status(data).unwrap()["problem"], why);
}

#[test]
fn old_backups_go_but_the_last_that_passed_its_check_stays() {
    let dir = filled();
    let data = dir.path();
    let good = server::make(data, FIRST, NOW).unwrap();
    server::verify(data, FIRST, None, NOW).unwrap();
    for day in 1..=45 {
        server::make(data, FIRST, NOW + day * DAY).unwrap();
    }
    let status = server::status(data).unwrap();
    let names: Vec<_> = status["backups"].as_array().unwrap().iter().map(|b| b["name"].as_str().unwrap()).collect();
    assert!(names.len() <= 12, "{names:?}");
    assert!(names.contains(&good.name.as_str()), "{names:?}");
}

#[test]
fn a_backup_that_waited_for_another_one_is_kept() {
    let dir = filled();
    let data = dir.path();
    // The nightly backup looked at the clock a moment later and was first.
    server::make(data, FIRST, NOW + 1).unwrap();
    let mine = server::make(data, FIRST, NOW).unwrap();
    assert_eq!(server::newest(data).unwrap().map(|made| made.name), Some(mine.name));
    server::verify(data, FIRST, None, NOW).unwrap();
}

#[test]
fn the_nightly_backup_and_the_weekly_check_come_when_owed() {
    let empty_server = tempfile::tempdir().unwrap();
    open(empty_server.path()).release();
    assert!(!server::nightly(empty_server.path(), FIRST, NOW).unwrap(), "nobody has an account");

    let dir = filled();
    let data = dir.path();
    assert!(server::nightly(data, FIRST, NOW).unwrap());
    assert!(!server::nightly(data, FIRST, NOW + DAY / 24).unwrap());
    assert!(server::nightly(data, FIRST, NOW + DAY + DAY / 3).unwrap());
    assert!(server::weekly(data, FIRST, NOW + 2 * DAY).unwrap());
    assert!(!server::weekly(data, FIRST, NOW + 3 * DAY).unwrap());
    assert!(server::weekly(data, FIRST, NOW + 10 * DAY).unwrap());
    assert_eq!(server::status(data).unwrap()["checked"]["ok"], true);
}

#[test]
fn the_backup_key_is_shown_once_and_a_short_server_secret_is_refused() {
    let dir = filled();
    let key = server::show_key(dir.path(), FIRST, false, NOW).unwrap();
    assert_eq!(key.replace('-', "").len(), 32);
    assert!(refusal(server::show_key(dir.path(), FIRST, false, NOW)).contains("shown once"));
    assert_ne!(server::show_key(dir.path(), FIRST, true, NOW).unwrap(), key);
    let state = fs::read_to_string(dir.path().join("backups/state.json")).unwrap();
    assert!(!state.contains(&key.replace('-', "")) && !state.contains(&key), "{state}");
    assert!(refusal(server::make(dir.path(), "too short", NOW)).contains("MERCURY_SECRET_KEY"));
}

/// The names of the tables and the version, which tell whether a change was made.
fn shape(data: &Path) -> String {
    let db = rusqlite::Connection::open(data.join("workspace.sqlite")).unwrap();
    let sql = "SELECT group_concat(name) FROM (SELECT name FROM sqlite_schema ORDER BY name)";
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn an_update_that_fails_halfway_leaves_the_old_database_untouched_and_one_that_works_can_be_taken_back() {
    let dir = filled();
    let data = dir.path();
    let db = rusqlite::Connection::open(data.join("workspace.sqlite")).unwrap();
    // As an older version left it, with something in the way of the middle of the new script.
    db.execute_batch(
        "DELETE FROM module_migrations WHERE name='deletions';
         DROP TRIGGER deletions_account; DROP TRIGGER deletions_workspace; DROP TRIGGER deletions_member;
         DROP TRIGGER deletions_back; DROP TRIGGER deletions_off; DROP TRIGGER deletions_off_again;
         DROP TRIGGER deletions_on; DROP TRIGGER deletions_joined; DROP TABLE deletions;
         CREATE TRIGGER deletions_off_again AFTER DELETE ON server_settings BEGIN SELECT 1; END;",
    )
    .unwrap();
    drop(db);
    let before = shape(data);
    assert!(Store::open(data.join("workspace.sqlite"), Arc::new(Config::default())).is_err());
    assert_eq!(shape(data), before);
    assert!(!data.join("workspace.sqlite.updating").exists());

    rusqlite::Connection::open(data.join("workspace.sqlite"))
        .unwrap()
        .execute_batch("DROP TRIGGER deletions_off_again")
        .unwrap();
    let before = shape(data);
    let store = open(data);
    assert!(store.updated.is_some());
    assert_eq!(number(&store, "SELECT COUNT(*) FROM deletions"), 0);
    store.take_back_update().unwrap();
    drop(store);
    assert_eq!(shape(data), before);
    // The copy from before the update stays a file of its own, whatever is written from now on.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let live = fs::metadata(data.join("workspace.sqlite")).unwrap().ino();
        let copies = fs::read_dir(data.join("workspace.sqlite.backups")).unwrap();
        assert!(copies.flatten().all(|copy| copy.metadata().unwrap().ino() != live));
    }
}

#[test]
fn an_older_program_refuses_a_newer_database() {
    let dir = filled();
    let db = rusqlite::Connection::open(dir.path().join("workspace.sqlite")).unwrap();
    db.execute_batch("INSERT INTO module_migrations VALUES('from_the_future',1)").unwrap();
    drop(db);
    let error = Store::open(dir.path().join("workspace.sqlite"), Arc::new(Config::default())).err().unwrap();
    assert!(error.message.contains("newer version of Mercury"), "{}", error.message);
}

fn restore_newest(data: &Path) {
    let (file, key) = file_of(data);
    server::prepare(data, FIRST, &file, &key, NOW + 3 * DAY).unwrap();
    assert!(server::apply(data).unwrap());
}

#[test]
fn what_was_taken_back_before_the_backup_is_not_taken_away_again_by_a_restore() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    let vault = notes_of(data, &store, OWNER);
    let plans = vault.load_notes().into_iter().find(|n| n.body.contains("second office")).unwrap();
    let joined = format!("INSERT INTO members(workspace,address,role) VALUES('w1','{PAT}','member')");
    change(&store, &format!(
        "INSERT INTO workspaces(id,name,created) VALUES('w1','Project',1); \
         INSERT INTO members(workspace,address,role) VALUES('w1','{OWNER}','owner'); {joined}"
    ));
    accounts(&store).disable(PAT, NOW).unwrap();
    change(&store, &format!("DELETE FROM members WHERE workspace='w1' AND address='{PAT}'"));
    assert!(vault.delete_note(&plans.id).unwrap());
    server::make(data, FIRST, NOW).unwrap();

    accounts(&store).enable(PAT, NOW).unwrap();
    change(&store, &joined);
    let trashed = vault.list_trash().into_iter().find(|item| item.title == plans.title).unwrap();
    vault.restore(&trashed.id).unwrap();
    server::make(data, FIRST, NOW + DAY).unwrap();
    store.release();
    drop(store);

    restore_newest(data);
    let store = open(data);
    assert_eq!(number(&store, "SELECT MAX(disabled) FROM credentials"), 0);
    assert_eq!(number(&store, &format!("SELECT COUNT(*) FROM members WHERE address='{PAT}'")), 1);
    assert!(all_notes(data).iter().any(|n| n.contains("second office")));
}

#[test]
fn a_removal_from_one_workspace_leaves_the_persons_other_workspaces_theirs() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    change(&store, &format!(
        "INSERT INTO workspaces(id,name,created) VALUES('a','Theirs',1),('b','Own',1); \
         INSERT INTO members(workspace,address,role) VALUES('a','{OWNER}','owner'),('a','{PAT}','member'), \
         ('b','{PAT}','owner'),('b','{OWNER}','member')"
    ));
    server::make(data, FIRST, NOW).unwrap();
    change(&store, &format!("DELETE FROM members WHERE workspace='a' AND address='{PAT}'"));
    store.release();
    drop(store);

    restore_newest(data);
    let store = open(data);
    assert_eq!(number(&store, &format!("SELECT COUNT(*) FROM members WHERE workspace='a' AND address='{PAT}'")), 0);
    assert_eq!(text(&store, &format!("SELECT role FROM members WHERE workspace='b' AND address='{PAT}'")), "owner");
}

#[test]
fn a_public_page_and_a_web_address_do_not_come_back_from_a_backup() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    change(&store, &format!(
        "INSERT INTO public_pages VALUES('token','p1','w1','{OWNER}','Page','<p></p>',1,{NOW}); \
         INSERT INTO outside_hooks VALUES('hook','s1','w1','{OWNER}','nonce',1)"
    ));
    server::make(data, FIRST, NOW).unwrap();
    change(&store, "DELETE FROM public_pages; DELETE FROM outside_hooks");
    store.release();
    drop(store);

    restore_newest(data);
    let store = open(data);
    assert_eq!(number(&store, "SELECT COUNT(*) FROM public_pages"), 0);
    assert_eq!(number(&store, "SELECT COUNT(*) FROM outside_hooks"), 0);
}

#[test]
fn a_new_backup_key_comes_with_a_backup_it_opens_and_older_ones_are_still_removed() {
    let dir = filled();
    let data = dir.path();
    let first = server::make(data, FIRST, NOW).unwrap();
    let key = server::show_key(data, FIRST, true, NOW + DAY).unwrap();
    let newest = server::newest(data).unwrap().unwrap();
    // The same server's name in both, so that the older one goes when its time is over.
    assert_eq!(newest.name.split('-').nth(1), first.name.split('-').nth(1));
    let file = server::file_of(data, &newest.name).unwrap();
    server::prepare(data, FIRST, &file, &key, NOW + DAY).unwrap();
}

#[cfg(unix)]
#[test]
fn what_could_not_be_taken_is_said_without_the_names_of_somebodys_notes() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    let pat = data.join("people").join(instance(&store, PAT)).join("notes");
    std::os::unix::fs::symlink("/nowhere", pat.join("Private title.md")).unwrap();
    let foreign = seal_under(SECOND, "somebody else's").unwrap();
    change(&store, &format!("UPDATE server_settings SET value='{foreign}' WHERE key='outside_hooks'"));
    server::make(data, FIRST, NOW).unwrap();
    server::verify(data, FIRST, None, NOW).unwrap();
    let status = server::status(data).unwrap();
    for part in ["newest", "checked"] {
        let said = status[part]["missing"].to_string();
        assert!(said.contains(&format!("notes of {PAT}")) && said.contains("could not be opened"), "{part}: {said}");
        assert!(!said.contains("Private title"), "{said}");
    }
}

const SAM: &str = "sam@example.invalid";

fn join(store: &Arc<Store>, address: &str) {
    let accounts = accounts(store);
    let code = accounts.link_code(address, NOW).unwrap();
    accounts.use_code(&code, Joining { password: PASSWORD, ..Joining::default() }, "Desk", NOW).unwrap();
}

fn make_entry(store: &Arc<Store>, address: &str, kind: &str, data: serde_json::Value, scope: &str) -> String {
    store.edit("w1", address, |ctx| ctx.create(kind, data, scope)).unwrap().id
}

fn daily(store: &Arc<Store>, address: &str, scope: &str) -> String {
    let data = json!({
        "agent": "a", "room": "", "prompt": "/today", "name": "Morning", "enabled": true, "notify": true,
        "ask": false, "zone": "UTC", "at": "09:00", "frequency": "Every day", "days": [0], "monthDay": 1,
        "onDate": "", "interval": 1, "endHour": 0, "skipWeekends": false, "away": "Skip", "leadJob": false,
        "thread": "t", "next": NOW + DAY, "reason": "", "last": "", "skipped": 0, "rules": "",
    });
    make_entry(store, address, "schedule", data, scope)
}

fn enabled(store: &Arc<Store>, id: &str) -> bool {
    number(store, &format!("SELECT json_extract(data,'$.enabled') FROM entries WHERE id='{id}'")) != 0
}

#[test]
fn who_was_removed_or_switched_off_since_is_removed_and_switched_off_again_as_by_hand() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    join(&store, SAM);
    change(&store, &format!(
        "INSERT INTO workspaces(id,name,created) VALUES('w1','Project',1); \
         INSERT INTO members(workspace,address,role) VALUES('w1','{OWNER}','owner'),('w1','{PAT}','member'), \
         ('w1','{SAM}','member')"
    ));
    let room = json!({"name": "Team", "members": [OWNER], "shared": true});
    let room = make_entry(&store, PAT, "room", room, "private");
    let chat = make_entry(&store, PAT, "thread", json!({"room": room, "name": "Main chat"}), "room");
    let shared = daily(&store, PAT, "workspace");
    let own = daily(&store, SAM, "private");
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);

    store
        .edit("w1", OWNER, |ctx| crew_core::handover::remove(ctx, serde_json::from_value(json!({"address": PAT}))?))
        .unwrap();
    accounts(&store).disable(SAM, NOW + 1).unwrap();
    store.release();
    drop(store);

    server::prepare(data, FIRST, &file, &key, NOW + DAY).unwrap();
    assert!(server::apply(data).unwrap());
    let store = open(data);
    let count = |sql: String| number(&store, &sql);
    assert_eq!(count(format!("SELECT COUNT(*) FROM members WHERE address='{PAT}'")), 0);
    for id in [&room, &chat] {
        assert_eq!(count(format!("SELECT COUNT(*) FROM entries WHERE id='{id}' AND owner='{OWNER}'")), 1, "the shared room");
    }
    assert!(!enabled(&store, &shared), "what {PAT} shared runs again");
    assert!(!enabled(&store, &own), "what {SAM} scheduled runs again");
    for address in [PAT, SAM] {
        let due = format!("SELECT COUNT(*) FROM departures WHERE workspace='w1' AND address='{address}'");
        assert_eq!(count(due), 1, "{address} is not down for the 30 days");
    }
    assert_eq!(accounts(&store).switched_off().unwrap(), [SAM]);
}

#[test]
fn a_password_taken_back_or_changed_since_the_backup_does_not_work_again() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);
    accounts(&store).end_sessions(Some(PAT), NOW + 1).unwrap();
    let code = accounts(&store).link_code(OWNER, NOW + 1).unwrap();
    let changed = Joining { password: "another long password", ..Joining::default() };
    accounts(&store).use_code(&code, changed, "Laptop", NOW + 1).unwrap();
    store.release();
    drop(store);

    server::prepare(data, FIRST, &file, &key, NOW + DAY).unwrap();
    assert!(server::apply(data).unwrap());
    let store = open(data);
    let signs_in = |address: &str, password: &str| {
        accounts(&store).sign_in(address, password, None, "Laptop", NOW + DAY).is_ok()
    };
    assert!(!signs_in(PAT, PASSWORD), "signed out everywhere, and the password works again");
    assert!(!signs_in(OWNER, PASSWORD), "the old password works again");
    assert!(signs_in(OWNER, "another long password"));
}

/// The record of a connected app, as the server keeps it.
fn app(data: &Path, id: &str, owner: &str) -> PathBuf {
    let folder = data.join(".rain/connections");
    fs::create_dir_all(&folder).unwrap();
    let record = json!({"connection": {"id": id, "owner": owner, "name": "Tracker"}, "values": {}, "secret": null});
    fs::write(folder.join(format!("{id}.json")), record.to_string()).unwrap();
    folder.join(format!("{id}.json"))
}

fn settings(file: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

#[test]
fn an_app_disconnected_and_the_apps_of_a_deleted_account_do_not_come_back() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    join(&store, SAM);
    let (gone, kept, deleted) = (app(data, "c1", PAT), app(data, "c2", OWNER), app(data, "c3", SAM));
    let of_pat = data.join("people").join(instance(&store, PAT)).join("notes/.rain");
    fs::create_dir_all(&of_pat).unwrap();
    let token = seal_under(FIRST, "token").unwrap();
    let (oauth, mcp, company) = (of_pat.join("oauth_connections.json"), of_pat.join("custom_mcp.json"), of_pat.join("enterprise.json"));
    let both = json!({"google": {"connected": true, "accessTokenSealed": token}, "microsoft": {"connected": true}});
    fs::write(&oauth, both.to_string()).unwrap();
    fs::write(&mcp, json!([{"id": "a", "name": "A"}, {"id": "b", "name": "B"}]).to_string()).unwrap();
    let linked = json!({"serverUrl": "https://company.example.invalid", "token": token, "tokenHint": "en"});
    fs::write(&company, linked.to_string()).unwrap();
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);

    // On another server nothing is known of what was disconnected, so everything comes.
    let other = tempfile::tempdir().unwrap();
    server::prepare(other.path(), SECOND, &file, &key, NOW + DAY).unwrap();
    assert!(server::apply(other.path()).unwrap());
    for id in ["c1", "c2", "c3"] {
        assert!(other.path().join(".rain/connections").join(format!("{id}.json")).exists(), "{id}");
    }

    fs::remove_file(&gone).unwrap();
    fs::write(&oauth, json!({"microsoft": {"connected": true}}).to_string()).unwrap();
    fs::write(&mcp, json!([{"id": "b", "name": "B"}]).to_string()).unwrap();
    let unlinked = json!({"serverUrl": "https://company.example.invalid", "token": ""});
    fs::write(&company, unlinked.to_string()).unwrap();
    store
        .write(|db| {
            let review = account_removal::preview(db, SAM)?;
            let confirmed: Confirmation = serde_json::from_value(json!({"email": SAM, "review": review}))?;
            account_removal::remove(db, &Arc::new(Config::default()), SAM, &confirmed)
        })
        .unwrap();
    store.release();
    drop(store);

    server::prepare(data, FIRST, &file, &key, NOW + DAY).unwrap();
    assert!(server::apply(data).unwrap());
    assert!(!gone.exists(), "a disconnected app is connected again");
    assert!(!deleted.exists(), "the app of a deleted account is back");
    assert!(kept.exists());
    assert_eq!(settings(&oauth).as_object().unwrap().keys().collect::<Vec<_>>(), ["microsoft"]);
    assert_eq!(settings(&mcp).as_array().unwrap().len(), 1);
    assert_eq!(settings(&mcp)[0]["id"], "b");
    assert_eq!(settings(&company)["token"], "");
}

#[cfg(unix)]
#[test]
fn a_path_too_long_to_unpack_is_left_out_and_named_and_the_rest_comes_back() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    let notes = data.join("people").join(instance(&store, PAT)).join("notes");
    // Nearly as long as the disk takes: the folder a backup is unpacked in is longer still.
    let mut long = notes.clone();
    while long.as_os_str().len() < 900 {
        long = long.join("d".repeat(90));
    }
    long = long.join("e".repeat(1000 - long.as_os_str().len()));
    fs::create_dir_all(&long).unwrap();
    fs::write(long.join("n.md"), "Deep down.\n").unwrap();
    fs::create_dir_all(long.with_file_name("f")).unwrap();
    store.release();
    drop(store);

    let made = server::make(data, FIRST, NOW).unwrap();
    server::verify(data, FIRST, None, NOW).unwrap();
    let said = made.missing.join(" ");
    assert!(said.contains(&format!("notes of {PAT}")) && said.contains("too long"), "{said}");
    assert!(!said.contains("ddddd"), "{said}");
    let (file, key) = file_of(data);
    server::prepare(data, FIRST, &file, &key, NOW + DAY).unwrap();
    assert!(server::apply(data).unwrap());
    assert!(all_notes(data).iter().any(|n| n.contains("Only Pat")));
}

#[test]
fn no_later_backup_holds_the_notes_of_a_deleted_account() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    // Both folders hold the same number of notes.
    let both = server::make(data, FIRST, NOW).unwrap().counts.notes;
    store
        .write(|db| {
            let review = account_removal::preview(db, PAT)?;
            let confirmed: Confirmation = serde_json::from_value(json!({"email": PAT, "review": review}))?;
            account_removal::remove(db, &Arc::new(Config::default()), PAT, &confirmed)
        })
        .unwrap();
    // Even where the folder is still there.
    assert_eq!(server::make(data, FIRST, NOW + DAY).unwrap().counts.notes, both / 2);
}
