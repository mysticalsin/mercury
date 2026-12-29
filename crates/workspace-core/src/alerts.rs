//! Alerts, computed from the tasks, meetings, notes and connections that exist now. Locked
//! notes are never looked at.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::files::settings;
use crate::format::{NoteItem, TaskItem, atomic_write};
use crate::hindsight::HindsightMentalModel;
use crate::graph::MentionRecord;
use crate::insights::{counted, when};
use crate::meetings::MeetingRecord;
use crate::vault::due_date;

/// Open actions of older meetings are listed with the meeting, not raised as an alert.
const MEETING_DAYS: i64 = 30;
const MOST: usize = 50;

const ALERTS_STATE_PATH: &str = ".rain/alerts_state.json";
const ONBOARDING_STATE_PATH: &str = ".rain/onboarding.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertPreferences {
    pub enabled: bool,
    pub desktop_notifications: bool,
    pub overdue_task_alerts: bool,
    pub meeting_prep_alerts: bool,
    pub ontology_drift_alerts: bool,
    pub connector_nudges: bool,
    pub security_alerts: bool,
    pub knowledge_bridge_alerts: bool,
    pub quiet_hours_enabled: bool,
}

impl Default for AlertPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            desktop_notifications: true,
            overdue_task_alerts: true,
            meeting_prep_alerts: true,
            ontology_drift_alerts: true,
            connector_nudges: true,
            security_alerts: true,
            knowledge_bridge_alerts: true,
            quiet_hours_enabled: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertsPersistedState {
    #[serde(default)]
    pub preferences: AlertPreferences,
    #[serde(default)]
    pub dismissed_ids: Vec<String>,
    #[serde(default)]
    pub snoozed_until: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProactiveAlert {
    pub id: String,
    /// critical | attention | info
    pub severity: String,
    /// task_due | meeting_risk | ontology_drift | security | connector | knowledge_bridge
    pub category: String,
    /// Brand icon key (e.g. google_gmail, google_calendar, apple_notes, mercury, enterprise_brain)
    pub source_app: String,
    pub title: String,
    pub detail: String,
    pub action_label: String,
    /// complete_task | open_task | prep_meeting | open_graph | open_connections | open_onboarding | link_mention | open_note
    pub action_kind: String,
    pub target_id: Option<String>,
    pub secondary_id: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProactiveAlertsPayload {
    pub alerts: Vec<ProactiveAlert>,
    pub unread_count: usize,
    pub critical_count: usize,
    pub attention_count: usize,
    pub dismissed_count: usize,
    pub snoozed_count: usize,
    pub preferences: AlertPreferences,
    pub evaluated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingState {
    pub completed: bool,
    pub skipped: bool,
    pub completed_at: Option<String>,
    pub selected_posture: String,
}

impl Default for OnboardingState {
    fn default() -> Self {
        Self {
            completed: false,
            skipped: false,
            completed_at: None,
            selected_posture: "on_device_only".to_string(),
        }
    }
}

pub struct AlertEvalContext<'a> {
    pub notes: &'a [NoteItem],
    pub tasks: &'a [TaskItem],
    pub meetings: &'a [MeetingRecord],
    pub unlinked_mentions: &'a [MentionRecord],
    pub mental_models: &'a [HindsightMentalModel],
    pub connected_oauth_count: usize,
    pub connected_mac_count: usize,
    /// (provider_id, display_name, error_message)
    pub oauth_errors: &'a [(String, String, String)],
    /// The key file of an earlier version is still in the vault.
    pub old_key_file: bool,
    /// Locks and unlocks that did not finish.
    pub unfinished: &'a [crate::Problem],
}

pub fn load_alerts_state(vault_root: &Path) -> AlertsPersistedState {
    stored_alerts(vault_root).unwrap_or_default()
}

fn stored_alerts(vault_root: &Path) -> Result<AlertsPersistedState, String> {
    Ok(settings(&vault_root.join(ALERTS_STATE_PATH))?.unwrap_or_default())
}

pub fn save_alerts_state(vault_root: &Path, state: &AlertsPersistedState) -> Result<(), String> {
    let p = vault_root.join(ALERTS_STATE_PATH);
    let bytes = serde_json::to_vec_pretty(state).map_err(|e| e.to_string())?;
    atomic_write(&p, &bytes).map_err(|e| e.to_string())
}

pub fn update_alert_preferences(
    vault_root: &Path,
    prefs: AlertPreferences,
) -> Result<AlertPreferences, String> {
    let mut state = stored_alerts(vault_root)?;
    state.preferences = prefs.clone();
    save_alerts_state(vault_root, &state)?;
    Ok(prefs)
}

pub fn dismiss_alert(vault_root: &Path, alert_id: &str) -> Result<AlertsPersistedState, String> {
    let mut state = stored_alerts(vault_root)?;
    let trimmed = alert_id.trim();
    if !trimmed.is_empty() && !state.dismissed_ids.iter().any(|x| x == trimmed) {
        state.dismissed_ids.push(trimmed.to_string());
    }
    state.snoozed_until.remove(trimmed);
    save_alerts_state(vault_root, &state)?;
    Ok(state)
}

pub fn snooze_alert(
    vault_root: &Path,
    alert_id: &str,
    minutes: i64,
) -> Result<AlertsPersistedState, String> {
    let mut state = stored_alerts(vault_root)?;
    let trimmed = alert_id.trim();
    if !trimmed.is_empty() {
        let clamped = minutes.clamp(15, 60 * 24 * 7);
        let until = (Utc::now() + Duration::minutes(clamped)).to_rfc3339();
        state.snoozed_until.insert(trimmed.to_string(), until);
    }
    save_alerts_state(vault_root, &state)?;
    Ok(state)
}

pub fn restore_dismissed_alerts(vault_root: &Path) -> Result<AlertsPersistedState, String> {
    let mut state = stored_alerts(vault_root)?;
    state.dismissed_ids.clear();
    state.snoozed_until.clear();
    save_alerts_state(vault_root, &state)?;
    Ok(state)
}

pub fn load_onboarding_state(vault_root: &Path) -> OnboardingState {
    settings(&vault_root.join(ONBOARDING_STATE_PATH)).ok().flatten().unwrap_or_default()
}

pub fn save_onboarding_state(
    vault_root: &Path,
    completed: bool,
    skipped: bool,
    selected_posture: Option<&str>,
) -> Result<OnboardingState, String> {
    let mut state = load_onboarding_state(vault_root);
    state.completed = completed;
    state.skipped = skipped;
    state.completed_at = if completed {
        Some(Utc::now().to_rfc3339())
    } else {
        None
    };
    if let Some(p) = selected_posture
        && matches!(p, "on_device_only" | "cloud_enabled")
    {
        state.selected_posture = p.to_string();
    }
    let p = vault_root.join(ONBOARDING_STATE_PATH);
    let bytes = serde_json::to_vec_pretty(&state).map_err(|e| e.to_string())?;
    atomic_write(&p, &bytes).map_err(|e| e.to_string())?;
    Ok(state)
}

fn is_snoozed(state: &AlertsPersistedState, id: &str, now: DateTime<Utc>) -> bool {
    let Some(until_raw) = state.snoozed_until.get(id) else {
        return false;
    };
    DateTime::parse_from_rfc3339(until_raw)
        .map(|dt| dt.with_timezone(&Utc) > now)
        .unwrap_or(false)
}

fn severity_rank(s: &str) -> u8 {
    match s {
        "critical" => 0,
        "attention" => 1,
        _ => 2,
    }
}

pub fn evaluate_proactive_alerts(vault_root: &Path, ctx: &AlertEvalContext<'_>) -> ProactiveAlertsPayload {
    evaluate_proactive_alerts_on(Local::now().date_naive(), vault_root, ctx)
}

/// [`evaluate_proactive_alerts`] as of the day where the person is.
pub fn evaluate_proactive_alerts_on(today: NaiveDate, vault_root: &Path, ctx: &AlertEvalContext<'_>) -> ProactiveAlertsPayload {
    let now = Utc::now();
    let now_rfc = now.to_rfc3339();
    let state = load_alerts_state(vault_root);
    let prefs = state.preferences.clone();
    let mut alerts: Vec<ProactiveAlert> = Vec::new();

    if prefs.enabled && prefs.security_alerts {
        for note in ctx.notes.iter().filter(|n| !n.locked) {
            let source = note.source_app.clone().unwrap_or_else(|| "mercury".into());
            let found = &note.findings;
            if found.secrets > 0 {
                alerts.push(ProactiveAlert {
                    id: format!("sec:secret:{}", note.id),
                    severity: "critical".into(),
                    category: "security".into(),
                    source_app: source,
                    title: format!("{} contains a credential", note.title),
                    detail: format!("Found: {}. Remove it from the note, or lock the note.", found.classes.join(", ").replace('_', " ")),
                    action_label: "Open note".into(),
                    action_kind: "open_note".into(),
                    target_id: Some(note.id.clone()),
                    secondary_id: None,
                    created_at: note.updated.clone(),
                });
            } else if let Some(threat) = found.threats.first() {
                alerts.push(ProactiveAlert {
                    id: format!("sec:inject:{}", note.id),
                    severity: "attention".into(),
                    category: "security".into(),
                    source_app: source,
                    title: format!("{} tries to instruct an AI", note.title),
                    detail: format!("It contains {threat}. Ask leaves this note out, and connected assistants get a warning with it."),
                    action_label: "Open note".into(),
                    action_kind: "open_note".into(),
                    target_id: Some(note.id.clone()),
                    secondary_id: None,
                    created_at: note.updated.clone(),
                });
            }
        }
    }

    // Said whatever the settings: something a person asked to have locked is readable, or the
    // other way round.
    for problem in ctx.unfinished {
        let note = ctx.notes.iter().find(|n| n.path == problem.path);
        // The id says what is wrong, so that dismissing this one never hides another.
        let said = format!("{}\n{}\n{}", problem.path, problem.reason, note.map_or("", |n| &n.updated));
        alerts.push(ProactiveAlert {
            id: format!("security:unfinished:{}", &crate::lock::digest("", &said)[..32]),
            severity: "critical".into(),
            category: "security".into(),
            source_app: "mercury".into(),
            title: "A note was not fully locked or unlocked".into(),
            detail: problem.reason.clone(),
            action_label: "Open note".into(),
            action_kind: "open_note".into(),
            target_id: note.map(|n| n.id.clone()),
            secondary_id: None,
            created_at: now_rfc.clone(),
        });
    }

    if prefs.enabled && ctx.old_key_file {
        alerts.push(ProactiveAlert {
            id: "security:old_vault_key".into(),
            severity: "warning".into(),
            category: "connector".into(),
            source_app: "mercury".into(),
            title: "An old key file is still in this vault".into(),
            detail: "It can open secrets saved by earlier versions. Delete .rain/.vault_secret.key once every computer that uses this vault runs this version.".into(),
            action_label: "Open connections".into(),
            action_kind: "open_connections".into(),
            target_id: None,
            secondary_id: None,
            created_at: now_rfc.clone(),
        });
    }

    if prefs.enabled && prefs.connector_nudges {
        for (id, name, error) in ctx.oauth_errors {
            alerts.push(ProactiveAlert {
                id: format!("conn:err:{id}"),
                severity: "critical".into(),
                category: "connector".into(),
                source_app: id.clone(),
                title: format!("{name} stopped syncing"),
                detail: error.clone(),
                action_label: format!("Reconnect {name}"),
                action_kind: "open_connections".into(),
                target_id: Some(id.clone()),
                secondary_id: None,
                created_at: now_rfc.clone(),
            });
        }
        let nudges = [
            (ctx.connected_oauth_count, "conn:nudge:google_workspace", "google_gmail", "google_gmail", "Connect Gmail and Google Calendar", "Mercury can then answer from your mail and events. It only reads them."),
            (ctx.connected_mac_count, "conn:nudge:mac_local", "apple_notes", "mac", "Bring in Apple Notes, Reminders or Obsidian", "Mercury copies what you choose into this vault and never changes the originals."),
        ];
        for (connected, id, icon, target, title, detail) in nudges {
            if connected == 0 {
                alerts.push(ProactiveAlert {
                    id: id.into(),
                    severity: "info".into(),
                    category: "connector".into(),
                    source_app: icon.into(),
                    title: title.into(),
                    detail: detail.into(),
                    action_label: "Open connections".into(),
                    action_kind: "open_connections".into(),
                    target_id: Some(target.into()),
                    secondary_id: None,
                    created_at: now_rfc.clone(),
                });
            }
        }
    }

    if prefs.enabled && prefs.overdue_task_alerts {
        for task in ctx.tasks.iter().filter(|t| t.status != "done" && t.status != "cancelled") {
            let due = task.due.as_deref().and_then(due_date);
            let overdue = due.is_some_and(|d| d < today);
            let pressing = matches!(task.priority.as_str(), "urgent" | "high");
            if !overdue && due != Some(today) && !pressing {
                continue;
            }
            let mut detail = vec![due.map_or_else(|| "No due date".to_string(), |d| when(d, today))];
            if pressing {
                detail.push(format!("{} priority", task.priority));
            }
            detail.extend(task.assignee.clone());
            alerts.push(ProactiveAlert {
                // A new due date is a new alert, also when the old one was dismissed.
                id: format!("task:due:{}:{}", task.id, task.due.as_deref().unwrap_or("none")),
                severity: if overdue || task.priority == "urgent" { "critical" } else { "attention" }.into(),
                category: "task_due".into(),
                source_app: "mercury".into(),
                title: task.title.clone(),
                detail: detail.join(", "),
                action_label: "Mark done".into(),
                action_kind: "complete_task".into(),
                target_id: Some(task.id.clone()),
                secondary_id: None,
                created_at: task.updated.clone(),
            });
        }
    }

    if prefs.enabled && prefs.meeting_prep_alerts {
        for meeting in ctx.meetings {
            let recent = due_date(&meeting.date).is_some_and(|d| d >= today - Duration::days(MEETING_DAYS));
            let actions = meeting.action_items.iter().filter(|a| !a.done).count();
            if !recent || meeting.risks.is_empty() && actions == 0 {
                continue;
            }
            let mut detail = Vec::new();
            detail.extend(meeting.risks.first().map(|r| format!("Risk: {r}")));
            if actions > 0 {
                detail.push(counted(actions, "open action", "open actions"));
            }
            alerts.push(ProactiveAlert {
                id: format!("mtg:risk:{}", meeting.id),
                severity: "attention".into(),
                category: "meeting_risk".into(),
                source_app: "mercury".into(),
                title: format!("{}, {}", meeting.title, meeting.date),
                detail: detail.join(". "),
                action_label: "Prepare follow-up".into(),
                action_kind: "prep_meeting".into(),
                target_id: Some(meeting.id.clone()),
                secondary_id: Some(meeting.title.clone()),
                created_at: meeting.updated.clone(),
            });
        }
    }

    if prefs.enabled && prefs.ontology_drift_alerts {
        // Each risk once: many names stand beside one risk, and a meeting's alert may say it already.
        let mut said: std::collections::HashSet<String> = alerts.iter().filter(|a| a.category == "meeting_risk")
            .filter_map(|a| a.detail.strip_prefix("Risk: ")).map(str::to_string).collect();
        for model in ctx.mental_models {
            let new = model.open_risks.iter().find(|risk| {
                let risk = risk.trim_start_matches("Open risk: ");
                !said.iter().any(|told| told.starts_with(risk))
            });
            let Some(risk) = new else { continue };
            said.insert(risk.trim_start_matches("Open risk: ").to_string());
            alerts.push(ProactiveAlert {
                id: format!("hs:drift:{}", model.id),
                severity: "attention".into(),
                category: "ontology_drift".into(),
                source_app: "mercury".into(),
                title: format!("Open risk that names {}", model.name),
                detail: risk.clone(),
                action_label: "Show in graph".into(),
                action_kind: "open_graph".into(),
                target_id: Some(model.id.clone()),
                secondary_id: None,
                created_at: model.refreshed_at.clone(),
            });
        }
    }

    if prefs.enabled
        && prefs.knowledge_bridge_alerts
        && let Some(found) = ctx.unlinked_mentions.first()
    {
        alerts.push(ProactiveAlert {
            id: format!("bridge:{}:{}", found.source_note_id, found.target_note_id),
            severity: "info".into(),
            category: "knowledge_bridge".into(),
            source_app: "mercury".into(),
            title: format!("{} mentions {}", found.source_title, found.target_title),
            detail: "The mention is plain text. Make it a link to connect the two notes.".into(),
            action_label: "Make it a link".into(),
            action_kind: "link_mention".into(),
            target_id: Some(found.target_note_id.clone()),
            secondary_id: Some(found.source_note_id.clone()),
            created_at: now_rfc.clone(),
        });
    }

    alerts.retain(|a| !state.dismissed_ids.contains(&a.id) && !is_snoozed(&state, &a.id, now));
    alerts.sort_by(|a, b| severity_rank(&a.severity).cmp(&severity_rank(&b.severity)).then_with(|| b.created_at.cmp(&a.created_at)));
    let count = |severity: &str| alerts.iter().filter(|a| a.severity == severity).count();
    ProactiveAlertsPayload {
        unread_count: alerts.len(),
        critical_count: count("critical"),
        attention_count: count("attention"),
        dismissed_count: state.dismissed_ids.len(),
        snoozed_count: state.snoozed_until.keys().filter(|id| is_snoozed(&state, id, now)).count(),
        preferences: prefs,
        evaluated_at: now_rfc,
        alerts: alerts.into_iter().take(MOST).collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::vault::tests::{meeting, note, task};
    use tempfile::tempdir;

    struct Data {
        notes: Vec<NoteItem>,
        tasks: Vec<TaskItem>,
        meetings: Vec<MeetingRecord>,
        connected: usize,
    }

    fn alerts(dir: &Path, data: &Data) -> ProactiveAlertsPayload {
        let ctx = AlertEvalContext {
            notes: &data.notes,
            tasks: &data.tasks,
            meetings: &data.meetings,
            unlinked_mentions: &[],
            mental_models: &[],
            connected_oauth_count: data.connected,
            connected_mac_count: data.connected,
            oauth_errors: &[],
            old_key_file: false,
            unfinished: &[],
        };
        evaluate_proactive_alerts_on("2026-03-09".parse().unwrap(), dir, &ctx)
    }

    fn data() -> Data {
        Data { notes: vec![], tasks: vec![], meetings: vec![], connected: 1 }
    }

    #[test]
    fn alerts_say_only_what_is_in_the_vault() {
        let dir = tempdir().unwrap();
        assert!(alerts(dir.path(), &data()).alerts.is_empty());
        let mut recent = meeting("new", "Review", "Action: Send it\nRisk: Late\n");
        recent.date = "2026-03-01".into();
        let mut old = recent.clone();
        (old.id, old.date) = ("old".into(), "2025-03-01".into());
        let tasks = vec![task("late", "todo", Some("2026-03-08")), task("today", "todo", Some("2026-03-09")), task("next", "todo", Some("2026-03-10")), task("done", "done", Some("2026-01-01"))];
        let found = alerts(dir.path(), &Data { tasks, meetings: vec![recent, old], ..data() });
        let seen: Vec<_> = found.alerts.iter().map(|a| (a.id.as_str(), a.severity.as_str(), a.detail.as_str(), a.source_app.as_str())).collect();
        assert_eq!(seen, [
            ("task:due:late:2026-03-08", "critical", "Due yesterday", "mercury"),
            ("task:due:today:2026-03-09", "attention", "Due today", "mercury"),
            ("mtg:risk:new", "attention", "Risk: Late. 1 open action", "mercury"),
        ]);
        assert_eq!((found.unread_count, found.critical_count, found.attention_count), (3, 1, 2));
    }

    #[test]
    fn one_open_risk_is_one_alert_and_nothing_disagrees() {
        let dir = tempdir().unwrap();
        let mut review = meeting("m", "Review", "Camille Roy and Alpine Bank met.\nRisk: Two consultants are not available\n");
        review.date = "2026-03-01".into();
        review.attendees = vec!["Camille Roy".into(), "Jonas".into()];
        let notes = [note("a", "Plan", "Camille Roy and Alpine Bank. Jonas is busy."), note("b", "Log", "Camille Roy called Alpine Bank. Ask @Jonas.")];
        let models = crate::build_hindsight_graph(dir.path(), dir.path(), &notes, std::slice::from_ref(&review), &[], &[], &[], "2026-03-09".parse().unwrap()).mental_models;
        assert!(models.len() > 1, "{}", models.len());
        let ctx = AlertEvalContext { notes: &[], tasks: &[], meetings: std::slice::from_ref(&review), unlinked_mentions: &[], mental_models: &models, connected_oauth_count: 1, connected_mac_count: 1, oauth_errors: &[], old_key_file: false, unfinished: &[] };
        let found = evaluate_proactive_alerts_on("2026-03-09".parse().unwrap(), dir.path(), &ctx).alerts;
        let said: Vec<_> = found.iter().filter(|a| a.detail.contains("consultants")).collect();
        assert_eq!(said.len(), 1, "{found:?}");
        assert!(found.iter().all(|a| !a.title.contains("disagree")), "{found:?}");
    }

    #[test]
    fn counts_cover_alerts_beyond_the_list() {
        let dir = tempdir().unwrap();
        let tasks = (0..70).map(|i| task(&i.to_string(), "todo", Some("2026-03-01"))).collect();
        let found = alerts(dir.path(), &Data { tasks, ..data() });
        assert_eq!((found.alerts.len(), found.unread_count, found.critical_count), (MOST, 70, 70));
    }

    #[test]
    fn dismissed_and_snoozed_alerts_stay_away_until_restored() {
        let dir = tempdir().unwrap();
        let data = Data { connected: 0, ..data() };
        dismiss_alert(dir.path(), "conn:nudge:google_workspace").unwrap();
        snooze_alert(dir.path(), "conn:nudge:mac_local", 120).unwrap();
        let found = alerts(dir.path(), &data);
        assert!(found.alerts.is_empty());
        assert_eq!((found.dismissed_count, found.snoozed_count), (1, 1));
        restore_dismissed_alerts(dir.path()).unwrap();
        assert_eq!(alerts(dir.path(), &data).alerts.len(), 2);
        update_alert_preferences(dir.path(), AlertPreferences { enabled: false, ..Default::default() }).unwrap();
        assert!(alerts(dir.path(), &data).alerts.is_empty());
    }

    #[test]
    fn locked_notes_are_never_looked_at() {
        let dir = tempdir().unwrap();
        let open = note("a", "Keys", "sk-ant-api03-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
        let mut locked = open.clone();
        locked.locked = true;
        assert_eq!(alerts(dir.path(), &Data { notes: vec![open], ..data() }).alerts[0].severity, "critical");
        assert!(alerts(dir.path(), &Data { notes: vec![locked], ..data() }).alerts.is_empty());
    }

    #[test]
    fn onboarding_state_is_kept() {
        let dir = tempdir().unwrap();
        assert!(!load_onboarding_state(dir.path()).completed);
        assert!(save_onboarding_state(dir.path(), true, false, Some("on_device_only")).unwrap().completed_at.is_some());
        let again = load_onboarding_state(dir.path());
        assert!(again.completed && again.selected_posture == "on_device_only");
    }

    #[test]
    fn a_state_that_cannot_be_read_is_not_replaced() {
        let dir = tempdir().unwrap();
        let path = dir.path().join(ALERTS_STATE_PATH);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{\"dismissedIds\": [\"a\", \"").unwrap();
        assert!(dismiss_alert(dir.path(), "b").is_err() && snooze_alert(dir.path(), "b", 60).is_err() && update_alert_preferences(dir.path(), Default::default()).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{\"dismissedIds\": [\"a\", \"");
        assert!(restore_dismissed_alerts(dir.path()).is_err());
        fs::remove_file(&path).unwrap();
        assert_eq!(dismiss_alert(dir.path(), "b").unwrap().dismissed_ids, ["b"]);
    }
}
