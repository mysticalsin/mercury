//! Halos Mac On-Device Read-Only Connectors in pure Rust.
//! Strictly read-only: NEVER edits, sends, or modifies source macOS apps or user files.
//! Copies WAL-backed macOS SQLite databases into a temporary snapshot before querying so
//! live apps (Apple Notes, Messages, Things 3, WhatsApp, Podcasts) are never locked.
//!
//! Supported connectors:
//! 1. `apple_notes`     - Apple Notes (`NoteStore.sqlite` + gzipped protobuf `ZDATA` reader)
//! 2. `imessage`        - Apple Messages (`~/Library/Messages/chat.db`)
//! 3. `apple_reminders` - Apple Reminders (macOS JXA `osascript` read-only + JSON/ICS import)
//! 4. `things3`         - Things 3 (`Things Database.thingsdatabase/main.sqlite`)
//! 5. `obsidian`        - Obsidian Vaults (auto-detects `obsidian.json` or user folder)
//! 6. `whatsapp`        - WhatsApp for Mac (`ChatStorage.sqlite`)
//! 7. `apple_podcasts`  - Apple Podcasts (`MTLibrary.sqlite`)
//! 8. `local_folders`   - Local Folders (`.md`, `.txt`, `.csv`, `.json`, `.rtf`, `.html`, `.pdf`)

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use chrono::{DateTime, TimeZone, Utc};
use flate2::read::GzDecoder;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::WorkspaceVault;
use crate::format::{FormatError, safe_filename};

const CONNECTORS_STATE_PATH: &str = ".rain/connectors.json";
const APPLE_EPOCH_UNIX_SECS: i64 = 978_307_200; // 2001-01-01T00:00:00Z
const MAX_LOCAL_FILE_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorConfig {
    pub id: String,
    pub enabled: bool,
    pub paused: bool,
    #[serde(default)]
    pub custom_path: Option<String>,
    #[serde(default)]
    pub watched_folders: Vec<String>,
    #[serde(default)]
    pub selected_chats: Vec<String>,
    #[serde(default)]
    pub last_synced_at: Option<String>,
    #[serde(default)]
    pub synced_count: usize,
    #[serde(default)]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorDescriptor {
    pub id: String,
    pub name: String,
    pub category: String, // apple | productivity | messaging | knowledge | files
    pub description: String,
    pub read_only: bool,
    pub requires_fda: bool,
    pub default_path: Option<String>,
    pub effective_path: Option<String>,
    pub detected_on_disk: bool,
    pub enabled: bool,
    pub paused: bool,
    pub watched_folders: Vec<String>,
    pub selected_chats: Vec<String>,
    pub last_synced_at: Option<String>,
    pub synced_count: usize,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConnectorReport {
    pub connector_id: String,
    pub synced_notes: usize,
    pub skipped: usize,
    pub removed_stale: usize,
    pub synced_at: String,
    pub message: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorUpdateInput {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub paused: Option<bool>,
    #[serde(default)]
    pub custom_path: Option<String>,
    #[serde(default)]
    pub watched_folders: Option<Vec<String>>,
    #[serde(default)]
    pub selected_chats: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
struct ImportedDoc {
    source_ref: String,
    title: String,
    folder: String,
    body: String,
    tags: Vec<String>,
    category: String,
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn default_path_for(id: &str) -> Option<PathBuf> {
    let home = home_dir()?;
    match id {
        "apple_notes" => Some(
            home.join("Library/Group Containers/group.com.apple.notes/NoteStore.sqlite"),
        ),
        "imessage" => Some(home.join("Library/Messages/chat.db")),
        "apple_reminders" => None,
        "things3" => {
            let base = home.join(
                "Library/Group Containers/JLMPQHK86H.com.culturedcode.ThingsMac",
            );
            if let Ok(entries) = fs::read_dir(&base) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|n| n.starts_with("ThingsData-"))
                    {
                        let db = p.join("Things Database.thingsdatabase/main.sqlite");
                        if db.exists() {
                            return Some(db);
                        }
                    }
                }
            }
            Some(base.join("ThingsData-Default/Things Database.thingsdatabase/main.sqlite"))
        }
        "obsidian" => {
            let cfg = home.join("Library/Application Support/obsidian/obsidian.json");
            if let Ok(raw) = fs::read_to_string(&cfg)
                && let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw)
                && let Some(vaults) = v.get("vaults").and_then(|x| x.as_object())
            {
                for (_, item) in vaults {
                    if let Some(p) = item.get("path").and_then(|s| s.as_str()) {
                        return Some(PathBuf::from(p));
                    }
                }
            }
            Some(home.join("Documents/Obsidian"))
        }
        "whatsapp" => Some(
            home.join("Library/Group Containers/group.net.whatsapp.WhatsApp.shared/ChatStorage.sqlite"),
        ),
        "apple_podcasts" => Some(
            home.join("Library/Group Containers/243LU875E5.groups.com.apple.podcasts/Documents/MTLibrary.sqlite"),
        ),
        "local_folders" => Some(home.join("Documents")),
        _ => None,
    }
}

struct ConnectorMeta {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    description: &'static str,
    requires_fda: bool,
}

const CATALOG: &[ConnectorMeta] = &[
    ConnectorMeta {
        id: "apple_notes",
        name: "Apple Notes",
        category: "apple",
        description: "Reads NoteStore.sqlite (gzipped protobuf bodies) read-only into your Mind.",
        requires_fda: true,
    },
    ConnectorMeta {
        id: "imessage",
        name: "iMessage & Messages",
        category: "messaging",
        description: "Reads selected conversations from ~/Library/Messages/chat.db grouped by month.",
        requires_fda: true,
    },
    ConnectorMeta {
        id: "apple_reminders",
        name: "Apple Reminders",
        category: "apple",
        description: "Syncs Reminders lists, due dates, priorities, and recent completions read-only.",
        requires_fda: false,
    },
    ConnectorMeta {
        id: "things3",
        name: "Things 3",
        category: "productivity",
        description: "Imports Today, Inbox, Projects, and Areas from Things 3 SQLite database.",
        requires_fda: true,
    },
    ConnectorMeta {
        id: "obsidian",
        name: "Obsidian Vault",
        category: "knowledge",
        description: "Syncs Markdown notes and YYYY-MM-DD daily notes, skipping .obsidian and .trash.",
        requires_fda: false,
    },
    ConnectorMeta {
        id: "whatsapp",
        name: "WhatsApp for Mac",
        category: "messaging",
        description: "Reads chosen chats from WhatsApp Desktop ChatStorage.sqlite grouped by day.",
        requires_fda: true,
    },
    ConnectorMeta {
        id: "apple_podcasts",
        name: "Apple Podcasts",
        category: "apple",
        description: "Imports followed shows and played episode history from MTLibrary.sqlite.",
        requires_fda: true,
    },
    ConnectorMeta {
        id: "local_folders",
        name: "Local Folders & Files",
        category: "files",
        description: "Indexes .md, .txt, .csv, .json, .rtf, .html, and .pdf files from chosen folders.",
        requires_fda: false,
    },
];

fn load_configs(vault_root: &Path) -> HashMap<String, ConnectorConfig> {
    let p = vault_root.join(CONNECTORS_STATE_PATH);
    let list: Vec<ConnectorConfig> = fs::read(&p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    list.into_iter().map(|c| (c.id.clone(), c)).collect()
}

fn save_configs(vault_root: &Path, map: &HashMap<String, ConnectorConfig>) -> Result<(), String> {
    let p = vault_root.join(CONNECTORS_STATE_PATH);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut list: Vec<ConnectorConfig> = map.values().cloned().collect();
    list.sort_by(|a, b| a.id.cmp(&b.id));
    fs::write(&p, serde_json::to_vec_pretty(&list).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

pub fn list_connectors(vault: &WorkspaceVault) -> Vec<ConnectorDescriptor> {
    let configs = load_configs(vault.root());
    let notes = vault.load_notes();

    CATALOG
        .iter()
        .map(|meta| {
            let cfg = configs.get(meta.id);
            let default_p = default_path_for(meta.id);
            let effective_p = cfg
                .and_then(|c| c.custom_path.as_ref())
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .or_else(|| default_p.clone());

            let detected = if meta.id == "apple_reminders" {
                cfg!(target_os = "macos")
                    || effective_p.as_ref().is_some_and(|p| p.exists())
            } else if meta.id == "local_folders" {
                let folders = cfg.map(|c| &c.watched_folders);
                folders
                    .map(|f| f.iter().any(|p| Path::new(p).exists()))
                    .unwrap_or_else(|| effective_p.as_ref().is_some_and(|p| p.exists()))
            } else {
                effective_p.as_ref().is_some_and(|p| p.exists())
            };

            let live_count = notes
                .iter()
                .filter(|n| n.source_app.as_deref() == Some(meta.id))
                .count();

            ConnectorDescriptor {
                id: meta.id.to_string(),
                name: meta.name.to_string(),
                category: meta.category.to_string(),
                description: meta.description.to_string(),
                read_only: true,
                requires_fda: meta.requires_fda,
                default_path: default_p.map(|p| p.display().to_string()),
                effective_path: effective_p.map(|p| p.display().to_string()),
                detected_on_disk: detected,
                enabled: cfg.map(|c| c.enabled).unwrap_or(false),
                paused: cfg.map(|c| c.paused).unwrap_or(false),
                watched_folders: cfg.map(|c| c.watched_folders.clone()).unwrap_or_default(),
                selected_chats: cfg.map(|c| c.selected_chats.clone()).unwrap_or_default(),
                last_synced_at: cfg.and_then(|c| c.last_synced_at.clone()),
                synced_count: live_count.max(cfg.map(|c| c.synced_count).unwrap_or(0)),
                last_error: cfg.and_then(|c| c.last_error.clone()),
            }
        })
        .collect()
}

pub fn update_connector(
    vault: &WorkspaceVault,
    id: &str,
    input: ConnectorUpdateInput,
) -> Result<ConnectorDescriptor, String> {
    if !CATALOG.iter().any(|c| c.id == id) {
        return Err(format!("Unknown connector: {id}"));
    }
    let mut map = load_configs(vault.root());
    let entry = map.entry(id.to_string()).or_insert_with(|| ConnectorConfig {
        id: id.to_string(),
        enabled: true,
        paused: false,
        custom_path: None,
        watched_folders: Vec::new(),
        selected_chats: Vec::new(),
        last_synced_at: None,
        synced_count: 0,
        last_error: None,
    });
    if let Some(en) = input.enabled {
        entry.enabled = en;
    }
    if let Some(p) = input.paused {
        entry.paused = p;
    }
    if let Some(cp) = input.custom_path {
        let trimmed = cp.trim().to_string();
        entry.custom_path = if trimmed.is_empty() { None } else { Some(trimmed) };
    }
    if let Some(wf) = input.watched_folders {
        entry.watched_folders = wf
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(sc) = input.selected_chats {
        entry.selected_chats = sc
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    save_configs(vault.root(), &map)?;
    list_connectors(vault)
        .into_iter()
        .find(|d| d.id == id)
        .ok_or_else(|| "Connector disappeared".into())
}

/// Disconnects a connector and optionally purges ONLY its synced copies inside Local Brain.
/// Original source macOS apps & local folders are NEVER touched.
pub fn disconnect_connector(
    vault: &WorkspaceVault,
    id: &str,
    remove_synced_copies: bool,
) -> Result<usize, String> {
    if !CATALOG.iter().any(|c| c.id == id) {
        return Err(format!("Unknown connector: {id}"));
    }
    let mut removed = 0usize;
    if remove_synced_copies {
        let notes = vault.load_notes();
        for n in notes {
            if n.source_app.as_deref() == Some(id)
                && vault.delete_note(&n.id).unwrap_or(false)
            {
                removed += 1;
            }
        }
    }
    let mut map = load_configs(vault.root());
    if let Some(cfg) = map.get_mut(id) {
        cfg.enabled = false;
        cfg.paused = false;
        cfg.synced_count = 0;
        cfg.last_error = None;
    }
    save_configs(vault.root(), &map)?;
    Ok(removed)
}

/// Executes a live read-only sync for one connector and idempotently upserts Markdown notes
/// into the user's Local Brain vault.
pub fn sync_connector(
    vault: &WorkspaceVault,
    id: &str,
    override_path: Option<&str>,
) -> Result<SyncConnectorReport, String> {
    if !CATALOG.iter().any(|c| c.id == id) {
        return Err(format!("Unknown connector: {id}"));
    }
    let mut map = load_configs(vault.root());
    let cfg = map.entry(id.to_string()).or_insert_with(|| ConnectorConfig {
        id: id.to_string(),
        enabled: true,
        paused: false,
        custom_path: None,
        watched_folders: Vec::new(),
        selected_chats: Vec::new(),
        last_synced_at: None,
        synced_count: 0,
        last_error: None,
    });
    if cfg.paused {
        return Err(format!("Connector '{id}' is paused. Resume it before syncing."));
    }
    if let Some(p) = override_path.filter(|s| !s.trim().is_empty()) {
        cfg.custom_path = Some(p.trim().to_string());
    }
    let effective_path = cfg
        .custom_path
        .as_ref()
        .map(PathBuf::from)
        .or_else(|| default_path_for(id));

    let docs_res: Result<Vec<ImportedDoc>, String> = match id {
        "apple_notes" => {
            let p = effective_path.ok_or("Apple Notes NoteStore.sqlite path not configured.")?;
            read_apple_notes_sqlite(&p)
        }
        "imessage" => {
            let p = effective_path.ok_or("iMessage chat.db path not configured.")?;
            read_imessage_sqlite(&p, &cfg.selected_chats)
        }
        "apple_reminders" => read_apple_reminders(effective_path.as_deref()),
        "things3" => {
            let p = effective_path.ok_or("Things 3 SQLite path not configured.")?;
            read_things3_sqlite(&p)
        }
        "obsidian" => {
            let p = effective_path.ok_or("Obsidian vault folder not configured.")?;
            read_obsidian_vault(&p)
        }
        "whatsapp" => {
            let p = effective_path.ok_or("WhatsApp ChatStorage.sqlite path not configured.")?;
            read_whatsapp_sqlite(&p, &cfg.selected_chats)
        }
        "apple_podcasts" => {
            let p = effective_path.ok_or("Apple Podcasts MTLibrary.sqlite path not configured.")?;
            read_apple_podcasts_sqlite(&p)
        }
        "local_folders" => {
            let mut folders = cfg.watched_folders.clone();
            if let Some(p) = effective_path
                && folders.is_empty()
            {
                folders.push(p.display().to_string());
            }
            if folders.is_empty() {
                Err("Add at least one local folder to watch before syncing.".into())
            } else {
                read_local_folders(&folders)
            }
        }
        _ => Err(format!("Unsupported connector: {id}")),
    };

    let docs = match docs_res {
        Ok(d) => d,
        Err(err) => {
            cfg.last_error = Some(err.clone());
            let _ = save_configs(vault.root(), &map);
            return Err(err);
        }
    };

    // Idempotent sync by (source_app, source_ref): update existing notes in place, insert new ones.
    let existing = vault.load_notes();
    let existing_by_ref: HashMap<String, String> = existing
        .iter()
        .filter(|n| n.source_app.as_deref() == Some(id))
        .filter_map(|n| n.source_ref.as_ref().map(|r| (r.clone(), n.id.clone())))
        .collect();

    let mut synced = 0usize;
    let mut skipped = 0usize;
    let mut seen_refs = std::collections::HashSet::new();

    for doc in docs {
        if doc.body.trim().is_empty() {
            skipped += 1;
            continue;
        }
        seen_refs.insert(doc.source_ref.clone());
        let existing_id = existing_by_ref.get(&doc.source_ref).map(|s| s.as_str());
        match vault.upsert_note_full(
            existing_id,
            &doc.title,
            &doc.body,
            Some(&doc.category),
            None,
            doc.tags,
            Some(&doc.folder),
            None,
            Some(id),
            Some(&doc.source_ref),
        ) {
            Ok(_) => synced += 1,
            Err(FormatError::Validation(_)) => skipped += 1,
            Err(e) => return Err(e.to_string()),
        }
    }

    // Remove stale docs whose source files/notes were deleted upstream (never touching original files!)
    let mut removed_stale = 0usize;
    for (old_ref, old_id) in existing_by_ref {
        if !seen_refs.contains(&old_ref) && vault.delete_note(&old_id).unwrap_or(false) {
            removed_stale += 1;
        }
    }

    let now = Utc::now().to_rfc3339();
    cfg.enabled = true;
    cfg.last_synced_at = Some(now.clone());
    cfg.synced_count = synced;
    cfg.last_error = None;
    save_configs(vault.root(), &map)?;

    Ok(SyncConnectorReport {
        connector_id: id.to_string(),
        synced_notes: synced,
        skipped,
        removed_stale,
        synced_at: now,
        message: format!(
            "Synced {synced} item(s) from {id} ({removed_stale} stale removed, {skipped} skipped)."
        ),
    })
}

/// Copies a SQLite database (plus optional `-wal` and `-shm` sidecars) to a temporary directory
/// and opens it strictly read-only so live macOS apps are never locked.
fn open_sqlite_snapshot(db_path: &Path) -> Result<(Connection, PathBuf), String> {
    if !db_path.exists() {
        return Err(format!(
            "Database not found at {}. On macOS, grant Full Disk Access in System Settings > Privacy & Security, or provide a custom path.",
            db_path.display()
        ));
    }
    let snap_dir = std::env::temp_dir().join(format!("rain-snap-{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&snap_dir).map_err(|e| format!("Failed creating snapshot dir: {e}"))?;
    let snap_db = snap_dir.join("db.sqlite");
    fs::copy(db_path, &snap_db).map_err(|e| {
        format!(
            "Cannot read {} ({e}). Grant Full Disk Access on macOS if reading ~/Library.",
            db_path.display()
        )
    })?;
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{suffix}", db_path.display()));
        if sidecar.exists() {
            let _ = fs::copy(&sidecar, snap_dir.join(format!("db.sqlite{suffix}")));
        }
    }
    let conn = Connection::open_with_flags(&snap_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("SQLite open failed: {e}"))?;
    Ok((conn, snap_dir))
}

fn format_apple_ts(raw: f64) -> String {
    let secs = if raw.abs() > 1e12 {
        (raw / 1e9) as i64 + APPLE_EPOCH_UNIX_SECS
    } else {
        raw as i64 + APPLE_EPOCH_UNIX_SECS
    };
    Utc.timestamp_opt(secs, 0)
        .single()
        .map(|dt: DateTime<Utc>| dt.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "2026-01-01 00:00".into())
}

// ============================================================================
// 1. Apple Notes (NoteStore.sqlite + gzipped protobuf ZDATA decoder)
// ============================================================================

/// Decodes Apple Notes' gzipped protobuf `ZDATA` blob into plain UTF-8 note text.
/// Apple Notes stores a gzip stream wrapping `NoteStoreProto { document (field 2) { note (field 3) { note_text (field 2, string) } } }`.
pub fn decode_apple_notes_zdata(raw: &[u8]) -> Option<String> {
    let bytes = if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        let mut decoder = GzDecoder::new(raw);
        let mut out = Vec::new();
        decoder.read_to_end(&mut out).ok()?;
        out
    } else {
        raw.to_vec()
    };

    // Walk protobuf length-delimited fields recursively and collect the longest valid UTF-8 text block.
    let mut best = String::new();
    extract_protobuf_strings(&bytes, 0, &mut best);
    let trimmed = best.trim().to_string();
    if trimmed.is_empty() { None } else { Some(trimmed) }
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut val = 0u64;
    let mut shift = 0u32;
    while *pos < buf.len() && shift < 64 {
        let b = buf[*pos];
        *pos += 1;
        val |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            return Some(val);
        }
        shift += 7;
    }
    None
}

fn extract_protobuf_strings(buf: &[u8], depth: u8, best: &mut String) {
    if depth > 6 {
        return;
    }
    let mut pos = 0usize;
    while pos < buf.len() {
        let Some(tag) = read_varint(buf, &mut pos) else {
            break;
        };
        let wire_type = tag & 0x07;
        match wire_type {
            0 => {
                if read_varint(buf, &mut pos).is_none() {
                    break;
                }
            }
            1 => {
                if pos + 8 > buf.len() {
                    break;
                }
                pos += 8;
            }
            2 => {
                let Some(len_u64) = read_varint(buf, &mut pos) else {
                    break;
                };
                let len = len_u64 as usize;
                if pos + len > buf.len() {
                    break;
                }
                let slice = &buf[pos..pos + len];
                pos += len;

                if let Ok(s) = std::str::from_utf8(slice) {
                    let printable = s
                        .chars()
                        .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
                        .count();
                    if printable == s.chars().count() && s.trim().len() > best.len() {
                        *best = s.to_string();
                    }
                }
                // Also descend in case this length-delimited field is a nested protobuf message
                extract_protobuf_strings(slice, depth + 1, best);
            }
            5 => {
                if pos + 4 > buf.len() {
                    break;
                }
                pos += 4;
            }
            _ => break,
        }
    }
}

fn read_apple_notes_sqlite(db_path: &Path) -> Result<Vec<ImportedDoc>, String> {
    let (conn, snap_dir) = open_sqlite_snapshot(db_path)?;
    let mut stmt = conn
        .prepare(
            "SELECT o.Z_PK, COALESCE(o.ZTITLE1, ''), COALESCE(o.ZSNIPPET, ''), COALESCE(f.ZTITLE2, 'Apple Notes'), d.ZDATA \
             FROM ZICCLOUDSYNCINGOBJECT o \
             LEFT JOIN ZICNOTEDATA d ON d.ZNOTE = o.Z_PK \
             LEFT JOIN ZICCLOUDSYNCINGOBJECT f ON f.Z_PK = o.ZFOLDER \
             WHERE (o.ZTITLE1 IS NOT NULL OR d.ZDATA IS NOT NULL) \
               AND COALESCE(o.ZMARKEDFORDELETION, 0) = 0 \
               AND COALESCE(o.ZISPASSWORDPROTECTED, 0) = 0 \
             LIMIT 500",
        )
        .map_err(|e| format!("Apple Notes query failed: {e}"))?;

    let rows = stmt
        .query_map([], |r| {
            let pk: i64 = r.get(0)?;
            let title: String = r.get(1)?;
            let snippet: String = r.get(2)?;
            let folder: String = r.get(3)?;
            let zdata: Option<Vec<u8>> = r.get(4)?;
            Ok((pk, title, snippet, folder, zdata))
        })
        .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for row in rows.flatten() {
        let (pk, raw_title, snippet, folder, zdata) = row;
        let decoded = zdata.as_deref().and_then(decode_apple_notes_zdata);
        let body = decoded.unwrap_or_else(|| {
            if snippet.is_empty() {
                raw_title.clone()
            } else {
                format!("{raw_title}\n\n{snippet}")
            }
        });
        let title = if !raw_title.trim().is_empty() {
            raw_title.trim().to_string()
        } else {
            body.lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("Apple Note")
                .trim()
                .chars()
                .take(72)
                .collect()
        };
        out.push(ImportedDoc {
            source_ref: format!("apple-note:{pk}"),
            title,
            folder: format!("Apple Notes/{}", safe_filename(&folder, "Notes")),
            body,
            tags: vec!["apple-notes".into()],
            category: "apple-note".into(),
        });
    }
    let _ = fs::remove_dir_all(snap_dir);
    Ok(out)
}

// ============================================================================
// 2. iMessage / Apple Messages (~/Library/Messages/chat.db)
// ============================================================================

fn read_imessage_sqlite(db_path: &Path, selected_chats: &[String]) -> Result<Vec<ImportedDoc>, String> {
    let (conn, snap_dir) = open_sqlite_snapshot(db_path)?;
    let mut stmt = conn
        .prepare(
            "SELECT COALESCE(c.display_name, c.chat_identifier, h.id, 'Unknown'), \
                    COALESCE(m.text, ''), m.is_from_me, COALESCE(m.date, 0) \
             FROM message m \
             JOIN chat_message_join cmj ON cmj.message_id = m.ROWID \
             JOIN chat c ON c.ROWID = cmj.chat_id \
             LEFT JOIN handle h ON h.ROWID = m.handle_id \
             WHERE m.text IS NOT NULL AND TRIM(m.text) != '' \
             ORDER BY m.date DESC LIMIT 2000",
        )
        .map_err(|e| format!("iMessage query failed: {e}"))?;

    let mut grouped: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, f64>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    for row in rows.flatten() {
        let (chat_name, text, is_from_me, date_raw) = row;
        if !selected_chats.is_empty()
            && !selected_chats
                .iter()
                .any(|s| chat_name.to_ascii_lowercase().contains(&s.to_ascii_lowercase()))
        {
            continue;
        }
        let ts = format_apple_ts(date_raw);
        let month = ts[..7].to_string();
        let who = if is_from_me == 1 { "Me" } else { chat_name.as_str() };
        grouped
            .entry((chat_name.clone(), month))
            .or_default()
            .push(format!("- [{ts}] **{who}**: {}", text.replace('\n', " ")));
    }
    let _ = fs::remove_dir_all(snap_dir);

    let mut out = Vec::new();
    for ((chat, month), mut lines) in grouped {
        lines.reverse();
        let title = format!("Messages - {chat} - {month}");
        let body = format!("# {title}\n\n{}\n", lines.join("\n"));
        out.push(ImportedDoc {
            source_ref: format!("imessage:{chat}:{month}"),
            title,
            folder: "Messages".into(),
            body,
            tags: vec!["imessage".into(), "messages".into()],
            category: "message".into(),
        });
    }
    Ok(out)
}

// ============================================================================
// 3. Apple Reminders (macOS JXA osascript read-only OR JSON file snapshot)
// ============================================================================

#[derive(Deserialize)]
struct ReminderJsonRow {
    list: String,
    title: String,
    #[serde(default)]
    due: Option<String>,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    completed: bool,
    #[serde(default)]
    notes: Option<String>,
}

fn read_apple_reminders(custom_path: Option<&Path>) -> Result<Vec<ImportedDoc>, String> {
    let json_text = if let Some(p) = custom_path
        && p.exists()
    {
        fs::read_to_string(p).map_err(|e| format!("Could not read Reminders file: {e}"))?
    } else if cfg!(target_os = "macos") {
        let jxa = r#"
const app = Application('Reminders');
const out = [];
for (const list of app.lists()) {
  const listName = list.name();
  for (const r of list.reminders()) {
    const done = r.completed();
    out.push({
      list: listName,
      title: r.name(),
      due: r.dueDate() ? r.dueDate().toISOString().slice(0, 10) : null,
      priority: r.priority(),
      completed: done,
      notes: r.body() || null
    });
  }
}
JSON.stringify(out);
"#;
        let output = Command::new("osascript")
            .args(["-l", "JavaScript", "-e", jxa])
            .output()
            .map_err(|e| format!("Failed invoking osascript for Reminders: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "Reminders permission required (System Settings > Privacy & Security > Reminders): {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        String::from_utf8_lossy(&output.stdout).to_string()
    } else {
        return Err(
            "Apple Reminders live sync runs on macOS (or pass a custom JSON export path).".into(),
        );
    };

    let rows: Vec<ReminderJsonRow> = serde_json::from_str(json_text.trim())
        .map_err(|e| format!("Invalid Reminders JSON payload: {e}"))?;

    let mut by_list: BTreeMap<String, Vec<ReminderJsonRow>> = BTreeMap::new();
    for r in rows {
        by_list.entry(r.list.clone()).or_default().push(r);
    }

    let mut out = Vec::new();
    for (list_name, items) in by_list {
        let mut body = format!("# Reminders - {list_name}\n\n");
        for it in items {
            let mark = if it.completed { "x" } else { " " };
            let due_s = it.due.map(|d| format!(" (due {d})")).unwrap_or_default();
            let prio_s = match it.priority.unwrap_or(0) {
                1..=4 => " [high]",
                5 => " [medium]",
                _ => "",
            };
            body.push_str(&format!("- [{mark}] {}{due_s}{prio_s}\n", it.title));
            if let Some(n) = it.notes.filter(|s| !s.trim().is_empty()) {
                body.push_str(&format!("  - {}\n", n.trim().replace('\n', " ")));
            }
        }
        out.push(ImportedDoc {
            source_ref: format!("reminders:{list_name}"),
            title: format!("Reminders - {list_name}"),
            folder: "Reminders".into(),
            body,
            tags: vec!["apple-reminders".into(), "reminders".into()],
            category: "reminders".into(),
        });
    }
    Ok(out)
}

// ============================================================================
// 4. Things 3 (main.sqlite)
// ============================================================================

fn read_things3_sqlite(db_path: &Path) -> Result<Vec<ImportedDoc>, String> {
    let (conn, snap_dir) = open_sqlite_snapshot(db_path)?;
    let mut stmt = conn
        .prepare(
            "SELECT COALESCE(t.title, ''), COALESCE(t.notes, ''), COALESCE(t.status, 0), \
                    COALESCE(t.start, 0), COALESCE(a.title, 'Inbox') \
             FROM TMTask t \
             LEFT JOIN TMArea a ON a.uuid = t.area \
             WHERE COALESCE(t.trashed, 0) = 0 AND COALESCE(t.status, 0) IN (0, 3) \
               AND t.title IS NOT NULL AND TRIM(t.title) != '' \
             LIMIT 1000",
        )
        .map_err(|e| format!("Things 3 query failed: {e}"))?;

    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    for row in rows.flatten() {
        let (title, notes, status, start, area) = row;
        let mark = if status == 3 { "x" } else { " " };
        let bucket = if start == 1 { "Today".to_string() } else { area };
        let mut line = format!("- [{mark}] {title}");
        if !notes.trim().is_empty() {
            line.push_str(&format!(" : {}", notes.trim().replace('\n', " ")));
        }
        grouped.entry(bucket).or_default().push(line);
    }
    let _ = fs::remove_dir_all(snap_dir);

    let mut out = Vec::new();
    for (bucket, lines) in grouped {
        let title = format!("Things - {bucket}");
        out.push(ImportedDoc {
            source_ref: format!("things3:{bucket}"),
            title: title.clone(),
            folder: "Things 3".into(),
            body: format!("# {title}\n\n{}\n", lines.join("\n")),
            tags: vec!["things3".into(), "tasks".into()],
            category: "tasks".into(),
        });
    }
    Ok(out)
}

// ============================================================================
// 5. Obsidian Vault (recursive Markdown importer, skips .obsidian/.trash/.git)
// ============================================================================

fn read_obsidian_vault(vault_dir: &Path) -> Result<Vec<ImportedDoc>, String> {
    if !vault_dir.is_dir() {
        return Err(format!("Obsidian vault folder not found: {}", vault_dir.display()));
    }
    let mut out = Vec::new();
    walk_obsidian(vault_dir, vault_dir, &mut out);
    Ok(out)
}

fn walk_obsidian(root: &Path, dir: &Path, out: &mut Vec<ImportedDoc>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            walk_obsidian(root, &p, out);
        } else if p.extension().and_then(|s| s.to_str()) == Some("md")
            && let Ok(meta) = fs::metadata(&p)
            && meta.len() <= MAX_LOCAL_FILE_BYTES
            && let Ok(raw) = fs::read_to_string(&p)
        {
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            let stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Note")
                .to_string();
            let is_daily = stem.len() == 10
                && stem.as_bytes()[4] == b'-'
                && stem.as_bytes()[7] == b'-'
                && stem[..4].chars().all(|c| c.is_ascii_digit());
            let mut tags = vec!["obsidian".into()];
            if is_daily {
                tags.push("daily-note".into());
            }
            out.push(ImportedDoc {
                source_ref: format!("obsidian:{rel}"),
                title: stem,
                folder: if is_daily { "Obsidian/Daily".into() } else { "Obsidian".into() },
                body: raw,
                tags,
                category: "obsidian".into(),
            });
        }
    }
}

// ============================================================================
// 6. WhatsApp for Mac (ChatStorage.sqlite)
// ============================================================================

fn read_whatsapp_sqlite(db_path: &Path, selected_chats: &[String]) -> Result<Vec<ImportedDoc>, String> {
    let (conn, snap_dir) = open_sqlite_snapshot(db_path)?;
    let mut stmt = conn
        .prepare(
            "SELECT COALESCE(s.ZPARTNERNAME, s.ZCONTACTJID, 'Chat'), COALESCE(m.ZTEXT, ''), \
                    COALESCE(m.ZISFROMME, 0), COALESCE(m.ZMESSAGEDATE, 0) \
             FROM ZWAMESSAGE m \
             JOIN ZWACHATSESSION s ON s.Z_PK = m.ZCHATSESSION \
             WHERE m.ZTEXT IS NOT NULL AND TRIM(m.ZTEXT) != '' \
             ORDER BY m.ZMESSAGEDATE DESC LIMIT 2000",
        )
        .map_err(|e| format!("WhatsApp query failed: {e}"))?;

    let mut grouped: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, f64>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    for row in rows.flatten() {
        let (chat, text, is_me, raw_ts) = row;
        if !selected_chats.is_empty()
            && !selected_chats
                .iter()
                .any(|s| chat.to_ascii_lowercase().contains(&s.to_ascii_lowercase()))
        {
            continue;
        }
        let ts = format_apple_ts(raw_ts);
        let month = ts[..7].to_string();
        let who = if is_me == 1 { "Me" } else { chat.as_str() };
        grouped
            .entry((chat.clone(), month))
            .or_default()
            .push(format!("- [{ts}] **{who}**: {}", text.replace('\n', " ")));
    }
    let _ = fs::remove_dir_all(snap_dir);

    let mut out = Vec::new();
    for ((chat, month), mut lines) in grouped {
        lines.reverse();
        let title = format!("WhatsApp - {chat} - {month}");
        out.push(ImportedDoc {
            source_ref: format!("whatsapp:{chat}:{month}"),
            title: title.clone(),
            folder: "WhatsApp".into(),
            body: format!("# {title}\n\n{}\n", lines.join("\n")),
            tags: vec!["whatsapp".into(), "messages".into()],
            category: "message".into(),
        });
    }
    Ok(out)
}

// ============================================================================
// 7. Apple Podcasts (MTLibrary.sqlite)
// ============================================================================

fn read_apple_podcasts_sqlite(db_path: &Path) -> Result<Vec<ImportedDoc>, String> {
    let (conn, snap_dir) = open_sqlite_snapshot(db_path)?;
    let mut shows = Vec::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT COALESCE(ZTITLE, ''), COALESCE(ZAUTHOR, '') FROM ZMTPODCAST WHERE ZTITLE IS NOT NULL LIMIT 200")
        && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
    {
        for (title, author) in rows.flatten() {
            if author.trim().is_empty() {
                shows.push(format!("- {title}"));
            } else {
                shows.push(format!("- **{title}** ({author})"));
            }
        }
    }

    let mut episodes_by_month: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT COALESCE(e.ZTITLE, ''), COALESCE(p.ZTITLE, 'Podcast'), \
                COALESCE(e.ZLASTDATEPLAYED, 0), COALESCE(e.ZPLAYHEAD, 0), COALESCE(e.ZDURATION, 0) \
         FROM ZMTEPISODE e \
         LEFT JOIN ZMTPODCAST p ON p.Z_PK = e.ZPODCAST \
         WHERE COALESCE(e.ZLASTDATEPLAYED, 0) > 0 \
         ORDER BY e.ZLASTDATEPLAYED DESC LIMIT 500",
    ) && let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, f64>(2)?,
            r.get::<_, f64>(3)?,
            r.get::<_, f64>(4)?,
        ))
    }) {
        for (ep, show, played_ts, playhead, duration) in rows.flatten() {
            let ts = format_apple_ts(played_ts);
            let month = ts[..7].to_string();
            let pct = if duration > 0.0 {
                ((playhead / duration) * 100.0).clamp(0.0, 100.0).round() as u32
            } else {
                100
            };
            episodes_by_month
                .entry(month)
                .or_default()
                .push(format!("- [{ts}] **{show}**: {ep} ({pct}% played)"));
        }
    }
    let _ = fs::remove_dir_all(snap_dir);

    let mut out = Vec::new();
    if !shows.is_empty() {
        out.push(ImportedDoc {
            source_ref: "podcasts:followed".into(),
            title: "Podcasts - Followed Shows".into(),
            folder: "Podcasts".into(),
            body: format!("# Podcasts - Followed Shows\n\n{}\n", shows.join("\n")),
            tags: vec!["apple-podcasts".into(), "podcasts".into()],
            category: "podcasts".into(),
        });
    }
    for (month, lines) in episodes_by_month {
        let title = format!("Podcasts - Listened in {month}");
        out.push(ImportedDoc {
            source_ref: format!("podcasts:{month}"),
            title: title.clone(),
            folder: "Podcasts".into(),
            body: format!("# {title}\n\n{}\n", lines.join("\n")),
            tags: vec!["apple-podcasts".into(), "podcasts".into()],
            category: "podcasts".into(),
        });
    }
    Ok(out)
}

// ============================================================================
// 8. Local Folders & Files (.md, .txt, .csv, .json, .rtf, .html, .pdf)
// ============================================================================

fn read_local_folders(folders: &[String]) -> Result<Vec<ImportedDoc>, String> {
    let mut out = Vec::new();
    for folder in folders {
        let root = Path::new(folder);
        if !root.is_dir() {
            return Err(format!("Local folder does not exist: {folder}"));
        }
        walk_local_folder(root, root, &mut out);
    }
    Ok(out)
}

fn walk_local_folder(root: &Path, dir: &Path, out: &mut Vec<ImportedDoc>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let root_name = root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Local Files");
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            if matches!(name.as_str(), "node_modules" | "target" | ".git") {
                continue;
            }
            walk_local_folder(root, &p, out);
            continue;
        }
        let Ok(meta) = fs::metadata(&p) else {
            continue;
        };
        if meta.len() > MAX_LOCAL_FILE_BYTES {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let text = match ext.as_str() {
            "md" | "txt" | "csv" | "tsv" | "json" => fs::read_to_string(&p).ok(),
            "rtf" => fs::read_to_string(&p).ok().map(|s| strip_rtf(&s)),
            "html" | "htm" => fs::read_to_string(&p).ok().map(|s| strip_html(&s)),
            "pdf" => extract_pdf_text(&p),
            _ => None,
        };
        if let Some(body) = text
            && !body.trim().is_empty()
        {
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            let title = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Document")
                .to_string();
            out.push(ImportedDoc {
                source_ref: format!("local:{}:{}", root.display(), rel),
                title,
                folder: format!("Files/{}", safe_filename(root_name, "Files")),
                body,
                tags: vec!["local-files".into(), ext],
                category: "file".into(),
            });
        }
    }
}

/// Lightweight RTF control-word stripper for macOS `.rtf` documents.
pub fn strip_rtf(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;
    let mut skip_group = false;
    while i < chars.len() {
        match chars[i] {
            '{' => {
                if i + 2 < chars.len() && chars[i + 1] == '\\' && chars[i + 2] == '*' {
                    skip_group = true;
                }
                i += 1;
            }
            '}' => {
                skip_group = false;
                i += 1;
            }
            '\\' => {
                i += 1;
                if i >= chars.len() {
                    break;
                }
                if matches!(chars[i], '\\' | '{' | '}') {
                    if !skip_group {
                        out.push(chars[i]);
                    }
                    i += 1;
                } else if chars[i] == '\n' || chars[i] == '\r' {
                    if !skip_group {
                        out.push('\n');
                    }
                    i += 1;
                } else {
                    let start = i;
                    while i < chars.len() && chars[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word: String = chars[start..i].iter().collect();
                    if word == "par" || word == "line" {
                        if !skip_group {
                            out.push('\n');
                        }
                    }
                    while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '-') {
                        i += 1;
                    }
                    if i < chars.len() && chars[i] == ' ' {
                        i += 1;
                    }
                }
            }
            c => {
                if !skip_group && (c == '\n' || !c.is_control()) {
                    out.push(c);
                }
                i += 1;
            }
        }
    }
    out.trim().to_string()
}

fn strip_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for c in input.chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_pdf_text(path: &Path) -> Option<String> {
    if let Ok(output) = Command::new("pdftotext").arg(path).arg("-").output()
        && output.status.success()
    {
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !text.is_empty() {
            return Some(text);
        }
    }
    // Fallback lightweight PDF literal text scanner for uncompressed PDF streams `(Text) Tj`
    let raw = fs::read(path).ok()?;
    let lossy = String::from_utf8_lossy(&raw);
    let mut parts = Vec::new();
    let bytes = lossy.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            let start = i + 1;
            i += 1;
            while i < bytes.len() && bytes[i] != b')' {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if i < bytes.len() {
                let s = &lossy[start..i];
                if s.len() >= 3 && s.chars().all(|c| !c.is_control()) {
                    parts.push(s.to_string());
                }
            }
        }
        i += 1;
    }
    let joined = parts.join(" ");
    if joined.trim().is_empty() { None } else { Some(joined) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;
    use tempfile::tempdir;

    fn make_gzipped_apple_note_proto(text: &str) -> Vec<u8> {
        // Protobuf field 2 (string): tag (2 << 3) | 2 = 0x12, varint len, UTF-8 bytes
        let mut inner = vec![0x12u8];
        let mut n = text.len();
        while n >= 0x80 {
            inner.push((n as u8 & 0x7f) | 0x80);
            n >>= 7;
        }
        inner.push(n as u8);
        inner.extend_from_slice(text.as_bytes());
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&inner).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn syncs_all_real_macos_connectors_from_sqlite_and_folder_fixtures() {
        let dir = tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Connector Test Vault").unwrap();
        let fixtures = tempdir().unwrap();

        // 1. Apple Notes NoteStore.sqlite with gzipped protobuf ZDATA
        let notes_db = fixtures.path().join("NoteStore.sqlite");
        {
            let c = Connection::open(&notes_db).unwrap();
            c.execute_batch(
                "CREATE TABLE ZICCLOUDSYNCINGOBJECT (Z_PK INTEGER PRIMARY KEY, ZTITLE1 TEXT, ZSNIPPET TEXT, ZTITLE2 TEXT, ZFOLDER INTEGER, ZMARKEDFORDELETION INTEGER, ZISPASSWORDPROTECTED INTEGER);
                 CREATE TABLE ZICNOTEDATA (Z_PK INTEGER PRIMARY KEY, ZNOTE INTEGER, ZDATA BLOB);
                 INSERT INTO ZICCLOUDSYNCINGOBJECT (Z_PK, ZTITLE2) VALUES (1, 'Strategy');
                 INSERT INTO ZICCLOUDSYNCINGOBJECT (Z_PK, ZTITLE1, ZSNIPPET, ZFOLDER, ZMARKEDFORDELETION, ZISPASSWORDPROTECTED)
                   VALUES (2, 'Q1 Pricing Floor', 'DORA floor', 1, 0, 0);",
            )
            .unwrap();
            let blob = make_gzipped_apple_note_proto(
                "Q1 Pricing Floor\n\nMinimum margin for EU energy bids is 24% under DORA.",
            );
            c.execute("INSERT INTO ZICNOTEDATA (Z_PK, ZNOTE, ZDATA) VALUES (1, 2, ?1)", [blob])
                .unwrap();
        }
        let r_notes = sync_connector(&vault, "apple_notes", Some(notes_db.to_str().unwrap())).unwrap();
        assert_eq!(r_notes.synced_notes, 1);

        // 2. iMessage chat.db
        let chat_db = fixtures.path().join("chat.db");
        {
            let c = Connection::open(&chat_db).unwrap();
            c.execute_batch(
                "CREATE TABLE chat (ROWID INTEGER PRIMARY KEY, display_name TEXT, chat_identifier TEXT);
                 CREATE TABLE handle (ROWID INTEGER PRIMARY KEY, id TEXT);
                 CREATE TABLE message (ROWID INTEGER PRIMARY KEY, text TEXT, is_from_me INTEGER, date INTEGER, handle_id INTEGER);
                 CREATE TABLE chat_message_join (chat_id INTEGER, message_id INTEGER);
                 INSERT INTO chat VALUES (1, 'Claire Martin', '+33600000001');
                 INSERT INTO handle VALUES (1, '+33600000001');
                 INSERT INTO message VALUES (1, 'Solara Wind redline is approved for Friday.', 0, 787968000000000000, 1);
                 INSERT INTO chat_message_join VALUES (1, 1);",
            )
            .unwrap();
        }
        let r_imsg = sync_connector(&vault, "imessage", Some(chat_db.to_str().unwrap())).unwrap();
        assert_eq!(r_imsg.synced_notes, 1);

        // 3. Apple Reminders JSON snapshot
        let rem_file = fixtures.path().join("reminders.json");
        fs::write(
            &rem_file,
            r#"[{"list":"Executive","title":"Approve Solara bid deck","due":"2026-12-22","priority":1,"completed":false,"notes":"Check SLA clause"}]"#,
        )
        .unwrap();
        let r_rem = sync_connector(&vault, "apple_reminders", Some(rem_file.to_str().unwrap())).unwrap();
        assert_eq!(r_rem.synced_notes, 1);

        // 4. Things 3 main.sqlite
        let things_db = fixtures.path().join("things.sqlite");
        {
            let c = Connection::open(&things_db).unwrap();
            c.execute_batch(
                "CREATE TABLE TMArea (uuid TEXT PRIMARY KEY, title TEXT);
                 CREATE TABLE TMTask (uuid TEXT PRIMARY KEY, title TEXT, notes TEXT, status INTEGER, start INTEGER, trashed INTEGER, area TEXT);
                 INSERT INTO TMArea VALUES ('a1', 'Product');
                 INSERT INTO TMTask VALUES ('t1', 'Ship Rain Mac Gateway', 'End to end tested', 0, 1, 0, 'a1');",
            )
            .unwrap();
        }
        let r_things = sync_connector(&vault, "things3", Some(things_db.to_str().unwrap())).unwrap();
        assert_eq!(r_things.synced_notes, 1);

        // 5. Obsidian vault
        let obs_dir = fixtures.path().join("obsidian_vault");
        fs::create_dir_all(obs_dir.join(".obsidian")).unwrap();
        fs::write(obs_dir.join(".obsidian/app.json"), "{}").unwrap();
        fs::write(obs_dir.join("2026-12-20.md"), "# Daily Note\n\nMet with [[Solara Wind]].").unwrap();
        let r_obs = sync_connector(&vault, "obsidian", Some(obs_dir.to_str().unwrap())).unwrap();
        assert_eq!(r_obs.synced_notes, 1);

        // 6. WhatsApp ChatStorage.sqlite
        let wa_db = fixtures.path().join("ChatStorage.sqlite");
        {
            let c = Connection::open(&wa_db).unwrap();
            c.execute_batch(
                "CREATE TABLE ZWACHATSESSION (Z_PK INTEGER PRIMARY KEY, ZPARTNERNAME TEXT, ZCONTACTJID TEXT);
                 CREATE TABLE ZWAMESSAGE (Z_PK INTEGER PRIMARY KEY, ZCHATSESSION INTEGER, ZTEXT TEXT, ZISFROMME INTEGER, ZMESSAGEDATE REAL);
                 INSERT INTO ZWACHATSESSION VALUES (1, 'Marc Ops', 'marc@s.whatsapp.net');
                 INSERT INTO ZWAMESSAGE VALUES (1, 1, 'Cloudflare bridge passed smoke check', 0, 787968000.0);",
            )
            .unwrap();
        }
        let r_wa = sync_connector(&vault, "whatsapp", Some(wa_db.to_str().unwrap())).unwrap();
        assert_eq!(r_wa.synced_notes, 1);

        // 7. Apple Podcasts MTLibrary.sqlite
        let pod_db = fixtures.path().join("MTLibrary.sqlite");
        {
            let c = Connection::open(&pod_db).unwrap();
            c.execute_batch(
                "CREATE TABLE ZMTPODCAST (Z_PK INTEGER PRIMARY KEY, ZTITLE TEXT, ZAUTHOR TEXT);
                 CREATE TABLE ZMTEPISODE (Z_PK INTEGER PRIMARY KEY, ZPODCAST INTEGER, ZTITLE TEXT, ZLASTDATEPLAYED REAL, ZPLAYHEAD REAL, ZDURATION REAL);
                 INSERT INTO ZMTPODCAST VALUES (1, 'Enterprise AI Systems', 'Rain Lab');
                 INSERT INTO ZMTEPISODE VALUES (1, 1, 'Local-First Knowledge Graphs', 787968000.0, 1800.0, 2400.0);",
            )
            .unwrap();
        }
        let r_pod = sync_connector(&vault, "apple_podcasts", Some(pod_db.to_str().unwrap())).unwrap();
        assert_eq!(r_pod.synced_notes, 2);

        // 8. Local Folders (.rtf + .csv)
        let local_dir = fixtures.path().join("local_docs");
        fs::create_dir_all(&local_dir).unwrap();
        fs::write(local_dir.join("brief.rtf"), r"{\rtf1\ansi Q4 Margin Target is 28 percent.\par Approved.}").unwrap();
        fs::write(local_dir.join("accounts.csv"), "Account,Stage,ARR\nSolara Wind,Negotiation,480000\n").unwrap();
        let r_loc = sync_connector(&vault, "local_folders", Some(local_dir.to_str().unwrap())).unwrap();
        assert_eq!(r_loc.synced_notes, 2);

        // Verify synced content is searchable via SQLite FTS5
        let hits = vault.search("Minimum margin for EU energy", 5);
        assert!(!hits.is_empty());

        // Disconnect with remove_synced_copies removes ONLY Rain copies, original fixture stays untouched
        let removed = disconnect_connector(&vault, "apple_notes", true).unwrap();
        assert_eq!(removed, 1);
        assert!(notes_db.exists());
    }
}
