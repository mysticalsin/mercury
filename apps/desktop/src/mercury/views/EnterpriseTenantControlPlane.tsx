import {
  Activity,
  AlertTriangle,
  Archive,
  Building2,
  Check,
  Copy,
  Database,
  KeyRound,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  Shield,
  Sliders,
  Trash2,
  UserPlus,
  Users,
} from "lucide-react";
import { useEffect, useState } from "react";
import {
  client,
  notifyPostureChanged,
  setActiveTenantId,
  type EnterpriseKeyRotationReport,
  type EnterprisePosture,
  type EnterprisePrincipalToken,
  type EnterpriseTenantConfig,
  type EnterpriseTenantMember,
  type EnterpriseTenantQuotas,
  type EnterpriseTenantRecord,
  type EnterpriseTenantRole,
  type EnterpriseTenantSnapshot,
  type EnterpriseUsageSummary,
} from "../api/client";
import { Modal } from "../components/Modal";

export type GovernanceTab = "audit" | "policy" | "access" | "lifecycle" | "onboard";

interface EnterpriseTenantControlPlaneProps {
  posture: EnterprisePosture;
  tenants: EnterpriseTenantRecord[];
  activeTab: GovernanceTab;
  activeLegalHoldsCount: number;
  onTenantSwitched: (tenantId: string) => Promise<void>;
  onRefreshGovernance: () => Promise<void>;
  say: (msg: string) => void;
}

const DEFAULT_QUOTAS: EnterpriseTenantQuotas = {
  maxWorkspaces: 25,
  maxConcurrentJobs: 16,
  maxRequestsPerSec: 40,
  maxBurstRequests: 80,
  maxStorageBytes: 5 * 1024 * 1024 * 1024,
  maxTokensPerDay: 2_000_000,
};

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function EnterpriseTenantControlPlane({
  posture,
  tenants,
  activeTab,
  activeLegalHoldsCount,
  onTenantSwitched,
  onRefreshGovernance,
  say,
}: EnterpriseTenantControlPlaneProps) {
  const tid = posture.tenant.id;
  const isLocalTenant = tid === "tnt_local";

  // Policy, Quotas & Live Usage Metering state
  const [cfg, setCfg] = useState<EnterpriseTenantConfig>(posture.tenant.config);
  const [quotas, setQuotas] = useState<EnterpriseTenantQuotas>(posture.quotas ?? DEFAULT_QUOTAS);
  const [savingPolicy, setSavingPolicy] = useState(false);
  const [savingQuotas, setSavingQuotas] = useState(false);
  const [usage, setUsage] = useState<EnterpriseUsageSummary | null>(null);
  const [usageLoading, setUsageLoading] = useState(false);

  // Members & Scoped API Tokens state
  const [members, setMembers] = useState<EnterpriseTenantMember[]>([]);
  const [tokens, setTokens] = useState<EnterprisePrincipalToken[]>([]);
  const [memberEmail, setMemberEmail] = useState("");
  const [memberRole, setMemberRole] = useState<EnterpriseTenantRole>("member");
  const [memberBusy, setMemberBusy] = useState(false);

  const [tokenActor, setTokenActor] = useState(posture.actor);
  const [tokenLabel, setTokenLabel] = useState("");
  const [tokenExpiryHours, setTokenExpiryHours] = useState("720");
  const [mintedSecret, setMintedSecret] = useState<string | null>(null);
  const [copiedSecret, setCopiedSecret] = useState(false);
  const [tokenBusy, setTokenBusy] = useState(false);

  // Selective Backup / Restore, DEK Rotation & Lifecycle state
  const [snapshot, setSnapshot] = useState<EnterpriseTenantSnapshot | null>(null);
  const [backupBusy, setBackupBusy] = useState(false);
  const [restoreBusy, setRestoreBusy] = useState(false);
  const [rewrapOnRotate, setRewrapOnRotate] = useState(true);
  const [rotateBusy, setRotateBusy] = useState(false);
  const [lastRotation, setLastRotation] = useState<EnterpriseKeyRotationReport | null>(null);
  const [lifecycleModal, setLifecycleModal] = useState<"suspend" | "offboard" | null>(null);
  const [lifecycleReason, setLifecycleReason] = useState("");
  const [lifecycleConfirmSlug, setLifecycleConfirmSlug] = useState("");
  const [lifecycleBusy, setLifecycleBusy] = useState(false);

  // Onboard Tenant state
  const [newSlug, setNewSlug] = useState("");
  const [newName, setNewName] = useState("");
  const [newIsolation, setNewIsolation] = useState<"pooled" | "bridged" | "silo">("bridged");
  const [newResidency, setNewResidency] = useState("ch-zurich");
  const [newOwner, setNewOwner] = useState(posture.actor);
  const [newWorkspace, setNewWorkspace] = useState("Operations Desk");
  const [onboardBusy, setOnboardBusy] = useState(false);
  const [onboardedToken, setOnboardedToken] = useState<{ tenantId: string; token: string } | null>(null);

  useEffect(() => {
    setCfg(posture.tenant.config);
    setQuotas(posture.quotas ?? DEFAULT_QUOTAS);
    setTokenActor(posture.actor);
    setNewOwner(posture.actor);
  }, [posture.tenant.id, posture.tenant.updated, posture.actor]);

  useEffect(() => {
    setSnapshot(null);
    setMintedSecret(null);
    setLastRotation(null);
  }, [posture.tenant.id]);

  const loadUsage = async (targetTenantId = tid) => {
    setUsageLoading(true);
    try {
      const res = await client.tenantUsage(targetTenantId);
      setUsage(res.usage);
    } catch {
      setUsage(null);
    } finally {
      setUsageLoading(false);
    }
  };

  const loadAccess = async (targetTenantId = tid) => {
    try {
      const [mRes, tRes] = await Promise.all([
        client.tenantMembers(targetTenantId),
        client.tenantTokens(targetTenantId),
      ]);
      setMembers(mRes.members ?? []);
      setTokens(tRes.tokens ?? []);
    } catch {
      setMembers([]);
      setTokens([]);
    }
  };

  useEffect(() => {
    if (activeTab === "access") {
      void loadAccess(tid);
    } else if (activeTab === "policy") {
      void loadUsage(tid);
    }
  }, [activeTab, tid]);

  const runKeyRotation = async () => {
    if (rotateBusy) return;
    setRotateBusy(true);
    try {
      const res = await client.rotateTenantKey(tid, rewrapOnRotate);
      setLastRotation(res.rotation);
      notifyPostureChanged();
      await onRefreshGovernance();
      say(
        `Rotated DEK for ${posture.tenant.name}: v${res.rotation.previousVersion} → v${res.rotation.newVersion} (${res.rotation.rewrappedBlobs} blob(s) re-wrapped).`,
      );
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not rotate tenant encryption key");
    } finally {
      setRotateBusy(false);
    }
  };

  const savePolicy = async () => {
    setSavingPolicy(true);
    try {
      await client.updateTenantConfig(tid, {
        ...cfg,
        dataResidency: cfg.dataResidency.trim() || "local",
        retentionDays: Math.max(1, Number(cfg.retentionDays) || 365),
        oidcIssuer: cfg.oidcIssuer?.trim() || null,
        enterpriseBridgeUrl: cfg.enterpriseBridgeUrl?.trim() || null,
      });
      notifyPostureChanged();
      await onRefreshGovernance();
      say(
        cfg.airGapped
          ? "Saved tenant security policy — Air-Gapped Egress Lock is now live."
          : "Saved tenant security policy and recorded WORM audit receipt.",
      );
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save security policy");
    } finally {
      setSavingPolicy(false);
    }
  };

  const saveQuotas = async () => {
    setSavingQuotas(true);
    try {
      await client.updateTenantQuotas(tid, {
        maxWorkspaces: Math.max(1, Number(quotas.maxWorkspaces) || 1),
        maxConcurrentJobs: Math.max(1, Number(quotas.maxConcurrentJobs) || 1),
        maxRequestsPerSec: Math.max(1, Number(quotas.maxRequestsPerSec) || 1),
        maxBurstRequests: Math.max(1, Number(quotas.maxBurstRequests) || 1),
        maxStorageBytes: Math.max(1024, Number(quotas.maxStorageBytes) || 1024),
        maxTokensPerDay: Math.max(1000, Number(quotas.maxTokensPerDay) || 1000),
      });
      notifyPostureChanged();
      await onRefreshGovernance();
      say("Updated live tenant rate-limit & storage quotas (quota cache evicted immediately).");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save quotas");
    } finally {
      setSavingQuotas(false);
    }
  };

  const addOrUpdateMember = async () => {
    if (!memberEmail.trim() || memberBusy) return;
    setMemberBusy(true);
    try {
      const res = await client.setTenantMember(tid, memberEmail.trim(), memberRole);
      setMemberEmail("");
      setTokenActor(res.member.address);
      await loadAccess(tid);
      await onRefreshGovernance();
      say(`Granted ${res.member.role} role to ${res.member.address} in ${posture.tenant.name}.`);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save tenant member");
    } finally {
      setMemberBusy(false);
    }
  };

  const mintApiToken = async () => {
    if (!tokenActor.trim() || !tokenLabel.trim() || tokenBusy) return;
    setTokenBusy(true);
    try {
      const hours = Number(tokenExpiryHours);
      const expiresInSecs = Number.isFinite(hours) && hours > 0 ? Math.round(hours * 3600) : undefined;
      const res = await client.createTenantToken(tid, tokenActor.trim(), tokenLabel.trim(), expiresInSecs);
      setMintedSecret(res.created.token);
      setCopiedSecret(false);
      setTokenLabel("");
      await loadAccess(tid);
      await onRefreshGovernance();
      say(`Minted scoped API token for ${res.created.record.actor}. Copy it now — it is stored only as SHA-256.`);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not mint scoped API token");
    } finally {
      setTokenBusy(false);
    }
  };

  const revokeApiToken = async (tokenId: string) => {
    setTokenBusy(true);
    try {
      await client.revokeTenantToken(tid, tokenId);
      await loadAccess(tid);
      await onRefreshGovernance();
      say("Revoked scoped API token immediately and recorded WORM audit receipt.");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not revoke API token");
    } finally {
      setTokenBusy(false);
    }
  };

  const runSelectiveBackup = async () => {
    setBackupBusy(true);
    try {
      const res = await client.backupTenant(tid);
      setSnapshot(res.snapshot);
      await onRefreshGovernance();
      say(
        `Exported selective backup for ${posture.tenant.name} (${res.snapshot.workspaces.length} workspace(s), SHA-256 ${res.snapshot.checksumSha256.slice(0, 12)}…).`,
      );
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not export tenant backup");
    } finally {
      setBackupBusy(false);
    }
  };

  const downloadSnapshotJson = () => {
    if (!snapshot) return;
    const blob = new Blob([JSON.stringify(snapshot, null, 2)], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `mercury-tenant-${snapshot.tenant.slug}-backup.json`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 5000);
  };

  const runSelectiveRestore = async () => {
    if (!snapshot || restoreBusy) return;
    setRestoreBusy(true);
    try {
      const res = await client.restoreTenant(tid, snapshot);
      await onRefreshGovernance();
      say(`Verified SHA-256 checksum & selectively restored ${res.restoredEntries} entry(s) for ${posture.tenant.name}.`);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Selective restore failed");
    } finally {
      setRestoreBusy(false);
    }
  };

  const executeLifecycleAction = async () => {
    if (!lifecycleModal || lifecycleBusy) return;
    setLifecycleBusy(true);
    try {
      if (lifecycleModal === "suspend") {
        await client.suspendTenant(tid, lifecycleReason.trim() || "Operator administrative suspension");
        say(`Suspended tenant ${posture.tenant.name}. Data access is now blocked.`);
      } else {
        const res = await client.offboardTenant(tid, lifecycleReason.trim() || "Contract termination");
        say(
          `Offboarded tenant ${posture.tenant.name}: DEKs crypto-shredded, tokens revoked${res.purgedBridgedStore ? ", bridged SQLite purged" : ""}.`,
        );
      }
      setLifecycleModal(null);
      setLifecycleReason("");
      setLifecycleConfirmSlug("");
      setActiveTenantId("tnt_local");
      await onTenantSwitched("tnt_local");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : `Could not ${lifecycleModal} tenant`);
    } finally {
      setLifecycleBusy(false);
    }
  };

  const submitOnboardTenant = async () => {
    if (!newSlug.trim() || !newName.trim() || !newOwner.trim() || onboardBusy) return;
    setOnboardBusy(true);
    try {
      const res = await client.onboardTenant({
        slug: newSlug.trim().toLowerCase(),
        name: newName.trim(),
        ownerAddress: newOwner.trim(),
        isolationMode: newIsolation,
        dataResidency: newResidency.trim() || "ch-zurich",
        initialWorkspaceName: newWorkspace.trim() || "Operations Desk",
      });
      const createdTid = res.result.tenant.id;
      if (res.initialOwnerToken) {
        setOnboardedToken({ tenantId: createdTid, token: res.initialOwnerToken });
      }
      setNewSlug("");
      setNewName("");
      notifyPostureChanged();
      if (newOwner.trim().toLowerCase() === posture.actor.toLowerCase()) {
        setActiveTenantId(createdTid);
        await onTenantSwitched(createdTid);
      } else {
        await onRefreshGovernance();
      }
      say(
        `Onboarded tenant ${res.result.tenant.name} (${createdTid}, ${res.result.tenant.isolationMode}) with isolated workspace.`,
      );
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not onboard tenant");
    } finally {
      setOnboardBusy(false);
    }
  };

  const copySecret = (text: string) => {
    void navigator.clipboard?.writeText(text);
    setCopiedSecret(true);
    say("Copied scoped token to clipboard.");
  };

  if (activeTab === "audit") {
    return null;
  }

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
      {activeTab === "policy" ? (
        <div className="split" style={{ gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)", alignItems: "start", gap: 12 }}>
          <div className="item-row" style={{ flexDirection: "column", alignItems: "stretch", gap: 10 }}>
            <strong style={{ fontSize: 13, display: "inline-flex", alignItems: "center", gap: 6 }}>
              <Shield size={14} /> Security, Egress &amp; Identity Policy ({posture.tenant.name})
            </strong>
            <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12.5, cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={cfg.airGapped}
                onChange={(e) => setCfg((prev) => ({ ...prev, airGapped: e.target.checked }))}
                data-testid="lb-tenant-airgap-toggle"
              />
              <span>
                <strong>Air-Gapped Egress Lock</strong> (fail-closed zero outbound network traffic)
                {posture.deploymentMode === "saas" ? ". Agents’ runs follow the rule of the whole server." : ""}
              </span>
            </label>
            <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12.5, cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={cfg.enforceFinancialDlp}
                onChange={(e) => setCfg((prev) => ({ ...prev, enforceFinancialDlp: e.target.checked }))}
                data-testid="lb-tenant-dlp-toggle"
              />
              <span>
                <strong>Financial DLP Engine</strong> (block PAN, SSN, IBAN, SWIFT/BIC)
              </span>
            </label>
            <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12.5, cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={cfg.requireReviewBeforePush}
                onChange={(e) => setCfg((prev) => ({ ...prev, requireReviewBeforePush: e.target.checked }))}
              />
              <span>Require human review before Enterprise Brain push</span>
            </label>
            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
              <label className="field">
                <span className="field-label">Data Residency Region</span>
                <input
                  type="text"
                  className="input"
                  value={cfg.dataResidency}
                  onChange={(e) => setCfg((prev) => ({ ...prev, dataResidency: e.target.value }))}
                  data-testid="lb-tenant-residency-input"
                />
              </label>
              <label className="field">
                <span className="field-label">Audit Retention (Days)</span>
                <input
                  type="number"
                  min={1}
                  max={36500}
                  className="input tabular-num"
                  value={cfg.retentionDays}
                  onChange={(e) => setCfg((prev) => ({ ...prev, retentionDays: Number(e.target.value) || 1 }))}
                />
              </label>
            </div>
            <label className="field">
              <span className="field-label">OIDC / JWT Issuer URL (optional)</span>
              <input
                type="url"
                className="input"
                placeholder="https://idp.bank.example"
                value={cfg.oidcIssuer ?? ""}
                onChange={(e) => setCfg((prev) => ({ ...prev, oidcIssuer: e.target.value || null }))}
              />
            </label>
            <div>
              <button
                type="button"
                className="btn primary sm"
                disabled={savingPolicy}
                onClick={() => void savePolicy()}
                data-testid="lb-save-tenant-policy-btn"
              >
                <Save size={12} /> {savingPolicy ? "Saving…" : "Save Security Policy"}
              </button>
            </div>
          </div>

          <div className="item-row" style={{ flexDirection: "column", alignItems: "stretch", gap: 10 }}>
            <strong style={{ fontSize: 13, display: "inline-flex", alignItems: "center", gap: 6 }}>
              <Sliders size={14} /> Noisy-Neighbor Quotas &amp; Limits
            </strong>
            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
              <label className="field">
                <span className="field-label">Max Workspaces</span>
                <input
                  type="number"
                  min={1}
                  className="input tabular-num"
                  value={quotas.maxWorkspaces}
                  onChange={(e) => setQuotas((prev) => ({ ...prev, maxWorkspaces: Number(e.target.value) || 1 }))}
                  data-testid="lb-quota-max-workspaces"
                />
              </label>
              <label className="field">
                <span className="field-label">Max Concurrent Jobs</span>
                <input
                  type="number"
                  min={1}
                  className="input tabular-num"
                  value={quotas.maxConcurrentJobs}
                  onChange={(e) => setQuotas((prev) => ({ ...prev, maxConcurrentJobs: Number(e.target.value) || 1 }))}
                />
              </label>
              <label className="field">
                <span className="field-label">Rate Limit (req/sec)</span>
                <input
                  type="number"
                  min={1}
                  className="input tabular-num"
                  value={quotas.maxRequestsPerSec}
                  onChange={(e) => setQuotas((prev) => ({ ...prev, maxRequestsPerSec: Number(e.target.value) || 1 }))}
                  data-testid="lb-quota-max-rps"
                />
              </label>
              <label className="field">
                <span className="field-label">Burst Capacity</span>
                <input
                  type="number"
                  min={1}
                  className="input tabular-num"
                  value={quotas.maxBurstRequests}
                  onChange={(e) => setQuotas((prev) => ({ ...prev, maxBurstRequests: Number(e.target.value) || 1 }))}
                />
              </label>
              <label className="field">
                <span className="field-label">Storage Cap (MB)</span>
                <input
                  type="number"
                  min={1}
                  className="input tabular-num"
                  value={Math.max(1, Math.round(quotas.maxStorageBytes / (1024 * 1024)))}
                  onChange={(e) =>
                    setQuotas((prev) => ({
                      ...prev,
                      maxStorageBytes: Math.max(1, Number(e.target.value) || 1) * 1024 * 1024,
                    }))
                  }
                />
              </label>
              <label className="field">
                <span className="field-label">Daily Token Budget</span>
                <input
                  type="number"
                  min={1000}
                  step={10000}
                  className="input tabular-num"
                  value={quotas.maxTokensPerDay}
                  onChange={(e) => setQuotas((prev) => ({ ...prev, maxTokensPerDay: Number(e.target.value) || 1000 }))}
                />
              </label>
            </div>
            <div>
              <button
                type="button"
                className="btn primary sm"
                disabled={savingQuotas}
                onClick={() => void saveQuotas()}
                data-testid="lb-save-tenant-quotas-btn"
              >
                <Save size={12} /> {savingQuotas ? "Saving…" : "Save Live Quotas"}
              </button>
            </div>
          </div>

          <div
            className="item-row"
            style={{ gridColumn: "1 / -1", flexDirection: "column", alignItems: "stretch", gap: 8 }}
            data-testid="lb-tenant-usage-panel"
          >
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
              <strong style={{ fontSize: 13, display: "inline-flex", alignItems: "center", gap: 6 }}>
                <Activity size={14} /> Live Usage Metering ({posture.tenant.name})
              </strong>
              <button
                type="button"
                className="btn ghost sm"
                disabled={usageLoading}
                onClick={() => void loadUsage(tid)}
                data-testid="lb-refresh-usage-btn"
              >
                <RefreshCw size={12} /> {usageLoading ? "Refreshing…" : "Refresh"}
              </button>
            </div>
            <div
              style={{
                display: "grid",
                gridTemplateColumns: "repeat(auto-fit, minmax(150px, 1fr))",
                gap: 8,
                fontSize: 12,
              }}
            >
              <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 2 }}>
                <span style={{ fontSize: 11, color: "var(--ink-muted)" }}>Metered Events</span>
                <strong className="tabular-num" style={{ fontSize: 14 }} data-testid="lb-usage-event-count">
                  {(usage?.eventCount ?? 0).toLocaleString()}
                </strong>
              </div>
              <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 2 }}>
                <span style={{ fontSize: 11, color: "var(--ink-muted)" }}>Agent Runs</span>
                <strong className="tabular-num" style={{ fontSize: 14 }}>
                  {(usage?.totalsByMetric.agent_runs ?? 0).toLocaleString()}
                </strong>
              </div>
              <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 2 }}>
                <span style={{ fontSize: 11, color: "var(--ink-muted)" }}>LLM Tokens / Daily Cap</span>
                <strong className="tabular-num" style={{ fontSize: 14 }}>
                  {(usage?.totalsByMetric.llm_tokens ?? 0).toLocaleString()} /{" "}
                  {quotas.maxTokensPerDay.toLocaleString()}
                </strong>
              </div>
              <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 2 }}>
                <span style={{ fontSize: 11, color: "var(--ink-muted)" }}>Uploaded Bytes / Storage Cap</span>
                <strong className="tabular-num" style={{ fontSize: 14 }} data-testid="lb-usage-upload-bytes">
                  {formatBytes(usage?.totalsByMetric.storage_upload_bytes ?? 0)} /{" "}
                  {formatBytes(quotas.maxStorageBytes)}
                </strong>
              </div>
            </div>
          </div>
        </div>
      ) : null}

      {activeTab === "access" ? (
        <div className="split" style={{ gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)", alignItems: "start", gap: 12 }}>
          <div className="item-row" style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}>
            <strong style={{ fontSize: 13, display: "inline-flex", alignItems: "center", gap: 6 }}>
              <Users size={14} /> Tenant RBAC Members ({members.length})
            </strong>
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
              <input
                type="email"
                className="input"
                style={{ flex: 1, minWidth: 160 }}
                aria-label="Email of the member"
                placeholder="analyst@bank.example"
                value={memberEmail}
                onChange={(e) => setMemberEmail(e.target.value)}
                data-testid="lb-member-email-input"
              />
              <select
                className="select"
                aria-label="Role"
                value={memberRole}
                onChange={(e) => setMemberRole(e.target.value as EnterpriseTenantRole)}
                data-testid="lb-member-role-select"
              >
                <option value="owner">owner</option>
                <option value="admin">admin</option>
                <option value="compliance_auditor">compliance_auditor</option>
                <option value="member">member</option>
                <option value="viewer">viewer</option>
              </select>
              <button
                type="button"
                className="btn primary sm"
                disabled={memberBusy || !memberEmail.trim()}
                onClick={() => void addOrUpdateMember()}
                data-testid="lb-member-add-btn"
              >
                <UserPlus size={12} /> Grant
              </button>
            </div>
            <ul className="item-list" style={{ maxHeight: 200, overflowY: "auto" }} data-testid="lb-members-list">
              {members.map((m) => (
                <li key={m.address} className="item-row" style={{ fontSize: 12 }}>
                  <span style={{ fontFamily: "var(--font-mono)" }}>{m.address}</span>
                  <span className="chip pousse">{m.role}</span>
                </li>
              ))}
            </ul>
          </div>

          <div className="item-row" style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}>
            <strong style={{ fontSize: 13, display: "inline-flex", alignItems: "center", gap: 6 }}>
              <KeyRound size={14} /> Scoped Principal API Tokens (<code>merc_pat_…</code>)
            </strong>
            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 6 }}>
              <input
                type="email"
                className="input"
                style={{ minWidth: 0 }}
                aria-label="Active member email"
                placeholder="Active member email"
                value={tokenActor}
                onChange={(e) => setTokenActor(e.target.value)}
                data-testid="lb-token-actor-input"
              />
              <input
                type="text"
                className="input"
                style={{ minWidth: 0 }}
                aria-label="Token label"
                placeholder="Token label (e.g. Risk CI)"
                value={tokenLabel}
                onChange={(e) => setTokenLabel(e.target.value)}
                data-testid="lb-token-label-input"
              />
            </div>
            <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
              <input
                type="number"
                min={0}
                className="input tabular-num"
                style={{ width: 120 }}
                value={tokenExpiryHours}
                onChange={(e) => setTokenExpiryHours(e.target.value)}
                aria-label="Expiry in hours (0 for non-expiring)"
              />
              <span style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>hours TTL (0 = none)</span>
              <button
                type="button"
                className="btn primary sm"
                style={{ marginLeft: "auto" }}
                disabled={tokenBusy || !tokenActor.trim() || !tokenLabel.trim()}
                onClick={() => void mintApiToken()}
                data-testid="lb-mint-token-btn"
              >
                <Plus size={12} /> Mint Token
              </button>
            </div>
            {mintedSecret ? (
              <div
                className="item-row"
                style={{ flexDirection: "column", alignItems: "stretch", gap: 6, borderColor: "var(--pousse-border)" }}
                data-testid="lb-minted-token-banner"
              >
                <span style={{ fontSize: 11.5, fontWeight: 600 }}>
                  Shown once only (SHA-256 hashed in SQLite):
                </span>
                <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                  <code style={{ fontSize: 11, wordBreak: "break-all", flex: 1 }}>{mintedSecret}</code>
                  <button type="button" className="btn sm" onClick={() => copySecret(mintedSecret)}>
                    {copiedSecret ? <Check size={12} /> : <Copy size={12} />} Copy
                  </button>
                </div>
              </div>
            ) : null}
            <ul className="item-list" style={{ maxHeight: 190, overflowY: "auto" }} data-testid="lb-tokens-list">
              {tokens.length === 0 ? (
                <li style={{ fontSize: 12, color: "var(--ink-muted)" }}>No scoped API tokens minted for this tenant yet.</li>
              ) : (
                tokens.map((t) => (
                  <li key={t.id} className="item-row" style={{ fontSize: 12 }}>
                    <div style={{ minWidth: 0 }}>
                      <strong>{t.label}</strong>
                      <div style={{ fontSize: 11, fontFamily: "var(--font-mono)", color: "var(--ink-muted)" }}>
                        {t.actor} · {t.revokedAt > 0 ? "REVOKED" : "ACTIVE"}
                      </div>
                    </div>
                    {t.revokedAt === 0 ? (
                      <button
                        type="button"
                        className="btn ghost sm"
                        disabled={tokenBusy}
                        onClick={() => void revokeApiToken(t.id)}
                        data-testid={`lb-revoke-token-${t.id}`}
                      >
                        <Trash2 size={12} /> Revoke
                      </button>
                    ) : (
                      <span className="chip">Revoked</span>
                    )}
                  </li>
                ))
              )}
            </ul>
          </div>
        </div>
      ) : null}

      {activeTab === "lifecycle" ? (
        <div className="split" style={{ gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)", alignItems: "start", gap: 12 }}>
          <div className="item-row" style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}>
            <strong style={{ fontSize: 13, display: "inline-flex", alignItems: "center", gap: 6 }}>
              <Database size={14} /> Selective Single-Tenant Backup &amp; Recovery
            </strong>
            <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
              Exports a SHA-256 checksummed relational snapshot strictly scoped to{" "}
              <code>{posture.tenant.id}</code> (including Bridged SQLite data stores) without locking
              any other tenant.
            </p>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <button
                type="button"
                className="btn primary sm"
                disabled={backupBusy}
                onClick={() => void runSelectiveBackup()}
                data-testid="lb-backup-tenant-btn"
              >
                <Archive size={12} /> {backupBusy ? "Exporting…" : "Create Snapshot"}
              </button>
              {snapshot ? (
                <>
                  <button type="button" className="btn sm" onClick={downloadSnapshotJson}>
                    Download JSON
                  </button>
                  <button
                    type="button"
                    className="btn sm"
                    disabled={restoreBusy}
                    onClick={() => void runSelectiveRestore()}
                    data-testid="lb-restore-tenant-btn"
                  >
                    <RotateCcw size={12} /> {restoreBusy ? "Restoring…" : "Verify & Restore"}
                  </button>
                </>
              ) : null}
            </div>
            {snapshot ? (
              <div
                className="item-row"
                style={{ flexDirection: "column", alignItems: "flex-start", gap: 3, fontSize: 11.5, fontFamily: "var(--font-mono)" }}
                data-testid="lb-backup-snapshot-summary"
              >
                <span>SHA-256: {snapshot.checksumSha256.slice(0, 28)}…</span>
                <span>
                  Workspaces: {snapshot.workspaces.length} · Members: {snapshot.memberships.length}
                </span>
              </div>
            ) : null}
          </div>

          <div
            className="item-row"
            style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}
            data-testid="lb-key-rotation-panel"
          >
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
              <strong style={{ fontSize: 13, display: "inline-flex", alignItems: "center", gap: 6 }}>
                <KeyRound size={14} /> Per-Tenant DEK Key Rotation
              </strong>
              <span className="chip pousse tabular-num" data-testid="lb-current-key-version">
                Key v{posture.tenant.keyVersion}
              </span>
            </div>
            <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
              Generates a fresh AES-256-GCM data encryption key wrapped under the tenant KEK, bumps{" "}
              <code>keyVersion</code>, and logs a WORM <code>tenant.key.rotate</code> receipt.
            </p>
            <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12, cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={rewrapOnRotate}
                onChange={(e) => setRewrapOnRotate(e.target.checked)}
                data-testid="lb-rotate-rewrap-checkbox"
              />
              <span>Re-encrypt existing binary artifacts in place under new DEK version</span>
            </label>
            <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
              <button
                type="button"
                className="btn primary sm"
                disabled={rotateBusy}
                onClick={() => void runKeyRotation()}
                data-testid="lb-rotate-key-btn"
              >
                <KeyRound size={12} /> {rotateBusy ? "Rotating…" : "Rotate Encryption Key"}
              </button>
              {lastRotation ? (
                <span
                  style={{ fontSize: 11.5, fontFamily: "var(--font-mono)", color: "var(--ink-muted)" }}
                  data-testid="lb-rotation-report"
                >
                  v{lastRotation.previousVersion} → v{lastRotation.newVersion} ({lastRotation.rewrappedBlobs} blob(s)
                  re-wrapped)
                </span>
              ) : null}
            </div>
          </div>

          <div
            className="item-row"
            style={{ gridColumn: "1 / -1", flexDirection: "column", alignItems: "stretch", gap: 8 }}
          >
            <strong style={{ fontSize: 13, display: "inline-flex", alignItems: "center", gap: 6 }}>
              <AlertTriangle size={14} /> Tenant Lifecycle (Suspend &amp; Crypto-Shred Offboard)
            </strong>
            {isLocalTenant ? (
              <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
                The built-in local desktop tenant (<code>tnt_local</code>) cannot be suspended or
                offboarded. Switch to an enterprise tenant to manage lifecycle actions.
              </p>
            ) : (
              <>
                <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
                  Offboarding permanently crypto-shreds per-tenant DEKs, revokes all scoped API
                  tokens, purges Bridged SQLite storage, and refuses automatically while any Legal
                  Hold is active ({activeLegalHoldsCount} active).
                </p>
                <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                  <button
                    type="button"
                    className="btn sm"
                    onClick={() => {
                      setLifecycleReason("");
                      setLifecycleConfirmSlug("");
                      setLifecycleModal("suspend");
                    }}
                    data-testid="lb-suspend-tenant-btn"
                  >
                    Suspend Tenant
                  </button>
                  <button
                    type="button"
                    className="btn danger sm"
                    disabled={activeLegalHoldsCount > 0}
                    title={
                      activeLegalHoldsCount > 0
                        ? "Release all active Legal Holds before offboarding"
                        : "Crypto-shred DEKs and offboard tenant"
                    }
                    onClick={() => {
                      setLifecycleReason("");
                      setLifecycleConfirmSlug("");
                      setLifecycleModal("offboard");
                    }}
                    data-testid="lb-offboard-tenant-btn"
                  >
                    <Trash2 size={12} /> Offboard &amp; Crypto-Shred
                  </button>
                </div>
              </>
            )}
          </div>
        </div>
      ) : null}

      {activeTab === "onboard" ? (
        <div className="item-row" style={{ flexDirection: "column", alignItems: "stretch", gap: 10 }}>
          <strong style={{ fontSize: 13, display: "inline-flex", alignItems: "center", gap: 6 }}>
            <Building2 size={14} /> Onboard Isolated Enterprise Tenant ({tenants.length} active)
          </strong>
          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(180px, 1fr))", gap: 8 }}>
            <label className="field">
              <span className="field-label">Tenant Slug</span>
              <input
                type="text"
                className="input"
                placeholder="zurich-desk"
                value={newSlug}
                onChange={(e) => setNewSlug(e.target.value)}
                data-testid="lb-onboard-slug-input"
              />
            </label>
            <label className="field">
              <span className="field-label">Institution Name</span>
              <input
                type="text"
                className="input"
                placeholder="Zurich Private Bank AG"
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
                data-testid="lb-onboard-name-input"
              />
            </label>
            <label className="field">
              <span className="field-label">Isolation Model</span>
              <select
                className="select"
                value={newIsolation}
                onChange={(e) => setNewIsolation(e.target.value as "pooled" | "bridged" | "silo")}
                data-testid="lb-onboard-isolation-select"
              >
                <option value="bridged">Bridged (Dedicated SQLite file)</option>
                <option value="pooled">Pooled (Logical tenant isolation)</option>
                <option value="silo">Silo (Dedicated on-prem instance)</option>
              </select>
            </label>
            <label className="field">
              <span className="field-label">Data Residency</span>
              <input
                type="text"
                className="input"
                value={newResidency}
                onChange={(e) => setNewResidency(e.target.value)}
              />
            </label>
            <label className="field">
              <span className="field-label">Initial Owner Email</span>
              <input
                type="email"
                className="input"
                value={newOwner}
                onChange={(e) => setNewOwner(e.target.value)}
                data-testid="lb-onboard-owner-input"
              />
            </label>
            <label className="field">
              <span className="field-label">Initial Workspace Name</span>
              <input
                type="text"
                className="input"
                value={newWorkspace}
                onChange={(e) => setNewWorkspace(e.target.value)}
              />
            </label>
          </div>
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <button
              type="button"
              className="btn primary sm"
              disabled={onboardBusy || !newSlug.trim() || !newName.trim() || !newOwner.trim()}
              onClick={() => void submitOnboardTenant()}
              data-testid="lb-onboard-submit-btn"
            >
              <Plus size={12} /> {onboardBusy ? "Onboarding…" : "Onboard Tenant"}
            </button>
          </div>
          {onboardedToken ? (
            <div className="item-row" style={{ flexDirection: "column", alignItems: "stretch", gap: 6 }} data-testid="lb-onboard-token-banner">
              <span style={{ fontSize: 12, fontWeight: 600 }}>
                Initial Owner Bootstrap Token for <code>{onboardedToken.tenantId}</code> (shown once):
              </span>
              <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                <code style={{ fontSize: 11, wordBreak: "break-all", flex: 1 }}>{onboardedToken.token}</code>
                <button type="button" className="btn sm" onClick={() => copySecret(onboardedToken.token)}>
                  <Copy size={12} /> Copy
                </button>
              </div>
            </div>
          ) : null}
        </div>
      ) : null}

      {lifecycleModal ? (
        <Modal
          label={lifecycleModal === "suspend" ? "Suspend tenant" : "Offboard & crypto-shred tenant"}
          onClose={() => !lifecycleBusy && setLifecycleModal(null)}
        >
          <div style={{ display: "flex", flexDirection: "column", gap: 12, maxWidth: 440 }}>
            <h3 style={{ margin: 0, fontSize: 15 }}>
              {lifecycleModal === "suspend"
                ? `Suspend ${posture.tenant.name}?`
                : `Permanently Offboard & Crypto-Shred ${posture.tenant.name}?`}
            </h3>
            <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
              {lifecycleModal === "suspend"
                ? "All API requests and workspace reads for this tenant will be blocked immediately while audit records remain preserved."
                : "This permanently destroys per-tenant AES-256-GCM DEKs, revokes all scoped API tokens, and purges Bridged database files. WORM audit receipts remain immutable."}
            </p>
            <label className="field">
              <span className="field-label">Audit Reason</span>
              <input
                type="text"
                className="input"
                placeholder="Reason recorded to WORM audit ledger…"
                value={lifecycleReason}
                onChange={(e) => setLifecycleReason(e.target.value)}
              />
            </label>
            <label className="field">
              <span className="field-label">
                Type <code>{posture.tenant.slug}</code> to confirm
              </span>
              <input
                type="text"
                className="input"
                placeholder={posture.tenant.slug}
                value={lifecycleConfirmSlug}
                onChange={(e) => setLifecycleConfirmSlug(e.target.value)}
                data-testid="lb-lifecycle-confirm-slug"
              />
            </label>
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              <button type="button" className="btn sm" disabled={lifecycleBusy} onClick={() => setLifecycleModal(null)}>
                Cancel
              </button>
              <button
                type="button"
                className="btn danger sm"
                disabled={lifecycleBusy || lifecycleConfirmSlug.trim() !== posture.tenant.slug}
                onClick={() => void executeLifecycleAction()}
                data-testid="lb-lifecycle-confirm-btn"
              >
                {lifecycleBusy ? "Working…" : lifecycleModal === "suspend" ? "Confirm Suspend" : "Confirm Crypto-Shred"}
              </button>
            </div>
          </div>
        </Modal>
      ) : null}
    </div>
  );
}
