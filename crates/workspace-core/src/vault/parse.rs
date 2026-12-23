use std::path::Path;

use crate::format::*;
use crate::links::{extract_inline_tags, extract_wikilinks};
use crate::search::Doc;

use super::{Item, LOCKED_BODY};

/// What search may know about a file. Nothing at all for a locked note.
pub(super) fn doc_of(item: &Item) -> Option<Doc> {
    Some(match item {
        Item::Note(n) if n.locked => return None,
        Item::Note(n) => Doc {
            kind: "note",
            id: n.id.clone(),
            path: n.path.clone(),
            title: n.title.clone(),
            tags: n.tags.iter().chain(&n.aliases).cloned().collect(),
            body: n.body.clone(),
            version: n.version.clone(),
        },
        Item::Task(t) => Doc {
            kind: "task",
            id: t.id.clone(),
            path: t.path.clone(),
            title: t.title.clone(),
            tags: t.tags.iter().chain(&t.assignee).cloned().collect(),
            body: t.body.clone(),
            version: t.version.clone(),
        },
        Item::Meeting(m) => {
            let actions = m.action_items.iter().map(|a| a.text.as_str());
            let lines = m.decisions.iter().chain(&m.risks).map(String::as_str);
            let parts = [m.intro.as_str(), &m.summary].into_iter().chain(lines).chain(actions).chain([m.other.as_str(), &m.transcript]);
            Doc {
                kind: "meeting",
                id: m.id.clone(),
                path: m.path.clone(),
                title: m.title.clone(),
                tags: m.attendees.clone(),
                body: parts.collect::<Vec<_>>().join("\n"),
                version: m.version.clone(),
            }
        }
        Item::Skill(s) => Doc {
            kind: "skill",
            id: s.id.clone(),
            path: s.path.clone(),
            title: s.name.clone(),
            tags: vec![s.slug.clone()],
            body: format!("{}\n{}", s.description, s.body),
            version: s.version_of.clone(),
        },
        Item::Orb(o) => Doc {
            kind: "orb",
            id: o.id.clone(),
            path: o.path.clone(),
            title: o.name.clone(),
            tags: Vec::new(),
            body: o.instructions.clone(),
            version: o.version.clone(),
        },
        Item::Run(_) | Item::Text(_) => return None,
    })
}

type Times<'a> = &'a dyn Fn() -> (String, String);

fn dates(fm: &Extra, times: Times) -> (String, String) {
    match (fm_str(fm, "created"), fm_str(fm, "updated")) {
        (Some(created), Some(updated)) => (created, updated),
        (created, updated) => {
            let (first, last) = times();
            (created.unwrap_or(first), updated.unwrap_or(last))
        }
    }
}

/// Locking and deleting a note acts on its attachments, so no other file may pose as one.
fn own_files(mut files: Vec<NoteAttachment>) -> Vec<NoteAttachment> {
    files.retain(|f| f.path.starts_with("Attachments/") && safe_join(Path::new(""), &f.path).is_ok());
    files
}

const NOTE_KEYS: &[&str] = &[
    "id", "title", "folder", "category", "tags", "aliases", "department", "author", "pinned", "locked", "encrypted_blob",
    "source_app", "source_ref", "source_copy", "attachments_json", "pushed_to", "created", "updated",
];

pub(super) fn parse_note(rel: &str, stem: &str, raw: &str, times: impl Fn() -> (String, String)) -> NoteItem {
    let (fm, body) = split_frontmatter(raw);
    let (created, updated) = dates(&fm, &times);
    let locked = fm_bool(&fm, "locked").unwrap_or(false);
    let mut tags = fm_str_list(&fm, "tags");
    if !locked {
        for tag in extract_inline_tags(&body) {
            if !tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
                tags.push(tag);
            }
        }
    }
    let mut extra = fm_extra(&fm, NOTE_KEYS);
    if fm_str(&fm, "type").as_deref() == Some("note") {
        extra.remove("type");
    }
    let place = rel.rsplit_once('/').map_or("Notes", |p| p.0);
    let memory = place == "Memory" || place.starts_with("Memory/");
    let folder = if memory {
        fm_str(&fm, "folder").unwrap_or_else(|| place.into())
    } else {
        crate::places::folder_from_disk(rel, fm_str(&fm, "folder").as_deref())
    };
    NoteItem {
        id: fm_str(&fm, "id").unwrap_or_else(|| Some(crate::slugify(stem)).filter(|s| !s.is_empty()).unwrap_or_else(|| version_of(rel.as_bytes()))),
        path: rel.into(),
        title: fm_str(&fm, "title").unwrap_or_else(|| stem.into()),
        folder,
        category: fm_str(&fm, "category").or_else(|| fm_str(&fm, "type")).unwrap_or_else(|| if memory { "memory" } else { "note" }.into()),
        tags,
        aliases: fm_str_list(&fm, "aliases"),
        department: fm_str(&fm, "department"),
        author: fm_str(&fm, "author"),
        pinned: fm_bool(&fm, "pinned").unwrap_or(false),
        locked,
        encrypted_blob: fm_str(&fm, "encrypted_blob"),
        source_app: fm_str(&fm, "source_app"),
        source_ref: fm_str(&fm, "source_ref"),
        source_copy: fm_str(&fm, "source_copy"),
        attachments: fm_str(&fm, "attachments_json").and_then(|s| serde_json::from_str(&s).ok()).map(own_files).unwrap_or_default(),
        pushed_to: fm_str(&fm, "pushed_to"),
        created,
        updated,
        findings: if locked { Default::default() } else { crate::defense::findings(&body) },
        word_count: if locked { 0 } else { body.split_whitespace().count() },
        outgoing_links: if locked { Vec::new() } else { extract_wikilinks(&body) },
        raw_markdown: if locked { String::new() } else { raw.into() },
        body: if locked { LOCKED_BODY.into() } else { body },
        version: version_of(raw.as_bytes()),
        extra,
    }
}

const TASK_KEYS: &[&str] = &["id", "type", "title", "status", "priority", "assignee", "due", "source", "orb", "tags", "created", "updated"];

pub(super) fn parse_task(rel: &str, stem: &str, raw: &str, times: impl Fn() -> (String, String)) -> TaskItem {
    let (fm, body) = split_frontmatter(raw);
    let (created, updated) = dates(&fm, &times);
    let heading = || body.lines().find_map(|l| l.trim().strip_prefix("# ").map(String::from));
    TaskItem {
        id: fm_str(&fm, "id").unwrap_or_else(|| format!("tsk_{}", crate::slugify(stem))),
        path: rel.into(),
        title: fm_str(&fm, "title").or_else(heading).unwrap_or_else(|| stem.into()),
        status: fm_str(&fm, "status").unwrap_or_else(|| "todo".into()),
        priority: fm_str(&fm, "priority").unwrap_or_else(|| "medium".into()),
        assignee: fm_str(&fm, "assignee"),
        due: fm_str(&fm, "due"),
        source: fm_str(&fm, "source"),
        orb: fm_str(&fm, "orb"),
        tags: fm_str_list(&fm, "tags"),
        created,
        updated,
        body: body.trim().to_string(),
        version: version_of(raw.as_bytes()),
        extra: fm_extra(&fm, TASK_KEYS),
    }
}

pub(super) fn parse_skill(rel: &str, slug: &str, raw: &str) -> SkillItem {
    let (fm, body) = split_frontmatter(raw);
    let slug = fm_str(&fm, "slug").unwrap_or_else(|| slug.into());
    let first = || body.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").to_string();
    SkillItem {
        id: fm_str(&fm, "id").unwrap_or_else(|| format!("skill_{}", crate::slugify(&slug))),
        path: rel.into(),
        name: fm_str(&fm, "name").unwrap_or_else(|| slug.clone()),
        description: fm_str(&fm, "description").unwrap_or_else(first),
        department: fm_str(&fm, "department"),
        rainmaker: fm_str(&fm, "rainmaker"),
        version: fm_str(&fm, "version").unwrap_or_default(),
        status: fm_str(&fm, "status").unwrap_or_default(),
        body: body.trim().to_string(),
        slug,
        version_of: version_of(raw.as_bytes()),
    }
}

const ORB_KEYS: &[&str] = &["id", "type", "name", "avatar", "color", "effort", "tools", "reads", "memory", "triggers", "paused", "created", "updated"];

pub(super) fn parse_orb(rel: &str, folder: &str, raw: &str, times: impl Fn() -> (String, String)) -> OrbItem {
    let (fm, body) = split_frontmatter(raw);
    let (created, updated) = dates(&fm, &times);
    OrbItem {
        id: fm_str(&fm, "id").unwrap_or_else(|| format!("orb_{}", crate::slugify(folder))),
        folder: folder.into(),
        path: rel.into(),
        name: fm_str(&fm, "name").unwrap_or_else(|| folder.into()),
        avatar: fm_str(&fm, "avatar").unwrap_or_else(|| "compass".into()),
        color: fm_str(&fm, "color").unwrap_or_else(|| "#16232A".into()),
        effort: fm_str(&fm, "effort").unwrap_or_else(|| "medium".into()),
        // Older vaults use another name for this tool.
        tools: fm_str_list(&fm, "tools").into_iter().map(|t| if t.ends_with("__remember") { "mercury__remember".into() } else { t }).collect(),
        reads: fm_str_list(&fm, "reads"),
        triggers: fm_str_list(&fm, "triggers"),
        paused: fm_bool(&fm, "paused").unwrap_or(false),
        instructions: body.trim().to_string(),
        memory_md: String::new(),
        heartbeat_md: String::new(),
        created,
        updated,
        version: version_of(raw.as_bytes()),
        extra: fm_extra(&fm, ORB_KEYS),
    }
}

pub(super) fn parse_run(rel: &str, stem: &str, raw: &str, times: impl Fn() -> (String, String)) -> OrbRunItem {
    let (fm, body) = split_frontmatter(raw);
    let status = fm_str(&fm, "status").unwrap_or_else(|| "completed".into());
    let number = |key: &str| fm_str(&fm, key).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let text = |l: &&str| !l.is_empty() && !l.starts_with('#') && !l.starts_with("- `");
    let tool_calls = body.lines().filter_map(|line| {
        let (tool, after) = line.trim().strip_prefix("- `")?.split_once('`')?;
        let summary = after.split_once(':').map(|(_, s)| s.trim().to_string()).unwrap_or_default();
        Some(OrbToolCall { tool: tool.into(), summary, ok: !after.trim_start().starts_with("(error)") })
    });
    OrbRunItem {
        id: fm_str(&fm, "id").unwrap_or_else(|| stem.into()),
        path: rel.into(),
        orb_id: fm_str(&fm, "orb_id").unwrap_or_default(),
        orb_name: String::new(),
        started_by: fm_str(&fm, "started_by").unwrap_or_default(),
        trigger: fm_str(&fm, "trigger").unwrap_or_default(),
        trigger_key: fm_str(&fm, "trigger_key"),
        quiet: fm_bool(&fm, "quiet").unwrap_or(status == "quiet"),
        status,
        tool_calls: tool_calls.collect(),
        summary: body.lines().map(str::trim).find(text).unwrap_or("").to_string(),
        tasks_created: number("tasks_created") as usize,
        latency_ms: number("latency_ms"),
        created: dates(&fm, &times).0,
    }
}
