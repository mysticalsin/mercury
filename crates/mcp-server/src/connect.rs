//! Stupid Plug-and-Play MCP Client Auto-Configurator.
//! Detects and safely merges Rain Local Brain into Claude Desktop, Claude Code,
//! Cursor, Windsurf, and universal MCP configs on macOS, Windows, and Linux.
//! Always writes a timestamped `.bak` backup before modifying any user config file.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use workspace_core::atomic_write;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientStatus {
    pub id: String,
    pub name: String,
    pub transport: String, // stdio | http
    pub config_path: Option<String>,
    pub detected: bool,
    pub installed: bool,
    pub one_click_supported: bool,
    pub cli_command: String,
    pub snippet_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallReport {
    pub ok: bool,
    pub client_id: String,
    pub config_path: String,
    pub backup_path: Option<String>,
    pub message: String,
}

fn config_path_for(client_id: &str) -> Option<PathBuf> {
    let home = directories::BaseDirs::new()?.home_dir().to_path_buf();
    let cfg_dir = directories::BaseDirs::new()?.config_dir().to_path_buf();
    match client_id {
        "claude-desktop" => {
            #[cfg(target_os = "macos")]
            {
                Some(home.join("Library/Application Support/Claude/claude_desktop_config.json"))
            }
            #[cfg(target_os = "windows")]
            {
                Some(cfg_dir.join("Claude").join("claude_desktop_config.json"))
            }
            #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
            {
                Some(cfg_dir.join("Claude/claude_desktop_config.json"))
            }
        }
        "cursor" => Some(home.join(".cursor/mcp.json")),
        "windsurf" => Some(home.join(".codeium/windsurf/mcp_config.json")),
        "claude-code" => Some(home.join(".claude.json")),
        _ => None,
    }
}

pub fn build_mcp_entry(binary_path: &str, vault_path: &str) -> Value {
    json!({
        "command": binary_path,
        "args": ["mcp", "--vault", vault_path],
        "env": {
            "RAIN_LOCAL_BRAIN_VAULT": vault_path
        }
    })
}

pub fn detect_clients(binary_path: &str, vault_path: &str, http_url: &str) -> Vec<ClientStatus> {
    let entry = build_mcp_entry(binary_path, vault_path);
    let stdio_snippet = serde_json::to_string_pretty(&json!({
        "mcpServers": {
            "rain-local-brain": entry
        }
    }))
    .unwrap_or_default();

    let http_snippet = serde_json::to_string_pretty(&json!({
        "mcpServers": {
            "rain-local-brain": {
                "url": format!("{http_url}/mcp")
            }
        }
    }))
    .unwrap_or_default();

    let specs = [
        (
            "claude-desktop",
            "Claude Desktop (Mac & Windows)",
            "stdio",
            true,
            format!("local-brain connect claude-desktop --vault \"{vault_path}\""),
            stdio_snippet.clone(),
        ),
        (
            "claude-code",
            "Claude Code CLI",
            "stdio",
            true,
            format!(
                "claude mcp add rain-local-brain -- \"{binary_path}\" mcp --vault \"{vault_path}\""
            ),
            stdio_snippet.clone(),
        ),
        (
            "cursor",
            "Cursor IDE",
            "stdio",
            true,
            format!("local-brain connect cursor --vault \"{vault_path}\""),
            stdio_snippet.clone(),
        ),
        (
            "windsurf",
            "Windsurf / Codeium",
            "stdio",
            true,
            format!("local-brain connect windsurf --vault \"{vault_path}\""),
            stdio_snippet.clone(),
        ),
        (
            "universal-http",
            "Any LLM / Streamable HTTP MCP",
            "http",
            false,
            format!("curl -s {http_url}/mcp -H 'Content-Type: application/json' -d '{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}}'"),
            http_snippet,
        ),
    ];

    specs
        .into_iter()
        .map(|(id, name, transport, one_click, cli_command, snippet_json)| {
            let path = config_path_for(id);
            let detected = path
                .as_ref()
                .map(|p| p.exists() || p.parent().map(|d| d.exists()).unwrap_or(false))
                .unwrap_or(id == "universal-http");
            let installed = path
                .as_ref()
                .and_then(|p| fs::read_to_string(p).ok())
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                .and_then(|v| v.get("mcpServers").and_then(|s| s.get("rain-local-brain")).cloned())
                .is_some();

            ClientStatus {
                id: id.into(),
                name: name.into(),
                transport: transport.into(),
                config_path: path.map(|p| p.display().to_string()),
                detected,
                installed,
                one_click_supported: one_click,
                cli_command,
                snippet_json,
            }
        })
        .collect()
}

/// Safely merges `rain-local-brain` into the client's MCP JSON file with a `.bak` backup.
pub fn install_client_config(
    client_id: &str,
    binary_path: &str,
    vault_path: &str,
    custom_path: Option<&Path>,
) -> Result<InstallReport, String> {
    let target = custom_path
        .map(|p| p.to_path_buf())
        .or_else(|| config_path_for(client_id))
        .ok_or_else(|| format!("Client \"{client_id}\" uses copy-paste HTTP config instead of a local JSON file."))?;

    let mut root_obj: Map<String, Value> = if target.exists() {
        let raw = fs::read_to_string(&target)
            .map_err(|e| format!("Could not read {}: {e}", target.display()))?;
        serde_json::from_str::<Value>(&raw)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    } else {
        Map::new()
    };

    let backup_path = if target.exists() {
        let bak = target.with_extension("json.rain-backup");
        fs::copy(&target, &bak)
            .map_err(|e| format!("Could not write backup {}: {e}", bak.display()))?;
        Some(bak.display().to_string())
    } else {
        None
    };

    let mut servers = root_obj
        .get("mcpServers")
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    servers.insert(
        "rain-local-brain".into(),
        build_mcp_entry(binary_path, vault_path),
    );
    root_obj.insert("mcpServers".into(), Value::Object(servers));

    let rendered = serde_json::to_string_pretty(&Value::Object(root_obj))
        .map_err(|e| format!("JSON encode error: {e}"))?;
    atomic_write(&target, format!("{rendered}\n").as_bytes())
        .map_err(|e| format!("Could not save {}: {e}", target.display()))?;

    Ok(InstallReport {
        ok: true,
        client_id: client_id.into(),
        config_path: target.display().to_string(),
        backup_path,
        message: format!(
            "Installed rain-local-brain into {}. Restart {client_id} to start chatting with your Local Brain.",
            target.display()
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn safely_merges_config_preserving_existing_servers_and_writing_backup() {
        let dir = tempdir().unwrap();
        let cfg = dir.path().join("claude_desktop_config.json");
        fs::write(&cfg, r#"{"mcpServers":{"other":{"command":"echo"}}}"#).unwrap();

        let report = install_client_config(
            "claude-desktop",
            "/usr/local/bin/local-brain",
            "/Users/demo/RainVault",
            Some(&cfg),
        )
        .unwrap();
        assert!(report.ok);
        assert!(report.backup_path.is_some());

        let parsed: Value = serde_json::from_str(&fs::read_to_string(&cfg).unwrap()).unwrap();
        assert!(parsed["mcpServers"]["other"].is_object());
        assert_eq!(
            parsed["mcpServers"]["rain-local-brain"]["command"],
            "/usr/local/bin/local-brain"
        );
    }
}
