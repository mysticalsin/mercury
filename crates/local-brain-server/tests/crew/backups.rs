//! Backups in Settings, restoring one, and the page shown for a damaged workspace.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crew_core::{Store, backup};
use local_brain_server::crew::recovery;
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, TOKEN, config, refused};

fn database<'a>(list: &'a Value, key: &str) -> &'a Value {
    list["databases"].as_array().unwrap().iter().find(|d| d["key"] == key).unwrap_or_else(|| panic!("{key}: {list}"))
}

fn count(path: &Path, sql: &str) -> i64 {
    Connection::open(path).unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
}

const AGENTS: &str = "SELECT count(*) FROM entries WHERE kind='agent'";

/// Files beside `path` whose name starts with its name and this.
fn beside(path: &Path, then: &str) -> Vec<PathBuf> {
    let start = format!("{}{then}", path.file_name().unwrap().to_str().unwrap());
    let entries = fs::read_dir(path.parent().unwrap()).unwrap().flatten();
    let named = entries.filter(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        name.starts_with(&start) && !name.ends_with("-wal") && !name.ends_with("-shm")
    });
    named.map(|e| e.path()).collect()
}

#[tokio::test]
async fn a_chosen_backup_comes_back_at_the_next_start_after_the_present_is_kept() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    me.act(&wid, "agent.hire", json!({"name": "Kept", "purpose": "Stays"})).await;
    let sealed = json!({"token": "sealed:AAAA"});
    case.seed(&wid, OWNER, "secret_like", sealed, "private");
    let job = case.seed(&wid, OWNER, "job", json!({"status": "queued", "prompt": "Old work"}), "private").id;
    let file = backup::copy(&case.path(), backup::Kind::Daily).unwrap();
    me.act(&wid, "agent.hire", json!({"name": "Later", "purpose": "Goes"})).await;
    let both = count(&case.path(), AGENTS);
    let copy = backup::folder(&case.path()).join(&file);
    let raw = "SELECT data FROM entries WHERE kind='secret_like'";
    let read = |p: &Path| Connection::open(p).unwrap().query_row(raw, [], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(read(&copy), read(&case.path()), "sealed values are copied as they are");

    let list = me.get("/api/backups").await;
    let workspace = database(&list, "workspace");
    assert!(workspace["backups"].as_array().unwrap().iter().any(|c| c["file"] == file && c["made"].is_i64()), "{list}");
    assert_eq!((&workspace["damaged"], &workspace["planned"]), (&Value::Null, &Value::Null));

    let ask = json!({"database": "workspace", "file": file});
    assert_eq!(me.post("/api/backups/restore", ask.clone()).await, json!({"restartNeeded": true}));
    assert_eq!(database(&me.get("/api/backups").await, "workspace")["planned"], file);
    assert_eq!(count(&case.path(), AGENTS), both, "nothing changes under a running Mercury");
    me.post("/api/backups/cancel", json!({})).await;
    assert_eq!(database(&me.get("/api/backups").await, "workspace")["planned"], Value::Null);
    me.post("/api/backups/restore", ask).await;

    // Quit: a restore waits for as long as anything has the workspace open.
    me.state.store.release();
    case.store.release();
    let next = case.serve(OWNER).await;
    assert_eq!(count(&case.path(), AGENTS), both - 1);
    let workspace = database(&next.get("/api/backups").await, "workspace").clone();
    assert_eq!(workspace["planned"], Value::Null);
    assert!(workspace["note"].as_str().unwrap().contains("restored"), "{workspace}");
    let before = workspace["backups"].as_array().unwrap().iter().find(|c| c["kind"] == "restore").expect("the present");
    let before = backup::folder(&case.path()).join(before["file"].as_str().unwrap());
    assert_eq!(count(&before, AGENTS), both);
    let run = next.state.store.view(&wid, OWNER, |ctx| ctx.get(&job, "job")).unwrap();
    assert_eq!(run.text("status"), "failed", "work from the backup does not start by itself");
}

#[tokio::test]
async fn backups_are_made_once_a_day_when_something_changed() {
    let case = Case::new();
    let daily = || backup::list(&case.path()).iter().filter(|c| c.kind == "daily").count();
    case.studio().await;
    let made = daily();
    case.serve(OWNER).await;
    assert_eq!(daily(), made.max(1), "not twice on one day");
    // A day later with changes, one more. Without changes, none.
    let folder = backup::folder(&case.path());
    let age = || {
        for (at, copy) in backup::list(&case.path()).iter().rev().enumerate() {
            fs::rename(folder.join(&copy.file), folder.join(format!("2000010{}T000000000-daily.sqlite", at + 1))).unwrap();
        }
    };
    let before = daily();
    age();
    case.serve(OWNER).await;
    assert_eq!(daily(), before + 1, "the workspace made above is new since the first copy");
    age();
    case.serve(OWNER).await;
    assert_eq!(daily(), before + 1, "nothing changed");
    for _ in 0..8 {
        backup::copy(&case.path(), backup::Kind::Daily).unwrap();
    }
    assert_eq!(daily(), backup::KEEP);
}

#[tokio::test]
async fn only_the_person_at_this_computer_restores_and_only_a_listed_backup() {
    let case = Case::new();
    let (me, _) = case.studio().await;
    let file = backup::copy(&case.path(), backup::Kind::Daily).unwrap();
    for body in [
        json!({"database": "workspace", "file": "../workspace.sqlite"}),
        json!({"database": "other", "file": file}),
    ] {
        refused(me.try_post("/api/backups/restore", body).await, 422).await;
    }
    for request in [
        me.http.get(format!("{}/api/backups", me.base)),
        me.http.post(format!("{}/api/backups/restore", me.base)).json(&json!({"database": "workspace", "file": file})),
    ] {
        assert!(request.send().await.unwrap().status().is_client_error());
    }
    // The files themselves are served by nothing.
    refused(me.try_get(&format!("/workspace.sqlite.backups/{file}")).await, 404).await;
    assert_eq!(backup::planned(&case.path()), None);
}

#[tokio::test]
async fn only_the_owner_of_every_workspace_restores_or_cancels() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let other = case.serve(OTHER).await;
    me.join(&wid, &other, "admin").await;
    let file = backup::copy(&case.path(), backup::Kind::Daily).unwrap();
    let ask = json!({"database": "workspace", "file": file});
    refused(other.try_post("/api/backups/restore", ask.clone()).await, 403).await;
    assert_eq!(backup::planned(&case.path()), None);
    me.post("/api/backups/restore", ask.clone()).await;
    refused(other.try_post("/api/backups/cancel", json!({})).await, 403).await;
    assert_eq!(backup::planned(&case.path()).as_deref(), Some(file.as_str()));
    // Owning one workspace is not enough while another has another owner.
    other.post("/api/workspaces", json!({"name": "Own"})).await;
    refused(other.try_post("/api/backups/restore", ask).await, 403).await;
    refused(me.try_post("/api/backups/cancel", json!({})).await, 403).await;
}

#[tokio::test]
async fn deleting_an_account_leaves_no_copy_of_it() {
    let case = Case::new();
    let (me, _) = case.studio().await;
    let old = backup::copy(&case.path(), backup::Kind::Daily).unwrap();
    let review = me.get("/api/account/removal").await;
    me.post("/api/account/removal", json!({"email": OWNER, "review": review})).await;
    let copies = backup::list(&case.path());
    assert!(copies.iter().all(|c| c.file != old));
    for copy in copies {
        let path = backup::folder(&case.path()).join(copy.file);
        assert_eq!(count(&path, "SELECT count(*) FROM accounts WHERE address='owner@example.invalid'"), 0);
    }
}

#[tokio::test]
async fn deleting_an_account_leaves_nothing_of_it_in_the_file_either() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    case.seed(&wid, OWNER, "job", json!({"status": "completed", "prompt": "xylophone-secret"}), "private");
    let review = me.get("/api/account/removal").await;
    me.post("/api/account/removal", json!({"email": OWNER, "review": review})).await;
    for suffix in ["", "-wal"] {
        let mut path = case.path().into_os_string();
        path.push(suffix);
        let bytes = fs::read(&path).unwrap_or_default();
        let found = bytes.windows(16).any(|part| part == b"xylophone-secret");
        assert!(!found, "still in workspace.sqlite{suffix}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_backup_that_cannot_be_read_right_now_is_not_called_damaged() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    let good = kept(&path);
    wreck(&path);
    let copy = backup::folder(&path).join(&good);
    let page = Page::serve(&path).await;
    for shut in [copy, backup::folder(&path)] {
        let before = fs::metadata(&shut).unwrap().permissions();
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o0)).unwrap();
        let shown = page.read().await;
        let empty = page.post(json!({"file": null})).send().await.unwrap();
        fs::set_permissions(&shut, before).unwrap();
        assert!(shown.contains("could not read") && !shown.contains("empty workspace"), "{shown}");
        assert!(empty.status().is_client_error() || empty.status().is_server_error());
        assert_eq!(fs::read(&path).unwrap(), vec![7u8; 9000]);
    }
    assert!(page.read().await.contains(&good));
}

struct Page {
    base: String,
    http: reqwest::Client,
}

impl Page {
    async fn serve(db: &Path) -> Page {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = recovery::router(db, port, TOKEN).unwrap().expect("damaged");
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        Page { base: format!("http://127.0.0.1:{port}"), http }
    }

    async fn read(&self) -> String {
        let reply = self.http.get(&self.base).bearer_auth(TOKEN).send().await.unwrap();
        assert_eq!(reply.status(), 200);
        reply.text().await.unwrap()
    }

    fn post(&self, body: Value) -> reqwest::RequestBuilder {
        let request = self.http.post(format!("{}/api/recovery", self.base)).json(&body);
        request.bearer_auth(TOKEN).header("x-mercury", "local")
    }
}

fn wreck(path: &Path) {
    fs::write(path, vec![7u8; 9000]).unwrap();
}

/// A workspace with one agent, closed, and one backup of it.
fn kept(path: &Path) -> String {
    let store = Store::open(path, Arc::new(config(OWNER))).unwrap();
    store.write(|db| Ok(db.execute("INSERT INTO accounts(address,name,instance) VALUES('a@b.invalid','Kept','i')", [])?)).unwrap();
    drop(store);
    backup::copy(path, backup::Kind::Daily).unwrap()
}

#[tokio::test]
async fn a_damaged_workspace_offers_the_last_good_backup_and_waits_for_a_yes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    assert!(recovery::router(&path, 1, TOKEN).unwrap().is_none(), "a first start is not damage");
    let good = kept(&path);
    assert!(recovery::router(&path, 1, TOKEN).unwrap().is_none());
    // A newer copy that is broken is passed over.
    let bad = backup::folder(&path).join("29990101T000000000-daily.sqlite");
    wreck(&bad);
    wreck(&path);
    let page = Page::serve(&path).await;
    let shown = page.read().await;
    let made = backup::list(&path).iter().find(|c| c.file == good).unwrap().made;
    assert!(shown.contains("damaged") && shown.contains(&format!("data-ms=\"{made}\"")), "{shown}");
    assert!(shown.contains(&good) && !shown.contains("29990101"), "{shown}");
    assert!(shown.contains("locked later"), "{shown}");
    assert_eq!(fs::read(&path).unwrap(), vec![7u8; 9000], "looking changes nothing");
    assert!(beside(&path, ".damaged-").is_empty());

    let body = json!({"file": good});
    let anonymous = page.http.post(format!("{}/api/recovery", page.base)).json(&body).send().await.unwrap();
    assert_eq!(anonymous.status(), 401);
    let unmarked = page.http.post(format!("{}/api/recovery", page.base)).bearer_auth(TOKEN).json(&body);
    assert_eq!(unmarked.send().await.unwrap().status(), 403);
    for wrong in [json!({"file": "29990101T000000000-daily.sqlite"}), json!({"file": null}), json!({"file": "x"})] {
        refused(page.post(wrong).send().await.unwrap(), 422).await;
    }
    let other = page.http.get(format!("{}/api/session", page.base)).bearer_auth(TOKEN).send().await.unwrap();
    refused(other, 503).await;

    assert_eq!(page.post(body).send().await.unwrap().status(), 200);
    assert_eq!(count(&path, "SELECT count(*) FROM accounts"), 1);
    let damaged = beside(&path, ".damaged-");
    assert_eq!(damaged.len(), 1);
    assert_eq!(fs::read(&damaged[0]).unwrap(), vec![7u8; 9000]);
    assert!(page.read().await.contains("open it again"));
}

#[tokio::test]
async fn without_a_usable_backup_an_empty_workspace_needs_a_yes_too() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    wreck(&path);
    let page = Page::serve(&path).await;
    assert!(page.read().await.contains("no backup"));
    assert_eq!(fs::read(&path).unwrap(), vec![7u8; 9000]);
    assert_eq!(page.post(json!({"file": null})).send().await.unwrap().status(), 200);
    assert_eq!(fs::read(&beside(&path, ".damaged-")[0]).unwrap(), vec![7u8; 9000]);
    Store::open(&path, Arc::new(config(OWNER))).unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn when_the_damaged_file_cannot_be_moved_nothing_is_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    let good = kept(&path);
    wreck(&path);
    let page = Page::serve(&path).await;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).unwrap();
    let reply = page.post(json!({"file": good})).send().await.unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    assert!(refused(reply, 500).await.contains("Nothing was replaced"));
    assert_eq!(fs::read(&path).unwrap(), vec![7u8; 9000]);
}

#[tokio::test]
async fn hovers_memory_is_kept_safe_the_same_way() {
    let case = Case::new();
    let (me, _) = case.studio().await;
    me.post("/api/hover/settings", json!({"model": ""})).await;
    me.get("/api/hover/history").await;
    let folder = database(&me.get("/api/backups").await, "hover")["folder"].as_str().unwrap().to_string();
    let path = PathBuf::from(folder.strip_suffix(".backups").unwrap());

    // An older memory is copied before it is updated.
    Connection::open(&path).unwrap().execute_batch("PRAGMA user_version=2").unwrap();
    me.get("/api/hover/history").await;
    let copies = backup::list(&path);
    let upgrade = copies.iter().find(|c| c.kind == "upgrade").expect("a copy before the update");
    assert_eq!(count(&backup::folder(&path).join(&upgrade.file), "PRAGMA user_version"), 2);

    // A newer one is refused and left alone.
    Connection::open(&path).unwrap().execute_batch("PRAGMA journal_mode=DELETE; PRAGMA user_version=99").unwrap();
    let before = fs::read(&path).unwrap();
    let why = refused(me.try_get("/api/hover/history").await, 500).await;
    assert!(why.contains("newer version"), "{why}");
    assert_eq!(fs::read(&path).unwrap(), before);

    // A damaged one is said, and replaced only on request.
    wreck(&path);
    let why = refused(me.try_get("/api/hover/history").await, 500).await;
    assert!(why.contains("damaged") && why.contains("Settings"), "{why}");
    let hover = database(&me.get("/api/backups").await, "hover").clone();
    assert!(hover["damaged"].as_str().unwrap().contains("damaged"), "{hover}");
    assert_eq!(fs::read(&path).unwrap(), vec![7u8; 9000]);
    let file = hover["backups"][0]["file"].clone();
    let done = me.post("/api/backups/restore", json!({"database": "hover", "file": file})).await;
    assert_eq!(done, json!({"restartNeeded": false}));
    me.get("/api/hover/history").await;
    assert_eq!(fs::read(&beside(&path, ".damaged-")[0]).unwrap(), vec![7u8; 9000]);
}
