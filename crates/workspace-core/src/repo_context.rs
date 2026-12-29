//! Read-only Git repository and lightweight source symbol-graph inspector.
//! Runs strictly read-only `git --no-optional-locks` commands with a tight timeout,
//! enforces canonical containment to reject escaping symlinks, skips build/dependency
//! directories, and caches snapshots by git HEAD/index/doc mtimes for sub-millisecond reuse.

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::defense::scrub_secrets;

const GIT_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_COMMITS: usize = 25;
const MAX_DIRTY_FILES: usize = 50;
const MAX_DOCS_IN_SUBDIR: usize = 20;
const MAX_DOC_BYTES: usize = 16 * 1024;
const MAX_SOURCE_FILES: usize = 250;
const MAX_SOURCE_BYTES: usize = 64 * 1024;
const MAX_SYMBOLS: usize = 1_500;
const MAX_CACHED_REPOS: usize = 32;

const TOP_LEVEL_DOCS: &[&str] = &["AGENTS.md", "CLAUDE.md", "README.md", "ARCHITECTURE.md", "CONTRIBUTING.md"];
const ARCH_DOC_KEYWORDS: &[&str] = &["adr", "rfc", "architecture", "design", "runbook", "spec", "decision"];
const SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "dist",
    "build",
    ".next",
    ".turbo",
    ".venv",
    "__pycache__",
    ".mercury-worktrees",
    "vendor",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RepoCommit {
    pub sha: String,
    pub date: String,
    pub author: String,
    pub subject: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RepoDoc {
    pub path: String,
    pub title: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CodeSymbol {
    pub name: String,
    /// `"struct" | "enum" | "trait" | "fn" | "type" | "mod" | "class" | "interface" | "export" | "route"`
    pub kind: String,
    pub path: String,
    pub line: usize,
    pub signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RepoSnapshot {
    pub name: String,
    pub root: String,
    pub branch: String,
    pub dirty_files: Vec<String>,
    pub recent_commits: Vec<RepoCommit>,
    pub docs: Vec<RepoDoc>,
    pub symbols: Vec<CodeSymbol>,
    pub scanned_files: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RepoFingerprint(u64);

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

fn fnv1a_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

fn hash_meta(hash: u64, path: &Path) -> u64 {
    match fs::metadata(path) {
        Ok(meta) => {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0u128, |d| d.as_nanos());
            let mut h = fnv1a_bytes(hash, &[1]);
            h = fnv1a_bytes(h, &mtime.to_le_bytes());
            h = fnv1a_bytes(h, &meta.len().to_le_bytes());
            #[cfg(unix)]
            {
                let ino = std::os::unix::fs::MetadataExt::ino(&meta);
                h = fnv1a_bytes(h, &ino.to_le_bytes());
            }
            h
        }
        Err(_) => fnv1a_bytes(hash, &[0]),
    }
}

const CACHE_TTL: Duration = Duration::from_secs(1);

/// Resolves the `.git` directory for both normal repos and linked git worktrees.
fn resolve_git_dir(canon_root: &Path) -> Option<PathBuf> {
    let dot_git = canon_root.join(".git");
    let meta = fs::symlink_metadata(&dot_git).ok()?;
    if meta.is_dir() {
        return Some(dot_git);
    }
    if meta.is_file() {
        let text = fs::read_to_string(&dot_git).ok()?;
        let rel = text.lines().next()?.strip_prefix("gitdir:")?.trim();
        let target = if Path::new(rel).is_absolute() { PathBuf::from(rel) } else { canon_root.join(rel) };
        if target.is_dir() {
            return Some(target);
        }
    }
    None
}

/// Resolves `commondir` for linked git worktrees (where `refs/` and `packed-refs` live).
fn resolve_common_git_dir(git_dir: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(git_dir.join("commondir")).ok()?;
    let rel = text.lines().next()?.trim();
    if rel.is_empty() {
        return None;
    }
    let path = if Path::new(rel).is_absolute() { PathBuf::from(rel) } else { git_dir.join(rel) };
    path.is_dir().then_some(path)
}

fn compute_fingerprint(canon_root: &Path, git_dir: &Path) -> RepoFingerprint {
    let mut hash = FNV_OFFSET;
    let common_dir = resolve_common_git_dir(git_dir);
    let head_path = git_dir.join("HEAD");
    hash = hash_meta(hash, &head_path);
    if let Ok(head_text) = fs::read_to_string(&head_path) {
        let trimmed = head_text.trim();
        hash = fnv1a_bytes(hash, trimmed.as_bytes());
        if let Some(ref_rel) = trimmed.strip_prefix("ref:") {
            let rel = ref_rel.trim();
            hash = hash_meta(hash, &git_dir.join(rel));
            if let Some(common) = &common_dir {
                hash = hash_meta(hash, &common.join(rel));
            }
        }
    }
    hash = hash_meta(hash, &git_dir.join("index"));
    hash = hash_meta(hash, &git_dir.join("packed-refs"));
    if let Some(common) = &common_dir {
        hash = hash_meta(hash, &common.join("packed-refs"));
        hash = hash_meta(hash, &common.join("refs/heads"));
    }
    hash = hash_meta(hash, canon_root);
    for sub in ["docs", "src", "crates", "apps"] {
        hash = hash_meta(hash, &canon_root.join(sub));
    }
    for doc in TOP_LEVEL_DOCS {
        hash = hash_meta(hash, &canon_root.join(doc));
    }
    RepoFingerprint(hash)
}

struct CachedRepo {
    fingerprint: RepoFingerprint,
    watched: Vec<(PathBuf, u64)>,
    cached_at: Instant,
    snapshot: RepoSnapshot,
}

/// Inspects a local git repository in strictly read-only mode.
/// Returns `None` cleanly if `root` does not exist or is not a git repository.
pub fn inspect_repo(root: &Path) -> Option<RepoSnapshot> {
    if !root.join(".git").exists() {
        return None;
    }
    let canon_root = fs::canonicalize(root).ok()?;
    if !canon_root.is_dir() {
        return None;
    }
    let git_dir = resolve_git_dir(&canon_root)?;
    let fp = compute_fingerprint(&canon_root, &git_dir);

    static CACHE: OnceLock<Mutex<HashMap<PathBuf, CachedRepo>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    {
        let guard = cache.lock().expect("repo snapshot cache");
        if let Some(entry) = guard.get(&canon_root)
            && entry.fingerprint == fp
            && entry.cached_at.elapsed() < CACHE_TTL
            && entry.watched.iter().all(|(p, h)| hash_meta(FNV_OFFSET, p) == *h)
        {
            return Some(entry.snapshot.clone());
        }
    }

    let name = canon_root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "repo".into());

    let branch = read_branch(&canon_root, &git_dir);
    let dirty_files = read_dirty_files(&canon_root);
    let recent_commits = read_recent_commits(&canon_root);
    let mut watched_paths: Vec<PathBuf> = Vec::new();
    let docs = scan_architecture_docs(&canon_root, &mut watched_paths);
    let (symbols, scanned_files) = scan_source_symbols(&canon_root, &mut watched_paths);

    watched_paths.sort();
    watched_paths.dedup();
    let watched: Vec<(PathBuf, u64)> = watched_paths
        .into_iter()
        .map(|p| {
            let h = hash_meta(FNV_OFFSET, &p);
            (p, h)
        })
        .collect();

    let snap = RepoSnapshot {
        name,
        root: canon_root.display().to_string(),
        branch,
        dirty_files,
        recent_commits,
        docs,
        symbols,
        scanned_files,
    };

    let mut guard = cache.lock().expect("repo snapshot cache");
    if guard.len() >= MAX_CACHED_REPOS && !guard.contains_key(&canon_root) {
        guard.clear();
    }
    guard.insert(
        canon_root,
        CachedRepo {
            fingerprint: fp,
            watched,
            cached_at: Instant::now(),
            snapshot: snap.clone(),
        },
    );
    Some(snap)
}

/// Runs a read-only `git --no-optional-locks` subcommand with a hard timeout and pipe draining.
fn run_git_readonly(canon_root: &Path, args: &[&str]) -> Option<String> {
    let mut child = Command::new("git")
        .current_dir(canon_root)
        .arg("--no-optional-locks")
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(256 * 1024).read_to_end(&mut buf);
        buf
    });

    let deadline = Instant::now() + GIT_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };

    let bytes = reader.join().ok()?;
    let status = status?;
    if !status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_branch(canon_root: &Path, git_dir: &Path) -> String {
    if let Some(out) = run_git_readonly(canon_root, &["rev-parse", "--abbrev-ref", "HEAD"]) {
        let trimmed = out.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Ok(head) = fs::read_to_string(git_dir.join("HEAD"))
        && let Some(r) = head.trim().strip_prefix("ref: refs/heads/")
        && !r.is_empty()
    {
        return r.to_string();
    }
    "HEAD".into()
}

fn read_dirty_files(canon_root: &Path) -> Vec<String> {
    let Some(out) = run_git_readonly(canon_root, &["status", "--porcelain=v1", "--untracked-files=normal"]) else {
        return Vec::new();
    };
    out.lines()
        .filter_map(|line| {
            let trimmed = line.trim_end();
            let path = trimmed.get(3..)?.trim().trim_matches('"');
            if path.is_empty() { None } else { Some(path.to_string()) }
        })
        .take(MAX_DIRTY_FILES)
        .collect()
}

fn read_recent_commits(canon_root: &Path) -> Vec<RepoCommit> {
    let limit = MAX_COMMITS.to_string();
    let Some(out) = run_git_readonly(
        canon_root,
        &["log", "-n", &limit, "--date=short", "--pretty=format:%h%x1f%ad%x1f%an%x1f%s"],
    ) else {
        return Vec::new();
    };
    out.lines()
        .filter_map(|line| {
            let mut parts = line.split('\x1f');
            let sha = parts.next()?.trim();
            let date = parts.next()?.trim();
            let author = parts.next()?.trim();
            let subject = parts.next()?.trim();
            if sha.is_empty() || subject.is_empty() {
                return None;
            }
            Some(RepoCommit {
                sha: sha.to_string(),
                date: date.to_string(),
                author: scrub_secrets(author).redacted_text,
                subject: scrub_secrets(subject).redacted_text,
            })
        })
        .take(MAX_COMMITS)
        .collect()
}

/// Strictly verifies `path` resolves inside `canon_root` (rejecting escaping symlinks).
fn contained_path(canon_root: &Path, path: &Path) -> Option<PathBuf> {
    let canon = fs::canonicalize(path).ok()?;
    canon.starts_with(canon_root).then_some(canon)
}

/// Reads up to `limit` UTF-8 bytes from a contained regular file, skipping binary files cleanly.
fn read_bounded_utf8(canon_root: &Path, path: &Path, limit: usize) -> Option<String> {
    let canon = contained_path(canon_root, path)?;
    let meta = fs::metadata(&canon).ok()?;
    if !meta.is_file() {
        return None;
    }
    let file = fs::File::open(&canon).ok()?;
    let mut buf = Vec::with_capacity((meta.len() as usize).min(limit));
    file.take(limit as u64).read_to_end(&mut buf).ok()?;
    // Skip binary files containing NUL bytes in prefix.
    if buf.iter().take(8_192).any(|&b| b == 0) {
        return None;
    }
    match String::from_utf8(buf) {
        Ok(text) => Some(text),
        Err(err) if err.utf8_error().error_len().is_none() => {
            // Bounded `take(limit)` split a multi-byte UTF-8 character at the very end.
            let valid = err.utf8_error().valid_up_to();
            let mut bytes = err.into_bytes();
            bytes.truncate(valid);
            String::from_utf8(bytes).ok()
        }
        Err(_) => None,
    }
}

fn rel_slash(canon_root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(canon_root).ok()?;
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    Some(parts.join("/"))
}

fn heading_or_stem(path: &str, content: &str) -> String {
    for line in content.lines().take(20) {
        let trimmed = line.trim();
        if let Some(h) = trimmed.strip_prefix("# ") {
            let clean = h.trim();
            if !clean.is_empty() {
                return clean.to_string();
            }
        }
    }
    Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string())
}

fn scan_architecture_docs(canon_root: &Path, watched: &mut Vec<PathBuf>) -> Vec<RepoDoc> {
    let mut docs = Vec::new();
    let mut seen_canon = HashSet::new();

    for name in TOP_LEVEL_DOCS {
        let candidate = canon_root.join(name);
        if let Some(canon) = contained_path(canon_root, &candidate)
            && seen_canon.insert(canon.clone())
            && let Some(raw) = read_bounded_utf8(canon_root, &candidate, MAX_DOC_BYTES)
        {
            watched.push(canon);
            let scrubbed = scrub_secrets(&raw).redacted_text;
            let title = heading_or_stem(name, &scrubbed);
            docs.push(RepoDoc { path: (*name).to_string(), title, content: scrubbed });
        }
    }

    let docs_dir = canon_root.join("docs");
    if let Some(canon_docs) = contained_path(canon_root, &docs_dir)
        && canon_docs.is_dir()
    {
        let mut found: Vec<(String, PathBuf)> = Vec::new();
        let mut visited_dirs = HashSet::new();
        visited_dirs.insert(canon_docs.clone());
        watched.push(canon_docs.clone());
        let mut stack = vec![canon_docs];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            children.sort();
            for child in children {
                let Some(canon) = contained_path(canon_root, &child) else { continue };
                let Ok(meta) = fs::metadata(&canon) else { continue };
                if meta.is_dir() {
                    if let Some(name) = child.file_name().and_then(|n| n.to_str())
                        && SKIP_DIRS.contains(&name)
                    {
                        continue;
                    }
                    if visited_dirs.insert(canon.clone()) {
                        watched.push(canon.clone());
                        stack.push(canon);
                    }
                } else if meta.is_file()
                    && canon.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("md"))
                    && let Some(rel) = rel_slash(canon_root, &canon)
                {
                    let lower = rel.to_ascii_lowercase();
                    if ARCH_DOC_KEYWORDS.iter().any(|kw| lower.contains(kw)) {
                        found.push((rel, canon));
                    }
                }
            }
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        for (rel, canon) in found.into_iter().take(MAX_DOCS_IN_SUBDIR) {
            if !seen_canon.insert(canon.clone()) {
                continue;
            }
            if let Some(raw) = read_bounded_utf8(canon_root, &canon, MAX_DOC_BYTES) {
                watched.push(canon);
                let scrubbed = scrub_secrets(&raw).redacted_text;
                let title = heading_or_stem(&rel, &scrubbed);
                docs.push(RepoDoc { path: rel, title, content: scrubbed });
            }
        }
    }

    docs
}

#[derive(Clone, Copy)]
enum Lang {
    Rust,
    TsJs,
    Python,
    Go,
}

fn lang_for_ext(ext: &str) -> Option<Lang> {
    match ext.to_ascii_lowercase().as_str() {
        "rs" => Some(Lang::Rust),
        "ts" | "tsx" | "js" | "jsx" | "mjs" => Some(Lang::TsJs),
        "py" => Some(Lang::Python),
        "go" => Some(Lang::Go),
        _ => None,
    }
}

fn scan_source_symbols(canon_root: &Path, watched: &mut Vec<PathBuf>) -> (Vec<CodeSymbol>, usize) {
    let mut symbols = Vec::new();
    let mut scanned_files = 0usize;
    let mut visited_dirs = HashSet::new();
    let mut seen_files = HashSet::new();
    visited_dirs.insert(canon_root.to_path_buf());

    // Breadth-first traversal with sorted entries favors top-level & shallow source trees deterministically.
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(canon_root.to_path_buf());

    while let Some(dir) = queue.pop_front() {
        if scanned_files >= MAX_SOURCE_FILES || symbols.len() >= MAX_SYMBOLS {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            if scanned_files >= MAX_SOURCE_FILES || symbols.len() >= MAX_SYMBOLS {
                break;
            }
            if let Some(name) = child.file_name().and_then(|n| n.to_str())
                && (SKIP_DIRS.contains(&name) || (name.starts_with('.') && name != "."))
            {
                continue;
            }
            let Some(canon) = contained_path(canon_root, &child) else { continue };
            let Ok(meta) = fs::metadata(&canon) else { continue };
            if meta.is_dir() {
                if visited_dirs.insert(canon.clone()) {
                    if watched.len() < 400 {
                        watched.push(canon.clone());
                    }
                    queue.push_back(canon);
                }
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let Some(ext) = canon.extension().and_then(|e| e.to_str()) else { continue };
            let Some(lang) = lang_for_ext(ext) else { continue };
            if !seen_files.insert(canon.clone()) {
                continue;
            }
            let Some(rel) = rel_slash(canon_root, &canon) else { continue };
            let Some(source) = read_bounded_utf8(canon_root, &canon, MAX_SOURCE_BYTES) else { continue };
            watched.push(canon);
            scanned_files += 1;
            extract_symbols_from_source(lang, &rel, &source, &mut symbols);
        }
    }

    symbols.truncate(MAX_SYMBOLS);
    (symbols, scanned_files)
}

fn take_ident(s: &str) -> Option<&str> {
    let trimmed = s.trim_start();
    let mut end = 0;
    for (idx, ch) in trimmed.char_indices() {
        let valid = if idx == 0 {
            ch.is_ascii_alphabetic() || ch == '_'
        } else {
            ch.is_ascii_alphanumeric() || ch == '_'
        };
        if valid {
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    (end >= 2).then_some(&trimmed[..end])
}

fn clip_sig(line: &str) -> String {
    let clean = scrub_secrets(line.trim()).redacted_text;
    if clean.chars().count() <= 140 {
        clean
    } else {
        let mut cut: String = clean.chars().take(139).collect();
        cut.push('…');
        cut
    }
}

fn extract_quoted_route(line: &str, marker: &str) -> Option<String> {
    let idx = line.find(marker)?;
    let rest = line[idx + marker.len()..].trim_start();
    let quote = rest.chars().next()?;
    if !matches!(quote, '"' | '\'') {
        return None;
    }
    let after = &rest[quote.len_utf8()..];
    let end = after.find(quote)?;
    let route = &after[..end];
    if route.starts_with('/') && route.len() >= 2 && route.len() <= 120 {
        Some(route.to_string())
    } else {
        None
    }
}

fn extract_symbols_from_source(lang: Lang, rel_path: &str, source: &str, out: &mut Vec<CodeSymbol>) {
    let mut in_block_comment = false;
    for (idx, raw_line) in source.lines().enumerate() {
        if out.len() >= MAX_SYMBOLS {
            break;
        }
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if matches!(lang, Lang::Rust | Lang::TsJs | Lang::Go) {
            if in_block_comment {
                if trimmed.contains("*/") {
                    in_block_comment = false;
                }
                continue;
            }
            if trimmed.starts_with("/*") {
                if !trimmed.contains("*/") {
                    in_block_comment = true;
                }
                continue;
            }
            if trimmed.starts_with("//") {
                continue;
            }
        } else if trimmed.starts_with('#') {
            continue;
        }

        match lang {
            Lang::Rust => extract_rust_line(rel_path, line_no, trimmed, out),
            Lang::TsJs => extract_tsjs_line(rel_path, line_no, trimmed, out),
            Lang::Python => extract_python_line(rel_path, line_no, trimmed, out),
            Lang::Go => extract_go_line(rel_path, line_no, trimmed, out),
        }
    }
}

fn strip_rust_modifiers(mut s: &str) -> &str {
    loop {
        let before = s;
        if let Some(rest) = s.strip_prefix("pub") {
            let r = rest.trim_start();
            if let Some(inner) = r.strip_prefix('(')
                && let Some(close) = inner.find(')')
            {
                s = inner[close + 1..].trim_start();
            } else if rest.starts_with(char::is_whitespace) {
                s = r;
            }
        }
        for kw in ["async ", "const ", "unsafe ", "default "] {
            if let Some(rest) = s.strip_prefix(kw) {
                s = rest.trim_start();
            }
        }
        if let Some(rest) = s.strip_prefix("extern ") {
            let r = rest.trim_start();
            if let Some(after_q) = r.strip_prefix('"')
                && let Some(end_q) = after_q.find('"')
            {
                s = after_q[end_q + 1..].trim_start();
            } else {
                s = r;
            }
        }
        if s == before {
            break;
        }
    }
    s
}

fn extract_rust_line(rel_path: &str, line_no: usize, trimmed: &str, out: &mut Vec<CodeSymbol>) {
    if let Some(route) = extract_quoted_route(trimmed, ".route(") {
        out.push(CodeSymbol {
            name: route,
            kind: "route".into(),
            path: rel_path.into(),
            line: line_no,
            signature: clip_sig(trimmed),
        });
    }
    let body = strip_rust_modifiers(trimmed);
    let pairs = [
        ("struct ", "struct"),
        ("enum ", "enum"),
        ("trait ", "trait"),
        ("fn ", "fn"),
        ("type ", "type"),
        ("mod ", "mod"),
    ];
    for (prefix, kind) in pairs {
        if let Some(rest) = body.strip_prefix(prefix)
            && let Some(ident) = take_ident(rest)
            && ident != "tests"
        {
            out.push(CodeSymbol {
                name: ident.into(),
                kind: kind.into(),
                path: rel_path.into(),
                line: line_no,
                signature: clip_sig(trimmed),
            });
            return;
        }
    }
}

fn extract_tsjs_line(rel_path: &str, line_no: usize, trimmed: &str, out: &mut Vec<CodeSymbol>) {
    for marker in [".get(", ".post(", ".put(", ".delete(", ".patch("] {
        if let Some(route) = extract_quoted_route(trimmed, marker) {
            out.push(CodeSymbol {
                name: route,
                kind: "route".into(),
                path: rel_path.into(),
                line: line_no,
                signature: clip_sig(trimmed),
            });
            break;
        }
    }
    let mut s = trimmed;
    let exported = if let Some(rest) = s.strip_prefix("export ") {
        s = rest.trim_start();
        true
    } else {
        false
    };
    for kw in ["default ", "declare ", "abstract ", "async "] {
        if let Some(rest) = s.strip_prefix(kw) {
            s = rest.trim_start();
        }
    }
    let pairs = [
        ("function ", "fn"),
        ("class ", "class"),
        ("interface ", "interface"),
        ("type ", "type"),
        ("enum ", "enum"),
    ];
    for (prefix, kind) in pairs {
        if let Some(rest) = s.strip_prefix(prefix)
            && let Some(ident) = take_ident(rest)
        {
            out.push(CodeSymbol {
                name: ident.into(),
                kind: kind.into(),
                path: rel_path.into(),
                line: line_no,
                signature: clip_sig(trimmed),
            });
            return;
        }
    }
    if exported {
        for kw in ["const ", "let ", "var "] {
            if let Some(rest) = s.strip_prefix(kw)
                && let Some(ident) = take_ident(rest)
            {
                out.push(CodeSymbol {
                    name: ident.into(),
                    kind: "export".into(),
                    path: rel_path.into(),
                    line: line_no,
                    signature: clip_sig(trimmed),
                });
                return;
            }
        }
    }
}

fn extract_python_line(rel_path: &str, line_no: usize, trimmed: &str, out: &mut Vec<CodeSymbol>) {
    for marker in [".get(", ".post(", ".put(", ".delete(", ".route("] {
        if trimmed.starts_with('@')
            && let Some(route) = extract_quoted_route(trimmed, marker)
        {
            out.push(CodeSymbol {
                name: route,
                kind: "route".into(),
                path: rel_path.into(),
                line: line_no,
                signature: clip_sig(trimmed),
            });
            return;
        }
    }
    let s = trimmed.strip_prefix("async ").map(str::trim_start).unwrap_or(trimmed);
    if let Some(rest) = s.strip_prefix("def ")
        && let Some(ident) = take_ident(rest)
    {
        out.push(CodeSymbol {
            name: ident.into(),
            kind: "fn".into(),
            path: rel_path.into(),
            line: line_no,
            signature: clip_sig(trimmed),
        });
    } else if let Some(rest) = s.strip_prefix("class ")
        && let Some(ident) = take_ident(rest)
    {
        out.push(CodeSymbol {
            name: ident.into(),
            kind: "class".into(),
            path: rel_path.into(),
            line: line_no,
            signature: clip_sig(trimmed),
        });
    }
}

fn extract_go_line(rel_path: &str, line_no: usize, trimmed: &str, out: &mut Vec<CodeSymbol>) {
    if let Some(rest) = trimmed.strip_prefix("func ") {
        let rest = rest.trim_start();
        let after_recv = if let Some(inner) = rest.strip_prefix('(') {
            inner.find(')').map(|close| inner[close + 1..].trim_start()).unwrap_or(rest)
        } else {
            rest
        };
        if let Some(ident) = take_ident(after_recv) {
            out.push(CodeSymbol {
                name: ident.into(),
                kind: "fn".into(),
                path: rel_path.into(),
                line: line_no,
                signature: clip_sig(trimmed),
            });
        }
    } else if let Some(rest) = trimmed.strip_prefix("type ")
        && let Some(ident) = take_ident(rest)
    {
        let after = rest.trim_start()[ident.len()..].trim_start();
        let kind = if after.starts_with("struct") {
            "struct"
        } else if after.starts_with("interface") {
            "interface"
        } else {
            "type"
        };
        out.push(CodeSymbol {
            name: ident.into(),
            kind: kind.into(),
            path: rel_path.into(),
            line: line_no,
            signature: clip_sig(trimmed),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_symbols_across_rust_ts_python_and_go() {
        let mut syms = Vec::new();
        extract_symbols_from_source(
            Lang::Rust,
            "src/lib.rs",
            "pub struct Vault;\npub(crate) async fn sync_all() {}\napp.route(\"/api/context/pack\", post(pack));\n",
            &mut syms,
        );
        assert!(syms.iter().any(|s| s.name == "Vault" && s.kind == "struct" && s.line == 1));
        assert!(syms.iter().any(|s| s.name == "sync_all" && s.kind == "fn" && s.line == 2));
        assert!(syms.iter().any(|s| s.name == "/api/context/pack" && s.kind == "route" && s.line == 3));

        let mut ts = Vec::new();
        extract_symbols_from_source(
            Lang::TsJs,
            "web/app.ts",
            "export interface Pack {}\nexport const packVersion = 1;\nexport async function runRecall() {}\n",
            &mut ts,
        );
        assert!(ts.iter().any(|s| s.name == "Pack" && s.kind == "interface" && s.line == 1));
        assert!(ts.iter().any(|s| s.name == "packVersion" && s.kind == "export" && s.line == 2));
        assert!(ts.iter().any(|s| s.name == "runRecall" && s.kind == "fn" && s.line == 3));

        let mut py = Vec::new();
        extract_symbols_from_source(Lang::Python, "app.py", "@app.get(\"/health\")\nasync def check_health():\n    pass\nclass Engine:\n    pass\n", &mut py);
        assert!(py.iter().any(|s| s.name == "/health" && s.kind == "route" && s.line == 1));
        assert!(py.iter().any(|s| s.name == "check_health" && s.kind == "fn" && s.line == 2));
        assert!(py.iter().any(|s| s.name == "Engine" && s.kind == "class" && s.line == 4));

        let mut go = Vec::new();
        extract_symbols_from_source(Lang::Go, "main.go", "type Indexer struct{}\nfunc (i *Indexer) Recall() {}\n", &mut go);
        assert!(go.iter().any(|s| s.name == "Indexer" && s.kind == "struct" && s.line == 1));
        assert!(go.iter().any(|s| s.name == "Recall" && s.kind == "fn" && s.line == 2));
    }
}
