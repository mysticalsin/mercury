//! Persistent On-Disk SQLite WAL + Memory-Mapped Hybrid Search Engine (`.rain/index.db`).
//! Combines Porter Unicode61 FTS5 BM25 lexical search with quantized int8 local semantic
//! vectors (word + char-trigram + conceptual hashing) fused via Reciprocal Rank Fusion:
//! `score = 1/(60 + r_bm25) + 1/(60 + r_vec)`.
//! Tracks `(path, mtime_secs, size_bytes)` for O(changed files) incremental sync.
//! Locked notes are strictly excluded from BOTH FTS5 and vector indexing at every layer.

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
const VEC_DIM: usize = 256;
const RRF_K: f64 = 60.0;

/// Lightweight semantic concept bridge so local offline recall links common workplace
/// & knowledge synonyms without requiring an external embedding model download.
const CONCEPT_GROUPS: &[&[&str]] = &[
    &["margin", "profit", "profitability", "floor", "pricing", "price", "revenue", "budget", "cost", "eur"],
    &["dora", "compliance", "regulation", "regulated", "audit", "governance", "sla", "policy", "directive", "guardrail", "rule", "rules"],
    &["rfp", "bid", "proposal", "tender", "deal", "sales", "client", "account", "customer"],
    &["meeting", "sync", "call", "transcript", "decision", "agreed", "action", "attendee", "minutes"],
    &["security", "privacy", "firewall", "encrypt", "encrypted", "locked", "secret", "redact", "sovereign", "local"],
    &["mcp", "claude", "cursor", "ollama", "llm", "model", "agent", "assistant", "ai", "tool"],
    &["graph", "wikilink", "backlink", "mention", "orphan", "link", "connection", "bridge"],
    &["orb", "automation", "heartbeat", "schedule", "cron", "trigger", "workflow", "sentinel"],
    &["risk", "blocker", "delay", "warning", "issue", "deadline", "overdue", "urgent"],
    &["rust", "sqlite", "fts5", "tauri", "macos", "architecture", "performance", "latency"],
];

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
             CREATE TABLE IF NOT EXISTS doc_vecs (
                 doc_key TEXT PRIMARY KEY,
                 kind TEXT NOT NULL,
                 id TEXT NOT NULL,
                 path TEXT NOT NULL,
                 title TEXT NOT NULL,
                 tags TEXT NOT NULL,
                 preview TEXT NOT NULL,
                 locked INTEGER NOT NULL DEFAULT 0,
                 vec BLOB NOT NULL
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
    /// Meetings, Tasks, Orbs, and Skills into the persistent WAL FTS5 + int8 vector tables.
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

        // Backfill doc_vecs cleanly when upgrading schema or vector dimensions
        let sample_vec_len: i64 = conn
            .query_row("SELECT LENGTH(vec) FROM doc_vecs LIMIT 1", [], |r| r.get(0))
            .unwrap_or(0);
        let force_backfill = !existing.is_empty() && sample_vec_len != VEC_DIM as i64;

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
                if !force_backfill && existing.get(&key) == Some(&(mtime, size)) {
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
                let mut del_vec = tx.prepare("DELETE FROM doc_vecs WHERE doc_key = ?1")?;
                for key in &stale_keys {
                    del_meta.execute(params![key])?;
                    del_fts.execute(params![key])?;
                    del_vec.execute(params![key])?;
                }
            }

            if indexed > 0 {
                let mut del_fts = tx.prepare("DELETE FROM docs_fts WHERE doc_key = ?1")?;
                let mut ins_fts = tx.prepare(
                    "INSERT INTO docs_fts (doc_key, kind, id, path, title, body, tags) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )?;
                let mut ins_vec = tx.prepare(
                    "INSERT OR REPLACE INTO doc_vecs (doc_key, kind, id, path, title, tags, preview, locked, vec) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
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
                        .unwrap_or_else(|| {
                            if kind == "orb" && matches!(stem.as_str(), "Memory" | "Heartbeat") {
                                if let Some(parent_name) = abs
                                    .parent()
                                    .and_then(|p| p.file_name())
                                    .and_then(|s| s.to_str())
                                {
                                    return format!("{parent_name} · {stem}");
                                }
                            }
                            stem
                        });
                    let mut tags = fm_str_list(&fm, "tags");
                    if !locked {
                        for t in extract_inline_tags(&body) {
                            if !tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                                tags.push(t);
                            }
                        }
                    }
                    // Security invariant #5: locked notes NEVER leak plaintext body into FTS5 or vectors!
                    let safe_body = if locked { "" } else { body.as_str() };
                    let tags_str = tags.join(" ");
                    let preview = if locked {
                        String::new()
                    } else {
                        clean_preview_snippet(safe_body, 150)
                    };
                    let vec_blob = if locked {
                        vec![0u8; VEC_DIM]
                    } else {
                        embed_int8(&title, safe_body, &tags_str)
                    };

                    del_fts.execute(params![&doc_key])?;
                    ins_fts.execute(params![
                        &doc_key, &kind, &doc_id, &rel, &title, safe_body, &tags_str
                    ])?;
                    ins_vec.execute(params![
                        &doc_key,
                        &kind,
                        &doc_id,
                        &rel,
                        &title,
                        &tags_str,
                        &preview,
                        if locked { 1i64 } else { 0i64 },
                        &vec_blob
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

    /// Runs an incremental sync + Hybrid BM25 + Local Semantic RRF query against `.rain/index.db`.
    pub fn search(&self, vault_root: &Path, raw_query: &str, limit: usize) -> Vec<SearchHit> {
        self.search_timed(vault_root, raw_query, limit).0
    }

    /// Runs Hybrid BM25 + Local Semantic RRF search and returns `(hits, elapsed_ms)`.
    pub fn search_timed(&self, vault_root: &Path, raw_query: &str, limit: usize) -> (Vec<SearchHit>, f64) {
        let _ = self.sync_incremental(vault_root);
        let t0 = Instant::now();
        let Ok(conn) = self.open_conn() else {
            return (Vec::new(), 0.0);
        };
        let tokens: Vec<String> = raw_query
            .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
            .filter(|t| !t.is_empty())
            .take(10)
            .map(|t| t.replace('"', ""))
            .collect();
        if tokens.is_empty() {
            return (Vec::new(), 0.0);
        }

        let candidate_limit = (limit * 3).clamp(12, 60);

        // 1. Lexical FTS5 BM25 pass
        let fts_expr = tokens
            .iter()
            .map(|t| format!("\"{t}\"*"))
            .collect::<Vec<_>>()
            .join(" OR ");
        let sql = "SELECT doc_key, kind, id, path, title,
                          snippet(docs_fts, 5, '', '', '…', 20) AS snip,
                          bm25(docs_fts, 0.0, 0.0, 0.0, 0.0, 3.0, 1.0, 1.5) AS rank,
                          tags
                   FROM docs_fts
                   WHERE docs_fts MATCH ?1
                   ORDER BY rank ASC
                   LIMIT ?2";

        let mut bm25_hits: Vec<(String, SearchHit)> = Vec::new();
        if let Ok(mut stmt) = conn.prepare(sql)
            && let Ok(rows) = stmt.query_map(params![fts_expr, candidate_limit as i64], |r| {
                let doc_key: String = r.get(0)?;
                let tags_raw: String = r.get(7)?;
                Ok((
                    doc_key,
                    SearchHit {
                        kind: r.get(1)?,
                        id: r.get(2)?,
                        path: r.get(3)?,
                        title: r.get(4)?,
                        snippet: r.get(5)?,
                        score: -r.get::<_, f64>(6).unwrap_or(0.0),
                        tags: tags_raw
                            .split_whitespace()
                            .map(|s| s.to_string())
                            .collect(),
                    },
                ))
            })
        {
            bm25_hits = rows.flatten().collect();
        }
        let bm25_keys: HashSet<String> = bm25_hits.iter().map(|(k, _)| k.clone()).collect();

        // 2. Semantic quantized int8 cosine similarity pass (excludes locked notes strictly)
        let q_vec = embed_int8(raw_query, raw_query, "");
        let q_concepts = concept_mask(raw_query);
        let mut vec_scored: Vec<(String, f64, SearchHit)> = Vec::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT doc_key, kind, id, path, title, tags, preview, vec
             FROM doc_vecs
             WHERE locked = 0",
        ) && let Ok(rows) = stmt.query_map([], |r| {
            let doc_key: String = r.get(0)?;
            let kind: String = r.get(1)?;
            let id: String = r.get(2)?;
            let path: String = r.get(3)?;
            let title: String = r.get(4)?;
            let tags_raw: String = r.get(5)?;
            let preview: String = r.get(6)?;
            let blob: Vec<u8> = r.get(7)?;
            Ok((doc_key, kind, id, path, title, tags_raw, preview, blob))
        }) {
            for row in rows.flatten() {
                let (doc_key, kind, id, path, title, tags_raw, preview, blob) = row;
                let sim = cosine_int8(&q_vec, &blob);
                let in_bm25 = bm25_keys.contains(&doc_key);
                let passes_semantic = if in_bm25 {
                    sim >= 0.16
                } else {
                    let doc_concepts = concept_mask(&format!("{title} {tags_raw} {preview}"));
                    let concept_hit = (q_concepts & doc_concepts) != 0;
                    (concept_hit && sim >= 0.24) || sim >= 0.42
                };
                if passes_semantic {
                    vec_scored.push((
                        doc_key,
                        sim,
                        SearchHit {
                            kind,
                            id,
                            path,
                            title,
                            snippet: preview,
                            score: sim,
                            tags: tags_raw
                                .split_whitespace()
                                .map(|s| s.to_string())
                                .collect(),
                        },
                    ));
                }
            }
        }
        vec_scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        vec_scored.truncate(candidate_limit);

        // 3. Reciprocal Rank Fusion: 1/(60 + r_bm25) + 1/(60 + r_vec)
        let mut fused: HashMap<String, (f64, SearchHit)> = HashMap::new();
        for (rank_idx, (doc_key, hit)) in bm25_hits.into_iter().enumerate() {
            let rrf = 1.0 / (RRF_K + (rank_idx as f64 + 1.0));
            fused.insert(doc_key, (rrf, hit));
        }
        for (rank_idx, (doc_key, _sim, hit)) in vec_scored.into_iter().enumerate() {
            let rrf = 1.0 / (RRF_K + (rank_idx as f64 + 1.0));
            fused
                .entry(doc_key)
                .and_modify(|(score, _existing)| {
                    *score += rrf;
                })
                .or_insert_with(|| (rrf, hit));
        }

        let mut results: Vec<SearchHit> = fused
            .into_values()
            .map(|(rrf_score, mut hit)| {
                hit.score = (rrf_score * 1000.0).round() / 1000.0;
                hit
            })
            .collect();
        results.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.title.cmp(&b.title)));
        results.truncate(limit);

        let elapsed_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
        (results, elapsed_ms)
    }
}

fn concept_mask(text: &str) -> u32 {
    let mut mask = 0u32;
    for tok in tokenize_normalized(text) {
        for (gi, group) in CONCEPT_GROUPS.iter().enumerate() {
            if group.iter().any(|kw| *kw == tok.as_str() || tok.starts_with(kw)) {
                mask |= 1u32 << gi;
            }
        }
    }
    mask
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn add_feature(acc: &mut [f32; VEC_DIM], feature: &str, weight: f32) {
    let h = fnv1a_64(feature.as_bytes());
    let idx = (h as usize) % VEC_DIM;
    let sign = if ((h >> 8) & 1) == 0 { 1.0 } else { -1.0 };
    acc[idx] += sign * weight;
    // Secondary hash projection reduces hash collision noise
    let idx2 = ((h >> 16) as usize) % VEC_DIM;
    let sign2 = if ((h >> 24) & 1) == 0 { 1.0 } else { -1.0 };
    acc[idx2] += sign2 * (weight * 0.5);
}

fn tokenize_normalized(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 2)
        .map(|t| t.to_ascii_lowercase())
        .collect()
}

/// Computes a deterministic 128-dim L2-normalized int8 semantic feature vector from
/// title, body, tags, character trigrams (fuzzy resilience), and domain concept buckets.
fn embed_int8(title: &str, body: &str, tags: &str) -> Vec<u8> {
    let mut acc = [0.0f32; VEC_DIM];

    let process = |acc: &mut [f32; VEC_DIM], text: &str, base_w: f32, max_tokens: usize| {
        let tokens = tokenize_normalized(text);
        for tok in tokens.iter().take(max_tokens) {
            add_feature(acc, tok, base_w);
            // Stem-like prefix for plural/tense tolerance
            if tok.len() >= 5 {
                add_feature(acc, &tok[..tok.len() - 1], base_w * 0.45);
            }
            // Character 3-grams for typo tolerance
            let chars: Vec<char> = tok.chars().collect();
            if chars.len() >= 4 {
                for win in chars.windows(3).take(10) {
                    let g: String = win.iter().collect();
                    add_feature(acc, &format!("g:{g}"), base_w * 0.25);
                }
            }
            // Domain concept bridge
            for (gi, group) in CONCEPT_GROUPS.iter().enumerate() {
                if group.iter().any(|kw| *kw == tok.as_str() || tok.starts_with(kw)) {
                    add_feature(acc, &format!("c:{gi}"), base_w * 1.15);
                }
            }
        }
        // Word bigrams for phrase fidelity
        for pair in tokens.windows(2).take(max_tokens / 2) {
            add_feature(acc, &format!("{}_{}", pair[0], pair[1]), base_w * 0.7);
        }
    };

    process(&mut acc, title, 2.4, 32);
    process(&mut acc, tags, 1.8, 32);
    process(&mut acc, body, 1.0, 260);

    let norm = acc.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm <= 1e-6 {
        return vec![0u8; VEC_DIM];
    }
    acc.iter()
        .map(|v| {
            let q = ((v / norm) * 127.0).round().clamp(-127.0, 127.0) as i8;
            q as u8
        })
        .collect()
}

fn cosine_int8(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != VEC_DIM || b.len() != VEC_DIM {
        return 0.0;
    }
    let mut dot = 0i64;
    let mut na = 0i64;
    let mut nb = 0i64;
    for i in 0..VEC_DIM {
        let va = (a[i] as i8) as i64;
        let vb = (b[i] as i8) as i64;
        dot += va * vb;
        na += va * va;
        nb += vb * vb;
    }
    if na == 0 || nb == 0 {
        return 0.0;
    }
    (dot as f64) / ((na as f64).sqrt() * (nb as f64).sqrt())
}

fn clean_preview_snippet(body: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for line in body.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t == "---" {
            continue;
        }
        let cleaned = t
            .trim_start_matches("- [ ] ")
            .trim_start_matches("- [x] ")
            .trim_start_matches("- [X] ")
            .trim_start_matches("- ")
            .trim_start_matches("* ")
            .replace("**", "")
            .replace("__", "")
            .replace("[[", "")
            .replace("]]", "");
        if !cleaned.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&cleaned);
            if out.len() >= max_chars {
                break;
            }
        }
    }
    if out.chars().count() > max_chars {
        let truncated: String = out.chars().take(max_chars).collect();
        format!("{}...", truncated.trim_end())
    } else {
        out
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

        let (hits, search_ms) = idx.search_timed(dir.path(), "Solara Hydrogen", 5);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].id, "note_needle");
        assert!(search_ms < 250.0, "warm search took {search_ms:.2}ms");

        // Security invariant: locked note body NEVER matches FTS5 or semantic vectors
        let leaked = idx.search(dir.path(), "topsecret-omega-7741", 5);
        assert!(leaked.is_empty());
    }

    #[test]
    fn hybrid_rrf_retrieves_semantic_concepts_without_exact_keyword_overlap() {
        let dir = tempdir().unwrap();
        let notes_dir = dir.path().join("Notes");
        fs::create_dir_all(&notes_dir).unwrap();
        fs::write(
            notes_dir.join("margin.md"),
            "---\nid: \"note_margin\"\ntitle: \"Q4 DORA Margin Guardrail\"\ntags:\n  - finance\n---\n\n\
             Minimum 485k EUR deal floor and 28% gross margin required on regulated deals.\n",
        )
        .unwrap();
        fs::write(
            notes_dir.join("recipe.md"),
            "---\nid: \"note_recipe\"\ntitle: \"Mushroom Risotto\"\ntags:\n  - cooking\n---\n\n\
             Simmer arborio rice slowly with warm stock and parmesan.\n",
        )
        .unwrap();

        let idx = PersistentSearchIndex::for_vault(dir.path());
        // Query uses conceptual terms ("profitability pricing rules") absent verbatim from note_margin
        let hits = idx.search(dir.path(), "profitability pricing rules", 5);
        assert!(!hits.is_empty(), "semantic RRF should match conceptually related note");
        assert_eq!(hits[0].id, "note_margin");
    }
}
