//! Search over the vault: SQLite FTS5 for words, and vectors for meaning when a person has
//! installed the model. The two rankings are fused by reciprocal rank. Locked notes are in
//! neither. The index lives outside the vault and can always be rebuilt from it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::embed::{self, Model};

const SCHEMA: i64 = 2;
const TOKENIZE: &str = "porter unicode61 remove_diacritics 2";
/// How much one word in the title, the tags and the body counts.
const WEIGHTS: [f32; 3] = [8.0, 4.0, 1.0];
/// Fewer notes than this with every word: notes with only some of them are shown as well.
const FEW: usize = 5;
/// The usual constant of reciprocal rank fusion.
const FUSION: f64 = 60.0;
/// Below this cosine similarity two texts are not about the same thing.
const NEAR: f32 = 0.35;
const CANDIDATES: usize = 40;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    /// note, task, meeting, orb or skill
    pub kind: String,
    pub id: String,
    pub path: String,
    pub title: String,
    pub snippet: String,
    pub score: f64,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    /// "keyword", or "hybrid" when the on-device model took part.
    pub engine: String,
    pub elapsed_ms: f64,
    pub results: Vec<SearchHit>,
}

/// Separate ranked results from BM25 and on-device vector channels for multi-way RRF fusion.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelResults {
    /// "keyword", or "hybrid" when the on-device model took part.
    pub engine: String,
    pub elapsed_ms: f64,
    pub bm25: Vec<SearchHit>,
    pub vector: Vec<SearchHit>,
}

/// One searchable document.
#[derive(Debug, Clone, Default)]
pub struct Doc {
    pub kind: &'static str,
    pub id: String,
    pub path: String,
    pub title: String,
    pub tags: Vec<String>,
    pub body: String,
    pub version: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct IndexStats {
    pub total: usize,
    pub changed: usize,
    pub removed: usize,
    pub embedded: usize,
}

#[derive(Default)]
struct Vectors {
    model: Option<Arc<Model>>,
    width: usize,
    docs: Vec<i64>,
    data: Vec<i8>,
}

/// The FTS5 index in memory. A common word is in thousands of notes, and ranking those takes
/// SQLite several milliseconds. This ranks them the same way in microseconds.
#[derive(Default)]
struct Postings {
    /// The state of the index file this was read from. 0 is not read yet.
    generation: i64,
    /// Row ids and lengths, by place. A removed document has no row.
    rows: Vec<Option<i64>>,
    lengths: Vec<f32>,
    terms: BTreeMap<Box<str>, Vec<(u32, f32)>>,
}

pub struct Index {
    file: PathBuf,
    read: Mutex<Connection>,
    write: Mutex<Connection>,
    vectors: RwLock<Vectors>,
    postings: RwLock<Postings>,
    pub(crate) synced: Mutex<Option<Instant>>,
    pub(crate) busy: AtomicBool,
}

type Result<T> = rusqlite::Result<T>;

impl Index {
    pub fn open(dir: &Path) -> Result<Self> {
        let file = dir.join("search.db");
        let write = match connect(&file) {
            Ok(db) => db,
            Err(_) => {
                for end in ["", "-wal", "-shm"] {
                    let _ = std::fs::remove_file(dir.join(format!("search.db{end}")));
                }
                connect(&file)?
            }
        };
        let read = connect(&file)?;
        let index = Self {
            file,
            read: Mutex::new(read),
            write: Mutex::new(write),
            vectors: RwLock::default(),
            postings: RwLock::default(),
            synced: Mutex::new(None),
            busy: AtomicBool::new(false),
        };
        index.load_vectors()?;
        Ok(index)
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// True once this vault has been indexed completely, in this process or an earlier one.
    pub fn is_ready(&self) -> bool {
        let db = self.read.lock().expect("index lock");
        db.query_row("SELECT 1 FROM meta WHERE key = 'complete'", [], |_| Ok(())).optional().is_ok_and(|r| r.is_some())
    }

    pub fn len(&self) -> usize {
        let db = self.read.lock().expect("index lock");
        db.query_row("SELECT count(*) FROM docs", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize
    }

    /// The state of a document as it was indexed.
    pub(crate) fn version_of(&self, path: &str) -> Option<String> {
        let db = self.read.lock().expect("index lock");
        db.query_row("SELECT version FROM docs WHERE path = ?1", [path], |r| r.get(0)).ok()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn engine(&self) -> &'static str {
        if self.vectors.read().expect("vector lock").model.is_some() { "hybrid" } else { "keyword" }
    }

    #[cfg(test)]
    pub(crate) fn use_model(&self, model: Model) {
        *self.vectors.write().unwrap() = Vectors { width: model.width(), model: Some(Arc::new(model)), ..Default::default() };
    }

    /// Makes the index equal to `docs`. A path in `keep` stays although it is not in `docs`,
    /// because its file could not be looked at.
    pub fn sync(&self, docs: &[Doc], keep: impl Fn(&str) -> bool) -> Result<IndexStats> {
        let model = embed::installed();
        let name = model.as_ref().map_or("", |m| m.name.as_str());
        let mut stats = IndexStats { total: docs.len(), ..Default::default() };
        let mut db = self.write.lock().expect("index lock");
        let known: HashMap<String, (i64, String, String)> = db
            .prepare("SELECT path, id, version, model FROM docs")?
            .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?
            .collect::<Result<_>>()?;
        let paths: HashSet<&str> = docs.iter().map(|d| d.path.as_str()).collect();
        {
            let tx = db.transaction()?;
            for (path, (row, ..)) in &known {
                if !paths.contains(path.as_str()) && !keep(path) {
                    remove(&tx, *row)?;
                    stats.removed += 1;
                }
            }
            for doc in docs {
                if known.get(&doc.path).is_none_or(|k| k.1 != doc.version) {
                    put(&tx, doc, known.get(&doc.path).map(|k| k.0))?;
                    stats.changed += 1;
                }
            }
            // Of notes that are gone or locked.
            let read = tx.execute("DELETE FROM attached WHERE note NOT IN (SELECT path FROM docs)", [])?;
            tx.commit()?;
            if read > 0 {
                empty_log(&db)?;
            }
        }
        if let Some(model) = &model {
            let missing: Vec<(i64, String, String)> = db
                .prepare("SELECT id, title, body FROM docs WHERE model <> ?1")?
                .query_map([name], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<_>>()?;
            for part in missing.chunks(500) {
                let tx = db.transaction()?;
                for (row, title, body) in part {
                    put_vectors(&tx, model, *row, title, body)?;
                    stats.embedded += 1;
                }
                tx.commit()?;
            }
        } else {
            db.execute_batch("DELETE FROM vectors; UPDATE docs SET model = '' WHERE model <> '';")?;
        }
        db.execute("INSERT OR REPLACE INTO meta(key, value) VALUES ('complete', '1')", [])?;
        if stats.changed + stats.removed + stats.embedded > 0 {
            next_generation(&db)?;
        }
        if stats.removed > 0 {
            empty_log(&db)?;
        }
        let generation = generation(&db)?;
        drop(db);
        if self.postings.read().expect("posting lock").generation != generation || self.engine() == "hybrid" && model.is_none() {
            self.load_vectors()?;
            self.load_postings()?;
        }
        *self.synced.lock().expect("index lock") = Some(Instant::now());
        Ok(stats)
    }

    /// Adds or replaces one document.
    pub fn put(&self, doc: &Doc) -> Result<()> {
        let model = self.vectors.read().expect("vector lock").model.clone();
        let mut db = self.write.lock().expect("index lock");
        let tx = db.transaction()?;
        let old = row_of(&tx, &doc.path)?;
        let row = put(&tx, doc, old)?;
        let mut fresh = Vec::new();
        if let Some(model) = &model {
            fresh = put_vectors(&tx, model, row, &doc.title, &doc.body)?;
        }
        let generation = next_generation(&tx)?;
        tx.commit()?;
        let words = terms_of(&db, &doc.title, &doc.tags.join(" "), &doc.body)?;
        drop(db);
        {
            let mut postings = self.postings.write().expect("posting lock");
            postings.forget(old.unwrap_or(row));
            postings.add(row, words);
            postings.follow(generation);
        }
        let mut vectors = self.vectors.write().expect("vector lock");
        vectors.forget(old.unwrap_or(row));
        for part in fresh {
            vectors.docs.push(row);
            vectors.data.extend(part);
        }
        Ok(())
    }

    /// The words kept for this state of an attached file, and the note it was seen with.
    pub(crate) fn attached(&self, file: &str, stamp: &str) -> Option<(String, String)> {
        let db = self.read.lock().expect("index lock");
        db.query_row("SELECT text, note FROM attached WHERE file = ?1 AND stamp = ?2", [file, stamp], |r| Ok((r.get(0)?, r.get(1)?))).ok()
    }

    pub(crate) fn keep_attached(&self, file: &str, stamp: &str, note: &str, text: &str) -> Result<()> {
        let db = self.write.lock().expect("index lock");
        db.execute("INSERT OR REPLACE INTO attached(file, stamp, note, text) VALUES (?1, ?2, ?3, ?4)", [file, stamp, note, text])?;
        Ok(())
    }

    /// Drops the words of files that this note no longer has.
    pub(crate) fn prune_attached(&self, note: &str, files: &[&str]) -> Result<()> {
        let db = self.write.lock().expect("index lock");
        let kept: Vec<String> = db.prepare_cached("SELECT file FROM attached WHERE note = ?1")?.query_map([note], |r| r.get(0))?.collect::<Result<_>>()?;
        let mut gone = 0;
        for file in kept.iter().filter(|file| !files.contains(&file.as_str())) {
            gone += db.execute("DELETE FROM attached WHERE file = ?1", [file])?;
        }
        if gone > 0 {
            empty_log(&db)?;
        }
        Ok(())
    }

    /// A note's file was renamed, so what was read of its files goes with it.
    pub(crate) fn move_attached(&self, from: &str, to: &str) -> Result<()> {
        self.write.lock().expect("index lock").execute("UPDATE attached SET note = ?2 WHERE note = ?1", [from, to])?;
        Ok(())
    }

    /// Removes one document and leaves no trace of its words in the index files.
    pub fn remove(&self, path: &str) -> Result<()> {
        let mut db = self.write.lock().expect("index lock");
        let tx = db.transaction()?;
        let read = tx.execute("DELETE FROM attached WHERE note = ?1", [path])?;
        let Some(row) = row_of(&tx, path)? else {
            tx.commit()?;
            if read > 0 {
                empty_log(&db)?;
            }
            return Ok(());
        };
        remove(&tx, row)?;
        let generation = next_generation(&tx)?;
        tx.commit()?;
        empty_log(&db)?;
        drop(db);
        {
            let mut postings = self.postings.write().expect("posting lock");
            postings.forget(row);
            postings.follow(generation);
        }
        self.vectors.write().expect("vector lock").forget(row);
        Ok(())
    }

    fn load_vectors(&self) -> Result<()> {
        let mut fresh = Vectors { model: embed::installed(), ..Default::default() };
        if let Some(model) = &fresh.model {
            fresh.width = model.width();
            let db = self.write.lock().expect("index lock");
            let mut rows = db.prepare("SELECT doc, data FROM vectors ORDER BY doc, part")?;
            let mut rows = rows.query([])?;
            while let Some(row) = rows.next()? {
                let data = row.get_ref(1)?.as_blob()?;
                if data.len() == fresh.width {
                    fresh.docs.push(row.get(0)?);
                    fresh.data.extend(data.iter().map(|b| *b as i8));
                }
            }
        }
        *self.vectors.write().expect("vector lock") = fresh;
        Ok(())
    }

    fn load_postings(&self) -> Result<()> {
        let db = self.write.lock().expect("index lock");
        let mut fresh = Postings { generation: generation(&db)?, ..Default::default() };
        let mut find = db.prepare("SELECT term, doc, col FROM temp.words_terms")?;
        let mut found = find.query([])?;
        let mut places: HashMap<i64, u32> = HashMap::new();
        let (mut term, mut list): (Box<str>, Vec<(u32, f32)>) = Default::default();
        while let Some(row) = found.next()? {
            let (this, doc) = (row.get_ref(0)?.as_str()?, row.get(1)?);
            if *this != *term {
                let done = std::mem::replace(&mut term, this.into());
                fresh.terms.insert(done, std::mem::take(&mut list));
            }
            let place = *places.entry(doc).or_insert_with(|| {
                fresh.rows.push(Some(doc));
                fresh.lengths.push(0.0);
                fresh.rows.len() as u32 - 1
            });
            fresh.lengths[place as usize] += 1.0;
            let weight = weight(row.get_ref(2)?.as_str()?);
            match list.last_mut().filter(|last| last.0 == place) {
                Some(last) => last.1 += weight,
                None => list.push((place, weight)),
            }
        }
        fresh.terms.insert(term, list);
        fresh.terms.retain(|term, list| {
            list.shrink_to_fit();
            !term.is_empty()
        });
        *self.postings.write().expect("posting lock") = fresh;
        Ok(())
    }

    /// Documents with every word first, then, when those are few, documents with some.
    fn by_word(&self, db: &Connection, words: &[String], limit: usize) -> Result<Vec<i64>> {
        let postings = self.postings.read().expect("posting lock");
        if words.is_empty() || postings.generation == 0 || postings.generation != generation(db)? {
            // Another program changed the index, or it was not read yet. The next sync reads it.
            *self.synced.lock().expect("index lock") = None;
            return by_word(db, words, limit);
        }
        let stems = terms_of(db, "", "", &words.join(" "))?;
        Ok(postings.rank(stems.iter().map(|(stem, _)| &**stem), limit))
    }

    pub fn search(&self, query: &str, limit: usize) -> SearchResults {
        let started = Instant::now();
        let words = words(query);
        let mut scores: HashMap<i64, f64> = HashMap::new();
        let mut order: Vec<i64> = Vec::new();
        let mut rank = |rows: Vec<i64>| {
            for (place, row) in rows.into_iter().enumerate() {
                *scores.entry(row).or_insert_with(|| {
                    order.push(row);
                    0.0
                }) += 1.0 / (FUSION + place as f64 + 1.0);
            }
        };
        let db = self.read.lock().expect("index lock");
        rank(self.by_word(&db, &words, limit.max(CANDIDATES)).unwrap_or_default());
        rank(self.by_meaning(query, limit.max(CANDIDATES)));
        order.sort_by(|a, b| scores[b].total_cmp(&scores[a]));
        let results = order.iter().take(limit).filter_map(|row| hit(&db, *row, scores[row], &words).ok()).collect();
        SearchResults { engine: self.engine().into(), elapsed_ms: started.elapsed().as_secs_f64() * 1000.0, results }
    }

    /// Returns ranked BM25 lexical hits and on-device Model2Vec vector hits separately
    /// so higher-level 4-way Hindsight fusion can combine them with graph & temporal channels.
    pub fn search_channels(&self, query: &str, limit: usize) -> ChannelResults {
        let started = Instant::now();
        let engine = self.engine().to_string();
        if limit == 0 || query.trim().is_empty() {
            return ChannelResults { engine, elapsed_ms: started.elapsed().as_secs_f64() * 1000.0, bm25: Vec::new(), vector: Vec::new() };
        }
        let words = words(query);
        let vec_rows = self.by_meaning(query, limit);
        let db = self.read.lock().expect("index lock");
        let bm25_rows = if words.is_empty() { Vec::new() } else { self.by_word(&db, &words, limit).unwrap_or_default() };
        let mut hydrated: HashMap<i64, SearchHit> = HashMap::with_capacity(bm25_rows.len() + vec_rows.len());
        let mut hydrate = |rows: &[i64]| -> Vec<SearchHit> {
            let mut out = Vec::with_capacity(rows.len());
            for (rank, &row) in rows.iter().enumerate() {
                let rrf = 1.0 / (FUSION + rank as f64 + 1.0);
                if let Some(base) = hydrated.get(&row) {
                    let mut cloned = base.clone();
                    cloned.score = rrf;
                    out.push(cloned);
                } else if let Ok(found) = hit(&db, row, rrf, &words) {
                    hydrated.insert(row, found.clone());
                    out.push(found);
                }
            }
            out
        };
        let bm25 = hydrate(&bm25_rows);
        let vector = hydrate(&vec_rows);
        ChannelResults { engine, elapsed_ms: started.elapsed().as_secs_f64() * 1000.0, bm25, vector }
    }

    fn by_meaning(&self, query: &str, limit: usize) -> Vec<i64> {
        let vectors = self.vectors.read().expect("vector lock");
        let Some(wanted) = vectors.model.as_ref().and_then(|m| m.encode(query)) else {
            return Vec::new();
        };
        let mut rows: Vec<(i64, f32)> = Vec::new();
        for (row, part) in vectors.docs.iter().zip(vectors.data.chunks_exact(vectors.width)) {
            let score = embed::similarity(&wanted, part);
            if score >= NEAR {
                // The parts of one document are next to each other.
                match rows.last_mut().filter(|last| last.0 == *row) {
                    Some(last) => last.1 = last.1.max(score),
                    None => rows.push((*row, score)),
                }
            }
        }
        best(rows, limit, |a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0))).into_iter().map(|r| r.0).collect()
    }

    /// Runs `work` unless a sync is already running.
    pub(crate) fn alone<T>(&self, work: impl FnOnce() -> T) -> Option<T> {
        if self.busy.swap(true, Ordering::AcqRel) {
            return None;
        }
        struct Done<'a>(&'a AtomicBool);
        impl Drop for Done<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _done = Done(&self.busy);
        Some(work())
    }
}

impl Postings {
    fn forget(&mut self, row: i64) {
        let Some(place) = self.rows.iter().position(|r| *r == Some(row)) else { return };
        self.rows[place] = None;
        self.lengths[place] = 0.0;
        self.terms.retain(|_, list| {
            if let Ok(at) = list.binary_search_by_key(&(place as u32), |e| e.0) {
                list.remove(at);
            }
            !list.is_empty()
        });
    }

    fn add(&mut self, row: i64, words: Vec<(Box<str>, f32)>) {
        let place = self.rows.len() as u32;
        self.rows.push(Some(row));
        self.lengths.push(words.len() as f32);
        for (term, weight) in words {
            let list = self.terms.entry(term).or_default();
            match list.last_mut().filter(|last| last.0 == place) {
                Some(last) => last.1 += weight,
                None => list.push((place, weight)),
            }
        }
    }

    /// Accepts the next state of the index file, or gives up when one was missed.
    fn follow(&mut self, generation: i64) {
        self.generation = if self.generation + 1 == generation { generation } else { 0 };
    }

    /// BM25 as SQLite computes it, with every word also matching longer ones.
    fn rank<'a>(&self, stems: impl Iterator<Item = &'a str>, limit: usize) -> Vec<i64> {
        let (k, b) = (1.2f32, 0.75f32);
        let count = self.rows.iter().flatten().count().max(1) as f32;
        let average = (self.lengths.iter().sum::<f32>() / count).max(1.0);
        let mut scores = vec![(0usize, 0.0f32); self.rows.len()];
        let mut here = vec![0.0f32; self.rows.len()];
        let mut wanted = 0;
        for stem in stems {
            wanted += 1;
            here.fill(0.0);
            let whole = stem.chars().nth(1).is_none();
            for (term, list) in self.terms.range::<str, _>((Bound::Included(stem), Bound::Unbounded)).take_while(|(term, _)| term.starts_with(stem)) {
                if whole && **term != *stem {
                    break;
                }
                for (place, weight) in list {
                    here[*place as usize] += weight;
                }
            }
            let with = here.iter().filter(|w| **w > 0.0).count() as f32;
            let rarity = ((count - with + 0.5) / (with + 0.5)).ln().max(1e-6);
            for (place, weight) in here.iter().enumerate().filter(|(_, w)| **w > 0.0) {
                let score = &mut scores[place];
                score.0 += 1;
                score.1 += rarity * weight * (k + 1.0) / (weight + k * (1.0 - b + b * self.lengths[place] / average));
            }
        }
        let full = scores.iter().filter(|s| wanted > 0 && s.0 == wanted).count();
        let least = if full >= FEW.min(limit) { wanted } else { 1 };
        let found: Vec<(bool, f32, i64)> =
            scores.iter().zip(&self.rows).filter(|(s, _)| s.0 >= least.max(1)).filter_map(|(s, row)| Some((s.0 == wanted, s.1, (*row)?))).collect();
        best(found, limit, |a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2))).into_iter().map(|f| f.2).collect()
    }
}

/// The first `limit` of `list` in order.
fn best<T>(mut list: Vec<T>, limit: usize, order: impl Fn(&T, &T) -> std::cmp::Ordering) -> Vec<T> {
    if list.len() > limit && limit > 0 {
        list.select_nth_unstable_by(limit - 1, &order);
    }
    list.truncate(limit);
    list.sort_by(order);
    list
}

fn weight(column: &str) -> f32 {
    match column {
        "title" => WEIGHTS[0],
        "tags" => WEIGHTS[1],
        _ => WEIGHTS[2],
    }
}

fn generation(db: &Connection) -> Result<i64> {
    db.prepare_cached("SELECT value FROM meta WHERE key = 'generation'")?.query_row([], |r| r.get(0))
}

fn next_generation(db: &Connection) -> Result<i64> {
    db.prepare_cached("UPDATE meta SET value = value + 1 WHERE key = 'generation' RETURNING value")?.query_row([], |r| r.get(0))
}

/// The words of a text as the index stores them, in order.
fn terms_of(db: &Connection, title: &str, tags: &str, body: &str) -> Result<Vec<(Box<str>, f32)>> {
    db.prepare_cached("INSERT INTO temp.one(rowid, title, tags, body) VALUES (1, ?1, ?2, ?3)")?.execute([title, tags, body])?;
    let read = |r: &rusqlite::Row<'_>| Ok((r.get_ref(0)?.as_str()?.into(), weight(r.get_ref(1)?.as_str()?)));
    let words = db.prepare_cached("SELECT term, col FROM temp.one_terms ORDER BY offset")?.query_map([], read)?.collect();
    db.prepare_cached("DELETE FROM temp.one")?.execute([])?;
    words
}

impl Vectors {
    fn forget(&mut self, row: i64) {
        let Some(from) = self.docs.iter().position(|d| *d == row) else { return };
        let count = self.docs[from..].iter().take_while(|d| **d == row).count();
        self.docs.drain(from..from + count);
        self.data.drain(from * self.width..(from + count) * self.width);
    }
}

fn connect(file: &Path) -> Result<Connection> {
    let db = Connection::open(file)?;
    db.busy_timeout(std::time::Duration::from_secs(10))?;
    db.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA mmap_size = 268435456;
         PRAGMA cache_size = -16000; PRAGMA secure_delete = ON; PRAGMA temp_store = MEMORY;",
    )?;
    let schema: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if schema != SCHEMA {
        db.execute_batch(&format!(
            "BEGIN IMMEDIATE;
             DROP TABLE IF EXISTS attached; DROP TABLE IF EXISTS words; DROP TABLE IF EXISTS docs; DROP TABLE IF EXISTS vectors; DROP TABLE IF EXISTS meta;
             CREATE TABLE docs(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, kind TEXT NOT NULL, item TEXT NOT NULL,
                               title TEXT NOT NULL, tags TEXT NOT NULL, body TEXT NOT NULL, version TEXT NOT NULL,
                               model TEXT NOT NULL DEFAULT '');
             CREATE VIRTUAL TABLE words USING fts5(title, tags, body, content = 'docs', content_rowid = 'id',
                               tokenize = '{TOKENIZE}', prefix = '2 3');
             INSERT INTO words(words, rank) VALUES ('rank', 'bm25(8.0, 4.0, 1.0)');
             INSERT INTO words(words, rank) VALUES ('secure-delete', 1);
             CREATE TABLE vectors(doc INTEGER NOT NULL, part INTEGER NOT NULL, data BLOB NOT NULL, PRIMARY KEY (doc, part)) WITHOUT ROWID;
             CREATE TABLE meta(key TEXT PRIMARY KEY, value INTEGER NOT NULL);
             INSERT INTO meta VALUES ('generation', 1);
             PRAGMA user_version = {SCHEMA};
             COMMIT;"
        ))?;
    }
    // What was read out of attached files, so that each is read once, also by programs that cannot.
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS attached(file TEXT PRIMARY KEY, stamp TEXT NOT NULL, note TEXT NOT NULL, text TEXT NOT NULL);
         CREATE INDEX IF NOT EXISTS attached_note ON attached(note);",
    )?;
    db.execute_batch(&format!(
        "CREATE VIRTUAL TABLE temp.one USING fts5(title, tags, body, tokenize = '{TOKENIZE}');
         CREATE VIRTUAL TABLE temp.one_terms USING fts5vocab(temp, one, instance);
         CREATE VIRTUAL TABLE temp.words_terms USING fts5vocab(main, words, instance);"
    ))?;
    db.query_row("SELECT count(*) FROM words WHERE words MATCH 'x'", [], |_| Ok(()))?;
    Ok(db)
}

/// The write-ahead log still holds the pages from before a removal.
fn empty_log(db: &Connection) -> Result<()> {
    db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
}

fn row_of(db: &Connection, path: &str) -> Result<Option<i64>> {
    db.prepare_cached("SELECT id FROM docs WHERE path = ?1")?.query_row([path], |r| r.get(0)).optional()
}

fn remove(db: &Connection, row: i64) -> Result<()> {
    db.prepare_cached("INSERT INTO words(words, rowid, title, tags, body) SELECT 'delete', id, title, tags, body FROM docs WHERE id = ?1")?
        .execute([row])?;
    db.prepare_cached("DELETE FROM docs WHERE id = ?1")?.execute([row])?;
    db.prepare_cached("DELETE FROM vectors WHERE doc = ?1")?.execute([row])?;
    Ok(())
}

fn put(db: &Connection, doc: &Doc, old: Option<i64>) -> Result<i64> {
    if let Some(row) = old {
        remove(db, row)?;
    }
    let tags = doc.tags.join("\u{1f}");
    db.prepare_cached("INSERT INTO docs(path, kind, item, title, tags, body, version) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?
        .execute(params![doc.path, doc.kind, doc.id, doc.title, tags, doc.body, doc.version])?;
    let row = db.last_insert_rowid();
    db.prepare_cached("INSERT INTO words(rowid, title, tags, body) VALUES (?1, ?2, ?3, ?4)")?
        .execute(params![row, doc.title, tags, doc.body])?;
    Ok(row)
}

fn put_vectors(db: &Connection, model: &Model, row: i64, title: &str, body: &str) -> Result<Vec<Vec<i8>>> {
    db.prepare_cached("DELETE FROM vectors WHERE doc = ?1")?.execute([row])?;
    let parts: Vec<Vec<i8>> = embed::passages(title, body).iter().filter_map(|text| model.encode(text)).collect();
    for (part, vector) in parts.iter().enumerate() {
        let bytes: Vec<u8> = vector.iter().map(|v| *v as u8).collect();
        db.prepare_cached("INSERT INTO vectors(doc, part, data) VALUES (?1, ?2, ?3)")?.execute(params![row, part as i64, bytes])?;
    }
    db.prepare_cached("UPDATE docs SET model = ?2 WHERE id = ?1")?.execute(params![row, model.name])?;
    Ok(parts)
}

/// A word without capitals and accents, as searches compare them.
pub fn fold(word: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    use unicode_normalization::char::is_combining_mark;
    word.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

fn words(query: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in query.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        let word = word.to_lowercase();
        if !out.contains(&word) {
            out.push(word);
        }
    }
    out.truncate(12);
    out
}

/// The same with SQLite alone.
fn by_word(db: &Connection, words: &[String], limit: usize) -> Result<Vec<i64>> {
    if words.is_empty() {
        return Ok(Vec::new());
    }
    // Every word may be the start of a longer one, because people search while they type.
    let terms: Vec<String> = words.iter().map(|w| if w.chars().count() > 1 { format!("\"{w}\"*") } else { format!("\"{w}\"") }).collect();
    let mut find = db.prepare_cached("SELECT rowid FROM words WHERE words MATCH ?1 ORDER BY rank LIMIT ?2")?;
    let mut run = |query: String| find.query_map(params![query, limit as i64], |r| r.get::<_, i64>(0))?.collect::<Result<Vec<_>>>();
    let mut rows = run(terms.join(" AND "))?;
    if rows.len() < FEW.min(limit) && terms.len() > 1 {
        for row in run(terms.join(" OR "))? {
            if !rows.contains(&row) {
                rows.push(row);
            }
        }
    }
    Ok(rows)
}

fn hit(db: &Connection, row: i64, score: f64, words: &[String]) -> Result<SearchHit> {
    db.prepare_cached("SELECT kind, item, path, title, tags, body FROM docs WHERE id = ?1")?.query_row([row], |r| {
        let tags: String = r.get(4)?;
        Ok(SearchHit {
            kind: r.get(0)?,
            id: r.get(1)?,
            path: r.get(2)?,
            title: r.get(3)?,
            snippet: snippet(r.get_ref(5)?.as_str()?, words),
            score,
            tags: tags.split('\u{1f}').filter(|t| !t.is_empty()).map(String::from).collect(),
        })
    })
}

/// About eighteen words around the first match.
fn snippet(body: &str, words: &[String]) -> String {
    const AROUND: usize = 18;
    let matches = |token: &str| {
        let token = token.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        words.iter().any(|w| {
            let stem = w.strip_suffix("ing").or(w.strip_suffix("ed")).or(w.strip_suffix('s')).filter(|s| s.len() > 2).unwrap_or(w);
            token.starts_with(stem)
        })
    };
    let tokens = || body.split_whitespace();
    let first = tokens().take(20_000).position(matches).unwrap_or(0);
    let from = first.saturating_sub(4);
    let mut out = String::new();
    if from > 0 {
        out.push_str("...");
    }
    let mut rest = tokens().skip(from);
    for (place, token) in rest.by_ref().take(AROUND).enumerate() {
        if place > 0 {
            out.push(' ');
        }
        out.push_str(token);
    }
    if rest.next().is_some() {
        out.push_str("...");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(id: &str, title: &str, body: &str) -> Doc {
        Doc { kind: "note", id: id.into(), path: format!("Notes/{id}.md"), title: title.into(), body: body.into(), version: body.len().to_string(), ..Default::default() }
    }

    fn ids(found: &SearchResults) -> Vec<&str> {
        found.results.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn finds_words_and_puts_titles_and_full_matches_first() {
        let dir = tempfile::tempdir().unwrap();
        let index = Index::open(dir.path()).unwrap();
        let docs = [
            doc("a", "Travel", "The budget is mentioned once here"),
            doc("b", "Budget review", "Figures for the quarter"),
            doc("c", "Garden", "Réunion about roses and budgeting for tools"),
        ];
        assert_eq!(index.sync(&docs, |_| false).unwrap(), IndexStats { total: 3, changed: 3, ..Default::default() });
        let found = index.search("budget", 10);
        assert_eq!(found.engine, "keyword");
        assert_eq!(ids(&found)[0], "b");
        assert_eq!(found.results.len(), 3);
        assert_eq!(ids(&index.search("reunion rose", 10)), ["c"], "accents and endings do not matter");
        assert!(index.search("rev", 10).results[0].title.contains("review"), "a word can be unfinished");
        assert!(index.search("\"' OR *", 10).results.is_empty());
        assert_eq!(index.search("mentioned", 1).results[0].snippet, "The budget is mentioned once here");
    }

    #[test]
    fn memory_ranks_like_sqlite() {
        let dir = tempfile::tempdir().unwrap();
        let index = Index::open(dir.path()).unwrap();
        let word = |n: usize| ["plan", "plans", "planning", "boat", "café", "x", "harbour", "it's", "42"][n % 9];
        let docs: Vec<Doc> = (0..90usize)
            .map(|i| {
                let body: Vec<&str> = (0..5 + i % 23).map(|j| word(i * 7 + j * j * (1 + i % 5))).collect();
                Doc { tags: vec![word(i / 9).into()], ..doc(&i.to_string(), &format!("{} {i}", word(i * 5)), &body.join(" ")) }
            })
            .collect();
        index.sync(&docs, |_| false).unwrap();
        let again = Doc { version: "2".into(), ..docs[3].clone() };
        index.put(&again).unwrap();
        index.remove(&docs[8].path).unwrap();
        let db = index.read.lock().unwrap();
        let scores = |rows: Vec<i64>, query: &str| -> Vec<String> {
            let terms: Vec<String> = words(query).iter().map(|w| if w.chars().count() > 1 { format!("\"{w}\"*") } else { format!("\"{w}\"") }).collect();
            let score = |row: i64, how: &str| {
                let found = db.query_row("SELECT bm25(words, 8.0, 4.0, 1.0) FROM words WHERE words MATCH ?1 AND rowid = ?2", params![terms.join(how), row], |r| r.get::<_, f64>(0));
                found.map(|s| format!("{s:.4}"))
            };
            rows.into_iter().map(|row| score(row, " AND ").or_else(|_| score(row, " OR ")).unwrap()).collect()
        };
        for query in ["plan", "boat cafe", "x", "harbour 42 it", "pla boat 17", "nothing here", "plan 17 zebra"] {
            let mine = index.by_word(&db, &words(query), 12).unwrap();
            let theirs = by_word(&db, &words(query), 12).unwrap();
            // Rows with the same score may change places.
            assert_eq!(scores(mine, query), scores(theirs, query), "{query}");
        }
        assert_ne!(index.postings.read().unwrap().generation, 0);
    }

    #[test]
    fn changes_from_another_program_are_seen() {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = (Index::open(dir.path()).unwrap(), Index::open(dir.path()).unwrap());
        one.sync(&[doc("a", "A", "first")], |_| false).unwrap();
        assert_eq!(ids(&one.search("first", 5)), ["a"]);
        two.put(&doc("b", "B", "first too")).unwrap();
        assert_eq!(one.search("first", 5).results.len(), 2);
        assert!(one.synced.lock().unwrap().is_none(), "a sync will read the change");
        one.sync(&[doc("a", "A", "first"), doc("b", "B", "first too")], |_| false).unwrap();
        assert_eq!(one.search("first", 5).results.len(), 2);
        assert_eq!(one.postings.read().unwrap().generation, generation(&two.read.lock().unwrap()).unwrap());
    }

    #[test]
    fn a_sync_touches_only_what_changed_and_keeps_unreadable_files() {
        let dir = tempfile::tempdir().unwrap();
        let index = Index::open(dir.path()).unwrap();
        index.sync(&[doc("a", "A", "one"), doc("b", "B", "two"), doc("c", "C", "three")], |_| false).unwrap();
        assert!(index.is_ready());
        let stats = index.sync(&[doc("a", "A", "one"), doc("b", "B", "changed")], |path| path == "Notes/c.md").unwrap();
        assert_eq!(stats, IndexStats { total: 2, changed: 1, ..Default::default() });
        assert_eq!(ids(&index.search("three", 5)), ["c"]);
        assert!(index.search("two", 5).results.is_empty());
        let stats = index.sync(&[doc("a", "A", "one"), doc("b", "B", "changed")], |_| false).unwrap();
        assert_eq!(stats.removed, 1);
        assert_eq!(index.len(), 2);
    }

    #[test]
    fn a_removed_document_leaves_no_words_in_the_files() {
        let dir = tempfile::tempdir().unwrap();
        let index = Index::open(dir.path()).unwrap();
        index.sync(&[doc("a", "Plain", "nothing"), doc("s", "Zanzibarplan", "the heliotropecanary word")], |_| false).unwrap();
        let bytes = || {
            let read = |end: &str| std::fs::read(dir.path().join(format!("search.db{end}"))).unwrap_or_default();
            String::from_utf8_lossy(&[read(""), read("-wal")].concat()).to_lowercase()
        };
        assert!(bytes().contains("heliotropecanary"));
        index.remove("Notes/s.md").unwrap();
        assert!(!bytes().contains("heliotrop") && !bytes().contains("zanzibar"));
        assert!(index.search("heliotropecanary", 5).results.is_empty());
        // The same when a sync finds that the note is gone or locked.
        let secret = doc("s", "Zanzibarplan", "the heliotropecanary word");
        index.sync(&[doc("a", "Plain", "nothing"), secret], |_| false).unwrap();
        assert!(bytes().contains("heliotropecanary"));
        index.sync(&[doc("a", "Plain", "nothing")], |_| false).unwrap();
        assert!(!bytes().contains("heliotrop") && !bytes().contains("zanzibar"));
    }

    #[test]
    fn a_damaged_index_is_rebuilt() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("search.db"), vec![7u8; 9000]).unwrap();
        let index = Index::open(dir.path()).unwrap();
        assert!(!index.is_ready());
        index.sync(&[doc("a", "A", "one")], |_| false).unwrap();
        assert_eq!(ids(&index.search("one", 5)), ["a"]);
    }

    #[test]
    fn meaning_and_words_are_fused() {
        let dir = tempfile::tempdir().unwrap();
        let index = Index::open(dir.path()).unwrap();
        index.use_model(embed::tests::tiny());
        for d in [doc("a", "Club", "fitness club"), doc("b", "Invoice", "pay the bill"), doc("c", "Gym", "gym")] {
            index.put(&d).unwrap();
        }
        let found = index.search("gym", 5);
        assert_eq!(found.engine, "hybrid");
        assert_eq!(ids(&found), ["c", "a"], "both lists agree on c, only meaning finds a");
        index.remove("Notes/a.md").unwrap();
        assert_eq!(ids(&index.search("gym", 5)), ["c"]);
        index.put(&doc("c", "Gym", "pay the bill")).unwrap();
        assert_eq!(index.vectors.read().unwrap().docs.len(), 2);
        let stored: Vec<u8> = index.read.lock().unwrap().query_row("SELECT data FROM vectors LIMIT 1", [], |r| r.get(0)).unwrap();
        assert_eq!(stored.len(), 4, "one signed byte per dimension");
    }

    #[test]
    fn search_channels_separates_bm25_and_vector_hits() {
        let dir = tempfile::tempdir().unwrap();
        let index = Index::open(dir.path()).unwrap();
        index.use_model(embed::tests::tiny());
        for d in [doc("a", "Club", "fitness club"), doc("b", "Invoice", "pay the bill"), doc("c", "Gym", "gym")] {
            index.put(&d).unwrap();
        }
        let channels = index.search_channels("gym", 5);
        assert_eq!(channels.engine, "hybrid");
        assert_eq!(channels.bm25.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(), ["c"]);
        let vec_ids: Vec<&str> = channels.vector.iter().map(|h| h.id.as_str()).collect();
        assert!(vec_ids.contains(&"c") && vec_ids.contains(&"a"), "vector channel must find semantic match a: {vec_ids:?}");
        assert!(index.search_channels("   ", 5).bm25.is_empty());
        assert!(index.search_channels("gym", 0).bm25.is_empty());
    }
}
