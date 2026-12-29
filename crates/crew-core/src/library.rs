//! Uploads, pages and drafts with their audience, and every earlier version of them.

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use workspace_core::search::fold;

use crate::extract::{Details, TEXT_LIMIT, extension, filename};
use crate::fields::{Edit, Id, Line, List, Raw, Text, Version, Whole, parse};
use crate::store::exists;
use crate::{Action, Ctx, Entry, Error, Module, Result, agents, allow, brain, documents, mail, public_links, stale, tables, valid};

/// Who can see something new.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Share {
    #[default]
    Private,
    Room,
    Workspace,
}

impl Share {
    pub fn name(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Room => "room",
            Self::Workspace => "workspace",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Audience {
    pub scope: String,
    pub room: String,
    pub agent: String,
}

pub fn check_audience(ctx: &Ctx, audience: &Audience) -> Result<()> {
    valid(audience.room.is_empty() != (audience.scope == "room"), "Select only one audience.")?;
    if !audience.room.is_empty() {
        let room = ctx.get(&audience.room, "room")?;
        let member = audience.agent.is_empty() || room.contains("agents", &audience.agent);
        valid(member, "Choose a member of this room.")?;
    }
    if !audience.agent.is_empty() {
        let shared = ctx.get(&audience.agent, "agent")?.scope == "workspace";
        valid(audience.scope != "workspace" || shared, "Choose a shared agent for workspace content.")?;
    }
    Ok(())
}

/// `more` adds fields only some uploads have, such as `folderCopy`.
pub fn store_upload(
    ctx: &Ctx,
    audience: &Audience,
    name: &str,
    data: &[u8],
    details: &Details,
    more: Value,
) -> Result<Entry> {
    check_audience(ctx, audience)?;
    crate::headroom::ask(ctx.db, ctx.config, &ctx.actor, data.len() as u64)?;
    crate::tenancy::enforce_storage_quota(ctx.db, &ctx.wid, data.len() as u64)?;
    let mut fields = details.fields();
    let known = json!({"name": filename(name)?, "room": audience.room, "agent": audience.agent, "maker": "",
        "job": "", "thread": "", "uploaded": true, "working": false});
    for part in [known, more] {
        if let (Some(fields), Value::Object(part)) = (fields.as_object_mut(), part) {
            fields.extend(part);
        }
    }
    let item = ctx.create("artifact", fields, &audience.scope)?;
    let sealed = crate::dek::encrypt_blob(ctx.db, &ctx.wid, &item.id, data)?;
    ctx.db.execute("INSERT INTO binaries VALUES(?,?)", params![item.id, sealed])?;
    Ok(item)
}

/// The person's own files that hold exactly these bytes and have this audience. A copy of a folder
/// on disk is not one of them, as it changes with the folder.
pub fn same_files(ctx: &Ctx, audience: &Audience, data: &[u8]) -> Result<Vec<Entry>> {
    check_audience(ctx, audience)?;
    // Support both legacy plaintext blobs (`len`) and `MDEK1\0` AES-256-GCM enveloped blobs (`len + 38`).
    let plain_len = data.len() as i64;
    let enc_len = plain_len.saturating_add(38);
    let sql = "SELECT b.entry, b.content FROM binaries b JOIN entries e ON e.id=b.entry \
               WHERE e.workspace=?1 AND e.owner=?2 AND e.kind='artifact' \
                 AND (length(b.content)=?3 OR length(b.content)=?4) ORDER BY e.rowid";
    let candidates = ctx
        .db
        .prepare_cached(sql)?
        .query_map(params![ctx.wid, ctx.actor, plain_len, enc_len], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut files = vec![];
    for (id, stored) in candidates {
        let Ok(plain) = crate::dek::decrypt_blob(ctx.db, &ctx.wid, &id, &stored) else {
            continue;
        };
        if plain != data {
            continue;
        }
        let file = ctx.find(&id)?;
        let same = file.scope == audience.scope
            && file.text("room") == audience.room
            && file.text("agent") == audience.agent;
        if same && !file.has("folderId") && !file.has("folderCopy") {
            files.push(file);
        }
    }
    Ok(files)
}

/// The bytes of an uploaded file (transparently decrypted with its tenant DEK).
pub fn content(ctx: &Ctx, artifact: &str) -> Result<Vec<u8>> {
    let read = "SELECT content FROM binaries WHERE entry=?";
    let stored: Vec<u8> = ctx
        .db
        .query_row(read, [artifact], |r| r.get(0))
        .optional()?
        .ok_or_else(|| Error::new(422, "The original file is unavailable."))?;
    crate::dek::decrypt_blob(ctx.db, &ctx.wid, artifact, &stored)
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub scope: String,
    pub room: String,
    pub agent: String,
    pub name: String,
    pub text: String,
    /// `Pages`, `Text and code` or `Drafts`.
    pub kind: String,
    pub working: bool,
}

pub fn author(ctx: &Ctx, page: Page, job: Option<&Entry>) -> Result<Entry> {
    let audience = Audience { scope: page.scope, room: page.room, agent: page.agent };
    check_audience(ctx, &audience)?;
    let name = filename(&page.name)?;
    if job.is_some() {
        let same = |item: &Entry| {
            item.text("name").to_lowercase() == name.to_lowercase()
                && item.scope == audience.scope
                && item.text("room") == audience.room
        };
        let taken = ctx.all("artifact")?.iter().any(same);
        valid(!taken, "An item with this name already exists. Nothing was overwritten.")?;
    }
    let from = |key: &str| job.map_or("", |job| job.text(key));
    let fields = json!({
        "name": name, "room": audience.room, "agent": audience.agent, "type": page.kind, "text": page.text,
        "mime": "text/plain", "uploaded": false, "size": page.text.len(), "maker": from("agent"),
        "job": job.map_or("", |job| &job.id), "thread": from("thread"), "notice": "", "working": page.working,
    });
    ctx.create("artifact", fields, &audience.scope)
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
enum Kind {
    #[default]
    Pages,
    #[serde(rename = "Text and code")]
    Text,
    Drafts,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Pages => "Pages",
            Self::Text => "Text and code",
            Self::Drafts => "Drafts",
        }
    }
}

/// How a table page looks. Its cells are the page text, as CSV.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Table {
    widths: List<Whole<40, 800>, 0, 1000>,
    heading: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    #[serde(default)]
    scope: Share,
    #[serde(default)]
    room: Line,
    #[serde(default)]
    agent: Line,
    name: Text<1, 180>,
    text: Raw<TEXT_LIMIT>,
    #[serde(default, rename = "type")]
    kind: Kind,
    #[serde(default)]
    working: bool,
    #[serde(default)]
    table: Option<Table>,
}

fn create(ctx: &Ctx, p: Create) -> Result<Entry> {
    let page = Page {
        scope: p.scope.name().into(),
        room: p.room.into_string(),
        agent: p.agent.into_string(),
        name: p.name.into_string(),
        text: p.text.0,
        kind: p.kind.name().into(),
        working: p.working,
    };
    let mut item = author(ctx, page, None)?;
    if let Some(table) = p.table {
        valid(item.text("type") == "Pages", "A table is a page.")?;
        item.set("table", serde_json::to_value(table)?);
        ctx.save(&mut item)?;
    }
    Ok(item)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Template {
    id: Id,
    version: Version,
    on: bool,
}

fn template(ctx: &Ctx, p: Template) -> Result<Entry> {
    let mut item = ctx.own_at(&p.id, "artifact", p.version.0)?;
    valid(item.text("type") == "Pages", "Only a page can be a template.")?;
    item.set("template", p.on);
    ctx.save(&mut item)?;
    Ok(item)
}

/// Whether a Brain source reads this file.
pub(crate) fn is_source(ctx: &Ctx, artifact: &str) -> Result<bool> {
    let sql = "SELECT 1 FROM entries WHERE workspace=? AND kind='source' AND json_extract(data,'$.artifact')=?";
    exists(ctx.db, sql, params![ctx.wid, artifact])
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sharing {
    id: Id,
    version: Version,
    scope: Share,
}

fn share(ctx: &Ctx, p: Sharing) -> Result<Entry> {
    let mut item = ctx.own_at(&p.id, "artifact", p.version.0)?;
    let ours = ["room", "mail", "folderId", "folderCopy"].iter().all(|key| !item.has(key));
    valid(ours && p.scope != Share::Room, "Only your own pages and files can be shared here.")?;
    let source = is_source(ctx, &item.id)?;
    valid(!source, "The Brain reads this one. Make a separate copy to change who sees it.")?;
    if item.scope == p.scope.name() {
        return Ok(item);
    }
    item.scope = p.scope.name().into();
    detach(ctx, &mut item)?;
    ctx.save(&mut item)?;
    Ok(item)
}

/// Cuts a page whose audience changes off from the private chats of its owner. It keeps where it
/// came from without giving access to that conversation. The caller saves the page.
pub(crate) fn detach(ctx: &Ctx, item: &mut Entry) -> Result<()> {
    item.set("sharingChanged", true);
    item.remove("lastEdit");
    for mut thread in ctx.all("thread")? {
        if thread.text("page") == item.id && thread.owner == ctx.actor {
            thread.set("parent", "").set("fork", json!([]));
            ctx.save(&mut thread)?;
        }
    }
    Ok(())
}

/// Ids of visible files whose name or text contains `query`.
pub fn matches(ctx: &Ctx, query: &str) -> Result<Vec<String>> {
    let needle = fold(query);
    let found = |item: &Entry| ["name", "text"].iter().any(|key| fold(item.text(key)).contains(&needle));
    Ok(ctx.all("artifact")?.into_iter().filter(found).map(|item| item.id).collect())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Revise {
    id: Id,
    version: Version,
    name: Text<1, 180>,
    #[serde(default)]
    text: Option<Raw<TEXT_LIMIT>>,
    #[serde(default)]
    working: bool,
    #[serde(default)]
    table: Option<Table>,
}

/// A new name for an uploaded file keeps the ending that opens it. A file of words may change its
/// ending on purpose.
fn keeping_ending(item: &Entry, name: String) -> Result<String> {
    let Some((_, ending)) = item.text("name").rsplit_once('.').filter(|_| item.has("uploaded")) else {
        return Ok(name);
    };
    let new = extension(&name);
    if new == ending.to_lowercase() || (item.text("type") == "Text and code" && !new.is_empty()) {
        return Ok(name);
    }
    filename(&format!("{name}.{ending}"))
}

fn edit(ctx: &Ctx, p: Revise) -> Result<Entry> {
    let mut item = ctx.own_at(&p.id, "artifact", p.version.0)?;
    valid(!item.has("folderId"), "Rename this file in the original folder.")?;
    let name = keeping_ending(&item, filename(&p.name)?)?;
    item.set("name", name).set("working", p.working);
    item.remove("lastEdit");
    if let Some(Raw(text)) = p.text {
        valid(!item.has("uploaded"), "Create an editable copy first.")?;
        item.set("size", text.len()).set("text", text);
        if item.has("mail") {
            item.set("size", mail::encode(&item).len());
        }
    }
    if let Some(table) = p.table {
        valid(item.has("table"), "This page is not a table.")?;
        item.set("table", serde_json::to_value(table)?);
    }
    ctx.wrote(&mut item);
    ctx.save_with_history(&mut item)?;
    Ok(item)
}

fn promote(ctx: &Ctx, p: Edit) -> Result<Entry> {
    let mut item = ctx.own_at(&p.id, "artifact", p.version.0)?;
    valid(item.text("type") == "Drafts", "Choose a draft.")?;
    if item.has("mail") {
        // The page is a text-only copy, without the recipients.
        let page = Page {
            scope: "private".into(),
            name: item.text("name").into(),
            text: item.text("text").into(),
            agent: item.text("agent").into(),
            kind: "Pages".into(),
            ..Page::default()
        };
        let mut made = author(ctx, page, None)?;
        keep_writers(ctx, &item, &mut made)?;
        return Ok(made);
    }
    item.set("type", "Pages");
    ctx.wrote(&mut item);
    ctx.save_with_history(&mut item)?;
    Ok(item)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Copy {
    id: Id,
    version: Version,
    #[serde(default)]
    scope: Share,
    #[serde(default)]
    room: Line,
    #[serde(default)]
    agent: Line,
    name: Text<1, 180>,
}

fn copy(ctx: &Ctx, p: Copy) -> Result<Entry> {
    let item = ctx.own_at(&p.id, "artifact", p.version.0)?;
    let audience =
        Audience { scope: p.scope.name().into(), room: p.room.into_string(), agent: p.agent.into_string() };
    valid(!item.has("folderCopy") || audience.scope == "private", "Folder copies stay private.")?;
    let same = item.text("room") == audience.room && item.scope == audience.scope;
    valid(item.scope == "private" || same, "Copy an item in its original audience.")?;
    if item.has("uploaded") {
        let details = Details {
            text: item.text("text").into(),
            notice: item.text("notice").into(),
            format: item.text("fileFormat").into(),
            mime: item.text("mime").into(),
            size: usize::try_from(item.int("size")).unwrap_or(0),
            kind: item.text("type").into(),
            ..Details::default()
        };
        let more = if item.has("folderCopy") { json!({"folderCopy": true}) } else { Value::Null };
        let name = keeping_ending(&item, filename(&p.name)?)?;
        return store_upload(ctx, &audience, &name, &content(ctx, &item.id)?, &details, more);
    }
    let page = Page {
        scope: audience.scope,
        room: audience.room,
        agent: audience.agent,
        name: p.name.into_string(),
        text: item.text("text").into(),
        kind: item.text("type").into(),
        working: false,
    };
    let mut copied = author(ctx, page, None)?;
    if item.has("table") {
        copied.set("table", item.get("table").clone());
        ctx.save(&mut copied)?;
    }
    keep_writers(ctx, &item, &mut copied)?;
    Ok(copied)
}

/// A copy quotes what its original quotes, so it keeps which runs wrote that.
fn keep_writers(ctx: &Ctx, from: &Entry, to: &mut Entry) -> Result<()> {
    let runs = public_links::writers(from);
    if !runs.is_empty() {
        to.set("writtenBy", runs);
        ctx.save(to)?;
    }
    Ok(())
}

fn delete(ctx: &Ctx, p: Edit) -> Result<()> {
    let item = ctx.own_at(&p.id, "artifact", p.version.0)?;
    valid(!is_source(ctx, &item.id)?, "Remove the linked Brain source first.")?;
    crate::deleted_files::keep(ctx, &item)?;
    ctx.delete(&item)
}

/// The text of a file is only read with its record. Another reader never learns which private
/// conversation, agent or run a shared page came from.
fn present(ctx: &Ctx, items: &mut [Value]) -> Result<()> {
    for item in items.iter_mut().filter(|item| item["kind"] == "artifact") {
        let others = item["scope"] == "workspace" || item[crate::team::FIELD].is_string();
        let foreign = item["owner"] != ctx.actor.as_str() && others;
        let Some(fields) = item.as_object_mut() else { continue };
        fields.shift_remove("text");
        if !foreign {
            continue;
        }
        fields.shift_remove("lastEdit");
        fields.shift_remove("sharingChanged");
        fields.shift_remove("writtenBy");
        fields.shift_remove("written");
        for key in ["job", "thread", "maker", "agent"] {
            let id = fields.get(key).and_then(Value::as_str).unwrap_or("");
            let known = !id.is_empty() && ctx.load(id)?.map_or(Ok(false), |entry| ctx.visible(&entry))?;
            if !known {
                fields.insert(key.into(), "".into());
            }
        }
    }
    Ok(())
}

/// Every kept version of a record the member owns, latest first.
pub fn versions(ctx: &Ctx, id: &str) -> Result<Vec<Value>> {
    let item = ctx.find(id)?;
    allow(item.owner == ctx.actor)?;
    let kept = ["agent", "artifact", "knowledge", "skill", "source"].contains(&item.kind.as_str());
    valid(kept, "No revisions.")?;
    let sql = "SELECT version,data FROM revisions WHERE entry=? ORDER BY version DESC";
    let rows = ctx
        .db
        .prepare_cached(sql)?
        .query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(version, data)| {
            let mut values: Value = serde_json::from_str(&data)?;
            let noted = values.as_object_mut().and_then(|values| values.shift_remove("written"));
            // Who wrote these words and when. The first version of anything is its maker's. Where a
            // later one was kept before this was noted, nothing is said.
            let written = noted.unwrap_or_else(|| {
                if version != 1 {
                    return Value::Null;
                }
                let maker = values["maker"].as_str().filter(|maker| !maker.is_empty());
                let by_hand = values["inferred"] != true && values["job"].as_str().is_none_or(str::is_empty);
                json!({"at": item.created, "by": maker.or(by_hand.then_some(item.owner.as_str()))})
            });
            Ok(json!({"version": version, "saved": written["at"], "actor": written["by"], "values": values}))
        })
        .collect()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Restore {
    id: Id,
    version: Version,
    revision: Version,
}

fn restore(ctx: &Ctx, p: Restore) -> Result<Entry> {
    let mut item = ctx.find(&p.id)?;
    allow(item.owner == ctx.actor)?;
    if item.version != p.version.0 {
        return stale();
    }
    let read = "SELECT data FROM revisions WHERE entry=? AND version=?";
    let saved: Option<String> = ctx.db.query_row(read, params![item.id, p.revision.0], |r| r.get(0)).optional()?;
    let saved = saved.ok_or_else(|| Error::new(422, "That revision has expired."))?;
    let mut values: Map<String, Value> = serde_json::from_str(&saved)?;
    valid(!item.has("folderCopy"), "Earlier folder snapshots are read-only.")?;
    if item.kind == "agent" {
        values.retain(|key, _| agents::EDITABLE.contains(&key.as_str()));
        if item.has("lead") {
            values.retain(|key, _| key != "name" && key != "face");
        }
        return agents::change(ctx, &item.id, item.version, values);
    }
    let fields: &[&str] = match item.kind.as_str() {
        "artifact" => &["name", "text", "type", "working", "size", "table"],
        "knowledge" => &["title", "text", "area", "slot", "description"],
        "skill" => &["name", "instructions"],
        _ => return Err(Error::new(422, "That revision can only be viewed.")),
    };
    if item.kind == "knowledge" {
        allow(brain::can_manage(ctx, &item))?;
        if item.has("inferred") {
            item.set("state", "pending").set("reviewed", 0).set("reviewer", "");
        }
    }
    values.retain(|key, _| fields.contains(&key.as_str()));
    item.update(Value::Object(values));
    if item.kind == "artifact" {
        item.remove("lastEdit");
    }
    ctx.wrote(&mut item);
    ctx.save_with_history(&mut item)?;
    if item.kind == "skill" {
        agents::skill_rewritten(ctx, &item.id)?;
    }
    Ok(item)
}

/// A file as a person downloads it.
#[derive(Debug)]
pub struct Export {
    pub name: String,
    pub mime: String,
    pub data: Vec<u8>,
}

/// `format` is `original`, `txt`, `md`, `docx`, `xlsx`, `pdf` or `eml`.
pub fn export(ctx: &Ctx, item: &Entry, format: &str) -> Result<Export> {
    let (name, text) = (item.text("name"), item.text("text"));
    let made = |name: String, mime: &str, data: Vec<u8>| Ok(Export { name, mime: mime.into(), data });
    if item.has("table") && format == "xlsx" {
        return made(format!("{name}.xlsx"), "application/octet-stream", table_workbook(item)?);
    }
    // A table's formulas never leave as something a spreadsheet would run. Only the Excel file above
    // holds formulas, and only those of the app's own tables.
    if item.has("table") {
        valid(matches!(format, "original" | "txt" | "md"), "A table is exported as CSV.")?;
        let name = if name.to_lowercase().ends_with(".csv") { name.into() } else { format!("{name}.csv") };
        return made(name, "text/csv", tables::export(text).into_bytes());
    }
    match format {
        "original" | "eml" if item.has("mail") => made(format!("{name}.eml"), "message/rfc822", mail::encode(item)),
        "original" if item.has("uploaded") => made(name.into(), item.text("mime"), content(ctx, &item.id)?),
        "original" | "txt" | "md" => {
            let pages = item.text("type") == "Pages";
            let ending = if format == "md" || (format == "original" && pages) { ".md" } else { ".txt" };
            let keep = (format == "original" && name.contains('.')) || name.to_lowercase().ends_with(ending);
            let name = if keep { name.into() } else { format!("{name}{ending}") };
            made(name, "text/plain", text.as_bytes().to_vec())
        }
        "docx" => {
            let mime = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
            // A page leaves as it reads. Code and other text keeps every mark.
            let write = if item.text("type") == "Pages" { documents::page_word } else { documents::word };
            made(format!("{name}.docx"), mime, write(name, text)?)
        }
        "pdf" => {
            let write = if item.text("type") == "Pages" { documents::page_pdf } else { documents::pdf };
            made(format!("{name}.pdf"), "application/pdf", write(name, text)?)
        }
        _ => Err(Error::new(422, "Choose a supported export format.")),
    }
}

fn table_workbook(item: &Entry) -> Result<Vec<u8>> {
    let layout = item.get("table");
    let widths = layout["widths"].as_array().into_iter().flatten();
    // Pixels on the screen, about seven to a character.
    let widths = widths.filter_map(Value::as_u64).map(|pixels| (pixels / 7) as usize).collect();
    let sheet = documents::Sheet {
        name: item.text("name").into(),
        rows: tables::cells(item.text("text")),
        heading: layout["heading"] == true,
        widths,
    };
    Ok(documents::workbook(&[sheet])?.0)
}

pub static MODULE: Module = Module {
    name: "library",
    migrations: &[crate::deleted_files::MIGRATION],
    tick: Some(crate::deleted_files::tick),
    actions: &[
        Action { name: "artifact.create", run: |c, v| Ok(create(c, parse(v)?)?.view()) },
        Action { name: "artifact.template", run: |c, v| Ok(template(c, parse(v)?)?.view()) },
        Action { name: "artifact.share", run: |c, v| Ok(share(c, parse(v)?)?.view()) },
        Action { name: "artifact.edit", run: |c, v| Ok(edit(c, parse(v)?)?.view()) },
        Action { name: "artifact.copy", run: |c, v| Ok(copy(c, parse(v)?)?.view()) },
        Action { name: "artifact.delete", run: |c, v| delete(c, parse(v)?).map(|()| Value::Null) },
        Action { name: "artifact.restore", run: |c, v| Ok(crate::deleted_files::restore(c, parse(v)?)?.view()) },
        Action { name: "artifact.purge", run: |c, v| crate::deleted_files::purge(c, parse(v)?).map(|()| Value::Null) },
        Action { name: "draft.promote", run: |c, v| Ok(promote(c, parse(v)?)?.view()) },
        Action { name: "restore", run: |c, v| Ok(restore(c, parse(v)?)?.view()) },
    ],
    present: Some(|ctx, items| {
        present(ctx, items)?;
        crate::deleted_files::present(ctx, items)
    }),
    ..Module::NONE
};
