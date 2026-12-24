//! Rules that suggest a department brain for a note or meeting, and smart folders. A rule
//! can only suggest a brain the signed-in person may contribute to.

use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::files::settings;
use crate::format::{NoteItem, atomic_write};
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
    /// The note is in this folder or below it.
    #[serde(default)]
    pub folder: Option<String>,
    /// Words in the title, or in the text of a note that is not locked.
    #[serde(default)]
    pub text: Option<String>,
    /// Changed in the last so many days.
    #[serde(default)]
    pub within_days: Option<u32>,
    /// Not changed for so many days.
    #[serde(default)]
    pub older_days: Option<u32>,
}

fn default_mode() -> String {
    "meeting_notes".into()
}

fn default_true() -> bool {
    true
}

pub fn load_routing_rules(vault_root: &Path) -> Vec<DepartmentRoutingRule> {
    stored_rules(vault_root).unwrap_or_default()
}

fn stored_rules(vault_root: &Path) -> Result<Vec<DepartmentRoutingRule>, String> {
    Ok(settings(&vault_root.join(RULES_PATH))?.unwrap_or_default())
}

pub fn save_routing_rules(vault_root: &Path, rules: &[DepartmentRoutingRule]) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(rules).map_err(|e| e.to_string())?;
    atomic_write(&vault_root.join(RULES_PATH), &bytes).map_err(|e| e.to_string())
}

pub fn add_routing_rule(
    vault_root: &Path,
    input: CreateRoutingRuleInput,
) -> Result<DepartmentRoutingRule, String> {
    let name = input.name.trim();
    let val = input.match_value.trim();
    if name.is_empty() || val.is_empty() || input.target_brain_id.trim().is_empty() {
        return Err("A rule needs a name, a value to match and a department.".into());
    }
    let field = match input.match_field.trim().to_ascii_lowercase().as_str() {
        "folder" | "tag" | "source" | "keyword" | "department" => {
            input.match_field.trim().to_ascii_lowercase()
        }
        _ => return Err("A rule matches a folder, tag, source, keyword or department.".into()),
    };
    if !matches!(input.push_mode.as_str(), "meeting_notes" | "table") {
        return Err("A rule sends text as notes or as a table.".into());
    }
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
    let mut rules = stored_rules(vault_root)?;
    rules.push(rule.clone());
    save_routing_rules(vault_root, &rules)?;
    Ok(rule)
}

pub fn delete_routing_rule(vault_root: &Path, id: &str) -> Result<bool, String> {
    let mut rules = stored_rules(vault_root)?;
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

/// True when every word of the shorter name is a word of the longer one.
fn same_department(a: &str, b: &str) -> bool {
    let words = |s: &str| -> Vec<String> { s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect() };
    let (a, b) = (words(a), words(b));
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    !short.is_empty() && short.iter().all(|w| long.contains(w))
}

/// Suggests a department for each unlocked note and meeting that has not been sent yet.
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
        if let Some(dept) = note.department.as_deref()
            && let Some((bid, blabel)) = authorized_targets.iter().find(|(_, label)| same_department(dept, label)) {
                out.push(RoutingSuggestion {
                    item_kind: "note".into(),
                    item_id: note.id.clone(),
                    item_title: note.title.clone(),
                    folder: note.folder.clone(),
                    target_brain_id: bid.clone(),
                    target_label: blabel.clone(),
                    matched_rule: format!("Department: {dept}"),
                    push_mode: "meeting_notes".into(),
                });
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
        if let Some(dept) = mtg.department.as_deref()
            && let Some((bid, blabel)) = authorized_targets.iter().find(|(_, label)| same_department(dept, label)) {
                out.push(RoutingSuggestion {
                    item_kind: "meeting".into(),
                    item_id: mtg.id.clone(),
                    item_title: mtg.title.clone(),
                    folder: "Meetings".into(),
                    target_brain_id: bid.clone(),
                    target_label: blabel.clone(),
                    matched_rule: format!("Department: {dept}"),
                    push_mode: "meeting_notes".into(),
                });
            }
    }

    out
}

pub fn load_smart_folders(vault_root: &Path) -> Vec<SmartFolder> {
    stored_smart_folders(vault_root).unwrap_or_else(|_| first_smart_folders())
}

fn stored_smart_folders(vault_root: &Path) -> Result<Vec<SmartFolder>, String> {
    Ok(settings(&vault_root.join(SMART_FOLDERS_PATH))?.unwrap_or_else(first_smart_folders))
}

fn first_smart_folders() -> Vec<SmartFolder> {
    let folder = |id: &str, name: &str, icon: &str| SmartFolder {
        id: id.into(),
        name: name.into(),
        icon: icon.into(),
        tags: vec![],
        source_app: None,
        department: None,
        pinned_only: false,
        has_checklist: false,
        folder: None,
        text: None,
        within_days: None,
        older_days: None,
    };
    vec![
        SmartFolder { has_checklist: true, ..folder("sf_checklists", "Checklists", "check-square") },
        SmartFolder { source_app: Some("mac-synced".into()), ..folder("sf_apple_imports", "Synced from this Mac", "laptop") },
    ]
}

fn store_smart_folders(vault_root: &Path, list: &[SmartFolder]) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(list).map_err(|e| e.to_string())?;
    atomic_write(&vault_root.join(SMART_FOLDERS_PATH), &bytes).map_err(|e| e.to_string())
}

pub fn save_smart_folder(vault_root: &Path, folder: SmartFolder) -> Result<Vec<SmartFolder>, String> {
    if folder.name.trim().is_empty() {
        return Err("Give the smart folder a name.".into());
    }
    let mut list = stored_smart_folders(vault_root)?;
    match list.iter_mut().find(|f| f.id == folder.id) {
        Some(old) => *old = folder,
        None => list.push(folder),
    }
    store_smart_folders(vault_root, &list)?;
    Ok(list)
}

pub fn delete_smart_folder(vault_root: &Path, id: &str) -> Result<Vec<SmartFolder>, String> {
    let mut list = stored_smart_folders(vault_root)?;
    list.retain(|f| f.id != id);
    store_smart_folders(vault_root, &list)?;
    Ok(list)
}

/// Adds the smart folders of an archive. One made here under the same id stays as it is.
pub(crate) fn merge_smart_folders(vault_root: &Path, found: &[u8]) -> Result<(), String> {
    let theirs: Vec<SmartFolder> = serde_json::from_slice(found).map_err(|e| e.to_string())?;
    let mine: Option<Vec<SmartFolder>> = settings(&vault_root.join(SMART_FOLDERS_PATH))?;
    let list = match mine {
        Some(mut mine) => {
            let new: Vec<SmartFolder> = theirs.into_iter().filter(|theirs| mine.iter().all(|own| own.id != theirs.id)).collect();
            mine.extend(new);
            mine
        }
        None => theirs,
    };
    store_smart_folders(vault_root, &list)
}

/// The smart folders that look into a renamed folder, or one inside it, look under its new name.
pub(crate) fn move_smart_folders(vault_root: &Path, from: &str, to: &str) -> Result<(), String> {
    let mut list = stored_smart_folders(vault_root)?;
    let mut moved = false;
    for folder in list.iter_mut().filter_map(|smart| smart.folder.as_mut()) {
        let Some((head, rest)) = folder.split_at_checked(from.len()) else { continue };
        if head.eq_ignore_ascii_case(from) && (rest.is_empty() || rest.starts_with('/')) {
            *folder = format!("{to}{rest}");
            moved = true;
        }
    }
    if moved { store_smart_folders(vault_root, &list) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use std::fs;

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

        let make_note = |id: &str, locked: bool| {
            let mut note = crate::vault::tests::note(id, &format!("Note {id}"), "Margin guidance");
            note.tags = vec!["rfp".into()];
            note.locked = locked;
            note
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

    #[test]
    fn a_department_matches_by_whole_words() {
        let mut note = crate::vault::tests::note("n", "Plan", "text");
        note.department = Some("IT".into());
        let suggest = |label: &str| compute_routing_suggestions(&[], &[("b".into(), label.into())], std::slice::from_ref(&note), &[], &[]).len();
        assert_eq!((suggest("IT Operations"), suggest("Recruiting"), suggest("it")), (1, 0, 1));
    }

    #[test]
    fn smart_folders_can_be_changed_and_deleted() {
        let dir = tempdir().unwrap();
        let mut list = load_smart_folders(dir.path());
        assert!(list.iter().all(|f| f.tags.is_empty()));
        list[0].name = "To tick off".into();
        let saved = save_smart_folder(dir.path(), list[0].clone()).unwrap();
        assert_eq!((saved.len(), saved[0].name.as_str()), (2, "To tick off"));
        assert_eq!(delete_smart_folder(dir.path(), &list[0].id).unwrap().len(), 1);
        assert_eq!(load_smart_folders(dir.path()).len(), 1);
    }

    #[test]
    fn rules_and_folders_that_cannot_be_read_are_not_replaced() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".rain")).unwrap();
        let rule = || CreateRoutingRuleInput {
            name: "Bids".into(),
            match_field: "tag".into(),
            match_value: "bid".into(),
            target_brain_id: "sales".into(),
            target_label: "Sales".into(),
            push_mode: "table".into(),
        };
        for path in [RULES_PATH, SMART_FOLDERS_PATH] {
            fs::write(dir.path().join(path), "[{\"id\": \"half").unwrap();
        }
        assert!(add_routing_rule(dir.path(), rule()).is_err() && delete_routing_rule(dir.path(), "x").is_err());
        let folder = SmartFolder { folder: None, text: None, within_days: None, older_days: None, id: "sf".into(), name: "Mine".into(), icon: "star".into(), tags: vec![], source_app: None, department: None, pinned_only: true, has_checklist: false };
        assert!(save_smart_folder(dir.path(), folder.clone()).is_err() && delete_smart_folder(dir.path(), "sf").is_err());
        for path in [RULES_PATH, SMART_FOLDERS_PATH] {
            assert_eq!(fs::read(dir.path().join(path)).unwrap(), b"[{\"id\": \"half");
            fs::remove_file(dir.path().join(path)).unwrap();
        }
        add_routing_rule(dir.path(), rule()).unwrap();
        assert_eq!(save_smart_folder(dir.path(), folder).unwrap().len(), 3, "the two that Mercury starts with stay");
    }
}
