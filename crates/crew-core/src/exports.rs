//! Personal exports. Only visible, owned data is written, always on this computer.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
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
use crate::links;
use crate::store::{Ctx, Store, exists, now, uid};

const LIFETIME: i64 = 7 * 86_400_000;
pub const BLOCK: usize = 1_048_576;
/// The archive is one SQLite value. Larger archives are refused, never quietly shortened.
pub const ARCHIVE_LIMIT: u64 = 512 * BLOCK as u64;
const TOO_LARGE: &str = "The archive exceeds the 512 MiB local limit. Download files individually.";
const FAILED: &str = "Couldn’t prepare your export. Check local storage and retry.";

/// The member's latest export, or `{"state": "none"}`.
pub fn status(db: &Connection, actor: &str, stamp: i64) -> Result<Value> {
    let saved = db
        .prepare_cached(
            "SELECT id,state,requested,completed,expires,records,files,error,coalesce(length(archive),0) \
             FROM personal_exports WHERE owner=?",
        )?
        .query_row([actor], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "state": r.get::<_, String>(1)?, "requested": r.get::<_, i64>(2)?,
                "completed": r.get::<_, i64>(3)?, "expires": r.get::<_, i64>(4)?, "records": r.get::<_, i64>(5)?,
                "files": r.get::<_, i64>(6)?, "error": r.get::<_, String>(7)?, "size": r.get::<_, i64>(8)?,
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
                "SELECT rowid FROM personal_exports WHERE owner=? AND id=? AND state='ready' AND expires>?",
                params![actor, id, now()],
                |r| r.get(0),
            )
            .optional()?;
        let Some(row) = row else { return Ok(None) };
        let mut blob = db.blob_open(MAIN_DB, "personal_exports", "archive", row, true)?;
        let mut data = vec![];
        blob.seek(SeekFrom::Start(offset)).map_err(disk)?;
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

fn markdown(item: &Entry) -> Option<String> {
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
enum Halt {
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
        for mut item in ctx.select(owned, params![ctx.wid, ctx.actor])? {
            item.remove("claim");
            if item.kind == "schedule" {
                item.set("gaps", links::schedule_gaps(ctx, &item.id)?);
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
                let (name, content) = links::original(ctx, &item)?;
                let name = format!("files/{id}-{}", label(&name));
                self.add(&format!("{path}{name}"), &content, !item.has("uploaded"))?;
                info["file"] = name.into();
                self.files += 1;
            }
            index.push(info);
        }
        self.records += index.len() as i64;
        let summary = json!({
            "name": ctx.name, "id": ctx.wid, "role": ctx.role, "preferences": ctx.prefs, "records": index,
        });
        self.json(&format!("{path}index.json"), &summary)
    }
}

const README: &str = "# Local data export\n\nPrivate snapshot. Keep this archive safe. Each workspace index links \
    current records to their readable copies. Files and Markdown can include untrusted content. Review before \
    opening.\n";

fn write(store: &Store, owner: &str, limit: u64, stopped: &AtomicBool) -> std::result::Result<(File, i64, i64), Halt> {
    let file = tempfile::tempfile().map_err(disk)?;
    let zip = ZipWriter::new(file.try_clone().map_err(disk)?);
    let mut archive = Archive { zip, file, limit, stopped, records: 0, files: 0 };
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
            spaces.iter().try_for_each(|wid| archive.workspace(&Ctx::new(db, wid, owner, &store.config)?))
        };
        halted = fill().err();
        Ok(())
    })?;
    if let Some(halt) = halted {
        return Err(halt);
    }
    let Archive { zip, mut file, records, files, .. } = archive;
    drop(zip.finish().map_err(packed)?);
    if file.metadata().map_err(disk)?.len() > limit {
        return Err(Halt::TooLarge);
    }
    file.rewind().map_err(disk)?;
    Ok((file, records, files))
}

/// Write one archive and publish it. A build cannot publish over a cancellation, a revocation, a
/// newer request or another build that already finished.
fn build(store: &Store, owner: &str, id: &str, limit: u64, stopped: &AtomicBool) -> Result<()> {
    let result = write(store, owner, limit, stopped);
    let message = match result {
        Ok((mut file, records, files)) => {
            let published = store.write(|db| {
                let open = "SELECT rowid FROM personal_exports WHERE owner=? AND id=? AND state='preparing'";
                let row: Option<i64> = db.query_row(open, params![owner, id], |r| r.get(0)).optional()?;
                let Some(row) = row.filter(|_| !stopped.load(Ordering::Relaxed)) else { return Ok(()) };
                let (at, size) = (now(), file.metadata().map_err(disk)?.len() as i64);
                db.execute(
                    "UPDATE personal_exports SET state='ready',completed=?,expires=?,records=?,files=?,\
                     archive=zeroblob(?) WHERE rowid=?",
                    params![at, at + LIFETIME, records, files, size, row],
                )?;
                let mut blob = db.blob_open(MAIN_DB, "personal_exports", "archive", row, false)?;
                std::io::copy(&mut file, &mut blob).map_err(disk)?;
                Ok(())
            });
            match published {
                Err(error) if error.ended.is_none() => error.message,
                other => return other,
            }
        }
        Err(Halt::Stopped) => return Ok(()),
        Err(Halt::Failed(error)) if error.ended.is_some() => return Err(error),
        Err(Halt::TooLarge) => TOO_LARGE.into(),
        Err(Halt::Failed(error)) => {
            tracing::error!("export: {error}");
            FAILED.into()
        }
    };
    store.write(|db| {
        db.execute(
            "UPDATE personal_exports SET state='failed',error=? WHERE id=? AND state='preparing'",
            params![message, id],
        )?;
        Ok(())
    })
}

/// Release expired archives, then build the oldest request. Returns whether there was one.
pub fn step(store: &Store, stamp: i64, limit: u64, stopped: &AtomicBool) -> Result<bool> {
    let waiting = "SELECT 1 FROM personal_exports WHERE state IN ('queued','preparing') \
                   OR (state='ready' AND expires<=?)";
    if !store.read(|db| exists(db, waiting, [stamp]))? {
        return Ok(false);
    }
    let next = store.write(|db| {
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
    })?;
    let Some((id, owner)) = next else { return Ok(false) };
    build(store, &owner, &id, limit, stopped)?;
    Ok(true)
}

/// Builds requested archives one at a time beside chat and website work.
pub struct Dispatcher {
    stopped: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Dispatcher {
    pub fn start(store: Arc<Store>) -> Self {
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let run = move || {
            // Several local servers can share this database. One of them does the work.
            let Ok(lock) = File::create(lock_path(store.path())) else {
                return tracing::error!("exports are off because the lock file can’t be written");
            };
            let mut held = false;
            while !stop.load(Ordering::Relaxed) {
                held = held || lock.try_lock().is_ok();
                match step_if(held, &store, &stop) {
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

fn step_if(held: bool, store: &Store, stopped: &AtomicBool) -> Result<bool> {
    if held { step(store, now(), ARCHIVE_LIMIT, stopped) } else { Ok(false) }
}

fn lock_path(database: &Path) -> std::path::PathBuf {
    let mut path = database.as_os_str().to_owned();
    path.push(".exports");
    path.into()
}
