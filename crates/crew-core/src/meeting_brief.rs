//! Private read-only meeting briefs assembled from explicit attachments and approved Brain notes.
//!
//! Ported from `agently-copy`'s `/meeting-prep` workflow into pure Rust (`#![forbid(unsafe_code)]`)
//! while preserving Mercury's reader transparency (`readers::seen_items`) and strict room/private isolation.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};
use serde_json::{Value, json};

use crate::jobs::{self, LOCAL, finish, step, waiting};
use crate::module::{Command, Module, Next};
use crate::{Ctx, Entry, Result, brain, readers, valid};

pub static MODULE: Module = Module {
    name: "meeting_brief",
    commands: &[Command { name: "meeting-prep", run: meeting_prep }],
    ..Module::NONE
};

static CUES: LazyLock<Regex> = LazyLock::new(|| {
    RegexBuilder::new(
        r"\b(attendees?|participants?|agenda|goal|decision|deal|status|stage|renewal|budget|price|risk|blocker|next steps?|due|deadline|questions?)\b|\?",
    )
    .case_insensitive(true)
    .build()
    .expect("meeting cues regex")
});

static COST_CUES: LazyLock<Regex> = LazyLock::new(|| {
    RegexBuilder::new(r"\b(price|budget|pricing|cost)\b")
        .case_insensitive(true)
        .build()
        .expect("cost cues regex")
});

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn details(text: &str) -> Result<(String, String, String)> {
    let fields: Vec<String> = text.split('|').map(collapse_ws).collect();
    valid(
        !fields.is_empty() && !fields[0].is_empty() && fields.len() <= 3,
        "Use /meeting-prep topic | participants | goal.",
    )?;
    valid(
        fields[0].chars().count() <= 160 && fields[1..].iter().all(|v| v.chars().count() <= 400),
        "Use up to 160 characters for the topic and 400 each for participants and goal.",
    )?;
    let topic = fields[0].clone();
    let people = fields.get(1).cloned().unwrap_or_default();
    let goal = fields.get(2).cloned().unwrap_or_default();
    Ok((topic, people, goal))
}

/// Keep line references and original order. Never interpret a passage as a command.
fn passages(file: &Entry, terms: &HashSet<String>) -> Vec<String> {
    let mut ranked: Vec<(isize, usize, String)> = Vec::new();
    for (idx, raw) in file.text("text").lines().enumerate() {
        let number = idx + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Rank only text that will actually be visible in the quotation.
        let line: String = if trimmed.chars().count() > 300 {
            let mut s: String = trimmed.chars().take(299).collect();
            s.push('…');
            s
        } else {
            trimmed.to_string()
        };
        let line_words = brain::words(&line);
        let overlap = terms.intersection(&line_words).count() as isize;
        let cue = isize::from(CUES.is_match(&line));
        ranked.push((-(overlap + cue), number, line));
    }
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let best: Vec<(isize, usize, String)> = ranked.into_iter().take(3).collect();
    // Fall back to the opening lines only if nothing was marked as relevant.
    let mut selected: Vec<(isize, usize, String)> = best.iter().filter(|row| row.0 != 0).cloned().collect();
    if selected.is_empty() {
        selected = best;
    }
    selected.sort_by_key(|row| row.1);
    selected.into_iter().map(|(_, number, line)| format!("• Line {number} · {line}")).collect()
}

fn context(ctx: &Ctx, job: &mut Entry, agent: &Entry, files: &[Entry], topic: &str) -> Result<Vec<String>> {
    let terms = brain::words(topic);
    let mut lines: Vec<String> = Vec::new();
    for file in files {
        let quotes = passages(file, &terms);
        valid(!quotes.is_empty(), "Each meeting attachment needs readable text.")?;
        lines.push(format!("Attachment · {}", file.text("name")));
        lines.extend(quotes);
        let notice = file.text("notice");
        if !notice.is_empty() {
            lines.push(notice.to_string());
        }
    }

    if !agent.contains("tools", "Brain") {
        lines.push("Brain access is off.".into());
    } else if terms.is_empty() {
        // An empty search in Brain would match everything.
        lines.push("Use a more specific topic to search approved notes.".into());
    } else {
        // Search broadly first, then require all topic terms so a shared keyword like
        // "renewal" alone never brings a different account's renewal into this brief.
        let hits = brain::search(ctx, topic, &agent.id, None, 200, false)?;
        let mut citations: Vec<Value> = Vec::new();
        for hit in hits {
            let title_raw = hit["title"].as_str().unwrap_or("");
            let excerpt_raw = hit["excerpt"].as_str().unwrap_or("");
            let hay_words = brain::words(&format!("{title_raw} {excerpt_raw}"));
            if !terms.is_subset(&hay_words) {
                continue;
            }
            let citation = json!({
                "id": hit["id"],
                "version": hit["version"],
                "title": hit["title"],
                "source": hit["source"],
            });
            citations.push(citation);
            let title = collapse_ws(title_raw);
            let excerpt = collapse_ws(excerpt_raw);
            lines.push(format!("• [{}] {title} · {excerpt}", citations.len()));
            if citations.len() == 3 {
                break;
            }
        }
        let count = citations.len();
        if count == 0 {
            lines.push("No matching approved notes.".into());
        } else {
            readers::seen_items(ctx, job, &citations)?;
            job.set("citations", citations);
        }
        step(job, &format!("Included {count} matching approved {}", if count == 1 { "note" } else { "notes" }), "Brain");
    }

    Ok(lines)
}

fn meeting_prep(ctx: &Ctx, job: &mut Entry, agent: &Entry, arg: &str) -> Result<Next> {
    valid(agent.text("template") == "Meeting prep", "Choose Meeting prep from Marketplace for this job.")?;
    let private_only = job.scope == "private"
        && !job.has("room")
        && !job.has("schedule")
        && !job.has("handoff")
        && !job.has("todo");
    valid(private_only, "Use a private chat with the meeting details and any attachments in this request.")?;
    job.set("model", LOCAL);

    let input = if !arg.trim().is_empty() { arg } else { job.text("answer") };
    if input.trim().is_empty() {
        waiting(
            ctx,
            job,
            "question",
            "Which meeting should I prepare for? Enter a topic, optionally followed by | participants | goal.",
        )?;
        return Ok(Next::Rest);
    }

    let files = jobs::attachments(ctx, job, agent)?;
    let (topic, people, goal) = details(input)?;
    let excerpts = context(ctx, job, agent, &files, &topic)?;

    let mut lines: Vec<String> = vec![
        format!("Meeting brief · {topic}"),
        format!("Participants · {}", if people.is_empty() { "Not supplied" } else { &people }),
        format!("Goal · {}", if goal.is_empty() { "Not supplied" } else { &goal }),
        String::new(),
        "Deal context".into(),
    ];
    lines.extend(excerpts.iter().cloned());
    lines.push(String::new());
    lines.push("Questions".into());
    if !goal.is_empty() {
        lines.push("• What could prevent us from reaching this goal?".into());
    } else {
        lines.push(format!("• What decision do we need on {topic}?"));
    }
    if !people.is_empty() {
        lines.push(format!("• What would help {people} make a decision?"));
    } else {
        lines.push("• Who needs to take part in the decision?".into());
    }
    if COST_CUES.is_match(&excerpts.join("\n")) {
        lines.push("• Which costs are approved and which still need sign-off?".into());
    }
    lines.push("• Who owns the next step and when will they report back?".into());
    lines.push(String::new());
    lines.push("Missing facts".into());
    if people.is_empty() {
        lines.push("• Confirm who is attending.".into());
    }
    if goal.is_empty() {
        lines.push("• Confirm the meeting goal.".into());
    }
    let citation_count = job.get("citations").as_array().map_or(0, Vec::len);
    if files.is_empty() && citation_count == 0 {
        lines.push("• No supporting context. Attach notes or add an approved source for this topic.".into());
    }
    lines.push("• Verify the latest deal status and dates. No calendar, inbox or CRM was checked.".into());

    job.set("meetingBrief", true);
    step(job, "Prepared a read-only meeting brief", "Meeting prep");
    finish(ctx, job, "completed", &lines.join("\n"))?;
    Ok(Next::Rest)
}
