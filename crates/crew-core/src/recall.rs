//! Finding saved knowledge by words and, with the on-device search model, by meaning. The caller
//! has already dropped everything this reader may not use, so nothing else is ever ranked. What the
//! company's own website says comes first.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use workspace_core::embed::{self, Model};

use crate::entry::clip;
use crate::{Config, Ctx, Entry, Module, Result, brain};

/// The same nearness note search asks of a passage.
const NEAR: f32 = 0.35;
/// Items indexed in one tick, so that the index never holds other work up.
const STEP: i64 = 16;

pub static MODULE: Module = Module {
    name: "recall",
    migrations: &[(
        "knowledge_vectors",
        "CREATE TABLE knowledge_vectors (entry TEXT PRIMARY KEY REFERENCES entries(id) ON DELETE CASCADE, \
         version INTEGER NOT NULL, width INTEGER NOT NULL, data BLOB NOT NULL);",
    )],
    tick: Some(tick),
    ..Module::NONE
};

pub fn model(config: &Config) -> Option<Arc<Model>> {
    config.meaning.and_then(|installed| installed())
}

/// Indexes a few items that are new or have changed.
fn tick(db: &Connection, config: &Arc<Config>, _: i64) -> Result<()> {
    let Some(model) = model(config) else { return Ok(()) };
    let due = db
        .prepare_cached(
            "SELECT e.id,e.version,json_extract(e.data,'$.title'),json_extract(e.data,'$.text') FROM entries e \
             LEFT JOIN knowledge_vectors v ON v.entry=e.id \
             WHERE e.kind='knowledge' AND (v.entry IS NULL OR v.version!=e.version OR v.width!=?1) LIMIT ?2",
        )?
        .query_map(params![model.width() as i64, STEP], |r| {
            let words = |at| r.get::<_, Option<String>>(at).map(Option::unwrap_or_default);
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, words(2)?, words(3)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, version, title, text) in due {
        // A part without a single known word keeps its place as zeros, so that parts stay numbered.
        let data: Vec<u8> = embed::passages(&title, &text)
            .iter()
            .flat_map(|part| model.encode(part).unwrap_or_else(|| vec![0; model.width()]))
            .map(|value| value as u8)
            .collect();
        db.prepare_cached("INSERT OR REPLACE INTO knowledge_vectors VALUES(?,?,?,?)")?.execute(params![
            id, version, model.width() as i64, data
        ])?;
    }
    Ok(())
}

/// How near the nearest part of an item is, and which part that is.
fn nearest(ctx: &Ctx, item: &Entry, wanted: &[i8]) -> Result<Option<(f32, usize)>> {
    let stored: Option<Vec<u8>> = ctx
        .db
        .prepare_cached("SELECT data FROM knowledge_vectors WHERE entry=? AND version=?")?
        .query_row(params![item.id, item.version], |r| r.get(0))
        .optional()?;
    let Some(stored) = stored else { return Ok(None) };
    let parts = stored.chunks_exact(wanted.len()).enumerate().map(|(at, part)| {
        let part: Vec<i8> = part.iter().map(|value| *value as i8).collect();
        (embed::similarity(wanted, &part), at)
    });
    Ok(parts.max_by(|a, b| a.0.total_cmp(&b.0)).filter(|(near, _)| *near >= NEAR))
}

fn host(address: &str) -> Option<String> {
    let full = if address.contains("://") { address.to_string() } else { format!("https://{address}") };
    let url = url::Url::parse(&full).ok()?;
    url.host_str().map(|host| host.trim_start_matches("www.").to_lowercase())
}

fn company(ctx: &Ctx) -> Result<Option<String>> {
    let address: Option<String> = ctx.db.query_row(
        "SELECT json_extract(options,'$.website') FROM workspaces WHERE id=?",
        [&ctx.wid],
        |r| r.get(0),
    )?;
    Ok(address.as_deref().and_then(host))
}

/// The excerpt of the part of a text that a meaning search found.
fn part(item: &Entry, at: usize) -> String {
    let parts = embed::passages("", item.text("text"));
    clip(parts.get(at).map_or("", |part| part.trim_start_matches(". ")), 1200)
}

struct Candidate<'a> {
    item: &'a Entry,
    hit: Option<Value>,
    words: usize,
    fused: f64,
    near: Option<(f32, usize)>,
}

/// `allowed` holds only what this reader may use.
pub fn rank(ctx: &Ctx, allowed: &[Entry], query: &str, limit: usize) -> Result<Vec<Value>> {
    let mut found: HashMap<&str, Candidate> =
        allowed.iter().map(|item| {
            (item.id.as_str(), Candidate { item, hit: None, words: 0, fused: 0.0, near: None })
        }).collect();
    let by_words = brain::passages(allowed, query, usize::MAX);
    for (rank, (score, hit)) in by_words.into_iter().enumerate() {
        if let Some(candidate) = hit["id"].as_str().and_then(|id| found.get_mut(id)) {
            (candidate.words, candidate.fused) = (score, 1.0 / (61 + rank) as f64);
            candidate.hit = Some(hit);
        }
    }
    if let Some(wanted) = model(ctx.config).and_then(|model| model.encode(query)) {
        let mut near = Vec::new();
        for item in allowed {
            if let Some(best) = nearest(ctx, item, &wanted)? {
                near.push((best, item.id.as_str()));
            }
        }
        near.sort_by(|a, b| b.0.0.total_cmp(&a.0.0));
        for (rank, (best, id)) in near.into_iter().enumerate() {
            if let Some(candidate) = found.get_mut(id) {
                candidate.fused += 1.0 / (61 + rank) as f64;
                candidate.near = Some(best);
            }
        }
    }
    let mut found: Vec<Candidate> = found.into_values().filter(|c| c.hit.is_some() || c.near.is_some()).collect();
    let most = found.iter().map(|c| c.words).max().unwrap_or(0);
    let company = company(ctx)?;
    let mut ranked = Vec::with_capacity(found.len());
    for candidate in found.drain(..) {
        let source = ctx.get(candidate.item.text("source"), "source")?;
        let ours = company.is_some() && source.text("type") == "Webpage" && host(source.text("url")) == company;
        // A page that only brushes the question does not outrank a real answer.
        let first = ours && (candidate.near.is_some() || (candidate.words > 0 && candidate.words * 2 >= most));
        ranked.push((first, ours, candidate));
    }
    ranked.sort_by(|a, b| {
        let key = |r: &(bool, bool, Candidate)| (r.0, r.2.fused, Reverse(r.2.item.updated));
        let (a, b) = (key(a), key(b));
        b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2))
    });
    let mut hits = Vec::new();
    for (_, ours, candidate) in ranked.into_iter().take(limit) {
        let item = candidate.item;
        let mut hit = match candidate.hit {
            // Words matched: keep the sentences that hold them.
            Some(hit) => hit,
            None => serde_json::json!({"id": item.id, "version": item.version, "source": item.text("source"),
                "title": item.text("title"), "excerpt": part(item, candidate.near.map_or(0, |near| near.1))}),
        };
        if ours {
            hit["from"] = "your website".into();
        }
        if item.text("area") == "People"
            && item.has("handledBy")
            && let Ok(agent) = ctx.get(item.text("handledBy"), "agent")
        {
            hit["handledBy"] = agent.text("name").into();
        }
        hits.push(hit);
    }
    Ok(hits)
}

/// The line a model reads above a found passage.
pub fn heading(number: usize, hit: &Value) -> String {
    let mut line = format!("[{number}] {}", hit["title"].as_str().unwrap_or(""));
    if let Some(from) = hit["from"].as_str() {
        line.push_str(&format!(" (from {from})"));
    }
    if let Some(agent) = hit["handledBy"].as_str() {
        line.push_str(&format!("\n{agent} handles contact with this person."));
    }
    line
}
