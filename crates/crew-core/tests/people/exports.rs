//! Snapshot, expiry, cancellation and identity checks for account-wide downloads.

use std::io::{Cursor, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crew_core::exports::{self, ARCHIVE_LIMIT, BLOCK, Dispatcher};
use crew_core::{now, workspaces};
use serde_json::{Value, json};
use zip::ZipArchive;

use crate::case::{Case, OTHER, OWNER, denied};

static RUN: AtomicBool = AtomicBool::new(false);

impl Case {
    fn status(&self, actor: &str) -> Value {
        self.store.read(|db| exports::status(db, actor, now())).unwrap()
    }
    fn request(&self, actor: &str, previous: &str) -> crew_core::Result<Value> {
        self.store.write(|db| exports::request(db, actor, previous))
    }
    fn build(&self) {
        assert!(exports::step(&self.store, now(), ARCHIVE_LIMIT, &RUN).unwrap());
    }
    fn size(&self, actor: &str, id: &str) -> crew_core::Result<u64> {
        self.store.read(|db| exports::downloadable(db, actor, id, now()))
    }
    fn archive(&self, actor: &str, id: &str) -> ZipArchive<Cursor<Vec<u8>>> {
        let (size, mut data) = (self.size(actor, id).unwrap(), vec![]);
        while (data.len() as u64) < size {
            data.extend(exports::chunk(&self.store, actor, id, data.len() as u64, BLOCK).unwrap().unwrap());
        }
        assert_eq!(data.len() as u64, size);
        ZipArchive::new(Cursor::new(data)).unwrap()
    }
}

fn file(zip: &mut ZipArchive<Cursor<Vec<u8>>>, name: &str) -> Vec<u8> {
    let mut data = vec![];
    zip.by_name(name).unwrap().read_to_end(&mut data).unwrap();
    data
}

/// Every file in the archive, one after another.
fn combined(zip: &mut ZipArchive<Cursor<Vec<u8>>>) -> String {
    let names: Vec<_> = zip.file_names().map(String::from).collect();
    assert!(names.iter().all(|n| !n.starts_with('/') && !n.split('/').any(|part| part == "..")));
    names.iter().map(|n| String::from_utf8_lossy(&file(zip, n)).to_string()).collect()
}

fn note(text: &str) -> Value {
    json!({"title": "Note", "text": text, "area": "Business", "state": "active"})
}

#[test]
fn zip_is_personal_across_workspaces_and_keeps_original_file_bytes() {
    let case = Case::new();
    case.join(OTHER, "member");
    let second = case.store.write(|db| workspaces::create_workspace(db, &case.store.config, OWNER, "Second")).unwrap();
    let page = json!({"name": "Handbook", "type": "Pages", "text": "# Notes\nThis is the second workspace."});
    let other_page = case.store.edit(&second, OWNER, |ctx| ctx.create("artifact", page, "private")).unwrap();
    let mine = case.seed(OWNER, "knowledge", note("My own note"), "private");
    case.seed(OTHER, "knowledge", note("Hidden by owner"), "private");
    let page = |name: &str, text: &str| json!({"name": name, "type": "Pages", "text": text});
    case.seed(OTHER, "artifact", page("Somebody else", "A private file"), "private");
    case.seed(OTHER, "artifact", page("Shared by another", "Another member"), "workspace");
    // Temporary worker state must never be included.
    let job = case.job(OWNER, &case.main, json!({"status": "running", "claim": "internal-worker-only",
        "run": {"system": "internal-worker-only"}}));
    let content = "Hello, world.\n".repeat(90_000).into_bytes();
    let data = json!({"name": "../a sample.csv", "type": "Documents", "text": "Hello", "uploaded": true});
    let upload = case.seed(OWNER, "artifact", data, "private");
    let insert = "INSERT INTO binaries VALUES(?,?)";
    case.store.write(|db| Ok(db.execute(insert, (&upload.id, &content))?)).unwrap();

    let queued = case.request(OWNER, "").unwrap();
    assert_eq!(queued["state"], "queued");
    let id = queued["id"].as_str().unwrap();
    denied(409, case.request(OWNER, ""));
    denied(409, case.request(OWNER, id));
    denied(404, case.size(OWNER, id));
    case.build();
    let ready = case.status(OWNER);
    assert_eq!((&ready["state"], &ready["files"]), (&json!("ready"), &json!(2)));
    assert_eq!(ready["expires"].as_i64().unwrap() - ready["completed"].as_i64().unwrap(), 7 * 86_400_000);
    assert_eq!(case.status(OTHER), json!({"state": "none"}));
    denied(404, case.size(OTHER, id));
    denied(404, case.store.write(|db| exports::remove(db, OTHER, id)));

    let mut zip = case.archive(OWNER, id);
    let readme = String::from_utf8(file(&mut zip, "README.md")).unwrap();
    assert!(readme.contains("keeps each formula as text"), "{readme}");
    let all = combined(&mut zip);
    for hidden in ["Hidden by owner", "A private file", "Shared by another", "internal-worker-only"] {
        assert!(!all.contains(hidden), "{hidden}");
    }
    let wid = &case.wid;
    let text = |data: Vec<u8>| String::from_utf8(data).unwrap();
    assert!(text(file(&mut zip, &format!("workspaces/{wid}/knowledge/{}.md", mine.id))).contains("My own note"));
    assert!(text(file(&mut zip, &format!("workspaces/{wid}/job/{}.md", job.id))).contains("## Request"));
    let name = format!("workspaces/{second}/files/{}-Handbook.md", other_page.id);
    assert!(text(file(&mut zip, &name)).contains("second workspace"));
    assert_eq!(file(&mut zip, &format!("workspaces/{wid}/files/{}-a-sample.csv", upload.id)), content);
    let account: Value = serde_json::from_slice(&file(&mut zip, "account.json")).unwrap();
    assert_eq!(account["workspaces"], json!([wid, second]));
    let index: Value = serde_json::from_slice(&file(&mut zip, &format!("workspaces/{wid}/index.json"))).unwrap();
    assert_eq!((&index["name"], &index["role"]), (&json!("Studio"), &json!("owner")));
}

#[test]
fn room_access_and_member_removal_revoke_download_even_after_rejoin() {
    let case = Case::new();
    case.join(OTHER, "member");
    let agent = case.hire("Specialist", json!({"scope": "workspace"}));
    let (mut room, _) = case.room(OWNER, "Studio", &agent, &[OTHER]);
    let mut data = note("Only in Studio");
    data["room"] = room.id.as_str().into();
    case.seed(OTHER, "knowledge", data, "room");
    let queued = case.request(OTHER, "").unwrap();
    let id = queued["id"].as_str().unwrap();
    case.build();
    assert!(combined(&mut case.archive(OTHER, id)).contains("Only in Studio"));
    case.open(OWNER, |ctx| {
        room.set("members", json!([])).set("shared", false);
        ctx.save(&mut room)
    })
    .unwrap();
    denied(404, case.size(OTHER, id));
    let queued = case.request(OTHER, "").unwrap();
    let id = queued["id"].as_str().unwrap();
    case.build();
    assert!(!combined(&mut case.archive(OTHER, id)).contains("Only in Studio"));
    case.act("people.remove", json!({"address": OTHER}));
    case.join(OTHER, "member");
    denied(404, case.size(OTHER, id));
}

#[test]
fn revoke_while_building_and_cancel_while_streaming() {
    let case = Case::new();
    case.join(OTHER, "member");
    case.request(OTHER, "").unwrap();
    let (id, owner) = exports::claim(&case.store, now()).unwrap().unwrap();
    assert_eq!((&*owner, &case.status(OTHER)["state"]), (OTHER, &json!("preparing")));
    let packed = exports::pack(&case.store, &owner, ARCHIVE_LIMIT, &RUN).unwrap();
    case.act("people.remove", json!({"address": OTHER}));
    exports::publish(&case.store, &owner, &id, packed).unwrap();
    assert_eq!(case.status(OTHER)["state"], "none");

    let queued = case.request(OWNER, "").unwrap();
    let id = queued["id"].as_str().unwrap();
    case.build();
    let read = |offset| exports::chunk(&case.store, OWNER, id, offset, 128).unwrap();
    assert_eq!(read(0).unwrap().len(), 128);
    case.store.write(|db| exports::remove(db, OWNER, id)).unwrap();
    assert_eq!(read(128), None);
}

#[test]
fn preparing_recovers_after_restart_failure_retry_and_expiry() {
    let case = Case::new();
    let queued = case.request(OWNER, "").unwrap();
    let id = queued["id"].as_str().unwrap();
    // A process that stopped half way leaves this state behind.
    exports::claim(&case.store, now()).unwrap();
    exports::step(&case.store, now(), 1, &RUN).unwrap();
    let failed = case.status(OWNER);
    assert_eq!(failed["state"], "failed");
    assert_eq!(failed["error"], "Your records alone exceed the 512 MiB local limit, so no export was made.");
    assert_ne!(case.request(OWNER, id).unwrap()["id"], id);
    // Stopping the app leaves the request for the next start.
    exports::step(&case.store, now(), ARCHIVE_LIMIT, &AtomicBool::new(true)).unwrap();
    assert_eq!(case.status(OWNER)["state"], "preparing");
    case.build();
    let ready = case.status(OWNER);
    let (id, expires) = (ready["id"].as_str().unwrap(), ready["expires"].as_i64().unwrap());
    denied(404, case.store.read(|db| exports::downloadable(db, OWNER, id, expires)));
    let later = case.store.read(|db| exports::status(db, OWNER, expires)).unwrap();
    assert_eq!((&later["state"], &later["size"]), (&json!("expired"), &json!(0)));
    assert!(!exports::step(&case.store, expires + 1, ARCHIVE_LIMIT, &RUN).unwrap());
    assert_eq!(case.count("SELECT count(archive) FROM personal_exports"), 0);
}

#[test]
fn the_dispatcher_builds_requests_until_stopped() {
    let case = Case::new();
    let dispatcher = Dispatcher::start(case.store.clone(), || true);
    let until = Instant::now() + Duration::from_secs(20);
    case.request(OWNER, "").unwrap();
    while case.status(OWNER)["state"] != "ready" {
        assert!(Instant::now() < until, "{}", case.status(OWNER));
        std::thread::sleep(Duration::from_millis(50));
    }
    dispatcher.stop();
    let id = case.status(OWNER)["id"].as_str().unwrap().to_string();
    case.store.write(|db| exports::remove(db, OWNER, &id)).unwrap();
    case.request(OWNER, "").unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(case.status(OWNER)["state"], "queued");
}

#[test]
fn exports_wait_until_this_process_does_the_background_work() {
    let case = Case::new();
    let leading = Arc::new(AtomicBool::new(false));
    let leads = leading.clone();
    let dispatcher = Dispatcher::start(case.store.clone(), move || leads.load(Ordering::Relaxed));
    case.request(OWNER, "").unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(case.status(OWNER)["state"], "queued");
    leading.store(true, Ordering::Relaxed);
    let until = Instant::now() + Duration::from_secs(20);
    while case.status(OWNER)["state"] != "ready" {
        assert!(Instant::now() < until, "{}", case.status(OWNER));
        std::thread::sleep(Duration::from_millis(50));
    }
    dispatcher.stop();
}

#[test]
fn a_file_too_large_or_unreadable_is_named_and_the_rest_completes() {
    let case = Case::new();
    let limit = 2 * BLOCK as u64;
    let upload = |name: &str| {
        case.seed(OWNER, "artifact", json!({"name": name, "type": "Documents", "text": "", "uploaded": true}), "private")
    };
    let (big, lost, kept) = (upload("video.bin"), upload("lost.bin"), upload("small.txt"));
    let insert = |id: &str, content: Vec<u8>| {
        let sql = "INSERT INTO binaries VALUES(?,?)";
        case.store.write(|db| Ok(db.execute(sql, (id, &content))?)).unwrap();
    };
    insert(&big.id, vec![7; 3 * BLOCK]);
    insert(&kept.id, b"small and whole".to_vec());
    let queued = case.request(OWNER, "").unwrap();
    let id = queued["id"].as_str().unwrap();
    assert!(exports::step(&case.store, now(), limit, &RUN).unwrap());
    let ready = case.status(OWNER);
    assert_eq!((&ready["state"], &ready["files"], &ready["leftOut"]), (&json!("ready"), &json!(1), &json!(2)));
    let mut zip = case.archive(OWNER, id);
    let wid = &case.wid;
    let list = String::from_utf8(file(&mut zip, "left-out.md")).unwrap();
    assert!(list.contains("`video.bin` in Studio: 3.0 MiB. It is larger than the room left"), "{list}");
    assert!(list.contains("`lost.bin`") && list.contains("could not be read"), "{list}");
    assert_eq!(file(&mut zip, &format!("workspaces/{wid}/files/{}-small.txt", kept.id)), b"small and whole");
    let index: Value = serde_json::from_slice(&file(&mut zip, &format!("workspaces/{wid}/index.json"))).unwrap();
    let records = index["records"].as_array().unwrap();
    let entry = |id: &str| records.iter().find(|r| r["id"] == id).unwrap();
    assert!(entry(&kept.id)["file"].is_string() && entry(&big.id).get("file").is_none());
    assert!(entry(&lost.id).get("file").is_none());
    let readme = String::from_utf8(file(&mut zip, "README.md")).unwrap();
    assert!(readme.contains("left-out.md") && readme.contains("How to open it"), "{readme}");
}
