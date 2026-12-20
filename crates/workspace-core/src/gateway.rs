//! Enterprise Department Routing Rules & Apple Notes Smart Folders.
//! Persisted cleanly under `.rain/routing_rules.json` and `.rain/smart_folders.json`.
//! Strictly matches notes and meetings against ONLY the caller's authorized Enterprise
//! department brain IDs so cross-department routing leaks are impossible.

use std::fs;
use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::format::NoteItem;
use crate::meetings::MeetingRecord;

const RULES_PATH: &str = ".rain/routing_rules.json";
const SMART_FOLDERS_PATH: &str = ".rain/smart_folders.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepartmentRoutingRule {
    pub id: String,
    pub name: String,
    /// folder | tag | source | keyword | department
    pub match_field: String,
    pub match_value: String,
    pub target_brain_id: String,
    pub target_label: String,
    #[serde(default = "default_mode")]
    pub push_mode: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRoutingRuleInput {
    pub name: String,
    pub match_field: String,
    pub match_value: String,
    pub target_brain_id: String,
    pub target_label: String,
    #[serde(default = "default_mode")]
    pub push_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingSuggestion {
    pub item_kind: String, // note | meeting
    pub item_id: String,
    pub item_title: String,
    pub folder: String,
    pub target_brain_id: String,
    pub target_label: String,
    pub matched_rule: String,
    pub push_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartFolder {
    pub id: String,
    pub name: String,
    pub icon: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub source_app: Option<String>,
    #[serde(default)]
    pub department: Option<String>,
    #[serde(default)]
    pub pinned_only: bool,
    #[serde(default)]
    pub has_checklist: bool,
}

fn default_mode() -> String {
    "meeting_notes".into()
}

fn default_true() -> bool {
    true
}

pub fn load_routing_rules(vault_root: &Path) -> Vec<DepartmentRoutingRule> {
    let p = vault_root.join(RULES_PATH);
    fs::read(&p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save_routing_rules(vault_root: &Path, rules: &[DepartmentRoutingRule]) -> Result<(), String> {
    let p = vault_root.join(RULES_PATH);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating .rain dir: {e}"))?;
    }
    let bytes = serde_json::to_vec_pretty(rules).map_err(|e| e.to_string())?;
    fs::write(&p, bytes).map_err(|e| e.to_string())
}

pub fn add_routing_rule(
    vault_root: &Path,
    input: CreateRoutingRuleInput,
) -> Result<DepartmentRoutingRule, String> {
    let name = input.name.trim();
    let val = input.match_value.trim();
    if name.is_empty() || val.is_empty() || input.target_brain_id.trim().is_empty() {
        return Err("Rule name, match value, and target department brain are required.".into());
    }
    let field = match input.match_field.trim().to_ascii_lowercase().as_str() {
        "folder" | "tag" | "source" | "keyword" | "department" => {
            input.match_field.trim().to_ascii_lowercase()
        }
        _ => return Err("matchField must be folder, tag, source, keyword, or department.".into()),
    };
    let rule = DepartmentRoutingRule {
        id: format!("rule_{}", &Uuid::new_v4().simple().to_string()[..8]),
        name: name.to_string(),
        match_field: field,
        match_value: val.to_string(),
        target_brain_id: input.target_brain_id.trim().to_string(),
        target_label: input.target_label.trim().to_string(),
        push_mode: input.push_mode,
        enabled: true,
        created_at: Utc::now().to_rfc3339(),
    };
    let mut rules = load_routing_rules(vault_root);
    rules.push(rule.clone());
    save_routing_rules(vault_root, &rules)?;
    Ok(rule)
}

pub fn delete_routing_rule(vault_root: &Path, id: &str) -> Result<bool, String> {
    let mut rules = load_routing_rules(vault_root);
    let before = rules.len();
    rules.retain(|r| r.id != id);
    if rules.len() == before {
        return Ok(false);
    }
    save_routing_rules(vault_root, &rules)?;
    Ok(true)
}

fn matches_note(rule: &DepartmentRoutingRule, note: &NoteItem) -> bool {
    if !rule.enabled || note.locked {
        return false;
    }
    let needle = rule.match_value.to_ascii_lowercase();
    match rule.match_field.as_str() {
        "folder" => note.folder.to_ascii_lowercase().contains(&needle),
        "tag" => note
            .tags
            .iter()
            .any(|t| t.trim_start_matches('#').eq_ignore_ascii_case(needle.trim_start_matches('#'))),
        "source" => note
            .source_app
            .as_deref()
            .map(|s| s.eq_ignore_ascii_case(&needle))
            .unwrap_or(false),
        "department" => note
            .department
            .as_deref()
            .map(|d| d.to_ascii_lowercase().contains(&needle))
            .unwrap_or(false),
        "keyword" => {
            note.title.to_ascii_lowercase().contains(&needle)
                || note.body.to_ascii_lowercase().contains(&needle)
        }
        _ => false,
    }
}

fn matches_meeting(rule: &DepartmentRoutingRule, m: &MeetingRecord) -> bool {
    if !rule.enabled {
        return false;
    }
    let needle = rule.match_value.to_ascii_lowercase();
    match rule.match_field.as_str() {
        "folder" => needle == "meetings",
        "source" => needle == "meeting" || needle == "meetings",
        "department" => m
            .department
            .as_deref()
            .map(|d| d.to_ascii_lowercase().contains(&needle))
            .unwrap_or(false),
        "keyword" | "tag" => {
            m.title.to_ascii_lowercase().contains(&needle)
                || m.transcript.to_ascii_lowercase().contains(&needle)
        }
        _ => false,
    }
}

/// Evaluates routing rules + natural department name matching against ONLY authorized target brain IDs.
pub fn compute_routing_suggestions(
    rules: &[DepartmentRoutingRule],
    authorized_targets: &[(String, String)], // (brain_id, label)
    notes: &[NoteItem],
    meetings: &[MeetingRecord],
    already_pushed_note_ids: &[String],
) -> Vec<RoutingSuggestion> {
    if authorized_targets.is_empty() {
        return Vec::new();
    }
    let auth_set: std::collections::HashSet<&str> =
        authorized_targets.iter().map(|(id, _)| id.as_str()).collect();
    let pushed_set: std::collections::HashSet<&str> =
        already_pushed_note_ids.iter().map(|s| s.as_str()).collect();

    let mut out = Vec::new();

    for note in notes {
        if note.locked || pushed_set.contains(note.id.as_str()) {
            continue;
        }
        if let Some(rule) = rules
            .iter()
            .find(|r| auth_set.contains(r.target_brain_id.as_str()) && matches_note(r, note))
        {
            out.push(RoutingSuggestion {
                item_kind: "note".into(),
                item_id: note.id.clone(),
                item_title: note.title.clone(),
                folder: note.folder.clone(),
                target_brain_id: rule.target_brain_id.clone(),
                target_label: rule.target_label.clone(),
                matched_rule: rule.name.clone(),
                push_mode: rule.push_mode.clone(),
            });
            continue;
        }
        // Fallback: match note.department against an authorized target label
        if let Some(dept) = note.department.as_deref() {
            let dlow = dept.to_ascii_lowercase();
            if let Some((bid, blabel)) = authorized_targets.iter().find(|(_, lbl)| {
                let l = lbl.to_ascii_lowercase();
                l.contains(&dlow) || dlow.contains(&l)
            }) {
                out.push(RoutingSuggestion {
                    item_kind: "note".into(),
                    item_id: note.id.clone(),
                    item_title: note.title.clone(),
                    folder: note.folder.clone(),
                    target_brain_id: bid.clone(),
                    target_label: blabel.clone(),
                    matched_rule: format!("Department match ({dept})"),
                    push_mode: "meeting_notes".into(),
                });
            }
        }
    }

    for mtg in meetings {
        if mtg.pushed_to.is_some() {
            continue;
        }
        if let Some(rule) = rules
            .iter()
            .find(|r| auth_set.contains(r.target_brain_id.as_str()) && matches_meeting(r, mtg))
        {
            out.push(RoutingSuggestion {
                item_kind: "meeting".into(),
                item_id: mtg.id.clone(),
                item_title: mtg.title.clone(),
                folder: "Meetings".into(),
                target_brain_id: rule.target_brain_id.clone(),
                target_label: rule.target_label.clone(),
                matched_rule: rule.name.clone(),
                push_mode: rule.push_mode.clone(),
            });
            continue;
        }
        if let Some(dept) = mtg.department.as_deref() {
            let dlow = dept.to_ascii_lowercase();
            if let Some((bid, blabel)) = authorized_targets.iter().find(|(_, lbl)| {
                let l = lbl.to_ascii_lowercase();
                l.contains(&dlow) || dlow.contains(&l)
            }) {
                out.push(RoutingSuggestion {
                    item_kind: "meeting".into(),
                    item_id: mtg.id.clone(),
                    item_title: mtg.title.clone(),
                    folder: "Meetings".into(),
                    target_brain_id: bid.clone(),
                    target_label: blabel.clone(),
                    matched_rule: format!("Department match ({dept})"),
                    push_mode: "meeting_notes".into(),
                });
            }
        }
    }

    out
}

pub fn load_smart_folders(vault_root: &Path) -> Vec<SmartFolder> {
    let p = vault_root.join(SMART_FOLDERS_PATH);
    if let Ok(bytes) = fs::read(&p)
        && let Ok(list) = serde_json::from_slice::<Vec<SmartFolder>>(&bytes)
        && !list.is_empty()
    {
        return list;
    }
    vec![
        SmartFolder {
            id: "sf_checklists".into(),
            name: "Checklists".into(),
            icon: "check-square".into(),
            tags: vec![],
            source_app: None,
            department: None,
            pinned_only: false,
            has_checklist: true,
        },
        SmartFolder {
            id: "sf_apple_imports".into(),
            name: "Synced from Mac".into(),
            icon: "laptop".into(),
            tags: vec![],
            source_app: Some("mac-synced".into()),
            department: None,
            pinned_only: false,
            has_checklist: false,
        },
        SmartFolder {
            id: "sf_enterprise_ready".into(),
            name: "Enterprise Ready".into(),
            icon: "building".into(),
            tags: vec!["rfp".into(), "playbook".into(), "decision".into(), "dora".into()],
            source_app: None,
            department: None,
            pinned_only: false,
            has_checklist: false,
        },
    ]
}

pub fn save_smart_folder(vault_root: &Path, folder: SmartFolder) -> Result<Vec<SmartFolder>, String> {
    let mut list = load_smart_folders(vault_root);
    if let Some(pos) = list.iter().position(|f| f.id == folder.id) {
        list[pos] = folder;
    } else {
        list.push(folder);
    }
    let p = vault_root.join(SMART_FOLDERS_PATH);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&p, serde_json::to_vec_pretty(&list).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn routing_rules_enforce_authorized_department_isolation_and_skip_locked_notes() {
        let dir = tempdir().unwrap();
        let r1 = add_routing_rule(
            dir.path(),
            CreateRoutingRuleInput {
                name: "RFP Bids -> Pre-sales".into(),
                match_field: "tag".into(),
                match_value: "rfp".into(),
                target_brain_id: "c_bid".into(),
                target_label: "Bid & Pre-sales".into(),
                push_mode: "meeting_notes".into(),
            },
        )
        .unwrap();
        let r2 = add_routing_rule(
            dir.path(),
            CreateRoutingRuleInput {
                name: "Unauthorized Legal Rule".into(),
                match_field: "tag".into(),
                match_value: "rfp".into(),
                target_brain_id: "c_legal_restricted".into(),
                target_label: "Legal".into(),
                push_mode: "meeting_notes".into(),
            },
        )
        .unwrap();

        let make_note = |id: &str, locked: bool| NoteItem {
            id: id.into(),
            path: format!("Notes/{id}.md"),
            title: format!("Note {id}"),
            folder: "Work".into(),
            category: "note".into(),
            tags: vec!["rfp".into()],
            aliases: vec![],
            department: None,
            author: None,
            pinned: false,
            locked,
            encrypted_blob: if locked { Some("rain-lock-v1:x:y:z".into()) } else { None },
            source_app: None,
            source_ref: None,
            attachments: vec![],
            created: "2026-12-20T00:00:00Z".into(),
            updated: "2026-12-20T00:00:00Z".into(),
            body: "DORA margin guidance".into(),
            raw_markdown: String::new(),
            word_count: 3,
            outgoing_links: vec![],
        };

        let notes = vec![make_note("n_open", false), make_note("n_locked", true)];
        // Caller is ONLY authorized for c_bid, NOT c_legal_restricted
        let suggestions = compute_routing_suggestions(
            &[r2, r1],
            &[("c_bid".into(), "Bid & Pre-sales".into())],
            &notes,
            &[],
            &[],
        );

        assert_eq!(suggestions.len(), 1);
        assert_eq!(suggestions[0].item_id, "n_open");
        assert_eq!(suggestions[0].target_brain_id, "c_bid");
    }
}
