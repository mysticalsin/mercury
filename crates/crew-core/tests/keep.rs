//! Full backup, the export of everything, and bringing them back. All names and keys are invented.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use chrono::{DateTime, TimeZone, Utc};
use crew_core::{Config, Store, keep, workspaces};
use serde_json::{Value, json};
use tempfile::TempDir;
use workspace_core::{TaskEdit, WorkspaceVault};

const OWNER: &str = "owner@example.invalid";
const DAY: i64 = 24 * 60 * 60 * 1000;

/// One computer: its state folder, its notes folder and a disk for backups.
struct Mac {
    dir: TempDir,
    store: Arc<Store>,
    vault: WorkspaceVault,
}

fn config(vault: &WorkspaceVault) -> Config {
    Config {
        user: OWNER.into(),
        vault: Some(vault.root().to_path_buf()),
        notebook: Some(Arc::new(RwLock::new(vault.clone()))),
        ..Config::default()
    }
}

impl Mac {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path().join("notes"), "Test").unwrap();
        fs::create_dir(dir.path().join("disk")).unwrap();
        let store = Store::open(dir.path().join("state/workspace.sqlite"), Arc::new(config(&vault))).unwrap();
        store.write(|db| workspaces::introduce(db, OWNER)).unwrap();
        Self { dir, store, vault }
    }

    fn disk(&self) -> PathBuf {
        self.dir.path().join("disk")
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    /// Quit and open again, which is when a planned restore happens.
    fn reopen(self) -> (TempDir, Arc<Store>) {
        let path = self.store.path().to_path_buf();
        drop(self.store);
        let store = Store::open(path, Arc::new(Config { user: OWNER.into(), ..Config::default() })).unwrap();
        assert!(matches!(store.restored, Some(Ok(()))), "{:?}", store.restored);
        (self.dir, store)
    }
}

/// A note with an attachment, a locked note, a task, a meeting, settings, a chat, knowledge and a file.
fn filled() -> Mac {
    let mac = Mac::new();
    let vault = &mac.vault;
    let note = vault.upsert_note(None, "Plan", "Ship in May", None, None, vec!["work".into()]).unwrap();
    vault.add_note_attachment(&note.id, "pic.png", "image/png", &[0, 159, 146, 150]).unwrap();
    let secret = vault.upsert_note(None, "Private", "hidden words", None, None, vec![]).unwrap();
    vault.lock_note(&secret.id, "a long passphrase").unwrap();
    vault.save_task(TaskEdit { title: Some("Call the client".into()), ..Default::default() }).unwrap();
    fs::create_dir_all(vault.root().join("Meetings")).unwrap();
    fs::write(vault.root().join("Meetings/Monday.md"), "# Monday\n\nAgreed on the price.\n").unwrap();
    let wid = mac.store.write(|db| workspaces::create_workspace(db, &mac.store.config, OWNER, "Studio")).unwrap();
    mac.store
        .edit(&wid, OWNER, |ctx| {
            ctx.create("knowledge", json!({"title": "Price", "text": "Forty euro", "area": "Sales", "state": "approved"}), "workspace")?;
            ctx.create("job", json!({"status": "completed", "agentName": "Mercury", "prompt": "Hello", "result": "Hi"}), "private")?;
            let file = ctx.create("artifact", json!({"name": "numbers.bin", "uploaded": true}), "private")?;
            ctx.db.execute("INSERT INTO binaries VALUES(?,?)", (&file.id, vec![1u8, 2, 3, 250]))?;
            Ok(())
        })
        .unwrap();
    mac
}

/// Every file of a folder and its bytes.
/// Without its identity: two folders on one computer never share one.
fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut open = vec![root.to_path_buf()];
    while let Some(folder) = open.pop() {
        for entry in fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            let rel = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                open.push(path);
            } else if !rel.starts_with(".rain/index.db") && !rel.ends_with(".DS_Store") {
                let mut content = fs::read(path).unwrap();
                if rel == ".noura/workspace.yaml" {
                    let text = String::from_utf8(content).unwrap();
                    content = text.split_inclusive('\n').filter(|line| !line.starts_with("id:")).collect::<String>().into();
                }
                found.insert(rel, content);
            }
        }
    }
    found
}

/// What the workspace holds, as rows.
fn records(store: &Store) -> Vec<String> {
    store
        .read(|db| {
            let mut all = Vec::new();
            for sql in [
                "SELECT id||kind||owner||scope||data||created||version FROM entries ORDER BY id",
                "SELECT entry||hex(content) FROM binaries ORDER BY entry",
                "SELECT id||name||options FROM workspaces ORDER BY id",
                "SELECT address||name||prefs FROM accounts ORDER BY address",
                "SELECT workspace||address||role FROM members ORDER BY workspace,address",
            ] {
                let rows = db.prepare(sql)?.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
                all.extend(rows);
            }
            Ok(all)
        })
        .unwrap()
}

fn backed_up(mac: &Mac, at: i64) -> (String, PathBuf) {
    let key = keep::switch_on(&mac.store, &mac.disk(), at).unwrap();
    let file = keep::make(&mac.store, at).unwrap();
    (key, file)
}

/// Brings `file` into a new computer and opens it again.
fn brought_back(file: &Path, key: Option<&str>) -> (TempDir, Arc<Store>, keep::Brought) {
    let fresh = Mac::new();
    let notes = fresh.path("restored");
    let brought = keep::bring_back(&fresh.store, file, key, &notes, |_| Ok(())).unwrap();
    assert!(brought.restart_needed);
    let (dir, store) = fresh.reopen();
    (dir, store, brought)
}

#[test]
fn a_backup_brings_everything_back_on_a_new_computer() {
    let mac = filled();
    let (key, file) = backed_up(&mac, crew_core::now());
    assert_eq!(file.parent().unwrap(), mac.disk().canonicalize().unwrap());
    let sealed = fs::read(&file).unwrap();
    for words in ["Ship in May", "Forty euro", "Call the client", "Plan"] {
        assert!(!sealed.windows(words.len()).any(|at| at == words.as_bytes()), "{words} can be read");
    }
    // The key as somebody types it from paper.
    let typed = key.to_lowercase().replace('-', " ");
    let (dir, store, _) = brought_back(&file, Some(&typed));
    assert_eq!(records(&store), records(&mac.store));
    assert_eq!(files(&dir.path().join("restored")), files(mac.vault.root()));
}

#[test]
fn a_cut_off_or_changed_backup_is_refused_and_nothing_is_written() {
    let mac = filled();
    let (key, file) = backed_up(&mac, crew_core::now());
    let good = fs::read(&file).unwrap();
    let mut changed = good.clone();
    changed[good.len() / 2] ^= 1;
    let fresh = Mac::new();
    let (bad, notes) = (fresh.path("bad"), fresh.path("restored"));
    let refused = |content: &[u8], key: Option<&str>| {
        fs::write(&bad, content).unwrap();
        let why = keep::bring_back(&fresh.store, &bad, key, &notes, |_| panic!("not remembered")).unwrap_err();
        assert!(!notes.exists(), "{}", why.message);
        assert_eq!(crew_core::backup::planned(fresh.store.path()), None);
        why.message
    };
    assert_eq!(refused(&changed, Some(&key)), keep::seal::DAMAGED);
    for length in [good.len() - 1, good.len() / 2, 41, 40, 12] {
        assert_eq!(refused(&good[..length], Some(&key)), keep::seal::DAMAGED, "cut to {length}");
    }
    assert_eq!(refused(&good, Some(&keep::seal::new_key().unwrap())), keep::seal::WRONG_KEY);
    assert_eq!(refused(&good, None), "This backup needs its recovery key.");
    // A folder with something in it is left as it is.
    fs::create_dir(&notes).unwrap();
    fs::write(notes.join("mine.md"), "mine").unwrap();
    let why = keep::bring_back(&fresh.store, &file, Some(&key), &notes, |_| Ok(())).unwrap_err();
    assert!(why.message.contains("empty folder"), "{}", why.message);
    assert_eq!(files(&notes).keys().collect::<Vec<_>>(), ["mine.md"]);
}

#[test]
fn the_export_of_everything_is_open_and_gives_the_same_workspace() {
    let mac = filled();
    let made = keep::export_everything(&mac.store, &mac.disk(), crew_core::now()).unwrap();
    let file = PathBuf::from(made["file"].as_str().unwrap());
    let mut zip = keep::unsealed(&file, None).unwrap();
    let names: Vec<String> = zip.file_names().map(str::to_string).collect();
    for part in ["notes/Meetings/Monday.md", "records/entries.json", "README.md", keep::LIST] {
        assert!(names.iter().any(|name| name == part), "{part}: {names:?}");
    }
    assert!(names.iter().any(|name| name.starts_with("originals/") && name.ends_with("numbers.bin")), "{names:?}");
    assert!(names.iter().any(|name| name.starts_with("read/") && name.ends_with(".md")), "{names:?}");
    let list: Value = serde_json::from_reader(zip.by_name(keep::LIST).unwrap()).unwrap();
    assert_eq!(list["files"].as_array().unwrap().len() + 1, names.len());
    assert!(list["files"].as_array().unwrap().iter().all(|f| f["sha256"].as_str().is_some_and(|sum| sum.len() == 64)));
    assert!(!list["notIncluded"].as_array().unwrap().is_empty());

    let (dir, store, _) = brought_back(&file, None);
    assert_eq!(records(&store), records(&mac.store));
    assert_eq!(files(&dir.path().join("restored")), files(mac.vault.root()));
}

#[test]
fn keys_and_sign_ins_are_in_neither() {
    let mac = filled();
    let rain = mac.vault.root().join(".rain");
    fs::create_dir_all(rain.join("connections")).unwrap();
    for (name, content) in [
        (".vault_secret.key", "SECRET-file"),
        ("oauth_connections.json", r#"{"google":{"provider":"google","accessTokenSealed":"rain-lock-v1:SECRET-oauth"}}"#),
        ("oauth_apps.json", r#"{"clientSecretSealed":"keychain:SECRET-app"}"#),
        ("custom_mcp.json", r#"[{"name":"Own tools","bearerToken":"rain-lock-v1:SECRET-mcp"}]"#),
        ("providers.json", r#"[{"name":"OpenAI","key":"rain-lock-v1:SECRET-model","tail":"1234"}]"#),
    ] {
        fs::write(rain.join(name), content).unwrap();
    }
    let apps = mac.path("state/.rain/connections");
    fs::create_dir_all(&apps).unwrap();
    fs::write(apps.join("a1.json"), r#"{"connection":{"name":"Tracker"},"secret":"keychain:SECRET-tracker"}"#).unwrap();
    let wid = mac.store.write(|db| workspaces::create_workspace(db, &mac.store.config, OWNER, "Keys")).unwrap();
    mac.store
        .edit(&wid, OWNER, |ctx| {
            ctx.create("note_like", json!({"token": "keychain:SECRET-record", "also": ["rain-lock-v1:SECRET-list"]}), "private")?;
            Ok(())
        })
        .unwrap();

    let (key, backup) = backed_up(&mac, crew_core::now());
    let open = keep::export_everything(&mac.store, &mac.disk(), crew_core::now()).unwrap();
    let open = PathBuf::from(open["file"].as_str().unwrap());
    for (file, key) in [(&backup, Some(key.as_str())), (&open, None)] {
        let mut zip = keep::unsealed(file, key).unwrap();
        for at in 0..zip.len() {
            let mut entry = zip.by_index(at).unwrap();
            let mut content = Vec::new();
            entry.read_to_end(&mut content).unwrap();
            let found = content.windows(7).any(|w| w == b"SECRET-");
            assert!(!found, "{} holds a key", entry.name());
        }
        let list: Value = serde_json::from_reader(zip.by_name(keep::LIST).unwrap()).unwrap();
        let sign_ins = list["signIns"].to_string();
        for name in ["Tracker", "google", "Own tools", "OpenAI"] {
            assert!(sign_ins.contains(name), "{name}: {sign_ins}");
        }
    }
    // What is on this computer stays.
    assert!(rain.join(".vault_secret.key").exists());
}

#[test]
fn a_missing_disk_says_since_when_there_is_no_backup() {
    let mac = filled();
    let at = crew_core::now() - 3 * DAY;
    keep::switch_on(&mac.store, &mac.disk(), at).unwrap();
    assert!(keep::daily(&mac.store, at).unwrap());
    fs::rename(mac.disk(), mac.path("unplugged")).unwrap();
    let why = keep::daily(&mac.store, at + 2 * DAY).unwrap_err();
    assert!(why.message.contains("The folder is not there"), "{}", why.message);
    let status = keep::status(&mac.store).unwrap();
    assert_eq!(status["noBackupSince"], at);
    assert!(status["problem"].as_str().unwrap().contains("not there"), "{status}");
    assert!(!mac.disk().exists(), "a folder in its place would fill this disk instead");
    // Plugged in again, the next one is made and the warning goes.
    fs::rename(mac.path("unplugged"), mac.disk()).unwrap();
    assert!(keep::daily(&mac.store, at + 3 * DAY).unwrap());
    assert_eq!(keep::status(&mac.store).unwrap()["noBackupSince"], Value::Null);
}

#[test]
fn one_a_day_is_kept_for_seven_days_and_four_weeks_and_only_its_own_go() {
    let mac = Mac::new();
    let monday = Utc.with_ymd_and_hms(2026, 1, 5, 12, 0, 0).unwrap().timestamp_millis();
    keep::switch_on(&mac.store, &mac.disk(), monday).unwrap();
    let others = ["notes.txt", "mercury-0123abcd-20200101-000000000.mercurybackup", "mercury-old.mercurybackup"];
    for name in others {
        fs::write(mac.disk().join(name), "not this computer's").unwrap();
    }
    for day in 0..40 {
        let at = monday + day * DAY;
        assert!(keep::daily(&mac.store, at).unwrap(), "day {day}");
        assert!(!keep::daily(&mac.store, at + 1000).unwrap(), "one a day");
    }
    let mut left: Vec<String> = fs::read_dir(mac.disk()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    for name in others {
        assert!(left.contains(&name.to_string()), "{name} was removed");
    }
    left.retain(|name| !others.contains(&name.as_str()));
    let mut days: Vec<String> = keep::archives(&mac.disk())
        .into_iter()
        .filter(|a| left.iter().any(|name| a.file.ends_with(name)) && !others.iter().any(|name| a.file.ends_with(name)))
        .map(|a| DateTime::from_timestamp_millis(a.made).unwrap().format("%m-%d").to_string())
        .collect();
    days.sort();
    // The last seven days, and the newest of each of the two weeks before them.
    assert_eq!(days, ["01-25", "02-01", "02-07", "02-08", "02-09", "02-10", "02-11", "02-12", "02-13"]);
    assert_eq!(left.len(), days.len(), "{left:?}");
}

#[test]
fn a_backup_that_waited_for_another_one_is_kept() {
    let mac = Mac::new();
    keep::switch_on(&mac.store, &mac.disk(), DAY).unwrap();
    // The daily backup looked at the clock a moment later and was first.
    keep::make(&mac.store, DAY + 1).unwrap();
    assert!(keep::make(&mac.store, DAY).unwrap().is_file());
}

#[test]
fn a_workspace_other_people_use_is_not_copied_whole() {
    let mac = filled();
    mac.store.write(|db| workspaces::introduce(db, "member@example.invalid")).unwrap();
    for why in [
        keep::switch_on(&mac.store, &mac.disk(), 1).unwrap_err(),
        keep::export_everything(&mac.store, &mac.disk(), 1).unwrap_err(),
    ] {
        assert_eq!(why.status, 409, "{}", why.message);
    }
    assert_eq!(fs::read_dir(mac.disk()).unwrap().count(), 0);
}

#[test]
fn on_device_only_asks_before_a_cloud_folder_is_written_to() {
    let mac = filled();
    let cloud = mac.path("Library/CloudStorage/Drive");
    fs::create_dir_all(&cloud).unwrap();
    let why = keep::switch_on(&mac.store, &cloud, 1).unwrap_err();
    assert_eq!(why.status, 403);
    assert!(why.message.contains("leaves this Mac"), "{}", why.message);
    assert!(keep::export_everything(&mac.store, &cloud, 1).is_err());
    assert_eq!(fs::read_dir(&cloud).unwrap().count(), 0);
    assert_eq!(keep::status(&mac.store).unwrap()["on"], false);
}

#[test]
fn a_backup_folder_that_holds_the_notes_folder_still_gets_the_notes() {
    let mac = filled();
    let above = mac.dir.path().to_path_buf();
    let key = keep::switch_on(&mac.store, &above, 1).unwrap();
    let file = keep::make(&mac.store, 1).unwrap();
    let zip = keep::unsealed(&file, Some(&key)).unwrap();
    assert!(zip.file_names().any(|name| name == "notes/Meetings/Monday.md"), "{:?}", zip.file_names().collect::<Vec<_>>());
}

#[test]
fn empty_folders_and_names_with_a_backslash_come_back() {
    let mac = filled();
    fs::create_dir_all(mac.vault.root().join("Projects/Later")).unwrap();
    fs::write(mac.vault.root().join("a\\b.md"), "odd name").unwrap();
    let (key, file) = backed_up(&mac, crew_core::now());
    let (dir, _, _) = brought_back(&file, Some(&key));
    let restored = dir.path().join("restored");
    assert!(restored.join("Projects/Later").is_dir());
    assert_eq!(fs::read_to_string(restored.join("a\\b.md")).unwrap(), "odd name");
}

#[test]
fn a_workspace_that_others_joined_later_says_why_there_is_no_backup() {
    let mac = filled();
    keep::switch_on(&mac.store, &mac.disk(), 1).unwrap();
    mac.store.write(|db| workspaces::introduce(db, "member@example.invalid")).unwrap();
    assert!(keep::daily(&mac.store, 2 * DAY).is_err());
    let status = keep::status(&mac.store).unwrap();
    assert!(status["problem"].as_str().unwrap().contains("Other people"), "{status}");
    assert_eq!(status["noBackupSince"], 1);
}

#[test]
fn while_the_app_runs_the_backup_of_the_day_is_made_by_itself() {
    let mac = filled();
    keep::switch_on(&mac.store, &mac.disk(), crew_core::now()).unwrap();
    let dispatcher = keep::Dispatcher::start(mac.store.clone(), || true);
    let started = std::time::Instant::now();
    while keep::archives(&mac.disk()).is_empty() {
        assert!(started.elapsed().as_secs() < 30, "no backup was made");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    dispatcher.stop();
}

/// What a window is shown of the one job, and what is stored of it.
fn job_of(store: &Store) -> (String, String) {
    let found: (String, String) = store
        .read(|db| {
            let sql = "SELECT workspace,id FROM entries WHERE kind='job'";
            Ok(db.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?)))?)
        })
        .unwrap();
    store
        .view(&found.0, OWNER, |ctx| {
            let job = ctx.find(&found.1)?;
            let mut items = vec![job.view()];
            for present in crew_core::module::all().filter_map(|m| m.present) {
                present(ctx, &mut items)?;
            }
            Ok((items.remove(0).to_string(), job.view().to_string()))
        })
        .unwrap()
}

/// Says that the run of `filled` read `note` in the open folder, as a run does.
fn read_note(mac: &Mac, note: &str) {
    let vault = crew_core::vault_id(mac.vault.root());
    mac.store
        .write(|db| {
            let sql = "UPDATE entries SET data=json_set(data,'$.notes',json_array(?1),'$.vault',?2,\
                       '$.result','QUOTE of the note') WHERE kind='job'";
            db.execute(sql, [note, &vault])?;
            Ok(())
        })
        .unwrap();
}

/// Opens a brought back computer with its restored notes folder, as the app does.
fn open_again(store: Arc<Store>, notes: &Path) -> (WorkspaceVault, Arc<Store>) {
    let vault = WorkspaceVault::open_or_init(notes, "Test").unwrap();
    let path = store.path().to_path_buf();
    drop(store);
    let store = Store::open(path, Arc::new(config(&vault))).unwrap();
    (vault, store)
}

#[test]
fn an_answer_that_read_notes_is_shown_after_everything_is_brought_back() {
    let mac = filled();
    let note = mac.vault.upsert_note(None, "Garden", "roses", None, None, vec![]).unwrap();
    read_note(&mac, &note.id);
    let (key, file) = backed_up(&mac, crew_core::now());
    let open = keep::export_everything(&mac.store, &mac.disk(), crew_core::now()).unwrap();
    for (file, key) in [(file, Some(key)), (PathBuf::from(open["file"].as_str().unwrap()), None)] {
        let (dir, store, _) = brought_back(&file, key.as_deref());
        let (_, store) = open_again(store, &dir.path().join("restored"));
        let (shown, _) = job_of(&store);
        assert!(shown.contains("QUOTE of the note"), "{shown}");
    }
}

#[test]
fn a_backup_keeps_the_words_of_runs_that_used_a_locked_note_and_the_open_copy_says_it_does_not() {
    let mac = filled();
    let note = mac.vault.upsert_note(None, "Garden", "roses", None, None, vec![]).unwrap();
    let locked = mac.vault.lock_note(&note.id, "a long passphrase").unwrap();
    read_note(&mac, &locked.id);
    let (key, file) = backed_up(&mac, crew_core::now());
    let (dir, store, _) = brought_back(&file, Some(&key));
    let (vault, store) = open_again(store, &dir.path().join("restored"));
    let (shown, stored) = job_of(&store);
    assert!(!shown.contains("QUOTE"), "{shown}");
    assert!(stored.contains("QUOTE of the note"), "{stored}");
    vault.unlock_note(&locked.id, "a long passphrase", true).unwrap();
    let (shown, _) = job_of(&store);
    assert!(shown.contains("QUOTE of the note"), "{shown}");

    let made = keep::export_everything(&mac.store, &mac.disk(), crew_core::now()).unwrap();
    assert!(made["notIncluded"].to_string().contains("locked"), "{made}");
    let mut zip = keep::unsealed(Path::new(made["file"].as_str().unwrap()), None).unwrap();
    let mut rows = String::new();
    zip.by_name("records/entries.json").unwrap().read_to_string(&mut rows).unwrap();
    assert!(!rows.contains("QUOTE"));
}

#[test]
fn what_a_backup_could_not_take_is_named() {
    let mac = filled();
    std::os::unix::fs::symlink(mac.disk(), mac.vault.root().join("Elsewhere")).unwrap();
    fs::write(mac.vault.root().join(".Away.md.icloud"), "marker").unwrap();
    backed_up(&mac, crew_core::now());
    let status = keep::status(&mac.store).unwrap();
    assert_eq!(status["unread"], 2, "{status}");
    let named = status["missing"].to_string();
    assert!(named.contains("Elsewhere") && named.contains("Away.md"), "{status}");
}

#[test]
fn a_yes_to_a_cloud_folder_given_later_holds_for_the_daily_backup() {
    use workspace_core::privacy::{PrivacySettings, remember_cloud_yes, save_privacy_settings};
    let mac = filled();
    let root = mac.vault.root();
    let open = PrivacySettings { model_mode: "cloud_enabled".into(), ..Default::default() };
    save_privacy_settings(root, open).unwrap();
    remember_cloud_yes(root, true).unwrap();
    let cloud = mac.path("Library/CloudStorage/Drive");
    fs::create_dir_all(&cloud).unwrap();
    keep::switch_on(&mac.store, &cloud, 1).unwrap();
    remember_cloud_yes(root, false).unwrap();
    assert_eq!(keep::daily(&mac.store, 2 * DAY).unwrap_err().status, 403);
    // Back up now, and yes to the question.
    let address = cloud.canonicalize().unwrap().to_string_lossy().into_owned();
    let now = guard::policy::by_hand(Some(address), async { keep::make(&mac.store, 3 * DAY) });
    futures::executor::block_on(now).0.unwrap();
    assert!(keep::daily(&mac.store, 4 * DAY).unwrap());
}

#[test]
fn a_deleted_account_is_not_another_person() {
    use crew_core::account_removal;
    let mac = filled();
    let review = mac.store.read(|db| account_removal::preview(db, OWNER)).unwrap();
    let confirm = serde_json::from_value(json!({"email": OWNER, "review": review})).unwrap();
    mac.store.write(|db| account_removal::remove(db, &mac.store.config, OWNER, &confirm)).unwrap();
    // The next start.
    mac.store.write(|db| workspaces::introduce(db, OWNER)).unwrap();
    keep::switch_on(&mac.store, &mac.disk(), 1).unwrap();
}

#[test]
fn documents_that_icloud_syncs_are_asked_about_too() {
    let mac = filled();
    let folder = mac.path("Documents/backup");
    fs::create_dir_all(&folder).unwrap();
    fs::create_dir_all(mac.path("Library/Mobile Documents/com~apple~CloudDocs/Documents")).unwrap();
    let why = keep::export_everything(&mac.store, &folder, 1).unwrap_err();
    assert_eq!(why.status, 403, "{}", why.message);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
}
