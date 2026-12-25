//! Mercury's vault: notes, tasks, meetings and skills as Markdown files on this computer,
//! with search, links, connectors and the views built from them.
#![forbid(unsafe_code)]

pub mod alerts;
pub mod archive;
pub mod connectors;
pub mod crypto;
pub mod defense;
pub mod embed;
pub mod files;
pub mod format;
pub mod gateway;
pub mod genui;
pub mod graph;
pub mod hindsight;
pub mod insights;
pub mod links;
pub mod meetings;
pub mod places;
pub mod privacy;
pub mod search;
pub mod seed;
pub mod state;
pub mod style;
pub mod tenant;
mod trash;
mod vault;

use serde::{Deserialize, Serialize};

pub use alerts::{
    AlertEvalContext, AlertPreferences, AlertsPersistedState, OnboardingState, ProactiveAlert, ProactiveAlertsPayload,
    dismiss_alert, evaluate_proactive_alerts, load_alerts_state, load_onboarding_state, restore_dismissed_alerts,
    save_onboarding_state, snooze_alert, update_alert_preferences,
};
pub use connectors::{
    ConnectorDescriptor, ConnectorError, ConnectorUpdateInput, SyncConnectorReport, Text as SourceText, account_items,
    disconnect_connector, list_connectors, remove_account_items, save_account_items, sync_connector, update_connector,
};
pub use archive::{Export, ZipImportReport};
pub use crypto::{
    build_aad, decrypt_bytes_with_aad, decrypt_hkdf_with_aad, decrypt_note_body, encrypt_bytes_v2,
    encrypt_hkdf_with_aad, encrypt_note_body, is_sealed_envelope,
};
pub use defense::{
    DefenseResult, ExcludedPassage, FirewallClearedPayload, LocalFirewallPreview, ThreatFinding,
    count_invisible_smuggling, preview_privacy_firewall, scan_prompt_threats, scrub_financial_dlp, scrub_secrets,
};
pub use files::Problem;
pub use format::{
    FormatError, NoteAttachment, NoteItem, OrbItem, OrbRunItem, OrbToolCall, SkillItem, TaskItem, WorkspaceManifest,
    atomic_write, write_private, fm_bool, fm_str, fm_str_list, render_note_markdown, render_orb_markdown, render_orb_run_markdown,
    render_task_markdown, safe_filename, safe_join, split_frontmatter,
};
pub use gateway::{
    CreateRoutingRuleInput, DepartmentRoutingRule, RoutingSuggestion, SmartFolder, add_routing_rule,
    compute_routing_suggestions, delete_routing_rule, load_routing_rules, load_smart_folders, delete_smart_folder, save_smart_folder,
};
pub use genui::{GenUiBlock, GenUiDocument, SavedView, VaultSnapshot, compile_genui};
pub use graph::{
    BrainHealth, GraphEdge, GraphNode, KnowledgeGraph, MentionRecord, build_knowledge_graph, compute_brain_health,
    scan_all_unlinked_mentions,
};
pub use hindsight::{
    HindsightEntity, HindsightEvidenceRef, HindsightGraphEdge, HindsightGraphNode, HindsightGraphPayload,
    HindsightMentalModel, HindsightObservation, HindsightStats, OntologyLabelGroup, OntologyLabelValue, OntologyLabelsConfig,
    build_hindsight_graph, load_ontology_labels, run_hindsight_reflect, save_ontology_labels,
};
pub use insights::{DailyBrief, ProactiveInsight, generate_proactive_insights};
pub use links::{UnlinkedMention, extract_inline_tags, extract_wikilinks, find_unlinked_mentions, link_first_mention};
pub use meetings::{
    ActionEdit, CreateMeetingInput, ImportedTranscriptPreview, MeetingActionItem, MeetingEdit, MeetingOntologyCandidate,
    MeetingRecord, TranscriptFacts, analyze_transcript, parse_imported_transcript,
};
pub use places::{MoveOutcome, TidyMove, TidyPlan, TidyReport, TidySkip};
pub use search::{IndexStats, SearchHit, SearchResults};
pub use style::{AdaptedDraft, MAX_STYLE_SAMPLES, WritingStyleProfile, adapt_draft_locally, analyze_writing_style};
pub use trash::TrashItem;
pub use vault::{BacklinkEntry, NoteEdit, NoteMentionsView, TaskEdit, WorkspaceVault};

/// The name of this computer.
pub fn detect_device_name() -> String {
    #[cfg(target_os = "macos")]
    if let Ok(out) = std::process::Command::new("scutil").args(["--get", "ComputerName"]).output()
        && out.status.success()
    {
        let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !name.is_empty() {
            return name;
        }
    }
    let named = ["MERCURY_DEVICE_NAME", "HOSTNAME"].iter().filter_map(|key| std::env::var(key).ok());
    named.map(|n| n.trim().to_string()).find(|n| !n.is_empty()).unwrap_or_else(|| "This computer".into())
}

pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultOverview {
    pub workspace_path: String,
    pub device_name: String,
    pub manifest: WorkspaceManifest,
    pub notes: Vec<NoteItem>,
    pub folders: Vec<String>,
    pub smart_folders: Vec<SmartFolder>,
    pub meetings: Vec<MeetingRecord>,
    pub insights: DailyBrief,
    pub tasks: Vec<TaskItem>,
    pub orbs: Vec<OrbItem>,
    pub runs: Vec<OrbRunItem>,
    pub skills: Vec<SkillItem>,
    pub saved_views: Vec<SavedView>,
    pub graph: KnowledgeGraph,
    pub unlinked_mentions: Vec<MentionRecord>,
    pub health: BrainHealth,
    /// Files that could not be read, for example because they are still in the cloud.
    #[serde(default)]
    pub problems: Vec<Problem>,
}
