//! Cards for the overview, each computed from something that is in the vault now.

use chrono::{Duration, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::format::{NoteItem, TaskItem};
use crate::graph::{MentionRecord, at_least};
use crate::meetings::MeetingRecord;
use crate::vault::due_date;

/// How far ahead a due date counts as soon.
const SOON_DAYS: i64 = 3;
const PER_KIND: usize = 3;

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
    /// Open tasks that are overdue or due within three days.
    pub due_soon_count: usize,
    /// Notes and meetings with a department that were not sent to it yet.
    pub unpushed_enterprise_count: usize,
    pub meeting_actions_count: usize,
    pub unlinked_bridges_count: usize,
    pub insights: Vec<ProactiveInsight>,
}

fn open(task: &TaskItem) -> bool {
    task.status != "done" && task.status != "cancelled"
}

pub(crate) fn when(due: NaiveDate, today: NaiveDate) -> String {
    match (due - today).num_days() {
        0 => "Due today".into(),
        1 => "Due tomorrow".into(),
        -1 => "Due yesterday".into(),
        days if days < 0 => format!("{} days overdue", -days),
        _ => format!("Due {due}"),
    }
}

pub(crate) fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `connected` is whether this vault is signed in to a department brain.
pub fn generate_proactive_insights(
    notes: &[NoteItem],
    tasks: &[TaskItem],
    meetings: &[MeetingRecord],
    unlinked: &[MentionRecord],
    connected: bool,
) -> DailyBrief {
    brief_on(Local::now().date_naive(), notes, tasks, meetings, unlinked, connected)
}

pub(crate) fn brief_on(today: NaiveDate, notes: &[NoteItem], tasks: &[TaskItem], meetings: &[MeetingRecord], unlinked: &[MentionRecord], connected: bool) -> DailyBrief {
    let mut insights = Vec::new();
    let card = |id: String, kind: &str, urgency: &str, title: String, detail: String, action: &str, tab: &str, item: &str| ProactiveInsight {
        id,
        kind: kind.into(),
        urgency: urgency.into(),
        title,
        detail,
        action_label: action.into(),
        target_tab: tab.into(),
        item_id: Some(item.into()),
    };

    let mut due: Vec<(NaiveDate, &TaskItem)> = tasks
        .iter()
        .filter(|t| open(t))
        .filter_map(|t| Some((t.due.as_deref().and_then(due_date)?, t)))
        .filter(|(date, _)| *date <= today + Duration::days(SOON_DAYS))
        .collect();
    due.sort_by_key(|(date, t)| (*date, t.title.clone()));
    for (date, t) in due.iter().take(PER_KIND) {
        let urgency = if *date <= today || matches!(t.priority.as_str(), "urgent" | "high") { "high" } else { "medium" };
        insights.push(card(format!("ins_task_{}", t.id), "deadline", urgency, t.title.clone(), when(*date, today), "Open task", "tasks", &t.id));
    }

    let flagged: Vec<&NoteItem> = notes.iter().filter(|n| !n.locked && !n.findings.threats.is_empty()).collect();
    for n in flagged.iter().take(PER_KIND) {
        let detail = format!("It contains text that tries to instruct an AI: {}.", n.findings.threats[0]);
        insights.push(card(format!("ins_sec_{}", n.id), "security", "high", format!("Check {}", n.title), detail, "Open note", "notes", &n.id));
    }

    let mut meeting_actions_count = 0;
    for m in meetings {
        let actions: Vec<_> = m.action_items.iter().filter(|a| !a.done).collect();
        meeting_actions_count += actions.len();
        if !actions.is_empty() && insights.iter().filter(|i| i.kind == "meeting_followup").count() < PER_KIND {
            let title = format!("{} from {}", counted(actions.len(), "open action", "open actions"), m.title);
            let detail = actions[0].text.chars().take(120).collect();
            insights.push(card(format!("ins_mtg_{}", m.id), "meeting_followup", "medium", title, detail, "Open meeting", "meetings", &m.id));
        }
    }

    let mut unpushed_enterprise_count = 0;
    if connected {
        let ready = notes.iter().filter(|n| !n.locked && n.pushed_to.is_none()).filter_map(|n| Some((n.department.as_ref()?, "note", &n.id, &n.title)));
        let ready = ready.chain(meetings.iter().filter(|m| m.pushed_to.is_none()).filter_map(|m| Some((m.department.as_ref()?, "meeting", &m.id, &m.title))));
        for (department, kind, id, title) in ready {
            unpushed_enterprise_count += 1;
            if unpushed_enterprise_count <= PER_KIND {
                let detail = format!("This {kind} belongs to {department} and has not been sent there.");
                insights.push(card(format!("ins_push_{id}"), "enterprise_push", "low", title.clone(), detail, "Review", "gateway", id));
            }
        }
    }

    if let Some(first) = unlinked.first() {
        let title = at_least(unlinked.len(), "mention could be a link", "mentions could be links");
        let detail = format!("{} mentions {} without linking to it.", first.source_title, first.target_title);
        insights.push(card(format!("ins_link_{}", first.source_note_id), "knowledge_bridge", "low", title, detail, "Show in graph", "graph", &first.target_note_id));
    }

    let mut parts = Vec::new();
    if !due.is_empty() {
        parts.push(counted(due.len(), "task due soon", "tasks due soon"));
    }
    if meeting_actions_count > 0 {
        parts.push(counted(meeting_actions_count, "open meeting action", "open meeting actions"));
    }
    if unpushed_enterprise_count > 0 {
        parts.push(counted(unpushed_enterprise_count, "item to send to a department", "items to send to a department"));
    }
    if !flagged.is_empty() {
        parts.push(counted(flagged.len(), "note to check", "notes to check"));
    }
    DailyBrief {
        generated_at: Utc::now().to_rfc3339(),
        headline: if parts.is_empty() { "Nothing is due and no action is open.".into() } else { parts.join(", ") },
        due_soon_count: due.len(),
        unpushed_enterprise_count,
        meeting_actions_count,
        unlinked_bridges_count: unlinked.len(),
        insights,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::tests::{meeting, note, task};

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn an_empty_vault_has_no_cards_and_no_numbers() {
        let brief = generate_proactive_insights(&[], &[], &[], &[], true);
        assert!(brief.insights.is_empty());
        assert_eq!(brief.due_soon_count + brief.unpushed_enterprise_count + brief.meeting_actions_count + brief.unlinked_bridges_count, 0);
        assert_eq!(brief.headline, "Nothing is due and no action is open.");
    }

    #[test]
    fn only_open_tasks_with_a_near_date_are_due_soon() {
        let mut urgent = task("urgent", "todo", None);
        urgent.priority = "urgent".into();
        let tasks = [
            task("late", "todo", Some("2026-03-07")),
            task("soon", "in-progress", Some("2026-03-12")),
            task("later", "todo", Some("2026-03-13")),
            task("done", "done", Some("2026-03-01")),
            urgent,
        ];
        let brief = brief_on(day("2026-03-09"), &[], &tasks, &[], &[], false);
        assert_eq!(brief.due_soon_count, 2);
        let cards: Vec<_> = brief.insights.iter().map(|i| (i.item_id.as_deref().unwrap(), i.detail.as_str())).collect();
        assert_eq!(cards, [("late", "2 days overdue"), ("soon", "Due 2026-03-12")]);
    }

    #[test]
    fn departments_count_only_when_signed_in_and_not_sent() {
        let mut ready = note("a", "Plan", "text #rfp");
        ready.department = Some("Sales".into());
        let mut sent = ready.clone();
        sent.pushed_to = Some("Sales".into());
        let tagged = note("b", "Tagged", "#rfp #playbook");
        let notes = [ready, sent, tagged];
        assert_eq!(generate_proactive_insights(&notes, &[], &[], &[], true).unpushed_enterprise_count, 1);
        assert_eq!(generate_proactive_insights(&notes, &[], &[], &[], false).unpushed_enterprise_count, 0);
    }

    #[test]
    fn finished_actions_do_not_count() {
        let m = meeting("m", "Review", "Action: Send it\n- [x] Done already\n");
        let brief = generate_proactive_insights(&[], &[], &[m], &[], false);
        assert_eq!((brief.meeting_actions_count, brief.headline.as_str()), (1, "1 open meeting action"));
    }
}
