//! Pure-Rust Proactive Alerts & Plug-and-Play Onboarding state engine for Mercury Brain.
//!
//! Zero fake alerts: every alert is computed from real local Markdown tasks, meetings,
//! Hindsight mental models, unlinked mention bridges, unlocked-note secret/prompt-injection
//! hygiene scans, and connector health.
//!
//! Security Invariant #5: AES-256-GCM locked notes (`note.locked == true`) are strictly
//! skipped and never scanned or referenced in proactive alerts.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::defense::{scan_prompt_threats, scrub_secrets};
use crate::format::{NoteItem, TaskItem, atomic_write};
use crate::hindsight::HindsightMentalModel;
use crate::index::MentionRecord;
use crate::meetings::MeetingRecord;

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
}

pub fn load_alerts_state(vault_root: &Path) -> AlertsPersistedState {
    let p = vault_root.join(ALERTS_STATE_PATH);
    fs::read(&p)
        .ok()
        .and_then(|b| serde_json::from_slice::<AlertsPersistedState>(&b).ok())
        .unwrap_or_default()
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
    let mut state = load_alerts_state(vault_root);
    state.preferences = prefs.clone();
    save_alerts_state(vault_root, &state)?;
    Ok(prefs)
}

pub fn dismiss_alert(vault_root: &Path, alert_id: &str) -> Result<AlertsPersistedState, String> {
    let mut state = load_alerts_state(vault_root);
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
    let mut state = load_alerts_state(vault_root);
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
    let mut state = load_alerts_state(vault_root);
    state.dismissed_ids.clear();
    state.snoozed_until.clear();
    save_alerts_state(vault_root, &state)?;
    Ok(state)
}

pub fn load_onboarding_state(vault_root: &Path) -> OnboardingState {
    let p = vault_root.join(ONBOARDING_STATE_PATH);
    fs::read(&p)
        .ok()
        .and_then(|b| serde_json::from_slice::<OnboardingState>(&b).ok())
        .unwrap_or_default()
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

pub fn evaluate_proactive_alerts(
    vault_root: &Path,
    ctx: &AlertEvalContext<'_>,
) -> ProactiveAlertsPayload {
    let now = Utc::now();
    let now_rfc = now.to_rfc3339();
    let today_iso = now.format("%Y-%m-%d").to_string();
    let state = load_alerts_state(vault_root);
    let prefs = state.preferences.clone();

    if !prefs.enabled {
        return ProactiveAlertsPayload {
            alerts: Vec::new(),
            unread_count: 0,
            critical_count: 0,
            attention_count: 0,
            dismissed_count: state.dismissed_ids.len(),
            snoozed_count: state.snoozed_until.len(),
            preferences: prefs,
            evaluated_at: now_rfc,
        };
    }

    let mut raw: Vec<ProactiveAlert> = Vec::new();

    // 1. Security hygiene: scan ONLY unlocked notes for accidental secrets or prompt-injection lures
    if prefs.security_alerts {
        for note in ctx.notes.iter().filter(|n| !n.locked) {
            let scrubbed = scrub_secrets(&note.body);
            if scrubbed.redacted_count > 0 {
                raw.push(ProactiveAlert {
                    id: format!("sec:secret:{}", note.id),
                    severity: "critical".into(),
                    category: "security".into(),
                    source_app: note
                        .source_app
                        .clone()
                        .unwrap_or_else(|| "mercury".into()),
                    title: format!("Unredacted secret detected in \"{}\"", note.title),
                    detail: format!(
                        "{} credential pattern(s) ({}) found in an unlocked local note. Lock it with AES-256-GCM or redact it.",
                        scrubbed.redacted_count,
                        scrubbed.classes.join(", ")
                    ),
                    action_label: "Open & Lock Note".into(),
                    action_kind: "open_note".into(),
                    target_id: Some(note.id.clone()),
                    secondary_id: None,
                    created_at: note.updated.clone(),
                });
                continue;
            }
            let threats = scan_prompt_threats(&note.body);
            if !threats.is_empty() {
                raw.push(ProactiveAlert {
                    id: format!("sec:inject:{}", note.id),
                    severity: "attention".into(),
                    category: "security".into(),
                    source_app: note
                        .source_app
                        .clone()
                        .unwrap_or_else(|| "mercury".into()),
                    title: format!("Prompt-injection pattern quarantined in \"{}\"", note.title),
                    detail: format!(
                        "Mercury's Prompt Defense detected {} untrusted instruction pattern(s) before LLM assembly.",
                        threats.len()
                    ),
                    action_label: "Inspect Note".into(),
                    action_kind: "open_note".into(),
                    target_id: Some(note.id.clone()),
                    secondary_id: None,
                    created_at: note.updated.clone(),
                });
            }
        }
    }

    // 2. OAuth connector errors (critical) & Plug-and-Play connection nudges (info)
    if prefs.connector_nudges {
        for (pid, pname, err) in ctx.oauth_errors {
            raw.push(ProactiveAlert {
                id: format!("conn:err:{pid}"),
                severity: "critical".into(),
                category: "connector".into(),
                source_app: pid.clone(),
                title: format!("{pname} sync needs re-authentication"),
                detail: err.clone(),
                action_label: format!("Reconnect {pname}"),
                action_kind: "open_connections".into(),
                target_id: Some(pid.clone()),
                secondary_id: None,
                created_at: now_rfc.clone(),
            });
        }

        if ctx.connected_oauth_count == 0 {
            raw.push(ProactiveAlert {
                id: "conn:nudge:google_workspace".into(),
                severity: "info".into(),
                category: "connector".into(),
                source_app: "google_gmail".into(),
                title: "Connect Gmail & Google Calendar in 1 click".into(),
                detail: "Stream real inbox threads and live calendar events directly into Today and your 3D Living Brain — Keychain-sealed, read-only.".into(),
                action_label: "Connect Apps".into(),
                action_kind: "open_connections".into(),
                target_id: Some("google_gmail".into()),
                secondary_id: None,
                created_at: now_rfc.clone(),
            });
        }

        if ctx.connected_mac_count == 0 {
            raw.push(ProactiveAlert {
                id: "conn:nudge:mac_local".into(),
                severity: "info".into(),
                category: "connector".into(),
                source_app: "apple_notes".into(),
                title: "Import Apple Notes, Obsidian & iMessage locally".into(),
                detail: "Read-only WAL snapshots keep your original Mac apps untouched while lighting up your Hindsight Knowledge Graph.".into(),
                action_label: "Sync Mac Apps".into(),
                action_kind: "open_connections".into(),
                target_id: Some("mac".into()),
                secondary_id: None,
                created_at: now_rfc.clone(),
            });
        }
    }

    // 3. Overdue, due-today, and urgent open tasks
    if prefs.overdue_task_alerts {
        for task in ctx
            .tasks
            .iter()
            .filter(|t| t.status != "done" && t.status != "cancelled")
        {
            let due_str = task.due.as_deref().unwrap_or("");
            let is_overdue = !due_str.is_empty() && due_str < today_iso.as_str();
            let is_due_today = !due_str.is_empty() && due_str == today_iso.as_str();
            let is_urgent = matches!(task.priority.as_str(), "urgent" | "high");

            if is_overdue || is_due_today || is_urgent {
                let severity = if is_overdue || task.priority == "urgent" {
                    "critical"
                } else {
                    "attention"
                };
                let timing = if is_overdue {
                    format!("Overdue since {due_str}")
                } else if is_due_today {
                    "Due today".to_string()
                } else if !due_str.is_empty() {
                    format!("Priority {} · due {due_str}", task.priority)
                } else {
                    format!("Priority {} task", task.priority)
                };
                raw.push(ProactiveAlert {
                    id: format!("task:due:{}", task.id),
                    severity: severity.into(),
                    category: "task_due".into(),
                    source_app: "apple_reminders".into(),
                    title: task.title.clone(),
                    detail: format!(
                        "{timing}{}",
                        task.assignee
                            .as_ref()
                            .map(|a| format!(" · owner {a}"))
                            .unwrap_or_default()
                    ),
                    action_label: "Complete Now".into(),
                    action_kind: "complete_task".into(),
                    target_id: Some(task.id.clone()),
                    secondary_id: None,
                    created_at: task.updated.clone(),
                });
            }
        }
    }

    // 4. Meetings with unresolved risks or open action items
    if prefs.meeting_prep_alerts {
        for mtg in ctx.meetings.iter().take(4) {
            let open_actions = mtg.action_items.iter().filter(|a| !a.done).count();
            if !mtg.risks.is_empty() || open_actions > 0 {
                let detail = if let Some(first_risk) = mtg.risks.first() {
                    format!(
                        "Risk flagged: {first_risk}{}",
                        if open_actions > 0 {
                            format!(" · {open_actions} open follow-up(s)")
                        } else {
                            String::new()
                        }
                    )
                } else {
                    format!("{open_actions} open follow-up action(s) from {}", mtg.date)
                };
                raw.push(ProactiveAlert {
                    id: format!("mtg:risk:{}", mtg.id),
                    severity: "attention".into(),
                    category: "meeting_risk".into(),
                    source_app: "google_calendar".into(),
                    title: format!("Prep & follow-up: {}", mtg.title),
                    detail,
                    action_label: "Generate Prep Brief".into(),
                    action_kind: "prep_meeting".into(),
                    target_id: Some(mtg.id.clone()),
                    secondary_id: Some(mtg.title.clone()),
                    created_at: mtg.updated.clone(),
                });
            }
        }
    }

    // 5. Hindsight mental model contradictions & attention flags
    if prefs.ontology_drift_alerts {
        for mm in ctx.mental_models {
            if !mm.contradictions.is_empty() || mm.status == "attention" {
                let detail = mm
                    .contradictions
                    .first()
                    .cloned()
                    .unwrap_or_else(|| mm.summary.clone());
                raw.push(ProactiveAlert {
                    id: format!("hs:drift:{}", mm.id),
                    severity: "attention".into(),
                    category: "ontology_drift".into(),
                    source_app: "mercury".into(),
                    title: format!("Hindsight alert: {}", mm.name),
                    detail,
                    action_label: "Inspect Model".into(),
                    action_kind: "open_graph".into(),
                    target_id: Some(mm.id.clone()),
                    secondary_id: None,
                    created_at: mm.refreshed_at.clone(),
                });
            }
        }
    }

    // 6. Top unlinked knowledge bridge
    if prefs.knowledge_bridge_alerts
        && let Some(bridge) = ctx.unlinked_mentions.first()
    {
        raw.push(ProactiveAlert {
            id: format!("bridge:{}:{}", bridge.source_note_id, bridge.target_note_id),
            severity: "info".into(),
            category: "knowledge_bridge".into(),
            source_app: "obsidian".into(),
            title: format!(
                "Unlinked synapse: {} → [[{}]]",
                bridge.source_title, bridge.target_title
            ),
            detail: format!(
                "\"{}\" mentions \"{}\" in prose. Link it to strengthen your Living Brain graph.",
                bridge.source_title, bridge.matched_text
            ),
            action_label: format!("Link [[{}]]", bridge.target_title),
            action_kind: "link_mention".into(),
            target_id: Some(bridge.target_note_id.clone()),
            secondary_id: Some(bridge.source_note_id.clone()),
            created_at: now_rfc.clone(),
        });
    }

    // Filter out dismissed & active snoozed alerts
    let active: Vec<ProactiveAlert> = raw
        .into_iter()
        .filter(|a| {
            !state.dismissed_ids.iter().any(|d| d == &a.id) && !is_snoozed(&state, &a.id, now)
        })
        .collect();

    let mut alerts = active;
    alerts.sort_by(|a, b| {
        severity_rank(&a.severity)
            .cmp(&severity_rank(&b.severity))
            .then_with(|| b.created_at.cmp(&a.created_at))
    });
    alerts.truncate(12);

    let critical_count = alerts.iter().filter(|a| a.severity == "critical").count();
    let attention_count = alerts.iter().filter(|a| a.severity == "attention").count();
    let unread_count = alerts.len();

    ProactiveAlertsPayload {
        alerts,
        unread_count,
        critical_count,
        attention_count,
        dismissed_count: state.dismissed_ids.len(),
        snoozed_count: state
            .snoozed_until
            .keys()
            .filter(|id| is_snoozed(&state, id, now))
            .count(),
        preferences: prefs,
        evaluated_at: now_rfc,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meetings::MeetingActionItem;
    use tempfile::tempdir;

    fn sample_note(id: &str, title: &str, body: &str, locked: bool) -> NoteItem {
        NoteItem {
            id: id.into(),
            path: format!("Notes/{title}.md"),
            title: title.into(),
            folder: "Notes".into(),
            category: "note".into(),
            tags: vec![],
            aliases: vec![],
            department: None,
            author: None,
            pinned: false,
            locked,
            encrypted_blob: None,
            source_app: None,
            source_ref: None,
            attachments: vec![],
            created: "2026-12-20T00:00:00Z".into(),
            updated: "2026-12-20T00:00:00Z".into(),
            body: body.into(),
            raw_markdown: body.into(),
            word_count: body.split_whitespace().count(),
            outgoing_links: vec![],
        }
    }

    #[test]
    fn proactive_alerts_detect_urgent_tasks_meeting_risks_and_connectors() {
        let dir = tempdir().expect("tempdir");
        let task = TaskItem {
            id: "t1".into(),
            path: "Tasks/t1.md".into(),
            title: "Confirm DORA floor".into(),
            status: "todo".into(),
            priority: "urgent".into(),
            assignee: Some("Tony".into()),
            due: Some("2026-12-01".into()),
            source: None,
            orb: None,
            tags: vec![],
            created: "2026-12-01T00:00:00Z".into(),
            updated: "2026-12-20T00:00:00Z".into(),
            body: "Check 42% margin".into(),
        };
        let mtg = MeetingRecord {
            id: "m1".into(),
            path: "Meetings/m1.md".into(),
            title: "Frankfurt Bank Sync".into(),
            date: "2026-12-20".into(),
            duration_minutes: 30,
            department: None,
            attendees: vec!["Claire".into()],
            summary: "Summary".into(),
            decisions: vec![],
            action_items: vec![MeetingActionItem {
                text: "Send redline".into(),
                owner: Some("claire".into()),
                due: None,
                done: false,
            }],
            risks: vec!["Legal delay".into()],
            ontology_candidates: vec![],
            transcript: "".into(),
            pushed_to: None,
            created: "2026-12-20T00:00:00Z".into(),
            updated: "2026-12-20T00:00:00Z".into(),
        };

        let payload = evaluate_proactive_alerts(
            dir.path(),
            &AlertEvalContext {
                notes: &[],
                tasks: &[task],
                meetings: &[mtg],
                unlinked_mentions: &[],
                mental_models: &[],
                connected_oauth_count: 0,
                connected_mac_count: 0,
                oauth_errors: &[],
            },
        );

        assert!(payload.alerts.iter().any(|a| a.id == "task:due:t1" && a.severity == "critical"));
        assert!(payload.alerts.iter().any(|a| a.id == "mtg:risk:m1" && a.severity == "attention"));
        assert!(payload.alerts.iter().any(|a| a.id == "conn:nudge:google_workspace"));
        assert!(payload.critical_count >= 1);
    }

    #[test]
    fn proactive_alerts_respect_dismiss_and_snooze_persistence() {
        let dir = tempdir().expect("tempdir");
        dismiss_alert(dir.path(), "conn:nudge:google_workspace").expect("dismiss");
        snooze_alert(dir.path(), "conn:nudge:mac_local", 120).expect("snooze");

        let payload = evaluate_proactive_alerts(
            dir.path(),
            &AlertEvalContext {
                notes: &[],
                tasks: &[],
                meetings: &[],
                unlinked_mentions: &[],
                mental_models: &[],
                connected_oauth_count: 0,
                connected_mac_count: 0,
                oauth_errors: &[],
            },
        );

        assert!(!payload.alerts.iter().any(|a| a.id == "conn:nudge:google_workspace"));
        assert!(!payload.alerts.iter().any(|a| a.id == "conn:nudge:mac_local"));
        assert_eq!(payload.dismissed_count, 1);
        assert_eq!(payload.snoozed_count, 1);

        restore_dismissed_alerts(dir.path()).expect("restore");
        let after = evaluate_proactive_alerts(
            dir.path(),
            &AlertEvalContext {
                notes: &[],
                tasks: &[],
                meetings: &[],
                unlinked_mentions: &[],
                mental_models: &[],
                connected_oauth_count: 0,
                connected_mac_count: 0,
                oauth_errors: &[],
            },
        );
        assert!(after.alerts.iter().any(|a| a.id == "conn:nudge:google_workspace"));
    }

    #[test]
    fn proactive_alerts_never_scan_locked_notes() {
        let dir = tempdir().expect("tempdir");
        let locked_secret_note = sample_note(
            "locked-1",
            "Private Vault Keys",
            "sk-ant-api03-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            true,
        );
        let payload = evaluate_proactive_alerts(
            dir.path(),
            &AlertEvalContext {
                notes: &[locked_secret_note],
                tasks: &[],
                meetings: &[],
                unlinked_mentions: &[],
                mental_models: &[],
                connected_oauth_count: 1,
                connected_mac_count: 1,
                oauth_errors: &[],
            },
        );
        assert!(payload.alerts.is_empty(), "Locked notes must never be scanned or surfaced in alerts");
    }

    #[test]
    fn onboarding_state_roundtrip_persists_to_disk() {
        let dir = tempdir().expect("tempdir");
        let initial = load_onboarding_state(dir.path());
        assert!(!initial.completed);
        let saved = save_onboarding_state(dir.path(), true, false, Some("on_device_only"))
            .expect("save onboarding");
        assert!(saved.completed);
        assert!(saved.completed_at.is_some());
        let reloaded = load_onboarding_state(dir.path());
        assert!(reloaded.completed);
        assert_eq!(reloaded.selected_posture, "on_device_only");
    }
}
