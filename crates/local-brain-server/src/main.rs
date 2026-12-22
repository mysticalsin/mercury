//! `local-brain` CLI:
//! - `local-brain serve`   : Boot the Rain Local Brain web/desktop UI + REST API + Streamable HTTP MCP
//! - `local-brain crew`    : Start the agent workspace on loopback
//! - `local-brain mcp`     : Start the zero-config stdio MCP server for Claude Desktop, Claude Code & Cursor
//! - `local-brain init`    : Initialize a starter Rain Local Brain vault in any folder
//! - `local-brain connect` : 1-click auto-configure Claude Desktop, Claude Code, Cursor, or Windsurf
//! - `local-brain doctor`  : Inspect vault health, unlinked mentions, and detected MCP / local LLM status

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use local_brain_server::crew::{behind_sign_in, launch};
use local_brain_server::crew::models::Providers;
use local_brain_server::{AppState, build_router};
use mcp_server::connect::{detect_clients, install_client_config};
use mcp_server::run_stdio_server;
use workspace_core::WorkspaceVault;

#[derive(Parser)]
#[command(
    name = "local-brain",
    version,
    about = "Rain Local Brain: local-first Rust second brain with GenUI, Autonomous Orbs & Universal MCP"
)]
struct Cli {
    /// Path to your Noura v1 Markdown vault folder (defaults to ~/RainLocalBrain)
    #[arg(long, global = true, env = "RAIN_LOCAL_BRAIN_VAULT")]
    vault: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Start the local Rain Local Brain HTTP + GenUI UI + Streamable HTTP MCP server
    Serve {
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 47200)]
        port: u16,
        /// Optional static web UI dist directory
        #[arg(long)]
        ui_dir: Option<PathBuf>,
    },
    /// Start the agent workspace on loopback. Prints one JSON line with the address to open
    Crew(launch::Flags),
    /// Start the native stdio MCP server for Claude Desktop, Claude Code, Cursor, or Windsurf
    Mcp,
    /// Initialize a starter Rain Local Brain vault in the target folder
    Init {
        #[arg(long, default_value = "Rain Local Brain")]
        name: String,
    },
    /// 1-click plug-and-play install into claude-desktop, claude-code, cursor, or windsurf
    Connect {
        client: String,
    },
    /// Print vault diagnostics, detected MCP clients, and local Ollama / LM Studio availability
    Doctor,
}

fn default_vault_dir() -> PathBuf {
    directories::UserDirs::new()
        .map(|u| u.home_dir().join("RainLocalBrain"))
        .unwrap_or_else(|| PathBuf::from("./RainLocalBrain"))
}

fn current_binary_path() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "local-brain".into())
}

/// Standard output belongs to the address line and to the stdio MCP protocol.
fn log_to_stderr() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).init();
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let vault = cli.vault.clone();
    let vault_dir = cli.vault.unwrap_or_else(default_vault_dir);
    let bin = current_binary_path();

    match cli.command.unwrap_or(Commands::Serve {
        host: "127.0.0.1".into(),
        port: 47200,
        ui_dir: None,
    }) {
        Commands::Crew(flags) => {
            log_to_stderr();
            launch::run(flags, vault).await?;
        }
        Commands::Mcp => {
            // Never log to stdout in stdio MCP mode!
            let vault = WorkspaceVault::open_or_init(&vault_dir, "Rain Local Brain")?;
            run_stdio_server(&vault)?;
        }
        Commands::Init { name } => {
            let vault = WorkspaceVault::open_or_init(&vault_dir, &name)?;
            let ov = vault.overview(false);
            println!(
                "Rain Local Brain ready at {} ({} notes, {} tasks, {} orbs, {} skills).",
                ov.workspace_path,
                ov.notes.len(),
                ov.tasks.len(),
                ov.orbs.len(),
                ov.skills.len()
            );
        }
        Commands::Connect { client } => {
            let vault = WorkspaceVault::open_or_init(&vault_dir, "Rain Local Brain")?;
            let report = install_client_config(
                &client,
                &bin,
                &vault.root().display().to_string(),
                None,
            )?;
            println!("{}", report.message);
        }
        Commands::Doctor => {
            let vault = WorkspaceVault::open_or_init(&vault_dir, "Rain Local Brain")?;
            let ov = vault.overview(false);
            let clients = detect_clients(
                &bin,
                &vault.root().display().to_string(),
                "http://127.0.0.1:47200",
            );
            let registry = local_brain_server::llm::open_registry(vault.root())?;
            let llms = local_brain_server::llm::probe_local_llms(&registry).await;
            println!("=== Rain Local Brain Doctor ===");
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
        Commands::Serve { host, port, ui_dir } => {
            log_to_stderr();
            let vault = WorkspaceVault::open_or_init(&vault_dir, "Rain Local Brain")?;
            let static_dir = ui_dir.or_else(|| {
                let candidate = PathBuf::from("apps/desktop/dist");
                if candidate.exists() { Some(candidate) } else { None }
            });
            let listener = tokio::net::TcpListener::bind(format!("{host}:{port}")).await?;
            let port = listener.local_addr()?.port();
            let public_url = format!("http://{host}:{port}");
            let beside = launch::beside_vault(vault.root(), port, static_dir);
            let (crew, workspace, token) = beside.map_err(|error| error.message)?;
            let state = AppState::new(vault, bin, public_url.clone());
            let providers = Providers::new({
                let state = state.clone();
                move || state.registry()
            });
            let app = behind_sign_in(&crew, build_router(state, None)).merge(workspace);
            tracing::info!("Rain Local Brain listening on {public_url}");
            tracing::info!("Streamable HTTP MCP endpoint: {public_url}/mcp");
            launch::serve(listener, app, crew, providers, &token).await?;
        }
    }

    Ok(())
}
