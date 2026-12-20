//! Halos Pro Custom Remote MCP Servers Manager.
//! Lets users attach external Streamable HTTP MCP servers (`https://` or `http://localhost`),
//! probe live `tools/list` over JSON-RPC 2.0, and invoke tools from the Personal Agent.

use std::fs;
use std::path::Path;
use std::time::Duration;

use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

const CUSTOM_MCP_PATH: &str = ".rain/custom_mcp.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteMcpTool {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredMcpServer {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub bearer_token: Option<String>,
    #[serde(default)]
    pub tools: Vec<RemoteMcpTool>,
    pub status: String,
    pub last_probed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicMcpServer {
    pub id: String,
    pub name: String,
    pub url: String,
    pub has_token: bool,
    pub tools: Vec<RemoteMcpTool>,
    pub status: String,
    pub last_probed_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddCustomMcpRequest {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub bearer_token: Option<String>,
}

fn to_public(s: &StoredMcpServer) -> PublicMcpServer {
    PublicMcpServer {
        id: s.id.clone(),
        name: s.name.clone(),
        url: s.url.clone(),
        has_token: s.bearer_token.as_deref().is_some_and(|t| !t.is_empty()),
        tools: s.tools.clone(),
        status: s.status.clone(),
        last_probed_at: s.last_probed_at.clone(),
    }
}

async fn validate_mcp_url(raw: &str) -> Result<String, String> {
    crate::security::validate_outbound_url_ssrf(raw, true).await
}

fn load_stored(vault_root: &Path) -> Vec<StoredMcpServer> {
    let p = vault_root.join(CUSTOM_MCP_PATH);
    fs::read(&p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_stored(vault_root: &Path, list: &[StoredMcpServer]) -> Result<(), String> {
    let p = vault_root.join(CUSTOM_MCP_PATH);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&p, serde_json::to_vec_pretty(list).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn list_custom_mcp_servers(vault_root: &Path) -> Vec<PublicMcpServer> {
    load_stored(vault_root).iter().map(to_public).collect()
}

pub async fn probe_remote_tools(
    url: &str,
    bearer_token: Option<&str>,
) -> Result<Vec<RemoteMcpTool>, String> {
    let safe_url = validate_mcp_url(url).await?;
    let client = Client::builder()
        .user_agent("Mercury/1.0 (+https://github.com/mysticalsin/mercury)")
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client.post(&safe_url).json(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list",
        "params": {}
    }));
    if let Some(tok) = bearer_token.filter(|s| !s.trim().is_empty()) {
        req = req.bearer_auth(tok.trim());
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Failed connecting to MCP server: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("MCP server returned HTTP {}", resp.status()));
    }
    let v: Value = resp
        .json()
        .await
        .map_err(|_| "MCP server returned invalid JSON".to_string())?;
    let tools = v["result"]["tools"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    Some(RemoteMcpTool {
                        name: t.get("name")?.as_str()?.to_string(),
                        description: t
                            .get("description")
                            .and_then(|d| d.as_str())
                            .unwrap_or("")
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(tools)
}

pub async fn add_custom_mcp_server(
    vault_root: &Path,
    req: AddCustomMcpRequest,
) -> Result<PublicMcpServer, String> {
    let name = req.name.trim();
    if name.is_empty() {
        return Err("MCP server name is required.".into());
    }
    let url = validate_mcp_url(&req.url).await?;
    let raw_token = req
        .bearer_token
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let (tools, status) = match probe_remote_tools(&url, raw_token.as_deref()).await {
        Ok(t) => (t, "connected".to_string()),
        Err(e) => (Vec::new(), format!("error: {e}")),
    };

    let id = format!("mcp_{}", &Uuid::new_v4().simple().to_string()[..8]);
    let sealed_token = match raw_token {
        Some(tok) => Some(crate::keychain::seal_secret(vault_root, &format!("custom_mcp_{id}"), &tok)?),
        None => None,
    };

    let server = StoredMcpServer {
        id,
        name: name.to_string(),
        url,
        bearer_token: sealed_token,
        tools,
        status,
        last_probed_at: Some(Utc::now().to_rfc3339()),
    };
    let mut list = load_stored(vault_root);
    list.push(server.clone());
    save_stored(vault_root, &list)?;
    Ok(to_public(&server))
}

pub fn delete_custom_mcp_server(vault_root: &Path, id: &str) -> Result<bool, String> {
    let mut list = load_stored(vault_root);
    let before = list.len();
    list.retain(|s| s.id != id);
    if list.len() == before {
        return Ok(false);
    }
    crate::keychain::delete_secret(&format!("custom_mcp_{id}"));
    save_stored(vault_root, &list)?;
    Ok(true)
}

pub async fn invoke_custom_mcp_tool(
    vault_root: &Path,
    server_id: &str,
    tool_name: &str,
    arguments: Value,
) -> Result<Value, String> {
    let list = load_stored(vault_root);
    let server = list
        .into_iter()
        .find(|s| s.id == server_id)
        .ok_or_else(|| format!("Custom MCP server '{server_id}' not found."))?;
    let safe_url = validate_mcp_url(&server.url).await?;
    let client = Client::builder()
        .user_agent("Mercury/1.0 (+https://github.com/mysticalsin/mercury)")
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client.post(&safe_url).json(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": tool_name,
            "arguments": arguments
        }
    }));
    if let Some(sealed) = server.bearer_token.as_deref().filter(|s| !s.is_empty())
        && let Ok(tok) = crate::keychain::open_secret(vault_root, sealed)
    {
        req = req.bearer_auth(tok);
    }
    let resp = req.send().await.map_err(|e| format!("MCP invoke failed: {e}"))?;
    let v: Value = resp
        .json()
        .await
        .map_err(|_| "Invalid JSON from custom MCP server".to_string())?;
    Ok(v)
}
