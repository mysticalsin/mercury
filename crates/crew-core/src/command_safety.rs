//! Read-only shell command classification, folder-scoped script approvals (`Always allow <script> here`),
//! prompt-injection taint resets, and duplicate approval suppression (Agently 0.1.61–0.1.65 parity).

use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::fields::{Edit, Id, Line, Text, parse};
use crate::module::{Action, Module};
use crate::{Ctx, Entry, Result, now, valid};

pub static MODULE: Module = Module {
    name: "command_safety",
    actions: &[
        Action { name: "always_allow.add", run: |ctx, data| Ok(add_always_allow(ctx, parse(data)?)?.view()) },
        Action {
            name: "always_allow.remove",
            run: |ctx, data| remove_always_allow(ctx, parse(data)?).map(|()| Value::Null),
        },
    ],
    ..Module::NONE
};

/// Path segments that are NEVER eligible for automatic read-only execution or always-allow scoping.
const SENSITIVE_SEGMENTS: &[&str] = &[
    ".ssh",
    ".aws",
    ".gnupg",
    ".kube",
    ".docker",
    ".claude",
    ".codex",
    ".opencode",
    ".grok",
    ".rain",
    ".netrc",
    ".npmrc",
    ".pypirc",
    ".env",
    "keychains",
    "keychain",
    "keys",
    "credentials",
    "secrets",
    "tokens",
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
    "mercury-vault-key",
];

const SENSITIVE_PREFIXES: &[&str] = &[".env.", "id_rsa", "id_ed25519", "id_ecdsa"];

const ALWAYS_READ_ONLY_CMDS: &[&str] = &[
    "date",
    "whoami",
    "pwd",
    "uname",
    "id",
    "hostname",
    "echo",
    "printf",
    "true",
    "false",
    "ls",
    "cat",
    "head",
    "tail",
    "wc",
    "grep",
    "egrep",
    "fgrep",
    "rg",
    "sort",
    "uniq",
    "cut",
    "tr",
    "stat",
    "file",
    "basename",
    "dirname",
    "realpath",
    "readlink",
    "du",
    "df",
    "which",
    "type",
];

/// Normalize a path lexically without touching the filesystem (never resolves symlinks outside allowed roots).
pub fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !out.is_absolute() {
                    out.push("..");
                }
            }
            Component::Normal(part) => out.push(part),
        }
    }
    out
}

/// Returns true if any component of `path` touches a known secret/credential directory or file.
pub fn is_sensitive_path(path: &Path) -> bool {
    let normalized = normalize_lexical(path);
    let raw = normalized.to_string_lossy().to_lowercase();
    if raw == "/etc/shadow" || raw == "/etc/passwd" || raw.starts_with("/opt/antigravity/tokens") {
        return true;
    }
    let mut prev = String::new();
    for comp in normalized.components() {
        let Component::Normal(os) = comp else { continue };
        let part = os.to_string_lossy().to_lowercase();
        if SENSITIVE_SEGMENTS.contains(&part.as_str()) {
            return true;
        }
        if SENSITIVE_PREFIXES.iter().any(|p| part.starts_with(p)) {
            return true;
        }
        if prev == ".config" && matches!(part.as_str(), "gh" | "gcloud" | "op" | "stripe" | "vercel") {
            return true;
        }
        prev = part;
    }
    false
}

fn expand_tilde(raw: &str, home: Option<&Path>) -> Option<PathBuf> {
    if raw == "~" {
        return home.map(Path::to_path_buf);
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        return home.map(|h| h.join(rest));
    }
    if raw.starts_with('~') {
        // `~otheruser` is never auto-allowed.
        return None;
    }
    Some(PathBuf::from(raw))
}

fn has_glob_or_brace(raw: &str) -> bool {
    raw.bytes().any(|b| matches!(b, b'*' | b'?' | b'[' | b']' | b'{' | b'}'))
}

/// Resolves real symlinks on disk when the path (or an existing ancestor) exists.
fn canonical_if_exists(path: &Path) -> Option<PathBuf> {
    if let Ok(real) = std::fs::canonicalize(path) {
        return Some(real);
    }
    for ancestor in path.ancestors().skip(1) {
        if let Ok(real_parent) = std::fs::canonicalize(ancestor)
            && let Ok(rest) = path.strip_prefix(ancestor)
        {
            return Some(normalize_lexical(&real_parent.join(rest)));
        }
    }
    None
}

fn resolve_checked_path(raw: &str, cwd: &Path, allowed_dirs: &[PathBuf], home: Option<&Path>) -> Option<PathBuf> {
    if raw.is_empty() || raw.contains('\0') || has_glob_or_brace(raw) {
        return None;
    }
    let expanded = expand_tilde(raw, home)?;
    if expanded.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    let joined = if expanded.is_absolute() { expanded } else { cwd.join(expanded) };
    let normalized = normalize_lexical(&joined);
    if !normalized.is_absolute() || is_sensitive_path(&normalized) {
        return None;
    }
    let lexical_allowed = allowed_dirs.iter().any(|root| {
        let root_norm = normalize_lexical(root);
        !is_sensitive_path(&root_norm) && normalized.starts_with(&root_norm)
    });
    if !lexical_allowed {
        return None;
    }
    // If the target or its parent exists on disk, verify no symlink escapes allowed_dirs or enters a sensitive path.
    if let Some(real) = canonical_if_exists(&normalized) {
        if is_sensitive_path(&real) {
            return None;
        }
        let real_allowed = allowed_dirs.iter().any(|root| {
            let root_real = canonical_if_exists(root).unwrap_or_else(|| normalize_lexical(root));
            !is_sensitive_path(&root_real) && real.starts_with(&root_real)
        });
        if !real_allowed {
            return None;
        }
    }
    Some(normalized)
}

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Word(String),
    Pipe,
    And,
}

/// Strictly tokenize a shell command for read-only / script classification.
/// Rejects redirects, command/variable substitution, backticks, subshells, braces, `;`, `||`, `&`, newlines, NULs, and unclosed quotes.
fn tokenize_strict(command: &str) -> Option<Vec<Token>> {
    if command.is_empty() || command.contains('\n') || command.contains('\r') || command.contains('\0') {
        return None;
    }
    let chars: Vec<char> = command.chars().collect();
    let mut i = 0;
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_word = false;

    while i < chars.len() {
        let ch = chars[i];
        match ch {
            ' ' | '\t' => {
                if in_word {
                    tokens.push(Token::Word(std::mem::take(&mut current)));
                    in_word = false;
                }
                i += 1;
            }
            '\'' => {
                in_word = true;
                i += 1;
                let mut closed = false;
                while i < chars.len() {
                    if chars[i] == '\'' {
                        closed = true;
                        i += 1;
                        break;
                    }
                    current.push(chars[i]);
                    i += 1;
                }
                if !closed {
                    return None;
                }
            }
            '"' => {
                in_word = true;
                i += 1;
                let mut closed = false;
                while i < chars.len() {
                    let c = chars[i];
                    if c == '"' {
                        closed = true;
                        i += 1;
                        break;
                    }
                    // Refuse any `$` (including `$VAR`, `$(...)`, `${...}`) or backtick inside double quotes.
                    if c == '`' || c == '$' {
                        return None;
                    }
                    if c == '\\' {
                        if i + 1 >= chars.len() {
                            return None;
                        }
                        current.push(chars[i + 1]);
                        i += 2;
                        continue;
                    }
                    current.push(c);
                    i += 1;
                }
                if !closed {
                    return None;
                }
            }
            '\\' => {
                if i + 1 >= chars.len() {
                    return None;
                }
                in_word = true;
                current.push(chars[i + 1]);
                i += 2;
            }
            '|' => {
                if in_word {
                    tokens.push(Token::Word(std::mem::take(&mut current)));
                    in_word = false;
                }
                if i + 1 < chars.len() && chars[i + 1] == '|' {
                    return None; // Refuse `||`
                }
                tokens.push(Token::Pipe);
                i += 1;
            }
            '&' => {
                if in_word {
                    tokens.push(Token::Word(std::mem::take(&mut current)));
                    in_word = false;
                }
                if i + 1 < chars.len() && chars[i + 1] == '&' {
                    tokens.push(Token::And);
                    i += 2;
                } else {
                    return None; // Refuse background `&` or `&>`
                }
            }
            // Refuse redirects, chaining, subshells, brace expansion, and variable/command expansion.
            ';' | '>' | '<' | '`' | '$' | '(' | ')' | '{' | '}' => return None,
            // Refuse unquoted shell globs (`cat .e*`, `cat .[e]nv`, `cat .env?`).
            '*' | '?' | '[' | ']' => return None,
            _ => {
                in_word = true;
                current.push(ch);
                i += 1;
            }
        }
    }
    if in_word {
        tokens.push(Token::Word(current));
    }
    if tokens.is_empty() { None } else { Some(tokens) }
}

fn check_single_read_stage(args: &[String], cwd: &Path, allowed_dirs: &[PathBuf], home: Option<&Path>) -> bool {
    let Some((cmd, rest)) = args.split_first() else {
        return false;
    };
    let name = Path::new(cmd).file_name().and_then(|s| s.to_str()).unwrap_or(cmd);
    if cmd.contains('/') && !matches!(cmd.as_str(), "/bin/ls" | "/bin/cat" | "/bin/date" | "/usr/bin/head" | "/usr/bin/tail" | "/usr/bin/wc" | "/usr/bin/grep" | "/usr/bin/find" | "/usr/bin/sed" | "/usr/bin/whoami") {
        return false;
    }

    match name {
        "sed" => {
            // Only allow read-only `sed -n ...` without `-i`, `--in-place`, `-f`, `w`, `e`, or `s///e`.
            let mut has_quiet = false;
            let mut expect_expr = false;
            let mut saw_script = false;
            for arg in rest {
                if expect_expr {
                    if !is_safe_sed_expr(arg) {
                        return false;
                    }
                    expect_expr = false;
                    saw_script = true;
                    continue;
                }
                if arg == "-n" || arg == "--quiet" || arg == "--silent" {
                    has_quiet = true;
                } else if arg == "-e" {
                    expect_expr = true;
                } else if arg.starts_with('-') {
                    return false;
                } else if !saw_script {
                    if !is_safe_sed_expr(arg) {
                        return false;
                    }
                    saw_script = true;
                } else if resolve_checked_path(arg, cwd, allowed_dirs, home).is_none() {
                    return false;
                }
            }
            has_quiet && saw_script && !expect_expr
        }
        "find" => {
            // Refuse destructive or execution flags (`-exec`, `-execdir`, `-ok`, `-delete`, `-fprint`, `-fprintf`, `-fls`).
            let mut path_phase = true;
            for arg in rest {
                if matches!(
                    arg.as_str(),
                    "-L"
                        | "-H"
                        | "-follow"
                        | "-exec"
                        | "-execdir"
                        | "-ok"
                        | "-okdir"
                        | "-delete"
                        | "-fprint"
                        | "-fprint0"
                        | "-fprintf"
                        | "-fls"
                ) {
                    return false;
                }
                if arg.starts_with('-') || arg == "!" || arg == "(" || arg == ")" {
                    path_phase = false;
                    continue;
                }
                if path_phase && resolve_checked_path(arg, cwd, allowed_dirs, home).is_none() {
                    return false;
                }
            }
            true
        }
        other if ALWAYS_READ_ONLY_CMDS.contains(&other) => {
            // Validate every path-like argument stays inside allowed_dirs and avoids sensitive paths.
            check_read_cmd_args(other, rest, cwd, allowed_dirs, home)
        }
        _ => false,
    }
}

fn is_safe_sed_expr(expr: &str) -> bool {
    if expr.is_empty() || expr.len() > 120 {
        return false;
    }
    // Allow simple line-range print expressions like `1,20p`, `5p`, `10,30p`.
    expr.bytes().all(|b| b.is_ascii_digit() || matches!(b, b',' | b'p' | b'$' | b' '))
        && expr.trim_end().ends_with('p')
}

fn is_dangerous_flag(cmd: &str, arg: &str) -> bool {
    // Reject output-writing, file-loading, or preprocessor flags, including combined short forms (`-o/tmp/x`, `-f/etc/passwd`).
    if matches!(arg, "-o" | "--output" | "--pre" | "-f" | "--file")
        || arg.starts_with("--output=")
        || arg.starts_with("--pre=")
        || arg.starts_with("--file=")
        || (arg.starts_with("-o") && arg.len() > 2 && cmd == "sort")
        || (arg.starts_with("-f") && arg.len() > 2 && matches!(cmd, "grep" | "egrep" | "fgrep" | "rg" | "file"))
    {
        return true;
    }
    // `tail -f` / `-F` / `--follow` blocks forever and is never safe for non-interactive read-only execution.
    if cmd == "tail"
        && (matches!(arg, "-f" | "-F" | "--follow")
            || arg.starts_with("--follow=")
            || (!arg.starts_with("--") && arg.starts_with('-') && arg[1..].contains(['f', 'F'])))
    {
        return true;
    }
    false
}

fn check_read_cmd_args(cmd: &str, rest: &[String], cwd: &Path, allowed_dirs: &[PathBuf], home: Option<&Path>) -> bool {
    // Commands that don't take file paths at all (only flags/strings).
    if matches!(cmd, "date" | "whoami" | "pwd" | "uname" | "id" | "hostname" | "echo" | "printf" | "true" | "false" | "which" | "type") {
        // Still reject explicit references to sensitive paths in echo/printf just in case, though read-only.
        return !rest.iter().any(|a| a.starts_with('/') && is_sensitive_path(Path::new(a)));
    }
    let mut skip_next = false;
    let mut saw_pattern = !matches!(cmd, "grep" | "egrep" | "fgrep" | "rg");
    let mut end_of_flags = false;
    for arg in rest {
        if skip_next {
            skip_next = false;
            continue;
        }
        if !end_of_flags && arg == "--" {
            end_of_flags = true;
            continue;
        }
        if !end_of_flags && arg.starts_with('-') {
            if is_dangerous_flag(cmd, arg) {
                return false;
            }
            if matches!(arg.as_str(), "-n" | "-c" | "-e" | "-m" | "-A" | "-B" | "-C" | "-d" | "-t" | "-g" | "--glob") {
                if arg == "-e" {
                    saw_pattern = true;
                }
                skip_next = true;
            }
            continue;
        }
        if !saw_pattern {
            saw_pattern = true;
            continue;
        }
        if matches!(cmd, "tr" | "cut" | "basename" | "dirname") && !arg.contains('/') && !arg.starts_with('.') {
            continue;
        }
        if resolve_checked_path(arg, cwd, allowed_dirs, home).is_none() {
            return false;
        }
    }
    true
}

/// Classify whether a shell command is strictly read-only and scoped inside `allowed_dirs`
/// (with optional leading `cd <allowed_dir> && <read-only pipeline>`).
///
/// Mirrors Agently 0.1.63 / 0.1.65:
/// - Auto-allows safe read-only commands (`date`, `ls`, `cat`, `head -20`, `tail`, `wc`, `grep`, `rg`,
///   `whoami`, `sed -n '1,2p'`, read-only `find`, pipelines, and `cd <allowed> && ...`).
/// - Always refuses `git`, mutating commands, redirects, substitutions, `env`/`printenv`, and any sensitive path.
pub fn is_safe_read_command(command: &str, cwd: &Path, allowed_dirs: &[PathBuf]) -> bool {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    is_safe_read_command_with_home(command, cwd, allowed_dirs, home.as_deref())
}

pub fn is_safe_read_command_with_home(
    command: &str,
    cwd: &Path,
    allowed_dirs: &[PathBuf],
    home: Option<&Path>,
) -> bool {
    let cwd_norm = normalize_lexical(cwd);
    if !cwd_norm.is_absolute() || is_sensitive_path(&cwd_norm) {
        return false;
    }
    let cwd_allowed = allowed_dirs.iter().any(|r| {
        let rn = normalize_lexical(r);
        !is_sensitive_path(&rn) && cwd_norm.starts_with(&rn)
    });
    if !cwd_allowed {
        return false;
    }
    let Some(tokens) = tokenize_strict(command.trim()) else {
        return false;
    };

    // Split on `&&`: only allow at most one leading `cd <dir> && <pipeline>`.
    let mut clauses: Vec<Vec<&Token>> = vec![Vec::new()];
    for tok in &tokens {
        if *tok == Token::And {
            clauses.push(Vec::new());
        } else if let Some(last) = clauses.last_mut() {
            last.push(tok);
        }
    }
    if clauses.iter().any(Vec::is_empty) || clauses.len() > 2 {
        return false;
    }

    let mut effective_cwd = cwd_norm;
    let pipeline_tokens = if clauses.len() == 2 {
        // First clause MUST be `cd <single_allowed_dir>` with no pipes.
        if clauses[0].len() != 2 {
            return false;
        }
        let (Token::Word(cmd), Token::Word(dir)) = (clauses[0][0], clauses[0][1]) else {
            return false;
        };
        if cmd != "cd" {
            return false;
        }
        let Some(next_cwd) = resolve_checked_path(dir, &effective_cwd, allowed_dirs, home) else {
            return false;
        };
        effective_cwd = next_cwd;
        &clauses[1]
    } else {
        &clauses[0]
    };

    // Split pipeline on `|`.
    let mut stages: Vec<Vec<String>> = vec![Vec::new()];
    for tok in pipeline_tokens {
        match tok {
            Token::Pipe => stages.push(Vec::new()),
            Token::Word(w) => {
                if let Some(last) = stages.last_mut() {
                    last.push(w.clone());
                }
            }
            Token::And => return false,
        }
    }
    if stages.iter().any(Vec::is_empty) {
        return false;
    }
    stages.iter().all(|stage| check_single_read_stage(stage, &effective_cwd, allowed_dirs, home))
}

fn is_safe_script_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.'))
}

/// Recognizes a single, non-chained project script eligible for folder-scoped
/// `Always allow <script> here` (Agently 0.1.65).
///
/// Refuses chained (`&&`, `;`, `||`), piped (`|`), redirected (`>`, `<`), or arbitrary shell commands.
pub fn extract_project_script(command: &str) -> Option<String> {
    let tokens = tokenize_strict(command.trim())?;
    if tokens.iter().any(|t| !matches!(t, Token::Word(_))) {
        return None;
    }
    let words: Vec<&str> = tokens
        .iter()
        .filter_map(|t| match t {
            Token::Word(w) => Some(w.as_str()),
            _ => None,
        })
        .collect();
    match words.as_slice() {
        ["npm", "test"] => Some("npm test".into()),
        ["npm", "run", script] if is_safe_script_name(script) => Some(format!("npm run {script}")),
        ["pnpm", "test"] => Some("pnpm test".into()),
        ["pnpm", "build"] => Some("pnpm build".into()),
        ["pnpm", "lint"] => Some("pnpm lint".into()),
        ["pnpm", "typecheck"] => Some("pnpm typecheck".into()),
        ["pnpm", "run", script] if is_safe_script_name(script) => Some(format!("pnpm run {script}")),
        ["yarn", "test"] => Some("yarn test".into()),
        ["yarn", "build"] => Some("yarn build".into()),
        ["yarn", "lint"] => Some("yarn lint".into()),
        ["yarn", "typecheck"] => Some("yarn typecheck".into()),
        ["yarn", "run", script] if is_safe_script_name(script) => Some(format!("yarn run {script}")),
        ["bun", "test"] => Some("bun test".into()),
        ["bun", "run", script] if is_safe_script_name(script) => Some(format!("bun run {script}")),
        ["cargo", sub @ ("test" | "check" | "clippy" | "build" | "fmt")] => Some(format!("cargo {sub}")),
        ["pytest"] => Some("pytest".into()),
        ["go", "test"] | ["go", "test", "./..."] => Some("go test".into()),
        ["make", target] if is_safe_script_name(target) => Some(format!("make {target}")),
        ["just", target] if is_safe_script_name(target) => Some(format!("just {target}")),
        _ => None,
    }
}

/// Mark a job as having ingested external/untrusted content (web page, Brain memory, or connected app).
/// Agently 0.1.61: once a chat reads external content, automatic script/command allowances reset for that chat.
pub fn mark_tainted(job: &mut Entry, source: &str) {
    if !job.has("tainted") {
        job.set("tainted", true).set("taintSource", source);
    }
}

/// Returns true if this job or any earlier job in the same thread read external content.
pub fn thread_tainted(ctx: &Ctx, job: &Entry) -> Result<bool> {
    let marked = |job: &Entry| job.has("tainted") || job.has("readOutside") || job.has("outsideWords");
    if marked(job) {
        return Ok(true);
    }
    let thread = job.text("thread");
    if thread.is_empty() {
        return Ok(false);
    }
    for other in ctx.all("job")? {
        if other.text("thread") == thread && marked(&other) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AddAlwaysAllow {
    agent: Id,
    folder: Text<1, 1024>,
    script: Line,
}

fn validate_folder(folder: &str) -> Result<String> {
    let path = Path::new(folder.trim());
    valid(path.is_absolute(), "Choose an absolute project folder path.")?;
    let normalized = normalize_lexical(path);
    valid(!is_sensitive_path(&normalized), "Sensitive folders cannot be always-allowed.")?;
    Ok(normalized.to_string_lossy().into_owned())
}

/// Rules are kept only where commands can run at all, which is nowhere in what ships. Even there
/// a rule runs nothing by itself: [`crate::computer`] asks for its own fingerprinted allowance.
fn commands_on(ctx: &Ctx) -> bool {
    ctx.config.commands && ctx.config.at_desk(&ctx.actor)
}

fn add_always_allow(ctx: &Ctx, p: AddAlwaysAllow) -> Result<Entry> {
    crate::require(commands_on(ctx), 403, crate::computer::NO_COMMANDS)?;
    let agent = ctx.own(&p.agent, "agent")?;
    valid(agent.scope == "private" && !agent.has("archived"), "Choose one of your active private agents.")?;
    let folder = validate_folder(&p.folder)?;
    let canonical = extract_project_script(&p.script)
        .ok_or_else(|| crate::Error::new(422, "Only a single project script can be always-allowed here."))?;

    for existing in ctx.all("alwaysAllow")? {
        if existing.owner == ctx.actor
            && existing.text("agent") == agent.id
            && existing.text("folder") == folder
            && existing.text("script") == canonical
        {
            return Ok(existing);
        }
    }

    ctx.create(
        "alwaysAllow",
        json!({
            "agent": agent.id,
            "agentName": agent.text("name"),
            "folder": folder,
            "script": canonical,
            "addedAt": now(),
        }),
        "private",
    )
}

fn remove_always_allow(ctx: &Ctx, p: Edit) -> Result<()> {
    let entry = ctx.own_at(&p.id, "alwaysAllow", p.version.0)?;
    ctx.delete(&entry)
}

/// Checks whether `(agent, folder, command)` is covered by an owner-scoped `alwaysAllow` rule
/// AND the current chat has NOT been tainted by external content.
pub fn matches_always_allow(ctx: &Ctx, job: &Entry, agent_id: &str, folder: &Path, command: &str) -> Result<bool> {
    if !commands_on(ctx) || job.has("room") || job.scope != "private" || thread_tainted(ctx, job)? {
        return Ok(false);
    }
    let Some(script) = extract_project_script(command) else {
        return Ok(false);
    };
    let folder_norm = normalize_lexical(folder);
    if !folder_norm.is_absolute() || is_sensitive_path(&folder_norm) {
        return Ok(false);
    }
    let folder_str = folder_norm.to_string_lossy();
    for rule in ctx.all("alwaysAllow")? {
        if rule.owner == ctx.actor
            && rule.text("agent") == agent_id
            && rule.text("folder") == folder_str
            && rule.text("script") == script
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Canonical deduplication key for a command approval request in a given folder.
pub fn command_dedupe_key(agent_id: &str, folder: &Path, command: &str) -> String {
    let folder_norm = normalize_lexical(folder);
    let compact: Vec<&str> = command.split_whitespace().collect();
    format!("{}|{}|{}", agent_id, folder_norm.to_string_lossy(), compact.join(" "))
}

/// Returns true if an identical command approval is already waiting in the same thread
/// (Agently 0.1.65: two requests for the same command do not pop up two prompts at once).
pub fn has_pending_command_ask(ctx: &Ctx, thread_id: &str, dedupe_key: &str) -> Result<bool> {
    for job in ctx.all("job")? {
        if job.text("thread") == thread_id
            && job.text("status") == "waiting"
            && job.text("wait") == "approval"
            && job.text("commandKey") == dedupe_key
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed() -> Vec<PathBuf> {
        vec![PathBuf::from("/Users/alice/projects/app"), PathBuf::from("/Users/alice")]
    }

    #[test]
    fn allows_safe_read_only_commands_and_pipelines() {
        let cwd = Path::new("/Users/alice/projects/app");
        let dirs = allowed();
        let home = Some(Path::new("/Users/alice"));
        for cmd in [
            "date",
            "whoami",
            "ls -la",
            "ls | head -20",
            "cat README.md | wc -l",
            "head -n 20 src/main.rs",
            "tail -n 50 Cargo.toml",
            "grep -n TODO src/lib.rs",
            "rg --files src",
            "sed -n '1,2p' README.md",
            "find src -name '*.rs'",
            "cd /Users/alice/projects/app && ls -la | head -20",
            "cd ~/projects/app && cat README.md",
        ] {
            assert!(is_safe_read_command_with_home(cmd, cwd, &dirs, home), "expected safe: {cmd}");
        }
    }

    #[test]
    fn refuses_mutating_git_redirects_substitutions_and_sensitive_paths() {
        let cwd = Path::new("/Users/alice/projects/app");
        let dirs = allowed();
        let home = Some(Path::new("/Users/alice"));
        for cmd in [
            "git status",
            "git diff",
            "rm README.md",
            "mv a b",
            "env",
            "printenv",
            "sed -i 's/a/b/' README.md",
            "find src -delete",
            "find src -exec rm {} ;",
            "ls > out.txt",
            "cat README.md >> out.txt",
            "echo $(whoami)",
            "echo `date`",
            "ls; rm -rf /",
            "ls || whoami",
            "cat ~/.ssh/id_rsa",
            "cat /Users/alice/.aws/credentials",
            "ls /Users/alice/.claude",
            "ls /Users/alice/.codex",
            "ls /Users/alice/.opencode",
            "ls /Users/alice/.grok",
            "ls /Users/alice/.rain",
            "cat /Users/alice/Library/Keychains/login.keychain-db",
            "cat .env",
            "cat .env.production",
            "cat /etc/passwd",
            "cd /etc && cat hosts",
            "cd ../../etc && ls",
            "cat ../../../etc/passwd",
            "security find-generic-password",
            "npm test",
            "cargo test",
        ] {
            assert!(!is_safe_read_command_with_home(cmd, cwd, &dirs, home), "expected refused: {cmd}");
        }
    }

    #[test]
    fn extracts_single_project_scripts_only() {
        assert_eq!(extract_project_script("npm test").as_deref(), Some("npm test"));
        assert_eq!(extract_project_script("npm run build").as_deref(), Some("npm run build"));
        assert_eq!(extract_project_script("pnpm test").as_deref(), Some("pnpm test"));
        assert_eq!(extract_project_script("pnpm run typecheck").as_deref(), Some("pnpm run typecheck"));
        assert_eq!(extract_project_script("cargo test").as_deref(), Some("cargo test"));
        assert_eq!(extract_project_script("pytest").as_deref(), Some("pytest"));
        assert_eq!(extract_project_script("go test ./...").as_deref(), Some("go test"));
        assert_eq!(extract_project_script("make test").as_deref(), Some("make test"));

        // Chained, piped, redirected, or non-script commands are NEVER eligible.
        assert_eq!(extract_project_script("npm test && rm -rf /"), None);
        assert_eq!(extract_project_script("cargo test | tee out.log"), None);
        assert_eq!(extract_project_script("npm test > log.txt"), None);
        assert_eq!(extract_project_script("npm run $(evil)"), None);
        assert_eq!(extract_project_script("rm -rf dist"), None);
        assert_eq!(extract_project_script("git push"), None);
    }

    #[test]
    fn refuses_double_quoted_env_vars_globs_braces_combined_flags_follow_and_symlink_escapes() {
        let cwd = Path::new("/Users/alice/projects/app");
        let dirs = allowed();
        let home = Some(Path::new("/Users/alice"));
        for cmd in [
            r#"echo "$STRIPE_API_KEY""#,
            r#"cat "$HOME/.ssh/id_rsa""#,
            "cat .e*",
            "cat .env?",
            "cat .[e]nv",
            "cat .e{n,x}v",
            "sort -o/tmp/pwned README.md",
            "grep -f/etc/passwd README.md",
            "rg --pre=/bin/sh TODO src",
            "tail -f README.md",
            "tail -F README.md",
            "tail --follow README.md",
            "(ls)",
        ] {
            assert!(!is_safe_read_command_with_home(cmd, cwd, &dirs, home), "expected refused: {cmd}");
        }

        // A real symlink inside an allowed directory pointing outside must be refused.
        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            let secret = outside.path().join("secret.txt");
            std::fs::write(&secret, "top-secret").unwrap();
            let workspace = tempfile::tempdir().unwrap();
            let link = workspace.path().join("notes.txt");
            std::os::unix::fs::symlink(&secret, &link).unwrap();
            let allowed_roots = vec![workspace.path().to_path_buf()];
            assert!(
                !is_safe_read_command_with_home("cat notes.txt", workspace.path(), &allowed_roots, None),
                "symlink escaping allowed_dirs must be refused"
            );
        }
    }
}
