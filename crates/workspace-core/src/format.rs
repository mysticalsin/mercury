//! The vault's file format (Noura Workspace Format v1): models, YAML front matter,
//! filenames that are safe on every system, and atomic writes.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum FormatError {
    #[error("A file in the vault could not be read or written: {0}")]
    Io(#[from] std::io::Error),
    #[error("The settings at the top of this file cannot be read: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),
    #[error("This path is not inside the vault: {0}")]
    UnsafePath(String),
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Unavailable(String),
}

/// Front matter keys Mercury does not know. They are written back untouched.
pub type Extra = BTreeMap<String, serde_yaml_ng::Value>;

/// Projects unlocked custom YAML frontmatter entries (e.g. Obsidian properties) into display strings,
/// omitting internal `mercury_*` keys.
pub(crate) fn visible_properties(extra: &Extra) -> BTreeMap<String, String> {
    extra
        .iter()
        .filter(|(k, _)| !k.starts_with("mercury_"))
        .filter_map(|(k, v)| {
            let text = match v {
                serde_yaml_ng::Value::Null => return None,
                serde_yaml_ng::Value::Bool(b) => b.to_string(),
                serde_yaml_ng::Value::Number(n) => n.to_string(),
                serde_yaml_ng::Value::String(s) => s.trim().to_string(),
                serde_yaml_ng::Value::Sequence(items) => items
                    .iter()
                    .filter_map(|i| match i {
                        serde_yaml_ng::Value::String(s) => Some(s.trim().to_string()),
                        serde_yaml_ng::Value::Number(n) => Some(n.to_string()),
                        serde_yaml_ng::Value::Bool(b) => Some(b.to_string()),
                        _ => None,
                    })
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", "),
                other => serde_yaml_ng::to_string(other).ok()?.trim().to_string(),
            };
            (!text.is_empty()).then(|| (k.clone(), text))
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceManifest {
    pub id: String,
    pub name: String,
    pub format_version: u32,
    pub created: String,
    pub updated: String,
    #[serde(default)]
    pub department: Option<String>,
    #[serde(default)]
    pub enabled_plugins: Vec<String>,
    #[serde(default)]
    pub ignore: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteAttachment {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub path: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteItem {
    pub id: String,
    pub path: String,
    pub title: String,
    #[serde(default = "default_note_folder")]
    pub folder: String,
    pub category: String,
    pub tags: Vec<String>,
    pub aliases: Vec<String>,
    pub department: Option<String>,
    pub author: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub locked: bool,
    /// Stays on disk. It is never sent to a window or an assistant.
    #[serde(default, skip_serializing)]
    pub encrypted_blob: Option<String>,
    /// The encrypted title, tags and file names of a locked note. Stays on disk too.
    #[serde(default, skip_serializing)]
    pub sealed_meta: Option<String>,
    /// Lets a locked note's title be recognized in other texts without keeping it.
    #[serde(default, skip_serializing)]
    pub title_marks: Vec<String>,
    #[serde(default)]
    pub source_app: Option<String>,
    #[serde(default)]
    pub source_ref: Option<String>,
    /// Marks the text and title that came from the app, to notice what a person changed since.
    #[serde(skip)]
    pub source_copy: Option<String>,
    #[serde(default)]
    pub attachments: Vec<NoteAttachment>,
    /// The department this note was last sent to.
    #[serde(default)]
    pub pushed_to: Option<String>,
    pub created: String,
    pub updated: String,
    pub body: String,
    pub raw_markdown: String,
    pub word_count: usize,
    pub outgoing_links: Vec<String>,
    #[serde(skip)]
    pub findings: crate::defense::Findings,
    /// Changes with the file. Send it back with an edit to detect a second window.
    #[serde(default)]
    pub version: String,
    /// Unlocked custom frontmatter properties (for example Obsidian YAML properties). Always empty on locked notes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, String>,
    #[serde(skip)]
    pub extra: Extra,
}

impl NoteItem {
    pub fn recallable(&self) -> bool {
        !self.locked && self.properties.get("exclude_from_recall").is_none_or(|v| !v.eq_ignore_ascii_case("true"))
    }
}

fn default_note_folder() -> String {
    "Notes".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskItem {
    pub id: String,
    pub path: String,
    pub title: String,
    pub status: String,   // todo | in-progress | done | cancelled
    pub priority: String, // low | medium | high | urgent
    pub assignee: Option<String>,
    pub due: Option<String>,
    pub source: Option<String>,
    pub orb: Option<String>,
    pub tags: Vec<String>,
    pub created: String,
    pub updated: String,
    pub body: String,
    #[serde(default)]
    pub version: String,
    #[serde(skip)]
    pub extra: Extra,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrbItem {
    pub id: String,
    pub folder: String,
    pub path: String,
    pub name: String,
    pub avatar: String,
    pub color: String,
    pub effort: String,
    pub tools: Vec<String>,
    pub reads: Vec<String>,
    pub triggers: Vec<String>,
    pub paused: bool,
    pub instructions: String,
    pub memory_md: String,
    pub heartbeat_md: String,
    pub created: String,
    pub updated: String,
    #[serde(default)]
    pub version: String,
    #[serde(skip)]
    pub extra: Extra,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrbToolCall {
    pub tool: String,
    pub summary: String,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrbRunItem {
    pub id: String,
    pub path: String,
    pub orb_id: String,
    pub orb_name: String,
    pub started_by: String,
    pub trigger: String,
    pub trigger_key: Option<String>,
    pub status: String, // completed | quiet | failed
    pub quiet: bool,
    pub tool_calls: Vec<OrbToolCall>,
    pub summary: String,
    pub tasks_created: usize,
    pub latency_ms: u64,
    pub created: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillItem {
    pub id: String,
    pub slug: String,
    pub path: String,
    pub name: String,
    pub description: String,
    pub department: Option<String>,
    pub rainmaker: Option<String>,
    /// The version number its author gave it.
    pub version: String,
    pub status: String,
    pub body: String,
    #[serde(skip)]
    pub version_of: String,
}

const RESERVED_WIN: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// A filename that is valid on macOS, Windows and Linux.
pub fn safe_filename(raw: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(80));
    let mut prev_space = false;
    for ch in raw.chars() {
        let illegal = ch.is_control()
            || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*');
        if illegal || ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
        if out.len() >= 80 {
            break;
        }
    }
    // Both at once: "../x" must not be left starting with a dot, which hides a file.
    let mut trimmed = out.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string();
    if trimmed.is_empty() {
        trimmed = fallback.to_string();
    }
    if RESERVED_WIN.contains(&trimmed.to_ascii_uppercase().as_str()) {
        trimmed.push_str("_note");
    }
    trimmed
}

/// Ensures a relative path inside a workspace cannot escape via `..` or absolute prefixes.
pub fn safe_join(root: &Path, rel: &str) -> Result<PathBuf, FormatError> {
    // A colon names a drive on Windows. On a Mac it is what the Finder shows as "/".
    if rel.is_empty() || rel.starts_with('/') || rel.starts_with('\\') || (cfg!(windows) && rel.contains(':')) {
        return Err(FormatError::UnsafePath(rel.into()));
    }
    let mut out = root.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            std::path::Component::Normal(seg) => out.push(seg),
            std::path::Component::CurDir => {}
            _ => return Err(FormatError::UnsafePath(rel.into())),
        }
    }
    Ok(out)
}

/// The start of the name of the file that is written first. It is cut short, so that a long name
/// can still be saved.
pub(crate) fn temp_prefix(name: &str) -> String {
    let mut end = name.len().min(100);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!(".{}.", &name[..end])
}

/// Atomic disk write: writes to sibling temp file, flushes, and renames over target.
pub fn atomic_write(path: &Path, contents: &[u8]) -> Result<(), FormatError> {
    write_beside(path, None, false, contents, |temp| fs::rename(temp, path))
}

/// `atomic_write` for a file that must not be there yet. One that arrived meanwhile stays.
pub(crate) fn atomic_create(path: &Path, contents: &[u8]) -> Result<(), FormatError> {
    write_beside(path, None, false, contents, |temp| crate::places::rename_new(temp, path))
}

/// The same through a temporary file whose name the caller chose beforehand with [`temp_beside`],
/// so that it can be written down and found again. `new` refuses to replace a file.
pub(crate) fn atomic_through(temp: &Path, path: &Path, contents: &[u8], new: bool) -> Result<(), FormatError> {
    write_beside(path, Some(temp), false, contents, |temp| if new { crate::places::rename_new(temp, path) } else { fs::rename(temp, path) })
}

/// A name for the temporary file of a write to `rel` that nobody else will use.
pub(crate) fn temp_beside(rel: &str) -> String {
    let (folder, name) = rel.rsplit_once('/').map_or((String::new(), rel), |(folder, name)| (format!("{folder}/"), name));
    format!("{folder}{}{}.tmp", temp_prefix(name), Uuid::new_v4().simple())
}

/// A place between two changes of the disk, where a test can cut the power.
pub(crate) fn step() {
    #[cfg(test)]
    power::step();
}

#[cfg(test)]
pub(crate) mod power {
    use std::cell::Cell;

    thread_local! {
        static LEFT: Cell<usize> = const { Cell::new(usize::MAX) };
    }

    /// The power goes out after `steps` more places.
    pub(crate) fn cut_after(steps: usize) {
        LEFT.set(steps);
    }

    pub(super) fn step() {
        match LEFT.get() {
            usize::MAX => {}
            0 => {
                LEFT.set(usize::MAX);
                panic!("the power went out");
            }
            left => LEFT.set(left - 1),
        }
    }
}

/// `private` makes a file that is not there yet readable by its owner alone.
fn write_beside(path: &Path, temp: Option<&Path>, private: bool, contents: &[u8], place: impl FnOnce(&Path) -> std::io::Result<()>) -> Result<(), FormatError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let tmp_path = temp.map_or_else(|| path.with_file_name(temp_beside(name)), Path::to_path_buf);
    let write = || {
        let mut options = fs::File::options();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if private {
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        }
        let mut f = options.open(&tmp_path)?;
        // A file only its owner may read must stay that way.
        if let Ok(old) = fs::metadata(path) {
            f.set_permissions(old.permissions())?;
        }
        let (first, rest) = contents.split_at(contents.len() / 2);
        step();
        f.write_all(first)?;
        step();
        f.write_all(rest)?;
        f.sync_all()?;
        step();
        place(&tmp_path)?;
        step();
        Ok::<_, std::io::Error>(())
    };
    write().inspect_err(|_| drop(fs::remove_file(&tmp_path)))?;
    Ok(())
}

/// `atomic_write` for a file only its owner may read.
pub fn write_private(path: &Path, contents: &[u8]) -> Result<(), FormatError> {
    #[cfg(unix)]
    if let Ok(found) = fs::metadata(path) {
        use std::os::unix::fs::PermissionsExt;
        let mode = found.permissions().mode();
        if mode & 0o077 != 0 {
            fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o700))?;
        }
    }
    write_beside(path, None, true, contents, |temp| fs::rename(temp, path))
}

/// Splits optional YAML front matter from the Markdown body. The one blank line that
/// Mercury writes between them belongs to neither.
pub fn split_frontmatter(raw: &str) -> (BTreeMap<String, serde_yaml_ng::Value>, String) {
    let normalized = raw.replace("\r\n", "\n");
    let normalized = normalized.strip_prefix('\u{feff}').map(String::from).unwrap_or(normalized);
    let Some(rest) = normalized.strip_prefix("---\n") else {
        return (BTreeMap::new(), normalized);
    };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            let after = &rest[at + line.len()..];
            return match serde_yaml_ng::from_str(&rest[..at]) {
                Ok(map) => (map, after.strip_prefix('\n').unwrap_or(after).to_string()),
                Err(_) => (BTreeMap::new(), normalized),
            };
        }
        at += line.len();
    }
    (BTreeMap::new(), normalized)
}

/// The front matter keys that are not in `known`.
pub fn fm_extra(map: &BTreeMap<String, serde_yaml_ng::Value>, known: &[&str]) -> Extra {
    map.iter().filter(|(key, _)| !known.contains(&key.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

pub(crate) fn render_extra(extra: &Extra) -> String {
    if extra.is_empty() { String::new() } else { serde_yaml_ng::to_string(extra).unwrap_or_default() }
}

/// A short fingerprint of a file's content.
pub fn version_of(content: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, content);
    digest.as_ref()[..8].iter().map(|b| format!("{b:02x}")).collect()
}

pub fn fm_str(map: &BTreeMap<String, serde_yaml_ng::Value>, key: &str) -> Option<String> {
    map.get(key).and_then(|v| match v {
        serde_yaml_ng::Value::String(s) => {
            let t = s.trim();
            if t.is_empty() { None } else { Some(t.to_string()) }
        }
        serde_yaml_ng::Value::Number(n) => Some(n.to_string()),
        serde_yaml_ng::Value::Bool(b) => Some(b.to_string()),
        _ => None,
    })
}

pub fn fm_bool(map: &BTreeMap<String, serde_yaml_ng::Value>, key: &str) -> Option<bool> {
    map.get(key).and_then(|v| v.as_bool())
}

pub fn fm_str_list(map: &BTreeMap<String, serde_yaml_ng::Value>, key: &str) -> Vec<String> {
    match map.get(key) {
        Some(serde_yaml_ng::Value::Sequence(seq)) => seq
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty())
            .collect(),
        Some(serde_yaml_ng::Value::String(s)) => s
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn yaml_scalar(s: &str) -> String {
    serde_json::to_string(&s.replace(['\r', '\n'], " ")).unwrap_or_else(|_| "\"\"".into())
}

fn render_yaml_list(key: &str, items: &[String]) -> String {
    if items.is_empty() {
        format!("{key}: []\n")
    } else {
        let mut s = format!("{key}:\n");
        for item in items {
            s.push_str(&format!("  - {}\n", yaml_scalar(item)));
        }
        s
    }
}

pub fn render_note_markdown(note: &NoteItem) -> String {
    let mut fm = String::from("---\n");
    fm.push_str(&format!("id: {}\n", yaml_scalar(&note.id)));
    if !note.extra.contains_key("type") {
        fm.push_str("type: \"note\"\n");
    }
    fm.push_str(&format!("title: {}\n", yaml_scalar(&note.title)));
    fm.push_str(&format!("folder: {}\n", yaml_scalar(&note.folder)));
    fm.push_str(&format!("category: {}\n", yaml_scalar(&note.category)));
    fm.push_str(&render_yaml_list("tags", &note.tags));
    if !note.aliases.is_empty() {
        fm.push_str(&render_yaml_list("aliases", &note.aliases));
    }
    if let Some(dept) = &note.department {
        fm.push_str(&format!("department: {}\n", yaml_scalar(dept)));
    }
    if let Some(author) = &note.author {
        fm.push_str(&format!("author: {}\n", yaml_scalar(author)));
    }
    if note.pinned {
        fm.push_str("pinned: true\n");
    }
    if note.locked {
        fm.push_str("locked: true\n");
    }
    if let Some(blob) = &note.encrypted_blob {
        fm.push_str(&format!("encrypted_blob: {}\n", yaml_scalar(blob)));
    }
    if let Some(sealed) = &note.sealed_meta {
        fm.push_str(&format!("sealed_meta: {}\n", yaml_scalar(sealed)));
    }
    if !note.title_marks.is_empty() {
        fm.push_str(&render_yaml_list("title_marks", &note.title_marks));
    }
    if let Some(src) = &note.source_app {
        fm.push_str(&format!("source_app: {}\n", yaml_scalar(src)));
    }
    if let Some(sref) = &note.source_ref {
        fm.push_str(&format!("source_ref: {}\n", yaml_scalar(sref)));
    }
    if let Some(mark) = &note.source_copy {
        fm.push_str(&format!("source_copy: {}\n", yaml_scalar(mark)));
    }
    if !note.attachments.is_empty()
        && let Ok(att_json) = serde_json::to_string(&note.attachments)
    {
        fm.push_str(&format!("attachments_json: {}\n", yaml_scalar(&att_json)));
    }
    if let Some(pushed) = &note.pushed_to {
        fm.push_str(&format!("pushed_to: {}\n", yaml_scalar(pushed)));
    }
    fm.push_str(&format!("created: {}\n", yaml_scalar(&note.created)));
    fm.push_str(&format!("updated: {}\n", yaml_scalar(&note.updated)));
    fm.push_str(&render_extra(&note.extra));
    fm.push_str("---\n\n");
    if note.locked {
        fm.push_str("[Locked note. Open it in Mercury with its passphrase.]\n");
    } else {
        fm.push_str(note.body.trim_end());
        fm.push('\n');
    }
    fm
}

pub fn render_task_markdown(task: &TaskItem) -> String {
    let mut fm = String::from("---\n");
    fm.push_str(&format!("id: {}\n", yaml_scalar(&task.id)));
    fm.push_str("type: \"task\"\n");
    fm.push_str(&format!("title: {}\n", yaml_scalar(&task.title)));
    fm.push_str(&format!("status: {}\n", yaml_scalar(&task.status)));
    fm.push_str(&format!("priority: {}\n", yaml_scalar(&task.priority)));
    if let Some(a) = &task.assignee {
        fm.push_str(&format!("assignee: {}\n", yaml_scalar(a)));
    }
    if let Some(d) = &task.due {
        fm.push_str(&format!("due: {}\n", yaml_scalar(d)));
    }
    if let Some(s) = &task.source {
        fm.push_str(&format!("source: {}\n", yaml_scalar(s)));
    }
    if let Some(o) = &task.orb {
        fm.push_str(&format!("orb: {}\n", yaml_scalar(o)));
    }
    fm.push_str(&render_yaml_list("tags", &task.tags));
    fm.push_str(&format!("created: {}\n", yaml_scalar(&task.created)));
    fm.push_str(&format!("updated: {}\n", yaml_scalar(&task.updated)));
    fm.push_str(&render_extra(&task.extra));
    fm.push_str("---\n\n");
    let body = if task.body.trim().is_empty() {
        format!("# {}\n", task.title)
    } else {
        task.body.trim_end().to_string()
    };
    fm.push_str(&body);
    fm.push('\n');
    fm
}

pub fn render_orb_markdown(orb: &OrbItem) -> String {
    let mut fm = String::from("---\n");
    fm.push_str(&format!("id: {}\n", yaml_scalar(&orb.id)));
    fm.push_str("type: \"orb\"\n");
    fm.push_str(&format!("name: {}\n", yaml_scalar(&orb.name)));
    fm.push_str(&format!("avatar: {}\n", yaml_scalar(&orb.avatar)));
    fm.push_str(&format!("color: {}\n", yaml_scalar(&orb.color)));
    fm.push_str(&format!("effort: {}\n", yaml_scalar(&orb.effort)));
    fm.push_str(&render_yaml_list("tools", &orb.tools));
    fm.push_str(&render_yaml_list("reads", &orb.reads));
    fm.push_str("memory: \"[[Memory]]\"\n");
    fm.push_str(&render_yaml_list("triggers", &orb.triggers));
    fm.push_str(&format!("paused: {}\n", orb.paused));
    fm.push_str(&format!("created: {}\n", yaml_scalar(&orb.created)));
    fm.push_str(&format!("updated: {}\n", yaml_scalar(&orb.updated)));
    fm.push_str(&render_extra(&orb.extra));
    fm.push_str("---\n\n");
    fm.push_str(orb.instructions.trim_end());
    fm.push('\n');
    fm
}

pub fn render_orb_run_markdown(run: &OrbRunItem) -> String {
    let mut fm = String::from("---\n");
    fm.push_str(&format!("id: {}\n", yaml_scalar(&run.id)));
    fm.push_str("type: \"orb-run\"\n");
    fm.push_str(&format!("orb_id: {}\n", yaml_scalar(&run.orb_id)));
    fm.push_str(&format!("orb: {}\n", yaml_scalar(&format!("[[{}]]", run.orb_name))));
    fm.push_str(&format!("started_by: {}\n", yaml_scalar(&run.started_by)));
    fm.push_str(&format!("trigger: {}\n", yaml_scalar(&run.trigger)));
    if let Some(tk) = &run.trigger_key {
        fm.push_str(&format!("trigger_key: {}\n", yaml_scalar(tk)));
    }
    fm.push_str(&format!("status: {}\n", yaml_scalar(&run.status)));
    fm.push_str(&format!("quiet: {}\n", run.quiet));
    fm.push_str(&format!("tasks_created: {}\n", run.tasks_created));
    fm.push_str(&format!("latency_ms: {}\n", run.latency_ms));
    fm.push_str(&format!("created: {}\n", yaml_scalar(&run.created)));
    fm.push_str("---\n\n");
    fm.push_str(&format!("# {} Run\n\n{}\n", run.orb_name, run.summary.trim()));
    if !run.tool_calls.is_empty() {
        fm.push_str("\n## Tool Call Trace\n");
        for tc in &run.tool_calls {
            fm.push_str(&format!(
                "- `{}` ({}): {}\n",
                tc.tool,
                if tc.ok { "ok" } else { "error" },
                tc.summary.replace(['\r', '\n'], " ")
            ));
        }
    }
    fm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_windows_reserved_and_unsafe_paths() {
        assert_eq!(safe_filename("CON", "x"), "CON_note");
        assert_eq!(safe_filename("Bid: <Q4> / Plan?", "x"), "Bid Q4 Plan");
        assert!(safe_join(Path::new("/tmp/ws"), "../etc/passwd").is_err());
        assert!(safe_join(Path::new("/tmp/ws"), "Notes/Plan.md").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn replacing_a_file_keeps_who_may_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (secret, open) = (dir.path().join("a/secret.json"), dir.path().join("open.md"));
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        write_private(&secret, b"1").unwrap();
        fs::write(&open, "1").unwrap();
        fs::set_permissions(&open, fs::Permissions::from_mode(0o640)).unwrap();
        for path in [&secret, &open] {
            atomic_write(path, b"2").unwrap();
            assert_eq!(fs::read(path).unwrap(), b"2");
        }
        assert_eq!((mode(&secret), mode(&open)), (0o600, 0o640));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2, "no temporary file stays");
    }

    #[cfg(unix)]
    #[test]
    fn a_new_private_file_is_there_whole_or_not_at_all_and_never_open_to_others() {
        use std::os::unix::fs::PermissionsExt;
        let whole = (0..6).filter(|steps| {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("state.json");
            power::cut_after(*steps);
            let cut = std::panic::catch_unwind(|| write_private(&path, b"{}").unwrap()).is_err();
            power::cut_after(usize::MAX);
            let found = fs::read(&path).ok();
            assert!(found.is_some() || cut, "no error, and yet not there");
            assert!(found.as_deref().is_none_or(|text| text == b"{}"), "the power went out after {steps} steps: {found:?}");
            for file in fs::read_dir(dir.path()).unwrap().flatten() {
                assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0, "{:?}", file.path());
            }
            found.is_some()
        });
        assert!((1..6).contains(&whole.count()), "some cuts come before the end and some after it");
    }

    #[test]
    fn roundtrips_yaml_frontmatter() {
        let md = "---\nid: \"n1\"\ntitle: \"Hello\"\ntags:\n  - rain\n  - local\n---\n\nBody text.\n";
        let (fm, body) = split_frontmatter(md);
        assert_eq!(fm_str(&fm, "title").as_deref(), Some("Hello"));
        assert_eq!(fm_str_list(&fm, "tags"), vec!["rain", "local"]);
        assert_eq!(body.trim(), "Body text.");
    }

    #[test]
    fn a_rule_inside_the_body_does_not_end_the_front_matter() {
        let (fm, body) = split_frontmatter("---\ntitle: \"A\"\nnote: |\n  ----\n---\nOne\n\n---\n\nTwo\n");
        assert_eq!(fm_str(&fm, "note").as_deref(), Some("----"));
        assert_eq!(body, "One\n\n---\n\nTwo\n");
    }
}
