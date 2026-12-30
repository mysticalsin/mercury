//! `local-brain` CLI:
//! - `local-brain serve`   : Start Mercury: the interface, its API and MCP over HTTP
//! - `local-brain crew`    : Start the agent workspace on loopback
//! - `local-brain server`  : Start a server for a company, with its own sign-in
//! - `local-brain mcp`     : Start the zero-config stdio MCP server for Claude Desktop, Claude Code & Cursor
//! - `local-brain brain-mcp` : Let a local client read one workspace's approved shared knowledge and skills
//! - `local-brain init`    : Create a vault in any folder
//! - `local-brain connect` : 1-click auto-configure Claude Desktop, Claude Code, Cursor, or Windsurf
//! - `local-brain doctor`  : Inspect vault health, unlinked mentions, and detected MCP / local LLM status
//! - `local-brain admin`   : Accounts of a server: first owner, links, people and sessions

use std::path::PathBuf;
use std::time::Duration;

use clap::{Parser, Subcommand};
use crew_core::brain_mcp::BrainServer;
use local_brain_server::crew::launch::{self, Mercury};
use local_brain_server::{admin, door, telemetry};
use mcp_server::connect::{detect_clients, install_client_config};
use workspace_core::WorkspaceVault;
use workspace_core::tenant::DeploymentMode;

#[derive(Parser)]
#[command(
    name = "local-brain",
    version,
    about = "Mercury by Rain: a private workspace of AI agents, notes and meetings on your computer"
)]
struct Cli {
    /// Folder with your notes [default: ~/Mercury]
    #[arg(long, global = true, env = "MERCURY_VAULT")]
    vault: Option<PathBuf>,

    /// Log format (`pretty` or `json` for SIEM ingestion)
    #[arg(long, global = true, env = "MERCURY_LOG_FORMAT")]
    log_format: Option<String>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Start Mercury and print the address to open
    Serve {
        #[arg(long, env = "MERCURY_HOST", default_value = "127.0.0.1")]
        host: String,
        #[arg(long, env = "MERCURY_PORT", default_value_t = 47200)]
        port: u16,
        /// Deployment mode: `local`, `on-prem`, or `saas`
        #[arg(long, env = "MERCURY_MODE", default_value = "local")]
        mode: String,
        /// Optional static web UI dist directory
        #[arg(long, env = "MERCURY_UI_DIR")]
        ui_dir: Option<PathBuf>,
    },
    /// Start the agent workspace on loopback. Prints one JSON line with the address to open
    Crew(launch::Flags),
    /// Container healthcheck probe (exits 0 when HTTP 2xx)
    Healthcheck {
        #[arg(long, default_value = "http://127.0.0.1:47200/healthz")]
        url: String,
    },
    /// Verify cryptographic WORM audit hash chain for a tenant (exits non-zero on tamper)
    AuditVerify {
        /// Path to workspace SQLite database
        #[arg(long)]
        db: Option<PathBuf>,
        /// Tenant ID to verify
        #[arg(long, default_value = "tnt_local")]
        tenant: String,
    },
    /// Export WORM audit events for SIEM ingestion (`jsonl` or `csv`)
    AuditExport {
        #[arg(long)]
        db: Option<PathBuf>,
        #[arg(long, default_value = "tnt_local")]
        tenant: String,
        #[arg(long, default_value = "jsonl")]
        format: String,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Export a selective single-tenant backup snapshot with SHA-256 checksum
    TenantBackup {
        #[arg(long)]
        db: Option<PathBuf>,
        #[arg(long)]
        tenant: String,
        #[arg(long, default_value = "local@mercury.internal")]
        actor: String,
        #[arg(long)]
        output: PathBuf,
    },
    /// Restore a selective single-tenant backup snapshot (verifying SHA-256 checksum)
    TenantRestore {
        #[arg(long)]
        db: Option<PathBuf>,
        #[arg(long)]
        tenant: String,
        #[arg(long, default_value = "local@mercury.internal")]
        actor: String,
        #[arg(long)]
        input: PathBuf,
    },
    /// Start the native stdio MCP server for Claude Desktop, Claude Code, Cursor, or Windsurf
    Mcp,
    /// Read-only stdio MCP server over one agent workspace's approved shared knowledge
    BrainMcp {
        /// Existing local workspace database
        #[arg(long)]
        db: PathBuf,
        /// Trusted local workspace owner or admin
        #[arg(long)]
        user: String,
        /// One workspace ID
        #[arg(long)]
        workspace: String,
        /// Allow this trusted local client to read approved workspace knowledge and skills
        #[arg(long, required = true)]
        shared_read_only: bool,
    },
    /// Create a vault in the chosen folder
    Init {
        #[arg(long, default_value = "Mercury")]
        name: String,
    },
    /// Build a fast, cited Hindsight context pack from local memory and optional git repos
    Recall {
        /// Query or topic to recall context for
        query: String,
        /// Target prompt token budget (clamped 256..=16000)
        #[arg(long, default_value_t = 4000)]
        budget: usize,
        /// Maximum evidence items (clamped 1..=40)
        #[arg(long, default_value_t = 12)]
        max_items: usize,
        /// Optional domain filter (e.g. engineering, product, finance)
        #[arg(long)]
        domain: Option<String>,
        /// Output format: markdown, xml, or json
        #[arg(long, default_value = "markdown")]
        format: String,
        /// Optional local git repositories to inspect read-only
        #[arg(long = "repo")]
        repos: Vec<PathBuf>,
        /// Optional output file path (writes private file instead of stdout)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Disable entity-graph expansion
        #[arg(long)]
        no_graph: bool,
        /// Optional workspace SQLite database to merge approved Brain items
        #[arg(long)]
        db: Option<PathBuf>,
        /// Optional workspace ID (used with --db)
        #[arg(long)]
        workspace: Option<String>,
    },
    /// Synthesize a cited Hindsight reflection brief (facts, decisions, contradictions, open risks)
    Reflect {
        /// Topic or question to reflect on
        topic: String,
        /// Target prompt token budget (clamped 256..=16000)
        #[arg(long, default_value_t = 4000)]
        budget: usize,
        /// Optional domain filter
        #[arg(long)]
        domain: Option<String>,
        /// Optional local git repositories to inspect read-only
        #[arg(long = "repo")]
        repos: Vec<PathBuf>,
        /// Optional output file path (writes private file instead of stdout)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Output full ReflectBrief as pretty JSON
        #[arg(long)]
        json: bool,
        /// Optional workspace SQLite database to merge approved Brain items
        #[arg(long)]
        db: Option<PathBuf>,
        /// Optional workspace ID (used with --db)
        #[arg(long)]
        workspace: Option<String>,
    },
    /// Manage isolated parallel git worktrees (list, create, diff, remove)
    Worktree {
        #[command(subcommand)]
        action: WorktreeAction,
    },
    /// 1-click plug-and-play install into claude-desktop, claude-code, cursor, or windsurf
    Connect {
        client: String,
        /// Print an opt-in read-only auto-context hook config snippet without modifying any files
        #[arg(long)]
        hook_snippet: bool,
    },
    /// Print vault diagnostics, detected MCP clients, and local Ollama / LM Studio availability
    Doctor,
    /// Start a server that several people sign in to. Prints one JSON line with its address
    Server(door::Flags),
    /// Accounts of a server you run: first owner, links, people and sessions
    Admin(admin::Admin),
    /// Backups of a server you run: make one, list them, check the newest
    Backup(admin::Backup),
    /// Put a backup of a server back, with the server stopped
    Restore(admin::Restore),
}

#[derive(Subcommand)]
enum WorktreeAction {
    /// List all worktrees for a local git repository
    List {
        #[arg(long)]
        repo: PathBuf,
    },
    /// Create an isolated worktree under <repo>/.mercury-worktrees/
    Create {
        #[arg(long)]
        repo: PathBuf,
        #[arg(long)]
        branch: String,
        #[arg(long)]
        base: Option<String>,
        /// Optional query to inject a Hindsight Context Pack into .mercury-context.md
        #[arg(long)]
        context_query: Option<String>,
    },
    /// Output structured JSON diff for a worktree path
    Diff {
        #[arg(long)]
        path: PathBuf,
    },
    /// Remove a managed worktree inside <repo>/.mercury-worktrees/
    Remove {
        #[arg(long)]
        repo: PathBuf,
        #[arg(long)]
        path: PathBuf,
        #[arg(long)]
        force: bool,
    },
}

fn current_binary_path() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "local-brain".into())
}

/// Standard output belongs to the address line and to the stdio MCP protocol.
fn init_logs(log_format: Option<&str>) {
    if log_format.is_some_and(|f| f.eq_ignore_ascii_case("json")) {
        telemetry::init_logging(log_format);
    } else {
        local_brain_server::diagnostics::start(std::io::stderr);
    }
}

fn main() {
    // Before anything else: as a reading process it does nothing but read files.
    local_brain_server::answer_if_reading_files();
    if let Err(why) = program() {
        eprintln!("{}", plain(why.as_ref()));
        std::process::exit(1);
    }
}

/// Why a command failed, as a sentence and not as the program holds it.
fn plain(why: &(dyn std::error::Error + Send + Sync + 'static)) -> String {
    match why.downcast_ref::<std::io::Error>().map(std::io::Error::kind) {
        Some(std::io::ErrorKind::AddrInUse) => "That port is already in use. Choose another one with --port.".into(),
        _ => why.to_string(),
    }
}

#[tokio::main]
async fn program() -> launch::Outcome {
    let cli = Cli::parse();
    #[cfg(feature = "desk")]
    let vault = cli.vault.clone();
    let vault_dir = cli.vault.unwrap_or_else(launch::default_vault);
    let log_format = cli.log_format.clone();
    let bin = current_binary_path();

    // A test copy never opens the notes of the everyday one, also when no folder was named.
    let open = |name: &str| -> Result<WorkspaceVault, Box<dyn std::error::Error + Send + Sync>> {
        workspace_core::state::keep_apart(&vault_dir)?;
        if vault_dir.is_file() {
            return Err(format!("{} is a file, not a folder. Name a folder.", vault_dir.display()).into());
        }
        Ok(WorkspaceVault::open_or_init(&vault_dir, name)?)
    };

    match cli.command.unwrap_or(Commands::Serve {
        host: std::env::var("MERCURY_HOST").unwrap_or_else(|_| "127.0.0.1".into()),
        port: std::env::var("MERCURY_PORT").ok().and_then(|v| v.parse().ok()).unwrap_or(47200),
        mode: std::env::var("MERCURY_MODE").unwrap_or_else(|_| "local".into()),
        ui_dir: std::env::var_os("MERCURY_UI_DIR").map(PathBuf::from),
    }) {
        // Built for a server: `crew` is desktop-only.
        #[cfg(not(feature = "desk"))]
        Commands::Crew(_) => {
            eprintln!("This build of Mercury runs a server only. Use `local-brain server` or `local-brain serve --mode on-prem`.");
            std::process::exit(2);
        }
        #[cfg(feature = "desk")]
        Commands::Crew(flags) => {
            init_logs(log_format.as_deref());
            launch::run(flags, vault).await?;
        }
        Commands::Healthcheck { url } => {
            let client = guard::net::client_builder().timeout(Duration::from_secs(5)).build()?;
            let resp = client.get(&url).send().await?;
            if !resp.status().is_success() {
                return Err(format!("healthcheck failed: HTTP {}", resp.status()).into());
            }
        }
        Commands::AuditVerify { db, tenant } => {
            let db_path = db.unwrap_or_else(|| workspace_core::state::base_dir().join("workspace.sqlite"));
            let store = crew_core::Store::open(db_path, std::sync::Arc::new(crew_core::Config::default()))
                .map_err(|e| e.message)?;
            let verification = crew_core::tenancy::verify_audit_chain(&store, &tenant).map_err(|e| e.message)?;
            println!("{}", serde_json::to_string_pretty(&verification)?);
            if !verification.valid {
                return Err(format!(
                    "WORM audit chain verification FAILED for tenant {tenant}: {:?}",
                    verification.failure_reason
                )
                .into());
            }
        }
        Commands::AuditExport { db, tenant, format, output } => {
            let db_path = db.unwrap_or_else(|| workspace_core::state::base_dir().join("workspace.sqlite"));
            let store = crew_core::Store::open(db_path, std::sync::Arc::new(crew_core::Config::default()))
                .map_err(|e| e.message)?;
            let mut body = match format.to_ascii_lowercase().as_str() {
                "csv" => crew_core::tenancy::export_audit_csv(&store, &tenant).map_err(|e| e.message)?,
                _ => crew_core::tenancy::export_audit_jsonl(&store, &tenant).map_err(|e| e.message)?,
            };
            if !body.is_empty() && !body.ends_with('\n') {
                body.push('\n');
            }
            if let Some(path) = output {
                workspace_core::write_private(&path, body.as_bytes())?;
            } else {
                print!("{body}");
            }
        }
        Commands::TenantBackup { db, tenant, actor, output } => {
            let db_path = db.unwrap_or_else(|| workspace_core::state::base_dir().join("workspace.sqlite"));
            let store = crew_core::Store::open(db_path, std::sync::Arc::new(crew_core::Config::default()))
                .map_err(|e| e.message)?;
            let pool = crew_core::tenant_pool::TenantStorePool::new(store.clone());
            let mode = std::env::var("MERCURY_MODE")
                .ok()
                .and_then(|m| DeploymentMode::parse(&m).ok())
                .unwrap_or(DeploymentMode::LocalDesktop);
            let ctx = crew_core::tenancy::resolve_tenant_context(&store, &tenant, &actor, mode, "cli-backup")
                .map_err(|e| e.message)?;
            let data_store = pool.store_for_tenant(ctx.tenant_id().as_str()).map_err(|e| e.message)?;
            let snap = crew_core::tenancy::export_tenant_snapshot_with_data_store(&store, &data_store, &ctx)
                .map_err(|e| e.message)?;
            let json_bytes = serde_json::to_vec_pretty(&snap)?;
            workspace_core::write_private(&output, &json_bytes)?;
            println!(
                "{}",
                serde_json::json!({
                    "ok": true,
                    "tenantId": snap.tenant.id,
                    "workspaces": snap.workspaces.len(),
                    "checksumSha256": snap.checksum_sha256,
                    "output": output.display().to_string(),
                })
            );
        }
        Commands::TenantRestore { db, tenant, actor, input } => {
            let db_path = db.unwrap_or_else(|| workspace_core::state::base_dir().join("workspace.sqlite"));
            let store = crew_core::Store::open(db_path, std::sync::Arc::new(crew_core::Config::default()))
                .map_err(|e| e.message)?;
            let pool = crew_core::tenant_pool::TenantStorePool::new(store.clone());
            let mode = std::env::var("MERCURY_MODE")
                .ok()
                .and_then(|m| DeploymentMode::parse(&m).ok())
                .unwrap_or(DeploymentMode::LocalDesktop);
            let ctx = crew_core::tenancy::resolve_tenant_context(&store, &tenant, &actor, mode, "cli-restore")
                .map_err(|e| e.message)?;
            let data_store = pool.store_for_tenant(ctx.tenant_id().as_str()).map_err(|e| e.message)?;
            let raw = std::fs::read(&input)?;
            let snap: crew_core::tenancy::TenantSnapshot = serde_json::from_slice(&raw)?;
            let restored = crew_core::tenancy::restore_tenant_snapshot_with_data_store(&store, &data_store, &ctx, &snap)
                .map_err(|e| e.message)?;
            println!(
                "{}",
                serde_json::json!({
                    "ok": true,
                    "tenantId": tenant,
                    "restoredEntries": restored,
                })
            );
        }
        Commands::Server(flags) => door::run(flags).await?,
        Commands::Backup(task) => {
            if let Err(why) = admin::backup(task) {
                eprintln!("{why}");
                std::process::exit(1);
            }
        }
        Commands::Restore(task) => {
            if let Err(why) = admin::restore(task) {
                eprintln!("{why}");
                std::process::exit(1);
            }
        }
        Commands::Admin(task) => {
            if let Err(why) = admin::run(task) {
                eprintln!("{why}");
                std::process::exit(1);
            }
        }
        Commands::Mcp => {
            // Never log to stdout in stdio MCP mode!
            let vault = open("Mercury")?;
            local_brain_server::shared_tools::run_stdio(&vault)?;
        }
        Commands::BrainMcp { db, user, workspace, shared_read_only: _ } => {
            let mut server = BrainServer::new(db, &workspace, &user).map_err(|error| error.message)?;
            server.serve(std::io::stdin().lock(), std::io::stdout().lock())?;
        }
        Commands::Init { name } => {
            let vault = open(&name)?;
            let ov = vault.overview(false);
            println!(
                "Mercury is ready at {} ({} notes, {} tasks, {} orbs, {} skills).",
                ov.workspace_path,
                ov.notes.len(),
                ov.tasks.len(),
                ov.orbs.len(),
                ov.skills.len()
            );
        }
        Commands::Recall {
            query,
            budget,
            max_items,
            domain,
            format,
            repos,
            out,
            no_graph,
            db,
            workspace,
        } => {
            let vault = open("Mercury")?;
            let safe_vault = vault.for_assistants();
            let repo_snaps: Vec<workspace_core::RepoSnapshot> = repos
                .iter()
                .filter_map(|p| workspace_core::inspect_repo(p))
                .collect();
            let fmt_lower = format.trim().to_ascii_lowercase();
            let req = workspace_core::ContextPackRequest {
                query: query.trim().chars().take(4_000).collect(),
                token_budget: budget.clamp(256, 16_000),
                max_items: max_items.clamp(1, 40),
                domain: domain.map(|d| d.trim().to_string()).filter(|d| !d.is_empty()),
                format: if fmt_lower == "xml" { "xml".into() } else { "markdown".into() },
                include_graph: !no_graph,
            };
            let output_text = match (db, workspace) {
                (Some(db_path), Some(wid)) => {
                    let store = crew_core::Store::open(db_path, std::sync::Arc::new(crew_core::Config::default()))
                        .map_err(|e| e.message)?;
                    let actor = crew_core::workspaces::LOCAL;
                    let value = store
                        .view(&wid, actor, |ctx| {
                            let lead = ctx
                                .all("agent")?
                                .into_iter()
                                .find(|a| !a.has("archived") && a.has("lead"))
                                .or_else(|| ctx.all("agent").ok().and_then(|v| v.into_iter().next()))
                                .ok_or_else(|| crew_core::Error::new(404, "No agent in workspace."))?;
                            crew_core::retrieval::pack_context(ctx, &lead.id, None, Some(&safe_vault), &repo_snaps, req)
                        })
                        .map_err(|e| e.message)?;
                    if fmt_lower == "json" {
                        serde_json::to_string_pretty(&value)?
                    } else {
                        value["formattedPrompt"].as_str().unwrap_or_default().to_string()
                    }
                }
                (None, None) => {
                    let pack = safe_vault.context_pack_with_repos(req, &repo_snaps);
                    if fmt_lower == "json" {
                        serde_json::to_string_pretty(&pack)?
                    } else {
                        pack.formatted_prompt
                    }
                }
                _ => return Err("Pass both --db and --workspace together to merge workspace Brain knowledge.".into()),
            };
            if let Some(path) = out {
                workspace_core::write_private(&path, output_text.as_bytes())?;
            } else {
                println!("{output_text}");
            }
        }
        Commands::Reflect {
            topic,
            budget,
            domain,
            repos,
            out,
            json: as_json,
            db,
            workspace,
        } => {
            let vault = open("Mercury")?;
            let safe_vault = vault.for_assistants();
            let repo_snaps: Vec<workspace_core::RepoSnapshot> = repos
                .iter()
                .filter_map(|p| workspace_core::inspect_repo(p))
                .collect();
            let req = workspace_core::ReflectRequest {
                topic: topic.trim().chars().take(4_000).collect(),
                token_budget: budget.clamp(256, 16_000),
                domain: domain.map(|d| d.trim().to_string()).filter(|d| !d.is_empty()),
                format: "markdown".into(),
            };
            let output_text = match (db, workspace) {
                (Some(db_path), Some(wid)) => {
                    let store = crew_core::Store::open(db_path, std::sync::Arc::new(crew_core::Config::default()))
                        .map_err(|e| e.message)?;
                    let actor = crew_core::workspaces::LOCAL;
                    let value = store
                        .view(&wid, actor, |ctx| {
                            let lead = ctx
                                .all("agent")?
                                .into_iter()
                                .find(|a| !a.has("archived") && a.has("lead"))
                                .or_else(|| ctx.all("agent").ok().and_then(|v| v.into_iter().next()))
                                .ok_or_else(|| crew_core::Error::new(404, "No agent in workspace."))?;
                            crew_core::retrieval::reflect_context(ctx, &lead.id, None, Some(&safe_vault), &repo_snaps, req)
                        })
                        .map_err(|e| e.message)?;
                    if as_json {
                        serde_json::to_string_pretty(&value)?
                    } else {
                        value["formattedPrompt"].as_str().unwrap_or_default().to_string()
                    }
                }
                (None, None) => {
                    let brief = safe_vault.reflect_context(req, &repo_snaps);
                    if as_json {
                        serde_json::to_string_pretty(&brief)?
                    } else {
                        brief.formatted_prompt
                    }
                }
                _ => return Err("Pass both --db and --workspace together to merge workspace Brain knowledge.".into()),
            };
            if let Some(path) = out {
                workspace_core::write_private(&path, output_text.as_bytes())?;
            } else {
                println!("{output_text}");
            }
        }
        Commands::Worktree { action } => match action {
            WorktreeAction::List { repo } => {
                let list = crew_core::worktrees::list_worktrees(&repo).map_err(|e| e.message)?;
                println!("{}", serde_json::to_string_pretty(&list)?);
            }
            WorktreeAction::Create { repo, branch, base, context_query } => {
                let prompt = if let Some(q) = context_query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    let vault = open("Mercury")?;
                    let repos: Vec<_> = workspace_core::inspect_repo(&repo).into_iter().collect();
                    let pack = vault.for_assistants().context_pack_with_repos(
                        workspace_core::ContextPackRequest {
                            query: q.chars().take(4_000).collect(),
                            token_budget: 3_000,
                            max_items: 12,
                            domain: Some("engineering".into()),
                            format: "markdown".into(),
                            include_graph: true,
                        },
                        &repos,
                    );
                    Some(pack.formatted_prompt)
                } else {
                    None
                };
                let wt = crew_core::worktrees::create_worktree(
                    &repo,
                    &branch,
                    base.as_deref(),
                    prompt.as_deref(),
                )
                .map_err(|e| e.message)?;
                println!("{}", serde_json::to_string_pretty(&wt)?);
            }
            WorktreeAction::Diff { path } => {
                let diff = crew_core::worktrees::diff_worktree(&path).map_err(|e| e.message)?;
                println!("{}", serde_json::to_string_pretty(&diff)?);
            }
            WorktreeAction::Remove { repo, path, force } => {
                crew_core::worktrees::remove_worktree(&repo, &path, force).map_err(|e| e.message)?;
                println!("{}", serde_json::json!({ "ok": true, "removed": path.display().to_string() }));
            }
        },
        Commands::Connect { client, hook_snippet } => {
            if hook_snippet {
                let snippet = mcp_server::connect::context_hook_snippet(
                    &client,
                    &bin,
                    &vault_dir.display().to_string(),
                )?;
                println!("{}", serde_json::to_string_pretty(&snippet)?);
            } else {
                let vault = open("Mercury")?;
                let report = install_client_config(
                    &client,
                    &bin,
                    &vault.root().display().to_string(),
                    None,
                )?;
                println!("{}", report.message);
            }
        }
        Commands::Doctor => {
            // A check changes nothing, so it never makes the folder it was asked about.
            if !vault_dir.join(".noura").is_dir() {
                return Err(format!("There is no vault at {}. Check the path, or make one with: local-brain init --vault <folder>", vault_dir.display()).into());
            }
            let vault = open("Mercury")?;
            let ov = vault.overview(false);
            let clients = detect_clients(
                &bin,
                &vault.root().display().to_string(),
                "http://127.0.0.1:47200",
            );
            let registry = local_brain_server::llm::open_registry(vault.root())?;
            let llms = local_brain_server::llm::probe_local_llms(&registry).await;
            println!("=== Mercury Doctor ===");
            println!("Vault   : {}", ov.workspace_path);
            println!(
                "Health  : {} | {} notes | {} tasks | {} orbs | {} skills | {} unlinked mentions",
                ov.health.score.map_or("not measured yet, it takes two notes".into(), |linked| {
                    let done = ov.health.task_completion_pct.map_or(String::new(), |d| format!(", {d}% of tasks done"));
                    format!("{linked}% of notes linked{done} ({})", ov.health.status)
                }),
                ov.notes.len(),
                ov.tasks.len(),
                ov.orbs.len(),
                ov.skills.len(),
                ov.unlinked_mentions.len()
            );
            println!("\nMCP Clients:");
            for c in clients {
                println!(
                    "  - {:<32} detected={} installed={}",
                    c.name, c.detected, c.installed
                );
            }
            println!("\nLocal LLMs:");
            for l in llms {
                println!(
                    "  - {:<32} online={} models={:?}",
                    l.name, l.online, l.models
                );
            }
        }
        Commands::Serve { host, port, mode, ui_dir } => {
            let deployment_mode = DeploymentMode::parse(&mode)?;
            // Built for a server: plain `serve` is the desk's local server.
            #[cfg(not(feature = "desk"))]
            if deployment_mode == DeploymentMode::LocalDesktop {
                eprintln!("This build of Mercury runs a server only. Use `local-brain server` or `local-brain serve --mode on-prem`.");
                std::process::exit(2);
            }
            // In local desktop mode, never bind non-loopback interfaces; On-Prem/SaaS bind behind TLS/Ingress.
            let here = host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|at| at.is_loopback());
            if deployment_mode == DeploymentMode::LocalDesktop && !here {
                eprintln!("`serve` in local mode only listens on this computer. Pass `--mode on-prem` / `--mode saas`, or use `local-brain server`.");
                std::process::exit(2);
            }
            init_logs(log_format.as_deref());
            let vault = open("Mercury")?;
            let static_dir = ui_dir.or_else(|| {
                let candidate = PathBuf::from("apps/desktop/dist");
                if candidate.exists() { Some(candidate) } else { None }
            });
            let listener = tokio::net::TcpListener::bind(format!("{host}:{port}")).await?;
            let port = listener.local_addr()?.port();
            let mercury = Mercury::open_with_mode(vault, bin, port, static_dir, deployment_mode)
                .map_err(|error| error.message)?;
            tracing::info!(
                mode = deployment_mode.as_str(),
                host = %host,
                port = port,
                "Mercury server listening"
            );
            mercury.serve_process(listener).await?;
        }
    }

    Ok(())
}
