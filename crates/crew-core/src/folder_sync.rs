//! Keeps the private Brain copies of connected folders current. Disk reads happen outside database
//! transactions; the result is applied only if nothing it was based on changed meanwhile.

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rusqlite::params;
use serde_json::{Map, Value, json};

use crate::brain::{self, SourceType};
use crate::extract::Details;
use crate::folder_io::{self, Found, Listing};
use crate::folders::{self, MINUTE};
use crate::library::{self, Audience};
use crate::{Ctx, Entry, Error, Result, Store, require, storage};

/// Entries above which a folder is checked less often: one more minute for each this many.
const LARGE: usize = 5_000;
const RECORDS: [&str; 3] = ["artifact", "source", "knowledge"];

type Change = (Details, Vec<u8>);

/// A folder due for a check, as it was before reading the disk.
pub struct Plan {
    folder: Entry,
    path: PathBuf,
    /// Every Brain copy and its version.
    pinned: Vec<(String, i64)>,
}

/// The next folder due, oldest first.
pub fn prepare(store: &Store, stamp: i64) -> Result<Option<Plan>> {
    let owner = store.config.desk_person().unwrap_or_default();
    if guard::policy::on_server() || store.config.folders.is_empty() || owner.is_empty() {
        return Ok(None);
    }
    store.read(|db| {
        let due: VecDeque<(String, String)> = db
            .prepare_cached(
                "SELECT e.workspace,e.id FROM entries e \
                 JOIN members m ON m.workspace=e.workspace AND m.address=e.owner \
                 WHERE e.kind='folder' AND e.owner=?1 AND COALESCE(json_extract(e.data,'$.paused'),0)=0 \
                 AND COALESCE(json_extract(e.data,'$.next'),0)<=?2 \
                 ORDER BY json_extract(e.data,'$.next'),e.rowid",
            )?
            .query_map(params![owner, stamp], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (workspace, id) in due {
            let ctx = Ctx::new(db, &workspace, owner, &store.config)?;
            let Some(folder) = ctx.load(&id)? else { continue };
            let Some(path) = store.config.folders.get(folder.text("name")) else { continue };
            let mut pinned = Vec::new();
            for record in folder.get("manifest").as_object().into_iter().flat_map(Map::values) {
                for kind in RECORDS {
                    if let Some(item) = ctx.load(record[kind].as_str().unwrap_or(""))? {
                        pinned.push((item.id, item.version));
                    }
                }
            }
            return Ok(Some(Plan { path: path.clone(), folder, pinned }));
        }
        Ok(None)
    })
}

impl Plan {
    /// Reads the disk. Holds no database connection.
    pub fn scan(&self) -> Result<Listing> {
        folder_io::scan(&self.path, Some(&self.folder))
    }
}

/// Applies what a scan found. A folder that was paused, removed, changed or whose owner left in
/// the meantime is left alone.
pub fn commit(store: &Store, plan: Plan, found: Result<Listing>, stamp: i64) -> Result<()> {
    store.write(|db| {
        let Some(owner) = store.config.desk_person() else { return Ok(()) };
        let Ok(ctx) = Ctx::new(db, &plan.folder.workspace, owner, &store.config) else { return Ok(()) };
        let current = ctx.load(&plan.folder.id)?.filter(|folder| folder.version == plan.folder.version);
        let Some(original) = current else { return Ok(()) };
        let mut folder = original.clone();
        db.execute_batch("SAVEPOINT folder_scan")?;
        let mut more = false;
        let mut wait = MINUTE;
        let applied = found.and_then(|listing| {
            more = !listing.deferred.is_empty();
            // Every check looks at every entry, so a very large folder is looked at less often.
            let entries = listing.files.len() + listing.directories.len() + listing.skipped.len();
            wait *= 1 + (entries / LARGE) as i64;
            apply(&ctx, &plan, &mut folder, listing, stamp)
        });
        let issue = match applied {
            Ok(()) => String::new(),
            Err(error) => {
                db.execute_batch("ROLLBACK TO folder_scan")?;
                folder = original;
                if error.status >= 500 {
                    tracing::error!("folder scan: {error}");
                    "Could not finish this scan. Try again.".into()
                } else {
                    error.message.to_string()
                }
            }
        };
        db.execute_batch("RELEASE folder_scan")?;
        let mut due = stamp + wait;
        if !issue.is_empty() {
            folder.update(json!({"status": "Needs attention", "issue": issue, "changes": 0}));
        } else if more && !folder.has("paused") {
            due = stamp;
        } else if folder.int("triggerDue") != 0 {
            due = due.min(folder.int("triggerDue"));
        }
        folder.update(json!({"checked": stamp, "next": due}));
        ctx.save(&mut folder)
    })
}

const FULL: &str = "Copying paused: this Mac is nearly full. Free some space, then choose Resume.";

/// Whether copying what changed would take the space this Mac keeps free.
fn full(ctx: &Ctx, listing: &Listing) -> bool {
    let needed: u64 = listing.changes.values().map(|(_, raw)| raw.len() as u64).sum();
    let folder = ctx.db.path().and_then(|path| std::path::Path::new(path).parent());
    let free = folder.and_then(storage::free_space);
    needed > 0 && free.is_some_and(|free| free.saturating_sub(ctx.config.keep_free) < needed)
}

fn apply(ctx: &Ctx, plan: &Plan, folder: &mut Entry, listing: Listing, stamp: i64) -> Result<()> {
    require(folder_io::binding(&plan.path)? == listing.binding, 409, folder_io::UNAVAILABLE)?;
    for (id, version) in &plan.pinned {
        let same = ctx.load(id)?.is_some_and(|item| item.version == *version);
        require(same, 409, "A Brain copy changed during the scan. Sync again.")?;
    }
    if full(ctx, &listing) {
        folder.update(json!({"paused": true, "status": "Paused", "triggerDue": 0, "issue": FULL, "changes": 0}));
        return Ok(());
    }
    let changes = update(ctx, folder, &listing)?;
    if changes > 0 && folder.has("schedule") && !folder.has("initial") {
        folder.set("triggerDue", 1.max(stamp).max(folder.int("triggerAt") + MINUTE));
    }
    // A schedule waits for the last step of a large copy.
    if !listing.deferred.is_empty() {
        return Ok(());
    }
    folder.set("initial", false);
    folders::run_if_due(ctx, folder, stamp)
}

fn update(ctx: &Ctx, folder: &mut Entry, listing: &Listing) -> Result<usize> {
    let before = folder.get("manifest").as_object().cloned().unwrap_or_default();
    let rules = folder.get("rules").clone();
    let skipped = |path: &str| {
        listing.skipped.keys().any(|x| path.strip_prefix(x.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('/')))
    };
    let moved: std::collections::HashMap<&str, &str> = before
        .iter()
        .filter(|(old, _)| !listing.files.contains_key(*old) && !skipped(old))
        .filter_map(|(old, record)| Some((record["identity"].as_str()?, old.as_str())))
        .collect();
    let (mut kept, mut consumed, mut changed) = (Map::new(), HashSet::new(), 0);
    for path in listing.paths() {
        if !folder_io::selected(&rules, path) || skipped(path) {
            continue;
        }
        let Found { size, signature, identity } = &listing.files[path];
        let prior = if before.contains_key(path) { Some(path.as_str()) } else { moved.get(identity.as_str()).copied() };
        let change = listing.changes.get(path);
        let mut record = match prior.and_then(|prior| Some((prior, before.get(prior)?))) {
            Some((prior, record)) => {
                consumed.insert(prior);
                if let Some(change) = change
                    && replace(ctx, folder, record, path, change)?
                {
                    changed += 1;
                }
                record.clone()
            }
            None => {
                let Some(change) = change else { continue };
                changed += 1;
                create(ctx, folder, path, change)?
            }
        };
        record["size"] = (*size).into();
        // A file left for the next pass keeps its old mark, so that it is still seen as changed.
        if !listing.deferred.contains(path) {
            record["signature"] = signature.as_str().into();
        }
        record["identity"] = identity.as_str().into();
        if change.is_some() {
            link_receipt(ctx, folder, path, &record)?;
        }
        kept.insert(path.clone(), record);
    }
    for (old, record) in &before {
        if consumed.contains(old.as_str()) {
            continue;
        }
        if skipped(old) && folder_io::selected(&rules, old) {
            kept.insert(old.clone(), record.clone());
        } else {
            for item in records(ctx, folder, record)?.iter().rev() {
                ctx.delete(item)?;
            }
            changed += 1;
        }
    }
    let status = match () {
        () if !listing.deferred.is_empty() => "Syncing",
        () if listing.skipped.is_empty() && listing.omitted == 0 => "Sync complete",
        () => "Synced with skips",
    };
    let (reasons, more) = folder_io::first_reasons(&listing.skipped);
    folder.update(json!({"manifest": kept, "changes": changed, "skipped": reasons, "skippedMore": more,
        "unreadable": listing.unreadable, "omitted": listing.omitted, "issue": "", "status": status}));
    Ok(changed)
}

fn file_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

fn create(ctx: &Ctx, folder: &Entry, path: &str, (details, raw): &Change) -> Result<Value> {
    let audience = Audience { scope: "private".into(), ..Audience::default() };
    let file = library::store_upload(ctx, &audience, file_name(path), raw, details, json!({}))?;
    let add = brain::Add {
        scope: "private".into(),
        area: "Business".into(),
        kind: SourceType::File,
        artifact: file.id.clone(),
        folder: folder.text("name").into(),
        ..brain::Add::default()
    };
    let note = brain::add(ctx, add, None)?;
    let mut source = ctx.own(note.text("source"), "source")?;
    source.set("folderId", folder.id.as_str()).set("relative", path);
    ctx.save(&mut source)?;
    let mut file = ctx.own(&file.id, "artifact")?;
    file.set("folderId", folder.id.as_str());
    ctx.save(&mut file)?;
    Ok(json!({"source": source.id, "artifact": file.id, "knowledge": note.id}))
}

/// The artifact, source and note of one file, provided nobody re-linked or shared them.
fn records(ctx: &Ctx, folder: &Entry, record: &Value) -> Result<[Entry; 3]> {
    let get = |kind: &str| ctx.own(record[kind].as_str().unwrap_or(""), kind);
    let (file, source, note) = (get("artifact")?, get("source")?, get("knowledge")?);
    let linked = source.text("folderId") == folder.id
        && file.text("folderId") == folder.id
        && source.text("artifact") == file.id
        && note.text("source") == source.id
        && [&file, &source, &note].iter().all(|item| item.scope == "private");
    require(linked, 409, "A linked copy changed. Check the folder and its sources.")?;
    Ok([file, source, note])
}

fn replace(ctx: &Ctx, folder: &Entry, record: &Value, path: &str, (details, raw): &Change) -> Result<bool> {
    let [mut file, mut source, mut note] = records(ctx, folder, record)?;
    let changed = library::content(ctx, &file.id)? != *raw || file.text("fileFormat") != details.format;
    if !changed && source.text("relative") == path {
        return Ok(false);
    }
    let name = file_name(path);
    if note.text("title") == source.text("title") {
        note.set("title", name);
    }
    if changed {
        let sealed = crate::dek::encrypt_blob(ctx.db, &ctx.wid, &file.id, raw)?;
        ctx.db.execute("UPDATE binaries SET content=? WHERE entry=?", params![sealed, file.id])?;
        file.update(details.fields()).update(json!({"maker": "", "thread": "", "job": ""}));
        source.update(json!({"original": details.text, "notice": details.notice, "checked": crate::now()}));
        for key in ["transcribed", "transcriber", "attempts"] {
            source.remove(key);
        }
        note.update(json!({"text": details.text, "state": "pending", "reviewed": 0, "reviewer": "", "inferred": true}));
    }
    file.set("name", name);
    source.set("title", name).set("relative", path);
    for item in [&mut file, &mut source, &mut note] {
        ctx.save_with_history(item)?;
    }
    Ok(true)
}

/// Gives a file this app saved into the folder its author and job.
fn link_receipt(ctx: &Ctx, folder: &Entry, path: &str, record: &Value) -> Result<()> {
    let saved = folder.items("saved").iter().rev();
    for output in saved.filter(|o| o["path"] == path && o["signature"] == record["signature"]) {
        let Some(mut job) = ctx.load(output["job"].as_str().unwrap_or(""))? else { continue };
        if job.kind != "job" || !job.has("fileResult") || job.has("output") || job.get("folderTarget")["id"] != folder.id {
            continue;
        }
        let mut file = ctx.own(record["artifact"].as_str().unwrap_or(""), "artifact")?;
        file.update(json!({"maker": job.text("agent"), "thread": job.text("thread"), "job": job.id}));
        ctx.save(&mut file)?;
        job.update(json!({"output": file.id, "outputVersion": file.version}));
        ctx.save(&mut job)?;
        break;
    }
    Ok(())
}

/// One check of one due folder. Returns whether there was one.
pub fn step(store: &Store, stamp: i64) -> Result<bool> {
    let Some(plan) = prepare(store, stamp)? else { return Ok(false) };
    let found = plan.scan();
    commit(store, plan, found, stamp)?;
    Ok(true)
}

/// Checks connected folders on a thread of its own.
pub struct Monitor {
    stopped: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Monitor {
    /// Several local servers can share this database. `leading` says whether this one does the work.
    pub fn start(store: Arc<Store>, leading: impl Fn() -> bool + Send + 'static) -> Self {
        let stopped = Arc::new(AtomicBool::new(false));
        if store.config.folders.is_empty() {
            return Self { stopped, thread: None };
        }
        let stop = stopped.clone();
        let run = move || {
            while !stop.load(Ordering::Relaxed) {
                let checked = if leading() { step(&store, crate::now()) } else { Ok(false) };
                let wait = match checked {
                    Err(Error { ended: Some(_), .. }) => return,
                    Err(error) => {
                        tracing::error!("folder monitor: {error}");
                        5000
                    }
                    Ok(true) => 100,
                    Ok(false) => 750,
                };
                thread::park_timeout(Duration::from_millis(wait));
            }
        };
        let thread = thread::Builder::new().name("folders".into()).spawn(run).ok();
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
