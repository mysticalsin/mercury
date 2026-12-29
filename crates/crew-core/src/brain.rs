//! Knowledge with its sources. Finding something is a separate permission from storing it.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::catalog::AREAS;
use crate::entry::clip;
use crate::extract::{Details, TEXT_LIMIT};
use crate::fields::{Edit, Id, Line, List, Text, Version, parse};
use crate::library::{self, Audience, Share, check_audience};
use crate::team;
use crate::{Action, Ctx, Entry, Error, Module, Result, allow, brain_keeping, folders, forgetting, now, recall, require, sites, stale, valid};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum SourceType {
    #[default]
    Memory,
    File,
    Imported,
    Webpage,
}

impl SourceType {
    fn name(self) -> &'static str {
        match self {
            Self::Memory => "Memory",
            Self::File => "File",
            Self::Imported => "Imported",
            Self::Webpage => "Webpage",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Add {
    pub scope: String,
    pub room: String,
    pub agent: String,
    pub area: String,
    pub slot: String,
    pub title: String,
    pub text: String,
    pub description: String,
    pub kind: SourceType,
    /// The uploaded file behind a `File`.
    pub artifact: String,
    /// The private folder collection a `File` belongs to.
    pub folder: String,
    /// The address of a `Webpage`.
    pub url: String,
}

/// The first line, cut at a word.
fn heading(text: &str) -> String {
    let line = text.lines().next().unwrap_or("");
    let cut = clip(line, 90);
    if cut == line {
        return cut;
    }
    let words = cut.rfind(' ').filter(|at| *at > cut.len() / 2).map_or(cut.as_str(), |at| &cut[..at]);
    format!("{}…", words.trim_end_matches([' ', ',', ';', ':']))
}

/// Text that came from an agent, a file or the web waits for a person, and so does a member's
/// suggestion for the whole workspace.
pub fn add(ctx: &Ctx, input: Add, job: Option<&Entry>) -> Result<Entry> {
    let audience = Audience { scope: input.scope, room: input.room, agent: input.agent };
    check_audience(ctx, &audience)?;
    let file = input.kind == SourceType::File;
    valid(AREAS.contains(&input.area.as_str()), "Choose a Brain area.")?;
    let private = audience.scope == "private" && file && !input.folder.contains(['/', '\\', '\0', '\n', '\r', '\t']);
    valid(input.folder.is_empty() || private, "Folders must be private and have a simple name.")?;
    let (mut text, mut title, mut notice) = (input.text, input.title, String::new());
    if file {
        let mut item = ctx.own(&input.artifact, "artifact")?;
        let same = item.scope == audience.scope
            && item.text("room") == audience.room
            && item.text("agent") == audience.agent;
        valid(item.has("uploaded") && same, "The document and memory must have the same audience.")?;
        valid(!item.has("folderId"), "Use the existing folder source.")?;
        valid(item.text("type") != "Other", "Mercury only keeps this kind of file, so the Brain cannot read it.")?;
        if !input.folder.is_empty() && !item.has("folderCopy") {
            item.set("folderCopy", true);
            ctx.save(&mut item)?;
        }
        valid(!item.has("folderCopy") || !input.folder.is_empty(), "This file stays in its private folder collection.")?;
        if text.is_empty() {
            text = item.text("text").into();
        }
        if title.is_empty() {
            title = item.text("name").into();
        }
        notice = item.text("notice").into();
    } else {
        valid(input.artifact.is_empty() && !text.trim().is_empty(), "Write something for the Brain.")?;
    }
    let web = input.kind == SourceType::Webpage;
    valid(web != input.url.is_empty(), "Use the webpage importer for URLs.")?;
    if title.is_empty() {
        title = heading(&text);
    }
    if input.area == "People" {
        let by_hand = job.is_none() && input.kind == SourceType::Memory;
        let gone = brain_keeping::forgotten(ctx, &audience.scope, &title, &text, by_hand)?;
        valid(!gone, "This contact was forgotten. Only you can add them again, by hand.")?;
    }
    let source = json!({"title": title, "type": input.kind.name(), "url": input.url, "original": text,
        "artifact": input.artifact, "room": audience.room, "agent": audience.agent, "folder": input.folder,
        "job": job.map_or("", |j| &j.id), "notice": notice, "enabled": true});
    let source = ctx.create("source", source, &audience.scope)?;
    let inferred = job.is_some() || input.kind != SourceType::Memory;
    let pending = inferred || (audience.scope == "workspace" && !ctx.admin);
    ctx.create(
        "knowledge",
        json!({"source": source.id, "area": input.area, "slot": input.slot, "title": title, "text": text,
            "description": input.description, "room": audience.room, "agent": audience.agent, "inferred": inferred,
            "state": if pending { "pending" } else { "approved" }, "reviewed": 0, "reviewer": ""}),
        &audience.scope,
    )
}

fn business() -> Line {
    Line::new("Business")
}

fn learnings() -> Line {
    Line::new("Learnings")
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Create {
    #[serde(default)]
    scope: Share,
    #[serde(default)]
    room: Line,
    #[serde(default)]
    agent: Line,
    #[serde(default = "business")]
    area: Line,
    #[serde(default)]
    slot: Text<0, 100>,
    #[serde(default)]
    title: Text<0, 180>,
    #[serde(default)]
    text: Text<0, TEXT_LIMIT>,
    #[serde(default)]
    description: Text<0, 1200>,
    #[serde(default)]
    artifact: Line,
    #[serde(default)]
    folder: Text<0, 160>,
    #[serde(default)]
    source_type: SourceType,
}

fn create(ctx: &Ctx, p: Create) -> Result<Entry> {
    valid(p.source_type != SourceType::Webpage, "Use the webpage importer.")?;
    let input = Add {
        scope: p.scope.name().into(),
        room: p.room.into_string(),
        agent: p.agent.into_string(),
        area: p.area.into_string(),
        slot: p.slot.into_string(),
        title: p.title.into_string(),
        text: p.text.into_string(),
        description: p.description.into_string(),
        kind: p.source_type,
        artifact: p.artifact.into_string(),
        folder: p.folder.into_string(),
        url: String::new(),
    };
    add(ctx, input, None)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    #[serde(default)]
    scope: Share,
    #[serde(default)]
    room: Line,
    #[serde(default)]
    agent: Line,
    memories: List<Text<0, TEXT_LIMIT>, 1, 100>,
    #[serde(default = "learnings")]
    area: Line,
}

/// The texts one audience already has, taken from the database without decoding the records, and
/// each record only once however many chunks a run has.
#[derive(Default)]
pub struct Known {
    run: String,
    seen: i64,
    texts: HashSet<String>,
    /// How many records were read so far.
    pub read: usize,
}

impl Known {
    /// Forgets what another run read.
    pub(crate) fn of_run(&mut self, run: &str) {
        if self.run != run {
            *self = Self { run: run.into(), read: self.read, ..Self::default() };
        }
    }

    /// Takes in the records added since the last call. Only committed ones can be among them, as
    /// this runs before the caller adds its own.
    fn refresh(&mut self, ctx: &Ctx, audience: &Audience) -> Result<()> {
        let sql = "SELECT rowid,json_extract(data,'$.text') FROM entries WHERE rowid>?1 AND workspace=?2 \
                   AND kind='knowledge' AND scope=?3 AND (?3<>'private' OR owner=?4) \
                   AND ifnull(json_extract(data,'$.room'),'')=?5 AND ifnull(json_extract(data,'$.agent'),'')=?6";
        let mut statement = ctx.db.prepare_cached(sql)?;
        let found = params![self.seen, ctx.wid, audience.scope, ctx.actor, audience.room, audience.agent];
        let mut rows = statement.query(found)?;
        while let Some(row) = rows.next()? {
            self.seen = self.seen.max(row.get(0)?);
            self.texts.insert(row.get::<_, Option<String>>(1)?.unwrap_or_default().trim().to_lowercase());
            self.read += 1;
        }
        Ok(())
    }
}

/// Adds each memory that this audience does not already have.
pub fn import(
    ctx: &Ctx,
    known: &mut Known,
    audience: &Audience,
    area: &str,
    memories: &[&str],
) -> Result<(Vec<String>, usize)> {
    check_audience(ctx, audience)?;
    known.refresh(ctx, audience)?;
    let (mut new, mut made) = (HashSet::new(), vec![]);
    for text in memories.iter().map(|text| text.trim()) {
        let folded = text.to_lowercase();
        if text.is_empty() || known.texts.contains(&folded) || !new.insert(folded) {
            continue;
        }
        if area == "People" && brain_keeping::forgotten(ctx, &audience.scope, &heading(text), text, false)? {
            continue;
        }
        let input = Add {
            scope: audience.scope.clone(),
            room: audience.room.clone(),
            agent: audience.agent.clone(),
            area: area.into(),
            text: text.into(),
            kind: SourceType::Imported,
            ..Add::default()
        };
        made.push(add(ctx, input, None)?.id);
    }
    let skipped = memories.len() - made.len();
    Ok((made, skipped))
}

fn bulk(ctx: &Ctx, p: Batch) -> Result<Value> {
    let audience =
        Audience { scope: p.scope.name().into(), room: p.room.into_string(), agent: p.agent.into_string() };
    let memories: Vec<&str> = p.memories.0.iter().map(|text| &**text).collect();
    let (created, skipped) = import(ctx, &mut Known::default(), &audience, &p.area, &memories)?;
    Ok(json!({"created": created, "skipped": skipped}))
}

/// What the person already has for this audience from the same place: a source and the text that
/// came from it and was not turned down.
pub(crate) fn already(ctx: &Ctx, audience: &Audience, same: impl Fn(&Entry) -> bool) -> Result<Option<(Entry, Entry)>> {
    let ours = |item: &Entry| {
        item.owner == ctx.actor
            && item.scope == audience.scope
            && item.text("room") == audience.room
            && item.text("agent") == audience.agent
            && item.text("state") != "rejected"
    };
    for item in ctx.all("knowledge")?.into_iter().filter(ours) {
        let source = ctx.load(item.text("source"))?.filter(|source| source.kind == "source");
        if let Some(source) = source.filter(&same) {
            return Ok(Some((source, item)));
        }
    }
    Ok(None)
}

/// The text already made from a file with these bytes, and that file's id. Where the person typed
/// words about it that the one there does not hold, it is not the same.
pub fn same_document(ctx: &Ctx, audience: &Audience, data: &[u8], words: &str) -> Result<Option<(String, String)>> {
    let files: Vec<String> = library::same_files(ctx, audience, data)?.into_iter().map(|file| file.id).collect();
    if files.is_empty() {
        return Ok(None);
    }
    let held = |source: &Entry| files.iter().any(|file| file == source.text("artifact"));
    let found = already(ctx, audience, held)?.filter(|(_, item)| words.is_empty() || item.text("text") == words);
    Ok(found.map(|(source, item)| (source.text("artifact").into(), item.id)))
}

/// Administrators look after what the workspace shares. Everything else belongs to its owner.
pub fn can_manage(ctx: &Ctx, record: &Entry) -> bool {
    if record.scope == "workspace" { ctx.admin } else { record.owner == ctx.actor }
}

/// A record the member may change, at the version they saw when `version` is given.
pub fn managed(ctx: &Ctx, id: &str, kind: &str, version: Option<i64>) -> Result<Entry> {
    let record = ctx.get(id, kind)?;
    if version.is_some_and(|version| version != record.version) {
        return stale();
    }
    require(can_manage(ctx, &record), 403, "Only a manager of this knowledge can change it.")?;
    Ok(record)
}

/// Knowledge the member may judge: their own, the workspace's as an administrator, or their room's.
fn reviewed(ctx: &Ctx, id: &str, version: i64) -> Result<Entry> {
    let record = ctx.at(id, "knowledge", version)?;
    let host = record.has("room") && ctx.get(record.text("room"), "room")?.owner == ctx.actor;
    allow(can_manage(ctx, &record) || host)?;
    Ok(record)
}

pub(crate) fn back_to_review(item: &mut Entry) {
    item.set("state", "pending").set("reviewed", 0).set("reviewer", "");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Decision {
    Approved,
    Rejected,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    id: Id,
    version: Version,
    decision: Decision,
}

fn review(ctx: &Ctx, p: Review) -> Result<Entry> {
    let mut item = reviewed(ctx, &p.id, p.version.0)?;
    let state = if p.decision == Decision::Approved { "approved" } else { "rejected" };
    valid(item.text("state") != state, "This knowledge was already reviewed.")?;
    if p.decision == Decision::Approved {
        let enabled = ctx.get(item.text("source"), "source")?.has("enabled");
        valid(enabled, "Enable this source before accepting its knowledge.")?;
        valid(!item.text("text").trim().is_empty(), "Add a description of the file first.")?;
    }
    item.set("state", state).set("reviewed", now()).set("reviewer", ctx.actor.as_str());
    ctx.save_with_history(&mut item)?;
    Ok(item)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    id: Id,
    version: Version,
    #[serde(default = "business")]
    area: Line,
    #[serde(default)]
    slot: Text<0, 100>,
    #[serde(default)]
    title: Text<0, 180>,
    #[serde(default)]
    text: Text<0, TEXT_LIMIT>,
    #[serde(default)]
    description: Text<0, 1200>,
}

fn edit(ctx: &Ctx, p: Update) -> Result<Entry> {
    let mut item = reviewed(ctx, &p.id, p.version.0)?;
    valid(AREAS.contains(&&*p.area) && !p.text.is_empty(), "Choose an area and enter the knowledge.")?;
    let title = if p.title.is_empty() { heading(&p.text) } else { p.title.to_string() };
    follow_title(ctx, &item, &title)?;
    item.update(json!({"area": p.area, "slot": p.slot, "title": title, "text": p.text, "description": p.description}));
    if item.has("inferred") {
        back_to_review(&mut item);
    }
    ctx.wrote(&mut item);
    ctx.save_with_history(&mut item)?;
    forgetting::by_hand(ctx, &item.id)?;
    Ok(item)
}

/// A memory is its own source: while that still goes by its first line, it takes the item's new name.
/// The original words stay as they were.
fn follow_title(ctx: &Ctx, item: &Entry, title: &str) -> Result<()> {
    let Some(mut source) = ctx.load(item.text("source"))? else { return Ok(()) };
    let only = ctx.all("knowledge")?.iter().filter(|other| other.text("source") == source.id).count() == 1;
    let named = [item.text("title"), &heading(source.text("original"))].contains(&source.text("title"));
    if source.text("type") == "Memory" && only && named && source.text("title") != title {
        source.set("title", title);
        ctx.save_with_history(&mut source)?;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wrote {
    id: Id,
    version: Version,
    wrote: bool,
}

/// "Did you write this?" of an uploaded file, answered once for all that was read from it. With a yes,
/// "I will" in it is the person's own promise.
fn wrote(ctx: &Ctx, p: Wrote) -> Result<Entry> {
    let item = ctx.at(&p.id, "knowledge", p.version.0)?;
    let source = ctx.get(item.text("source"), "source")?;
    require(item.owner == ctx.actor && source.text("type") == "File", 403, "Only the person who added a file can say who wrote it.")?;
    for mut other in ctx.all("knowledge")?.into_iter().filter(|k| k.text("source") == source.id && k.owner == ctx.actor) {
        other.set("wrote", p.wrote).set("askedWriter", true);
        ctx.save_with_history(&mut other)?;
    }
    ctx.get(&p.id, "knowledge")
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    id: Id,
    version: Version,
    enabled: bool,
}

fn enable(ctx: &Ctx, p: Switch) -> Result<Entry> {
    let mut source = managed(ctx, &p.id, "source", Some(p.version.0))?;
    source.set("enabled", p.enabled);
    if !p.enabled && source.text("type") == "Webpage" {
        source.set("cadence", "By hand").set("webDue", 0);
    }
    ctx.save_with_history(&mut source)?;
    Ok(source)
}

/// A deleted copy must not come back with the next check of its folder or website.
pub(crate) fn delete_source(ctx: &Ctx, source: &Entry) -> Result<()> {
    folders::forget(ctx, source)?;
    sites::forget_page(ctx, source)?;
    ctx.delete(source)?;
    // The document stays, for its owner alone.
    team::withdraw(ctx, source.text("artifact"), source.text(team::FIELD))
}

fn remove(ctx: &Ctx, p: Edit) -> Result<()> {
    let source = managed(ctx, &p.id, "source", Some(p.version.0))?;
    for item in ctx.all("knowledge")? {
        if item.text("source") == source.id {
            brain_keeping::keep(ctx, &item, &source)?;
            brain_keeping::forget(ctx, &item)?;
            ctx.delete(&item)?;
        }
    }
    delete_source(ctx, &source)
}

fn delete(ctx: &Ctx, p: Edit) -> Result<()> {
    let item = managed(ctx, &p.id, "knowledge", Some(p.version.0))?;
    let source = managed(ctx, item.text("source"), "source", None)?;
    brain_keeping::keep(ctx, &item, &source)?;
    brain_keeping::forget(ctx, &item)?;
    ctx.delete(&item)?;
    if ctx.all("knowledge")?.iter().any(|other| other.text("source") == source.id) {
        return Ok(());
    }
    delete_source(ctx, &source)
}

/// Personal facts never reach a shared room, and one agent's notes never reach another agent.
pub fn permitted(ctx: &Ctx, item: &Entry, agent: &str, room: Option<&Entry>) -> Result<bool> {
    if item.text("state") != "approved" || (item.has("agent") && item.text("agent") != agent) {
        return Ok(false);
    }
    if item.has("room") && room.is_none_or(|r| r.id != item.text("room")) {
        return Ok(false);
    }
    if item.scope == "private" && room.is_some_and(|r| r.has("shared")) {
        return Ok(false);
    }
    let source = ctx.get(item.text("source"), "source")?;
    if !agent.is_empty() && crate::readers::kept_back(ctx, item)? {
        return Ok(false);
    }
    Ok(!(room.is_some() && source.has("folder")) && source.has("enabled") && item.has("text"))
}

const STOP: &str = "to do a an for on that of the is are or this please find it in my i and how who we our me about \
    what know can from tell where with at be why when would you which any show research write draft create prepare \
    information list search brief";

pub fn words(text: &str) -> HashSet<String> {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\w+").expect("word"));
    static COMMON: LazyLock<HashSet<&str>> = LazyLock::new(|| STOP.split_whitespace().collect());
    let lower = text.to_lowercase();
    let found = WORD.find_iter(&lower).map(|word| word.as_str());
    found.filter(|word| word.chars().count() > 1 && !COMMON.contains(word)).map(String::from).collect()
}

/// `folders` includes files from connected folders.
pub fn search(
    ctx: &Ctx,
    query: &str,
    agent: &str,
    room: Option<&Entry>,
    limit: usize,
    folders: bool,
) -> Result<Vec<Value>> {
    let allowed = allowed(ctx, agent, room, folders)?;
    let mut found = recall::search(ctx, &allowed, query, limit)?;
    for hit in &mut found {
        if let Some(item) = allowed.iter().find(|item| hit["id"] == item.id.as_str())
            && let Some(name) = crate::others::writer(ctx, item, &ctx.actor)?
        {
            hit["writer"] = name.into();
        }
    }
    Ok(found)
}

/// The records this reader may use. `folders` includes files from connected folders.
pub(crate) fn allowed(ctx: &Ctx, agent: &str, room: Option<&Entry>, folders: bool) -> Result<Vec<Entry>> {
    let mut allowed = vec![];
    for item in ctx.all("knowledge")? {
        if permitted(ctx, &item, agent, room)?
            && (folders || !ctx.get(item.text("source"), "source")?.has("folder"))
        {
            allowed.push(item);
        }
    }
    Ok(allowed)
}

/// Sentences and lines, in order, without blank ones.
fn pieces(text: &str) -> Vec<&str> {
    static END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[.!?]\s+|\n+").expect("end"));
    let (mut found, mut start) = (vec![], 0);
    for end in END.find_iter(text) {
        let stop = end.start() + usize::from(!end.as_str().starts_with('\n'));
        found.push(&text[start..stop]);
        start = end.end();
    }
    found.push(&text[start..]);
    found.retain(|piece| !piece.trim().is_empty());
    found
}

/// How well a text answers the words, matches in its heading counting double, with the sentences
/// that hold them. `None` when nothing matches. No words match everything.
pub(crate) fn scored(terms: &HashSet<String>, heading: &str, text: &str) -> Option<(usize, String)> {
    let matching = |text: &str| terms.intersection(&words(text)).count();
    let pieces = pieces(text);
    let best = pieces.iter().enumerate().map(|(at, piece)| (matching(piece), Reverse(at))).max();
    let (count, Reverse(at)) = best.unwrap_or((0, Reverse(0)));
    let score = count + matching(heading) * 2;
    let excerpt = || clip(&pieces[at.min(pieces.len())..pieces.len().min(at + 3)].join("\n"), 1200);
    (terms.is_empty() || score > 0).then(|| (score, excerpt()))
}

/// Ranks records the caller is already allowed to use, by words.
pub fn passages(allowed: &[Entry], query: &str, limit: usize) -> Vec<(usize, Value)> {
    let terms = words(query);
    let mut found = vec![];
    for item in allowed {
        let heading = ["title", "description", "area", "slot"].map(|key| item.text(key)).join(" ");
        if let Some((score, excerpt)) = scored(&terms, &heading, item.text("text")) {
            let hit = json!({"id": item.id, "version": item.version, "source": item.text("source"),
                "title": item.text("title"), "excerpt": excerpt});
            found.push((score, item.updated, hit));
        }
    }
    found.sort_by_key(|(score, updated, _)| Reverse((*score, *updated)));
    found.into_iter().take(limit).map(|(score, _, hit)| (score, hit)).collect()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Access {
    id: Id,
    version: Version,
    #[serde(default)]
    scope: Share,
    #[serde(default)]
    room: Line,
    #[serde(default)]
    agent: Line,
}

/// A file and what was learned from it always have the same audience.
fn change_access(ctx: &Ctx, p: Access) -> Result<Entry> {
    let mut source = managed(ctx, &p.id, "source", Some(p.version.0))?;
    require(source.owner == ctx.actor, 403, "Only the creator can change this audience.")?;
    let audience =
        Audience { scope: p.scope.name().into(), room: p.room.into_string(), agent: p.agent.into_string() };
    check_audience(ctx, &audience)?;
    let private = audience.scope == "private";
    valid(!source.has("site"), "Disconnect the website before changing this audience.")?;
    valid(!source.has("folderId"), "Disconnect this folder before changing access.")?;
    valid(!source.has("folder") || private, "Folder imports stay private.")?;
    valid(source.text("room") == audience.room, "Room knowledge must stay in its room.")?;
    if source.has("artifact") {
        let shared = crate::store::exists(
            ctx.db,
            "SELECT 1 FROM entries WHERE workspace=? AND kind='source' AND id!=? AND json_extract(data,'$.artifact')=?",
            params![ctx.wid, source.id, source.text("artifact")],
        )?;
        valid(!shared, "Multiple sources use this file. Make an independent copy first.")?;
        let mut file = ctx.own(source.text("artifact"), "artifact")?;
        valid(!file.has("folderCopy") || private, "Folder copies stay private.")?;
        file.scope = audience.scope.clone();
        file.set("agent", audience.agent.as_str());
        ctx.save(&mut file)?;
    }
    for mut item in ctx.all("knowledge")?.into_iter().filter(|item| item.text("source") == source.id) {
        if item.has("inferred") || (audience.scope == "workspace" && !ctx.admin) {
            back_to_review(&mut item);
        }
        item.scope = audience.scope.clone();
        item.set("agent", audience.agent.as_str());
        ctx.save_with_history(&mut item)?;
    }
    source.scope = audience.scope;
    source.set("agent", audience.agent);
    ctx.save_with_history(&mut source)?;
    Ok(source)
}

/// A memory without text, its source and the document behind both.
fn unread(ctx: &Ctx, p: &Edit) -> Result<(Entry, Entry, Entry)> {
    let item = managed(ctx, &p.id, "knowledge", Some(p.version.0))?;
    let source = managed(ctx, item.text("source"), "source", None)?;
    let waiting = item.text("state") == "pending" && item.text("text").trim().is_empty();
    let unreadable = "Only unreadable files still awaiting review can be retried.";
    valid(waiting && source.text("type") == "File", unreadable)?;
    let file = ctx.get(source.text("artifact"), "artifact")?;
    let same = [&source, &item].iter().all(|other| {
        file.scope == other.scope && file.text("room") == other.text("room") && file.text("agent") == other.text("agent")
    });
    let document = file.text("type") == "Documents" && file.has("uploaded");
    valid(document && same, "Use the original document with the same audience.")?;
    Ok((item, source, file))
}

/// The file behind an unread memory: its record and bytes. Read its text with [`crate::extract::inspect`] outside
/// of any transaction, then pass that to [`reread`].
pub fn original(ctx: &Ctx, p: &Edit) -> Result<(Entry, Vec<u8>)> {
    let (_, _, file) = unread(ctx, p)?;
    let read = "SELECT content FROM binaries WHERE entry=?";
    let stored: Vec<u8> = ctx
        .db
        .query_row(read, [&file.id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| Error::new(422, "No original file was found."))?;
    let data = crate::dek::decrypt_blob(ctx.db, &ctx.wid, &file.id, &stored)?;
    Ok((file, data))
}

/// Stores what a newer version of Mercury could read from the same file.
pub fn reread(ctx: &Ctx, p: &Edit, read: &Entry, found: Details) -> Result<Entry> {
    let (mut item, mut source, mut file) = unread(ctx, p)?;
    if file.id != read.id || file.version != read.version {
        return stale();
    }
    file.set("text", found.text.as_str()).set("notice", found.notice.as_str());
    ctx.save_with_history(&mut file)?;
    let attempts = source.int("attempts") + 1;
    source.update(json!({"notice": found.notice, "original": found.text, "checked": now(), "attempts": attempts}));
    ctx.save_with_history(&mut source)?;
    item.set("text", found.text).set("reviewed", 0).set("reviewer", "");
    ctx.save_with_history(&mut item)?;
    Ok(item)
}

pub static MODULE: Module = Module {
    name: "brain",
    actions: &[
        Action { name: "brain.add", run: |c, v| Ok(create(c, parse(v)?)?.view()) },
        Action { name: "brain.import", run: |c, v| bulk(c, parse(v)?) },
        Action { name: "brain.review", run: |c, v| Ok(review(c, parse(v)?)?.view()) },
        Action { name: "brain.edit", run: |c, v| Ok(edit(c, parse(v)?)?.view()) },
        Action { name: "brain.wrote", run: |c, v| Ok(wrote(c, parse(v)?)?.view()) },
        Action { name: "brain.delete", run: |c, v| delete(c, parse(v)?).map(|()| Value::Null) },
        Action { name: "source.toggle", run: |c, v| Ok(enable(c, parse(v)?)?.view()) },
        Action { name: "source.delete", run: |c, v| remove(c, parse(v)?).map(|()| Value::Null) },
        Action { name: "source.access", run: |c, v| Ok(change_access(c, parse(v)?)?.view()) },
    ],
    // The full original is only read with its record.
    present: Some(|_, items| {
        for item in items.iter_mut().filter(|item| item["kind"] == "source") {
            item.as_object_mut().and_then(|fields| fields.shift_remove("original"));
        }
        Ok(())
    }),
    ..Module::NONE
};
