//! What goes into a backup or an export of everything, and the list inside that says what is in it
//! and what is not. Mercury's keys and sign-ins never do.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ring::digest::{Context, SHA256};
use rusqlite::{Connection, OpenFlags, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use workspace_core::files::Reader;
use workspace_core::sync::folder::MOST_PATH;
use zip::write::{SimpleFileOptions, ZipWriter};
use zip::{CompressionMethod, ZipArchive};

use crate::agent_tools::Locks;
use crate::error::{Error, Result, require};
use crate::store::Config;

/// The list inside, with checksums.
pub const LIST: &str = "contents.json";
/// The notes folder inside.
pub const NOTES: &str = "notes/";
pub const DATABASE: &str = "workspace.sqlite";
/// Why a server's backup, or a restore of one, leaves something with a long path out.
pub(super) const TOO_LONG_HERE: &str =
    "A path in it is too long to be kept. Shorter names, or fewer folders inside one another, bring it back.";
const FORMAT: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Listed {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Left {
    pub what: String,
    pub why: String,
    /// Something of the person's that should be in here and is not, or not whole.
    #[serde(default)]
    pub lost: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Contents {
    pub format: u32,
    /// `backup` or `everything`.
    pub kind: String,
    pub made: i64,
    pub files: Vec<Listed>,
    /// The name the runs have for the notes folder they read, see `vault_id`.
    #[serde(default)]
    pub vault: Option<String>,
    /// Folders of the notes folder with nothing in them.
    #[serde(default)]
    pub folders: Vec<String>,
    /// What has to be signed in to or chosen again, by name.
    pub sign_ins: Vec<String>,
    pub not_included: Vec<Left>,
    /// Of a server's backup: how much is in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counts: Option<super::server::Counts>,
}

/// Turns one sealed value into the form it has under another key.
pub type Reseal<'a> = &'a dyn Fn(&str) -> std::result::Result<String, String>;

/// Seals every sealed value again. Whether there was one, and whether each could be opened.
pub fn reseal(value: &mut Value, to: Reseal) -> (bool, bool) {
    let both = |done: (bool, bool), next: (bool, bool)| (done.0 || next.0, done.1 && next.1);
    match value {
        Value::String(text) if sealed(text) => match to(text) {
            Ok(new) => {
                *text = new;
                (true, true)
            }
            Err(_) => (false, false),
        },
        Value::Array(items) => items.iter_mut().fold((false, true), |done, item| both(done, reseal(item, to))),
        Value::Object(fields) => fields.values_mut().fold((false, true), |done, item| both(done, reseal(item, to))),
        _ => (false, true),
    }
}

fn disk(error: std::io::Error) -> Error {
    Error::new(500, format!("A file could not be written or read: {error}"))
}

fn zipped(error: zip::result::ZipError) -> Error {
    Error::new(500, format!("The archive could not be written or read: {error}"))
}

pub fn sha(content: &[u8]) -> String {
    hex(ring::digest::digest(&SHA256, content).as_ref())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A zip being filled, which remembers what it was given.
pub struct Pack {
    zip: ZipWriter<File>,
    pub contents: Contents,
}

impl Pack {
    pub fn new(to: File, kind: &str, made: i64) -> Self {
        let contents = Contents {
            format: FORMAT,
            kind: kind.into(),
            made,
            files: Vec::new(),
            vault: None,
            folders: Vec::new(),
            sign_ins: Vec::new(),
            not_included: Vec::new(),
            counts: None,
        };
        Self { zip: ZipWriter::new(to), contents }
    }

    fn start(&mut self, path: &str) -> Result<()> {
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        self.zip.start_file(path, options.compression_level(Some(4)).large_file(true)).map_err(zipped)
    }

    pub fn add(&mut self, path: &str, content: &[u8]) -> Result<()> {
        self.start(path)?;
        self.zip.write_all(content).map_err(disk)?;
        let size = content.len() as u64;
        self.contents.files.push(Listed { path: path.into(), size, sha256: sha(content) });
        Ok(())
    }

    pub fn leave(&mut self, what: impl Into<String>, why: impl Into<String>) {
        self.contents.not_included.push(Left { what: what.into(), why: why.into(), lost: false });
    }

    /// [`Self::add`] for a file of any size.
    pub fn add_file(&mut self, path: &str, file: &Path) -> Result<()> {
        self.start(path)?;
        let mut from = File::open(file).map_err(disk)?;
        let (mut hash, mut size, mut part) = (Context::new(&SHA256), 0u64, vec![0u8; 1 << 16]);
        loop {
            let read = from.read(&mut part).map_err(disk)?;
            if read == 0 {
                break;
            }
            hash.update(&part[..read]);
            self.zip.write_all(&part[..read]).map_err(disk)?;
            size += read as u64;
        }
        self.contents.files.push(Listed { path: path.into(), size, sha256: hex(hash.finish().as_ref()) });
        Ok(())
    }

    /// As [`Self::leave`], for what the person has to be told about.
    pub fn lose(&mut self, what: impl Into<String>, why: impl Into<String>) {
        self.contents.not_included.push(Left { what: what.into(), why: why.into(), lost: true });
    }

    pub fn finish(mut self) -> Result<(File, Contents)> {
        let list = serde_json::to_vec_pretty(&self.contents)?;
        self.start(LIST)?;
        self.zip.write_all(&list).map_err(disk)?;
        let mut file = self.zip.finish().map_err(zipped)?;
        file.rewind().map_err(disk)?;
        Ok((file, self.contents))
    }
}

/// Reads the list and checks every file of the archive against it. Nothing else may be in there.
pub fn check(zip: &mut ZipArchive<File>) -> Result<Contents> {
    let damaged = || Error::new(422, super::seal::DAMAGED);
    let contents: Contents = {
        let list = zip.by_name(LIST).map_err(|_| Error::new(422, "This file is not a Mercury backup or export."))?;
        serde_json::from_reader(list).map_err(|_| damaged())?
    };
    require(contents.format == FORMAT, 422, "This was made by a newer version of Mercury. Update Mercury first.")?;
    require(zip.len() == contents.files.len() + 1, 422, super::seal::DAMAGED)?;
    let mut seen = BTreeSet::new();
    for listed in &contents.files {
        require(seen.insert(&listed.path), 422, super::seal::DAMAGED)?;
        let mut file = zip.by_name(&listed.path).map_err(|_| damaged())?;
        let (mut hash, mut size, mut part) = (Context::new(&SHA256), 0u64, vec![0u8; 1 << 16]);
        loop {
            let read = file.read(&mut part).map_err(|_| damaged())?;
            if read == 0 {
                break;
            }
            hash.update(&part[..read]);
            size += read as u64;
            require(size <= listed.size, 422, super::seal::DAMAGED)?;
        }
        require(size == listed.size && hex(hash.finish().as_ref()) == listed.sha256, 422, super::seal::DAMAGED)?;
    }
    Ok(contents)
}

// ---- Keys and sign-ins ----

/// A sealed value of `guard::secrets`: a Keychain reference or ciphertext, never words.
fn sealed(text: &str) -> bool {
    (text.starts_with("keychain:") || text.starts_with("rain-lock-v1:")) && !text.contains(char::is_whitespace)
}

/// Takes every sealed value out. Whether there was one.
pub fn unseal(value: &mut Value) -> bool {
    match value {
        Value::String(text) if sealed(text) => {
            text.clear();
            true
        }
        Value::Array(items) => items.iter_mut().fold(false, |found, item| unseal(item) | found),
        Value::Object(fields) => {
            let before = fields.len();
            fields.retain(|_, value| !value.as_str().is_some_and(sealed));
            let removed = fields.len() != before;
            fields.values_mut().fold(removed, |found, item| unseal(item) | found)
        }
        _ => false,
    }
}

/// Files of the notes folder that are keys or sign-ins. Matched by name, so that a temporary or a
/// damaged copy of one stays out too.
fn holds_keys(rel: &str) -> bool {
    let rel = rel.to_lowercase();
    let Some(name) = rel.strip_prefix(".rain/") else { return false };
    rel.starts_with(".rain/connections/")
        || ["oauth", "enterprise", "custom_mcp", "secret", ".key"].iter().any(|mark| name.contains(mark))
}

/// Made again by itself, or only of use to a program that is running.
fn passing(rel: &str) -> bool {
    let rel = rel.to_lowercase();
    rel.starts_with(".rain/index.db") || rel == ".rain/runs" || rel == ".rain/model-health.json"
}

fn json_at(path: &Path) -> Option<Value> {
    let small = fs::metadata(path).is_ok_and(|found| found.len() < 4_000_000);
    serde_json::from_slice(&small.then(|| fs::read(path).ok()).flatten()?).ok()
}

/// Every text under one of `keys`, wherever it is in `value`.
fn named(value: &Value, keys: &[&str], into: &mut Vec<String>) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| named(item, keys, into)),
        Value::Object(fields) => {
            if let Some(name) = keys.iter().find_map(|key| fields.get(*key)?.as_str()) {
                into.push(name.to_string());
            }
            fields.values().for_each(|item| named(item, keys, into));
        }
        _ => {}
    }
}

/// What has a sign-in or key on this computer, which the archive does not carry.
pub fn sign_ins(state: &Path, notes: Option<&Path>) -> Vec<String> {
    let mut found = BTreeSet::new();
    for entry in fs::read_dir(state.join(".rain/connections")).into_iter().flatten().flatten() {
        if let Some(name) = json_at(&entry.path()).and_then(|v| Some(v["connection"]["name"].as_str()?.to_string())) {
            found.insert(format!("Connected app: {name}"));
        }
    }
    let Some(rain) = notes.map(|root| root.join(".rain")) else { return found.into_iter().collect() };
    let mut names = |file: &str, what: &str, keys: &[&str]| {
        let mut list = Vec::new();
        if let Some(value) = json_at(&rain.join(file)) {
            named(&value, keys, &mut list);
        }
        found.extend(list.into_iter().map(|name| format!("{what}: {name}")));
    };
    names("oauth_connections.json", "Online account", &["provider"]);
    names("custom_mcp.json", "Outside tool server (add it again)", &["name"]);
    names("enterprise.json", "Company server", &["serverUrl", "server_url"]);
    if let Some(value) = json_at(&rain.join("providers.json")) {
        let mut keyed = Vec::new();
        fn with_key(value: &Value, into: &mut Vec<String>) {
            match value {
                Value::Array(items) => items.iter().for_each(|item| with_key(item, into)),
                Value::Object(fields) => {
                    if fields.get("key").is_some_and(Value::is_string)
                        && let Some(name) = fields.get("name").and_then(Value::as_str)
                    {
                        into.push(format!("Model key: {name}"));
                    }
                    fields.values().for_each(|item| with_key(item, into));
                }
                _ => {}
            }
        }
        with_key(&value, &mut keyed);
        found.extend(keyed);
    }
    found.into_iter().collect()
}

// ---- The notes folder ----

/// Everything in the folder of the person, except keys, sign-ins, what a running program leaves and
/// whatever starts with a path in `own`. `plain` takes key-looking text out of notes, for an archive
/// that is not sealed. `add` is given each file.
pub fn notes(pack: &mut Pack, root: &Path, own: &[PathBuf], plain: bool) -> Result<()> {
    folder_as(pack, root, NOTES, own, plain, None)
}

/// [`notes`] under any name in the archive. With `seal`, saved keys and sign-ins are taken along,
/// sealed again, as the backup of a server does.
pub fn folder_as(pack: &mut Pack, root: &Path, under: &str, own: &[PathBuf], plain: bool, seal: Option<Reseal>) -> Result<()> {
    require(root.is_dir(), 503, "The notes folder is not there right now, so nothing was saved.")?;
    let mut reader = Reader::with(Duration::from_secs(120), |path| fs::read(path));
    let mut open = vec![String::new()];
    while let Some(folder) = open.pop() {
        let listed = fs::read_dir(root.join(&folder)).and_then(|entries| entries.collect::<std::io::Result<Vec<_>>>());
        let mut entries = match listed {
            Ok(entries) => entries,
            Err(error) if folder.is_empty() => return Err(disk(error)),
            Err(error) => {
                pack.lose(folder, format!("This folder could not be read: {error}"));
                continue;
            }
        };
        entries.sort_by_key(|entry| entry.file_name());
        if entries.is_empty() && !folder.is_empty() {
            // In a server's archive the folder is named whole, under the folder it came from.
            let above = if under == NOTES { "" } else { under };
            pack.contents.folders.push(format!("{above}{}", folder.trim_end_matches('/')));
        }
        for entry in entries {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                pack.lose(format!("{folder}{}", name.to_string_lossy()), "Its name is not plain text.");
                continue;
            };
            let rel = format!("{folder}{name}");
            let path = entry.path();
            if name == ".DS_Store" || passing(&rel) || own.iter().any(|at| path.starts_with(at)) {
                continue;
            }
            // A server's backup is unpacked in a deeper folder than it was read from, where such a
            // path could not be made. A folder goes with all that is in it.
            if seal.is_some() && rel.len() > MOST_PATH {
                pack.lose(rel, TOO_LONG_HERE);
                continue;
            }
            if let Some(away) = name.strip_prefix('.').and_then(|n| n.strip_suffix(".icloud")) {
                pack.lose(format!("{folder}{away}"), "It was still in the cloud, not on this computer.");
                continue;
            }
            // With `seal`, only a key file itself stays behind: it opens what lies beside it.
            if holds_keys(&rel) && (seal.is_none() || rel.to_lowercase().ends_with(".key")) {
                pack.leave(rel, "Keys and sign-ins are never saved.");
                continue;
            }
            let kind = entry.file_type().map_err(disk)?;
            if kind.is_symlink() {
                pack.lose(rel, "It is a link to a place outside this list.");
            } else if kind.is_dir() {
                if name == ".git" {
                    pack.leave(rel, "The history of a Git folder is left to Git.");
                } else {
                    open.push(format!("{rel}/"));
                }
            } else {
                match reader.read(&path) {
                    Ok(content) => note(pack, under, &rel, content, plain, seal)?,
                    Err(workspace_core::files::ReadError::Gone) => {}
                    Err(workspace_core::files::ReadError::Skipped(why)) => pack.lose(rel, why),
                }
            }
        }
    }
    Ok(())
}

/// Whether this file of a folder is one of Mercury's own settings, which may hold sealed values.
pub fn settings_file(path: &str) -> bool {
    let lower = format!("/{}", path.to_lowercase());
    (lower.contains("/.rain/") || lower.contains("/.noura/")) && lower.ends_with(".json")
}

fn note(pack: &mut Pack, under: &str, rel: &str, mut content: Vec<u8>, plain: bool, seal: Option<Reseal>) -> Result<()> {
    let lower = rel.to_lowercase();
    let full = format!("{under}{rel}");
    if let Some(seal) = seal.filter(|_| settings_file(&full)) {
        if let Ok(mut value) = serde_json::from_slice::<Value>(&content) {
            let (found, whole) = reseal(&mut value, seal);
            if !whole {
                pack.lose(&full, "A saved key or sign-in in it could not be opened. Enter it again after a restore.");
            }
            if found {
                content = serde_json::to_vec_pretty(&value)?;
            }
        }
    } else if (lower.starts_with(".rain/") || lower.starts_with(".noura/")) && lower.ends_with(".json") {
        if let Ok(mut value) = serde_json::from_slice::<Value>(&content)
            && unseal(&mut value)
        {
            content = serde_json::to_vec_pretty(&value)?;
        }
    } else if plain
        && !lower.starts_with("attachments/")
        && [".md", ".txt", ".yaml", ".yml", ".json"].iter().any(|ending| lower.ends_with(ending))
        && let Ok((clean, removed)) = workspace_core::archive::unpacked(content.clone())
        && removed > 0
    {
        content = clean;
        pack.lose(rel, "Something in it looked like a key or password and was taken out of this copy.");
    }
    pack.add(&full, &content)
}

// ---- The database ----

/// A copy of the database at `to` without keys, sign-ins and finished downloads. `plain`, for a copy
/// that is not sealed, also takes out the words of runs that read a note that is locked now, and
/// answers how many those were. A sealed copy keeps them, so that unlocking brings them back.
pub fn database(from: &Path, to: &Path, config: &Config, plain: bool) -> Result<usize> {
    database_as(from, to, config, plain, None)
}

/// [`database`]. With `seal`, sealed values are kept and sealed again.
pub fn database_as(from: &Path, to: &Path, config: &Config, plain: bool, seal: Option<Reseal>) -> Result<usize> {
    let text = to.to_str().ok_or_else(|| Error::new(500, "The folder name is not plain text."))?;
    let source = Connection::open_with_flags(from, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    source.busy_timeout(Duration::from_secs(8))?;
    source.execute("VACUUM INTO ?", [text])?;
    let db = Connection::open(to)?;
    db.execute_batch("PRAGMA secure_delete=ON")?;
    let triggers = drop_triggers(&db)?;
    db.execute_batch("DELETE FROM local_sessions; DELETE FROM export_parts; DELETE FROM personal_exports")?;
    let locks = Locks::new(config);
    let mut held = BTreeSet::new();
    for (table, key) in [("entries", "id"), ("revisions", "entry")].into_iter().filter(|_| plain) {
        let sql = format!(
            "SELECT t.rowid,t.data,e.id,e.owner FROM {table} t JOIN entries e ON e.id=t.{key} \
             WHERE e.kind='job' AND json_extract(t.data,'$.notes') IS NOT NULL"
        );
        let rows = db
            .prepare(&sql)?
            .query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (row, data, id, owner) in rows {
            let mut job = serde_json::from_str(&data)?;
            let before = Value::Object(Clone::clone(&job));
            locks.withhold(&owner, &mut job);
            let after = Value::Object(job);
            if after != before {
                held.insert(id);
                db.execute(&format!("UPDATE {table} SET data=? WHERE rowid=?"), params![after.to_string(), row])?;
            }
        }
    }
    change_sealed(&db, seal)?;
    for trigger in triggers {
        db.execute_batch(&trigger)?;
    }
    db.execute_batch("VACUUM")?;
    Ok(held.len())
}

/// Every sealed value of the database: sealed again with `seal`, or else taken out. Triggers must be
/// dropped by the caller.
pub fn change_sealed(db: &Connection, seal: Option<Reseal>) -> Result<()> {
    for table in tables(db)? {
        for column in columns(db, &table)? {
            let sql = format!(
                "SELECT DISTINCT \"{column}\" FROM \"{table}\" WHERE typeof(\"{column}\")='text' AND \
                 (\"{column}\" LIKE '%keychain:%' OR \"{column}\" LIKE '%rain-lock-v1:%')"
            );
            let found = db
                .prepare(&sql)?
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for old in found {
                let new = match serde_json::from_str::<Value>(&old) {
                    Ok(mut value) if value.is_object() || value.is_array() => {
                        let found = match seal {
                            Some(seal) => reseal(&mut value, seal).0,
                            None => unseal(&mut value),
                        };
                        if !found {
                            continue;
                        }
                        value.to_string()
                    }
                    _ if sealed(&old) => match seal {
                        Some(seal) => match seal(&old) {
                            Ok(new) => new,
                            Err(_) => continue,
                        },
                        None => String::new(),
                    },
                    _ => continue,
                };
                let update = format!("UPDATE \"{table}\" SET \"{column}\"=?1 WHERE \"{column}\"=?2");
                db.execute(&update, params![new, old])?;
            }
        }
    }
    Ok(())
}

/// The notes folder has another path on this computer, so the runs that read it are told its new name.
pub fn moved(db: &Path, was: &str, is: &str) -> Result<()> {
    let db = Connection::open(db)?;
    let triggers = drop_triggers(&db)?;
    for (table, key) in [("entries", "id"), ("revisions", "entry")] {
        let sql = format!(
            "UPDATE {table} SET data=json_set(data,'$.vault',?2) WHERE json_extract(data,'$.vault')=?1 \
             AND {key} IN (SELECT id FROM entries WHERE kind='job')"
        );
        db.execute(&sql, [was, is])?;
    }
    for trigger in triggers {
        db.execute_batch(&trigger)?;
    }
    Ok(())
}

/// Drops every trigger, so that rows can be written as they are, and returns how to make them again.
pub fn drop_triggers(db: &Connection) -> Result<Vec<String>> {
    let found = db
        .prepare("SELECT name,sql FROM sqlite_schema WHERE type='trigger'")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (name, _) in &found {
        db.execute_batch(&format!("DROP TRIGGER \"{name}\""))?;
    }
    Ok(found.into_iter().map(|(_, sql)| sql).collect())
}

/// The tables that hold the workspace, by the names the database itself gives.
pub fn tables(db: &Connection) -> Result<Vec<String>> {
    let sql = "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name NOT IN \
               ('module_migrations','local_sessions','export_parts','personal_exports') ORDER BY name";
    let found = db.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(found)
}

pub fn columns(db: &Connection, table: &str) -> Result<Vec<String>> {
    let mut statement = db.prepare("SELECT name FROM pragma_table_info(?)")?;
    let found = statement.query_map([table], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(found)
}
