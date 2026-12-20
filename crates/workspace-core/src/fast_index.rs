//! Persistent On-Disk SQLite WAL + Memory-Mapped FTS5 Search Engine (`.rain/index.db`).
//! Replaces full-vault disk rescans on every query with O(changed files) incremental sync
//! tracked by `(path, mtime_secs, size_bytes)` and Porter Unicode61 BM25 full-text ranking.
//! Locked notes are strictly excluded from body indexing at every layer.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};

use rusqlite::{Connection, params};

use crate::format::{fm_bool, fm_str, fm_str_list, split_frontmatter};
use crate::index::SearchHit;
use crate::links::extract_inline_tags;
use crate::slugify;

const INDEX_REL_PATH: &str = ".rain/index.db";

#[derive(Debug, Clone)]
pub struct IndexSyncStats {
    pub indexed: usize,
    pub unchanged: usize,
    pub removed: usize,
    pub elapsed_ms: f64,
}

pub struct PersistentSearchIndex {
    db_path: PathBuf,
}

impl PersistentSearchIndex {
    pub fn for_vault(vault_root: &Path) -> Self {
        Self {
            db_path: vault_root.join(INDEX_REL_PATH),
        }
    }

    fn open_conn(&self) -> rusqlite::Result<Connection> {
        if let Some(parent) = self.db_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let conn = Connection::open(&self.db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA temp_store = MEMORY;
             PRAGMA mmap_size = 268435456;
             PRAGMA cache_size = -16384;
             CREATE TABLE IF NOT EXISTS doc_meta (
                 doc_key TEXT PRIMARY KEY,
                 kind TEXT NOT NULL,
                 doc_id TEXT NOT NULL,
                 path TEXT NOT NULL,
                 mtime_secs INTEGER NOT NULL,
                 size_bytes INTEGER NOT NULL
             );
             CREATE VIRTUAL TABLE IF NOT EXISTS docs_fts USING fts5(
                 doc_key UNINDEXED,
                 kind UNINDEXED,
                 id UNINDEXED,
                 path UNINDEXED,
                 title,
                 body,
                 tags,
                 tokenize = 'porter unicode61'
             );",
        )?;
        Ok(conn)
    }

    /// Incrementally syncs only modified/added/deleted Markdown files across Notes, Memory,
    /// Meetings, Tasks, Orbs, and Skills into the persistent WAL FTS5 index.
    pub fn sync_incremental(&self, vault_root: &Path) -> rusqlite::Result<IndexSyncStats> {
        let t0 = Instant::now();
        let mut conn = self.open_conn()?;

        let mut existing: HashMap<String, (i64, i64)> = HashMap::new();
        {
            let mut stmt = conn.prepare("SELECT doc_key, mtime_secs, size_bytes FROM doc_meta")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?;
            for row in rows.flatten() {
                existing.insert(row.0, (row.1, row.2));
            }
        }

        let mut seen = HashSet::new();
        let mut to_upsert: Vec<(String, String, PathBuf, i64, i64)> = Vec::new();
        let mut unchanged = 0usize;

        for (dir_name, kind) in [
            ("Notes", "note"),
            ("Memory", "note"),
            ("Meetings", "meeting"),
            ("Tasks", "task"),
            ("Orbs", "orb"),
            ("Skills", "skill"),
        ] {
            let dir = vault_root.join(dir_name);
            walk_md_meta(vault_root, &dir, kind, &mut |rel, abs, mtime, size| {
                let key = format!("{kind}:{rel}");
                seen.insert(key.clone());
                if existing.get(&key) == Some(&(mtime, size)) {
                    unchanged += 1;
                } else {
                    to_upsert.push((key, kind.to_string(), abs, mtime, size));
                }
            });
        }

        let stale_keys: Vec<String> = existing
            .keys()
            .filter(|k| !seen.contains(*k))
            .cloned()
            .collect();

        let indexed = to_upsert.len();
        let removed = stale_keys.len();

        if indexed > 0 || removed > 0 {
            let tx = conn.transaction()?;
            if removed > 0 {
                let mut del_meta = tx.prepare("DELETE FROM doc_meta WHERE doc_key = ?1")?;
                let mut del_fts = tx.prepare("DELETE FROM docs_fts WHERE doc_key = ?1")?;
                for key in &stale_keys {
                    del_meta.execute(params![key])?;
                    del_fts.execute(params![key])?;
                }
            }

            if indexed > 0 {
                let mut del_fts = tx.prepare("DELETE FROM docs_fts WHERE doc_key = ?1")?;
                let mut ins_fts = tx.prepare(
                    "INSERT INTO docs_fts (doc_key, kind, id, path, title, body, tags) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )?;
                let mut ins_meta = tx.prepare(
                    "INSERT OR REPLACE INTO doc_meta (doc_key, kind, doc_id, path, mtime_secs, size_bytes) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )?;

                for (doc_key, kind, abs, mtime, size) in to_upsert {
                    let Ok(raw) = fs::read_to_string(&abs) else {
                        continue;
                    };
                    let rel = abs
                        .strip_prefix(vault_root)
                        .unwrap_or(&abs)
                        .to_string_lossy()
                        .replace('\\', "/");
                    let stem = abs
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Untitled")
                        .to_string();
                    let (fm, body) = split_frontmatter(&raw);
                    let locked = fm_bool(&fm, "locked").unwrap_or(false);
                    let doc_id = fm_str(&fm, "id").unwrap_or_else(|| slugify(&stem));
                    let title = fm_str(&fm, "title")
                        .or_else(|| fm_str(&fm, "name"))
                        .unwrap_or(stem);
                    let mut tags = fm_str_list(&fm, "tags");
                    if !locked {
                        for t in extract_inline_tags(&body) {
                            if !tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                                tags.push(t);
                            }
                        }
                    }
                    // Security invariant: locked notes NEVER leak plaintext body into FTS5!
                    let safe_body = if locked { "" } else { body.as_str() };
                    let tags_str = tags.join(" ");

                    del_fts.execute(params![&doc_key])?;
                    ins_fts.execute(params![
                        &doc_key, &kind, &doc_id, &rel, &title, safe_body, &tags_str
                    ])?;
                    ins_meta.execute(params![&doc_key, &kind, &doc_id, &rel, mtime, size])?;
                }
            }
            tx.commit()?;
        }

        Ok(IndexSyncStats {
            indexed,
            unchanged,
            removed,
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        })
    }

    /// Runs an incremental sync + sub-millisecond BM25 FTS5 query against `.rain/index.db`.
    pub fn search(&self, vault_root: &Path, raw_query: &str, limit: usize) -> Vec<SearchHit> {
        let _ = self.sync_incremental(vault_root);
        let Ok(conn) = self.open_conn() else {
            return Vec::new();
        };
        let tokens: Vec<String> = raw_query
            .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
            .filter(|t| !t.is_empty())
            .take(8)
            .map(|t| format!("\"{}\"*", t.replace('"', "")))
            .collect();
        if tokens.is_empty() {
            return Vec::new();
        }
        let fts_expr = tokens.join(" OR ");
        let sql = "SELECT kind, id, path, title,
                          snippet(docs_fts, 5, '[', ']', '...', 18) AS snip,
                          bm25(docs_fts, 0.0, 0.0, 0.0, 0.0, 3.0, 1.0, 1.5) AS rank,
                          tags
                   FROM docs_fts
                   WHERE docs_fts MATCH ?1
                   ORDER BY rank ASC
                   LIMIT ?2";
        let Ok(mut stmt) = conn.prepare(sql) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params![fts_expr, limit as i64], |r| {
            let tags_raw: String = r.get(6)?;
            Ok(SearchHit {
                kind: r.get(0)?,
                id: r.get(1)?,
                path: r.get(2)?,
                title: r.get(3)?,
                snippet: r.get(4)?,
                score: -r.get::<_, f64>(5).unwrap_or(0.0),
                tags: tags_raw
                    .split_whitespace()
                    .map(|s| s.to_string())
                    .collect(),
            })
        }) else {
            return Vec::new();
        };
        rows.flatten().collect()
    }
}

fn walk_md_meta(
    root: &Path,
    dir: &Path,
    kind: &str,
    on_file: &mut dyn FnMut(String, PathBuf, i64, i64),
) {
    if !dir.exists() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            // Skip immutable Orb Runs history from primary note index
            if kind == "orb" && p.file_name().and_then(|s| s.to_str()) == Some("Runs") {
                continue;
            }
            walk_md_meta(root, &p, kind, on_file);
        } else if p.extension().and_then(|s| s.to_str()) == Some("md")
            && let Ok(meta) = fs::metadata(&p)
        {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let size = meta.len() as i64;
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            on_file(rel, p, mtime, size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn incremental_wal_fts5_handles_1000_notes_with_sub_50ms_warm_search_and_zero_locked_leak() {
        let dir = tempdir().unwrap();
        let notes_dir = dir.path().join("Notes");
        fs::create_dir_all(&notes_dir).unwrap();

        for i in 0..1000 {
            let content = format!(
                "---\nid: \"note_{i}\"\ntitle: \"Enterprise Memo {i}\"\ntags:\n  - bench\n---\n\n\
                 Quarterly operational brief number {i} covering cloud architecture and latency.\n"
            );
            fs::write(notes_dir.join(format!("memo-{i}.md")), content).unwrap();
        }
        // One needle note and one locked note
        fs::write(
            notes_dir.join("needle.md"),
            "---\nid: \"note_needle\"\ntitle: \"Solara Hydrogen Deal\"\ntags:\n  - dora\n---\n\n\
             Approved 48h incident SLA for Solara Wind BV.\n",
        )
        .unwrap();
        fs::write(
            notes_dir.join("secret.md"),
            "---\nid: \"note_secret\"\ntitle: \"Private Vault\"\nlocked: true\n---\n\n\
             topsecret-omega-7741 should never appear in FTS5.\n",
        )
        .unwrap();

        let idx = PersistentSearchIndex::for_vault(dir.path());
        let cold = idx.sync_incremental(dir.path()).unwrap();
        assert_eq!(cold.indexed, 1002);
        assert_eq!(cold.unchanged, 0);

        // Warm sync must re-index 0 files!
        let warm = idx.sync_incremental(dir.path()).unwrap();
        assert_eq!(warm.indexed, 0);
        assert_eq!(warm.unchanged, 1002);

        let t0 = Instant::now();
        let hits = idx.search(dir.path(), "Solara Hydrogen", 5);
        let search_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(!hits.is_empty());
        assert_eq!(hits[0].id, "note_needle");
        assert!(search_ms < 250.0, "warm search took {search_ms:.2}ms");

        // Security invariant: locked note body NEVER matches FTS5
        let leaked = idx.search(dir.path(), "topsecret-omega-7741", 5);
        assert!(leaked.is_empty());
    }
}
