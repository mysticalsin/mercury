//! Canonical multi-tenant, deployment-mode, egress-policy, and host-path domain primitives.
//!
//! These refinement types eliminate raw-string cross-tenant confusion across `workspace-core`,
//! `guard`, `crew-core`, `mcp-server`, and `local-brain-server` while preserving 100% backward
//! compatibility with `LocalDesktop` vaults.

use std::fmt;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::state;

/// Default tenant identifier used for single-user `LocalDesktop` mode and legacy SQLite rows.
pub const LOCAL_TENANT_ID: &str = "tnt_local";

/// Validated, opaque tenant identifier (`[a-z0-9][a-z0-9_-]{1,63}`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TenantId(String);

impl TenantId {
    pub fn local() -> Self {
        Self(LOCAL_TENANT_ID.to_string())
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if !(2..=64).contains(&trimmed.len()) {
            return Err("Tenant ID must be between 2 and 64 characters.".into());
        }
        let bytes = trimmed.as_bytes();
        if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
            return Err("Tenant ID must start with a lowercase letter or digit.".into());
        }
        if !bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
        {
            return Err("Tenant ID may contain only lowercase letters, digits, hyphens, and underscores.".into());
        }
        Ok(Self(trimmed.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_local(&self) -> bool {
        self.0 == LOCAL_TENANT_ID
    }

    /// Where this tenant's own notes are, inside the main notes folder.
    pub fn notes_in(&self, main: &Path) -> PathBuf {
        main.join(TENANTS).join(&self.0)
    }

    /// The tenant whose own notes are in `folder`, when [`TenantId::notes_in`] placed it.
    pub fn of_notes(folder: &Path) -> Option<Self> {
        let above = folder.parent()?.file_name()?;
        Self::parse(folder.file_name()?.to_str()?).ok().filter(|_| above == TENANTS)
    }
}

/// The folder of the tenants' own notes, inside the main one.
const TENANTS: &str = "tenants";

impl Default for TenantId {
    fn default() -> Self {
        Self::local()
    }
}

impl AsRef<str> for TenantId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TenantId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for TenantId {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<TenantId> for String {
    fn from(value: TenantId) -> Self {
        value.0
    }
}

/// Validated workspace identifier scoped strictly underneath a `TenantId`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct WorkspaceId(String);

impl WorkspaceId {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if !(1..=64).contains(&trimmed.len()) {
            return Err("Workspace ID must be between 1 and 64 characters.".into());
        }
        if !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err("Workspace ID contains invalid characters.".into());
        }
        Ok(Self(trimmed.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for WorkspaceId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for WorkspaceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for WorkspaceId {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<WorkspaceId> for String {
    fn from(value: WorkspaceId) -> Self {
        value.0
    }
}

/// Normalized principal address (never empty, never control chars, never `"Deleted user"`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ActorAddress(String);

impl ActorAddress {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim().to_ascii_lowercase();
        if !(3..=254).contains(&trimmed.len()) || trimmed == "deleted user" {
            return Err("Invalid actor address.".into());
        }
        if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err("Actor address cannot contain whitespace or control characters.".into());
        }
        let Some((local, domain)) = trimmed.split_once('@') else {
            return Err("Actor address must include '@'.".into());
        };
        if local.is_empty() || domain.is_empty() || !domain.contains('.') {
            return Err("Actor address must be a valid email-style principal.".into());
        }
        Ok(Self(trimmed))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for ActorAddress {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ActorAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for ActorAddress {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ActorAddress> for String {
    fn from(value: ActorAddress) -> Self {
        value.0
    }
}

/// Per-tenant organizational role (distinct from per-workspace roles; supports M:N user memberships).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TenantRole {
    Member,
    ComplianceAuditor,
    Admin,
    Owner,
}

impl TenantRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Member => "member",
            Self::ComplianceAuditor => "compliance_auditor",
            Self::Admin => "admin",
            Self::Owner => "owner",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "member" => Ok(Self::Member),
            "compliance_auditor" | "auditor" => Ok(Self::ComplianceAuditor),
            "admin" => Ok(Self::Admin),
            "owner" => Ok(Self::Owner),
            _ => Err(format!("Unknown tenant role '{raw}'.")),
        }
    }

    pub const fn can_manage_tenant(self) -> bool {
        matches!(self, Self::Admin | Self::Owner)
    }

    pub const fn can_read_audit(self) -> bool {
        matches!(self, Self::ComplianceAuditor | Self::Admin | Self::Owner)
    }

    pub const fn can_manage_legal_holds(self) -> bool {
        matches!(self, Self::ComplianceAuditor | Self::Admin | Self::Owner)
    }
}

/// Storage and runtime isolation model selected per tenant (Alan Knox PlanningRoom taxonomy).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IsolationModel {
    /// Shared app + shared database with strict tenant_id predicates, composite keys, and DB guards.
    Pooled,
    /// Shared app + dedicated database and vault directory per tenant.
    Bridged,
    /// Dedicated application deployment, database, and vault (On-Prem / Tier-1 Bank air-gap).
    Silo,
}

impl IsolationModel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pooled => "pooled",
            Self::Bridged => "bridged",
            Self::Silo => "silo",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pooled" => Ok(Self::Pooled),
            "bridged" => Ok(Self::Bridged),
            "silo" => Ok(Self::Silo),
            _ => Err(format!("Unknown isolation model '{raw}'.")),
        }
    }
}

/// Runtime deployment topology gating host capabilities, auth requirements, and egress policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DeploymentMode {
    /// Single-user Mac/local desktop runtime (100% backward compatible).
    #[default]
    LocalDesktop,
    /// Customer-managed On-Premises bank/regulated silo (supports air-gap + OIDC/mTLS + BYOK).
    OnPremSilo,
    /// Multi-tenant SaaS deployment (strict isolation, quotas, KMS, zero host/loopback egress).
    SaasMultiTenant,
}

impl DeploymentMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalDesktop => "local",
            Self::OnPremSilo => "on-prem",
            Self::SaasMultiTenant => "saas",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "local" | "local-desktop" | "desktop" => Ok(Self::LocalDesktop),
            "on-prem" | "onprem" | "on-prem-silo" => Ok(Self::OnPremSilo),
            "saas" | "saas-multi-tenant" | "cloud" => Ok(Self::SaasMultiTenant),
            _ => Err(format!("Unknown deployment mode '{raw}'. Expected local, on-prem, or saas.")),
        }
    }

    pub const fn allows_host_desktop_caps(self) -> bool {
        matches!(self, Self::LocalDesktop)
    }

    pub const fn requires_enterprise_auth(self) -> bool {
        matches!(self, Self::OnPremSilo | Self::SaasMultiTenant)
    }

    pub const fn min_passphrase_chars(self) -> usize {
        match self {
            Self::LocalDesktop => 4,
            Self::OnPremSilo | Self::SaasMultiTenant => 12,
        }
    }
}

/// Explicit tenant lifecycle state machine (onboarding -> active -> suspended/hold -> offboarding -> purged).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TenantStatus {
    Provisioning,
    Active,
    Suspended,
    LegalHold,
    Offboarding,
    Purged,
}

impl TenantStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Provisioning => "provisioning",
            Self::Active => "active",
            Self::Suspended => "suspended",
            Self::LegalHold => "legal_hold",
            Self::Offboarding => "offboarding",
            Self::Purged => "purged",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "provisioning" => Ok(Self::Provisioning),
            "active" => Ok(Self::Active),
            "suspended" => Ok(Self::Suspended),
            "legal_hold" => Ok(Self::LegalHold),
            "offboarding" => Ok(Self::Offboarding),
            "purged" => Ok(Self::Purged),
            _ => Err(format!("Unknown tenant status '{raw}'.")),
        }
    }

    pub const fn allows_data_access(self) -> bool {
        matches!(self, Self::Active | Self::LegalHold)
    }
}

/// Structured per-tenant configuration (eliminates hardcoded `if tenant_id == ...` branches).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TenantConfig {
    /// Strict data-residency region tag (e.g., `"local"`, `"eu-central-1"`, `"us-gov-west-1"`).
    pub data_residency: String,
    /// When true, all outbound cloud LLM / web / bridge calls are refused at the Rust layer.
    pub air_gapped: bool,
    /// Require dual-control approval before external exports or enterprise pushes.
    pub require_review_before_push: bool,
    /// Minimum retention window for compliance records (days; 2555 = 7 years for FINRA/SEC).
    pub retention_days: u32,
    /// Enforce financial DLP (PAN/SSN/IBAN/SWIFT) blocking on outbound actions.
    pub enforce_financial_dlp: bool,
    /// Optional custom enterprise bridge base URL (replaces hardcoded cloud domains on-prem).
    pub enterprise_bridge_url: Option<String>,
    /// Optional SSO OIDC issuer URL bound to this tenant.
    pub oidc_issuer: Option<String>,
}

impl Default for TenantConfig {
    fn default() -> Self {
        Self {
            data_residency: "local".into(),
            air_gapped: false,
            require_review_before_push: true,
            retention_days: 2555,
            enforce_financial_dlp: true,
            enterprise_bridge_url: None,
            oidc_issuer: None,
        }
    }
}

/// Per-tenant noisy-neighbor resource quotas enforced across HTTP, worker, storage, and AI layers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TenantQuotaPolicy {
    pub max_workspaces: u32,
    pub max_concurrent_jobs: u32,
    pub max_requests_per_sec: u32,
    pub max_burst_requests: u32,
    pub max_storage_bytes: u64,
    pub max_tokens_per_day: u64,
}

impl Default for TenantQuotaPolicy {
    fn default() -> Self {
        Self {
            max_workspaces: 50,
            max_concurrent_jobs: 8,
            max_requests_per_sec: 40,
            max_burst_requests: 80,
            max_storage_bytes: 10 * 1024 * 1024 * 1024, // 10 GiB
            max_tokens_per_day: 2_000_000,
        }
    }
}

/// Outbound network egress policy driven by `DeploymentMode` and tenant posture.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EgressPolicy {
    /// Local desktop: public web + explicit loopback (Ollama/LM Studio/local MCP), blocks RFC1918 & IMDS.
    #[default]
    LocalLoopback,
    /// Strict air-gap: zero outbound network requests permitted.
    AirGapped,
    /// On-prem corporate network: permits ONLY explicit operator-pinned CIDRs/hosts; STILL unconditionally blocks IMDS/link-local.
    OnPremAllowlist {
        allowed_cidrs: Vec<String>,
        allowed_hosts: Vec<String>,
    },
    /// Multi-tenant SaaS: strictly blocks loopback, RFC1918, CGNAT, ULA, link-local, IMDS, and proxies.
    SaasStrict,
}

/// Server-verified tenant execution context.
///
/// Never construct directly from untrusted HTTP headers/bodies without verifying active
/// membership in `tenant_memberships` (or `LocalDesktop` boot binding).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TenantContext {
    tenant_id: TenantId,
    caller: ActorAddress,
    subject: ActorAddress,
    role: TenantRole,
    isolation: IsolationModel,
    deployment_mode: DeploymentMode,
    trace_id: String,
    delegation_reason: Option<String>,
}

impl TenantContext {
    /// Mints a verified tenant context after server-side authentication and membership checks.
    pub fn verified(
        tenant_id: TenantId,
        caller: ActorAddress,
        role: TenantRole,
        isolation: IsolationModel,
        deployment_mode: DeploymentMode,
        trace_id: impl Into<String>,
    ) -> Self {
        Self {
            tenant_id,
            subject: caller.clone(),
            caller,
            role,
            isolation,
            deployment_mode,
            trace_id: trace_id.into(),
            delegation_reason: None,
        }
    }

    /// Creates an audited administrative delegation context preserving the original `caller`
    /// so audit logs never attribute admin cleanup to the subject user.
    pub fn delegate_as_admin(
        &self,
        subject: ActorAddress,
        reason: impl Into<String>,
    ) -> Result<Self, String> {
        if !self.role.can_manage_tenant() {
            return Err("Tenant admin privileges are required for delegated actions.".into());
        }
        let reason = reason.into();
        if reason.trim().is_empty() {
            return Err("Delegated admin actions require a non-empty audit reason.".into());
        }
        Ok(Self {
            tenant_id: self.tenant_id.clone(),
            caller: self.caller.clone(),
            subject,
            role: self.role,
            isolation: self.isolation,
            deployment_mode: self.deployment_mode,
            trace_id: self.trace_id.clone(),
            delegation_reason: Some(reason),
        })
    }

    pub fn tenant_id(&self) -> &TenantId {
        &self.tenant_id
    }

    pub fn caller(&self) -> &ActorAddress {
        &self.caller
    }

    pub fn subject(&self) -> &ActorAddress {
        &self.subject
    }

    pub fn role(&self) -> TenantRole {
        self.role
    }

    pub fn isolation(&self) -> IsolationModel {
        self.isolation
    }

    pub fn deployment_mode(&self) -> DeploymentMode {
        self.deployment_mode
    }

    pub fn trace_id(&self) -> &str {
        &self.trace_id
    }

    pub fn delegation_reason(&self) -> Option<&str> {
        self.delegation_reason.as_deref()
    }
}

/// Tenant-, workspace-, and role-scoped cache key preventing cross-tenant and
/// privilege-escalation cache collisions (PlanningRoom Checklist #9).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TenantCacheKey(String);

impl TenantCacheKey {
    pub fn new(
        tenant_id: &TenantId,
        workspace_id: &WorkspaceId,
        role: TenantRole,
        namespace: &str,
        key: &str,
    ) -> Self {
        Self(format!(
            "t:{}:w:{}:r:{}:{}:{}",
            tenant_id.as_str(),
            workspace_id.as_str(),
            role.as_str(),
            namespace,
            key
        ))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Checks whether a canonicalized host directory is sensitive, system-owned, or overlaps
/// Mercury's own state/key directory and must therefore be refused for connector/folder ingestion.
pub fn is_blocked_host_path(path: &Path) -> Option<&'static str> {
    if path.parent().is_none() {
        return Some("Cannot connect the filesystem root directory.");
    }
    // Block home directory root itself (subfolders like ~/Documents are allowed, sensitive dotfiles are blocked below).
    if let Some(base) = directories::UserDirs::new()
        && let Ok(home) = std::fs::canonicalize(base.home_dir())
        && path == home
    {
        return Some("Choose a specific subfolder rather than your entire home directory.");
    }

    // Block overlap with Mercury's own machine-local state & key storage.
    let state_dir = state::base_dir();
    let canonical_state = std::fs::canonicalize(&state_dir).unwrap_or(state_dir);
    if path.starts_with(&canonical_state) || canonical_state.starts_with(path) {
        return Some("Cannot connect Mercury's internal application-state directory.");
    }

    // Check OS/system roots (permitting /tmp, /var/tmp, /var/folders, /private/tmp, /private/var/folders for tempdirs).
    let raw = path.to_string_lossy();
    let allowed_temp = raw.starts_with("/tmp/")
        || raw == "/tmp"
        || raw.starts_with("/var/tmp/")
        || raw.starts_with("/var/folders/")
        || raw.starts_with("/private/tmp/")
        || raw.starts_with("/private/var/folders/")
        || raw.starts_with("/private/var/tmp/");

    if !allowed_temp {
        const SYSTEM_PREFIXES: &[&str] = &[
            "/etc",
            "/private/etc",
            "/var",
            "/private/var",
            "/usr",
            "/bin",
            "/sbin",
            "/boot",
            "/proc",
            "/sys",
            "/dev",
            "/root",
            "/System",
            "/Library",
            "/Volumes/Macintosh HD/System",
        ];
        for prefix in SYSTEM_PREFIXES {
            if raw == *prefix || raw.starts_with(&format!("{prefix}/")) {
                return Some("Cannot connect operating-system or protected system directories.");
            }
        }
    }

    // Block sensitive dot-directories and credential stores anywhere in the path.
    const SENSITIVE_SEGMENTS: &[&str] = &[
        ".ssh",
        ".aws",
        ".gnupg",
        ".gpg",
        ".kube",
        ".config",
        ".docker",
        ".npmrc",
        ".netrc",
        ".rain",
        ".noura",
        "Keychains",
        "tokens",
    ];
    for component in path.components() {
        if let Component::Normal(seg) = component {
            let name = seg.to_string_lossy();
            if SENSITIVE_SEGMENTS.iter().any(|blocked| name.eq_ignore_ascii_case(blocked)) {
                return Some("Cannot connect credential, keychain, or sensitive configuration directories.");
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tenants_own_notes_are_told_by_the_folder_they_are_in() {
        let tenant = TenantId::parse("tnt_ubs").unwrap();
        assert_eq!(TenantId::of_notes(&tenant.notes_in(Path::new("/srv/brain"))), Some(tenant));
        for other in ["/srv/brain", "/srv/brain/tnt_ubs", "/srv/tenants/Old notes", "tenants", "/"] {
            assert_eq!(TenantId::of_notes(Path::new(other)), None, "{other}");
        }
    }

    #[test]
    fn refinement_ids_reject_invalid_and_deleted_values() {
        assert!(TenantId::parse("bank-eu-01").is_ok());
        assert!(TenantId::parse("tnt_local").unwrap().is_local());
        assert!(TenantId::parse("BadUpper").is_err());
        assert!(TenantId::parse("../escape").is_err());
        assert!(TenantId::parse("a").is_err());

        assert!(WorkspaceId::parse("ws_01").is_ok());
        assert!(WorkspaceId::parse("../ws").is_err());

        assert!(ActorAddress::parse("Alice@Bank.Example").unwrap().as_str() == "alice@bank.example");
        assert!(ActorAddress::parse("Deleted user").is_err());
        assert!(ActorAddress::parse("no-at-sign").is_err());
    }

    #[test]
    fn tenant_context_delegation_preserves_caller_and_requires_admin() {
        let tenant = TenantId::parse("bank_alpha").unwrap();
        let member = ActorAddress::parse("analyst@bank.example").unwrap();
        let admin = ActorAddress::parse("secops@bank.example").unwrap();

        let member_ctx = TenantContext::verified(
            tenant.clone(),
            member.clone(),
            TenantRole::Member,
            IsolationModel::Bridged,
            DeploymentMode::OnPremSilo,
            "trace-1",
        );
        assert!(member_ctx.delegate_as_admin(admin.clone(), "offboard").is_err());

        let admin_ctx = TenantContext::verified(
            tenant,
            admin.clone(),
            TenantRole::Admin,
            IsolationModel::Bridged,
            DeploymentMode::OnPremSilo,
            "trace-2",
        );
        let delegated = admin_ctx.delegate_as_admin(member.clone(), "Employee offboarding").unwrap();
        assert_eq!(delegated.caller(), &admin);
        assert_eq!(delegated.subject(), &member);
        assert_eq!(delegated.delegation_reason(), Some("Employee offboarding"));
    }

    #[test]
    fn cache_keys_separate_tenants_workspaces_and_roles() {
        let t1 = TenantId::parse("bank_a").unwrap();
        let t2 = TenantId::parse("bank_b").unwrap();
        let ws = WorkspaceId::parse("ws_1").unwrap();
        let k_a_admin = TenantCacheKey::new(&t1, &ws, TenantRole::Admin, "doc", "1042");
        let k_a_member = TenantCacheKey::new(&t1, &ws, TenantRole::Member, "doc", "1042");
        let k_b_admin = TenantCacheKey::new(&t2, &ws, TenantRole::Admin, "doc", "1042");
        assert_ne!(k_a_admin, k_a_member);
        assert_ne!(k_a_admin, k_b_admin);
    }

    #[test]
    fn blocked_host_path_refuses_system_and_credential_dirs_but_allows_temp_workspace() {
        assert!(is_blocked_host_path(Path::new("/")).is_some());
        assert!(is_blocked_host_path(Path::new("/etc")).is_some());
        assert!(is_blocked_host_path(Path::new("/etc/ssl")).is_some());
        assert!(is_blocked_host_path(Path::new("/Users/alice/.aws")).is_some());
        assert!(is_blocked_host_path(Path::new("/home/alice/.ssh")).is_some());
        assert!(is_blocked_host_path(Path::new("/opt/antigravity/tokens")).is_some());
        assert!(is_blocked_host_path(Path::new("/tmp/mercury-safe-docs")).is_none());
    }
}
