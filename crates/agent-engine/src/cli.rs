//! Subscription programs already installed on this computer: Claude Code, Codex, Gemini CLI and
//! OpenCode. Each runs in its documented headless JSON mode, in an empty private folder, with its
//! own file, shell and web tools taken away. Mercury's permissions stay the only way to act.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

use crate::decode::{Decoder, Format};
use crate::prompted::{Reader, conversation, instructions};
use crate::types::*;
use crate::wire::u;

/// Longest silence before a run is given up.
const SILENCE: Duration = Duration::from_secs(600);
const RUN: &str = "run-";
const LOOKUP: Duration = Duration::from_secs(40);
const DAY: Duration = Duration::from_secs(24 * 3600);

/// What a program may know about the person's setup: where its own sign-in lives and how to reach
/// the network. API keys and everything else in Mercury's environment stay out.
const PASSED: [&str; 30] = [
    "HOME", "USER", "LOGNAME", "LANG", "LC_ALL", "LC_CTYPE", "TMPDIR", "XDG_CONFIG_HOME", "XDG_DATA_HOME",
    "XDG_CACHE_HOME", "XDG_STATE_HOME", "XDG_RUNTIME_DIR", "CLAUDE_CONFIG_DIR", "CODEX_HOME", "GEMINI_CLI_HOME",
    "GROK_HOME", "ANTIGRAVITY_HOME",
    "HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY", "NO_PROXY", "https_proxy", "http_proxy", "all_proxy", "no_proxy",
    "SSL_CERT_FILE", "SSL_CERT_DIR", "NODE_EXTRA_CA_CERTS", "CODEX_CA_CERTIFICATE", "NIX_SSL_CERT_FILE",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Program {
    ClaudeCode,
    Codex,
    GeminiCli,
    OpenCode,
    GrokBuild,
    AntigravityCli,
}

impl Program {
    pub const ALL: [Self; 6] = [
        Self::ClaudeCode,
        Self::Codex,
        Self::GeminiCli,
        Self::OpenCode,
        Self::GrokBuild,
        Self::AntigravityCli,
    ];

    fn commands(self) -> &'static [&'static str] {
        match self {
            Self::ClaudeCode => &["claude"],
            Self::Codex => &["codex"],
            Self::GeminiCli => &["gemini"],
            Self::OpenCode => &["opencode"],
            Self::GrokBuild => &["grok"],
            Self::AntigravityCli => &["agy", "antigravity"],
        }
    }

    fn sign_in(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude auth login",
            Self::Codex => "codex login",
            Self::GeminiCli => "gemini",
            Self::OpenCode => "opencode auth login",
            Self::GrokBuild => "grok auth login",
            Self::AntigravityCli => "agy auth login",
        }
    }
}

/// Where these programs are installed. An app opened from the Dock does not get the shell's PATH.
pub fn search_path() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> =
        std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        let places = [
            ".local/bin", ".claude/local", ".npm-global/bin", ".bun/bin", ".opencode/bin", ".grok/bin",
            ".antigravity/bin", ".volta/bin", "Library/pnpm", ".local/share/pnpm",
        ];
        out.extend(places.iter().map(|place| home.join(place)));
        let versions = std::fs::read_dir(home.join(".nvm/versions/node")).into_iter().flatten().flatten();
        out.extend(versions.map(|version| version.path().join("bin")));
    }
    out.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    out.retain(|place| place.is_absolute());
    let mut seen = std::collections::HashSet::new();
    out.retain(|place| seen.insert(place.clone()));
    out
}

pub fn find(program: Program, places: &[PathBuf]) -> Option<PathBuf> {
    for name in program.commands() {
        if let Some(found) = places.iter().map(|place| place.join(name)).find(|path| runnable(path)) {
            return Some(found);
        }
    }
    None
}

#[cfg(unix)]
fn runnable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn runnable(path: &Path) -> bool {
    path.is_file()
}

/// Gemini CLI has no command for this. It writes the chosen sign-in to its settings.
fn gemini_signed_in(home: &Path) -> bool {
    std::fs::read(home.join(".gemini/settings.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|settings| settings["security"]["auth"]["selectedType"].is_string())
}

/// A crash leaves the folder of a run behind, with its instructions in it.
fn clear_old_runs(root: &Path) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let changed = entry.metadata().and_then(|found| found.modified());
        let old = changed.is_ok_and(|then| then.elapsed().is_ok_and(|age| age > DAY));
        if old && entry.file_name().to_string_lossy().starts_with(RUN) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

pub struct Cli {
    name: String,
    program: Program,
    binary: PathBuf,
    places: Vec<PathBuf>,
    /// Holds one private folder per run.
    root: PathBuf,
    /// Codex only: its model list with every tool removed.
    catalog: OnceCell<Value>,
}

struct Job {
    args: Vec<OsString>,
    env: Vec<(&'static str, OsString)>,
    input: String,
    folder: TempDir,
}

impl Job {
    fn file(&self, name: &str, content: &str) -> std::io::Result<PathBuf> {
        let path = self.folder.path().join(name);
        std::fs::write(&path, content)?;
        Ok(path)
    }

    fn args<const N: usize>(&mut self, args: [&str; N]) {
        self.args.extend(args.map(OsString::from));
    }

    fn pair(&mut self, flag: &str, value: impl Into<OsString>) {
        self.args.push(flag.into());
        self.args.push(value.into());
    }
}

/// Ends the program and everything it started, however the run ends.
struct Group {
    child: Child,
    /// Kept, because a program that has ended no longer tells its id while its helpers may still run.
    id: Option<u32>,
}

impl Group {
    fn end(&mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.id.take().and_then(|id| rustix::process::Pid::from_raw(id as i32)) {
            let kill = || rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
            #[allow(unused_mut, unused_variables)]
            let mut left = kill().is_ok();
            // On macOS a program that is being started at this moment misses the signal. It joins the
            // group within a few milliseconds, and the call fails once nobody in it can be ended.
            #[cfg(target_os = "macos")]
            for _ in 0..20 {
                if !left {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
                left = kill().is_ok();
            }
        }
        let _ = self.child.start_kill();
    }

    /// Waits for the program itself. A helper it leaves behind is ended, or it could hold the output open.
    async fn wait(&mut self) -> Option<i32> {
        let status = self.child.wait().await;
        self.end();
        status.ok().and_then(|status| status.code())
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.end();
    }
}

struct Ended {
    code: Option<i32>,
    /// The end of what it wrote to its error output.
    errors: String,
}

impl Cli {
    pub fn new(name: &str, program: Program, places: Vec<PathBuf>, root: &Path) -> Option<Self> {
        let binary = find(program, &places)?;
        clear_old_runs(root);
        Some(Self { name: name.into(), program, binary, places, root: root.into(), catalog: OnceCell::new() })
    }

    fn fail(&self, message: impl Into<String>, retryable: bool) -> EngineError {
        let message: String = message.into().trim().trim_end_matches('.').chars().take(500).collect();
        EngineError::Provider { provider: self.name.clone(), message, retryable }
    }

    fn unlisted(&self) -> EngineError {
        self.fail("this version does not list its models. Update it", false)
    }

    fn signed_out(&self) -> EngineError {
        EngineError::SignIn { provider: self.name.clone(), command: self.program.sign_in().into() }
    }

    /// These programs report most failures as prose.
    fn explain(&self, message: &str) -> EngineError {
        let lower = message.to_lowercase();
        let said = |words: &[&str]| words.iter().any(|word| lower.contains(word));
        if said(&["401", "unauthorized", "not logged in", "authentication_failed", "set an auth method", "/login", "oauth token"]) {
            return self.signed_out();
        }
        self.fail(if message.trim().is_empty() { "it stopped without an answer" } else { message }, false)
    }

    fn job(&self) -> Result<Job, EngineError> {
        let folder = std::fs::create_dir_all(&self.root)
            .and_then(|()| tempfile::Builder::new().prefix(RUN).tempdir_in(&self.root))
            .map_err(|error| self.fail(format!("its working folder could not be made: {error}"), false))?;
        Ok(Job { args: Vec::new(), env: Vec::new(), input: String::new(), folder })
    }

    fn spawn(&self, job: &Job) -> Result<Group, EngineError> {
        // The program may start `node` or its own helper from beside it.
        let beside = self.binary.parent().map(Path::to_owned);
        let path = std::env::join_paths(beside.into_iter().chain(self.places.iter().cloned())).unwrap_or_default();
        let mut command = Command::new(&self.binary);
        command
            .args(&job.args)
            .env_clear()
            .envs(PASSED.iter().filter_map(|name| Some((name, std::env::var_os(name)?))))
            .env("PATH", path)
            .env("TERM", "dumb")
            .env("NO_COLOR", "1")
            .envs(job.env.iter().map(|(name, value)| (name, value)))
            .current_dir(job.folder.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        command.process_group(0);
        let child = command.spawn();
        child.map(|child| Group { id: child.id(), child }).map_err(|error| self.fail(format!("it could not be started: {error}"), false))
    }

    /// Runs the program and hands every JSON line to `read` as it arrives.
    async fn execute(
        &self,
        job: &Job,
        cancel: &CancellationToken,
        mut read: impl FnMut(Value) -> Result<(), EngineError>,
    ) -> Result<Ended, EngineError> {
        let mut group = self.spawn(job)?;
        let mut stdin = group.child.stdin.take().expect("piped");
        let mut stdout = group.child.stdout.take().expect("piped");
        let mut stderr = group.child.stderr.take().expect("piped");
        let input = job.input.clone().into_bytes();
        // Written beside the reading, or a long prompt and a chatty program block each other.
        tokio::spawn(async move {
            let _ = stdin.write_all(&input).await;
        });
        let errors = tokio::spawn(async move {
            let mut kept = Vec::new();
            let mut chunk = [0; 4096];
            while let Ok(count @ 1..) = stderr.read(&mut chunk).await {
                kept.extend_from_slice(&chunk[..count]);
                let extra = kept.len().saturating_sub(4096);
                kept.drain(..extra);
            }
            String::from_utf8_lossy(&kept).into_owned()
        });
        let mut decoder = Decoder::new(Format::Lines);
        let mut chunk = vec![0; 16 * 1024];
        let mut code = None;
        loop {
            let count = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(EngineError::Cancelled),
                ended = group.wait(), if code.is_none() => {
                    code = Some(ended);
                    continue;
                }
                count = tokio::time::timeout(SILENCE, stdout.read(&mut chunk)) => match count {
                    Ok(count) => count.unwrap_or(0),
                    Err(_) => return Err(self.fail("it stopped responding", true)),
                }
            };
            decoder.push(&chunk[..count]);
            if decoder.overflowed() {
                return Err(self.fail("it sent a line that is too large", false));
            }
            let mut line = decoder.next();
            if count == 0 {
                line = decoder.finish();
            }
            while let Some(text) = line {
                // Update notices and the like are not JSON.
                if let Ok(event) = serde_json::from_str(&text) {
                    read(event)?;
                }
                line = decoder.next();
            }
            if count == 0 {
                break;
            }
        }
        let code = match code {
            Some(code) => code,
            None => tokio::select! {
                _ = cancel.cancelled() => return Err(EngineError::Cancelled),
                code = group.wait() => code,
            },
        };
        let errors = tokio::time::timeout(Duration::from_secs(1), errors).await;
        let errors = errors.ok().and_then(Result::ok).unwrap_or_default();
        Ok(Ended { code, errors })
    }

    /// Runs a short lookup that prints everything at once.
    async fn lookup(&self, args: &[&str], input: &str) -> Result<(Option<i32>, String), EngineError> {
        let mut job = self.job()?;
        job.args = args.iter().map(OsString::from).collect();
        let mut group = self.spawn(&job)?;
        let mut stdin = group.child.stdin.take().expect("piped");
        let mut stdout = group.child.stdout.take().expect("piped");
        drop(group.child.stderr.take());
        let work = async {
            let _ = stdin.write_all(input.as_bytes()).await;
            drop(stdin);
            let mut out = Vec::new();
            let (code, _) = tokio::join!(group.wait(), stdout.read_to_end(&mut out));
            (code, String::from_utf8_lossy(&out).into_owned())
        };
        tokio::time::timeout(LOOKUP, work).await.map_err(|_| self.fail("it did not answer in time", true))
    }

    /// Asks the program itself whether someone is signed in. Never starts a sign-in.
    async fn signed_in(&self) -> Result<bool, EngineError> {
        Ok(match self.program {
            Program::ClaudeCode => {
                let (_, out) = self.lookup(&["auth", "status"], "").await?;
                serde_json::from_str::<Value>(&out).is_ok_and(|status| status["loggedIn"] == true)
            }
            Program::Codex => self.lookup(&["login", "status"], "").await?.0 == Some(0),
            Program::GeminiCli => {
                let home = std::env::var_os("GEMINI_CLI_HOME").or_else(|| std::env::var_os("HOME"));
                home.is_some_and(|home| gemini_signed_in(Path::new(&home)))
            }
            // It offers models without an account.
            Program::OpenCode => true,
            Program::GrokBuild | Program::AntigravityCli => {
                let (code, out) = self.lookup(&["auth", "status"], "").await?;
                if let Ok(status) = serde_json::from_str::<Value>(&out) {
                    status["loggedIn"] == true || status["authenticated"] == true
                } else {
                    code == Some(0)
                }
            }
        })
    }

    async fn catalog(&self) -> Result<&Value, EngineError> {
        self.catalog
            .get_or_try_init(|| async {
                let (_, out) = self.lookup(&["debug", "models"], "").await?;
                let mut catalog: Value = serde_json::from_str(&out).unwrap_or_default();
                let models = catalog.get_mut("models").and_then(Value::as_array_mut);
                let models = models.filter(|list| list.iter().all(Value::is_object));
                for model in models.ok_or_else(|| self.unlisted())? {
                    for (field, value) in [
                        ("apply_patch_tool_type", Value::Null),
                        ("shell_type", json!("disabled")),
                        ("tool_mode", Value::Null),
                        ("experimental_supported_tools", json!([])),
                        ("supports_search_tool", json!(false)),
                        ("multi_agent_version", Value::Null),
                    ] {
                        model[field] = value;
                    }
                }
                Ok(catalog)
            })
            .await
    }

    async fn names(&self) -> Result<Vec<String>, EngineError> {
        let names: Vec<String> = match self.program {
            Program::ClaudeCode => {
                let ask = json!({ "type": "control_request", "request_id": "models", "request": { "subtype": "initialize" } });
                let args = [
                    "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--tools",
                    "", "--strict-mcp-config", "--setting-sources", "", "--disable-slash-commands",
                    "--no-session-persistence",
                ];
                let (_, out) = self.lookup(&args, &format!("{ask}\n")).await?;
                out.lines()
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                    .filter(|event| event["type"] == "control_response")
                    .flat_map(|event| event["response"]["response"]["models"].as_array().cloned().unwrap_or_default())
                    // The exact model, because an alias moves to another one with an update.
                    .filter_map(|model| {
                        model["resolvedModel"].as_str().or_else(|| model["value"].as_str()).map(str::to_owned)
                    })
                    .collect()
            }
            Program::Codex => {
                let models = self.catalog().await?["models"].as_array().cloned().unwrap_or_default();
                let listed = models.iter().filter(|model| model["visibility"] == "list");
                listed.filter_map(|model| model["slug"].as_str().map(str::to_owned)).collect()
            }
            Program::GeminiCli => {
                let (_, out) = self.lookup(&["models", "list", "-o", "json"], "").await?;
                let models: Vec<Value> = serde_json::from_str(&out).unwrap_or_default();
                models.iter().filter_map(|model| model["id"].as_str().map(str::to_owned)).collect()
            }
            Program::OpenCode => {
                let (_, out) = self.lookup(&["models"], "").await?;
                let line = |line: &str| line.contains('/') && !line.contains(char::is_whitespace);
                out.lines().map(str::trim).filter(|text| line(text)).map(str::to_owned).collect()
            }
            Program::GrokBuild | Program::AntigravityCli => {
                let (_, out) = self.lookup(&["models", "--json"], "").await?;
                if let Ok(Value::Array(models)) = serde_json::from_str::<Value>(&out) {
                    models
                        .iter()
                        .filter_map(|m| {
                            m.as_str()
                                .or_else(|| m["id"].as_str())
                                .or_else(|| m["slug"].as_str())
                                .or_else(|| m["name"].as_str())
                                .map(str::to_owned)
                        })
                        .collect()
                } else {
                    out.lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty() && !l.contains(char::is_whitespace) && !l.starts_with('{'))
                        .map(str::to_owned)
                        .collect()
                }
            }
        };
        let mut out = Vec::new();
        for name in names {
            if !out.contains(&name) {
                out.push(name);
            }
        }
        if out.is_empty() {
            return Err(self.unlisted());
        }
        Ok(out)
    }

    async fn prepare(&self, request: &ChatRequest) -> Result<Job, EngineError> {
        let mut job = self.job()?;
        let broken = |error: std::io::Error| self.fail(format!("its working folder is not writable: {error}"), false);
        let effort = crate::openai::effort(request.effort);
        let system = job.file("instructions.md", &instructions(&request.system, &request.tools)).map_err(broken)?;
        job.input = conversation(&request.messages);
        match self.program {
            Program::ClaudeCode => {
                job.args([
                    "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
                    "--include-partial-messages", "--strict-mcp-config", "--disable-slash-commands",
                    "--no-session-persistence", "--no-chrome",
                ]);
                job.pair("--tools", "");
                job.pair("--setting-sources", "");
                job.pair("--model", &request.model);
                job.pair("--system-prompt-file", system);
                if let Some(effort) = effort {
                    job.pair("--effort", effort);
                }
                let mut content = vec![json!({ "type": "text", "text": job.input })];
                for block in request.messages.iter().flat_map(|message| &message.blocks) {
                    if let Block::Image { media_type, data } = block {
                        content.push(json!({ "type": "image", "source": { "type": "base64", "media_type": media_type, "data": data } }));
                    }
                }
                let message = json!({ "type": "user", "message": { "role": "user", "content": content } });
                job.input = format!("{message}\n");
                job.env = [
                    "CLAUDE_CODE_DISABLE_REFUSAL_FALLBACK",
                    "CLAUDE_CODE_DISABLE_MODEL_ACCESS_FALLBACK",
                    "CLAUDE_CODE_DISABLE_LEGACY_MODEL_REMAP",
                ]
                .map(|name| (name, "1".into()))
                .into();
            }
            Program::Codex => {
                let catalog = job.file("models.json", &self.catalog().await?.to_string()).map_err(broken)?;
                job.args([
                    "exec", "--json", "--ephemeral", "--skip-git-repo-check", "--ignore-user-config", "--ignore-rules",
                    "--sandbox", "read-only",
                ]);
                job.pair("-m", &request.model);
                let quoted = |path: &Path| json!(path.to_string_lossy()).to_string();
                job.pair("-c", format!("model_catalog_json={}", quoted(&catalog)));
                job.pair("-c", format!("model_instructions_file={}", quoted(&system)));
                if let Some(effort) = effort {
                    job.pair("-c", format!("model_reasoning_effort={effort:?}"));
                }
                for setting in [
                    "web_search=\"disabled\"",
                    "approval_policy=\"never\"",
                    "skills.include_instructions=false",
                    "skills.bundled.enabled=false",
                    "project_doc_max_bytes=0",
                ] {
                    job.pair("-c", setting);
                }
                for feature in [
                    "shell_tool", "unified_exec", "view_image", "multi_agent", "apps", "plugins", "image_generation",
                    "goals", "browser_use", "browser_use_external", "in_app_browser", "computer_use", "hooks",
                    "sleep_tool", "tool_suggest", "skill_mcp_dependency_install",
                ] {
                    job.pair("-c", format!("features.{feature}=false"));
                }
                job.args(["-"]);
            }
            Program::GeminiCli => {
                let settings = json!({
                    "tools": { "core": [] },
                    "mcp": { "allowed": [] },
                    "mcpServers": {},
                    "skills": { "enabled": false },
                    "hooksConfig": { "enabled": false },
                    "privacy": { "usageStatisticsEnabled": false },
                    "telemetry": { "enabled": false },
                    "general": { "enableAutoUpdate": false, "enableAutoUpdateNotification": false },
                });
                let settings = job.file("settings.json", &settings.to_string()).map_err(broken)?;
                let policy = "[[rule]]\ntoolName = \"*\"\ndecision = \"deny\"\npriority = 999\n";
                let policy = job.file("policy.toml", policy).map_err(broken)?;
                job.args(["-p", "", "-o", "stream-json", "--skip-trust", "-e", "none"]);
                job.pair("-m", &request.model);
                job.pair("--admin-policy", policy);
                job.env = vec![
                    ("GEMINI_CLI_SYSTEM_SETTINGS_PATH", settings.into()),
                    ("GEMINI_SYSTEM_MD", system.into()),
                ];
            }
            Program::OpenCode => {
                let config = json!({
                    "share": "disabled",
                    "autoupdate": false,
                    "agent": { "mercury": {
                        "mode": "primary",
                        "prompt": format!("{{file:{}}}", system.display()),
                        "permission": { "*": "deny" },
                    }},
                });
                job.args(["run", "--pure", "--format", "json", "--title", "Mercury", "--agent", "mercury"]);
                job.pair("-m", &request.model);
                job.pair("--dir", job.folder.path().as_os_str().to_owned());
                job.env = vec![
                    ("OPENCODE_CONFIG_CONTENT", config.to_string().into()),
                    ("OPENCODE_DISABLE_PROJECT_CONFIG", "1".into()),
                    ("OPENCODE_DB", ":memory:".into()),
                ];
            }
            Program::GrokBuild => {
                job.args(["-p", "--output-format", "stream-json", "--no-tools"]);
                job.pair("--model", &request.model);
                job.pair("--system-prompt-file", system);
                if let Some(effort) = effort {
                    job.pair("--effort", effort);
                }
            }
            Program::AntigravityCli => {
                job.args(["run", "--json", "--no-tools"]);
                job.pair("--model", &request.model);
                job.pair("--system-prompt-file", system);
                if let Some(effort) = effort {
                    job.pair("--effort", effort);
                }
            }
        }
        Ok(job)
    }
}

/// What a run has said so far.
#[derive(Default)]
struct Progress {
    model: String,
    usage: Usage,
    stop: Option<Stop>,
    spoke: bool,
    finished: bool,
    /// The latest failure the program mentioned. It counts only if no answer follows.
    trouble: String,
}

/// One event of a program, reduced to what matters here.
enum Said {
    Nothing,
    Text(String),
    Thinking(String),
    /// It reached for a tool of its own although it was given none.
    Acted(String),
    Failed(EngineError),
}

impl Progress {
    /// For programs that send each message whole and in order. Nothing else keeps them apart.
    fn message(&mut self, text: &Value) -> Said {
        let gap = if std::mem::replace(&mut self.spoke, true) { "\n\n" } else { "" };
        Said::Text(format!("{gap}{}", text.as_str().unwrap_or_default()))
    }
}

impl Cli {
    /// These programs may move to another model on their own. Its answer is never passed off as
    /// one from the model the person chose.
    fn switched(&self, from: &str, to: &str) -> Said {
        let message = format!("it answered with {to} instead of {from}. Try again or choose another model");
        Said::Failed(self.fail(message, false))
    }

    fn read(&self, event: &Value, progress: &mut Progress) -> Said {
        let kind = event["type"].as_str().unwrap_or_default();
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        match self.program {
            Program::ClaudeCode => match kind {
                "system" if event["subtype"] == "init" => {
                    let has = |field: &str| event[field].as_array().is_none_or(|list| !list.is_empty());
                    if has("tools") || has("mcp_servers") {
                        return Said::Acted("its own tools".into());
                    }
                }
                "system" if ["model_refusal_fallback", "model_fallback"].iter().any(|kind| event["subtype"] == *kind) => {
                    return self.switched(&progress.model, event["fallback_model"].as_str().unwrap_or("another model"));
                }
                "system" if event["subtype"] == "api_retry" && event["error"] == "authentication_failed" => {
                    return Said::Failed(self.signed_out());
                }
                "rate_limit_event" if event["rate_limit_info"]["status"] == "rejected" => {
                    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
                    let seconds = u(&event["rate_limit_info"]["resetsAt"]).saturating_sub(now).max(1);
                    return Said::Failed(EngineError::RateLimited { provider: self.name.clone(), seconds });
                }
                "stream_event" => {
                    let delta = &event["event"]["delta"];
                    match delta["type"].as_str() {
                        Some("text_delta") => return Said::Text(text(&delta["text"])),
                        Some("thinking_delta") => return Said::Thinking(text(&delta["thinking"])),
                        _ => {}
                    }
                }
                "result" => {
                    if event["is_error"] == true {
                        return Said::Failed(self.explain(event["result"].as_str().unwrap_or_default()));
                    }
                    let seen = &event["usage"];
                    let cached = u(&seen["cache_read_input_tokens"]);
                    progress.usage = Usage {
                        input: u(&seen["input_tokens"]) + cached + u(&seen["cache_creation_input_tokens"]),
                        output: u(&seen["output_tokens"]),
                        cached,
                    };
                    progress.stop = match event["stop_reason"].as_str() {
                        Some("max_tokens") => Some(Stop::MaxTokens),
                        Some("refusal") => Some(Stop::Refused),
                        _ => None,
                    };
                    progress.finished = true;
                }
                _ => {}
            },
            Program::Codex => match kind {
                "item.started" | "item.updated" | "item.completed" => {
                    let item = &event["item"];
                    match item["type"].as_str().unwrap_or_default() {
                        "agent_message" if kind == "item.completed" => return progress.message(&item["text"]),
                        "reasoning" if kind == "item.completed" => return Said::Thinking(text(&item["text"])),
                        "error" => {
                            let message = text(&item["message"]);
                            if let Some((from, to)) = message.strip_prefix("model rerouted: ").and_then(|both| both.split_once(" -> ")) {
                                return self.switched(from, to.split(' ').next().unwrap_or(to));
                            }
                            progress.trouble = message;
                        }
                        "agent_message" | "reasoning" | "todo_list" => {}
                        other => return Said::Acted(other.into()),
                    }
                }
                "turn.completed" => {
                    let seen = &event["usage"];
                    progress.usage = Usage {
                        input: u(&seen["input_tokens"]),
                        output: u(&seen["output_tokens"]),
                        cached: u(&seen["cached_input_tokens"]),
                    };
                    progress.finished = true;
                }
                // Also used while it is still reconnecting.
                "error" => progress.trouble = text(&event["message"]),
                "turn.failed" => {
                    let message = event["error"]["message"].as_str().unwrap_or(&progress.trouble);
                    return Said::Failed(self.explain(message));
                }
                _ => {}
            },
            Program::GeminiCli => match kind {
                "message" if event["role"] == "assistant" => return Said::Text(text(&event["content"])),
                "tool_use" | "tool_result" => return Said::Acted(text(&event["tool_name"])),
                "error" => progress.trouble = text(&event["message"]),
                "result" if event["status"] == "success" => {
                    let seen = &event["stats"];
                    // It lists the chosen model without output when another one took over.
                    let wrote = |model: &Value| u(&model["output_tokens"]) > 0;
                    let chosen = &seen["models"][&progress.model];
                    let mut others = seen["models"].as_object().into_iter().flatten();
                    if chosen.is_object() && !wrote(chosen) && let Some((other, _)) = others.find(|(_, model)| wrote(model)) {
                        return self.switched(&progress.model, other);
                    }
                    progress.usage = Usage {
                        input: u(&seen["input_tokens"]),
                        output: u(&seen["output_tokens"]),
                        cached: u(&seen["cached"]),
                    };
                    progress.finished = true;
                }
                "result" => {
                    let message = event["error"]["message"].as_str().unwrap_or(&progress.trouble);
                    return Said::Failed(self.explain(message));
                }
                _ => {}
            },
            Program::OpenCode => match kind {
                "text" => return progress.message(&event["part"]["text"]),
                "reasoning" => return Said::Thinking(text(&event["part"]["text"])),
                "tool_use" => return Said::Acted(text(&event["part"]["tool"])),
                "step_finish" => {
                    let seen = &event["part"]["tokens"];
                    let cached = u(&seen["cache"]["read"]);
                    progress.usage += Usage {
                        input: u(&seen["input"]) + cached + u(&seen["cache"]["write"]),
                        output: u(&seen["output"]) + u(&seen["reasoning"]),
                        cached,
                    };
                    if event["part"]["reason"] == "length" {
                        progress.stop = Some(Stop::MaxTokens);
                    }
                    progress.finished = true;
                }
                "error" => {
                    let error = &event["error"];
                    let message = error["data"]["message"].as_str().or(error["name"].as_str()).unwrap_or_default();
                    return Said::Failed(self.explain(message));
                }
                _ => {}
            },
            Program::GrokBuild | Program::AntigravityCli => match kind {
                "text" | "delta" | "text_delta" => {
                    let piece = event["text"].as_str().or_else(|| event["content"].as_str()).unwrap_or_default();
                    if !piece.is_empty() {
                        return Said::Text(piece.to_owned());
                    }
                }
                "message" if event["role"] == "assistant" => {
                    return Said::Text(text(&event["content"]));
                }
                "thinking" | "reasoning" => {
                    return Said::Thinking(
                        event["text"].as_str().or_else(|| event["thinking"].as_str()).unwrap_or_default().to_owned(),
                    );
                }
                "tool_use" | "tool_call" | "tool_result" => {
                    let name = event["tool_name"]
                        .as_str()
                        .or_else(|| event["name"].as_str())
                        .unwrap_or("its own tools");
                    return Said::Acted(name.to_owned());
                }
                "error" => {
                    let msg = event["message"]
                        .as_str()
                        .or_else(|| event["error"]["message"].as_str())
                        .unwrap_or(&progress.trouble);
                    return Said::Failed(self.explain(msg));
                }
                "result" | "done" => {
                    if event["is_error"] == true || event["status"] == "error" {
                        let msg = event["error"]["message"]
                            .as_str()
                            .or_else(|| event["result"].as_str())
                            .unwrap_or(&progress.trouble);
                        return Said::Failed(self.explain(msg));
                    }
                    let seen = &event["usage"];
                    progress.usage = Usage {
                        input: u(&seen["input_tokens"]),
                        output: u(&seen["output_tokens"]),
                        cached: u(&seen["cached_input_tokens"]),
                    };
                    if event["stop_reason"] == "max_tokens" {
                        progress.stop = Some(Stop::MaxTokens);
                    } else if event["stop_reason"] == "refusal" {
                        progress.stop = Some(Stop::Refused);
                    }
                    progress.finished = true;
                }
                _ => {}
            },
        }
        Said::Nothing
    }
}

#[async_trait]
impl Provider for Cli {
    fn name(&self) -> &str {
        &self.name
    }

    /// The program runs here, but it sends every question to its provider.
    fn on_device(&self) -> bool {
        false
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        if !self.signed_in().await? {
            return Err(self.signed_out());
        }
        let info = |model: String| ModelInfo {
            label: format!("{} · {model}", self.name),
            provider: self.name.clone(),
            model,
            on_device: false,
            tools: true,
            images: self.program == Program::ClaudeCode,
        };
        Ok(self.names().await?.into_iter().map(info).collect())
    }

    async fn stream(
        &self,
        request: &ChatRequest,
        sink: &(dyn Fn(Delta) + Send + Sync),
        cancel: &CancellationToken,
    ) -> Result<Turn, EngineError> {
        if request.model.is_empty() || request.model.starts_with('-') {
            return Err(EngineError::UnknownModel { provider: self.name.clone(), model: request.model.clone() });
        }
        let pictures = request.messages.iter().flat_map(|message| &message.blocks);
        if self.program != Program::ClaudeCode && pictures.into_iter().any(|b| matches!(b, Block::Image { .. })) {
            return Err(self.fail("it cannot be shown images here. Choose another model or remove the image", false));
        }
        let job = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(EngineError::Cancelled),
            job = self.prepare(request) => job?,
        };
        let mut reader = Reader::new(!request.tools.is_empty());
        let mut thinking = String::new();
        let mut progress = Progress { model: request.model.clone(), ..Progress::default() };
        let ended = self
            .execute(&job, cancel, |event| {
                match self.read(&event, &mut progress) {
                    Said::Nothing => {}
                    Said::Text(piece) => {
                        let shown = reader.push(&piece);
                        if !shown.is_empty() {
                            sink(Delta::Text(shown));
                        }
                    }
                    Said::Thinking(piece) => {
                        thinking.push_str(&piece);
                        sink(Delta::Thinking(piece));
                    }
                    Said::Acted(tool) => {
                        let message = format!("it tried to use {tool}, which Mercury does not allow. The run was stopped");
                        return Err(self.fail(message, false));
                    }
                    Said::Failed(error) => return Err(error),
                }
                Ok(())
            })
            .await?;
        if !progress.finished || ended.code != Some(0) {
            if self.program == Program::GeminiCli && ended.code == Some(41) {
                return Err(self.signed_out());
            }
            let last = ended.errors.lines().map(str::trim).rfind(|line| !line.is_empty()).unwrap_or_default();
            return Err(self.explain(if progress.trouble.is_empty() { last } else { &progress.trouble }));
        }
        let (answer, held) = reader.finish();
        if !held.is_empty() {
            sink(Delta::Text(held));
        }
        let mut blocks = Vec::new();
        if !thinking.is_empty() {
            blocks.push(Block::Thinking { text: thinking, signature: String::new() });
        }
        let called = answer.iter().any(|block| matches!(block, Block::ToolUse { .. }));
        blocks.extend(answer);
        let stop = progress.stop.unwrap_or(if called { Stop::ToolUse } else { Stop::End });
        Ok(Turn { blocks, stop, usage: progress.usage })
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[tokio::test]
    async fn gemini_cli_lists_models_and_its_sign_in_is_read_from_its_settings() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!gemini_signed_in(dir.path()));
        std::fs::create_dir(dir.path().join(".gemini")).unwrap();
        for (settings, signed_in) in [
            (r#"{"ui":{}}"#, false),
            (r#"{"security":{"auth":{"selectedType":"oauth-personal"}}}"#, true),
        ] {
            std::fs::write(dir.path().join(".gemini/settings.json"), settings).unwrap();
            assert_eq!(gemini_signed_in(dir.path()), signed_in);
        }

        let program = dir.path().join("gemini");
        std::fs::write(&program, "#!/bin/sh\necho '[{\"id\":\"a\"},{\"id\":\"b\"},{\"id\":\"a\"}]'\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cli = Cli::new("Gemini CLI", Program::GeminiCli, vec![dir.path().to_owned()], dir.path()).unwrap();
        assert_eq!(cli.names().await.unwrap(), ["a", "b"]);
    }

    #[tokio::test]
    async fn grok_build_and_antigravity_cli_discover_list_and_stream_without_own_tools() {
        let dir = tempfile::tempdir().unwrap();
        let script = r#"#!/bin/sh
if [ "$1" = "auth" ] && [ "$2" = "status" ]; then
  echo '{"loggedIn":true}'
  exit 0
fi
if [ "$1" = "models" ]; then
  echo '[{"id":"model-a"},{"id":"model-b"}]'
  exit 0
fi
echo '{"type":"text","text":"Hello from CLI"}'
echo '{"type":"result","usage":{"input_tokens":5,"output_tokens":3}}'
"#;
        for (bin, name, prog) in [
            ("grok", "Grok Build", Program::GrokBuild),
            ("agy", "Antigravity CLI", Program::AntigravityCli),
        ] {
            let path = dir.path().join(bin);
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            let cli = Cli::new(name, prog, vec![dir.path().to_owned()], dir.path()).unwrap();
            let models = cli.models().await.unwrap();
            assert_eq!(models.len(), 2);
            assert_eq!(models[0].label, format!("{name} · model-a"));
            let req = ChatRequest {
                model: "model-a".into(),
                system: "Be brief.".into(),
                messages: vec![Message::text(Role::User, "Hi")],
                tools: vec![],
                effort: Effort::Auto,
                max_tokens: 128,
            };
            let turn = cli.stream(&req, &|_| {}, &CancellationToken::new()).await.unwrap();
            assert_eq!(turn.blocks, vec![Block::Text { text: "Hello from CLI".into() }]);
            assert_eq!(turn.usage.output, 3);
        }

        // Verify fallback binary name `antigravity` also resolves for AntigravityCli.
        let dir2 = tempfile::tempdir().unwrap();
        let alt = dir2.path().join("antigravity");
        std::fs::write(&alt, "#!/bin/sh\necho '{\"type\":\"tool_use\",\"tool_name\":\"shell\"}'\n").unwrap();
        std::fs::set_permissions(&alt, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cli = Cli::new("Antigravity CLI", Program::AntigravityCli, vec![dir2.path().to_owned()], dir2.path()).unwrap();
        let req = ChatRequest {
            model: "gemini-2.5-pro".into(),
            system: String::new(),
            messages: vec![Message::text(Role::User, "Hi")],
            tools: vec![],
            effort: Effort::Auto,
            max_tokens: 64,
        };
        let err = cli.stream(&req, &|_| {}, &CancellationToken::new()).await.unwrap_err().to_string();
        assert!(err.contains("Mercury does not allow"), "got: {err}");
    }
}
