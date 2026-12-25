//! `local-brain` CLI:
//! - `local-brain serve`   : Start Mercury: the interface, its API and MCP over HTTP
//! - `local-brain crew`    : Start the agent workspace on loopback
//! - `local-brain mcp`     : Start the zero-config stdio MCP server for Claude Desktop, Claude Code & Cursor
//! - `local-brain brain-mcp` : Let a local client read one workspace's approved shared knowledge and skills
//! - `local-brain init`    : Create a vault in any folder
//! - `local-brain connect` : 1-click auto-configure Claude Desktop, Claude Code, Cursor, or Windsurf
//! - `local-brain doctor`  : Inspect vault health, unlinked mentions, and detected MCP / local LLM status

use std::path::PathBuf;
use std::time::Duration;

use clap::{Parser, Subcommand};
use crew_core::brain_mcp::BrainServer;
use local_brain_server::crew::launch::{self, Mercury};
use local_brain_server::telemetry;
use mcp_server::connect::{detect_clients, install_client_config};
use mcp_server::run_stdio_server;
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

    /// Structured log format (`text` or `json`)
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
        /// Deployment topology (`local`, `on-prem`, or `saas`)
        #[arg(long, env = "MERCURY_MODE", default_value = "local")]
        mode: String,
        /// Optional static web UI dist directory
        #[arg(long, env = "MERCURY_UI_DIR")]
        ui_dir: Option<PathBuf>,
    },
    /// Probe `/healthz` or `/readyz` from inside a distroless container (exits 0 on HTTP 200)
    Healthcheck {
        #[arg(long, env = "MERCURY_HEALTH_URL", default_value = "http://127.0.0.1:47200/healthz")]
        url: String,
    },
    /// Verify cryptographic SHA-256 WORM audit chain integrity for a tenant (exits non-zero if tampered)
    AuditVerify {
        #[arg(long)]
        db: Option<PathBuf>,
        #[arg(long, default_value = "tnt_local")]
        tenant: String,
    },
    /// Export a tenant's WORM compliance audit ledger as NDJSON or CSV for SIEM ingestion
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
    /// Export a SHA-256 checksummed selective single-tenant backup snapshot (Pooled, Bridged, or Silo)
    TenantBackup {
        #[arg(long)]
        db: Option<PathBuf>,
        #[arg(long, default_value = "tnt_local")]
        tenant: String,
        #[arg(long, default_value = crew_core::workspaces::LOCAL)]
        actor: String,
        #[arg(long)]
        output: PathBuf,
    },
    /// Verify checksum and selectively restore one tenant from a backup snapshot without touching other tenants
    TenantRestore {
        #[arg(long)]
        db: Option<PathBuf>,
        #[arg(long, default_value = "tnt_local")]
        tenant: String,
        #[arg(long, default_value = crew_core::workspaces::LOCAL)]
        actor: String,
        #[arg(long)]
        input: PathBuf,
    },
    /// Start the agent workspace on loopback. Prints one JSON line with the address to open
    Crew(launch::Flags),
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
    /// 1-click plug-and-play install into claude-desktop, claude-code, cursor, or windsurf
    Connect {
        client: String,
    },
    /// Print vault diagnostics, detected MCP clients, and local Ollama / LM Studio availability
    Doctor,
}

fn current_binary_path() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "local-brain".into())
}

#[tokio::main]
async fn main() -> launch::Outcome {
    let cli = Cli::parse();
    let vault = cli.vault.clone();
    let vault_dir = cli.vault.unwrap_or_else(launch::default_vault);
    let log_format = cli.log_format.clone();
    let bin = current_binary_path();

    match cli.command.unwrap_or(Commands::Serve {
        host: std::env::var("MERCURY_HOST").unwrap_or_else(|_| "127.0.0.1".into()),
        port: std::env::var("MERCURY_PORT").ok().and_then(|v| v.parse().ok()).unwrap_or(47200),
        mode: std::env::var("MERCURY_MODE").unwrap_or_else(|_| "local".into()),
        ui_dir: std::env::var_os("MERCURY_UI_DIR").map(PathBuf::from),
    }) {
        Commands::Crew(flags) => {
            telemetry::init_logging(log_format.as_deref());
            launch::run(flags, vault).await?;
        }
        Commands::Healthcheck { url } => {
            let client = guard::net::client_builder()
                .timeout(Duration::from_secs(5))
                .build()?;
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
            let data_store = pool.store_for_tenant(ctx.tenant_id().as_str()).unwrap_or_else(|_| store.clone());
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
            let data_store = pool.store_for_tenant(ctx.tenant_id().as_str()).unwrap_or_else(|_| store.clone());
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
        Commands::Mcp => {
            // Never log to stdout in stdio MCP mode!
            let vault = WorkspaceVault::open_or_init(&vault_dir, "Mercury")?;
            run_stdio_server(&vault)?;
        }
        Commands::BrainMcp { db, user, workspace, shared_read_only: _ } => {
            let mut server = BrainServer::new(db, &workspace, &user).map_err(|error| error.message)?;
            server.serve(std::io::stdin().lock(), std::io::stdout().lock())?;
        }
        Commands::Init { name } => {
            let vault = WorkspaceVault::open_or_init(&vault_dir, &name)?;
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
        Commands::Connect { client } => {
            let vault = WorkspaceVault::open_or_init(&vault_dir, "Mercury")?;
            let report = install_client_config(
                &client,
                &bin,
                &vault.root().display().to_string(),
                None,
            )?;
            println!("{}", report.message);
        }
        Commands::Doctor => {
            let vault = WorkspaceVault::open_or_init(&vault_dir, "Mercury")?;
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
                "Health  : {} ({}) | {} notes | {} tasks | {} orbs | {} skills | {} unlinked mentions",
                ov.health.score.map_or("no notes yet".into(), |s| format!("{s}%")),
                ov.health.status,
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
            telemetry::init_logging(log_format.as_deref());
            let deployment_mode = DeploymentMode::parse(&mode)?;
            let vault = WorkspaceVault::open_or_init(&vault_dir, "Mercury")?;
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
