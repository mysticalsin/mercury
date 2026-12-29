//! What a restore of a server must not give back, beyond the cases in server_backup.rs. All
//! identities and keys are synthetic.

use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crew_core::keep::server;
use crew_core::sign_in::{Accounts, Joining};
use crew_core::workspaces::answer_invite;
use crew_core::{Config, Store};
use guard::secrets::seal_under;
use serde_json::{Value, json};

const FIRST: &str = "first-server-secret-0123456789abcdef";
const OWNER: &str = "owner@example.invalid";
const PAT: &str = "pat@example.invalid";
const NOW: i64 = 1_800_000_000_000;
const DAY: i64 = 86_400_000;

fn open(data: &Path) -> Arc<Store> {
    Store::open(data.join("workspace.sqlite"), Arc::new(Config::default())).unwrap()
}

/// A server with an owner, one more person and the owner's workspace.
fn filled() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let accounts = Accounts::with_rounds(store.clone(), NonZeroU32::new(10).unwrap());
    let password = "correct horse battery";
    let code = accounts.owner_code(NOW).unwrap();
    accounts.use_code(&code, Joining { address: OWNER, name: "Robin", password }, "Laptop", NOW).unwrap();
    let code = accounts.link_code(PAT, NOW).unwrap();
    accounts.use_code(&code, Joining { password, ..Joining::default() }, "Phone", NOW).unwrap();
    let sql = format!(
        "INSERT INTO workspaces(id,name,created) VALUES('w1','Project',1); \
         INSERT INTO members(workspace,address,role) VALUES('w1','{OWNER}','owner')"
    );
    store.write(|db| Ok(db.execute_batch(&sql)?)).unwrap();
    dir
}

fn file_of(data: &Path) -> (PathBuf, String) {
    let key = server::show_key(data, FIRST, false, NOW).unwrap();
    let newest = server::newest(data).unwrap().unwrap();
    (server::file_of(data, &newest.name).unwrap(), key)
}

fn restore(data: &Path, file: &Path, key: &str) {
    server::prepare(data, FIRST, file, key, NOW + DAY).unwrap();
    assert!(server::apply(data).unwrap());
}

/// One action on the people of the owner's workspace, as its page does it.
fn people(store: &Arc<Store>, name: &str, input: Value) {
    let action = crew_core::workspaces::MODULE.actions.iter().find(|a| a.name == name).unwrap();
    store.edit("w1", OWNER, |ctx| (action.run)(ctx, input.clone())).unwrap();
}

/// Whether the invitation of this address can be accepted.
fn joins(store: &Arc<Store>, address: &str) -> bool {
    let config = Arc::new(Config::default());
    store.write(|db| answer_invite(db, &config, address, "w1", true)).is_ok()
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// The notes folder's settings of Pat.
fn settings_of_pat(data: &Path, store: &Arc<Store>) -> PathBuf {
    let sql = "SELECT instance FROM accounts WHERE address=?";
    let pat: String = store.read(|db| Ok(db.query_row(sql, [PAT], |r| r.get(0))?)).unwrap();
    let rain = data.join("people").join(pat).join("notes/.rain");
    fs::create_dir_all(&rain).unwrap();
    rain
}

#[test]
fn an_invitation_in_the_backup_does_not_let_a_removed_person_back_in() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    people(&store, "people.invite", json!({"address": PAT}));
    // The night's backup falls between the invitation and the answer to it.
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);
    assert!(joins(&store, PAT));
    people(&store, "people.remove", json!({"address": PAT}));
    store.release();
    drop(store);

    restore(data, &file, &key);
    assert!(!joins(&open(data), PAT), "{PAT} was removed, and joins the workspace again with the old invitation");
}

#[test]
fn an_invitation_taken_back_or_lowered_since_the_backup_does_not_come_back() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    people(&store, "people.invite", json!({"address": PAT}));
    people(&store, "people.invite", json!({"address": "sam@example.invalid", "role": "admin"}));
    people(&store, "people.invite", json!({"address": "kim@example.invalid"}));
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);
    people(&store, "people.revoke", json!({"address": PAT}));
    people(&store, "people.invite", json!({"address": "sam@example.invalid"}));
    store.release();
    drop(store);

    restore(data, &file, &key);
    let store = open(data);
    assert!(!joins(&store, PAT), "an invitation that was taken back is open again");
    let sql = "SELECT address||' '||role FROM invitations ORDER BY address";
    let open: Vec<String> = store
        .read(|db| Ok(db.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?))
        .unwrap();
    // The untouched one stays, and the one as administrator that was lowered is for a member.
    assert_eq!(open, ["kim@example.invalid member", "sam@example.invalid member"]);
}

#[test]
fn another_server_that_knows_nothing_of_the_workspace_keeps_its_open_invitations() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    people(&store, "people.invite", json!({"address": PAT}));
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);
    let other = tempfile::tempdir().unwrap();
    drop(open(other.path()));

    restore(other.path(), &file, &key);
    assert!(joins(&open(other.path()), PAT));
}

#[test]
fn with_a_damaged_database_the_list_of_deletions_still_takes_a_removed_persons_invitation() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    people(&store, "people.invite", json!({"address": PAT}));
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);
    assert!(joins(&store, PAT));
    people(&store, "people.remove", json!({"address": PAT}));
    // A later backup writes the removal down. Then the database is lost.
    server::make(data, FIRST, NOW + DAY).unwrap();
    store.release();
    drop(store);
    for name in ["workspace.sqlite-wal", "workspace.sqlite-shm"] {
        let _ = fs::remove_file(data.join(name));
    }
    fs::write(data.join("workspace.sqlite"), "not a database").unwrap();

    restore(data, &file, &key);
    assert!(!joins(&open(data), PAT), "{PAT} was removed, and joins the workspace again with the old invitation");
}

#[test]
fn a_disconnected_account_does_not_come_back_when_another_was_connected_since() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    let rain = settings_of_pat(data, &store);
    let (oauth, company) = (rain.join("oauth_connections.json"), rain.join("enterprise.json"));
    let token = seal_under(FIRST, "old-token").unwrap();
    let account = |who: &str, at: &str, read_to: &str| {
        json!({"connected": true, "accountEmail": who, "accessTokenSealed": token, "connectedAt": at,
            "watermark": read_to})
    };
    let old = account("old@example.invalid", "2026-01-01T00:00:00Z", "1");
    let kept = account("work@example.invalid", "2026-01-02T00:00:00Z", "1");
    fs::write(&oauth, json!({"google_gmail": old, "github": kept}).to_string()).unwrap();
    let linked = |url: &str| json!({"serverUrl": url, "token": token, "tokenHint": "en"});
    fs::write(&company, linked("https://old.example.invalid").to_string()).unwrap();
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);

    // One account and the company server were replaced. The other account only read further.
    let new = account("new@example.invalid", "2026-02-01T00:00:00Z", "2");
    let kept = account("work@example.invalid", "2026-01-02T00:00:00Z", "2");
    fs::write(&oauth, json!({"google_gmail": new, "github": kept}).to_string()).unwrap();
    fs::write(&company, linked("https://new.example.invalid").to_string()).unwrap();
    store.release();
    drop(store);

    restore(data, &file, &key);
    let (accounts, company) = (read(&oauth), read(&company));
    assert_eq!(accounts["google_gmail"]["accountEmail"], "new@example.invalid", "what was disconnected is back");
    assert_eq!(company["serverUrl"], "https://new.example.invalid", "what was disconnected is back");
    // The notes are those of the backup: the new account reads from the start, the other from where
    // the backup had got to.
    assert_eq!(accounts["google_gmail"]["watermark"], Value::Null);
    assert_eq!(accounts["github"]["watermark"], "1");
}

#[test]
fn a_token_or_a_key_replaced_since_the_backup_does_not_come_back() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    let company = settings_of_pat(data, &store).join("enterprise.json");
    let connections = data.join(".rain/connections");
    fs::create_dir_all(&connections).unwrap();
    let app = connections.join("app1.json");
    let write = |hint: &str| {
        let linked = json!({"serverUrl": "https://company.example.invalid", "token": "sealed", "tokenHint": hint});
        fs::write(&company, linked.to_string()).unwrap();
        fs::write(&app, json!({"connection": {"owner": PAT}, "secrets": hint}).to_string()).unwrap();
    };
    write("old1");
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);
    write("new2");
    store.release();
    drop(store);

    restore(data, &file, &key);
    assert_eq!(read(&app)["secrets"], "new2", "the replaced key of a connected app is back");
    assert_eq!(read(&company)["tokenHint"], "new2", "the replaced token of the company server is back");
}

#[test]
fn a_model_key_or_sign_in_app_the_owner_removed_or_replaced_since_the_backup_stays_so() {
    let dir = filled();
    let data = dir.path();
    let company = data.join("company/.rain");
    fs::create_dir_all(&company).unwrap();
    let (providers, apps) = (company.join("providers.json"), company.join("oauth_apps.json"));
    let provider = |id: &str, key: &str| {
        json!({"id": id, "kind": "custom", "name": id, "endpoint": "https://models.example.invalid",
            "enabled": true, "order": 0, "key": seal_under(FIRST, key).unwrap()})
    };
    let list = json!([provider("removed", "model-key-synthetic-1"), provider("replaced", "model-key-synthetic-2")]);
    fs::write(&providers, list.to_string()).unwrap();
    let secret = seal_under(FIRST, "client-secret-synthetic").unwrap();
    let registered = json!({"families": {"google": {"client_id": "id", "client_secret_sealed": secret}}});
    fs::write(&apps, registered.to_string()).unwrap();
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);
    let now = json!([provider("replaced", "model-key-synthetic-3")]);
    fs::write(&providers, now.to_string()).unwrap();
    fs::write(&apps, json!({"families": {}}).to_string()).unwrap();

    restore(data, &file, &key);
    assert_eq!(read(&providers), now, "a removed or replaced model key is back");
    assert_eq!(read(&apps), json!({"families": {}}), "a removed sign-in app is back");
}

fn column(store: &Arc<Store>, sql: &str) -> Vec<String> {
    store
        .read(|db| Ok(db.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?))
        .unwrap()
}

#[test]
fn a_role_lowered_since_the_backup_stays_lowered() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    people(&store, "people.invite", json!({"address": PAT, "role": "admin"}));
    assert!(joins(&store, PAT));
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);
    people(&store, "people.role", json!({"address": PAT, "role": "member"}));
    store.release();
    drop(store);

    restore(data, &file, &key);
    let roles = column(&open(data), "SELECT address||' '||role FROM members ORDER BY address");
    assert_eq!(roles, [format!("{OWNER} owner"), format!("{PAT} member")]);
}

#[test]
fn a_secret_and_an_outside_agent_removed_since_the_backup_do_not_come_back() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    let config = store.config.clone();
    for (kind, name) in [("secret", "Removed"), ("secret", "Kept"), ("outside", "Gone")] {
        let fields = json!({"name": name, "keyField": "", "key": "", "address": "https://api.example.com",
            "agents": ["a1"], "apps": []});
        store
            .write(|db| crew_core::Ctx::new(db, "w1", OWNER, &config)?.create(kind, fields, "private").map(drop))
            .unwrap();
    }
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);
    store
        .write(|db| {
            db.execute("DELETE FROM entries WHERE json_extract(data,'$.name') IN ('Removed','Gone')", [])?;
            // Since the backup, the one that stays may be used by nobody any more.
            db.execute("UPDATE entries SET data=json_set(data,'$.agents',json('[]')) WHERE kind='secret'", [])?;
            Ok(())
        })
        .unwrap();
    store.release();
    drop(store);

    restore(data, &file, &key);
    let kept = "SELECT kind||' '||json_extract(data,'$.name')||' '||json_extract(data,'$.agents') FROM entries \
                WHERE kind IN ('secret','outside')";
    assert_eq!(column(&open(data), kept), ["secret Kept []"]);
}

#[test]
fn an_outside_agent_removed_since_the_backup_does_not_come_back_into_its_room() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    let config = store.config.clone();
    let make = |kind: &str, fields: Value| {
        store.write(|db| Ok(crew_core::Ctx::new(db, "w1", OWNER, &config)?.create(kind, fields, "private")?.id)).unwrap()
    };
    let agent = make("outside", json!({"name": "Gone", "keyField": "", "key": ""}));
    make("room", json!({"name": "Desk", "guests": [{"id": agent, "name": "Gone"}, {"id": "kept", "name": "Kept"}]}));
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);
    store.write(|db| Ok(db.execute("DELETE FROM entries WHERE id=?", [&agent]).map(drop)?)).unwrap();
    store.release();
    drop(store);

    restore(data, &file, &key);
    let guests = "SELECT json_extract(data,'$.guests') FROM entries WHERE kind='room'";
    assert_eq!(column(&open(data), guests), [r#"[{"id":"kept","name":"Kept"}]"#]);
}

#[test]
fn a_text_file_somebody_typed_counts_as_a_file_and_a_page_does_not() {
    let dir = filled();
    let data = dir.path();
    let store = open(data);
    let config = store.config.clone();
    let make = |name: &str, kind: &str, bytes: Option<&[u8]>| {
        store.write(|db| {
            let made = crew_core::Ctx::new(db, "w1", OWNER, &config)?.create("artifact", json!({"name": name, "type": kind}), "private")?;
            if let Some(bytes) = bytes {
                db.execute("INSERT INTO binaries VALUES(?,?)", rusqlite::params![made.id, bytes])?;
            }
            Ok(())
        })
    };
    make("photo.png", "Text and code", Some(b"one")).unwrap();
    make("list.txt", "Text and code", None).unwrap();
    make("Plan", "Pages", None).unwrap();
    assert_eq!(server::make(data, FIRST, NOW).unwrap().counts.files, 2);
}

#[test]
fn the_key_that_opened_the_file_opens_the_backups_made_after_the_restore() {
    let dir = filled();
    let data = dir.path();
    server::make(data, FIRST, NOW).unwrap();
    let (file, key) = file_of(data);
    let other = tempfile::tempdir().unwrap();
    let new = other.path();
    server::prepare(new, FIRST, &file, &key, NOW + DAY).unwrap();
    assert!(server::apply(new).unwrap());
    assert!(open(new).read(server::resting).unwrap(), "nothing starts by itself after a restore");
    server::make(new, FIRST, NOW + 2 * DAY).unwrap();
    let newest = server::newest(new).unwrap().unwrap();
    server::check_copy(&server::file_of(new, &newest.name).unwrap(), &key).unwrap();
    assert!(server::show_key(new, FIRST, false, NOW + 2 * DAY).is_err(), "the owner has that key already");
    let why = server::check_copy(&file, "0000-0000-0000-0000-0000-0000-0000-0000").unwrap_err().message;
    assert_eq!(why, "That backup key does not open this backup.");
}
