//! `workspace-core`: Local-first Rust engine for Rain Local Brain.
//! Manages plain YAML+Markdown files in Noura Workspace Format v1 on disk,
//! indexes them with embedded SQLite FTS5, runs prose-only unlinked mention
//! detection, computes 2D Knowledge Graph force layouts, and compiles GenUI views.

pub mod alerts;
pub mod apple_connectors;
pub mod archive;
pub mod crypto;
pub mod defense;
pub mod fast_index;
pub mod format;
pub mod gateway;
pub mod genui;
pub mod hindsight;
pub mod index;
pub mod insights;
pub mod links;
pub mod meetings;
pub mod seed;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use alerts::{
    AlertEvalContext, AlertPreferences, AlertsPersistedState, OnboardingState, ProactiveAlert,
    ProactiveAlertsPayload, dismiss_alert, evaluate_proactive_alerts, load_alerts_state,
    load_onboarding_state, restore_dismissed_alerts, save_onboarding_state, snooze_alert,
    update_alert_preferences,
};
pub use apple_connectors::{
    ConnectorDescriptor, ConnectorUpdateInput, SyncConnectorReport, disconnect_connector,
    list_connectors, sync_connector, update_connector,
};
pub use archive::{ZipImportReport, export_noura_zip, import_noura_zip};
pub use crypto::{decrypt_note_body, encrypt_note_body};
pub use defense::{
    DefenseResult, ExcludedPassage, LocalFirewallPreview, ThreatFinding, count_invisible_smuggling,
    preview_privacy_firewall, scan_prompt_threats, scrub_secrets,
};
pub use fast_index::{IndexSyncStats, PersistentSearchIndex};
pub use format::{
    FormatError, NoteAttachment, NoteItem, OrbItem, OrbRunItem, OrbToolCall, SkillItem, TaskItem,
    WorkspaceManifest, atomic_write, fm_bool, fm_str, fm_str_list, render_note_markdown,
    render_orb_markdown, render_orb_run_markdown, render_task_markdown, safe_filename, safe_join,
    split_frontmatter,
};
pub use gateway::{
    CreateRoutingRuleInput, DepartmentRoutingRule, RoutingSuggestion, SmartFolder,
    add_routing_rule, compute_routing_suggestions, delete_routing_rule, load_routing_rules,
    load_smart_folders, save_smart_folder,
};
pub use genui::{GenUiBlock, GenUiDocument, SavedView, VaultSnapshot, compile_genui};
pub use hindsight::{
    HindsightEntity, HindsightEvidenceRef, HindsightGraphEdge, HindsightGraphNode,
    HindsightGraphPayload, HindsightMentalModel, HindsightObservation, HindsightStats,
    OntologyLabelGroup, OntologyLabelValue, OntologyLabelsConfig, build_hindsight_graph,
    load_ontology_labels, run_hindsight_reflect, save_ontology_labels,
};
pub use index::{
    BrainHealth, GraphEdge, GraphNode, KnowledgeGraph, MentionRecord, SearchHit, SearchIndex,
    build_knowledge_graph, compute_brain_health, scan_all_unlinked_mentions,
};
pub use insights::{DailyBrief, ProactiveInsight, generate_proactive_insights};
pub use links::{
    UnlinkedMention, extract_inline_tags, extract_wikilinks, find_unlinked_mentions,
    link_first_mention,
};
pub use meetings::{
    CreateMeetingInput, MeetingActionItem, MeetingOntologyCandidate, MeetingRecord,
    analyze_transcript, create_meeting, delete_meeting, load_meetings,
};

/// Best-effort local device name (e.g., "Tony's MacBook Pro" on macOS, or hostname fallback).
pub fn detect_device_name() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("scutil")
            .args(["--get", "ComputerName"])
            .output()
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    if let Ok(name) = std::env::var("MERCURY_DEVICE_NAME")
        && !name.trim().is_empty()
    {
        return name.trim().to_string();
    }
    if let Ok(host) = std::env::var("HOSTNAME")
        && !host.trim().is_empty()
    {
        return host.trim().to_string();
    }
    "This Mac".to_string()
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteMentionsView {
    pub note_id: String,
    pub title: String,
    pub backlinks: Vec<BacklinkEntry>,
    pub unlinked: Vec<MentionRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BacklinkEntry {
    pub note_id: String,
    pub title: String,
    pub path: String,
    pub excerpt: String,
}

#[derive(Debug, Clone)]
pub struct WorkspaceVault {
    root: PathBuf,
}

impl WorkspaceVault {
    /// Opens an existing local workspace or seeds a starter Rain Local Brain vault when empty.
    pub fn open_or_init(root: impl AsRef<Path>, workspace_name: &str) -> Result<Self, FormatError> {
        let root_path = root.as_ref().to_path_buf();
        fs::create_dir_all(&root_path)?;
        seed::seed_starter_vault(&root_path, workspace_name)?;
        Ok(Self { root: root_path })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn load_manifest(&self) -> WorkspaceManifest {
        let path = self.root.join(".noura/workspace.yaml");
        if let Ok(raw) = fs::read_to_string(&path)
            && let Ok(m) = serde_yaml_ng::from_str::<WorkspaceManifest>(&raw) {
                return m;
            }
        let now = Utc::now().to_rfc3339();
        WorkspaceManifest {
            id: "rain-local-brain".into(),
            name: self
                .root
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Rain Local Brain")
                .to_string(),
            format_version: 1,
            created: now.clone(),
            updated: now,
            department: Some("Local Reservoir".into()),
            enabled_plugins: vec![
                "rain-local-brain".into(),
                "rain-genui".into(),
                "noura-orbs".into(),
                "noura-tasks".into(),
            ],
            ignore: Vec::new(),
        }
    }

    pub fn load_notes(&self) -> Vec<NoteItem> {
        let mut out = Vec::new();
        for dir_name in ["Notes", "Memory"] {
            let dir = self.root.join(dir_name);
            collect_markdown_files(&self.root, &dir, &mut |rel, raw| {
                let (fm, body) = split_frontmatter(&raw);
                let stem = Path::new(&rel)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Untitled")
                    .to_string();
                let title = fm_str(&fm, "title").unwrap_or_else(|| stem.clone());
                let id = fm_str(&fm, "id").unwrap_or_else(|| slugify(&stem));
                let default_folder = Path::new(&rel)
                    .parent()
                    .and_then(|p| p.to_str())
                    .filter(|p| !p.is_empty())
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| dir_name.to_string());
                let folder = fm_str(&fm, "folder").unwrap_or(default_folder);
                let category = fm_str(&fm, "category")
                    .or_else(|| fm_str(&fm, "type"))
                    .unwrap_or_else(|| if dir_name == "Memory" { "memory".into() } else { "note".into() });
                let locked = fm_bool(&fm, "locked").unwrap_or(false);
                let encrypted_blob = fm_str(&fm, "encrypted_blob");
                let pinned = fm_bool(&fm, "pinned").unwrap_or(false);
                let source_app = fm_str(&fm, "source_app");
                let source_ref = fm_str(&fm, "source_ref");
                let attachments: Vec<NoteAttachment> = fm_str(&fm, "attachments_json")
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default();
                let mut tags = fm_str_list(&fm, "tags");
                if !locked {
                    for it in extract_inline_tags(&body) {
                        if !tags.iter().any(|t| t.eq_ignore_ascii_case(&it)) {
                            tags.push(it);
                        }
                    }
                }
                let aliases = fm_str_list(&fm, "aliases");
                let department = fm_str(&fm, "department");
                let author = fm_str(&fm, "author");
                let now = Utc::now().to_rfc3339();
                let created = fm_str(&fm, "created").unwrap_or_else(|| now.clone());
                let updated = fm_str(&fm, "updated").unwrap_or_else(|| created.clone());
                let outgoing_links = if locked { Vec::new() } else { extract_wikilinks(&body) };
                let word_count = if locked { 0 } else { body.split_whitespace().count() };

                out.push(NoteItem {
                    id,
                    path: rel,
                    title,
                    folder,
                    category,
                    tags,
                    aliases,
                    department,
                    author,
                    pinned,
                    locked,
                    encrypted_blob,
                    source_app,
                    source_ref,
                    attachments,
                    created,
                    updated,
                    body: if locked {
                        "[Locked Note]".into()
                    } else {
                        body
                    },
                    raw_markdown: if locked { String::new() } else { raw },
                    word_count,
                    outgoing_links,
                });
            });
        }
        out.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then(b.updated.cmp(&a.updated))
                .then(a.title.cmp(&b.title))
        });
        out
    }

    pub fn load_tasks(&self) -> Vec<TaskItem> {
        let mut out = Vec::new();
        let dir = self.root.join("Tasks");
        collect_markdown_files(&self.root, &dir, &mut |rel, raw| {
            let (fm, body) = split_frontmatter(&raw);
            let stem = Path::new(&rel)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Task")
                .to_string();
            let id = fm_str(&fm, "id").unwrap_or_else(|| format!("tsk_{}", slugify(&stem)));
            let title = fm_str(&fm, "title").unwrap_or_else(|| {
                body.lines()
                    .find(|l| l.trim().starts_with("# "))
                    .map(|l| l.trim().trim_start_matches("# ").to_string())
                    .unwrap_or(stem)
            });
            let status = fm_str(&fm, "status").unwrap_or_else(|| "todo".into());
            let priority = fm_str(&fm, "priority").unwrap_or_else(|| "medium".into());
            let assignee = fm_str(&fm, "assignee");
            let due = fm_str(&fm, "due");
            let source = fm_str(&fm, "source");
            let orb = fm_str(&fm, "orb");
            let tags = fm_str_list(&fm, "tags");
            let now = Utc::now().to_rfc3339();
            let created = fm_str(&fm, "created").unwrap_or_else(|| now.clone());
            let updated = fm_str(&fm, "updated").unwrap_or_else(|| created.clone());

            out.push(TaskItem {
                id,
                path: rel,
                title,
                status,
                priority,
                assignee,
                due,
                source,
                orb,
                tags,
                created,
                updated,
                body: body.trim().to_string(),
            });
        });
        out.sort_by(|a, b| b.updated.cmp(&a.updated));
        out
    }

    pub fn load_orbs(&self) -> (Vec<OrbItem>, Vec<OrbRunItem>) {
        let mut orbs = Vec::new();
        let mut runs = Vec::new();
        let dir = self.root.join("Orbs");
        let Ok(entries) = fs::read_dir(&dir) else {
            return (orbs, runs);
        };
        for entry in entries.flatten() {
            let folder_path = entry.path();
            if !folder_path.is_dir() {
                continue;
            }
            let folder_name = entry.file_name().to_string_lossy().to_string();
            let orb_file = folder_path.join(format!("{folder_name}.md"));
            if !orb_file.exists() {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&orb_file) else {
                continue;
            };
            let (fm, body) = split_frontmatter(&raw);
            let id = fm_str(&fm, "id").unwrap_or_else(|| format!("orb_{}", slugify(&folder_name)));
            let name = fm_str(&fm, "name").unwrap_or_else(|| folder_name.clone());
            let avatar = fm_str(&fm, "avatar").unwrap_or_else(|| "compass".into());
            let color = fm_str(&fm, "color").unwrap_or_else(|| "#16232A".into());
            let effort = fm_str(&fm, "effort").unwrap_or_else(|| "medium".into());
            let tools = fm_str_list(&fm, "tools");
            let reads = fm_str_list(&fm, "reads");
            let triggers = fm_str_list(&fm, "triggers");
            let paused = fm_bool(&fm, "paused").unwrap_or(false);
            let now = Utc::now().to_rfc3339();
            let created = fm_str(&fm, "created").unwrap_or_else(|| now.clone());
            let updated = fm_str(&fm, "updated").unwrap_or_else(|| created.clone());
            let memory_md = fs::read_to_string(folder_path.join("Memory.md")).unwrap_or_default();
            let heartbeat_md =
                fs::read_to_string(folder_path.join("Heartbeat.md")).unwrap_or_default();

            orbs.push(OrbItem {
                id: id.clone(),
                folder: folder_name.clone(),
                path: format!("Orbs/{folder_name}/{folder_name}.md"),
                name: name.clone(),
                avatar,
                color,
                effort,
                tools,
                reads,
                triggers,
                paused,
                instructions: body.trim().to_string(),
                memory_md,
                heartbeat_md,
                created,
                updated,
            });

            // Load immutable Runs/<date>/<id>.md receipts
            let runs_dir = folder_path.join("Runs");
            collect_markdown_files(&self.root, &runs_dir, &mut |rel, run_raw| {
                let (rfm, rbody) = split_frontmatter(&run_raw);
                let run_id = fm_str(&rfm, "id").unwrap_or_else(|| {
                    Path::new(&rel)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("run")
                        .to_string()
                });
                let started_by = fm_str(&rfm, "started_by").unwrap_or_else(|| "local-user".into());
                let trigger = fm_str(&rfm, "trigger").unwrap_or_else(|| "manual".into());
                let trigger_key = fm_str(&rfm, "trigger_key");
                let status = fm_str(&rfm, "status").unwrap_or_else(|| "completed".into());
                let quiet = fm_bool(&rfm, "quiet").unwrap_or(status == "quiet");
                let tasks_created = fm_str(&rfm, "tasks_created")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0);
                let latency_ms = fm_str(&rfm, "latency_ms")
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(1);
                let run_created =
                    fm_str(&rfm, "created").unwrap_or_else(|| Utc::now().to_rfc3339());
                let summary = rbody
                    .lines()
                    .find(|l| !l.trim().is_empty() && !l.trim().starts_with('#') && !l.trim().starts_with("- `"))
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let mut tool_calls = Vec::new();
                for line in rbody.lines() {
                    if let Some(rest) = line.trim().strip_prefix("- `")
                        && let Some(end_tick) = rest.find('`') {
                            let tool = rest[..end_tick].to_string();
                            let after = rest[end_tick + 1..].trim();
                            let ok = !after.starts_with("(error)");
                            let desc = after
                                .split_once(':')
                                .map(|(_, d)| d.trim().to_string())
                                .unwrap_or_default();
                            tool_calls.push(OrbToolCall {
                                tool,
                                summary: desc,
                                ok,
                            });
                        }
                }
                runs.push(OrbRunItem {
                    id: run_id,
                    path: rel,
                    orb_id: fm_str(&rfm, "orb_id").unwrap_or_else(|| id.clone()),
                    orb_name: name.clone(),
                    started_by,
                    trigger,
                    trigger_key,
                    status,
                    quiet,
                    tool_calls,
                    summary,
                    tasks_created,
                    latency_ms,
                    created: run_created,
                });
            });
        }
        orbs.sort_by(|a, b| a.name.cmp(&b.name));
        runs.sort_by(|a, b| b.created.cmp(&a.created));
        (orbs, runs)
    }

    pub fn load_skills(&self) -> Vec<SkillItem> {
        let mut out = Vec::new();
        let dir = self.root.join("Skills");
        collect_markdown_files(&self.root, &dir, &mut |rel, raw| {
            let (fm, body) = split_frontmatter(&raw);
            let parent_slug = Path::new(&rel)
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("skill")
                .to_string();
            let slug = fm_str(&fm, "slug").unwrap_or(parent_slug);
            let name = fm_str(&fm, "name").unwrap_or_else(|| slug.clone());
            let description = fm_str(&fm, "description").unwrap_or_else(|| {
                body.lines()
                    .find(|l| !l.trim().is_empty() && !l.trim().starts_with('#'))
                    .unwrap_or("")
                    .trim()
                    .to_string()
            });
            out.push(SkillItem {
                id: fm_str(&fm, "id").unwrap_or_else(|| format!("skill_{}", slugify(&slug))),
                slug,
                path: rel,
                name,
                description,
                department: fm_str(&fm, "department"),
                rainmaker: fm_str(&fm, "rainmaker"),
                version: fm_str(&fm, "version").unwrap_or_else(|| "1.0.0".into()),
                status: fm_str(&fm, "status").unwrap_or_else(|| "validated".into()),
                body: body.trim().to_string(),
            });
        });
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    pub fn load_saved_views(&self) -> Vec<SavedView> {
        let mut out = Vec::new();
        let dir = self.root.join("Views");
        let Ok(entries) = fs::read_dir(&dir) else {
            return out;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) != Some("yaml") {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(&p)
                && let Ok(v) = serde_yaml_ng::from_str::<SavedView>(&raw) {
                    out.push(v);
                }
        }
        out.sort_by(|a, b| a.title.cmp(&b.title));
        out
    }

    pub fn list_folders(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        set.insert("Notes".to_string());
        for n in self.load_notes() {
            if !n.folder.trim().is_empty() {
                set.insert(n.folder);
            }
        }
        let folders_file = self.root.join(".rain/folders.json");
        if let Ok(bytes) = fs::read(&folders_file)
            && let Ok(extra) = serde_json::from_slice::<Vec<String>>(&bytes)
        {
            for f in extra {
                if !f.trim().is_empty() {
                    set.insert(f);
                }
            }
        }
        set.into_iter().collect()
    }

    pub fn create_folder(&self, name: &str) -> Result<Vec<String>, FormatError> {
        let clean = name.trim();
        if clean.is_empty() || clean.contains("..") {
            return Err(FormatError::Validation("invalid folder name".into()));
        }
        let mut folders = self.list_folders();
        if !folders.iter().any(|f| f.eq_ignore_ascii_case(clean)) {
            folders.push(clean.to_string());
            folders.sort();
            let p = self.root.join(".rain/folders.json");
            let bytes = serde_json::to_vec_pretty(&folders)
                .map_err(|e| FormatError::Validation(e.to_string()))?;
            atomic_write(&p, &bytes)?;
        }
        Ok(folders)
    }

    pub fn load_meetings(&self) -> Vec<MeetingRecord> {
        meetings::load_meetings(&self.root)
    }

    pub fn create_meeting(&self, input: CreateMeetingInput) -> Result<MeetingRecord, FormatError> {
        meetings::create_meeting(&self.root, input)
    }

    pub fn delete_meeting(&self, id: &str) -> Result<bool, FormatError> {
        meetings::delete_meeting(&self.root, id)
    }

    pub fn overview(&self) -> VaultOverview {
        let manifest = self.load_manifest();
        let notes = self.load_notes();
        let folders = self.list_folders();
        let smart_folders = gateway::load_smart_folders(&self.root);
        let meetings = self.load_meetings();
        let tasks = self.load_tasks();
        let (orbs, runs) = self.load_orbs();
        let skills = self.load_skills();
        let saved_views = self.load_saved_views();
        let unlinked_mentions = scan_all_unlinked_mentions(&notes, 40);
        let graph = build_knowledge_graph(&notes, &tasks, &orbs, &skills, &unlinked_mentions);
        let health = compute_brain_health(&notes, &tasks, &orbs, &runs, &graph, &unlinked_mentions);
        let insights = generate_proactive_insights(&notes, &tasks, &meetings, &unlinked_mentions);
        VaultOverview {
            workspace_path: self.root.display().to_string(),
            device_name: detect_device_name(),
            manifest,
            notes,
            folders,
            smart_folders,
            meetings,
            insights,
            tasks,
            orbs,
            runs,
            skills,
            saved_views,
            graph,
            unlinked_mentions,
            health,
        }
    }

    pub fn hindsight_graph(&self) -> HindsightGraphPayload {
        let notes = self.load_notes();
        let meetings = self.load_meetings();
        let tasks = self.load_tasks();
        let (orbs, _) = self.load_orbs();
        let skills = self.load_skills();
        build_hindsight_graph(&self.root, &notes, &meetings, &tasks, &orbs, &skills)
    }

    pub fn reflect_hindsight(&self) -> Result<HindsightGraphPayload, String> {
        let notes = self.load_notes();
        let meetings = self.load_meetings();
        let tasks = self.load_tasks();
        let (orbs, _) = self.load_orbs();
        let skills = self.load_skills();
        run_hindsight_reflect(&self.root, &notes, &meetings, &tasks, &orbs, &skills)
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        PersistentSearchIndex::for_vault(&self.root).search(&self.root, query, limit)
    }

    pub fn search_timed(&self, query: &str, limit: usize) -> (Vec<SearchHit>, f64) {
        PersistentSearchIndex::for_vault(&self.root).search_timed(&self.root, query, limit)
    }

    pub fn generate_genui(
        &self,
        prompt: &str,
        planner_label: &str,
        llm_summary: Option<String>,
    ) -> GenUiDocument {
        let manifest = self.load_manifest();
        let notes = self.load_notes();
        let meetings = self.load_meetings();
        let tasks = self.load_tasks();
        let (orbs, runs) = self.load_orbs();
        let skills = self.load_skills();
        let unlinked = scan_all_unlinked_mentions(&notes, 40);
        let graph = build_knowledge_graph(&notes, &tasks, &orbs, &skills, &unlinked);
        let health = compute_brain_health(&notes, &tasks, &orbs, &runs, &graph, &unlinked);
        let idx = SearchIndex::build_with_meetings(&notes, &tasks, &orbs, &skills, &meetings)
            .expect("in-memory sqlite FTS5 index should initialize");
        let snap = VaultSnapshot {
            workspace_name: &manifest.name,
            notes: &notes,
            tasks: &tasks,
            orbs: &orbs,
            runs: &runs,
            skills: &skills,
            graph: &graph,
            unlinked: &unlinked,
            health: &health,
            index: &idx,
        };
        compile_genui(prompt, &snap, planner_label, llm_summary)
    }

    pub fn save_view(&self, title: &str, prompt: &str, lens: &str) -> Result<SavedView, FormatError> {
        let clean_title = title.trim();
        if clean_title.is_empty() {
            return Err(FormatError::Validation("view title cannot be empty".into()));
        }
        let slug = slugify(clean_title);
        let view = SavedView {
            id: format!("view_{}", &Uuid::new_v4().simple().to_string()[..8]),
            slug: slug.clone(),
            title: clean_title.to_string(),
            prompt: prompt.trim().to_string(),
            lens: lens.to_string(),
            created: Utc::now().to_rfc3339(),
        };
        let yaml = serde_yaml_ng::to_string(&view)?;
        let path = safe_join(&self.root, &format!("Views/{slug}.yaml"))?;
        atomic_write(&path, yaml.as_bytes())?;
        Ok(view)
    }

    // ---- Notes CRUD, Apple Notes Features (Folders, Pinning, Checklists, Lock, Attachments) ----

    pub fn upsert_note(
        &self,
        id: Option<&str>,
        title: &str,
        body: &str,
        category: Option<&str>,
        department: Option<&str>,
        tags: Vec<String>,
    ) -> Result<NoteItem, FormatError> {
        self.upsert_note_full(id, title, body, category, department, tags, None, None, None, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_note_full(
        &self,
        id: Option<&str>,
        title: &str,
        body: &str,
        category: Option<&str>,
        department: Option<&str>,
        tags: Vec<String>,
        folder: Option<&str>,
        pinned: Option<bool>,
        source_app: Option<&str>,
        source_ref: Option<&str>,
    ) -> Result<NoteItem, FormatError> {
        let clean_title = title.trim();
        if clean_title.is_empty() {
            return Err(FormatError::Validation("note title cannot be empty".into()));
        }
        let existing = id.and_then(|nid| self.load_notes().into_iter().find(|n| n.id == nid));
        if existing.as_ref().is_some_and(|e| e.locked) {
            return Err(FormatError::Validation(
                "Note is locked. Unlock it with your passphrase before editing.".into(),
            ));
        }
        let scrubbed_body = scrub_secrets(body).redacted_text;
        let now = Utc::now().to_rfc3339();
        let note_id = existing
            .as_ref()
            .map(|n| n.id.clone())
            .unwrap_or_else(|| format!("note_{}", &Uuid::new_v4().simple().to_string()[..8]));
        let rel_path = existing
            .as_ref()
            .map(|n| n.path.clone())
            .unwrap_or_else(|| format!("Notes/{}.md", safe_filename(clean_title, "Untitled")));

        let resolved_folder = folder
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| existing.as_ref().map(|e| e.folder.clone()))
            .unwrap_or_else(|| "Notes".into());

        let note = NoteItem {
            id: note_id,
            path: rel_path.clone(),
            title: clean_title.to_string(),
            folder: resolved_folder,
            category: category
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| existing.as_ref().map(|e| e.category.clone()))
                .unwrap_or_else(|| "note".into()),
            tags,
            aliases: existing.as_ref().map(|e| e.aliases.clone()).unwrap_or_default(),
            department: department
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| existing.as_ref().and_then(|e| e.department.clone())),
            author: existing.as_ref().and_then(|e| e.author.clone()),
            pinned: pinned.unwrap_or_else(|| existing.as_ref().is_some_and(|e| e.pinned)),
            locked: false,
            encrypted_blob: None,
            source_app: source_app
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| existing.as_ref().and_then(|e| e.source_app.clone())),
            source_ref: source_ref
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| existing.as_ref().and_then(|e| e.source_ref.clone())),
            attachments: existing.as_ref().map(|e| e.attachments.clone()).unwrap_or_default(),
            created: existing.as_ref().map(|e| e.created.clone()).unwrap_or_else(|| now.clone()),
            updated: now,
            body: scrubbed_body,
            raw_markdown: String::new(),
            word_count: 0,
            outgoing_links: Vec::new(),
        };
        let rendered = render_note_markdown(&note);
        let abs = safe_join(&self.root, &rel_path)?;
        atomic_write(&abs, rendered.as_bytes())?;

        self.load_notes()
            .into_iter()
            .find(|n| n.id == note.id)
            .ok_or_else(|| FormatError::Validation("failed to reload saved note".into()))
    }

    pub fn pin_note(&self, id: &str, pinned: bool) -> Result<NoteItem, FormatError> {
        let mut note = self
            .load_notes()
            .into_iter()
            .find(|n| n.id == id)
            .ok_or_else(|| FormatError::Validation("note not found".into()))?;
        note.pinned = pinned;
        note.updated = Utc::now().to_rfc3339();
        let abs = safe_join(&self.root, &note.path)?;
        atomic_write(&abs, render_note_markdown(&note).as_bytes())?;
        self.load_notes()
            .into_iter()
            .find(|n| n.id == id)
            .ok_or_else(|| FormatError::Validation("failed to reload note".into()))
    }

    pub fn move_note_folder(&self, id: &str, folder: &str) -> Result<NoteItem, FormatError> {
        let clean = folder.trim();
        if clean.is_empty() {
            return Err(FormatError::Validation("folder cannot be empty".into()));
        }
        let mut note = self
            .load_notes()
            .into_iter()
            .find(|n| n.id == id)
            .ok_or_else(|| FormatError::Validation("note not found".into()))?;
        note.folder = clean.to_string();
        note.updated = Utc::now().to_rfc3339();
        let abs = safe_join(&self.root, &note.path)?;
        atomic_write(&abs, render_note_markdown(&note).as_bytes())?;
        self.load_notes()
            .into_iter()
            .find(|n| n.id == id)
            .ok_or_else(|| FormatError::Validation("failed to reload note".into()))
    }

    /// Encrypts a note at rest using AES-256-GCM + PBKDF2-HMAC-SHA256.
    pub fn lock_note(&self, id: &str, passphrase: &str) -> Result<NoteItem, FormatError> {
        let mut note = self
            .load_notes()
            .into_iter()
            .find(|n| n.id == id)
            .ok_or_else(|| FormatError::Validation("note not found".into()))?;
        if note.locked {
            return Err(FormatError::Validation("note is already locked".into()));
        }
        let blob = crypto::encrypt_note_body(&note.body, passphrase)
            .map_err(FormatError::Validation)?;
        note.locked = true;
        note.encrypted_blob = Some(blob);
        note.body = "[Locked Note]".into();
        note.updated = Utc::now().to_rfc3339();
        let abs = safe_join(&self.root, &note.path)?;
        atomic_write(&abs, render_note_markdown(&note).as_bytes())?;
        self.load_notes()
            .into_iter()
            .find(|n| n.id == id)
            .ok_or_else(|| FormatError::Validation("failed to reload locked note".into()))
    }

    /// Unlocks a locked note with its passphrase. If `persist_unlocked` is true, writes plaintext
    /// back to disk; otherwise returns the decrypted note transiently for this session view.
    pub fn unlock_note(
        &self,
        id: &str,
        passphrase: &str,
        persist_unlocked: bool,
    ) -> Result<NoteItem, FormatError> {
        let mut note = self
            .load_notes()
            .into_iter()
            .find(|n| n.id == id)
            .ok_or_else(|| FormatError::Validation("note not found".into()))?;
        if !note.locked {
            return Ok(note);
        }
        let blob = note
            .encrypted_blob
            .as_deref()
            .ok_or_else(|| FormatError::Validation("encrypted blob missing".into()))?;
        let plain = crypto::decrypt_note_body(blob, passphrase)
            .map_err(FormatError::Validation)?;
        note.body = plain;
        note.word_count = note.body.split_whitespace().count();
        note.outgoing_links = extract_wikilinks(&note.body);
        if persist_unlocked {
            note.locked = false;
            note.encrypted_blob = None;
            note.updated = Utc::now().to_rfc3339();
            let abs = safe_join(&self.root, &note.path)?;
            atomic_write(&abs, render_note_markdown(&note).as_bytes())?;
            return self
                .load_notes()
                .into_iter()
                .find(|n| n.id == id)
                .ok_or_else(|| FormatError::Validation("failed to reload unlocked note".into()));
        }
        Ok(note)
    }

    /// Toggles the Nth Markdown checkbox (`- [ ]` <-> `- [x]`) in a note atomically on disk.
    pub fn toggle_note_checkbox(&self, id: &str, checkbox_index: usize) -> Result<NoteItem, FormatError> {
        let mut note = self
            .load_notes()
            .into_iter()
            .find(|n| n.id == id)
            .ok_or_else(|| FormatError::Validation("note not found".into()))?;
        if note.locked {
            return Err(FormatError::Validation("cannot toggle checklist on a locked note".into()));
        }
        let mut seen = 0usize;
        let mut toggled = false;
        let updated_lines: Vec<String> = note
            .body
            .lines()
            .map(|line| {
                let trimmed = line.trim_start();
                let indent_len = line.len() - trimmed.len();
                let indent = &line[..indent_len];
                if let Some(rest) = trimmed.strip_prefix("- [ ] ") {
                    if seen == checkbox_index {
                        seen += 1;
                        toggled = true;
                        return format!("{indent}- [x] {rest}");
                    }
                    seen += 1;
                } else if let Some(rest) = trimmed
                    .strip_prefix("- [x] ")
                    .or_else(|| trimmed.strip_prefix("- [X] "))
                {
                    if seen == checkbox_index {
                        seen += 1;
                        toggled = true;
                        return format!("{indent}- [ ] {rest}");
                    }
                    seen += 1;
                }
                line.to_string()
            })
            .collect();
        if !toggled {
            return Err(FormatError::Validation("checkbox index out of range".into()));
        }
        note.body = updated_lines.join("\n");
        note.updated = Utc::now().to_rfc3339();
        let abs = safe_join(&self.root, &note.path)?;
        atomic_write(&abs, render_note_markdown(&note).as_bytes())?;
        self.load_notes()
            .into_iter()
            .find(|n| n.id == id)
            .ok_or_else(|| FormatError::Validation("failed to reload note".into()))
    }

    /// Saves a real binary attachment under `Attachments/<note_id>/<safe_name>` and links it in frontmatter.
    pub fn add_note_attachment(
        &self,
        note_id: &str,
        filename: &str,
        mime: &str,
        bytes: &[u8],
    ) -> Result<(NoteItem, NoteAttachment), FormatError> {
        if bytes.is_empty() || bytes.len() > 10 * 1024 * 1024 {
            return Err(FormatError::Validation("attachment must be between 1 byte and 10 MB".into()));
        }
        let mut note = self
            .load_notes()
            .into_iter()
            .find(|n| n.id == note_id)
            .ok_or_else(|| FormatError::Validation("note not found".into()))?;
        if note.locked {
            return Err(FormatError::Validation("unlock note before attaching files".into()));
        }
        let clean_name = safe_filename(filename, "attachment.bin");
        let ext = Path::new(filename)
            .extension()
            .and_then(|s| s.to_str())
            .filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric()))
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        let final_name = if clean_name.to_ascii_lowercase().ends_with(&ext.to_ascii_lowercase()) {
            clean_name
        } else {
            format!("{clean_name}{ext}")
        };
        let att_id = format!("att_{}", &Uuid::new_v4().simple().to_string()[..8]);
        let rel = format!("Attachments/{}/{}-{}", safe_filename(note_id, "note"), att_id, final_name);
        let abs = safe_join(&self.root, &rel)?;
        atomic_write(&abs, bytes)?;
        let att = NoteAttachment {
            id: att_id,
            name: final_name,
            mime: mime.to_string(),
            path: rel,
            size_bytes: bytes.len() as u64,
        };
        note.attachments.push(att.clone());
        note.updated = Utc::now().to_rfc3339();
        let note_abs = safe_join(&self.root, &note.path)?;
        atomic_write(&note_abs, render_note_markdown(&note).as_bytes())?;
        let reloaded = self
            .load_notes()
            .into_iter()
            .find(|n| n.id == note_id)
            .ok_or_else(|| FormatError::Validation("failed to reload note".into()))?;
        Ok((reloaded, att))
    }

    /// Saves a pulled Enterprise Department SKILL.md locally under `Skills/enterprise-<slug>/SKILL.md`.
    #[allow(clippy::too_many_arguments)]
    pub fn save_enterprise_skill(
        &self,
        id: &str,
        slug: &str,
        name: &str,
        description: &str,
        department: &str,
        version: &str,
        body: &str,
    ) -> Result<SkillItem, FormatError> {
        let safe_slug = slugify(&format!("ent-{slug}"));
        let rel = format!("Skills/{safe_slug}/SKILL.md");
        let esc = |s: &str| serde_json::to_string(&s.replace(['\r', '\n'], " ")).unwrap_or_else(|_| "\"\"".into());
        let md = format!(
            "---\nid: {}\nslug: {}\nname: {}\ndescription: {}\ndepartment: {}\nversion: {}\nstatus: \"enterprise-synced\"\n---\n\n{}\n",
            esc(id),
            esc(&safe_slug),
            esc(name),
            esc(description),
            esc(department),
            esc(version),
            body.trim()
        );
        let abs = safe_join(&self.root, &rel)?;
        atomic_write(&abs, md.as_bytes())?;
        self.load_skills()
            .into_iter()
            .find(|s| s.slug == safe_slug)
            .ok_or_else(|| FormatError::Validation("failed to reload synced enterprise skill".into()))
    }

    pub fn delete_note(&self, id: &str) -> Result<bool, FormatError> {
        let Some(note) = self.load_notes().into_iter().find(|n| n.id == id) else {
            return Ok(false);
        };
        let abs = safe_join(&self.root, &note.path)?;
        if abs.exists() {
            fs::remove_file(abs)?;
        }
        Ok(true)
    }

    pub fn note_mentions(&self, note_id: &str) -> Option<NoteMentionsView> {
        let notes = self.load_notes();
        let target = notes.iter().find(|n| n.id == note_id)?;
        let mut backlinks = Vec::new();
        for other in &notes {
            if other.id == target.id {
                continue;
            }
            let linked = other.outgoing_links.iter().any(|l| {
                l.eq_ignore_ascii_case(&target.title) || l.eq_ignore_ascii_case(&target.id)
            });
            if linked {
                let excerpt = other
                    .body
                    .lines()
                    .find(|l| {
                        l.to_ascii_lowercase().contains(&target.title.to_ascii_lowercase())
                            || l.to_ascii_lowercase().contains(&target.id.to_ascii_lowercase())
                    })
                    .unwrap_or("")
                    .trim()
                    .chars()
                    .take(160)
                    .collect();
                backlinks.push(BacklinkEntry {
                    note_id: other.id.clone(),
                    title: other.title.clone(),
                    path: other.path.clone(),
                    excerpt,
                });
            }
        }
        let unlinked: Vec<MentionRecord> = scan_all_unlinked_mentions(&notes, 50)
            .into_iter()
            .filter(|m| m.target_note_id == target.id)
            .collect();
        Some(NoteMentionsView {
            note_id: target.id.clone(),
            title: target.title.clone(),
            backlinks,
            unlinked,
        })
    }

    /// Converts the first unlinked mention of `target_note_id` inside `source_note_id` into a canonical `[[Title]]`.
    pub fn link_mention(
        &self,
        source_note_id: &str,
        target_note_id: &str,
    ) -> Result<String, FormatError> {
        let notes = self.load_notes();
        let source = notes
            .iter()
            .find(|n| n.id == source_note_id)
            .ok_or_else(|| FormatError::Validation("source note not found".into()))?;
        let target = notes
            .iter()
            .find(|n| n.id == target_note_id)
            .ok_or_else(|| FormatError::Validation("target note not found".into()))?;
        let (updated_raw, matched) =
            link_first_mention(&source.raw_markdown, &target.title, &target.aliases)
                .ok_or_else(|| FormatError::Validation("mention not found or already linked".into()))?;
        let abs = safe_join(&self.root, &source.path)?;
        atomic_write(&abs, updated_raw.as_bytes())?;
        Ok(matched)
    }

    // ---- Tasks CRUD ----

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_task(
        &self,
        id: Option<&str>,
        title: &str,
        body: &str,
        status: &str,
        priority: &str,
        assignee: Option<String>,
        due: Option<String>,
        source: Option<String>,
        orb: Option<String>,
        tags: Vec<String>,
    ) -> Result<TaskItem, FormatError> {
        let clean_title = scrub_secrets(title.trim()).redacted_text;
        if clean_title.is_empty() {
            return Err(FormatError::Validation("task title cannot be empty".into()));
        }
        let valid_status = match status {
            "todo" | "in-progress" | "done" | "cancelled" => status,
            _ => "todo",
        };
        let valid_prio = match priority {
            "low" | "medium" | "high" | "urgent" => priority,
            _ => "medium",
        };
        let existing = id.and_then(|tid| self.load_tasks().into_iter().find(|t| t.id == tid));
        let now = Utc::now().to_rfc3339();
        let task_id = existing
            .as_ref()
            .map(|t| t.id.clone())
            .unwrap_or_else(|| format!("tsk_{}", &Uuid::new_v4().simple().to_string()[..8]));
        let rel_path = existing
            .as_ref()
            .map(|t| t.path.clone())
            .unwrap_or_else(|| format!("Tasks/{}.md", safe_filename(&clean_title, "Task")));

        let task = TaskItem {
            id: task_id.clone(),
            path: rel_path.clone(),
            title: clean_title,
            status: valid_status.into(),
            priority: valid_prio.into(),
            assignee: assignee.or_else(|| existing.as_ref().and_then(|e| e.assignee.clone())),
            due: due.or_else(|| existing.as_ref().and_then(|e| e.due.clone())),
            source: source.or_else(|| existing.as_ref().and_then(|e| e.source.clone())),
            orb: orb.or_else(|| existing.as_ref().and_then(|e| e.orb.clone())),
            tags,
            created: existing.as_ref().map(|e| e.created.clone()).unwrap_or_else(|| now.clone()),
            updated: now,
            body: scrub_secrets(body).redacted_text,
        };
        let rendered = render_task_markdown(&task);
        let abs = safe_join(&self.root, &rel_path)?;
        atomic_write(&abs, rendered.as_bytes())?;
        self.load_tasks()
            .into_iter()
            .find(|t| t.id == task_id)
            .ok_or_else(|| FormatError::Validation("failed to reload saved task".into()))
    }

    pub fn delete_task(&self, id: &str) -> Result<bool, FormatError> {
        let Some(task) = self.load_tasks().into_iter().find(|t| t.id == id) else {
            return Ok(false);
        };
        let abs = safe_join(&self.root, &task.path)?;
        if abs.exists() {
            fs::remove_file(abs)?;
        }
        Ok(true)
    }

    pub fn import_zip(&self, bytes: &[u8]) -> Result<ZipImportReport, FormatError> {
        import_noura_zip(&self.root, bytes)
    }

    pub fn export_zip(&self) -> Result<Vec<u8>, FormatError> {
        export_noura_zip(&self.root)
    }
}

fn collect_markdown_files(
    root: &Path,
    dir: &Path,
    on_file: &mut dyn FnMut(String, String),
) {
    if !dir.exists() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_markdown_files(root, &p, on_file);
        } else if p.extension().and_then(|s| s.to_str()) == Some("md")
            && let Ok(raw) = fs::read_to_string(&p) {
                let rel = p
                    .strip_prefix(root)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                on_file(rel, raw);
            }
    }
}

pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn full_vault_lifecycle_search_mentions_genui_and_zip_roundtrip() {
        let dir = tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Rain Test Vault").unwrap();

        let ov = vault.overview();
        assert!(ov.notes.len() >= 6);
        assert!(ov.tasks.len() >= 4);
        assert_eq!(ov.orbs.len(), 3);
        assert_eq!(ov.skills.len(), 2);
        assert!(ov.graph.nodes.len() >= 12);
        // Deliberate unlinked mentions exist in starter vault
        assert!(!ov.unlinked_mentions.is_empty());

        // Search via embedded SQLite FTS5
        let hits = vault.search("DORA Margin", 10);
        assert!(!hits.is_empty());

        // 1-click link mention turns plain prose into [[wikilink]] on disk
        let first = ov.unlinked_mentions[0].clone();
        let matched = vault
            .link_mention(&first.source_note_id, &first.target_note_id)
            .unwrap();
        assert!(!matched.is_empty());
        let after = vault.note_mentions(&first.target_note_id).unwrap();
        assert!(after.backlinks.iter().any(|b| b.note_id == first.source_note_id));

        // GenUI synthesis produces structured widgets grounded in vault
        let doc = vault.generate_genui("Visualize my entire Second Brain", "rust-local", None);
        assert_eq!(doc.lens, "executive_overview");
        assert!(doc.blocks.len() >= 5);

        // Noura v1 .zip export & import roundtrip into a fresh folder
        let zip_bytes = vault.export_zip().unwrap();
        let dir2 = tempdir().unwrap();
        let report = import_noura_zip(dir2.path(), &zip_bytes).unwrap();
        assert!(report.imported_files >= 15);
        assert!(report.paths.contains(&".noura/workspace.yaml".to_string()));
    }
}
