//! Personal exports. Only visible, owned data is written, always on this computer.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use regex::Regex;
use rusqlite::{Connection, MAIN_DB, OptionalExtension, params};
use serde_json::{Value, json};
use zip::write::{SimpleFileOptions, ZipWriter};
use zip::{CompressionMethod, result::ZipError};

use crate::entry::Entry;
use crate::error::{Error, Result, require, stale};
use crate::module::Module;
use crate::{agent_tools, library, schedule_log};
use crate::store::{Config, Ctx, Store, exists, now, uid};

pub static MODULE: Module = Module {
    name: "exports",
    migrations: &[
        ("export_parts", include_str!("../migrations/export_parts.sql")),
        ("export_left_out", include_str!("../migrations/export_left_out.sql")),
    ],
    ..Module::NONE
};

/// Saved in one transaction each.
const PART: u64 = 4 * BLOCK as u64;
const LIFETIME: i64 = 7 * 86_400_000;
pub const BLOCK: usize = 1_048_576;
/// The archive lives in the database. A file that does not fit is left out and named inside it. An
/// archive whose records alone are larger is refused.
pub const ARCHIVE_LIMIT: u64 = 512 * BLOCK as u64;
const TOO_LARGE: &str = "Your records alone exceed the 512 MiB local limit, so no export was made.";
const FAILED: &str = "Couldn’t prepare your export. Check local storage and retry.";

/// The member's latest export, or `{"state": "none"}`.
pub fn status(db: &Connection, actor: &str, stamp: i64) -> Result<Value> {
    let saved = db
        .prepare_cached(
            "SELECT id,state,requested,completed,expires,records,files,error,\
             CASE state WHEN 'ready' THEN coalesce((SELECT sum(length(data)) FROM export_parts WHERE export=id),0) \
             ELSE 0 END,left_out FROM personal_exports WHERE owner=?",
        )?
        .query_row([actor], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "state": r.get::<_, String>(1)?, "requested": r.get::<_, i64>(2)?,
                "completed": r.get::<_, i64>(3)?, "expires": r.get::<_, i64>(4)?, "records": r.get::<_, i64>(5)?,
                "files": r.get::<_, i64>(6)?, "error": r.get::<_, String>(7)?, "size": r.get::<_, i64>(8)?,
                "leftOut": r.get::<_, i64>(9)?,
            }))
        })
        .optional()?;
    let Some(mut saved) = saved else { return Ok(json!({"state": "none"})) };
    if saved["state"] == "ready" && saved["expires"].as_i64() <= Some(stamp) {
        saved["state"] = "expired".into();
        saved["size"] = 0.into();
    }
    Ok(saved)
}

pub fn request(db: &Connection, actor: &str, previous: &str) -> Result<Value> {
    let current = status(db, actor, now())?;
    if current["id"].as_str().unwrap_or("") != previous {
        return stale();
    }
    let idle = ["none", "failed", "expired"].iter().any(|state| current["state"] == *state);
    require(idle, 409, "Cancel or remove your previous export before starting another.")?;
    db.execute(
        "INSERT OR REPLACE INTO personal_exports(owner,id,state,requested) VALUES(?,?,'queued',?)",
        params![actor, uid(), now()],
    )?;
    status(db, actor, now())
}

pub fn remove(db: &Connection, actor: &str, id: &str) -> Result<()> {
    let removed = db.execute("DELETE FROM personal_exports WHERE owner=? AND id=?", params![actor, id])?;
    require(removed == 1, 404, "This export is unavailable.")
}

/// Bytes of a finished export, or 404.
pub fn downloadable(db: &Connection, actor: &str, id: &str, stamp: i64) -> Result<u64> {
    let saved = status(db, actor, stamp)?;
    require(saved["id"] == id && saved["state"] == "ready", 404, "This export is unavailable.")?;
    Ok(saved["size"].as_u64().unwrap_or(0))
}

/// Up to `size` bytes from `offset`. `None` once the export was removed, revoked or expired, which
/// stops a download that is already under way.
pub fn chunk(store: &Store, actor: &str, id: &str, offset: u64, size: usize) -> Result<Option<Vec<u8>>> {
    store.read(|db| {
        let row = db
            .query_row(
                "SELECT p.rowid FROM export_parts p JOIN personal_exports e ON e.id=p.export \
                 WHERE e.owner=? AND e.id=? AND e.state='ready' AND e.expires>? AND p.part=?",
                params![actor, id, now(), (offset / PART) as i64],
                |r| r.get(0),
            )
            .optional()?;
        let Some(row) = row else { return Ok(None) };
        let mut blob = db.blob_open(MAIN_DB, "export_parts", "data", row, true)?;
        let mut data = vec![];
        blob.seek(SeekFrom::Start(offset % PART)).map_err(disk)?;
        blob.take(size as u64).read_to_end(&mut data).map_err(disk)?;
        Ok(Some(data))
    })
}

fn disk(error: std::io::Error) -> Error {
    tracing::error!("export: {error}");
    Error::new(500, FAILED)
}

fn packed(error: ZipError) -> Error {
    tracing::error!("export: {error}");
    Error::new(500, FAILED)
}

/// A file name that is safe on every system. The unique record id comes before it.
fn label(name: &str) -> String {
    static UNSAFE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-zA-Z0-9_.-]+").expect("name"));
    let safe = UNSAFE.replace_all(name, "-");
    let safe: String = safe.trim_matches(['-', '.']).chars().take(120).collect();
    if safe.is_empty() { "item".into() } else { safe }
}

pub(crate) fn markdown(item: &Entry) -> Option<String> {
    match item.kind.as_str() {
        "knowledge" => Some(format!(
            "# {}\n\n{} · {}\n\n{}\n",
            item.text("title"),
            item.text("area"),
            item.text("state"),
            item.text("text")
        )),
        "skill" => Some(format!("# {}\n\n{}\n", item.text("name"), item.text("instructions"))),
        "job" => {
            let mut lines = vec![
                format!("# {}", item.text("agentName")),
                item.text("status").into(),
                "## Request".into(),
                item.text("prompt").into(),
            ];
            if item.has("answer") {
                let asked = if item.has("asked") { item.text("asked") } else { "Question" };
                lines.extend([asked.into(), item.text("answer").into()]);
            }
            if item.has("proposal") {
                let proposal = item.get("proposal");
                let part = |key: &str| proposal[key].as_str().unwrap_or("");
                lines.extend([format!("## {}", part("name")), part("text").into()]);
            }
            if item.has("result") {
                lines.extend(["## Response".into(), item.text("result").into()]);
            }
            Some(lines.join("\n\n") + "\n")
        }
        _ => None,
    }
}

/// Why a build ended without an archive.
#[derive(Debug)]
pub enum Halt {
    Stopped,
    TooLarge,
    Failed(Error),
}

impl<E: Into<Error>> From<E> for Halt {
    fn from(error: E) -> Self {
        Self::Failed(error.into())
    }
}

struct Archive<'a> {
    zip: ZipWriter<File>,
    /// The same temporary file, to see how large it has grown.
    file: File,
    limit: u64,
    stopped: &'a AtomicBool,
    records: i64,
    files: i64,
    /// Files still to write, after every record is in.
    waiting: Vec<(String, String)>,
    indexes: Vec<(String, Value)>,
    left_out: Vec<String>,
}

impl Archive<'_> {
    fn add(&mut self, path: &str, content: &[u8], pack: bool) -> std::result::Result<(), Halt> {
        let method = if pack { CompressionMethod::Deflated } else { CompressionMethod::Stored };
        let level = pack.then_some(4);
        let options = SimpleFileOptions::default().compression_method(method).compression_level(level);
        self.zip.start_file(path, options).map_err(packed)?;
        self.zip.write_all(content).map_err(disk)?;
        self.check()
    }

    fn json(&mut self, path: &str, value: &Value) -> std::result::Result<(), Halt> {
        self.add(path, (serde_json::to_string_pretty(value).map_err(Error::from)? + "\n").as_bytes(), true)
    }

    fn check(&self) -> std::result::Result<(), Halt> {
        if self.file.metadata().map_err(disk)?.len() > self.limit {
            return Err(Halt::TooLarge);
        }
        if self.stopped.load(Ordering::Relaxed) { Err(Halt::Stopped) } else { Ok(()) }
    }

    fn workspace(&mut self, ctx: &Ctx) -> std::result::Result<(), Halt> {
        let path = format!("workspaces/{}/", ctx.wid);
        let mut index = vec![];
        // Ownership is filtered in SQL. `select` also enforces room membership, including for this
        // person's own messages in a room they have left.
        let owned = "workspace=? AND owner=? ORDER BY rowid";
        let locks = agent_tools::Locks::new(ctx.config);
        for mut item in ctx.select(owned, params![ctx.wid, ctx.actor])? {
            item.remove("claim");
            item.remove("run");
            if item.kind == "outside" || item.kind == "secret" {
                item.remove("key");
                item.remove("keyField");
            }
            if item.kind == "job" {
                locks.withhold(&item.owner, &mut item.data);
            }
            if item.kind == "schedule" {
                item.set("gaps", schedule_log::exported(ctx, &item.id)?);
            }
            let id = item.id.clone();
            let mut info = json!({"id": id, "kind": item.kind, "record": format!("records/{id}.json")});
            self.json(&format!("{path}records/{id}.json"), &item.view())?;
            if let Some(text) = markdown(&item) {
                let name = format!("{}/{id}.md", item.kind);
                self.add(&format!("{path}{name}"), text.as_bytes(), true)?;
                info["markdown"] = name.into();
            }
            if item.kind == "artifact" {
                self.waiting.push((ctx.wid.clone(), id));
            }
            index.push(info);
        }
        self.records += index.len() as i64;
        let summary = json!({
            "name": ctx.name, "id": ctx.wid, "role": ctx.role, "preferences": ctx.prefs, "records": index,
        });
        self.indexes.push((format!("{path}index.json"), summary));
        Ok(())
    }

    /// Room for the indexes and the list of what was left out.
    fn room(&self) -> std::result::Result<u64, Halt> {
        let used = self.file.metadata().map_err(disk)?.len();
        Ok(self.limit.saturating_sub(used).saturating_sub((self.limit / 16).min(8 * BLOCK as u64)))
    }

    /// One uploaded or made file. One that does not fit or cannot be read is named and passed over.
    fn file(&mut self, ctx: &Ctx, id: &str) -> std::result::Result<(), Halt> {
        let item = ctx.find(id)?;
        let name = item.text("name").to_string();
        let saved = "SELECT length(content) FROM binaries WHERE entry=?";
        let stored: Option<i64> = ctx.db.query_row(saved, [id], |r| r.get(0)).optional().map_err(Error::from)?;
        let size = stored.map_or_else(|| item.text("text").len() as u64, |size| size as u64);
        let described = format!("- `{}` in {}: {}.", name.replace('`', "'"), ctx.name, readable(size));
        if size > self.room()? {
            self.left_out.push(format!("{described} It is larger than the room left in this export."));
            return self.check();
        }
        let library::Export { name, data: content, .. } = match library::export(ctx, &item, "original") {
            Ok(made) => made,
            Err(why) => {
                self.left_out.push(format!("{described} It could not be read: {}", why.message));
                return self.check();
            }
        };
        let name = format!("files/{id}-{}", label(&name));
        let path = format!("workspaces/{}/", ctx.wid);
        self.add(&format!("{path}{name}"), &content, !item.has("uploaded"))?;
        let records = self.indexes.iter_mut().find(|(index, _)| index.starts_with(&path));
        if let Some(info) = records
            .and_then(|(_, summary)| summary["records"].as_array_mut())
            .and_then(|records| records.iter_mut().find(|info| info["id"] == id))
        {
            info["file"] = name.into();
        }
        self.files += 1;
        Ok(())
    }

    /// The files, then what refers to them.
    fn rest(&mut self, db: &Connection, config: &Arc<Config>, owner: &str) -> std::result::Result<(), Halt> {
        for (wid, id) in std::mem::take(&mut self.waiting) {
            self.file(&Ctx::new(db, &wid, owner, config)?, &id)?;
        }
        for (path, summary) in std::mem::take(&mut self.indexes) {
            self.json(&path, &summary)?;
        }
        if !self.left_out.is_empty() {
            let list = format!(
                "# Files that were left out\n\nEverything else was exported. Download these one at a time from \
                 Mercury.\n\n{}\n",
                self.left_out.join("\n")
            );
            self.add("left-out.md", list.as_bytes(), true)?;
        }
        Ok(())
    }
}

/// A finished archive in a temporary file that no path points to.
#[derive(Debug)]
pub struct Packed {
    file: File,
    records: i64,
    files: i64,
    left_out: i64,
}

fn readable(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..1_048_576 => format!("{} KiB", bytes.div_ceil(1024)),
        _ => format!("{:.1} MiB", bytes as f64 / BLOCK as f64),
    }
}

const README: &str = "# Your Mercury export\n\nA private copy of your own records. It is not encrypted, so keep it safe. \
    Open the zip by double-clicking it.\n\n\
    | Part | What it holds | How to open it |\n\
    |---|---|---|\n\
    | `account.json` | Your name, address, preferences and the ids of your workspaces | Any text editor |\n\
    | `workspaces/<id>/index.json` | The workspace's name, your role and a list of your records, with the other \
    files each one has | Any text editor |\n\
    | `workspaces/<id>/records/` | One complete record each, as data | Any text editor |\n\
    | `workspaces/<id>/job/`, `knowledge/`, `skill/` | Readable copies of chats, knowledge and skills | Any text \
    editor or Markdown reader |\n\
    | `workspaces/<id>/files/` | Your uploaded files and the pages you made | The app for that kind of file |\n\
    | `left-out.md` | Only there if a file was too large or could not be read: its name, size and reason | Any text \
    editor |\n\n\
    Files and Markdown can include text from other people and websites. Look before you open links or run anything. \
    The CSV copy of a table keeps each formula as text, so a spreadsheet does not run it.\n";

pub fn pack(store: &Store, owner: &str, limit: u64, stopped: &AtomicBool) -> std::result::Result<Packed, Halt> {
    let file = tempfile::tempfile().map_err(disk)?;
    let zip = ZipWriter::new(file.try_clone().map_err(disk)?);
    let mut archive = Archive {
        zip,
        file,
        limit,
        stopped,
        records: 0,
        files: 0,
        waiting: vec![],
        indexes: vec![],
        left_out: vec![],
    };
    let mut halted = None;
    // One consistent snapshot of every workspace, without holding a write lock.
    store.read(|db| {
        let mut fill = || -> std::result::Result<(), Halt> {
            let account = "SELECT name,prefs FROM accounts WHERE address=?";
            let (name, prefs): (String, String) =
                db.query_row(account, [owner], |r| Ok((r.get(0)?, r.get(1)?))).map_err(Error::from)?;
            let spaces = db
                .prepare("SELECT workspace FROM members WHERE address=? ORDER BY rowid")
                .and_then(|mut s| s.query_map([owner], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>())
                .map_err(Error::from)?;
            let prefs: Value = serde_json::from_str(&prefs).map_err(Error::from)?;
            let account = json!({"name": name, "address": owner, "preferences": prefs, "workspaces": spaces});
            archive.json("account.json", &account)?;
            archive.add("README.md", README.as_bytes(), true)?;
            spaces.iter().try_for_each(|wid| archive.workspace(&Ctx::new(db, wid, owner, &store.config)?))?;
            archive.rest(db, &store.config, owner)
        };
        halted = fill().err();
        Ok(())
    })?;
    if let Some(halt) = halted {
        return Err(halt);
    }
    let Archive { zip, mut file, records, files, left_out, .. } = archive;
    let left_out = left_out.len() as i64;
    drop(zip.finish().map_err(packed)?);
    if file.metadata().map_err(disk)?.len() > limit {
        return Err(Halt::TooLarge);
    }
    file.rewind().map_err(disk)?;
    Ok(Packed { file, records, files, left_out })
}

/// Release expired archives, then claim the oldest request as `(id, owner)`.
pub fn claim(store: &Store, stamp: i64) -> Result<Option<(String, String)>> {
    let waiting = "SELECT 1 FROM personal_exports WHERE state IN ('queued','preparing') \
                   OR (state='ready' AND expires<=?)";
    if !store.read(|db| exists(db, waiting, [stamp]))? {
        return Ok(None);
    }
    store.write(|db| {
        db.execute(
            "DELETE FROM export_parts WHERE export IN \
             (SELECT id FROM personal_exports WHERE state='ready' AND expires<=?)",
            [stamp],
        )?;
        db.execute(
            "UPDATE personal_exports SET state='expired',archive=NULL WHERE state='ready' AND expires<=?",
            [stamp],
        )?;
        let oldest = "SELECT id,owner FROM personal_exports WHERE state IN ('queued','preparing') \
                      ORDER BY requested LIMIT 1";
        let next: Option<(String, String)> =
            db.query_row(oldest, [], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        if let Some((id, _)) = &next {
            db.execute("UPDATE personal_exports SET state='preparing' WHERE id=?", [id])?;
        }
        Ok(next)
    })
}

/// Save an archive for download. It cannot overwrite a cancellation, a revocation, a newer request
/// or a build that already finished.
pub fn publish(store: &Store, owner: &str, id: &str, mut packed: Packed) -> Result<()> {
    let preparing = "SELECT 1 FROM personal_exports WHERE owner=? AND id=? AND state='preparing'";
    let mut data = Vec::new();
    for part in 0_i64.. {
        data.clear();
        (&mut packed.file).take(PART).read_to_end(&mut data).map_err(disk)?;
        if data.is_empty() {
            break;
        }
        let wanted = store.write(|db| {
            if !exists(db, preparing, params![owner, id])? {
                return Ok(false);
            }
            // A part may be left from a build that a restart cut short.
            db.execute("INSERT OR REPLACE INTO export_parts(export,part,data) VALUES(?,?,?)", params![id, part, data])?;
            Ok(true)
        })?;
        if !wanted {
            return Ok(());
        }
        // Someone waiting to write gets a turn.
        thread::sleep(Duration::from_millis(30));
    }
    let size = packed.file.metadata().map_err(disk)?.len();
    store.write(|db| {
        let at = now();
        db.execute("DELETE FROM export_parts WHERE export=? AND part>=?", params![id, size.div_ceil(PART) as i64])?;
        db.execute(
            "UPDATE personal_exports SET state='ready',completed=?,expires=?,records=?,files=?,left_out=?,archive=x'' \
             WHERE owner=? AND id=? AND state='preparing'",
            params![at, at + LIFETIME, packed.records, packed.files, packed.left_out, owner, id],
        )?;
        Ok(())
    })
}

/// Build the oldest request. Returns whether there was one.
pub fn step(store: &Store, stamp: i64, limit: u64, stopped: &AtomicBool) -> Result<bool> {
    let Some((id, owner)) = claim(store, stamp)? else { return Ok(false) };
    let result = match pack(store, &owner, limit, stopped) {
        Err(Halt::Stopped) => return Ok(true),
        Err(Halt::TooLarge) => Err(Error::new(413, TOO_LARGE)),
        Err(Halt::Failed(error)) => Err(error),
        Ok(packed) => publish(store, &owner, &id, packed),
    };
    let Err(error) = result else { return Ok(true) };
    if error.ended.is_some() {
        return Err(error);
    }
    tracing::error!("export: {error}");
    let message = if error.status == 413 { TOO_LARGE } else { FAILED };
    store.write(|db| {
        db.execute("DELETE FROM export_parts WHERE export=?", [&id])?;
        db.execute(
            "UPDATE personal_exports SET state='failed',error=? WHERE id=? AND state='preparing'",
            params![message, id],
        )?;
        Ok(true)
    })
}

/// Builds requested archives one at a time beside chat and website work.
pub struct Dispatcher {
    stopped: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Dispatcher {
    /// Several local servers can share this database. `leading` says whether this one does the work.
    pub fn start(store: Arc<Store>, leading: impl Fn() -> bool + Send + 'static) -> Self {
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let run = move || {
            while !stop.load(Ordering::Relaxed) {
                match step_if(leading(), &store, &stop) {
                    Err(error) if error.ended.is_some() => return,
                    Err(error) => tracing::error!("export: {error}"),
                    Ok(_) => {}
                }
                thread::park_timeout(Duration::from_millis(900));
            }
        };
        let thread = thread::Builder::new().name("exports".into()).spawn(run).ok();
        Self { stopped, thread }
    }

    pub fn stop(mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

fn step_if(leading: bool, store: &Store, stopped: &AtomicBool) -> Result<bool> {
    if leading { step(store, now(), ARCHIVE_LIMIT, stopped) } else { Ok(false) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Config;

    #[test]
    fn a_large_archive_is_saved_in_steps_that_let_others_write() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("w.sqlite"), Arc::new(Config::default())).unwrap();
        store.write(|db| Ok(db.execute("INSERT INTO accounts(address,name) VALUES('a','A')", [])?)).unwrap();
        let id = store.write(|db| request(db, "a", "")).unwrap()["id"].as_str().unwrap().to_owned();
        claim(&store, now()).unwrap();
        let content: Vec<u8> = (0..PART * 2 + 5).map(|n| (n % 251) as u8).collect();
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&content).unwrap();
        file.rewind().unwrap();
        let mut writes = store.events.subscribe();
        publish(&store, "a", &id, Packed { file, records: 1, files: 1, left_out: 0 }).unwrap();
        assert!(std::iter::from_fn(|| writes.try_recv().ok()).count() > 2, "other writers get turns");
        let size = store.read(|db| downloadable(db, "a", &id, now())).unwrap();
        let mut saved = vec![];
        while (saved.len() as u64) < size {
            saved.extend(chunk(&store, "a", &id, saved.len() as u64, 3 * BLOCK).unwrap().unwrap());
        }
        assert!(saved == content);
    }
}
