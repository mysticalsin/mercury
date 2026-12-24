//! A conversation about one meeting: every passage comes from it, with the minute it was said.

use chrono::DateTime;
use workspace_core::WorkspaceVault;

use std::path::Path;

use super::{AgentCitation, AgentToolTrace, Gathered, chats, clean_excerpt, counted, list_threads, save_thread};
use crew_core::retrieval::{self, Weights};

/// Passages of the meeting in one answer.
const PASSAGES: usize = 5;
/// Characters of each that the model reads.
const EXCERPT: usize = 700;

pub(super) fn said_at(stated_on: i64, minute: &str) -> String {
    let day = DateTime::from_timestamp_millis(stated_on).map(|at| at.format("%Y-%m-%d").to_string());
    format!("Meeting on {} at {minute}", day.unwrap_or_default())
}

pub(super) fn gather(vault: &WorkspaceVault, weights: Weights, mut found: Gathered) -> Result<Gathered, String> {
    let id = found.thread.meeting.clone().unwrap_or_default();
    let meeting = vault.load_meetings().into_iter().find(|m| m.id == id);
    let meeting = meeting.ok_or("This meeting is locked or no longer exists. Start a new conversation to ask about something else.")?;
    let parts = retrieval::meeting_parts(&meeting);
    let model = workspace_core::embed::installed();
    // Each stretch is ranked on its own, or only the best one of the meeting would come back.
    let mut hits: Vec<retrieval::Hit> = parts
        .iter()
        .flat_map(|part| retrieval::rank(std::slice::from_ref(part), model.as_deref(), &found.prompt, weights, false, 1))
        .collect();
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    hits.truncate(PASSAGES);
    // A question no stretch holds the words of, such as "what did we agree", gets what the note says.
    if hits.is_empty() {
        hits = parts.iter().take(PASSAGES).flat_map(|part| retrieval::rank(std::slice::from_ref(part), None, "", weights, false, 1)).collect();
    }
    found.tool_calls.push(AgentToolTrace {
        tool: "inspect_meetings".into(),
        summary: format!("Found {} in {}", counted(hits.len(), "passage", "passages"), meeting.title),
        ok: true,
    });
    for hit in hits {
        let index = found.citations.len() + 1;
        let citation = AgentCitation {
            index,
            kind: "meeting".into(),
            id: meeting.id.clone(),
            title: meeting.title.clone(),
            source: match &hit.minute {
                Some(minute) => said_at(hit.stated_on, minute),
                None => format!("Meeting on {}", meeting.date),
            },
            excerpt: clean_excerpt(&hit.passage, EXCERPT),
            passage: hit.passage,
        };
        found.citations.push(citation);
    }
    // An order anywhere in the meeting holds all of it back, as in every other question.
    let flagged = super::flagged(vault, &[], &found.citations);
    found.flagged.extend(flagged);
    Ok(found)
}

const HIDDEN: &str = "This part of the conversation used a meeting that is locked now.";

/// Takes a locked meeting out of the conversations that cited it or were about it, all of each.
pub(crate) fn hide_locked(vault_root: &Path, id: &str) -> Result<(), String> {
    let _chats = chats();
    let cites = |c: &AgentCitation| c.kind == "meeting" && c.id == id;
    for mut thread in list_threads(vault_root) {
        let about = thread.meeting.as_deref() == Some(id);
        let used = |m: &super::ChatMessage| m.citations.iter().any(cites) && m.text != HIDDEN;
        if !thread.messages.iter().any(|m| used(m) || about && m.text != HIDDEN) {
            continue;
        }
        for message in &mut thread.messages {
            message.text = HIDDEN.into();
            message.drafts.clear();
            for citation in message.citations.iter_mut().filter(|c| cites(c)) {
                (citation.title, citation.source, citation.excerpt) = ("A locked meeting".into(), String::new(), String::new());
                citation.passage.clear();
            }
            for call in &mut message.tool_calls {
                call.summary = "A locked meeting".into();
            }
        }
        thread.title = "A locked meeting".into();
        save_thread(vault_root, &thread)?;
    }
    Ok(())
}
