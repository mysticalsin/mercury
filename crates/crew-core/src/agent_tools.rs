//! What every agent can do in its own workspace: look things up, and propose a page, draft, memory,
//! note or task. Each tool follows the ability a person can switch off for the agent.

use std::cell::{Ref, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use agent_engine::Risk;
use serde_json::{Map, Value, json};
use workspace_core::{ContextPackRequest, NoteEdit, ReflectRequest, RepoSnapshot, TaskEdit, WorkspaceVault, inspect_repo};

use crate::entry::clip;
use crate::module::{Module, Tool, ToolContext, ToolOutput};
use crate::store::{Config, Store, is_vault};
use crate::retrieval::{self, Weights};
use crate::{Ctx, Entry, Error, Result, brain, documents, history, jobs, library, others, readers, recall, valid};

mod meeting_tools;

pub static MODULE: Module = Module { name: "agent_tools", tools: Some(tools), ..Module::NONE };

/// Characters of a document in one result.
const PART: usize = 10_000;

fn schema(fields: &[(&str, &str, bool)]) -> Value {
    let property = |(name, about, _): &(&str, &str, bool)| {
        let kind = if *name == "start" { "integer" } else { "string" };
        (name.to_string(), json!({"type": kind, "description": about}))
    };
    let properties: serde_json::Map<String, Value> = fields.iter().map(property).collect();
    let required: Vec<&str> = fields.iter().filter(|field| field.2).map(|field| field.0).collect();
    json!({"type": "object", "properties": properties, "required": required})
}

fn text(input: &Value, key: &str) -> Result<String> {
    let value = input[key].as_str().map(str::trim).unwrap_or("");
    valid(!value.is_empty(), &format!("{key} must be a text and not empty."))?;
    Ok(value.into())
}

fn said(text: impl Into<String>) -> ToolOutput {
    ToolOutput { text: text.into(), ..ToolOutput::default() }
}

fn part(body: &str, input: &Value) -> Result<String> {
    let length = body.chars().count();
    // Models also send numbers as text.
    let start = match &input["start"] {
        Value::Null => Some(0),
        Value::String(text) => text.trim().parse().ok(),
        value => value.as_u64().and_then(|n| usize::try_from(n).ok()),
    };
    let start = start.filter(|start| *start == 0 || *start < length);
    let start = start.ok_or_else(|| Error::new(422, format!("start must be a number below {length}.")))?;
    let shown: String = body.chars().skip(start).take(PART).collect();
    let end = (start + PART).min(length);
    let more = format!("\n\n[{end} of {length} characters. Continue with start {end}.]");
    Ok(if end < length { shown + &more } else { shown })
}

fn tools(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<Vec<Tool>> {
    let can = |ability: &str| agent.contains("tools", ability);
    let mut found = Vec::new();
    if can("Brain") {
        found.push(Tool::new(
            "search_brain",
            "Search the Brain",
            Risk::Read,
            "Search the approved knowledge of this workspace. Cite results by their number.",
            schema(&[("query", "Words to look for", true)]),
            search_brain,
        ));
        found.push(Tool::new(
            "recall_context",
            "Recall context",
            Risk::Read,
            "Recall a ranked Hindsight context pack from authorized Brain memory, notes, and repositories with entities, mental models, contradictions, and citations.",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Question, entity, or topic to recall"},
                    "tokenBudget": {"type": "integer", "description": "Token budget between 256 and 16000 (default 2400)"},
                    "domain": {"type": "string", "description": "Optional domain filter such as engineering, finance, or product"},
                    "maxItems": {"type": "integer", "description": "Maximum evidence items between 1 and 40 (default 12)"},
                    "includeGraph": {"type": "boolean", "description": "Whether to include 1-2 hop graph expansion (default true)"},
                    "format": {"type": "string", "description": "Output format: markdown or xml (default markdown)"}
                },
                "required": ["query"]
            }),
            recall_context,
        ));
        found.push(Tool::new(
            "reflect_context",
            "Reflect on context",
            Risk::Read,
            "Synthesize a grounded Hindsight brief on a topic from authorized Brain memory, notes, decisions, open risks, and contradictions with citations.",
            json!({
                "type": "object",
                "properties": {
                    "topic": {"type": "string", "description": "Topic, entity, or decision area to reflect on"},
                    "tokenBudget": {"type": "integer", "description": "Token budget between 256 and 16000 (default 2400)"},
                    "domain": {"type": "string", "description": "Optional domain filter such as engineering, finance, or product"},
                    "format": {"type": "string", "description": "Output format: markdown or xml (default markdown)"}
                },
                "required": ["topic"]
            }),
            reflect_context,
        ));
    }
    if can("Attachments") {
        found.push(Tool::new(
            "list_files",
            "List files",
            Risk::Read,
            "List the newest files and pages you may read, with their ids.",
            schema(&[("query", "Only names that contain this", false)]),
            list_files,
        ));
        found.push(Tool::new(
            "read_file",
            "Read a file",
            Risk::Read,
            "Read the text of one file or page.",
            schema(&[("id", "Id from list_files", true), ("start", "Character to start from", false)]),
            read_file,
        ));
    }
    if can("Artifacts") {
        let about = "Save a new page in Markdown for the person. For a presentation that plays in Mercury, start \
            the text with #!slides (or #!play to play by itself) and put --- on its own line between slides.";
        found.push(save("save_page", "Save a page", about, "Pages"));
        found.push(documents::make::tool());
    }
    if can("Drafts") {
        let about = "Save a draft of a text for the person to review. Nothing is sent. An email goes on a card with write_email.";
        found.push(save("save_draft", "Save a draft", about, "Drafts"));
    }
    if can("Memory") {
        let mut suggest = Tool::new(
            "remember",
            "Suggest a memory",
            Risk::Write,
            "Suggest one fact for the Brain. The person reviews it before anyone uses it.",
            schema(&[("title", "Short title", true), ("text", "The fact", true)]),
            remember,
        );
        // Only Mercury's own words come back.
        suggest.outside = false;
        found.push(suggest);
    }
    // Notes belong to the person at this computer. Rooms and other people's requests never see them.
    if let Some(vault) = retrieval::own_notes(ctx, job, agent) {
        found.extend(notes(&vault.for_assistants(), can("Brain"), can("Artifacts")));
    }
    Ok(found)
}

/// What a search of the person's own files adds to a result, one block for each passage.
fn own_lines(hits: &[retrieval::Hit]) -> Vec<String> {
    let at = |hit: &retrieval::Hit| hit.minute.as_ref().map(|minute| format!(" · at {minute}")).unwrap_or_default();
    hits.iter().map(|hit| format!("{} · {} · {}{}\n{}", hit.store, hit.id, hit.title, at(hit), hit.passage)).collect()
}

/// Records of the Brain as a model reads them, each kept on the run as a citation. What a run has
/// read decides who may get its answer later, so no record reaches a model another way.
fn cited(job: &mut Entry, found: Vec<Value>) -> Vec<String> {
    let line = |mut hit: Value| {
        let excerpt = hit.as_object_mut().and_then(|h| h.shift_remove("excerpt")).unwrap_or_default();
        let known = job.items("citations").iter().position(|c| c["id"] == hit["id"]);
        let number = known.unwrap_or_else(|| {
            job.push("citations", hit.clone());
            job.items("citations").len() - 1
        });
        format!("{}\n{}", recall::heading(number + 1, &hit), excerpt.as_str().unwrap_or(""))
    };
    found.into_iter().map(line).collect()
}

fn record_brain_citations(job: &mut Entry, citations: &[Value]) {
    for cite in citations {
        if !job.items("citations").iter().any(|known| known["id"] == cite["id"]) {
            job.push("citations", cite.clone());
        }
    }
}

fn parse_usize_opt(input: &Value, keys: &[&str]) -> Option<usize> {
    for key in keys {
        match &input[*key] {
            Value::Null => continue,
            Value::String(s) => {
                if let Ok(n) = s.trim().parse::<usize>() {
                    return Some(n);
                }
            }
            v => {
                if let Some(n) = v.as_u64().and_then(|n| usize::try_from(n).ok()) {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn parse_bool_opt(input: &Value, keys: &[&str]) -> Option<bool> {
    for key in keys {
        match &input[*key] {
            Value::Null => continue,
            Value::Bool(b) => return Some(*b),
            Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" => return Some(true),
                "false" => return Some(false),
                _ => {}
            },
            _ => {}
        }
    }
    None
}

fn parse_opt_string(input: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(s) = input[*key].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            return Some(s.to_string());
        }
    }
    None
}

async fn context_vault_and_repos(ctx: &ToolContext) -> Result<(Option<WorkspaceVault>, Vec<PathBuf>)> {
    ctx.edit(|ctx, job, scope| {
        let may = scope.room.is_none() && scope.agent.contains("tools", "Brain");
        let vault = retrieval::own_notes(ctx, job, &scope.agent).filter(|_| may);
        let roots = if may
            && !job.has("folderEvent")
            && !guard::policy::on_server()
            && ctx.config.at_desk(&ctx.actor)
        {
            let policy = guard::policy::Policy::current(ctx.config.root().as_deref());
            ctx.config
                .folders
                .values()
                .filter(|root| policy.folder(root).is_ok())
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        Ok((vault, roots))
    })
    .await
}

async fn recall_context(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let query = text(&input, "query")?;
    let mut req = ContextPackRequest { query, ..ContextPackRequest::default() };
    if let Some(budget) = parse_usize_opt(&input, &["tokenBudget", "token_budget"]) {
        req.token_budget = budget;
    }
    if let Some(max_items) = parse_usize_opt(&input, &["maxItems", "max_items"]) {
        req.max_items = max_items;
    }
    if let Some(include_graph) = parse_bool_opt(&input, &["includeGraph", "include_graph"]) {
        req.include_graph = include_graph;
    }
    if let Some(domain) = parse_opt_string(&input, &["domain"]) {
        req.domain = Some(domain);
    }
    if let Some(format) = parse_opt_string(&input, &["format"]) {
        req.format = format;
    }
    let req = retrieval::clamp_pack_request(&req);

    let (vault, repo_roots) = context_vault_and_repos(&ctx).await?;
    let vault_pack = match vault {
        Some(vault) => {
            let mut req_for_vault = req.clone();
            // Request un-popped vault evidence so merge_context_pack can record provenance for every
            // vault note contributing to entities, models, or contradictions before trimming to budget.
            req_for_vault.token_budget = retrieval::MAX_CONTEXT_BUDGET;
            tokio::task::spawn_blocking(move || {
                let repos: Vec<RepoSnapshot> = repo_roots.iter().filter_map(|root| inspect_repo(root)).collect();
                vault.for_assistants().context_pack_with_repos(req_for_vault, &repos)
            })
            .await
            .map_err(|_| Error::new(500, "The context could not be recalled."))?
            .into()
        }
        None => None,
    };

    ctx.edit(move |ctx, job, scope| {
        let folders = !job.has("folderEvent");
        let packed =
            retrieval::merge_context_pack(ctx, &scope.agent.id, scope.room.as_ref(), vault_pack, &req, folders)?;
        readers::seen_items(ctx, job, &packed.brain_citations)?;
        record_brain_citations(job, &packed.brain_citations);
        readers::seen(ctx, job, "note", &packed.note_ids)?;
        if !packed.brain_citations.is_empty() {
            crate::command_safety::mark_tainted(job, "brain");
        }
        note_read(job, packed.note_ids);
        ctx.save(job)?;
        Ok(said(packed.pack.formatted_prompt))
    })
    .await
}

async fn reflect_context(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let topic = text(&input, "topic").or_else(|_| text(&input, "query"))?;
    let mut req = ReflectRequest { topic, ..ReflectRequest::default() };
    if let Some(budget) = parse_usize_opt(&input, &["tokenBudget", "token_budget"]) {
        req.token_budget = budget;
    }
    if let Some(domain) = parse_opt_string(&input, &["domain"]) {
        req.domain = Some(domain);
    }
    if let Some(format) = parse_opt_string(&input, &["format"]) {
        req.format = format;
    }
    let req = retrieval::clamp_reflect_request(&req);

    let (vault, repo_roots) = context_vault_and_repos(&ctx).await?;
    let vault_brief = match vault {
        Some(vault) => {
            let mut req_for_vault = req.clone();
            // Request un-popped vault citations so merge_reflect_brief captures full note provenance
            // before renumbering and budget trimming.
            req_for_vault.token_budget = retrieval::MAX_CONTEXT_BUDGET;
            tokio::task::spawn_blocking(move || {
                let repos: Vec<RepoSnapshot> = repo_roots.iter().filter_map(|root| inspect_repo(root)).collect();
                vault.for_assistants().reflect_context(req_for_vault, &repos)
            })
            .await
            .map_err(|_| Error::new(500, "The context could not be reflected."))?
            .into()
        }
        None => None,
    };

    ctx.edit(move |ctx, job, scope| {
        let folders = !job.has("folderEvent");
        let reflected =
            retrieval::merge_reflect_brief(ctx, &scope.agent.id, scope.room.as_ref(), vault_brief, &req, folders)?;
        readers::seen_items(ctx, job, &reflected.brain_citations)?;
        record_brain_citations(job, &reflected.brain_citations);
        readers::seen(ctx, job, "note", &reflected.note_ids)?;
        if !reflected.brain_citations.is_empty() {
            crate::command_safety::mark_tainted(job, "brain");
        }
        note_read(job, reflected.note_ids);
        ctx.save(job)?;
        Ok(said(reflected.brief.formatted_prompt))
    })
    .await
}

async fn search_brain(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let query = text(&input, "query")?;
    let (notes, mut seen, hindsight, hindsight_notes) = own_hits(&ctx, &query, 8).await?;
    ctx.edit(move |ctx, job, scope| {
        let folders = !job.has("folderEvent");
        let found = brain::search(ctx, &query, &scope.agent.id, scope.room.as_ref(), 8, folders)?;
        readers::seen_items(ctx, job, &found)?;
        if !found.is_empty() {
            crate::command_safety::mark_tainted(job, "brain");
        }
        let mut lines = cited(job, found);
        lines.extend(own_lines(&notes));
        if !lines.is_empty()
            && let Some(summary) = hindsight
        {
            lines.push(summary);
            for id in hindsight_notes {
                if !seen.contains(&id) {
                    seen.push(id);
                }
            }
        }
        readers::seen(ctx, job, "note", &seen)?;
        note_read(job, seen);
        // Saved here, so that two searches at once never use the same number.
        ctx.save(job)?;
        Ok(said(if lines.is_empty() { retrieval::NOT_FOUND.into() } else { lines.join("\n\n") }))
    })
    .await
}

/// The passages of the person's own files that this run may quote, the notes among them,
/// and an optional Hindsight entity/model summary with its backing note/meeting IDs.
async fn own_hits(
    ctx: &ToolContext,
    query: &str,
    limit: usize,
) -> Result<(Vec<retrieval::Hit>, Vec<String>, Option<String>, Vec<String>)> {
    let (vault, weights, model) = ctx
        .edit(|ctx, job, scope| {
            let may = scope.room.is_none() && scope.agent.contains("tools", "Brain");
            let vault = retrieval::own_notes(ctx, job, &scope.agent).filter(|_| may);
            Ok((vault, Weights::mine(ctx), recall::model(ctx.config)))
        })
        .await?;
    let Some(vault) = vault else { return Ok((Vec::new(), Vec::new(), None, Vec::new())) };
    let query = query.to_string();
    let found = tokio::task::spawn_blocking(move || {
        let hits = retrieval::rank(&retrieval::notes(&vault, &query), model.as_deref(), &query, weights, false, limit);
        let (hindsight, hindsight_notes) = retrieval::hindsight_summary(&vault, &query);
        (hits, hindsight, hindsight_notes)
    });
    let (hits, hindsight, hindsight_notes) = found.await.map_err(|_| Error::new(500, "The notes could not be read."))?;
    let seen = read_of(&hits);
    Ok((hits, seen, hindsight, hindsight_notes))
}

/// The notes and meetings among the passages, which a later lock closes to the run again.
fn read_of(hits: &[retrieval::Hit]) -> Vec<String> {
    hits.iter().filter(|hit| ["note", "meeting"].contains(&hit.store.as_str())).map(|hit| hit.id.clone()).collect()
}

/// `search_notes`: the person's files first, then what the Brain holds about the same words.
async fn search_notes(ctx: ToolContext, vault: WorkspaceVault, input: Value) -> Result<ToolOutput> {
    let query = text(&input, "query")?;
    // A first search may index the whole vault. Nobody else waits for it here.
    let (weights, model) = ctx.edit(|ctx, _, _| Ok((Weights::mine(ctx), recall::model(ctx.config)))).await?;
    let asked = query.clone();
    let files = tokio::task::spawn_blocking(move || {
        retrieval::rank(&retrieval::notes(&vault, &asked), model.as_deref(), &asked, weights, true, 12)
    });
    let files = files.await.map_err(|_| Error::new(500, "The notes could not be read."))?;
    ctx.edit(move |ctx, job, scope| {
        let mut lines = own_lines(&files);
        let folders = !job.has("folderEvent");
        let found = brain::search(ctx, &query, &scope.agent.id, scope.room.as_ref(), 6, folders)?;
        readers::seen_items(ctx, job, &found)?;
        lines.extend(cited(job, found));
        let seen = read_of(&files);
        readers::seen(ctx, job, "note", &seen)?;
        note_read(job, seen);
        ctx.save(job)?;
        Ok(said(if lines.is_empty() { "Nothing found.".into() } else { lines.join("\n\n") }))
    })
    .await
}

/// The same rule that later decides whether a result based on this file may be used again.
pub(crate) fn readable(ctx: &Ctx, file: &Entry, agent: &Entry, room: Option<&Entry>) -> Result<bool> {
    let used = serde_json::Map::from_iter([(file.id.clone(), Value::from(file.version))]);
    history::allowed(ctx, &used, agent, room)
}

async fn list_files(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let wanted = input["query"].as_str().unwrap_or("").trim().to_lowercase();
    ctx.edit(move |ctx, job, scope| {
        let mut files = ctx.all("artifact")?;
        files.sort_by_key(|file| std::cmp::Reverse(file.updated));
        let mut lines = Vec::new();
        for file in files.iter().filter(|file| file.text("name").to_lowercase().contains(&wanted)) {
            if lines.len() == 40 {
                lines.push("More files match. Use a longer query.".into());
                break;
            }
            if readable(ctx, file, &scope.agent, scope.room.as_ref())? {
                let mut line = format!("{} · {} · {}", file.id, file.text("name"), file.text("type"));
                // Somebody else's file name is their words too.
                if let Some(name) = others::writer(ctx, file, &job.owner)? {
                    line = format!("{line} · written by {name}");
                    readers::was_given(job, vec![file.id.clone()]);
                    ctx.save(job)?;
                }
                lines.push(line);
            }
        }
        Ok(said(if lines.is_empty() { "No files.".into() } else { lines.join("\n") }))
    })
    .await
}

async fn read_file(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let id = text(&input, "id")?;
    ctx.edit(move |ctx, job, scope| {
        // One answer for a missing and a hidden file.
        let missing = || Error::new(404, "There is no file with this id that you may read.");
        let file = ctx.get(&id, "artifact").map_err(|_| missing())?;
        if !readable(ctx, &file, &scope.agent, scope.room.as_ref())? {
            return Err(missing());
        }
        valid(file.has("text"), "This file has no readable text.")?;
        let mut used = job.get("evidence").as_object().cloned().unwrap_or_default();
        used.insert(file.id.clone(), file.version.into());
        job.set("evidence", used);
        ctx.save(job)?;
        let by = others::writer(ctx, &file, &job.owner)?.map(|name| format!("\nWritten by {name}"));
        let title = format!("{}{}", file.text("name"), by.unwrap_or_default());
        Ok(said(format!("{title}\n\n{}", part(file.text("text"), &input)?)))
    })
    .await
}

fn save(name: &str, label: &str, about: &str, kind: &'static str) -> Tool {
    let fields = schema(&[("name", "File name without folders", true), ("text", "The whole text", true)]);
    let mut tool = Tool::new(name, label, Risk::Write, about, fields, move |ctx: ToolContext, input: Value| async move {
        let (name, body) = (text(&input, "name")?, text(&input, "text")?);
        valid(body.chars().count() <= 50_000, "Use a shorter document for this action.")?;
        ctx.edit(move |ctx, job, scope| {
            let page = library::Page {
                scope: job.scope.clone(),
                room: job.text("room").into(),
                agent: scope.agent.id.clone(),
                name,
                text: body,
                kind: kind.into(),
                working: false,
            };
            let item = library::author(ctx, page, Some(job))?;
            let text = format!("Saved {} in {kind}.", item.text("name"));
            Ok(ToolOutput { text, artifacts: vec![item.id], ..ToolOutput::default() })
        })
        .await
    });
    tool.outside = false;
    tool
}

async fn remember(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let (title, body) = (text(&input, "title")?, text(&input, "text")?);
    valid(body.chars().count() <= 50_000, "Use a shorter text.")?;
    ctx.edit(move |ctx, job, scope| {
        let memory = brain::Add {
            scope: job.scope.clone(),
            room: job.text("room").into(),
            agent: scope.agent.id.clone(),
            area: "Learnings".into(),
            title: clip(&title, 90),
            text: body,
            ..brain::Add::default()
        };
        brain::add(ctx, memory, Some(job))?;
        Ok(said("Added to To review. Nobody uses it before the person accepts it."))
    })
    .await
}

/// The text of a result, and the ids of the notes it shows.
type NoteWork = fn(&WorkspaceVault, &Value) -> Result<(String, Vec<String>)>;

pub(crate) const GONE: &str = "A note this run has read was locked, closed to agents or removed. Start again without it.";
pub(crate) const WITHHELD: &str = "This used a note that is locked now. Unlock the note to see it again.";

const UNCHECKED: &str = "This came back from a backup, and Mercury can’t check the notes it read. \
    Open the vault they are in to see it again.";

/// A vault and the ids of its notes.
struct Notes {
    root: std::path::PathBuf,
    all: HashSet<String>,
    locked: HashSet<String>,
    /// Whether a note that is locked now had this id before the lock.
    formerly: Box<dyn Fn(&str) -> bool + Send>,
}

/// The notes of each vault a run works with, read once and only when a run needs them.
pub(crate) struct Locks<'a> {
    config: &'a Config,
    read: RefCell<HashMap<PathBuf, Notes>>,
}

impl<'a> Locks<'a> {
    pub(crate) fn new(config: &'a Config) -> Self {
        Self { config, read: RefCell::default() }
    }

    /// The vault of `owner`'s runs: on a desk the open one, on a server their own.
    fn open(&self, owner: &str) -> Option<Ref<'_, Notes>> {
        let vault = self.config.run_vault(owner)?;
        let root = vault.root().to_path_buf();
        if !self.read.borrow().contains_key(&root) {
            let notes = vault.load_notes();
            let sealed: Vec<String> = vault.locked_meetings().into_iter().map(|meeting| meeting.id).collect();
            let locked: HashSet<String> = notes.iter().filter(|note| note.locked).map(|note| note.id.clone()).chain(sealed.iter().cloned()).collect();
            let formerly = vault.formerly(notes.iter().filter(|note| note.locked));
            // Meetings a run has read are kept in the same list.
            let meetings = vault.load_meetings().into_iter().map(|meeting| meeting.id);
            let all = notes.into_iter().map(|note| note.id).chain(meetings).chain(sealed).collect();
            let read = Notes { root: root.clone(), all, locked, formerly };
            self.read.borrow_mut().insert(root.clone(), read);
        }
        Ref::filter_map(self.read.borrow(), |read| read.get(&root)).ok()
    }

    /// Whether `job` read a note that is locked. `None` when its vault is not the open one.
    pub(crate) fn locked(&self, owner: &str, job: &Map<String, Value>) -> Option<bool> {
        let notes = job.get("notes").and_then(Value::as_array).filter(|notes| !notes.is_empty())?;
        let open = self.open(owner)?;
        if job.get("vault").and_then(Value::as_str).is_some_and(|vault| !is_vault(&open.root, vault)) {
            return None;
        }
        Some(notes.iter().filter_map(Value::as_str).any(|id| open.locked.contains(id) || (open.formerly)(id)))
    }

    /// Why the words of `job` are not to be shown. A run from a backup is shown only when every note
    /// it read can be looked at now.
    pub(crate) fn hidden(&self, owner: &str, job: &Map<String, Value>) -> Option<&'static str> {
        let restored = job.get("unchecked") == Some(&Value::Bool(true));
        let gone = || {
            let notes = job.get("notes").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
            self.open(owner).is_some_and(|open| notes.into_iter().any(|id| !open.all.contains(id)))
        };
        match self.locked(owner, job) {
            Some(true) => Some(WITHHELD),
            Some(false) => (restored && gone()).then_some(UNCHECKED),
            // For another vault, what was recorded when the note was locked still counts.
            None if job.get("locked") == Some(&Value::Bool(true)) => Some(WITHHELD),
            None => restored.then_some(UNCHECKED),
        }
    }

    /// Takes the text that may quote a locked note out of a run that is about to be shown or
    /// exported. The stored run keeps it, so unlocking the note brings it back.
    pub(crate) fn withhold(&self, owner: &str, job: &mut Map<String, Value>) {
        let Some(why) = self.hidden(owner, job) else { return };
        // A plan's lines, what a task is given and a task another agent wrote are a model's words too.
        let written = ["planJob", "boardRun", "handedBy"].iter().any(|key| job.contains_key(*key));
        let prompt = written.then_some("prompt");
        for key in ["result", "asked", "question", "partial", "given", "planTasks"].into_iter().chain(prompt) {
            if let Some(text) = job.get_mut(key).filter(|text| text.as_str().is_some_and(|t| !t.is_empty())) {
                *text = why.into();
            }
        }
        if let Some(proposal) = job.get_mut("proposal") {
            *proposal = Value::Null;
        }
        // So may a list made for "for every", and the one item a run was started for.
        if job.contains_key("batch") {
            job.insert("batch".into(), Value::Array(Vec::new()));
        }
        job.shift_remove("batchItem");
        // A screen is the model's words and figures too.
        job.shift_remove("screen");
        // What went to a connected app may quote the note too.
        job.shift_remove("sent");
        job.shift_remove("plan");
        if let Some(Value::Array(steps)) = job.get_mut("steps") {
            steps.retain(|step| step["tool"] != "Plan" && step["tool"] != "For every one");
        }
    }
}

/// Call after a note was locked or unlocked. Records which runs read a locked note, ends those still
/// active so that their saved conversation is dropped, and removes exports that may quote the note.
pub fn note_locks_changed(store: &Store) -> Result<()> {
    crate::records::forget_closed(store)?;
    let locks = Locks::new(&store.config);
    let owners = store.read(|db| {
        let sql = "SELECT DISTINCT owner FROM entries WHERE kind='job' AND json_extract(data,'$.notes') IS NOT NULL";
        let rows = db.prepare(sql)?.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })?;
    // Each owner's notes are read before the write starts.
    if owners.iter().filter(|owner| locks.open(owner).is_some()).count() == 0 {
        return Ok(());
    }
    store.write(|db| {
        let sql = "SELECT e.id,e.owner,e.workspace FROM entries e \
                   JOIN members m ON m.workspace=e.workspace AND m.address=e.owner \
                   WHERE e.kind='job' AND json_extract(e.data,'$.notes') IS NOT NULL";
        let rows = db
            .prepare(sql)?
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, owner, workspace) in rows {
            let ctx = Ctx::new(db, &workspace, &owner, &store.config)?;
            let Some(mut job) = ctx.load(&id)? else { continue };
            let Some(locked) = locks.locked(&owner, &job.data) else { continue };
            if locked == (job.get("locked") == true) {
                continue;
            }
            if locked {
                job.set("locked", true);
                db.execute("DELETE FROM personal_exports WHERE owner=?", [&owner])?;
            } else {
                job.remove("locked");
            }
            if locked && jobs::is_active(&job) {
                jobs::finish(&ctx, &mut job, "failed", GONE)?;
            } else {
                ctx.save(&mut job)?;
            }
        }
        Ok(())
    })
}

/// Remembers which of the person's notes a run has seen.
pub(crate) fn note_read(job: &mut Entry, ids: Vec<String>) {
    if !ids.is_empty() {
        crate::command_safety::mark_tainted(job, "note");
    }
    for id in ids {
        if !job.contains("notes", &id) {
            job.push("notes", id);
        }
    }
}

/// Whether every note `job` has seen is still there and unlocked, and `agent` may see notes at all.
pub(crate) fn notes_open(ctx: &Ctx, job: &Entry, agent: &Entry, room: Option<&Entry>) -> bool {
    let seen = job.strings("notes");
    if seen.is_empty() {
        return true;
    }
    let own = room.is_none()
        && agent.owner == ctx.actor
        && ctx.config.notes_of(&ctx.actor).is_some()
        && agent.contains("tools", "Brain");
    ctx.config.vault_of(job).filter(|_| own).is_some_and(|vault| {
        let vault = vault.for_assistants();
        let (notes, meetings) = (vault.load_notes(), vault.load_meetings());
        seen.iter().all(|id| notes.iter().any(|note| note.id == *id) || meetings.iter().any(|meeting| meeting.id == *id))
    })
}

fn wrong(error: workspace_core::FormatError) -> Error {
    Error::new(422, error.to_string())
}

/// `vault` hides locked notes.
fn notes(vault: &WorkspaceVault, read: bool, write: bool) -> Vec<Tool> {
    let mut found = Vec::new();
    if read {
        let vault = vault.clone();
        let about = "Search the person's own notes, tasks and meetings, and the Brain.";
        let fields = schema(&[("query", "Words to look for", true)]);
        found.push(Tool::new("search_notes", "Search notes", Risk::Read, about, fields, move |ctx: ToolContext, input: Value| {
            search_notes(ctx, vault.clone(), input)
        }));
    }
    let mut offer = |allowed: bool, name: &str, label: &str, risk, about: &str, fields: Value, f: NoteWork| {
        let vault = vault.clone();
        if allowed {
            found.push(Tool::new(name, label, risk, about, fields, move |ctx: ToolContext, input: Value| {
                let vault = vault.clone();
                async move {
                    if ctx.writes {
                        // Inside the check that the run still stands, so that nothing is written after a stop.
                        return ctx.edit(move |_, _, _| f(&vault, &input)).await.map(|(text, _)| said(text));
                    }
                    // A first search may index the whole vault. Nobody else waits for it here.
                    ctx.edit(|_, _, _| Ok(())).await?;
                    let read = tokio::task::spawn_blocking(move || f(&vault, &input)).await;
                    let (text, seen) = read.map_err(|_| Error::new(500, "The notes could not be read."))??;
                    ctx.edit(move |ctx, job, _| {
                        readers::seen(ctx, job, "note", &seen)?;
                        note_read(job, seen);
                        ctx.save(job)
                    })
                    .await?;
                    Ok(said(text))
                }
            }));
        }
    };
    offer(
        read,
        "read_note",
        "Read a note",
        Risk::Read,
        "Read one note.",
        schema(&[("id", "Id from search_notes", true), ("start", "Character to start from", false)]),
        |vault, input| {
            let id = text(input, "id")?;
            let note = vault.load_notes().into_iter().find(|note| note.id == id);
            let note = note.ok_or_else(|| Error::new(404, "There is no note with this id that can be read."))?;
            Ok((format!("{}\n\n{}", note.title, part(&note.body, input)?), vec![note.id]))
        },
    );
    offer(
        read,
        "list_meetings",
        "List meetings",
        Risk::Read,
        "List the person's meetings, newest first. Every field only narrows the list.",
        schema(&[
            ("person", "Somebody who attended or owns an action", false),
            ("day", "Day as YYYY-MM-DD, or a month as YYYY-MM", false),
            ("series", "Name of a repeating series, as an earlier list shows it", false),
            ("speaker", "Somebody who speaks in the transcript", false),
        ]),
        meeting_tools::list,
    );
    offer(
        read,
        "read_meeting",
        "Read a meeting",
        Risk::Read,
        "Read one meeting: its decisions, actions and transcript. In your answer, name the meeting's title and the \
         minute, such as 41:10, of what you quote.",
        schema(&[("id", "Id from list_meetings or search_notes", true), ("start", "Character to start from", false)]),
        meeting_tools::read,
    );
    offer(
        write,
        "add_note",
        "Add a note",
        Risk::Write,
        "Add a new note to the person's notes. It never changes an existing one.",
        schema(&[("title", "Title", true), ("text", "Text in Markdown", true)]),
        |vault, input| {
            let edit = NoteEdit {
                title: Some(text(input, "title")?),
                body: Some(text(input, "text")?),
                ..NoteEdit::default()
            };
            Ok((format!("Added the note {}.", vault.save_note(edit).map_err(wrong)?.title), vec![]))
        },
    );
    offer(
        write,
        "add_task",
        "Add a task",
        Risk::Write,
        "Add a task to the person's task list.",
        schema(&[
            ("title", "What is to be done", true),
            ("details", "Details in Markdown", false),
            ("due", "Date as YYYY-MM-DD", false),
        ]),
        |vault, input| {
            let some = |key: &str| input[key].as_str().filter(|v| !v.trim().is_empty()).map(str::to_owned);
            let edit = TaskEdit {
                title: Some(text(input, "title")?),
                body: some("details"),
                due: some("due"),
                ..TaskEdit::default()
            };
            Ok((format!("Added the task {}.", vault.save_task(edit).map_err(wrong)?.title), vec![]))
        },
    );
    found
}

