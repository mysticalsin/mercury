//! Pure-Rust parallel Git Worktree isolation, structured unified/side-by-side Diff Engine,
//! explicit revert/commit controls, and bounded allowlisted terminal process runner.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_engine::cli::{Program as CliProgram, find as find_cli, search_path as cli_search_path};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command as AsyncCommand;
use tokio_util::sync::CancellationToken;
use workspace_core::embed::sha256_hex;

use crate::{Error, Result, now, valid};

const WORKTREE_CONTAINER: &str = ".mercury-worktrees";
const CONTEXT_FILE: &str = ".mercury-context.md";
const MAX_UNTRACKED_BYTES: usize = 64 * 1024;
const MAX_DIFF_FILES: usize = 200;
const MAX_TERMINAL_LINES: usize = 500;
const MAX_COMMAND_SECS: u64 = 180;

const ALLOWLISTED_DEV_PROGRAMS: &[&str] = &[
    "git",
    "cargo",
    "rustc",
    "pnpm",
    "npm",
    "npx",
    "node",
    "yarn",
    "bun",
    "pytest",
    "python3",
    "go",
    "swift",
    "xcodebuild",
    "make",
    "cmake",
    "rg",
    "ls",
    "cat",
    "head",
    "tail",
    "wc",
    "echo",
];

const PASSED_ENV: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TMPDIR",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "GEMINI_CLI_HOME",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    pub id: String,
    pub repo_name: String,
    pub repo_root: String,
    pub path: String,
    pub branch: String,
    pub head_sha: String,
    pub is_main: bool,
    pub is_managed: bool,
    pub dirty_count: usize,
    pub has_context_file: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    /// `"context"`, `"add"`, or `"del"`.
    pub kind: String,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub header: String,
    pub old_start: usize,
    pub old_count: usize,
    pub new_start: usize,
    pub new_count: usize,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffFile {
    pub path: String,
    /// `"modified"`, `"added"`, `"deleted"`, `"renamed"`, or `"untracked"`.
    pub status: String,
    pub additions: usize,
    pub deletions: usize,
    pub binary: bool,
    pub hunks: Vec<DiffHunk>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeDiff {
    pub worktree_path: String,
    pub branch: String,
    pub total_files: usize,
    pub total_additions: usize,
    pub total_deletions: usize,
    pub files: Vec<DiffFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitReceipt {
    pub sha: String,
    pub branch: String,
    pub message: String,
    pub files_committed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedCli {
    pub id: String,
    pub command: String,
    pub available: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalLine {
    pub seq: u64,
    pub stream: String,
    pub text: String,
    pub at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalSnapshot {
    pub worktree_id: String,
    pub running: bool,
    pub program: String,
    pub args: Vec<String>,
    pub exit_code: Option<i32>,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub lines: Vec<TerminalLine>,
}

/// Validates a git branch or ref name strictly against flag injection, traversal, and shell metachars.
pub fn validate_branch_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    valid(!name.is_empty() && name.len() <= 120, "Branch name must be 1 to 120 characters.")?;
    valid(
        !name.starts_with('-') && !name.starts_with('.') && !name.starts_with('/'),
        "Branch name cannot start with '-', '.', or '/'.",
    )?;
    valid(
        !name.ends_with('.') && !name.ends_with('/') && !name.ends_with(".lock"),
        "Branch name cannot end with '.', '/', or '.lock'.",
    )?;
    valid(
        !name.contains("..") && !name.contains("//") && !name.contains("@{"),
        "Branch name contains a disallowed sequence.",
    )?;
    let ok_chars = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'));
    valid(ok_chars, "Branch name may only contain letters, digits, '/', '_', '-', and '.'.")?;
    for seg in name.split('/') {
        valid(!seg.is_empty() && seg != "." && seg != ".." && !seg.ends_with(".lock"), "Invalid branch segment.")?;
    }
    Ok(name.to_string())
}

/// Converts a validated branch name into a single safe directory name under `.mercury-worktrees/`.
pub fn worktree_slug(branch: &str) -> String {
    let mut slug: String = branch
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '-' })
        .collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    slug = slug.trim_matches(['-', '_', '.']).chars().take(52).collect();
    if slug.is_empty() {
        slug = "worktree".into();
    }
    let suffix = &sha256_hex(branch.as_bytes())[..8];
    format!("{slug}-{suffix}")
}

/// Deterministic opaque ID for a worktree path.
pub fn worktree_id(canon_path: &Path) -> String {
    let hash = sha256_hex(canon_path.to_string_lossy().as_bytes());
    format!("wt_{}", &hash[..16])
}

/// Verifies `repo_root` is a canonical directory at the top level of a Git repository.
pub fn ensure_git_repo(repo_root: &Path) -> Result<PathBuf> {
    let canon = fs::canonicalize(repo_root)
        .map_err(|e| Error::new(400, format!("Repository path could not be resolved: {e}")))?;
    valid(canon.is_dir(), "Repository path must be a folder.")?;
    let top = run_git(&canon, &["rev-parse", "--show-toplevel"])?;
    let top_canon = fs::canonicalize(top.trim())
        .map_err(|e| Error::new(400, format!("Git top-level could not be resolved: {e}")))?;
    valid(top_canon == canon, "Path must be the top-level directory of a Git repository.")?;
    Ok(canon)
}

/// Verifies `worktree_path` resolves strictly inside `<repo_root>/.mercury-worktrees/`.
pub fn contained_worktree_path(repo_root: &Path, worktree_path: &Path) -> Result<PathBuf> {
    let canon_repo = ensure_git_repo(repo_root)?;
    let container = fs::canonicalize(canon_repo.join(WORKTREE_CONTAINER))
        .map_err(|_| Error::new(400, "No managed worktrees folder exists for this repository."))?;
    let canon_wt = fs::canonicalize(worktree_path)
        .map_err(|e| Error::new(404, format!("Worktree folder was not found: {e}")))?;
    valid(
        canon_wt.starts_with(&container) && canon_wt != container,
        "Worktree path must live strictly inside .mercury-worktrees/.",
    )?;
    Ok(canon_wt)
}

/// Validates a relative file path inside a worktree against flag injection, pathspec magic,
/// `.git`/worktree metadata tampering, traversal, and symlink escapes.
pub fn contained_rel_path(worktree_path: &Path, rel_path: &str) -> Result<PathBuf> {
    let trimmed = rel_path.trim();
    valid(!trimmed.is_empty(), "File path is required.")?;
    valid(!trimmed.starts_with('-'), "File path cannot start with '-'.")?;
    valid(!trimmed.starts_with(':'), "File path cannot start with ':' (git pathspec magic is not allowed).")?;
    valid(!trimmed.contains('\0') && !trimmed.chars().any(|c| c.is_control()), "File path contains invalid characters.")?;
    let rel = Path::new(trimmed);
    valid(!rel.is_absolute(), "File path must be relative to the worktree.")?;
    let mut parts = 0usize;
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                valid(
                    !s.eq_ignore_ascii_case(".git") && s != WORKTREE_CONTAINER && s != CONTEXT_FILE,
                    "Git metadata and Mercury worktree internal files cannot be targeted directly.",
                )?;
                parts += 1;
            }
            _ => return Err(Error::new(400, "File path cannot traverse parent or root directories.")),
        }
    }
    valid(parts > 0, "File path is required.")?;

    let canon_wt = fs::canonicalize(worktree_path)
        .map_err(|e| Error::new(404, format!("Worktree path could not be resolved: {e}")))?;
    let joined = canon_wt.join(rel);
    // Check symlink containment for the path itself (if present) and its nearest existing ancestor.
    if joined.exists() || fs::symlink_metadata(&joined).is_ok() {
        if let Ok(meta) = fs::symlink_metadata(&joined)
            && meta.file_type().is_symlink()
        {
            let target = fs::canonicalize(&joined)
                .map_err(|_| Error::new(400, "Symlink escapes the worktree."))?;
            valid(target.starts_with(&canon_wt), "Symlink target escapes the worktree.")?;
        } else if let Ok(canon_file) = fs::canonicalize(&joined) {
            valid(canon_file.starts_with(&canon_wt), "Resolved file path escapes the worktree.")?;
        }
    }
    if let Some(parent) = joined.parent() {
        let mut cursor = parent;
        while !cursor.exists() {
            let Some(next) = cursor.parent() else { break };
            cursor = next;
        }
        if cursor.exists() {
            let canon_ancestor = fs::canonicalize(cursor)
                .map_err(|e| Error::new(400, format!("Parent folder could not be resolved: {e}")))?;
            valid(canon_ancestor.starts_with(&canon_wt), "Parent directory escapes the worktree.")?;
        }
    }
    Ok(joined)
}

fn run_git_inner(dir: &Path, literal_pathspecs: bool, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("git");
    cmd.arg("--no-optional-locks");
    if literal_pathspecs {
        cmd.arg("--literal-pathspecs");
    }
    let out = cmd
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::new(500, format!("Could not run git: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let msg = if !stderr.is_empty() { stderr } else { stdout };
        return Err(Error::new(400, format!("git {} failed: {msg}", args.first().copied().unwrap_or_default())));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn run_git(dir: &Path, args: &[&str]) -> Result<String> {
    run_git_inner(dir, false, args)
}

fn run_git_literal(dir: &Path, args: &[&str]) -> Result<String> {
    run_git_inner(dir, true, args)
}

fn ensure_git_exclude(repo_root: &Path) -> Result<()> {
    let common_raw = run_git(repo_root, &["rev-parse", "--git-common-dir"])?;
    let common_path = {
        let p = PathBuf::from(common_raw.trim());
        if p.is_absolute() { p } else { repo_root.join(p) }
    };
    let info_dir = common_path.join("info");
    fs::create_dir_all(&info_dir).map_err(|e| Error::new(500, format!("Could not prepare git exclude: {e}")))?;
    let exclude_path = info_dir.join("exclude");
    let mut text = fs::read_to_string(&exclude_path).unwrap_or_default();
    let mut changed = false;
    for entry in [format!("/{WORKTREE_CONTAINER}/"), format!("/{CONTEXT_FILE}"), CONTEXT_FILE.to_string()] {
        if !text.lines().any(|line| line.trim() == entry) {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&entry);
            text.push('\n');
            changed = true;
        }
    }
    if changed {
        fs::write(&exclude_path, text).map_err(|e| Error::new(500, format!("Could not update git exclude: {e}")))?;
    }
    Ok(())
}

/// Creates a new isolated git worktree under `<repo_root>/.mercury-worktrees/<slug>`.
pub fn create_worktree(
    repo_root: &Path,
    branch: &str,
    base_ref: Option<&str>,
    context_prompt: Option<&str>,
) -> Result<WorktreeInfo> {
    let canon_repo = ensure_git_repo(repo_root)?;
    let branch_name = validate_branch_name(branch)?;
    let base = match base_ref.map(str::trim).filter(|s| !s.is_empty()) {
        Some(r) => validate_branch_name(r)?,
        None => "HEAD".to_string(),
    };
    ensure_git_exclude(&canon_repo)?;
    let container = canon_repo.join(WORKTREE_CONTAINER);
    fs::create_dir_all(&container)
        .map_err(|e| Error::new(500, format!("Could not create .mercury-worktrees directory: {e}")))?;
    let slug = worktree_slug(&branch_name);
    let target = container.join(&slug);
    valid(!target.exists(), "A worktree for this branch already exists.")?;

    let target_str = target.to_string_lossy().to_string();
    run_git(&canon_repo, &["worktree", "add", "-b", &branch_name, &target_str, &base])?;

    let canon_target = fs::canonicalize(&target).unwrap_or(target);
    if let Some(prompt) = context_prompt.map(str::trim).filter(|s| !s.is_empty()) {
        workspace_core::write_private(&canon_target.join(CONTEXT_FILE), prompt.as_bytes())
            .map_err(|e| Error::new(500, format!("Could not write context file: {e}")))?;
    }
    let list = list_worktrees(&canon_repo)?;
    list.into_iter()
        .find(|w| Path::new(&w.path) == canon_target)
        .ok_or_else(|| Error::new(500, "Worktree was created but not found in git worktree list."))
}

/// Lists all git worktrees attached to `repo_root`.
pub fn list_worktrees(repo_root: &Path) -> Result<Vec<WorktreeInfo>> {
    let canon_repo = ensure_git_repo(repo_root)?;
    let repo_name = canon_repo
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "repo".into());
    let managed_root = fs::canonicalize(canon_repo.join(WORKTREE_CONTAINER)).ok();
    let porcelain = run_git(&canon_repo, &["worktree", "list", "--porcelain"])?;

    let mut out = Vec::new();
    let mut cur_path: Option<PathBuf> = None;
    let mut cur_head = String::new();
    let mut cur_branch = String::new();

    let flush = |out: &mut Vec<WorktreeInfo>, cur_path: &mut Option<PathBuf>, cur_head: &mut String, cur_branch: &mut String| {
        let Some(path) = cur_path.take() else { return };
        let canon = fs::canonicalize(&path).unwrap_or(path);
        let is_main = canon == canon_repo;
        let is_managed = managed_root
            .as_ref()
            .is_some_and(|m| canon.starts_with(m) && canon != *m);
        let dirty_count = run_git(&canon, &["status", "--porcelain"])
            .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
            .unwrap_or(0);
        let branch = if cur_branch.is_empty() {
            "detached".to_string()
        } else {
            cur_branch.strip_prefix("refs/heads/").unwrap_or(cur_branch).to_string()
        };
        let has_context_file = canon.join(CONTEXT_FILE).is_file();
        out.push(WorktreeInfo {
            id: worktree_id(&canon),
            repo_name: repo_name.clone(),
            repo_root: canon_repo.to_string_lossy().to_string(),
            path: canon.to_string_lossy().to_string(),
            branch,
            head_sha: cur_head.chars().take(12).collect(),
            is_main,
            is_managed,
            dirty_count,
            has_context_file,
        });
        cur_head.clear();
        cur_branch.clear();
    };

    for line in porcelain.lines() {
        if line.trim().is_empty() {
            flush(&mut out, &mut cur_path, &mut cur_head, &mut cur_branch);
            continue;
        }
        if let Some(p) = line.strip_prefix("worktree ") {
            flush(&mut out, &mut cur_path, &mut cur_head, &mut cur_branch);
            cur_path = Some(PathBuf::from(p.trim()));
        } else if let Some(h) = line.strip_prefix("HEAD ") {
            cur_head = h.trim().to_string();
        } else if let Some(b) = line.strip_prefix("branch ") {
            cur_branch = b.trim().to_string();
        }
    }
    flush(&mut out, &mut cur_path, &mut cur_head, &mut cur_branch);
    Ok(out)
}

fn parse_hunk_header(header: &str) -> Option<(usize, usize, usize, usize)> {
    // Format: @@ -old_start,old_count +new_start,new_count @@ optional context
    let inner = header.strip_prefix("@@ ")?;
    let end = inner.find(" @@")?;
    let spans = &inner[..end];
    let mut parts = spans.split_whitespace();
    let old_part = parts.next()?.strip_prefix('-')?;
    let new_part = parts.next()?.strip_prefix('+')?;
    let parse_pair = |s: &str| -> Option<(usize, usize)> {
        if let Some((a, b)) = s.split_once(',') {
            Some((a.parse().ok()?, b.parse().ok()?))
        } else {
            Some((s.parse().ok()?, 1))
        }
    };
    let (old_start, old_count) = parse_pair(old_part)?;
    let (new_start, new_count) = parse_pair(new_part)?;
    Some((old_start, old_count, new_start, new_count))
}

fn parse_unified_diff(raw: &str) -> Vec<DiffFile> {
    let mut files: Vec<DiffFile> = Vec::new();
    let mut cur_file: Option<DiffFile> = None;
    let mut cur_hunk: Option<DiffHunk> = None;
    let mut old_ln: usize = 0;
    let mut new_ln: usize = 0;

    let flush_hunk = |cur_file: &mut Option<DiffFile>, cur_hunk: &mut Option<DiffHunk>| {
        if let (Some(f), Some(h)) = (cur_file.as_mut(), cur_hunk.take()) {
            f.hunks.push(h);
        }
    };
    let flush_file = |files: &mut Vec<DiffFile>, cur_file: &mut Option<DiffFile>, cur_hunk: &mut Option<DiffHunk>| {
        flush_hunk(cur_file, cur_hunk);
        if let Some(f) = cur_file.take()
            && files.len() < MAX_DIFF_FILES
        {
            files.push(f);
        }
    };

    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            flush_file(&mut files, &mut cur_file, &mut cur_hunk);
            let path = rest
                .split(" b/")
                .nth(1)
                .map(|s| s.trim_matches('"').to_string())
                .unwrap_or_else(|| rest.to_string());
            cur_file = Some(DiffFile {
                path,
                status: "modified".into(),
                additions: 0,
                deletions: 0,
                binary: false,
                hunks: Vec::new(),
            });
            continue;
        }
        let Some(file) = cur_file.as_mut() else { continue };
        if cur_hunk.is_none() {
            if let Some(new_path) = line.strip_prefix("+++ b/") {
                if !new_path.is_empty() {
                    file.path = new_path.to_string();
                }
                continue;
            }
            if let Some(old_path) = line.strip_prefix("--- a/") {
                if file.status == "deleted" && !old_path.is_empty() {
                    file.path = old_path.to_string();
                }
                continue;
            }
            if line.starts_with("new file mode ") {
                file.status = "added".into();
                continue;
            }
            if line.starts_with("deleted file mode ") {
                file.status = "deleted".into();
                continue;
            }
            if line.starts_with("rename from ") {
                file.status = "renamed".into();
                continue;
            }
            if let Some(rename_to) = line.strip_prefix("rename to ") {
                file.status = "renamed".into();
                if !rename_to.is_empty() {
                    file.path = rename_to.to_string();
                }
                continue;
            }
            if line.starts_with("Binary files ") || line == "GIT binary patch" {
                file.binary = true;
                continue;
            }
        }
        if line.starts_with("@@ ") {
            flush_hunk(&mut cur_file, &mut cur_hunk);
            if let Some((os, oc, ns, nc)) = parse_hunk_header(line) {
                old_ln = os;
                new_ln = ns;
                cur_hunk = Some(DiffHunk {
                    header: line.to_string(),
                    old_start: os,
                    old_count: oc,
                    new_start: ns,
                    new_count: nc,
                    lines: Vec::new(),
                });
            }
        } else if let Some(hunk) = cur_hunk.as_mut() {
            if let Some(added) = line.strip_prefix('+') {
                hunk.lines.push(DiffLine {
                    kind: "add".into(),
                    old_line: None,
                    new_line: Some(new_ln),
                    text: added.to_string(),
                });
                new_ln += 1;
                file.additions += 1;
            } else if let Some(deleted) = line.strip_prefix('-') {
                hunk.lines.push(DiffLine {
                    kind: "del".into(),
                    old_line: Some(old_ln),
                    new_line: None,
                    text: deleted.to_string(),
                });
                old_ln += 1;
                file.deletions += 1;
            } else if let Some(ctx) = line.strip_prefix(' ') {
                hunk.lines.push(DiffLine {
                    kind: "context".into(),
                    old_line: Some(old_ln),
                    new_line: Some(new_ln),
                    text: ctx.to_string(),
                });
                old_ln += 1;
                new_ln += 1;
            }
        }
    }
    flush_file(&mut files, &mut cur_file, &mut cur_hunk);
    files
}

/// Computes a structured unified/side-by-side diff (including untracked files) for a worktree.
pub fn diff_worktree(worktree_path: &Path) -> Result<WorktreeDiff> {
    let canon = fs::canonicalize(worktree_path)
        .map_err(|e| Error::new(404, format!("Worktree path not found: {e}")))?;
    let branch = run_git(&canon, &["rev-parse", "--abbrev-ref", "HEAD"])
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "detached".into());
    let raw_diff = run_git(&canon, &["-c", "core.quotePath=false", "diff", "HEAD", "--unified=3", "--no-color"])
        .or_else(|_| run_git(&canon, &["-c", "core.quotePath=false", "diff", "--unified=3", "--no-color"]))
        .unwrap_or_default();
    let mut files = parse_unified_diff(&raw_diff);

    // Include untracked non-ignored files cleanly as previewable synthetic hunks.
    if let Ok(untracked) = run_git(&canon, &["-c", "core.quotePath=false", "ls-files", "--others", "--exclude-standard"]) {
        for rel in untracked.lines().map(str::trim).filter(|s| !s.is_empty()) {
            if rel == CONTEXT_FILE || files.len() >= MAX_DIFF_FILES {
                continue;
            }
            if files.iter().any(|f| f.path == rel) {
                continue;
            }
            let Ok(abs) = contained_rel_path(&canon, rel) else { continue };
            let Ok(bytes) = fs::read(&abs) else { continue };
            let is_binary = bytes.iter().take(4096).any(|&b| b == 0);
            if is_binary {
                files.push(DiffFile {
                    path: rel.to_string(),
                    status: "untracked".into(),
                    additions: 0,
                    deletions: 0,
                    binary: true,
                    hunks: Vec::new(),
                });
                continue;
            }
            let preview_bytes = &bytes[..bytes.len().min(MAX_UNTRACKED_BYTES)];
            let text = String::from_utf8_lossy(preview_bytes);
            let lines: Vec<DiffLine> = text
                .lines()
                .enumerate()
                .map(|(i, line)| DiffLine {
                    kind: "add".into(),
                    old_line: None,
                    new_line: Some(i + 1),
                    text: line.to_string(),
                })
                .collect();
            let count = lines.len();
            let hunks = if count == 0 {
                Vec::new()
            } else {
                vec![DiffHunk {
                    header: format!("@@ -0,0 +1,{count} @@"),
                    old_start: 0,
                    old_count: 0,
                    new_start: 1,
                    new_count: count,
                    lines,
                }]
            };
            files.push(DiffFile {
                path: rel.to_string(),
                status: "untracked".into(),
                additions: count,
                deletions: 0,
                binary: false,
                hunks,
            });
        }
    }

    let total_files = files.len();
    let total_additions = files.iter().map(|f| f.additions).sum();
    let total_deletions = files.iter().map(|f| f.deletions).sum();
    Ok(WorktreeDiff {
        worktree_path: canon.to_string_lossy().to_string(),
        branch,
        total_files,
        total_additions,
        total_deletions,
        files,
    })
}

/// Reverts a single file inside a worktree:
/// - In `HEAD`: unstage and `git checkout HEAD -- <path>`
/// - Newly staged (not in `HEAD`): unstage and remove from disk
/// - Untracked: remove from disk
pub fn revert_file(worktree_path: &Path, rel_path: &str) -> Result<()> {
    let canon = fs::canonicalize(worktree_path)
        .map_err(|e| Error::new(404, format!("Worktree path not found: {e}")))?;
    let abs = contained_rel_path(&canon, rel_path)?;
    let rel = rel_path.trim();
    let tracked = run_git_literal(&canon, &["ls-files", "--error-unmatch", "--", rel]).is_ok();
    let in_head = run_git_literal(&canon, &["ls-tree", "--name-only", "HEAD", "--", rel])
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if tracked {
        let _ = run_git_literal(&canon, &["reset", "HEAD", "--", rel]);
        if in_head {
            run_git_literal(&canon, &["checkout", "HEAD", "--", rel])?;
        } else if abs.exists() {
            fs::remove_file(&abs).map_err(|e| Error::new(500, format!("Could not remove newly staged file: {e}")))?;
        }
    } else if abs.exists() {
        fs::remove_file(&abs).map_err(|e| Error::new(500, format!("Could not remove untracked file: {e}")))?;
    }
    Ok(())
}

/// Stages and commits reviewed changes inside an isolated worktree.
pub fn commit_worktree(worktree_path: &Path, message: &str, files: &[String]) -> Result<CommitReceipt> {
    let canon = fs::canonicalize(worktree_path)
        .map_err(|e| Error::new(404, format!("Worktree path not found: {e}")))?;
    let msg = message.trim();
    valid(!msg.is_empty() && msg.len() <= 500, "Commit message must be 1 to 500 characters.")?;
    valid(!msg.contains('\0'), "Commit message cannot contain NUL bytes.")?;

    let mut clean_files = Vec::new();
    for f in files {
        let trimmed = f.trim();
        if trimmed.is_empty() || trimmed == CONTEXT_FILE {
            continue;
        }
        let _ = contained_rel_path(&canon, trimmed)?;
        clean_files.push(trimmed.to_string());
    }

    if clean_files.is_empty() {
        run_git(&canon, &["add", "-A", "--", ".", &format!(":!{CONTEXT_FILE}")])?;
    } else {
        let mut add_args: Vec<&str> = vec!["add", "--"];
        add_args.extend(clean_files.iter().map(String::as_str));
        run_git_literal(&canon, &add_args)?;
    }

    let staged = run_git(&canon, &["diff", "--cached", "--name-only"])?;
    let staged_count = staged.lines().filter(|l| !l.trim().is_empty()).count();
    valid(staged_count > 0, "There are no staged changes to commit.")?;

    run_git(&canon, &["commit", "-m", msg])?;
    let sha = run_git(&canon, &["rev-parse", "--short=12", "HEAD"])?.trim().to_string();
    let branch = run_git(&canon, &["rev-parse", "--abbrev-ref", "HEAD"])?.trim().to_string();
    Ok(CommitReceipt {
        sha,
        branch,
        message: msg.to_string(),
        files_committed: staged_count,
    })
}

/// Removes a managed git worktree strictly contained under `<repo_root>/.mercury-worktrees/`.
pub fn remove_worktree(repo_root: &Path, worktree_path: &Path, force: bool) -> Result<()> {
    let canon_repo = ensure_git_repo(repo_root)?;
    let canon_wt = contained_worktree_path(&canon_repo, worktree_path)?;
    let wt_str = canon_wt.to_string_lossy().to_string();
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(&wt_str);
    run_git(&canon_repo, &args)?;
    Ok(())
}

/// Discovers installed BYOS coding CLIs (`claude`, `codex`, `gemini`, `opencode`).
pub fn detected_clis() -> Vec<DetectedCli> {
    let places = cli_search_path();
    CliProgram::ALL
        .into_iter()
        .map(|prog| {
            let found = find_cli(prog, &places);
            let id = match prog {
                CliProgram::ClaudeCode => "claude-code",
                CliProgram::Codex => "codex",
                CliProgram::GeminiCli => "gemini-cli",
                CliProgram::OpenCode => "opencode",
            };
            DetectedCli {
                id: id.into(),
                command: prog.command().into(),
                available: found.is_some(),
                path: found.map(|p| p.to_string_lossy().to_string()),
            }
        })
        .collect()
}

/// Returns true when `program` is an external cloud BYOS coding CLI (`claude`, `codex`, `gemini`, `opencode`).
pub fn is_cloud_cli_program(program: &str) -> bool {
    let prog = program.trim();
    CliProgram::ALL.into_iter().any(|cli| cli.command() == prog)
}

fn resolve_allowed_program(program: &str, allow_cloud_cli: bool) -> Result<PathBuf> {
    let prog = program.trim();
    valid(!prog.is_empty(), "Program name is required.")?;
    valid(
        !prog.contains('/') && !prog.contains('\\') && !prog.contains('\0') && !prog.chars().any(char::is_whitespace),
        "Program must be a plain command name without paths or whitespace.",
    )?;

    // Check installed BYOS coding CLIs first (enforcing Security Invariant #7: on_device_only).
    let places = cli_search_path();
    for cli in CliProgram::ALL {
        if cli.command() == prog {
            if !allow_cloud_cli {
                return Err(Error::new(
                    403,
                    "On-device-only privacy mode blocks launching cloud coding CLIs.",
                ));
            }
            return find_cli(cli, &places)
                .ok_or_else(|| Error::new(400, format!("{prog} is not installed on this computer.")));
        }
    }

    // Check explicit read-only / build dev allowlist.
    valid(
        ALLOWLISTED_DEV_PROGRAMS.contains(&prog),
        "This command is not in Mercury's allowlisted dev tools or installed coding CLIs.",
    )?;
    for dir in places {
        let candidate = dir.join(prog);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(Error::new(400, format!("Command '{prog}' was not found on PATH.")))
}

struct TerminalState {
    running: bool,
    program: String,
    args: Vec<String>,
    exit_code: Option<i32>,
    started_at: i64,
    ended_at: Option<i64>,
    next_seq: u64,
    lines: VecDeque<TerminalLine>,
    cancel: Option<CancellationToken>,
}

impl TerminalState {
    fn push(&mut self, stream: &str, text: String) {
        self.next_seq += 1;
        let scrubbed = workspace_core::scrub_secrets(&text).redacted_text;
        self.lines.push_back(TerminalLine {
            seq: self.next_seq,
            stream: stream.to_string(),
            text: scrubbed,
            at: now(),
        });
        while self.lines.len() > MAX_TERMINAL_LINES {
            self.lines.pop_front();
        }
    }
}

/// Manages bounded streaming stdout/stderr buffers and cancellable processes per worktree ID.
#[derive(Clone, Default)]
pub struct WorktreeTerminalManager {
    sessions: Arc<Mutex<HashMap<String, TerminalState>>>,
}

impl WorktreeTerminalManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self, worktree_id: &str) -> TerminalSnapshot {
        let Ok(map) = self.sessions.lock() else {
            return TerminalSnapshot { worktree_id: worktree_id.into(), ..Default::default() };
        };
        match map.get(worktree_id) {
            Some(st) => TerminalSnapshot {
                worktree_id: worktree_id.into(),
                running: st.running,
                program: st.program.clone(),
                args: st.args.clone(),
                exit_code: st.exit_code,
                started_at: st.started_at,
                ended_at: st.ended_at,
                lines: st.lines.iter().cloned().collect(),
            },
            None => TerminalSnapshot { worktree_id: worktree_id.into(), ..Default::default() },
        }
    }

    pub fn stop(&self, worktree_id: &str) -> bool {
        let Ok(mut map) = self.sessions.lock() else { return false };
        let Some(st) = map.get_mut(worktree_id) else { return false };
        if let Some(cancel) = st.cancel.take() {
            cancel.cancel();
            st.push("system", "Stop requested by user.".into());
            true
        } else {
            false
        }
    }

    /// Stops any active process and evicts the session state for a removed worktree.
    pub fn remove(&self, worktree_id: &str) {
        let _ = self.stop(worktree_id);
        if let Ok(mut map) = self.sessions.lock() {
            map.remove(worktree_id);
        }
    }

    /// Fail-closed default: allows only local allowlisted dev tools (blocks cloud CLIs).
    pub async fn start(
        &self,
        worktree_id: &str,
        worktree_path: &Path,
        program: &str,
        args: &[String],
    ) -> Result<TerminalSnapshot> {
        self.start_with_policy(worktree_id, worktree_path, program, args, false).await
    }

    pub async fn start_with_policy(
        &self,
        worktree_id: &str,
        worktree_path: &Path,
        program: &str,
        args: &[String],
        allow_cloud_cli: bool,
    ) -> Result<TerminalSnapshot> {
        let bin = resolve_allowed_program(program, allow_cloud_cli)?;
        valid(args.len() <= 64, "Too many command arguments.")?;
        for arg in args {
            valid(arg.len() <= 8_000 && !arg.contains('\0'), "Invalid command argument.")?;
        }
        let canon_wt = fs::canonicalize(worktree_path)
            .map_err(|e| Error::new(404, format!("Worktree path not found: {e}")))?;

        let cancel = CancellationToken::new();
        {
            let mut map = self.sessions.lock().map_err(|_| Error::new(500, "Terminal lock poisoned."))?;
            if let Some(existing) = map.get(worktree_id)
                && existing.running
            {
                return Err(Error::new(409, "A command is already running in this worktree. Stop it first."));
            }
            let mut st = TerminalState {
                running: true,
                program: program.trim().to_string(),
                args: args.to_vec(),
                exit_code: None,
                started_at: now(),
                ended_at: None,
                next_seq: 0,
                lines: VecDeque::with_capacity(64),
                cancel: Some(cancel.clone()),
            };
            st.push("system", format!("$ {} {}", program.trim(), args.join(" ")).trim().to_string());
            map.insert(worktree_id.to_string(), st);
        }

        let mut cmd = AsyncCommand::new(&bin);
        cmd.args(args)
            .current_dir(&canon_wt)
            .env_clear()
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        for key in PASSED_ENV {
            if let Some(val) = std::env::var_os(key) {
                cmd.env(key, val);
            }
        }

        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(e) => {
                if let Ok(mut map) = self.sessions.lock()
                    && let Some(st) = map.get_mut(worktree_id)
                {
                    st.running = false;
                    st.ended_at = Some(now());
                    st.cancel = None;
                    st.push("stderr", format!("Failed to start {program}: {e}"));
                }
                return Err(Error::new(500, format!("Could not start {program}: {e}")));
            }
        };

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let sessions = self.sessions.clone();
        let wt_id = worktree_id.to_string();

        tokio::spawn(async move {
            let s_out = sessions.clone();
            let id_out = wt_id.clone();
            let mut out_task = tokio::spawn(async move {
                if let Some(out) = stdout {
                    let mut lines = BufReader::new(out).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        if let Ok(mut map) = s_out.lock()
                            && let Some(st) = map.get_mut(&id_out)
                        {
                            st.push("stdout", line);
                        }
                    }
                }
            });

            let s_err = sessions.clone();
            let id_err = wt_id.clone();
            let mut err_task = tokio::spawn(async move {
                if let Some(err) = stderr {
                    let mut lines = BufReader::new(err).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        if let Ok(mut map) = s_err.lock()
                            && let Some(st) = map.get_mut(&id_err)
                        {
                            st.push("stderr", line);
                        }
                    }
                }
            });

            let exit_code = tokio::select! {
                status = child.wait() => status.ok().and_then(|s| s.code()),
                _ = cancel.cancelled() => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    None
                }
                _ = tokio::time::sleep(Duration::from_secs(MAX_COMMAND_SECS)) => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    if let Ok(mut map) = sessions.lock()
                        && let Some(st) = map.get_mut(&wt_id)
                    {
                        st.push("stderr", format!("Timed out after {MAX_COMMAND_SECS}s."));
                    }
                    None
                }
            };

            // Bound pipe drain so orphaned grandchild processes cannot deadlock the worktree slot.
            if tokio::time::timeout(Duration::from_secs(2), &mut out_task).await.is_err() {
                out_task.abort();
            }
            if tokio::time::timeout(Duration::from_secs(2), &mut err_task).await.is_err() {
                err_task.abort();
            }

            if let Ok(mut map) = sessions.lock()
                && let Some(st) = map.get_mut(&wt_id)
            {
                st.running = false;
                st.exit_code = exit_code;
                st.ended_at = Some(now());
                st.cancel = None;
            }
        });

        Ok(self.snapshot(worktree_id))
    }
}
