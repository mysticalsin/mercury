//! Closed-loop auto-distillation of completed and failed runs into human-reviewed Brain candidates.
//!
//! Candidates are extracted deterministically (Decisions, Rules/Lessons, Risks, Facts), scrubbed for
//! secrets, screened against prompt-injection payloads, scoped strictly to the source run's audience
//! (`scope`, `room`, `agent`), deduplicated idempotently per `job.id`, and ALWAYS created with
//! `state: "review"` and `inferred: true` (never auto-approved).

use std::collections::HashSet;

use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::defense::{scan_prompt_threats, scrub_secrets};

use crate::brain::{self, Add, SourceType};
use crate::entry::clip;
use crate::fields::{Id, parse};
use crate::library::{self, Audience};
use crate::module::{Action, Module};
use crate::{Ctx, Entry, Result, readers, require, valid};

/// Maximum number of candidate items distilled from a single run.
const MAX_CANDIDATES: usize = 12;

pub static MODULE: Module = Module {
    name: "distill",
    actions: &[Action { name: "brain.distill", run: action_distill }],
    ..Module::NONE
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct DistillInput {
    #[serde(alias = "id", alias = "job")]
    job_id: Id,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    category: &'static str,
    slot: &'static str,
    title: String,
    text: String,
}

fn action_distill(ctx: &Ctx, data: Value) -> Result<Value> {
    let input: DistillInput = parse(data)?;
    distill_run(ctx, &input.job_id)
}

/// Deterministically extracts structured review candidates from a completed or failed run and stores
/// them in the Brain with `state: "review"` and `inferred: true`.
///
/// Strictly enforces caller visibility and ownership on `job_id`, refuses runs backed by locked or
/// closed vault notes, preserves `job.scope` / `job.room` / `job.agent` isolation, and is strictly
/// idempotent per `job.id` (subsequent calls return existing candidate IDs without creating duplicates).
pub fn distill_run(ctx: &Ctx, job_id: &str) -> Result<Value> {
    let job_id = job_id.trim();
    valid(!job_id.is_empty(), "Choose a run to distill.")?;

    let job = ctx.get(job_id, "job")?;
    authorize_job_distill(ctx, &job)?;
    valid(
        matches!(job.text("status"), "completed" | "failed"),
        "Only completed or failed runs can be distilled.",
    )?;
    valid(
        notes_verifiably_open(ctx, &job)
            && ctx.locks.hidden(&job.owner, &job.data).is_none()
            && !readers::run_kept_back(ctx, &job.id)?,
        "This run used a locked or closed note and cannot be distilled.",
    )?;

    // Idempotency check: if this job was already distilled, return existing candidate IDs without creating duplicates.
    let existing = existing_for_job(ctx, &job.id)?;
    if !existing.is_empty() {
        let ids: Vec<String> = existing.iter().map(|item| item.id.clone()).collect();
        let views: Vec<Value> = existing.iter().map(Entry::view).collect();
        return Ok(json!({
            "jobId": job.id,
            "ids": ids,
            "created": [],
            "existing": ids,
            "deduplicated": true,
            "count": ids.len(),
            "candidates": views,
        }));
    }

    let audience = audience_for_job(ctx, &job)?;
    library::check_audience(ctx, &audience)?;

    let candidates = extract_candidates(&job);
    let mut created_entries = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let memory = Add {
            scope: audience.scope.clone(),
            room: audience.room.clone(),
            agent: audience.agent.clone(),
            area: "Learnings".into(),
            slot: candidate.slot.into(),
            title: candidate.title,
            text: candidate.text,
            description: format!("Distilled {} candidate from run {}", candidate.category, job.id),
            kind: SourceType::Memory,
            ..Add::default()
        };
        let mut item = brain::add(ctx, memory, Some(&job))?;
        // Never auto-approve: always land in human review with inferred provenance and job idempotency key.
        item.set("state", "review")
            .set("inferred", true)
            .set("reviewed", 0)
            .set("reviewer", "")
            .set("distilledFrom", job.id.as_str())
            .set("distillCategory", candidate.category);
        ctx.save(&mut item)?;
        created_entries.push(item);
    }

    let ids: Vec<String> = created_entries.iter().map(|item| item.id.clone()).collect();
    let views: Vec<Value> = created_entries.iter().map(Entry::view).collect();
    Ok(json!({
        "jobId": job.id,
        "ids": ids,
        "created": ids,
        "existing": [],
        "deduplicated": false,
        "count": ids.len(),
        "candidates": views,
    }))
}

fn notes_verifiably_open(ctx: &Ctx, job: &Entry) -> bool {
    let seen = job.strings("notes");
    if seen.is_empty() {
        return true;
    }
    if ctx.config.moved(job) {
        return false;
    }
    let Some(vault) = ctx.config.vault_of(job) else {
        return false;
    };
    let safe = vault.for_assistants();
    let (notes, meetings) = (safe.load_notes(), safe.load_meetings());
    seen.iter().all(|id| notes.iter().any(|n| n.id == *id) || meetings.iter().any(|m| m.id == *id))
}

fn authorize_job_distill(ctx: &Ctx, job: &Entry) -> Result<()> {
    match job.scope.as_str() {
        "private" => require(job.owner == ctx.actor, 403, "Only the owner of this run can distill it."),
        "room" => {
            let room = ctx.get(job.text("room"), "room")?;
            require(
                job.owner == ctx.actor || room.owner == ctx.actor || ctx.admin,
                403,
                "Only the run owner or room owner can distill this run.",
            )
        }
        _ => require(
            job.owner == ctx.actor || ctx.admin,
            403,
            "Only the run owner or an administrator can distill this run.",
        ),
    }
}

fn audience_for_job(ctx: &Ctx, job: &Entry) -> Result<Audience> {
    let scope = job.scope.clone();
    let room = job.text("room").to_string();
    let mut agent = job.text("agent").to_string();
    if !room.is_empty() && !agent.is_empty() && !ctx.get(&room, "room")?.contains("agents", &agent) {
        agent.clear();
    }
    if scope == "workspace"
        && !agent.is_empty()
        && ctx.load(&agent)?.is_none_or(|entry| entry.scope != "workspace")
    {
        agent.clear();
    }
    Ok(Audience { scope, room, agent })
}

fn existing_for_job(ctx: &Ctx, job_id: &str) -> Result<Vec<Entry>> {
    let ids: Vec<String> = {
        let mut stmt = ctx.db.prepare_cached(
            "SELECT id FROM entries WHERE workspace=?1 AND kind='knowledge' \
             AND json_extract(data,'$.distilledFrom')=?2 ORDER BY created ASC, id ASC",
        )?;
        stmt.query_map(params![ctx.wid, job_id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut entries = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(entry) = ctx.load(&id)?
            && ctx.visible(&entry)?
        {
            entries.push(entry);
        }
    }
    Ok(entries)
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has_prompt_threat(text: &str) -> bool {
    !scan_prompt_threats(text).is_empty() || !scan_prompt_threats(&collapse_ws(text)).is_empty()
}

/// Strips leading markdown bullets, list numbers, blockquotes, and headings from a single line.
fn strip_line_decoration(raw: &str) -> &str {
    let mut s = raw.trim();
    loop {
        if let Some(rest) = s.strip_prefix('#') {
            s = rest.trim_start_matches('#').trim_start();
            continue;
        }
        if let Some(rest) = s.strip_prefix('>') {
            s = rest.trim_start();
            continue;
        }
        if let Some(rest) = s.strip_prefix("- ").or_else(|| s.strip_prefix("* ")).or_else(|| s.strip_prefix("• ")) {
            s = rest.trim_start();
            continue;
        }
        let digits = s.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && digits <= 3 {
            let after = &s[digits..];
            if let Some(rest) = after.strip_prefix(". ").or_else(|| after.strip_prefix(") ")) {
                s = rest.trim_start();
                continue;
            }
        }
        break;
    }
    s
}

/// Unwraps optional markdown bold/italic delimiters (`**Decision:**` or `**Decision**:`) around a label.
fn normalize_label_prefix(line: &str) -> String {
    let trimmed = line.trim();
    for delim in ["**", "__"] {
        if let Some(rest) = trimmed.strip_prefix(delim)
            && let Some(close) = rest.find(delim)
        {
            let inside = &rest[..close];
            let tail = &rest[close + delim.len()..];
            return format!("{inside}{tail}");
        }
    }
    trimmed.to_string()
}

fn match_structured_line(raw: &str) -> Option<(&'static str, &'static str, String)> {
    const DECISION_PREFIXES: &[&str] = &[
        "decision:",
        "decided:",
        "architecture decision:",
        "design decision:",
        "resolution:",
    ];
    const RULE_PREFIXES: &[&str] = &[
        "lesson:",
        "lesson learned:",
        "rule:",
        "guardrail:",
        "invariant:",
        "convention:",
        "best practice:",
        "bug prevention:",
        "bug-prevention:",
        "prevention:",
        "takeaway:",
    ];
    const RISK_PREFIXES: &[&str] = &[
        "risk:",
        "open risk:",
        "blocker:",
        "warning:",
        "caveat:",
        "pitfall:",
        "gotcha:",
        "root cause:",
        "failure:",
    ];
    const FACT_PREFIXES: &[&str] = &["fact:", "finding:", "verified:", "confirmed:"];

    let stripped = strip_line_decoration(raw);
    if stripped.is_empty() {
        return None;
    }
    let normalized = normalize_label_prefix(stripped);
    let lower = normalized.to_ascii_lowercase();

    let groups: &[(&[&str], &'static str, &'static str)] = &[
        (DECISION_PREFIXES, "decision", "Decisions"),
        (RULE_PREFIXES, "rule", "Rules"),
        (RISK_PREFIXES, "risk", "Risks"),
        (FACT_PREFIXES, "fact", "Facts"),
    ];
    for (prefixes, category, slot) in groups {
        for prefix in *prefixes {
            if lower.starts_with(prefix) {
                let body = normalized[prefix.len()..].trim();
                if body.chars().count() >= 3 {
                    return Some((category, slot, collapse_ws(&normalized)));
                }
                return None;
            }
        }
    }

    // Match explicit ADR-123: / RFC-45: decision lines.
    if (lower.starts_with("adr-") || lower.starts_with("rfc-")) && normalized.len() > 5 {
        let after_tag = &normalized[4..];
        let digits = after_tag.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            let rest = after_tag[digits..].trim_start();
            if let Some(body) = rest.strip_prefix(':').or_else(|| rest.strip_prefix('-')).or_else(|| rest.strip_prefix('—'))
                && body.trim().chars().count() >= 3
            {
                return Some(("decision", "Decisions", collapse_ws(&normalized)));
            }
        }
    }

    None
}

fn title_for(text: &str) -> String {
    let first = text.lines().next().unwrap_or(text).trim();
    let cut = clip(first, 90);
    if cut.len() == first.len() {
        return cut;
    }
    let trimmed = cut
        .rfind(' ')
        .filter(|at| *at > cut.len() / 2)
        .map_or(cut.as_str(), |at| &cut[..at])
        .trim_end_matches([' ', ',', ';', ':']);
    format!("{trimmed}…")
}

fn extract_candidates(job: &Entry) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut in_code_fence = false;

    for raw_line in job.text("result").lines() {
        if raw_line.trim_start().starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence {
            continue;
        }
        let Some((category, slot, matched)) = match_structured_line(raw_line) else {
            continue;
        };
        if has_prompt_threat(&matched) {
            continue;
        }
        let scrubbed = scrub_secrets(&matched).redacted_text;
        if has_prompt_threat(&scrubbed) {
            continue;
        }
        let clean = collapse_ws(&scrubbed);
        if clean.chars().count() < 6 {
            continue;
        }
        let key = clean.to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        out.push(Candidate {
            category,
            slot,
            title: title_for(&clean),
            text: clip(&clean, 2000),
        });
        if out.len() >= MAX_CANDIDATES {
            break;
        }
    }

    // Failed runs without explicit markers still yield a structured bug-prevention review candidate.
    if out.is_empty() && job.text("status") == "failed" {
        let raw_result = job.text("result").trim();
        if !raw_result.is_empty() && !has_prompt_threat(raw_result) {
            let clean_result = collapse_ws(&scrub_secrets(raw_result).redacted_text);
            let raw_prompt = job.text("prompt").trim();
            let clean_prompt = if raw_prompt.is_empty() || has_prompt_threat(raw_prompt) {
                "run".to_string()
            } else {
                collapse_ws(&scrub_secrets(raw_prompt).redacted_text)
            };
            if !clean_result.is_empty() && !has_prompt_threat(&clean_result) {
                let text = format!(
                    "Failure lesson for \"{}\": {}",
                    clip(&clean_prompt, 140),
                    clip(&clean_result, 1200)
                );
                let title = title_for(&format!("Failure lesson: {}", clip(&clean_prompt, 70)));
                out.push(Candidate { category: "risk", slot: "Risks", title, text });
            }
        }
    }

    out
}
