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

use clap::{Parser, Subcommand};
use crew_core::brain_mcp::BrainServer;
use local_brain_server::{admin, door};
use local_brain_server::crew::launch;
#[cfg(feature = "desk")]
use local_brain_server::crew::launch::Mercury;
use mcp_server::connect::{detect_clients, install_client_config};
use workspace_core::WorkspaceVault;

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

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Start Mercury and print the address to open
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
    /// Start a server that several people sign in to. Prints one JSON line with its address
    Server(door::Flags),
    /// Accounts of a server you run: first owner, links, people and sessions
    Admin(admin::Admin),
    /// Backups of a server you run: make one, list them, check the newest
    Backup(admin::Backup),
    /// Put a backup of a server back, with the server stopped
    Restore(admin::Restore),
}

fn current_binary_path() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "local-brain".into())
}

/// Standard output belongs to the address line and to the stdio MCP protocol.
#[cfg(feature = "desk")]
fn log_to_stderr() {
    local_brain_server::diagnostics::start(std::io::stderr);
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
    #[cfg_attr(not(feature = "desk"), allow(unused_variables))]
    let vault = cli.vault.clone();
    let vault_dir = cli.vault.unwrap_or_else(launch::default_vault);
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
        host: "127.0.0.1".into(),
        port: 47200,
        ui_dir: None,
    }) {
        // Built for a server: there is no desk here to start Mercury at.
        #[cfg(not(feature = "desk"))]
        Commands::Serve { .. } | Commands::Crew(_) => {
            eprintln!("This build of Mercury runs a server only. Use `local-brain server`.");
            std::process::exit(2);
        }
        #[cfg(feature = "desk")]
        Commands::Crew(flags) => {
            log_to_stderr();
            launch::run(flags, vault).await?;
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
        Commands::Connect { client } => {
            let vault = open("Mercury")?;
            let report = install_client_config(
                &client,
                &bin,
                &vault.root().display().to_string(),
                None,
            )?;
            println!("{}", report.message);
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
        #[cfg(feature = "desk")]
        Commands::Serve { host, port, ui_dir } => {
            // This door asks for no account, so only this computer may reach it. `server` is for others.
            let here = host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|at| at.is_loopback());
            if !here {
                eprintln!("`serve` only listens on this computer. To let others in, use `local-brain server`.");
                std::process::exit(2);
            }
            log_to_stderr();
            let vault = open("Mercury")?;
            let static_dir = ui_dir.or_else(|| {
                let candidate = PathBuf::from("apps/desktop/dist");
                if candidate.exists() { Some(candidate) } else { None }
            });
            let listener = tokio::net::TcpListener::bind(format!("{host}:{port}")).await?;
            let port = listener.local_addr()?.port();
            let mercury = Mercury::open(vault, bin, port, static_dir).map_err(|error| error.message)?;
            tracing::info!("Mercury listens on http://{host}:{port}");
            mercury.serve_process(listener).await?;
        }
    }

    Ok(())
}
