//! Finding saved knowledge by words and, with the on-device search model, by meaning. The caller
//! has already dropped everything this reader may not use, so nothing else is ever ranked. What the
//! company's own website says comes first.

use std::cmp::Reverse;
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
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

/// One thing that can be found, from any store. The caller leaves out what the reader may not use.
pub struct Document {
    pub store: &'static str,
    pub id: String,
    pub version: i64,
    pub title: String,
    /// Other words that name it. A match here counts double, like one in the title.
    pub labels: String,
    pub text: String,
    pub date: i64,
    /// `workspace`, `private:<address>`, `room:<id>` or `agent:<id>`.
    pub readers: String,
    /// Said on the company's own website.
    pub website: bool,
    /// The vectors of the parts of this version, as [`tick`] stores them.
    pub vectors: Option<Vec<u8>>,
}

/// How near the nearest part of a document is, and which part that is.
fn nearest(document: &Document, wanted: &[i8]) -> Option<(f32, usize)> {
    let stored = document.vectors.as_deref()?;
    let parts = stored.chunks_exact(wanted.len()).enumerate().map(|(at, part)| {
        let part: Vec<i8> = part.iter().map(|value| *value as i8).collect();
        (embed::similarity(wanted, &part), at)
    });
    parts.max_by(|a, b| a.0.total_cmp(&b.0)).filter(|(near, _)| *near >= NEAR)
}

/// The excerpt of the part of a text that a meaning search found.
fn part(text: &str, at: usize) -> String {
    let parts = embed::passages("", text);
    clip(parts.get(at).map_or("", |part| part.trim_start_matches(". ")), 1200)
}

struct Candidate<'a> {
    document: &'a Document,
    excerpt: Option<String>,
    words: usize,
    fused: f64,
    near: bool,
}

/// Joins the ranking by words and the ranking by meaning.
pub fn rank(documents: &[Document], model: Option<&Model>, query: &str, limit: usize) -> Vec<Value> {
    let terms = brain::words(query);
    let mut found: Vec<Candidate> = documents
        .iter()
        .map(|document| Candidate { document, excerpt: None, words: 0, fused: 0.0, near: false })
        .collect();
    let mut by_words = Vec::new();
    for (at, document) in documents.iter().enumerate() {
        let heading = format!("{} {}", document.title, document.labels);
        if let Some((score, excerpt)) = brain::scored(&terms, &heading, &document.text) {
            (found[at].words, found[at].excerpt) = (score, Some(excerpt));
            by_words.push((score, document.date, at));
        }
    }
    by_words.sort_by_key(|(score, date, _)| Reverse((*score, *date)));
    for (rank, (_, _, at)) in by_words.into_iter().enumerate() {
        found[at].fused = 1.0 / (61 + rank) as f64;
    }
    if let Some(wanted) = model.and_then(|model| model.encode(query)) {
        let near = documents.iter().enumerate().filter_map(|(at, d)| Some((nearest(d, &wanted)?, at)));
        let mut near: Vec<_> = near.collect();
        near.sort_by(|a, b| b.0.0.total_cmp(&a.0.0));
        for (rank, ((_, piece), at)) in near.into_iter().enumerate() {
            let candidate = &mut found[at];
            candidate.fused += 1.0 / (61 + rank) as f64;
            candidate.near = true;
            candidate.excerpt.get_or_insert_with(|| part(&candidate.document.text, piece));
        }
    }
    found.retain(|c| c.excerpt.is_some());
    let most = found.iter().map(|c| c.words).max().unwrap_or(0);
    // A page that only brushes the question does not outrank a real answer.
    let first = |c: &Candidate| c.document.website && (c.near || (c.words > 0 && c.words * 2 >= most));
    found.sort_by(|a, b| {
        first(b).cmp(&first(a)).then(b.fused.total_cmp(&a.fused)).then(b.document.date.cmp(&a.document.date))
    });
    let hits = found.into_iter().take(limit).map(|candidate| {
        let d = candidate.document;
        let mut hit = json!({"store": d.store, "id": d.id, "version": d.version, "title": d.title,
            "excerpt": candidate.excerpt, "date": d.date, "readers": d.readers});
        if d.website {
            hit["from"] = "your website".into();
        }
        hit
    });
    hits.collect()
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

/// Ranks saved knowledge this reader may use.
pub fn search(ctx: &Ctx, allowed: &[Entry], query: &str, limit: usize) -> Result<Vec<Value>> {
    let model = model(ctx.config);
    let company = company(ctx)?;
    let mut documents = Vec::with_capacity(allowed.len());
    for item in allowed {
        let source = ctx.get(item.text("source"), "source")?;
        let vectors = match model {
            Some(_) => ctx
                .db
                .prepare_cached("SELECT data FROM knowledge_vectors WHERE entry=? AND version=?")?
                .query_row(params![item.id, item.version], |r| r.get(0))
                .optional()?,
            None => None,
        };
        let readers = match () {
            () if item.has("agent") => format!("agent:{}", item.text("agent")),
            () if item.has("room") => format!("room:{}", item.text("room")),
            () if item.scope == "private" => format!("private:{}", item.owner),
            () => "workspace".into(),
        };
        documents.push(Document {
            store: "knowledge",
            id: item.id.clone(),
            version: item.version,
            title: item.text("title").into(),
            labels: ["description", "area", "slot"].map(|key| item.text(key)).join(" "),
            text: item.text("text").into(),
            date: item.updated,
            readers,
            website: company.is_some() && source.text("type") == "Webpage" && host(source.text("url")) == company,
            vectors,
        });
    }
    let mut hits = rank(&documents, model.as_deref(), query, limit);
    for hit in &mut hits {
        let Some(item) = allowed.iter().find(|item| hit["id"] == item.id.as_str()) else { continue };
        hit["source"] = item.text("source").into();
        if item.text("area") == "People"
            && item.has("handledBy")
            && let Ok(agent) = ctx.get(item.text("handledBy"), "agent")
        {
            hit["handledBy"] = agent.text("name").into();
        }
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
