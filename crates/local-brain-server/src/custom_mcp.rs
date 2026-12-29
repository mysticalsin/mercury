//! MCP servers a person adds by address, `https://` or on this computer.
//! The protocol itself lives in `app_directory::mcp`.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use app_directory::directory::bearer;
use app_directory::http::{Http, Limits};
use app_directory::mcp::Client;
use chrono::Utc;
use crew_core::actions::{self, Act};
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
    /// Without its query and long path steps, which may hold a token.
    pub url: String,
    /// The whole address, sealed, when part of it is not written down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_sealed: Option<String>,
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
        url: shown(&s.url),
        has_token: s.bearer_token.as_deref().is_some_and(|t| !t.is_empty()),
        tools: s.tools.clone(),
        status: without_query(s.status.clone(), &s.url),
        last_probed_at: s.last_probed_at.clone(),
    }
}

async fn validate_mcp_url(raw: &str) -> Result<String, String> {
    crate::security::validate_outbound_url_ssrf(raw, true).await
}

/// Stands for a query that is not shown.
const HIDDEN: &str = "?***";

/// The steps of the path that are long enough to be a key.
fn path_keys(url: &str) -> impl Iterator<Item = &str> {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let after_host = path.split_once("://").map_or(path, |(_, rest)| rest);
    after_host.split('/').skip(1).filter(|step| step.len() >= 20)
}

/// The address as it may be listed and written down.
fn shown(url: &str) -> String {
    let base = url.split(['?', '#']).next().unwrap_or_default();
    let base = path_keys(url).fold(base.to_string(), |text, key| text.replace(key, "***"));
    if url.contains('?') { format!("{base}{HIDDEN}") } else { base }
}

/// An error may quote the address or a part of it, which may be a token.
fn without_query(message: String, url: &str) -> String {
    let message = path_keys(url).fold(message, |text, key| text.replace(key, "***"));
    let Some((_, query)) = url.split_once('?').filter(|(_, query)| !query.is_empty()) else { return message };
    // Short values are words such as `true`, not tokens.
    let values = query.split('&').filter_map(|pair| pair.split_once('=')).map(|(_, value)| value);
    values.filter(|value| value.len() >= 8).fold(message.replace(query, "***"), |text, value| text.replace(value, "***"))
}

fn alone() -> MutexGuard<'static, ()> {
    static CHANGING: Mutex<()> = Mutex::new(());
    CHANGING.lock().unwrap_or_else(|held| held.into_inner())
}

fn seal_url(vault_root: &Path, id: &str, url: &str) -> Result<Option<String>, String> {
    let account = format!("custom_mcp_{id}_url");
    (shown(url) != url).then(|| crate::keychain::seal_bound(vault_root, &account, url, url)).transpose()
}

fn load_stored(vault_root: &Path) -> Result<Vec<StoredMcpServer>, String> {
    Ok(workspace_core::files::settings(&vault_root.join(CUSTOM_MCP_PATH))?.unwrap_or_default())
}

fn save_stored(vault_root: &Path, list: &[StoredMcpServer]) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(list).map_err(|e| e.to_string())?;
    workspace_core::write_private(&vault_root.join(CUSTOM_MCP_PATH), &bytes).map_err(|e| e.to_string())
}

/// Seals the queries that earlier versions wrote down in plain text.
fn hide_queries(vault_root: &Path) -> Result<Vec<StoredMcpServer>, String> {
    let _alone = alone();
    let mut list = load_stored(vault_root)?;
    let mut changed = false;
    for server in &mut list {
        if server.url_sealed.is_none() && shown(&server.url) != server.url {
            let Ok(sealed) = seal_url(vault_root, &server.id, &server.url) else { continue };
            server.url_sealed = sealed;
            // Cleaned while the address still has its query.
            server.status = without_query(std::mem::take(&mut server.status), &server.url);
            server.url = shown(&server.url);
            changed = true;
        }
    }
    if changed {
        save_stored(vault_root, &list)?;
    }
    Ok(list)
}

/// A token or a sealed address proves its server was entered here. Without them the plain list
/// would choose where tool arguments go.
fn unapproved(vault_root: &Path, server: &StoredMcpServer) -> Option<String> {
    let sealed = server.url_sealed.is_some() || server.bearer_token.as_deref().is_some_and(|t| !t.is_empty());
    (!sealed && !guard::approved::is_approved(vault_root, &server.url)).then(|| {
        format!(
            "The address of {} was not entered on this computer. Remove it and add it again if you trust it.",
            server.name
        )
    })
}

pub fn list_custom_mcp_servers(vault_root: &Path) -> Result<Vec<PublicMcpServer>, String> {
    let public = |server: &StoredMcpServer| {
        let mut public = to_public(server);
        if let Some(why) = unapproved(vault_root, server) {
            public.status = format!("error: {why}");
        }
        public
    };
    Ok(hide_queries(vault_root)?.iter().map(public).collect())
}

async fn connect(vault_root: &Path, url: &str, token: Option<&str>) -> Result<Client, String> {
    // Both ways here, adding a server and using one of its tools, pass through this.
    let policy = guard::policy::Policy::current(Some(vault_root));
    policy.custom_server().map_err(|why| why.message)?;
    let url = validate_mcp_url(url).await?;
    let mut http = Http::new("Mercury", Limits::new(20, 4 * 1024 * 1024)).map_err(|e| e.to_string())?;
    let root = vault_root.to_path_buf();
    http.on_device_only = Arc::new(move || guard::policy::on_device_only(Some(&root)));
    let client = Client::remote(Arc::new(http), reqwest::Url::parse(&url).map_err(|e| e.to_string())?);
    if let Some(token) = token.map(str::trim).filter(|t| !t.is_empty()) {
        client.authorize(bearer(token).map_err(|e| e.to_string())?);
    }
    Ok(client)
}

pub async fn probe_remote_tools(
    vault_root: &Path,
    url: &str,
    bearer_token: Option<&str>,
) -> Result<Vec<RemoteMcpTool>, String> {
    let client = connect(vault_root, url, bearer_token).await?;
    let tools = client.tools().await.map_err(|e| e.to_string());
    client.close().await;
    Ok(tools?.into_iter().map(|t| RemoteMcpTool { name: t.name, description: t.description }).collect())
}

pub async fn add_custom_mcp_server(
    vault_root: &Path,
    req: AddCustomMcpRequest,
) -> Result<PublicMcpServer, String> {
    let name = req.name.trim();
    if name.is_empty() {
        return Err("MCP server name is required.".into());
    }
    guard::policy::Policy::current(Some(vault_root)).custom_server().map_err(|why| why.message)?;
    let url = validate_mcp_url(&req.url).await?;
    // A damaged list is reported before anything is sealed or sent.
    load_stored(vault_root)?;
    guard::approved::approve_address(vault_root, &url)?;
    let raw_token = req
        .bearer_token
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let (tools, status) = match probe_remote_tools(vault_root, &url, raw_token.as_deref()).await {
        Ok(t) => (t, "connected".to_string()),
        Err(e) => (Vec::new(), without_query(format!("error: {e}"), &url)),
    };

    let id = format!("mcp_{}", &Uuid::new_v4().simple().to_string()[..8]);
    let sealed_token = match raw_token {
        Some(tok) => Some(crate::keychain::seal_bound(vault_root, &format!("custom_mcp_{id}"), &tok, &url)?),
        None => None,
    };

    let server = StoredMcpServer {
        url_sealed: seal_url(vault_root, &id, &url)?,
        id,
        name: name.to_string(),
        url: shown(&url),
        bearer_token: sealed_token,
        tools,
        status,
        last_probed_at: Some(Utc::now().to_rfc3339()),
    };
    let _alone = alone();
    let mut list = load_stored(vault_root)?;
    list.push(server.clone());
    save_stored(vault_root, &list)?;
    let act = Act { kind: "sign-in", destination: &server.url, outcome: "connected", ..Act::default() };
    actions::noted(vault_root, &act);
    Ok(to_public(&server))
}

pub fn delete_custom_mcp_server(vault_root: &Path, id: &str) -> Result<bool, String> {
    let _alone = alone();
    let mut list = load_stored(vault_root)?;
    let before = list.len();
    let gone = list.iter().find(|s| s.id == id).map(|s| s.url.clone()).unwrap_or_default();
    list.retain(|s| s.id != id);
    if list.len() == before {
        return Ok(false);
    }
    crate::keychain::delete_secret(&format!("custom_mcp_{id}"));
    crate::keychain::delete_secret(&format!("custom_mcp_{id}_url"));
    save_stored(vault_root, &list)?;
    let act = Act { kind: "disconnect", destination: &gone, outcome: "disconnected", ..Act::default() };
    actions::noted(vault_root, &act);
    Ok(true)
}

/// A stored server with its address and token readable again.
pub struct OpenServer {
    pub name: String,
    pub url: String,
    pub token: Option<String>,
}

pub fn open_server(vault_root: &Path, server_id: &str) -> Result<OpenServer, String> {
    let list = hide_queries(vault_root)?;
    let server = list
        .into_iter()
        .find(|s| s.id == server_id)
        .ok_or_else(|| format!("Custom MCP server '{server_id}' not found."))?;
    if let Some(why) = unapproved(vault_root, &server) {
        return Err(why);
    }
    // The list sits in the vault, so whoever can edit it must not choose where a token goes.
    let open = |field: String, sealed: &str| {
        crate::keychain::open_bound(vault_root, &field, sealed, &server.url, &[])
            .map_err(|why| format!("{why} Remove {} and add it again.", server.name))
    };
    let field = format!("custom_mcp_{}", server.id);
    let token = server.bearer_token.as_deref().filter(|s| !s.is_empty());
    let token = token.map(|sealed| open(field.clone(), sealed)).transpose()?;
    let url = match server.url_sealed.as_deref() {
        Some(sealed) => Some(open(format!("{field}_url"), sealed)?).filter(|url| crate::keychain::same_origin(url, &server.url)).ok_or_else(
            || format!("The address of {} was changed outside Mercury. Remove it and add it again.", server.name),
        )?,
        None => server.url.clone(),
    };
    Ok(OpenServer { name: server.name, url, token })
}

pub async fn invoke_custom_mcp_tool(
    vault_root: &Path,
    server_id: &str,
    tool_name: &str,
    arguments: Value,
) -> Result<Value, String> {
    let OpenServer { name, url, token } = open_server(vault_root, server_id)?;
    let client = connect(vault_root, &url, token.as_deref()).await.map_err(|e| without_query(e, &url))?;
    let reply = async {
        let tools = client.tools().await.map_err(|e| e.to_string())?;
        let tool = tools.iter().find(|t| t.name == tool_name).ok_or_else(|| format!("{name} has no tool named {tool_name}."))?;
        let arguments = if arguments.is_null() { json!({}) } else { arguments };
        // Written before the call leaves. Without it nothing is sent.
        let act = Act { kind: "send", destination: &url, arguments: Some(&arguments), outcome: "started", ..Act::default() };
        actions::outside(vault_root, &act).map_err(|error| error.message)?;
        client.call(tool, &arguments).await.map_err(|e| e.to_string())
    }
    .await;
    client.close().await;
    let reply = reply.map_err(|e| without_query(e, &url))?;
    Ok(json!({ "result": { "content": [{ "type": "text", "text": reply.content }], "isError": reply.is_error } }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::{IntoResponse, Response};
    use axum::{Json, Router, routing::post};

    /// Behaves like the servers vendors run: both answer types accepted, handshake first, then the session on every call.
    async fn strict(headers: HeaderMap, Json(message): Json<Value>) -> Response {
        let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or_default();
        if header("authorization") != "Bearer server-token-01" {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        if !header("accept").contains("text/event-stream") {
            return StatusCode::NOT_ACCEPTABLE.into_response();
        }
        let answer = |result: Value| json!({ "jsonrpc": "2.0", "id": message["id"], "result": result });
        match message["method"].as_str().unwrap_or_default() {
            "initialize" => {
                let result = answer(json!({ "protocolVersion": "2025-06-18", "capabilities": { "tools": {} }, "serverInfo": { "name": "strict", "version": "1" } }));
                ([("mcp-session-id", "s1")], Json(result)).into_response()
            }
            _ if header("mcp-session-id") != "s1" => (StatusCode::BAD_REQUEST, "no session").into_response(),
            "notifications/initialized" => StatusCode::ACCEPTED.into_response(),
            "tools/list" if message["params"]["cursor"] == "2" => Json(answer(json!({ "tools": [{ "name": "second" }] }))).into_response(),
            "tools/list" => Json(answer(json!({ "tools": [{ "name": "first", "description": "One" }], "nextCursor": "2" }))).into_response(),
            "tools/call" => {
                let text = message["params"]["arguments"]["text"].as_str().unwrap_or_default().to_string();
                Json(answer(json!({ "content": [{ "type": "text", "text": text }] }))).into_response()
            }
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    }

    #[tokio::test]
    async fn a_server_that_follows_the_protocol_connects_and_runs() {
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", tcp.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(tcp, Router::new().route("/mcp", post(strict))).await.unwrap() });
        let dir = tempfile::tempdir().unwrap();
        let add = |token: &str| AddCustomMcpRequest { name: "Strict".into(), url: url.clone(), bearer_token: Some(token.into()) };

        let refused = add_custom_mcp_server(dir.path(), add("wrong")).await.unwrap();
        assert!(refused.status.starts_with("error"), "{}", refused.status);
        let server = add_custom_mcp_server(dir.path(), add("server-token-01")).await.unwrap();
        assert_eq!(server.status, "connected");
        let names: Vec<&str> = server.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["first", "second"]);

        let answer = invoke_custom_mcp_tool(dir.path(), &server.id, "first", json!({ "text": "hello" })).await.unwrap();
        assert_eq!(answer["result"]["content"][0]["text"], "hello");
        assert_eq!(answer["result"]["isError"], false);
        assert!(invoke_custom_mcp_tool(dir.path(), &server.id, "third", json!({})).await.is_err());
    }
}
