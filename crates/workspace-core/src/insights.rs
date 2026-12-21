//! Halos Pro Proactive Insights & Daily Brief Engine.
//! Scans local notes, meetings, tasks, unlinked mentions, and security findings
//! to surface high-signal actionable cards without asking.

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::defense::scan_prompt_threats;
use crate::format::{NoteItem, TaskItem};
use crate::index::MentionRecord;
use crate::meetings::MeetingRecord;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProactiveInsight {
    pub id: String,
    /// deadline | enterprise_push | meeting_followup | knowledge_bridge | security
    pub kind: String,
    /// high | medium | low
    pub urgency: String,
    pub title: String,
    pub detail: String,
    pub action_label: String,
    pub target_tab: String,
    pub item_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyBrief {
    pub generated_at: String,
    pub headline: String,
    pub due_soon_count: usize,
    pub unpushed_enterprise_count: usize,
    pub meeting_actions_count: usize,
    pub unlinked_bridges_count: usize,
    pub insights: Vec<ProactiveInsight>,
}

pub fn generate_proactive_insights(
    notes: &[NoteItem],
    tasks: &[TaskItem],
    meetings: &[MeetingRecord],
    unlinked: &[MentionRecord],
) -> DailyBrief {
    let mut insights = Vec::new();
    let today = Utc::now().format("%Y-%m-%d").to_string();

    // 1. Deadlines & open high-priority tasks
    let mut due_soon_count = 0usize;
    for t in tasks {
        if t.status == "done" || t.status == "cancelled" {
            continue;
        }
        let urgent_due = t
            .due
            .as_deref()
            .map(|d| d <= today.as_str() || t.priority == "urgent" || t.priority == "high")
            .unwrap_or(t.priority == "urgent");
        if urgent_due {
            due_soon_count += 1;
            if insights.len() < 3 {
                insights.push(ProactiveInsight {
                    id: format!("ins_task_{}", t.id),
                    kind: "deadline".into(),
                    urgency: if t.priority == "urgent" || t.priority == "high" {
                        "high"
                    } else {
                        "medium"
                    }
                    .into(),
                    title: t.title.clone(),
                    detail: format!(
                        "Priority: {}{}",
                        t.priority,
                        t.due
                            .as_deref()
                            .map(|d| format!(" · Due {d}"))
                            .unwrap_or_default()
                    ),
                    action_label: "Open Tasks".into(),
                    target_tab: "tasks".into(),
                    item_id: Some(t.id.clone()),
                });
            }
        }
    }

    // 2. High-value department notes ready to push via Privacy Firewall
    let mut unpushed_enterprise_count = 0usize;
    for n in notes {
        if n.locked {
            continue;
        }
        let has_dept = n.department.is_some()
            || n.tags.iter().any(|t| {
                matches!(
                    t.to_ascii_lowercase().as_str(),
                    "rfp" | "playbook" | "decision" | "dora" | "enterprise" | "client"
                )
            });
        if has_dept {
            unpushed_enterprise_count += 1;
            if insights.iter().filter(|i| i.kind == "enterprise_push").count() < 2 {
                insights.push(ProactiveInsight {
                    id: format!("ins_push_{}", n.id),
                    kind: "enterprise_push".into(),
                    urgency: "medium".into(),
                    title: format!("Ready for Enterprise: {}", n.title),
                    detail: format!(
                        "{} · {} words in {}",
                        n.department.as_deref().unwrap_or("Cross-Department"),
                        n.word_count,
                        n.folder
                    ),
                    action_label: "Review & Push".into(),
                    target_tab: "gateway".into(),
                    item_id: Some(n.id.clone()),
                });
            }
        }
    }

    // 3. Unfinished meeting action items
    let mut meeting_actions_count = 0usize;
    for m in meetings {
        let open_actions: Vec<_> = m.action_items.iter().filter(|a| !a.done).collect();
        meeting_actions_count += open_actions.len();
        if !open_actions.is_empty() && insights.iter().filter(|i| i.kind == "meeting_followup").count() < 2 {
            let count = open_actions.len();
            let noun = if count == 1 { "follow-up" } else { "follow-ups" };
            insights.push(ProactiveInsight {
                id: format!("ins_mtg_{}", m.id),
                kind: "meeting_followup".into(),
                urgency: "high".into(),
                title: format!("{count} {noun} from {}", m.title),
                detail: open_actions[0].text.chars().take(120).collect(),
                action_label: "Open Meeting".into(),
                target_tab: "meetings".into(),
                item_id: Some(m.id.clone()),
            });
        }
    }

    // 4. Unlinked knowledge bridges
    if let Some(first_unlinked) = unlinked.first() {
        let count = unlinked.len();
        let noun = if count == 1 { "mention" } else { "mentions" };
        insights.push(ProactiveInsight {
            id: format!("ins_link_{}", first_unlinked.source_note_id),
            kind: "knowledge_bridge".into(),
            urgency: "low".into(),
            title: format!("{count} unlinked {noun} found"),
            detail: format!(
                "{} references '{}' without a [[wikilink]].",
                first_unlinked.source_title, first_unlinked.target_title
            ),
            action_label: "Connect Graph".into(),
            target_tab: "graph".into(),
            item_id: Some(first_unlinked.target_note_id.clone()),
        });
    }

    // 5. Security / prompt injection scan on imported content
    for n in notes.iter().filter(|n| !n.locked).take(30) {
        let findings = scan_prompt_threats(&n.body);
        if !findings.is_empty() {
            insights.push(ProactiveInsight {
                id: format!("ins_sec_{}", n.id),
                kind: "security".into(),
                urgency: "high".into(),
                title: format!("Memory Defense flag in {}", n.title),
                detail: format!("{} ({})", findings[0].title, findings[0].rule_id),
                action_label: "Inspect Note".into(),
                target_tab: "notes".into(),
                item_id: Some(n.id.clone()),
            });
            break;
        }
    }

    let plural = |n: usize, one: &str, many: &str| {
        if n == 1 { format!("{n} {one}") } else { format!("{n} {many}") }
    };
    let headline = format!(
        "{}, {}, {}",
        plural(due_soon_count, "priority task", "priority tasks"),
        plural(unpushed_enterprise_count, "enterprise-ready note", "enterprise-ready notes"),
        plural(meeting_actions_count, "meeting action", "meeting actions"),
    );

    DailyBrief {
        generated_at: Utc::now().to_rfc3339(),
        headline,
        due_soon_count,
        unpushed_enterprise_count,
        meeting_actions_count,
        unlinked_bridges_count: unlinked.len(),
        insights,
    }
}
