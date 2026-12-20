//! Rain Enterprise Cloud Login & Privacy-Firewalled Push Bridge for Rain Local Brain.
//! Authenticates via a scoped Personal Access Token (`sec_pat_...`), discovers the signed-in
//! user's authorized Enterprise department brains via `GET /v1/personal/hub`, and pushes local
//! Markdown notes through `POST /v1/personal/push-to-enterprise` with dry-run Privacy Firewall
//! previews and local push receipts.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use workspace_core::WorkspaceVault;

const CONFIG_REL_PATH: &str = ".rain/enterprise.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnterpriseTarget {
    pub brain_id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub brain_type: String,
    pub publication: String,
    pub can_direct_publish: bool,
    pub restricted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnterprisePushReceipt {
    pub id: String,
    pub note_id: Option<String>,
    pub note_title: String,
    pub target_brain_id: String,
    pub target_label: String,
    pub route: String,
    pub proposal_id: Option<String>,
    pub created_objects_count: usize,
    pub excluded_private_count: usize,
    pub pushed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredEnterpriseConfig {
    server_url: String,
    token: String,
    #[serde(default)]
    token_hint: Option<String>,
    email: String,
    tenant_id: String,
    targets: Vec<EnterpriseTarget>,
    #[serde(default)]
    recent_pushes: Vec<EnterprisePushReceipt>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnterpriseStatus {
    pub connected: bool,
    pub server_url: Option<String>,
    pub email: Option<String>,
    pub tenant_id: Option<String>,
    pub token_hint: Option<String>,
    pub targets: Vec<EnterpriseTarget>,
    pub recent_pushes: Vec<EnterprisePushReceipt>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnterpriseConnectRequest {
    pub server_url: String,
    pub token: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnterprisePushRequest {
    #[serde(default)]
    pub note_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    pub target_brain_id: String,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub acknowledged_flags: bool,
    #[serde(default = "default_true")]
    pub include_page: bool,
    #[serde(default = "default_true")]
    pub include_structured: bool,
}

fn default_true() -> bool {
    true
}

fn config_path(vault_root: &Path) -> PathBuf {
    vault_root.join(CONFIG_REL_PATH)
}

fn mask_token(token: &str) -> String {
    let tail: String = token
        .chars()
        .rev()
        .take(4)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("sec_pat_••••{tail}")
}

pub fn validate_enterprise_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Enterprise server URL is required.".into());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("https://") {
        // Automatically route Rain Cloudflare dev/staging/prod hosts through the PAT-authenticated
        // MCP Edge Bridge (/bridge) so native Mac/Windows desktop apps never hit browser Access 302s.
        if lower.contains("secondary-api-dev.tony-walteur.workers.dev") {
            return Ok("https://secondary-mcp-dev.tony-walteur.workers.dev/bridge".into());
        }
        if lower.contains("secondary-mcp-") && !lower.ends_with("/bridge") {
            return Ok(format!("{trimmed}/bridge"));
        }
        return Ok(trimmed.to_string());
    }
    if lower.starts_with("http://127.0.0.1") || lower.starts_with("http://localhost") {
        return Ok(trimmed.to_string());
    }
    Err("Enterprise server URL must use https:// (or http://localhost for local dev).".into())
}

fn save_config(vault_root: &Path, cfg: &StoredEnterpriseConfig) -> Result<(), String> {
    let path = config_path(vault_root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create .rain dir: {e}"))?;
    }
    let mut to_store = cfg.clone();
    to_store.token_hint = Some(
        cfg.token_hint
            .clone()
            .unwrap_or_else(|| mask_token(&cfg.token)),
    );
    if !to_store.token.starts_with("keychain:") && !to_store.token.starts_with("rain-lock-v1:") {
        to_store.token = crate::keychain::seal_secret(vault_root, "enterprise_pat", &cfg.token)?;
    }
    let bytes = serde_json::to_vec_pretty(&to_store)
        .map_err(|e| format!("Could not serialize enterprise config: {e}"))?;
    fs::write(&path, bytes).map_err(|e| format!("Could not write enterprise config: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn load_config(vault_root: &Path) -> Option<StoredEnterpriseConfig> {
    let bytes = fs::read(config_path(vault_root)).ok()?;
    let mut cfg: StoredEnterpriseConfig = serde_json::from_slice(&bytes).ok()?;
    if let Ok(plain) = crate::keychain::open_secret(vault_root, &cfg.token) {
        cfg.token = plain;
    }
    Some(cfg)
}

fn status_from_config(cfg: Option<StoredEnterpriseConfig>) -> EnterpriseStatus {
    match cfg {
        Some(c) => EnterpriseStatus {
            connected: true,
            server_url: Some(c.server_url),
            email: Some(c.email),
            tenant_id: Some(c.tenant_id),
            token_hint: Some(c.token_hint.unwrap_or_else(|| mask_token(&c.token))),
            targets: c.targets,
            recent_pushes: c.recent_pushes,
        },
        None => EnterpriseStatus {
            connected: false,
            server_url: None,
            email: None,
            tenant_id: None,
            token_hint: None,
            targets: Vec::new(),
            recent_pushes: Vec::new(),
        },
    }
}

pub fn load_enterprise_status(vault_root: &Path) -> EnterpriseStatus {
    status_from_config(load_config(vault_root))
}

pub fn disconnect_enterprise(vault_root: &Path) -> Result<(), String> {
    crate::keychain::delete_secret("enterprise_pat");
    let path = config_path(vault_root);
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("Could not remove enterprise config: {e}"))?;
    }
    Ok(())
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("Mercury/1.0 (+https://github.com/mysticalsin/mercury)")
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

pub async fn connect_enterprise(
    vault_root: &Path,
    req: EnterpriseConnectRequest,
) -> Result<EnterpriseStatus, String> {
    let server_url = validate_enterprise_url(&req.server_url)?;
    crate::security::validate_outbound_url_ssrf(&server_url, true).await?;
    let token = req.token.trim().to_string();
    if token.len() < 12 {
        return Err("Enter a valid Rain Personal Access Token (sec_pat_...).".into());
    }

    let client = build_http_client()?;
    let resp = client
        .get(format!("{server_url}/v1/personal/hub"))
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("Could not reach Rain Enterprise server: {e}"))?;

    let status = resp.status();
    if status.is_redirection() {
        return Err(
            "Enterprise server redirected to browser login. Ensure your Personal Access Token (sec_pat_...) is allowed through Cloudflare Access or use a service token."
                .into(),
        );
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|_| format!("Invalid JSON response from Enterprise server (HTTP {status})"))?;

    if !status.is_success() {
        let reason = body["reason"]
            .as_str()
            .or_else(|| body["error"].as_str())
            .unwrap_or("Authentication failed");
        return Err(format!("Enterprise sign-in failed (HTTP {status}): {reason}"));
    }

    let email = body["principal"]["email"]
        .as_str()
        .unwrap_or("unknown@enterprise")
        .to_string();
    let tenant_id = body["principal"]["tenantId"]
        .as_str()
        .unwrap_or("default")
        .to_string();
    let targets: Vec<EnterpriseTarget> =
        serde_json::from_value(body["targets"].clone()).unwrap_or_default();

    let prev_pushes = load_config(vault_root)
        .map(|c| c.recent_pushes)
        .unwrap_or_default();

    let hint = mask_token(&token);
    let stored = StoredEnterpriseConfig {
        server_url,
        token,
        token_hint: Some(hint),
        email,
        tenant_id,
        targets,
        recent_pushes: prev_pushes,
    };
    save_config(vault_root, &stored)?;
    Ok(status_from_config(Some(stored)))
}

pub async fn push_to_enterprise(
    vault: &WorkspaceVault,
    req: EnterprisePushRequest,
) -> Result<Value, String> {
    let mut cfg = load_config(vault.root())
        .ok_or_else(|| "Not signed in to Rain Enterprise. Sign in from Plug & Play Hub first.".to_string())?;

    let (title, content, resolved_note_id) = if let Some(ref nid) = req.note_id {
        let ov = vault.overview();
        let note = ov
            .notes
            .into_iter()
            .find(|n| n.id == *nid)
            .ok_or_else(|| format!("Local note '{nid}' not found."))?;
        let t = req
            .title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(note.title);
        let c = req
            .content
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(note.body);
        (t, c, Some(note.id))
    } else {
        let t = req
            .title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Curated Local Note".into());
        let c = req
            .content
            .clone()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "Note content is required to push to Enterprise.".to_string())?;
        (t, c, None)
    };

    let client = build_http_client()?;
    let payload = json!({
        "sourceType": "inline",
        "sourceApp": "Rain Local Brain",
        "targetBrainId": req.target_brain_id,
        "title": title,
        "content": content,
        "dryRun": req.dry_run,
        "acknowledgedFlags": req.acknowledged_flags,
        "includePage": req.include_page,
        "includeStructured": req.include_structured,
    });

    let resp = client
        .post(format!("{}/v1/personal/push-to-enterprise", cfg.server_url))
        .header("Authorization", format!("Bearer {}", cfg.token))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Failed to reach Rain Enterprise server: {e}"))?;

    let status = resp.status();
    let body: Value = resp
        .json()
        .await
        .map_err(|_| format!("Invalid Enterprise response (HTTP {status})"))?;

    if !status.is_success() {
        let reason = body["reason"]
            .as_str()
            .or_else(|| body["error"].as_str())
            .unwrap_or("Push rejected");
        return Err(format!("Enterprise push failed (HTTP {status}): {reason}"));
    }

    if !req.dry_run {
        let receipt = EnterprisePushReceipt {
            id: format!("push_{}", Utc::now().timestamp_millis()),
            note_id: resolved_note_id,
            note_title: title,
            target_brain_id: body["targetBrainId"]
                .as_str()
                .unwrap_or(&req.target_brain_id)
                .to_string(),
            target_label: body["targetLabel"]
                .as_str()
                .unwrap_or(&req.target_brain_id)
                .to_string(),
            route: body["route"].as_str().unwrap_or("review_queue").to_string(),
            proposal_id: body["proposalId"].as_str().map(String::from),
            created_objects_count: body["createdObjects"]
                .as_array()
                .map(|a| a.len())
                .unwrap_or(0),
            excluded_private_count: body["firewall"]["excludedSegments"]
                .as_array()
                .map(|a| a.len())
                .unwrap_or(0),
            pushed_at: Utc::now().to_rfc3339(),
        };
        cfg.recent_pushes.insert(0, receipt);
        cfg.recent_pushes.truncate(25);
        let _ = save_config(vault.root(), &cfg);
    }

    Ok(body)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnterpriseMemoryHit {
    pub unit_id: String,
    pub brain_id: String,
    pub brain_name: String,
    pub text: String,
    pub score: f64,
}

/// Executes a live PAT-authenticated federated recall across ONLY the signed-in user's
/// authorized Enterprise department brains via `/v1/memory/recall` (or Cloudflare `/bridge/v1/memory/recall`).
pub async fn query_enterprise_memory(
    vault_root: &Path,
    query: &str,
) -> Result<Vec<EnterpriseMemoryHit>, String> {
    let cfg = load_config(vault_root)
        .ok_or_else(|| "Not signed in to Rain Enterprise Cloud.".to_string())?;
    let client = build_http_client()?;
    let resp = client
        .post(format!("{}/v1/memory/recall", cfg.server_url))
        .header("Authorization", format!("Bearer {}", cfg.token))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .json(&json!({ "query": query, "limit": 8 }))
        .send()
        .await
        .map_err(|e| format!("Failed querying Enterprise memory: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Enterprise recall returned HTTP {}", resp.status()));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|_| "Invalid JSON from Enterprise recall".to_string())?;
    let hits = body["results"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let unit = item.get("unit")?;
                    Some(EnterpriseMemoryHit {
                        unit_id: unit.get("id")?.as_str()?.to_string(),
                        brain_id: item.get("brainId")?.as_str()?.to_string(),
                        brain_name: item
                            .get("brainName")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Enterprise Brain")
                            .to_string(),
                        text: unit.get("text")?.as_str()?.to_string(),
                        score: item.get("finalScore").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(hits)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullSkillsReport {
    pub pulled_count: usize,
    pub departments: Vec<String>,
    pub skills: Vec<String>,
}

/// Pulls authorized Rainmaker Department Skills from Rain Enterprise (`GET /v1/skills/registry`)
/// and writes them into local `Skills/ent-<slug>/SKILL.md` so Claude, Cursor, and Local Brain
/// immediately gain company department expertise.
pub async fn pull_enterprise_skills(vault: &WorkspaceVault) -> Result<PullSkillsReport, String> {
    let cfg = load_config(vault.root())
        .ok_or_else(|| "Not signed in to Rain Enterprise Cloud.".to_string())?;
    let client = build_http_client()?;
    let resp = client
        .get(format!("{}/v1/skills/registry", cfg.server_url))
        .header("Authorization", format!("Bearer {}", cfg.token))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("Failed pulling Enterprise skills: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Enterprise skills registry returned HTTP {}", resp.status()));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|_| "Invalid JSON from Enterprise skills registry".to_string())?;

    let mut pulled = Vec::new();
    let mut depts = std::collections::BTreeSet::new();

    if let Some(arr) = body["skills"].as_array() {
        for sk in arr.iter().take(60) {
            let status = sk.get("status").and_then(|v| v.as_str()).unwrap_or("");
            if status == "archived" {
                continue;
            }
            let id = sk.get("id").and_then(|v| v.as_str()).unwrap_or("ent_skill");
            let slug = sk
                .get("slug")
                .and_then(|v| v.as_str())
                .unwrap_or(id);
            let name = sk.get("name").and_then(|v| v.as_str()).unwrap_or(slug);
            let desc = sk
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("Enterprise department skill synced from Rain.");
            let dept = sk
                .get("departmentLabel")
                .or_else(|| sk.get("brainLabel"))
                .or_else(|| sk.get("departmentId"))
                .and_then(|v| v.as_str())
                .unwrap_or("Enterprise");
            let ver = sk.get("version").and_then(|v| v.as_str()).unwrap_or("1.0.0");
            let md = sk
                .get("skillMd")
                .or_else(|| sk.get("instructions"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(desc);

            if vault
                .save_enterprise_skill(id, slug, name, desc, dept, ver, md)
                .is_ok()
            {
                pulled.push(name.to_string());
                depts.insert(dept.to_string());
            }
        }
    }

    Ok(PullSkillsReport {
        pulled_count: pulled.len(),
        departments: depts.into_iter().collect(),
        skills: pulled,
    })
}

/// Fetches live authorized department Ontology summaries from Rain Enterprise (`GET /v1/ontologies`).
pub async fn fetch_enterprise_ontologies(vault_root: &Path) -> Result<Value, String> {
    let cfg = load_config(vault_root)
        .ok_or_else(|| "Not signed in to Rain Enterprise Cloud.".to_string())?;
    let client = build_http_client()?;
    let resp = client
        .get(format!("{}/v1/ontologies", cfg.server_url))
        .header("Authorization", format!("Bearer {}", cfg.token))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("Failed loading Enterprise ontologies: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Enterprise ontologies returned HTTP {}", resp.status()));
    }
    resp.json::<Value>()
        .await
        .map_err(|_| "Invalid JSON from Enterprise ontologies".to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPushItem {
    #[serde(default)]
    pub note_id: Option<String>,
    #[serde(default)]
    pub meeting_id: Option<String>,
    pub target_brain_id: String,
    #[serde(default)]
    pub acknowledged_flags: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPushRequest {
    pub items: Vec<BatchPushItem>,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPushItemOutcome {
    pub item_id: String,
    pub target_brain_id: String,
    pub ok: bool,
    pub result: Option<Value>,
    pub error: Option<String>,
}

/// Pushes a batch of local notes and/or meetings to their matched Enterprise Department Brains,
/// running every item through the server-side Privacy Firewall and returning per-item receipts.
pub async fn batch_push_to_enterprise(
    vault: &WorkspaceVault,
    req: BatchPushRequest,
) -> Result<Vec<BatchPushItemOutcome>, String> {
    let mut outcomes = Vec::new();
    let meetings = vault.load_meetings();

    for item in req.items.into_iter().take(20) {
        if let Some(nid) = item.note_id {
            let push_req = EnterprisePushRequest {
                note_id: Some(nid.clone()),
                title: None,
                content: None,
                target_brain_id: item.target_brain_id.clone(),
                dry_run: req.dry_run,
                acknowledged_flags: item.acknowledged_flags,
                include_page: true,
                include_structured: true,
            };
            match push_to_enterprise(vault, push_req).await {
                Ok(v) => outcomes.push(BatchPushItemOutcome {
                    item_id: nid,
                    target_brain_id: item.target_brain_id,
                    ok: true,
                    result: Some(v),
                    error: None,
                }),
                Err(e) => outcomes.push(BatchPushItemOutcome {
                    item_id: nid,
                    target_brain_id: item.target_brain_id,
                    ok: false,
                    result: None,
                    error: Some(e),
                }),
            }
        } else if let Some(mid) = item.meeting_id {
            if let Some(mtg) = meetings.iter().find(|m| m.id == mid) {
                let mut content = format!(
                    "# {}\n\nSummary: {}\n\n",
                    mtg.title, mtg.summary
                );
                if !mtg.decisions.is_empty() {
                    for d in &mtg.decisions {
                        content.push_str(&format!("Decision: {d}\n"));
                    }
                }
                if !mtg.action_items.is_empty() {
                    for a in &mtg.action_items {
                        content.push_str(&format!("- [ ] {}\n", a.text));
                    }
                }
                if !mtg.risks.is_empty() {
                    for r in &mtg.risks {
                        content.push_str(&format!("Risk: {r}\n"));
                    }
                }
                content.push_str("\n");
                content.push_str(&mtg.transcript);

                let push_req = EnterprisePushRequest {
                    note_id: None,
                    title: Some(mtg.title.clone()),
                    content: Some(content),
                    target_brain_id: item.target_brain_id.clone(),
                    dry_run: req.dry_run,
                    acknowledged_flags: item.acknowledged_flags,
                    include_page: true,
                    include_structured: true,
                };
                match push_to_enterprise(vault, push_req).await {
                    Ok(v) => outcomes.push(BatchPushItemOutcome {
                        item_id: mid,
                        target_brain_id: item.target_brain_id,
                        ok: true,
                        result: Some(v),
                        error: None,
                    }),
                    Err(e) => outcomes.push(BatchPushItemOutcome {
                        item_id: mid,
                        target_brain_id: item.target_brain_id,
                        ok: false,
                        result: None,
                        error: Some(e),
                    }),
                }
            } else {
                outcomes.push(BatchPushItemOutcome {
                    item_id: mid,
                    target_brain_id: item.target_brain_id,
                    ok: false,
                    result: None,
                    error: Some("Meeting not found".into()),
                });
            }
        }
    }
    Ok(outcomes)
}

#[cfg(test)]
mod tests {
    use super::validate_enterprise_url;

    #[test]
    fn normalizes_cloudflare_and_localhost_urls() {
        assert_eq!(
            validate_enterprise_url("https://secondary-api-dev.tony-walteur.workers.dev").unwrap(),
            "https://secondary-mcp-dev.tony-walteur.workers.dev/bridge"
        );
        assert_eq!(
            validate_enterprise_url("https://secondary-mcp-dev.tony-walteur.workers.dev").unwrap(),
            "https://secondary-mcp-dev.tony-walteur.workers.dev/bridge"
        );
        assert_eq!(
            validate_enterprise_url("https://secondary-mcp-dev.tony-walteur.workers.dev/bridge/").unwrap(),
            "https://secondary-mcp-dev.tony-walteur.workers.dev/bridge"
        );
        assert_eq!(
            validate_enterprise_url("http://localhost:8787/").unwrap(),
            "http://localhost:8787"
        );
        assert!(validate_enterprise_url("http://insecure.example.com").is_err());
    }
}
