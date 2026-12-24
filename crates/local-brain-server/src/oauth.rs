//! Pure-Rust RFC 8252 Native App OAuth 2.0 + PKCE (S256) Engine for Mercury Brain.
//!
//! Enables zero-API-key, one-click browser sign-in for:
//! - Google Gmail, Google Calendar, Google Drive
//! - Microsoft 365 (Outlook Mail & Calendar)
//! - GitHub, Linear, Slack, Notion
//! - Rain Enterprise Brain 1-click browser pairing
//!
//! Security Invariants:
//! - CSPRNG 256-bit PKCE `code_verifier` + SHA-256 `S256` `code_challenge`.
//! - Single-use cryptographic `state` with 10-minute TTL (prevents CSRF & replay).
//! - All access tokens, refresh tokens, and optional OAuth client secrets are sealed via
//!   `keychain::seal_secret` (macOS Keychain `dev.rain.mercury` / AES-256-GCM fallback).
//! - Zero plaintext tokens ever touch `.rain/oauth_connections.json`.
//! - Every outbound token exchange passes `security::validate_outbound_url_ssrf` with redirects disabled.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::Duration;

use base64::Engine;
use chrono::{DateTime, Utc};
use crew_core::actions::{self, Act};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::keychain::{OpenError, delete_of_vault, open_bound, seal_bound, vault_account, vault_field};
use crate::security::validate_outbound_url_ssrf;

const CONNECTIONS_FILE: &str = ".rain/oauth_connections.json";
const APP_CONFIGS_FILE: &str = ".rain/oauth_apps.json";
const PENDING_TTL_SECS: i64 = 600;
/// The broker address a person entered on this computer. The one in the vault counts only if it
/// is the same, so that editing the vault cannot send sign-ins to another server.
const APPROVED_BROKER: &str = "oauth_broker.txt";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OAuthProvider {
    GoogleGmail,
    GoogleCalendar,
    GoogleDrive,
    Microsoft365,
    Github,
    Linear,
    Slack,
    Notion,
}

impl OAuthProvider {
    pub const ALL: &'static [OAuthProvider] = &[
        OAuthProvider::GoogleGmail,
        OAuthProvider::GoogleCalendar,
        OAuthProvider::GoogleDrive,
        OAuthProvider::Microsoft365,
        OAuthProvider::Github,
        OAuthProvider::Linear,
        OAuthProvider::Slack,
        OAuthProvider::Notion,
    ];

    pub fn from_str_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "google_gmail" | "gmail" => Some(Self::GoogleGmail),
            "google_calendar" | "calendar" => Some(Self::GoogleCalendar),
            "google_drive" | "drive" => Some(Self::GoogleDrive),
            "microsoft_365" | "microsoft" | "outlook" => Some(Self::Microsoft365),
            "github" => Some(Self::Github),
            "linear" => Some(Self::Linear),
            "slack" => Some(Self::Slack),
            "notion" => Some(Self::Notion),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::GoogleGmail => "google_gmail",
            Self::GoogleCalendar => "google_calendar",
            Self::GoogleDrive => "google_drive",
            Self::Microsoft365 => "microsoft_365",
            Self::Github => "github",
            Self::Linear => "linear",
            Self::Slack => "slack",
            Self::Notion => "notion",
        }
    }

    /// Credential family key so Gmail, Calendar & Drive share one Google OAuth App registration.
    pub fn app_family(self) -> &'static str {
        match self {
            Self::GoogleGmail | Self::GoogleCalendar | Self::GoogleDrive => "google",
            Self::Microsoft365 => "microsoft",
            Self::Github => "github",
            Self::Linear => "linear",
            Self::Slack => "slack",
            Self::Notion => "notion",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::GoogleGmail => "Gmail",
            Self::GoogleCalendar => "Google Calendar",
            Self::GoogleDrive => "Google Drive",
            Self::Microsoft365 => "Microsoft 365",
            Self::Github => "GitHub",
            Self::Linear => "Linear",
            Self::Slack => "Slack",
            Self::Notion => "Notion",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::GoogleGmail => "Copies recent mail into your vault as notes.",
            Self::GoogleCalendar => "Brings your calendar into Mercury, so it can prepare meetings.",
            Self::GoogleDrive => "Copies recently changed Google Docs into your vault.",
            Self::Microsoft365 => "Copies Outlook mail and calendar events into your vault.",
            Self::Github => "Copies the issues and pull requests assigned to you into your vault as notes.",
            Self::Linear => "Copies the Linear issues assigned to you into your vault as notes.",
            Self::Slack => "Copies recent channel messages into your vault, so you can search them.",
            Self::Notion => "Copies Notion pages into your vault as notes.",
        }
    }

    pub fn category(self) -> &'static str {
        match self {
            Self::GoogleGmail | Self::GoogleCalendar | Self::GoogleDrive => "Google Workspace",
            Self::Microsoft365 => "Microsoft",
            Self::Github | Self::Linear => "Engineering",
            Self::Slack | Self::Notion => "Collaboration",
        }
    }

    pub fn authorize_url(self) -> &'static str {
        match self {
            Self::GoogleGmail | Self::GoogleCalendar | Self::GoogleDrive => {
                "https://accounts.google.com/o/oauth2/v2/auth"
            }
            Self::Microsoft365 => "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            Self::Github => "https://github.com/login/oauth/authorize",
            Self::Linear => "https://linear.app/oauth/authorize",
            Self::Slack => "https://slack.com/oauth/v2/authorize",
            Self::Notion => "https://api.notion.com/v1/oauth/authorize",
        }
    }

    pub fn token_url(self) -> &'static str {
        match self {
            Self::GoogleGmail | Self::GoogleCalendar | Self::GoogleDrive => {
                "https://oauth2.googleapis.com/token"
            }
            Self::Microsoft365 => "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            Self::Github => "https://github.com/login/oauth/access_token",
            Self::Linear => "https://api.linear.app/oauth/token",
            Self::Slack => "https://slack.com/api/oauth.v2.access",
            Self::Notion => "https://api.notion.com/v1/oauth/token",
        }
    }

    pub fn scopes(self) -> &'static [&'static str] {
        match self {
            Self::GoogleGmail => &[
                "https://www.googleapis.com/auth/gmail.readonly",
                "https://www.googleapis.com/auth/userinfo.email",
            ],
            Self::GoogleCalendar => &[
                "https://www.googleapis.com/auth/calendar.readonly",
                "https://www.googleapis.com/auth/userinfo.email",
            ],
            Self::GoogleDrive => &[
                "https://www.googleapis.com/auth/drive.readonly",
                "https://www.googleapis.com/auth/userinfo.email",
            ],
            Self::Microsoft365 => &[
                "openid",
                "profile",
                "email",
                "offline_access",
                "Mail.Read",
                "Calendars.Read",
                "User.Read",
            ],
            Self::Github => &["read:user", "repo"],
            Self::Linear => &["read"],
            Self::Slack => &["channels:history", "channels:read", "users:read"],
            Self::Notion => &["read_content"],
        }
    }

    pub fn env_client_id_var(self) -> &'static str {
        match self.app_family() {
            "google" => "MERCURY_GOOGLE_CLIENT_ID",
            "microsoft" => "MERCURY_MICROSOFT_CLIENT_ID",
            "github" => "MERCURY_GITHUB_CLIENT_ID",
            "linear" => "MERCURY_LINEAR_CLIENT_ID",
            "slack" => "MERCURY_SLACK_CLIENT_ID",
            "notion" => "MERCURY_NOTION_CLIENT_ID",
            _ => "MERCURY_OAUTH_CLIENT_ID",
        }
    }

    pub fn env_client_secret_var(self) -> &'static str {
        match self.app_family() {
            "google" => "MERCURY_GOOGLE_CLIENT_SECRET",
            "microsoft" => "MERCURY_MICROSOFT_CLIENT_SECRET",
            "github" => "MERCURY_GITHUB_CLIENT_SECRET",
            "linear" => "MERCURY_LINEAR_CLIENT_SECRET",
            "slack" => "MERCURY_SLACK_CLIENT_SECRET",
            "notion" => "MERCURY_NOTION_CLIENT_SECRET",
            _ => "MERCURY_OAUTH_CLIENT_SECRET",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PendingOAuthFlow {
    pub state: String,
    pub provider: OAuthProvider,
    /// The vault that asked. The sign-in is saved nowhere else.
    pub vault: PathBuf,
    pub code_verifier: String,
    pub redirect_uri: String,
    pub token_url_override: Option<String>,
    pub use_broker_url: Option<String>,
    pub created_at: DateTime<Utc>,
}

pub type PendingOAuthStore = Arc<RwLock<HashMap<String, PendingOAuthFlow>>>;

pub fn new_pending_oauth_store() -> PendingOAuthStore {
    Arc::new(RwLock::new(HashMap::new()))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct OAuthAppSecretRecord {
    pub client_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret_sealed: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct OAuthAppsDisk {
    #[serde(default)]
    pub broker_url: Option<String>,
    #[serde(default)]
    pub families: HashMap<String, OAuthAppSecretRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthAppFamilyStatus {
    pub family: String,
    pub label: String,
    pub configured: bool,
    pub source: String, // broker | env | settings | unconfigured
    pub client_id_hint: Option<String>,
    pub has_client_secret: bool,
    pub env_var_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthAppsSummary {
    pub broker_url: Option<String>,
    /// A broker the vault names that was not entered on this computer. It is not used.
    pub unapproved_broker_url: Option<String>,
    pub families: Vec<OAuthAppFamilyStatus>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveOAuthAppRequest {
    pub family: String,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub client_secret: Option<String>,
    #[serde(default)]
    pub broker_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredOAuthConnection {
    pub provider: OAuthProvider,
    pub connected: bool,
    pub account_email: Option<String>,
    pub account_name: Option<String>,
    pub scopes: Vec<String>,
    pub access_token_sealed: Option<String>,
    pub refresh_token_sealed: Option<String>,
    pub expires_at: Option<String>,
    pub watermark: Option<String>,
    pub synced_count: usize,
    pub last_sync_at: Option<String>,
    pub last_error: Option<String>,
    #[serde(default)]
    pub paused: bool,
    #[serde(default = "default_interval")]
    pub sync_interval_mins: u32,
    pub connected_at: String,
    /// Documents that could not be read, each to be tried again on its own.
    #[serde(default)]
    pub failed: Vec<FailedCopy>,
    /// Set when a first copy took over a day and was started again. Cleared by a copy that ends.
    #[serde(default)]
    pub restarted_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FailedCopy {
    pub reference: String,
    /// Empty when a copy is already in the vault, which then names it.
    pub name: String,
    pub why: String,
}

fn default_interval() -> u32 {
    30
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthProviderView {
    pub id: String,
    pub name: String,
    pub category: String,
    pub family: String,
    pub description: String,
    pub scopes: Vec<String>,
    pub redirect_uri: String,
    pub ready_for_one_click: bool,
    pub client_source: String,
    pub connected: bool,
    pub pending_browser_auth: bool,
    pub account_email: Option<String>,
    pub account_name: Option<String>,
    pub synced_count: usize,
    pub last_sync_at: Option<String>,
    pub last_error: Option<String>,
    pub watermark: Option<String>,
    pub paused: bool,
    pub sync_interval_mins: u32,
    pub failed: Vec<FailedCopy>,
    pub restarted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartOAuthResponse {
    pub ok: bool,
    pub provider: String,
    pub state: String,
    pub authorize_url: String,
    pub redirect_uri: String,
    pub launched_browser: bool,
}

pub fn generate_pkce_pair() -> Result<(String, String), String> {
    app_directory::oauth::pkce().map_err(|e| e.to_string())
}

pub fn generate_oauth_state() -> Result<String, String> {
    app_directory::oauth::state().map_err(|e| e.to_string())
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for &b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

/// One change to the sign-in files at a time: each is read, changed and written whole.
fn alone() -> MutexGuard<'static, ()> {
    static CHANGING: Mutex<()> = Mutex::new(());
    CHANGING.lock().unwrap_or_else(|held| held.into_inner())
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    workspace_core::write_private(path, &bytes).map_err(|e| e.to_string())
}

/// The vaults of people on a server, each with the company's folder. The app registrations and the
/// privacy setting there count for them, not ones beside their notes.
fn companies() -> MutexGuard<'static, BTreeMap<PathBuf, PathBuf>> {
    static SERVED: Mutex<BTreeMap<PathBuf, PathBuf>> = Mutex::new(BTreeMap::new());
    SERVED.lock().unwrap_or_else(|held| held.into_inner())
}

pub(crate) fn served_by(vault: &Path, company: PathBuf) {
    companies().insert(vault.to_path_buf(), company);
}

/// Where app registrations and settings of this vault are kept: beside it, on a person's own computer.
fn company_of(vault: &Path) -> PathBuf {
    companies().get(vault).cloned().unwrap_or_else(|| vault.to_path_buf())
}

/// The address a sign-in comes back to. A server has one for all of them.
fn redirect_for(public_url: &str, provider: OAuthProvider) -> String {
    let base = public_url.trim_end_matches('/');
    if guard::policy::on_server() {
        format!("{base}{}", crate::door::RETURN_PATH)
    } else {
        format!("{base}/api/oauth/{}/callback", provider.id())
    }
}

fn load_apps_disk(vault_root: &Path) -> Result<OAuthAppsDisk, String> {
    let vault_root = &company_of(vault_root);
    Ok(workspace_core::files::settings(&vault_root.join(APP_CONFIGS_FILE))?.unwrap_or_default())
}

/// Whether saving `req` would replace or remove a client secret that is stored.
pub fn replaces_app_secret(vault_root: &Path, req: &SaveOAuthAppRequest) -> Result<bool, String> {
    let disk = load_apps_disk(vault_root)?;
    let family = req.family.trim().to_ascii_lowercase();
    let stored = disk.families.get(&family).is_some_and(|app| app.client_secret_sealed.is_some());
    let blank = |value: &Option<String>| value.as_deref().is_none_or(|value| value.trim().is_empty());
    Ok(stored && (blank(&req.client_id) || !blank(&req.client_secret)))
}

pub fn load_all_connections(vault_root: &Path) -> Result<HashMap<String, StoredOAuthConnection>, String> {
    Ok(workspace_core::files::settings(&vault_root.join(CONNECTIONS_FILE))?.unwrap_or_default())
}

pub fn save_all_connections(
    vault_root: &Path,
    map: &HashMap<String, StoredOAuthConnection>,
) -> Result<(), String> {
    write_json(&vault_root.join(CONNECTIONS_FILE), map)
}

/// Whether a new sign-in would take the place of one that is stored. A damaged file may hold one.
pub(crate) fn signed_in(vault_root: &Path, provider: OAuthProvider) -> bool {
    load_all_connections(vault_root).map_or(true, |all| all.get(provider.id()).is_some_and(|stored| stored.connected))
}

/// Loads, changes and saves the connections as one step. Nothing is saved when `change` refuses.
pub(crate) fn change_connections<T>(
    vault_root: &Path,
    change: impl FnOnce(&mut HashMap<String, StoredOAuthConnection>) -> Result<T, String>,
) -> Result<T, String> {
    let _alone = alone();
    let mut map = load_all_connections(vault_root)?;
    let done = change(&mut map)?;
    save_all_connections(vault_root, &map)?;
    Ok(done)
}

fn address(raw: &str) -> Option<String> {
    Some(raw.trim().trim_end_matches('/').to_string()).filter(|s| !s.is_empty())
}

/// The broker set in this computer's environment.
fn env_broker() -> Option<String> {
    std::env::var("MERCURY_OAUTH_BROKER_URL").ok().and_then(|url| address(&url))
}

fn approval_file(vault_root: &Path) -> PathBuf {
    workspace_core::state::dir_for(&company_of(vault_root)).join(APPROVED_BROKER)
}

/// The broker the settings name, entered here or not.
fn configured_broker(vault_root: &Path) -> Option<String> {
    env_broker().or_else(|| load_apps_disk(vault_root).ok()?.broker_url.as_deref().and_then(address))
}

/// The broker the settings name while this computer does not use it.
fn unapproved_broker(vault_root: &Path) -> Option<String> {
    configured_broker(vault_root).filter(|_| resolve_broker_url(vault_root).is_none())
}

/// The broker that new sign-ins may use.
fn resolve_broker_url(vault_root: &Path) -> Option<String> {
    let approved = || fs::read_to_string(approval_file(vault_root)).ok();
    env_broker().or_else(|| configured_broker(vault_root).filter(|url| approved().as_deref() == Some(url)))
}

fn resolve_provider_client(
    vault_root: &Path,
    provider: OAuthProvider,
) -> (Option<String>, Option<String>, &'static str) {
    let vault_root = &company_of(vault_root);
    // 1. Check Rain Edge OAuth Broker first (zero client IDs needed on desktop!)
    if resolve_broker_url(vault_root).is_some() {
        return (Some("broker".into()), None, "broker");
    }
    // 2. Check Settings-stored OAuth app credentials (sealed in Keychain)
    let disk = load_apps_disk(vault_root).unwrap_or_default();
    if let Some(rec) = disk.families.get(provider.app_family())
        && !rec.client_id.trim().is_empty()
    {
        let sec = rec
            .client_secret_sealed
            .as_deref()
            .and_then(|s| {
                let field = vault_field(vault_root, &secret_field(provider.app_family()), s);
                let address = family_address(provider.app_family());
                open_bound(vault_root, &field, s, address, &[address]).ok()
            })
            .filter(|s| !s.trim().is_empty());
        return (Some(rec.client_id.trim().to_string()), sec, "settings");
    }
    // 3. Check environment variables
    if let Ok(cid) = std::env::var(provider.env_client_id_var())
        && !cid.trim().is_empty()
    {
        let sec = std::env::var(provider.env_client_secret_var())
            .ok()
            .filter(|s| !s.trim().is_empty());
        return (Some(cid.trim().to_string()), sec, "env");
    }
    (None, None, "unconfigured")
}

pub fn get_oauth_apps_summary(vault_root: &Path) -> OAuthAppsSummary {
    let broker_url = resolve_broker_url(vault_root);
    let families_meta: &[(&str, &str, OAuthProvider)] = &[
        ("google", "Google (Gmail, Calendar, Drive)", OAuthProvider::GoogleGmail),
        ("microsoft", "Microsoft 365 (Outlook & Calendar)", OAuthProvider::Microsoft365),
        ("github", "GitHub", OAuthProvider::Github),
        ("linear", "Linear", OAuthProvider::Linear),
        ("slack", "Slack", OAuthProvider::Slack),
        ("notion", "Notion", OAuthProvider::Notion),
    ];
    let families = families_meta
        .iter()
        .map(|(fam, label, sample_prov)| {
            let (cid, sec, src) = resolve_provider_client(vault_root, *sample_prov);
            let hint = cid.as_deref().map(|c| {
                if c == "broker" {
                    "Rain Edge Broker".to_string()
                } else if c.len() > 14 {
                    format!("{}…{}", &c[..8], &c[c.len() - 4..])
                } else {
                    c.to_string()
                }
            });
            OAuthAppFamilyStatus {
                family: (*fam).to_string(),
                label: (*label).to_string(),
                configured: cid.is_some(),
                source: src.to_string(),
                client_id_hint: hint,
                has_client_secret: sec.is_some(),
                env_var_hint: sample_prov.env_client_id_var().to_string(),
            }
        })
        .collect();
    OAuthAppsSummary {
        unapproved_broker_url: unapproved_broker(vault_root),
        broker_url,
        families,
    }
}

pub async fn save_oauth_app_config(
    vault_root: &Path,
    req: SaveOAuthAppRequest,
) -> Result<OAuthAppsSummary, String> {
    let broker = match req.broker_url.as_deref().map(str::trim) {
        Some(url) if !url.is_empty() => Some(Some(validate_outbound_url_ssrf(url, true).await?)),
        Some(_) => Some(None),
        None => None,
    };
    let vault_root = &company_of(vault_root);
    let alone = alone();
    let mut disk = load_apps_disk(vault_root)?;
    // The form is blank for a broker that was not entered here, so blank does not mean remove it.
    if let Some(broker) = broker.filter(|url| url.is_some() || unapproved_broker(vault_root).is_none()) {
        let approval = approval_file(vault_root);
        match &broker {
            Some(url) => workspace_core::write_private(&approval, url.as_bytes()).map_err(|e| e.to_string())?,
            None => drop(fs::remove_file(approval)),
        }
        disk.broker_url = broker;
    }
    let fam = req.family.trim().to_ascii_lowercase();
    if matches!(fam.as_str(), "google" | "microsoft" | "github" | "linear" | "slack" | "notion") {
        let cid = req.client_id.unwrap_or_default().trim().to_string();
        if cid.is_empty() {
            disk.families.remove(&fam);
            delete_of_vault(vault_root, &secret_field(&fam));
        } else {
            let sealed_sec = match req.client_secret.map(|s| s.trim().to_string()) {
                Some(s) if !s.is_empty() => {
                    let account = vault_account(vault_root, &secret_field(&fam));
                    Some(seal_bound(vault_root, &account, &s, family_address(&fam))?)
                }
                _ => disk
                    .families
                    .get(&fam)
                    .and_then(|r| r.client_secret_sealed.clone()),
            };
            disk.families.insert(
                fam,
                OAuthAppSecretRecord {
                    client_id: cid,
                    client_secret_sealed: sealed_sec,
                },
            );
        }
    }
    write_json(&vault_root.join(APP_CONFIGS_FILE), &disk)?;
    drop(alone);
    Ok(get_oauth_apps_summary(vault_root))
}

pub fn list_oauth_providers(
    vault_root: &Path,
    public_url: &str,
    pending: &PendingOAuthStore,
) -> Vec<OAuthProviderView> {
    let (conns, damaged) = match load_all_connections(vault_root) {
        Ok(conns) => (conns, None),
        Err(why) => (HashMap::new(), Some(why)),
    };
    let now = Utc::now();
    let pending_providers: std::collections::HashSet<OAuthProvider> = pending
        .read()
        .map(|g| {
            g.values()
                .filter(|f| (now - f.created_at).num_seconds() <= PENDING_TTL_SECS)
                .map(|f| f.provider)
                .collect()
        })
        .unwrap_or_default();

    OAuthProvider::ALL
        .iter()
        .map(|&p| {
            let (cid, _, src) = resolve_provider_client(vault_root, p);
            let stored = conns.get(p.id());
            let redirect_uri = redirect_for(public_url, p);
            OAuthProviderView {
                id: p.id().to_string(),
                name: p.display_name().to_string(),
                category: p.category().to_string(),
                family: p.app_family().to_string(),
                description: p.description().to_string(),
                scopes: p.scopes().iter().map(|s| (*s).to_string()).collect(),
                redirect_uri,
                ready_for_one_click: cid.is_some(),
                client_source: src.to_string(),
                connected: stored.map(|s| s.connected).unwrap_or(false),
                pending_browser_auth: pending_providers.contains(&p),
                account_email: stored.and_then(|s| s.account_email.clone()),
                account_name: stored.and_then(|s| s.account_name.clone()),
                synced_count: stored.map(|s| s.synced_count).unwrap_or(0),
                failed: stored.map(|s| s.failed.clone()).unwrap_or_default(),
                restarted: stored.is_some_and(|s| s.restarted_at.is_some()),
                last_sync_at: stored.and_then(|s| s.last_sync_at.clone()),
                last_error: damaged.clone().or_else(|| stored.and_then(|s| s.last_error.clone())),
                watermark: stored.and_then(|s| s.watermark.clone()),
                paused: stored.map(|s| s.paused).unwrap_or(false),
                sync_interval_mins: stored.map(|s| s.sync_interval_mins).unwrap_or(30),
            }
        })
        .collect()
}

/// Whether the organisation allows this account app.
pub(crate) fn may_use(vault_root: &Path, provider: OAuthProvider) -> Result<(), String> {
    let policy = guard::policy::Policy::current(Some(&company_of(vault_root)));
    policy.app(&[provider.display_name(), provider.id()]).map_err(|why| why.message)
}

/// "On-device only" covers sign-ins and what they read, not just models.
pub(crate) fn may_leave(vault_root: &Path, address: &str) -> Result<(), String> {
    let vault_root = &company_of(vault_root);
    let Err(why) = guard::policy::outbound(Some(vault_root), address, false) else { return Ok(()) };
    if guard::policy::Policy::current(Some(vault_root)).on_device_only {
        return Err(why.message);
    }
    let host = reqwest::Url::parse(address).ok().and_then(|url| url.host_str().map(str::to_owned));
    let host = host.unwrap_or_else(|| "another computer".into());
    Err(format!("On-device only is on, so nothing was sent to {host}. To connect and sync accounts, {}.", guard::policy::switch()))
}

/// What the client secret of an app family is sealed for.
fn family_address(family: &str) -> &'static str {
    let provider = OAuthProvider::ALL.iter().find(|provider| provider.app_family() == family);
    provider.map_or("", |provider| provider.token_url())
}

fn secret_field(family: &str) -> String {
    format!("oauth_app_{family}_secret")
}

/// The access token of a connection, also one an earlier version saved without an address.
fn open_access(vault_root: &Path, provider: OAuthProvider, sealed: &str) -> Option<String> {
    let field = vault_field(vault_root, &format!("oauth_{}_access", provider.id()), sealed);
    let address = provider.token_url();
    open_bound(vault_root, &field, sealed, address, &[address]).ok().filter(|token| !token.trim().is_empty())
}

fn seal_access(vault_root: &Path, provider: OAuthProvider, token: &str) -> Result<String, String> {
    let account = vault_account(vault_root, &format!("oauth_{}_access", provider.id()));
    seal_bound(vault_root, &account, token, provider.token_url())
}

/// Launches the user's real OS browser to complete OAuth consent (never blocks).
pub fn launch_system_browser(url: &str) -> bool {
    // A server opens nothing on its own machine.
    if guard::policy::on_server() {
        return false;
    }
    if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1") && !url.starts_with("http://localhost") {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        return std::process::Command::new("open").arg(url).spawn().is_ok();
    }
    #[cfg(target_os = "linux")]
    {
        if std::env::var("DISPLAY").is_err() && std::env::var("WAYLAND_DISPLAY").is_err() {
            return false;
        }
        return std::process::Command::new("xdg-open").arg(url).spawn().is_ok();
    }
    #[cfg(target_os = "windows")]
    {
        return std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .is_ok();
    }
    #[allow(unreachable_code)]
    false
}

/// Starts a real RFC 8252 PKCE OAuth 2.0 flow and opens the provider consent screen in the browser.
pub fn start_oauth_flow(
    vault_root: &Path,
    public_url: &str,
    pending: &PendingOAuthStore,
    provider: OAuthProvider,
    open_browser: bool,
    token_url_override: Option<String>,
) -> Result<StartOAuthResponse, String> {
    load_apps_disk(vault_root)?;
    let broker_url = resolve_broker_url(vault_root);
    if let Some(other) = unapproved_broker(vault_root) {
        return Err(format!(
            "This vault names a sign-in broker ({other}) that was not entered on this computer. Enter its address in Settings → OAuth Apps if you trust it."
        ));
    }
    let (client_id_opt, _, _) = resolve_provider_client(vault_root, provider);
    let client_id = client_id_opt.ok_or_else(|| {
        format!(
            "{} OAuth app is not configured yet. Add your {} Desktop OAuth Client ID once in Settings → OAuth Apps (or set {} / MERCURY_OAUTH_BROKER_URL) to enable 1-click browser sign-in.",
            provider.display_name(),
            provider.category(),
            provider.env_client_id_var()
        )
    })?;

    let exchange = token_url_override.clone().or_else(|| broker_url.as_ref().map(|broker| format!("{broker}/exchange")));
    may_use(vault_root, provider)?;
    may_leave(vault_root, exchange.as_deref().unwrap_or(provider.token_url()))?;

    let (code_verifier, code_challenge) = generate_pkce_pair()?;
    let state = generate_oauth_state()?;
    let redirect_uri = redirect_for(public_url, provider);

    let authorize_url = if let Some(ref broker) = broker_url {
        format!(
            "{}/start/{}?redirect_uri={}&state={}&code_challenge={}&code_challenge_method=S256",
            broker,
            provider.id(),
            url_encode(&redirect_uri),
            url_encode(&state),
            url_encode(&code_challenge),
        )
    } else {
        let scope_sep = if matches!(provider, OAuthProvider::Slack) { "," } else { " " };
        let scopes = provider.scopes().join(scope_sep);
        let mut url = format!(
            "{}?client_id={}&redirect_uri={}&response_type=code&state={}&code_challenge={}&code_challenge_method=S256",
            provider.authorize_url(),
            url_encode(&client_id),
            url_encode(&redirect_uri),
            url_encode(&state),
            url_encode(&code_challenge),
        );
        if matches!(provider, OAuthProvider::Slack) {
            url.push_str(&format!("&user_scope={}", url_encode(&scopes)));
        } else if !matches!(provider, OAuthProvider::Notion) {
            url.push_str(&format!("&scope={}", url_encode(&scopes)));
        }
        if matches!(
            provider,
            OAuthProvider::GoogleGmail | OAuthProvider::GoogleCalendar | OAuthProvider::GoogleDrive
        ) {
            url.push_str("&access_type=offline&prompt=consent");
        }
        if matches!(provider, OAuthProvider::Notion) {
            url.push_str("&owner=user");
        }
        url
    };

    // Prune expired pending states and store this single-use state
    if let Ok(mut guard) = pending.write() {
        let now = Utc::now();
        guard.retain(|_, f| (now - f.created_at).num_seconds() <= PENDING_TTL_SECS);
        guard.insert(
            state.clone(),
            PendingOAuthFlow {
                state: state.clone(),
                provider,
                vault: vault_root.to_path_buf(),
                code_verifier,
                redirect_uri: redirect_uri.clone(),
                token_url_override,
                use_broker_url: broker_url,
                created_at: now,
            },
        );
    }

    let launched_browser = if open_browser {
        launch_system_browser(&authorize_url)
    } else {
        false
    };

    Ok(StartOAuthResponse {
        ok: true,
        provider: provider.id().to_string(),
        state,
        authorize_url,
        redirect_uri,
        launched_browser,
    })
}

pub(crate) fn hardened_http_client() -> Result<Client, String> {
    guard::net::client_builder()
        .timeout(Duration::from_secs(20))
        .user_agent("Mercury-by-Rain/0.2")
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

/// Handles `GET /api/oauth/{provider}/callback?code=...&state=...`:
/// validates single-use CSRF state, exchanges code + PKCE verifier for real tokens,
/// seals them in Keychain, and saves connection metadata.
pub async fn complete_oauth_callback(
    vault_root: &Path,
    pending: &PendingOAuthStore,
    provider: OAuthProvider,
    code: &str,
    state: &str,
) -> Result<StoredOAuthConnection, String> {
    if code.trim().is_empty() || state.trim().is_empty() {
        return Err("Missing authorization code or state parameter.".into());
    }

    let flow = {
        let mut guard = pending
            .write()
            .map_err(|_| "Pending OAuth lock poisoned".to_string())?;
        guard.remove(state)
    }
    .ok_or_else(|| "OAuth state expired, invalid, or already consumed. Start the connection again.".to_string())?;

    if flow.vault != vault_root {
        return Err("You switched vaults while signing in. Start the connection again.".into());
    }
    if flow.provider != provider {
        return Err("OAuth callback provider mismatch (rejected for CSRF safety).".into());
    }
    if (Utc::now() - flow.created_at).num_seconds() > PENDING_TTL_SECS {
        return Err("OAuth authorization session expired after 10 minutes. Please retry.".into());
    }

    let (client_id_opt, client_secret_opt, _) = resolve_provider_client(vault_root, provider);
    let token_endpoint = if let Some(ref ov) = flow.token_url_override {
        ov.clone()
    } else if let Some(ref broker) = flow.use_broker_url {
        format!("{broker}/exchange/{}", provider.id())
    } else {
        provider.token_url().to_string()
    };

    // Allow loopback token endpoint ONLY when explicitly injected by tests
    let allow_loopback = flow.token_url_override.is_some() || flow.use_broker_url.is_some();
    let validated_token_url = validate_outbound_url_ssrf(&token_endpoint, allow_loopback).await?;

    may_leave(vault_root, &validated_token_url)?;
    let client = hardened_http_client()?;
    let mut form: Vec<(&str, String)> = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", code.trim().to_string()),
        ("redirect_uri", flow.redirect_uri.clone()),
        ("code_verifier", flow.code_verifier.clone()),
    ];
    if flow.use_broker_url.is_none()
        && let Some(ref cid) = client_id_opt
    {
        form.push(("client_id", cid.clone()));
    }
    if flow.use_broker_url.is_none()
        && let Some(ref sec) = client_secret_opt
        && !matches!(provider, OAuthProvider::Notion)
    {
        form.push(("client_secret", sec.clone()));
    }

    let resp = if matches!(provider, OAuthProvider::Notion) && flow.use_broker_url.is_none() {
        let cid = client_id_opt.as_deref().unwrap_or("");
        let sec = client_secret_opt.as_deref().unwrap_or("");
        let basic = base64::engine::general_purpose::STANDARD.encode(format!("{cid}:{sec}"));
        client
            .post(&validated_token_url)
            .header("Authorization", format!("Basic {basic}"))
            .header("Accept", "application/json")
            .json(&serde_json::json!({
                "grant_type": "authorization_code",
                "code": code.trim(),
                "redirect_uri": flow.redirect_uri,
            }))
            .send()
            .await
            .map_err(|e| format!("Token exchange network error: {e}"))?
    } else {
        client
            .post(&validated_token_url)
            .header("Accept", "application/json")
            .form(&form)
            .send()
            .await
            .map_err(|e| format!("Token exchange network error: {e}"))?
    };

    let status = resp.status();
    let body: Value = crate::body::json(resp)
        .await
        .ok_or_else(|| format!("Provider token endpoint returned non-JSON response ({status})"))?;
    if !status.is_success() || body.get("error").is_some() {
        let msg = body
            .get("error_description")
            .or_else(|| body.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("OAuth token exchange rejected");
        return Err(format!("OAuth exchange failed ({status}): {msg}"));
    }

    // Slack v2 puts user token under `authed_user.access_token`
    let access_token = body
        .pointer("/authed_user/access_token")
        .or_else(|| body.get("access_token"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "OAuth response missing access_token".to_string())?
        .to_string();

    let refresh_token = body
        .pointer("/authed_user/refresh_token")
        .or_else(|| body.get("refresh_token"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(String::from);

    let expires_at = body
        .get("expires_in")
        .and_then(Value::as_i64)
        .map(|secs| (Utc::now() + chrono::Duration::seconds(secs)).to_rfc3339());

    // Fetch identity best-effort from token response or provider profile endpoint
    let mut account_email = body
        .get("email")
        .or_else(|| body.pointer("/owner/user/person/email"))
        .and_then(Value::as_str)
        .map(String::from);
    let mut account_name = body
        .get("workspace_name")
        .or_else(|| body.pointer("/team/name"))
        .or_else(|| body.get("name"))
        .and_then(Value::as_str)
        .map(String::from);

    if account_email.is_none() && flow.token_url_override.is_none() {
        let (em, nm) = fetch_provider_identity(&client, provider, &access_token).await;
        if account_email.is_none() {
            account_email = em;
        }
        if account_name.is_none() {
            account_name = nm;
        }
    }

    let saved = change_connections(vault_root, |conns| {
    let access_sealed = seal_access(vault_root, provider, &access_token)?;
    let refresh_sealed = match refresh_token {
        // The refresh token goes only where the sign-in was completed.
        Some(rt) => Some(seal_bound(
            vault_root,
            &vault_account(vault_root, &format!("oauth_{}_refresh", provider.id())),
            &rt,
            &validated_token_url,
        )?),
        None => None,
    };
    let existing = conns.get(provider.id());
    let rec = StoredOAuthConnection {
        provider,
        connected: true,
        account_email,
        account_name,
        scopes: provider.scopes().iter().map(|s| (*s).to_string()).collect(),
        access_token_sealed: Some(access_sealed),
        refresh_token_sealed: refresh_sealed.or_else(|| existing.and_then(|e| e.refresh_token_sealed.clone())),
        expires_at,
        watermark: existing.and_then(|e| e.watermark.clone()),
        synced_count: existing.map(|e| e.synced_count).unwrap_or(0),
        last_sync_at: existing.and_then(|e| e.last_sync_at.clone()),
        last_error: None,
        paused: false,
        sync_interval_mins: existing.map(|e| e.sync_interval_mins).unwrap_or(30),
        connected_at: Utc::now().to_rfc3339(),
        failed: Vec::new(),
        restarted_at: None,
    };
    conns.insert(provider.id().to_string(), rec.clone());
    Ok(rec)
    })?;
    let act = Act { kind: "sign-in", destination: provider.display_name(), outcome: "connected", ..Act::default() };
    actions::noted(vault_root, &act);
    Ok(saved)
}

async fn fetch_provider_identity(
    client: &Client,
    provider: OAuthProvider,
    access_token: &str,
) -> (Option<String>, Option<String>) {
    match provider {
        OAuthProvider::GoogleGmail | OAuthProvider::GoogleCalendar | OAuthProvider::GoogleDrive => {
            if let Ok(r) = client
                .get("https://www.googleapis.com/oauth2/v2/userinfo")
                .bearer_auth(access_token)
                .send()
                .await
                && let Some(v) = crate::body::json(r).await
            {
                return (
                    v.get("email").and_then(Value::as_str).map(String::from),
                    v.get("name").and_then(Value::as_str).map(String::from),
                );
            }
        }
        OAuthProvider::Microsoft365 => {
            if let Ok(r) = client
                .get("https://graph.microsoft.com/v1.0/me")
                .bearer_auth(access_token)
                .send()
                .await
                && let Some(v) = crate::body::json(r).await
            {
                let em = v
                    .get("mail")
                    .or_else(|| v.get("userPrincipalName"))
                    .and_then(Value::as_str)
                    .map(String::from);
                let nm = v.get("displayName").and_then(Value::as_str).map(String::from);
                return (em, nm);
            }
        }
        OAuthProvider::Github => {
            if let Ok(r) = client
                .get("https://api.github.com/user")
                .bearer_auth(access_token)
                .header("Accept", "application/vnd.github+json")
                .send()
                .await
                && let Some(v) = crate::body::json(r).await
            {
                return (
                    v.get("email")
                        .and_then(Value::as_str)
                        .or_else(|| v.get("login").and_then(Value::as_str))
                        .map(String::from),
                    v.get("name")
                        .or_else(|| v.get("login"))
                        .and_then(Value::as_str)
                        .map(String::from),
                );
            }
        }
        OAuthProvider::Linear => {
            if let Ok(r) = client
                .post("https://api.linear.app/graphql")
                .bearer_auth(access_token)
                .json(&serde_json::json!({"query": "{ viewer { name email } }"}))
                .send()
                .await
                && let Some(v) = crate::body::json(r).await
            {
                return (
                    v.pointer("/data/viewer/email").and_then(Value::as_str).map(String::from),
                    v.pointer("/data/viewer/name").and_then(Value::as_str).map(String::from),
                );
            }
        }
        _ => {}
    }
    (None, None)
}

/// Opens a fresh access token from Keychain, transparently refreshing it via `refresh_token` if expired.
pub async fn ensure_fresh_access_token(
    vault_root: &Path,
    provider: OAuthProvider,
) -> Result<String, String> {
    // Two refreshes at once would spend the same refresh token twice.
    static REFRESHING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _turn = REFRESHING.lock().await;
    let name = provider.display_name();
    let rec = load_all_connections(vault_root)?
        .remove(provider.id())
        .filter(|c| c.connected)
        .ok_or_else(|| format!("{name} is not connected. Click Connect to sign in via browser."))?;

    let needs_refresh = rec
        .expires_at
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|exp| exp.with_timezone(&Utc) <= Utc::now() + chrono::Duration::seconds(60))
        .unwrap_or(false);

    if !needs_refresh
        && let Some(ref sealed) = rec.access_token_sealed
        && let Some(tok) = open_access(vault_root, provider, sealed)
    {
        return Ok(tok);
    }

    // Attempt transparent refresh using refresh_token
    if let Some(ref rt_sealed) = rec.refresh_token_sealed {
        let broker_url = configured_broker(vault_root);
        let through = |broker: &str| format!("{broker}/refresh/{}", provider.id());
        let refresh_url = broker_url.as_deref().map_or_else(|| provider.token_url().to_string(), through);
        // A broker from the environment was chosen on this computer.
        let env = env_broker().map(|broker| through(&broker));
        let known: Vec<&str> = [Some(provider.token_url()), env.as_deref()].into_iter().flatten().collect();
        let field = vault_field(vault_root, &format!("oauth_{}_refresh", provider.id()), rt_sealed);
        let rt = match open_bound(vault_root, &field, rt_sealed, &refresh_url, &known) {
            Ok(rt) => Some(rt),
            Err(OpenError::Unreadable(_)) => None,
            Err(OpenError::OtherAddress(why)) => return Err(format!("Connect {name} again. {why}")),
        };
        if let Some(rt) = rt {
            let (cid_opt, sec_opt, _) = resolve_provider_client(vault_root, provider);
            let validated = validate_outbound_url_ssrf(&refresh_url, broker_url.is_some()).await?;
            may_leave(vault_root, &validated)?;
            let client = hardened_http_client()?;
            let mut form: Vec<(&str, String)> = vec![
                ("grant_type", "refresh_token".to_string()),
                ("refresh_token", rt),
            ];
            if broker_url.is_none()
                && let Some(cid) = cid_opt
            {
                form.push(("client_id", cid));
            }
            if broker_url.is_none()
                && let Some(sec) = sec_opt
            {
                form.push(("client_secret", sec));
            }
            if let Ok(resp) = client
                .post(&validated)
                .header("Accept", "application/json")
                .form(&form)
                .send()
                .await
                && resp.status().is_success()
                && let Some(body) = crate::body::json(resp).await
            {
                let token = |key: &str| {
                    body.pointer(&format!("/authed_user/{key}"))
                        .or_else(|| body.get(key))
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                };
                if let Some(new_access) = token("access_token") {
                    keep_refreshed(vault_root, provider, &rec, new_access, token("refresh_token"), &validated, body.get("expires_in").and_then(Value::as_i64))?;
                    return Ok(new_access.to_string());
                }
            }
        }
    }

    // Fall back to existing access token if refresh wasn't supported
    if let Some(ref sealed) = rec.access_token_sealed
        && let Some(tok) = open_access(vault_root, provider, sealed)
    {
        return Ok(tok);
    }

    Err(format!("{name} session expired. Click Reconnect to sign in again."))
}

/// Saves what a refresh gave, into the connection as it is now. The person may have paused,
/// disconnected or signed in again while the provider was answering.
fn keep_refreshed(
    vault_root: &Path,
    provider: OAuthProvider,
    before: &StoredOAuthConnection,
    access: &str,
    rotated: Option<&str>,
    asked: &str,
    expires_in: Option<i64>,
) -> Result<(), String> {
    change_connections(vault_root, |conns| {
        let now = conns
            .get_mut(provider.id())
            .filter(|c| c.connected && c.connected_at == before.connected_at)
            .ok_or_else(|| format!("{} was disconnected meanwhile.", provider.display_name()))?;
        now.access_token_sealed = Some(seal_access(vault_root, provider, access)?);
        if let Some(rotated) = rotated {
            let account = vault_account(vault_root, &format!("oauth_{}_refresh", provider.id()));
            now.refresh_token_sealed = Some(seal_bound(vault_root, &account, rotated, asked)?);
        }
        if let Some(secs) = expires_in {
            now.expires_at = Some((Utc::now() + chrono::Duration::seconds(secs)).to_rfc3339());
        }
        now.last_error = None;
        Ok(())
    })
}

pub fn update_oauth_connection_settings(
    vault_root: &Path,
    provider: OAuthProvider,
    paused: Option<bool>,
    sync_interval_mins: Option<u32>,
) -> Result<(), String> {
    change_connections(vault_root, |conns| {
        let rec = conns
            .get_mut(provider.id())
            .ok_or_else(|| format!("{} is not connected.", provider.display_name()))?;
        if let Some(p) = paused {
            rec.paused = p;
        }
        if let Some(mins) = sync_interval_mins {
            rec.sync_interval_mins = mins.clamp(0, 1440);
        }
        Ok(())
    })
}

pub fn disconnect_oauth_provider(
    vault_root: &Path,
    provider: OAuthProvider,
) -> Result<(), String> {
    let _alone = alone();
    // Read first: with a damaged file the sign-in stays whole.
    let mut conns = load_all_connections(vault_root)?;
    delete_of_vault(vault_root, &format!("oauth_{}_access", provider.id()));
    delete_of_vault(vault_root, &format!("oauth_{}_refresh", provider.id()));
    conns.remove(provider.id());
    save_all_connections(vault_root, &conns)?;
    let act = Act { kind: "disconnect", destination: provider.display_name(), outcome: "disconnected", ..Act::default() };
    actions::noted(vault_root, &act);
    Ok(())
}

/// Renders a polished Obsidian-dark HTML completion page for the loopback OAuth callback tab.
pub fn render_callback_html(title: &str, detail: &str, ok: bool) -> String {
    let accent = if ok { "#C7DF4E" } else { "#FF9A62" };
    let safe_title = title.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let safe_detail = detail.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let kept = if guard::policy::on_server() { "The sign-in is kept sealed on this server" } else { "Credentials sealed in local Keychain" };
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>{safe_title} · Mercury Brain</title>
<style>
  body {{ margin:0; min-height:100vh; display:grid; place-items:center; background:#0b1216; color:#e9eeea; font-family:Inter,-apple-system,sans-serif; }}
  .card {{ max-width:440px; padding:32px; border-radius:20px; background:#131e24; border:1px solid rgba(233,238,234,0.12); box-shadow:0 24px 60px rgba(0,0,0,0.45); }}
  .dot {{ width:10px; height:10px; border-radius:99px; background:{accent}; display:inline-block; margin-right:8px; box-shadow:0 0 14px {accent}; }}
  h1 {{ margin:14px 0 8px; font-size:22px; letter-spacing:-0.02em; }}
  p {{ margin:0; color:#a4b5bc; line-height:1.55; font-size:14px; }}
  .foot {{ margin-top:20px; font-size:12px; color:#778b94; }}
</style></head>
<body><div class="card">
  <div style="font-size:12px;font-weight:600;letter-spacing:0.06em;text-transform:uppercase;color:{accent}"><span class="dot"></span>Mercury Brain</div>
  <h1>{safe_title}</h1>
  <p>{safe_detail}</p>
  <p class="foot">{kept} · You may safely close this tab and return to Mercury.</p>
</div>
<script>try {{ if (window.opener) window.opener.postMessage({{ type: "mercury:oauth:complete", ok: {ok} }}, "*"); }} catch (e) {{}}</script>
</body></html>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, routing::post};
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use ring::digest::{SHA256, digest};
    use tempfile::tempdir;

    #[test]
    fn pkce_s256_challenge_matches_rfc7636_sha256() {
        let (verifier, challenge) = generate_pkce_pair().unwrap();
        assert!(verifier.len() >= 43);
        let expected = URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_bytes()).as_ref());
        assert_eq!(challenge, expected);
    }

    #[tokio::test]
    async fn oauth_pkce_callback_exchanges_code_seals_tokens_and_rejects_replay() {
        // Spin up a real local mock OAuth token server
        let app = Router::new().route(
            "/token",
            post(|| async {
                Json(serde_json::json!({
                    "access_token": "ya29.test_live_gmail_token_999",
                    "refresh_token": "1//0g_test_refresh_secret_777",
                    "expires_in": 3600,
                    "email": "person@example.com",
                    "name": "A Person"
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let dir = tempdir().unwrap();
        let pending = new_pending_oauth_store();

        // Save Google OAuth client ID in Settings
        save_oauth_app_config(
            dir.path(),
            SaveOAuthAppRequest {
                family: "google".into(),
                client_id: Some("123456-test.apps.googleusercontent.com".into()),
                client_secret: None,
                broker_url: None,
            },
        )
        .await
        .unwrap();

        let started = start_oauth_flow(
            dir.path(),
            "http://127.0.0.1:47200",
            &pending,
            OAuthProvider::GoogleGmail,
            false,
            Some(format!("http://{addr}/token")),
        )
        .unwrap();
        assert!(started.authorize_url.contains("accounts.google.com/o/oauth2/v2/auth"));
        assert!(started.authorize_url.contains("code_challenge_method=S256"));
        assert!(started.authorize_url.contains("gmail.readonly"));
        // Nothing is stored yet, so a first sign-in replaces nothing.
        assert!(!signed_in(dir.path(), OAuthProvider::GoogleGmail));

        // Complete callback -> exchanges code & seals tokens off plaintext disk!
        let conn = complete_oauth_callback(
            dir.path(),
            &pending,
            OAuthProvider::GoogleGmail,
            "auth_code_xyz",
            &started.state,
        )
        .await
        .unwrap();
        assert!(conn.connected);
        assert!(signed_in(dir.path(), OAuthProvider::GoogleGmail));
        assert_eq!(conn.account_email.as_deref(), Some("person@example.com"));

        // Verify ZERO plaintext token leaked to disk JSON
        let raw_disk = fs::read_to_string(dir.path().join(CONNECTIONS_FILE)).unwrap();
        assert!(!raw_disk.contains("ya29.test_live_gmail_token_999"));
        assert!(!raw_disk.contains("1//0g_test_refresh_secret_777"));

        // Verify ensure_fresh_access_token unseals the exact token
        let token = ensure_fresh_access_token(dir.path(), OAuthProvider::GoogleGmail)
            .await
            .unwrap();
        assert_eq!(token, "ya29.test_live_gmail_token_999");

        // Verify single-use CSRF state blocks replay attack
        let replay = complete_oauth_callback(
            dir.path(),
            &pending,
            OAuthProvider::GoogleGmail,
            "auth_code_xyz",
            &started.state,
        )
        .await;
        assert!(replay.is_err());

        // A damaged file may hold a sign-in, so it counts as one.
        fs::write(dir.path().join(CONNECTIONS_FILE), "{").unwrap();
        assert!(signed_in(dir.path(), OAuthProvider::GoogleGmail));
    }
}
