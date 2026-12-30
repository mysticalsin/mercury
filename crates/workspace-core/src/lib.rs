//! Mercury's vault: notes, tasks, meetings and skills as Markdown files on this computer,
//! with search, links, connectors and the views built from them.
// The one exception is the allocator that bounds a reading process, in `reading/memory.rs`.
#![deny(unsafe_code)]

pub mod alerts;
pub mod archive;
mod brain_folder;
pub mod brief;
mod closed;
pub mod connectors;
pub mod context_pack;
pub mod crypto;
pub mod defense;
pub mod embed;
pub mod files;
pub mod forget;
mod fold;
pub mod format;
pub mod gateway;
pub mod genui;
pub mod graph;
pub mod hindsight;
pub mod ics;
pub mod imports;
pub mod insights;
pub mod links;
mod lock;
pub mod meetings;
pub mod mime;
mod names;
mod places;
pub mod privacy;
pub mod reading;
pub mod repo_context;
pub mod search;
pub mod seed;
pub mod sensitive;
pub mod state;
pub mod style;
pub mod sync;
mod templates;
pub mod tenant;
mod tidy;
pub mod transcript;
mod trash;
mod vault;
mod versions;
pub mod words;

use serde::{Deserialize, Serialize};

pub use alerts::{
    AlertEvalContext, AlertPreferences, AlertsPersistedState, OnboardingState, ProactiveAlert, ProactiveAlertsPayload,
    dismiss_alert, evaluate_proactive_alerts, evaluate_proactive_alerts_on, load_alerts_state, load_onboarding_state, restore_dismissed_alerts,
    save_onboarding_state, snooze_alert, update_alert_preferences,
};
pub use connectors::{
    ConnectorDescriptor, ConnectorError, ConnectorUpdateInput, KeptCopy, SyncConnectorReport, Text as SourceText,
    account_copy, account_items, disconnect_connector, hold_sync, note_held_sync, note_sync, SyncHold, watched, list_connectors, remove_account_items, save_account_items,
    source_copies, source_copy_counts, sync_connector, trash_source_copies, update_connector,
};
pub use archive::{Export, ZipImportReport};
pub use brain_folder::{BRAIN_KEYS, BRAIN_MARK, BrainFolder, brain_keep, stamp_text};
pub use closed::{Closed, Read, Readers};
pub use context_pack::{
    ContextPack, ContextPackRequest, ContradictionNote, PackedEntity, PackedEvidence, PackedModel,
    RecallMetricsSnapshot, ReflectBrief, ReflectRequest, TemporalWindow, parse_temporal_window,
};
pub use crypto::{build_aad, decrypt_hkdf_with_aad, decrypt_note_body, encrypt_hkdf_with_aad, encrypt_note_body};
pub use defense::{
    DefenseResult, ExcludedPassage, LocalFirewallPreview, ThreatFinding, count_invisible_smuggling, preview_privacy_firewall,
    scan_prompt_threats, scrub_financial_dlp, scrub_secrets,
};
pub use files::Problem;
pub use forget::{Mark, Marks, Place, Term};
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
    BrainHealth, GraphEdge, GraphNode, KnowledgeGraph, MentionRecord, add_records, build_knowledge_graph, compute_brain_health,
    scan_all_unlinked_mentions,
};
pub use hindsight::{
    HindsightEntity, HindsightEvidenceRef, HindsightGraphEdge, HindsightGraphNode, HindsightGraphPayload,
    HindsightMentalModel, HindsightObservation, HindsightStats, OntologyLabelGroup, OntologyLabelValue, OntologyLabelsConfig,
    build_hindsight_graph, load_ontology_labels, run_hindsight_reflect, save_ontology_labels,
};
pub use names::NoteNames;
pub use places::note_stem;
pub use insights::{DailyBrief, ProactiveInsight, generate_proactive_insights};
pub use links::{UnlinkedMention, extract_inline_tags, extract_wikilinks, find_unlinked_mentions, link_first_mention};
pub use meetings::minutes::{Draft, Minutes, Point, Reviewed};
pub use meetings::{
    ActionEdit, CreateMeetingInput, MeetingActionItem, MeetingEdit, MeetingOntologyCandidate, MeetingRecord, TranscriptFacts,
    analyze_transcript,
};
pub use repo_context::{CodeSymbol, RepoCommit, RepoDoc, RepoSnapshot, inspect_repo};
pub use search::{ChannelResults, IndexStats, SearchHit, SearchResults};
pub use tidy::{TidyMove, TidyPlan, TidyResult};
pub use lock::LockedEdit;
pub use style::{AdaptedDraft, MAX_STYLE_SAMPLES, WritingStyleProfile, adapt_draft_locally, analyze_writing_style};
pub use trash::TrashItem;
pub use versions::NoteVersion;
pub use vault::{BacklinkEntry, LooseAction, NoteBox, NoteEdit, NoteMentionsView, Renamed, TaskEdit, WorkspaceVault, without_day};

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
