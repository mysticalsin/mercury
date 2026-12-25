import {
  AlertTriangle,
  Building2,
  CheckCircle2,
  Cloud,
  Download,
  ExternalLink,
  FileSpreadsheet,
  Lock,
  LogOut,
  Plus,
  RefreshCw,
  Route,
  Scale,
  Send,
  Shield,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { useEffect, useState } from "react";
import {
  client,
  getActiveTenantId,
  notifyPostureChanged,
  setActiveTenantId,
  type AuditChainVerification,
  type BatchPushOutcome,
  type DepartmentRoutingRule,
  type EnterpriseAuditEvent,
  type EnterpriseLegalHold,
  type EnterprisePosture,
  type EnterpriseStatus,
  type EnterpriseTenantRecord,
  type LocalFirewallPreview,
  type RoutingSuggestion,
  type VaultOverview,
} from "../api/client";
import { EnterpriseTenantControlPlane, type GovernanceTab } from "./EnterpriseTenantControlPlane";

interface EnterpriseGatewayViewProps {
  overview: VaultOverview;
  enterprise: EnterpriseStatus | null;
  onEnterpriseChange: (next: EnterpriseStatus | null) => void;
  onRefresh: () => void;
  say: (msg: string) => void;
}

const SAMPLE_FIREWALL_NOTE = `Decision: Hold the 485k EUR deal floor and 28% gross margin guardrail for Frankfurt Bank.
Action: @claire will deliver the DORA compliance addendum by Friday.
Private: pick up the kids after dentist appointment at 4:30 PM.
Note: personal mortgage refinance call moved to Thursday.
Staging key to rotate: sk-ant-api03-exampleRedactedTokenValue123456`;

export function EnterpriseGatewayView({
  overview,
  enterprise,
  onEnterpriseChange,
  onRefresh,
  say,
}: EnterpriseGatewayViewProps) {
  const [entUrl, setEntUrl] = useState(
    enterprise?.serverUrl || "https://secondary-mcp-dev.tony-walteur.workers.dev/bridge",
  );
  const [entToken, setEntToken] = useState("");
  const [entBusy, setEntBusy] = useState(false);

  const [rules, setRules] = useState<DepartmentRoutingRule[]>([]);
  const [suggestions, setSuggestions] = useState<RoutingSuggestion[]>([]);
  const [selectedIds, setSelectedIds] = useState<Record<string, boolean>>({});
  const [ontologies, setOntologies] = useState<
    { brainId: string; label: string; objectCount?: number; typeCount?: number }[]
  >([]);

  // New routing rule form
  const [ruleName, setRuleName] = useState("");
  const [matchField, setMatchField] = useState("tag");
  const [matchValue, setMatchValue] = useState("");
  const [ruleTargetBrain, setRuleTargetBrain] = useState("");

  const [pullingSkills, setPullingSkills] = useState(false);
  const [batchBusy, setBatchBusy] = useState(false);
  const [batchPreviewed, setBatchPreviewed] = useState(false);
  const [batchAcknowledgedFlags, setBatchAcknowledgedFlags] = useState(false);
  const [batchResults, setBatchResults] = useState<BatchPushOutcome[] | null>(null);

  // On-device Privacy Firewall simulator (real Rust /api/firewall/preview)
  const [simText, setSimText] = useState(SAMPLE_FIREWALL_NOTE);
  const [simResult, setSimResult] = useState<LocalFirewallPreview | null>(null);
  const [simBusy, setSimBusy] = useState(false);

  // Enterprise Governance, Multi-Tenant Posture, Legal Holds & Tamper-Evident WORM Audit Trail
  const [posture, setPosture] = useState<EnterprisePosture | null>(null);
  const [tenants, setTenants] = useState<EnterpriseTenantRecord[]>([]);
  const [govTab, setGovTab] = useState<GovernanceTab>("audit");
  const [auditEvents, setAuditEvents] = useState<EnterpriseAuditEvent[]>([]);
  const [auditChain, setAuditChain] = useState<AuditChainVerification | null>(null);
  const [auditActionFilter, setAuditActionFilter] = useState("");
  const [auditDecisionFilter, setAuditDecisionFilter] = useState("");
  const [verifyingChain, setVerifyingChain] = useState(false);
  const [legalHolds, setLegalHolds] = useState<EnterpriseLegalHold[]>([]);
  const [holdReason, setHoldReason] = useState("");
  const [holdBusy, setHoldBusy] = useState(false);

  const loadGovernance = async (
    actionFilter = auditActionFilter,
    decisionFilter = auditDecisionFilter,
    overrideTenantId?: string,
  ) => {
    try {
      const requestedTid = overrideTenantId ?? getActiveTenantId();
      const [p, tRes] = await Promise.all([
        client.enterprisePosture(requestedTid),
        client.enterpriseTenants().catch(() => ({ ok: true, tenants: [] as EnterpriseTenantRecord[] })),
      ]);
      if (!p?.ok || !p?.tenant?.id) return;
      setPosture(p);
      setTenants(tRes?.tenants?.length ? tRes.tenants : [p.tenant]);
      setAuditChain(p.auditChain ?? null);
      const [aud, holds] = await Promise.all([
        client.enterpriseAudit({
          tenantId: p.tenant.id,
          action: actionFilter.trim() || undefined,
          decision: decisionFilter || undefined,
          limit: 50,
        }),
        client.enterpriseLegalHolds(p.tenant.id),
      ]);
      setAuditEvents(aud?.events ?? []);
      if (aud?.chain) setAuditChain(aud.chain);
      setLegalHolds(holds?.legalHolds ?? []);
    } catch {
      // Governance routes require the unified Crew + Vault server; fail cleanly in isolated mocks.
    }
  };

  const switchTenant = async (nextTid: string) => {
    setActiveTenantId(nextTid);
    await loadGovernance(auditActionFilter, auditDecisionFilter, nextTid);
    notifyPostureChanged();
    onRefresh();
  };

  const verifyAuditChainNow = async () => {
    setVerifyingChain(true);
    try {
      const res = await client.enterpriseVerifyAudit(posture?.tenant.id);
      setAuditChain(res.verification);
      say(
        res.verification.valid
          ? `WORM Audit Chain cryptographically verified (${res.verification.totalEvents} event${res.verification.totalEvents === 1 ? "" : "s"}, head #${res.verification.headSeq}).`
          : `AUDIT CHAIN INTEGRITY FAILURE at seq #${res.verification.firstBrokenSeq}: ${res.verification.failureReason}`,
      );
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not verify audit chain");
    } finally {
      setVerifyingChain(false);
    }
  };

  const createLegalHold = async () => {
    if (!posture || !holdReason.trim() || holdBusy) return;
    setHoldBusy(true);
    try {
      await client.placeLegalHold(posture.tenant.id, holdReason.trim());
      setHoldReason("");
      notifyPostureChanged();
      say("Placed compliance Legal Hold (workspace deletion & tenant offboarding are now blocked).");
      await loadGovernance();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not place legal hold");
    } finally {
      setHoldBusy(false);
    }
  };

  const releaseHold = async (holdId: string) => {
    if (!posture || holdBusy) return;
    setHoldBusy(true);
    try {
      await client.releaseLegalHold(posture.tenant.id, holdId);
      notifyPostureChanged();
      say("Released Legal Hold and recorded immutable audit receipt.");
      await loadGovernance();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not release legal hold");
    } finally {
      setHoldBusy(false);
    }
  };

  const runFirewallSim = async (text = simText) => {
    if (!text.trim()) return;
    setSimBusy(true);
    try {
      const res = await client.localFirewallPreview("Frankfurt Bid Notes", text);
      setSimResult(res.firewall);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not check the text");
    } finally {
      setSimBusy(false);
    }
  };

  const loadGateway = async () => {
    try {
      const [ent, sug] = await Promise.all([
        client.enterpriseStatus(),
        client.gatewaySuggestions(),
      ]);
      onEnterpriseChange(ent);
      if (ent.serverUrl) setEntUrl(ent.serverUrl);
      if (ent.targets.length > 0 && !ruleTargetBrain) {
        setRuleTargetBrain(ent.targets[0].brainId);
      }
      setRules(sug.rules);
      setSuggestions(sug.suggestions);
      setBatchPreviewed(false);
      setBatchAcknowledgedFlags(false);

      if (ent.connected) {
        void client
          .enterpriseOntologies()
          .then((res) => setOntologies(res.brains ?? []))
          .catch(() => setOntologies([]));
      } else {
        setOntologies([]);
      }
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not read the Enterprise Brain connection");
    }
  };

  useEffect(() => {
    void loadGateway();
    void runFirewallSim(SAMPLE_FIREWALL_NOTE);
    void loadGovernance();
  }, []);

  const openBrowserPairing = async () => {
    if (!entUrl.trim()) return;
    try {
      const res = await client.enterpriseBrowserStart(entUrl.trim(), true);
      if (!res.launchedBrowser) {
        window.open(res.pairingUrl, "_blank", "noopener,noreferrer");
      }
      say("Opened Enterprise Brain pairing page in your browser.");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not launch Enterprise Brain pairing");
    }
  };

  const signIn = async () => {
    if (!entUrl.trim() || !entToken.trim()) return;
    setEntBusy(true);
    try {
      const res = await client.enterpriseConnect(entUrl.trim(), entToken.trim());
      onEnterpriseChange(res);
      setEntToken("");
      if (res.targets[0]) setRuleTargetBrain(res.targets[0].brainId);
      say(`Connected to Enterprise Brain as ${res.email} (${res.targets.length} authorized departments)`);
      await loadGateway();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Enterprise Brain sign-in failed");
    } finally {
      setEntBusy(false);
    }
  };

  const signOut = async () => {
    setEntBusy(true);
    try {
      await client.enterpriseDisconnect();
      onEnterpriseChange({ connected: false, targets: [], recentPushes: [] });
      setOntologies([]);
      setSuggestions([]);
      say("Signed out of Enterprise Brain. Everything remains local inside Mercury Brain on this Mac.");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Sign out failed");
    } finally {
      setEntBusy(false);
    }
  };

  const addRule = async () => {
    if (!ruleName.trim() || !matchValue.trim() || !ruleTargetBrain) return;
    const target = enterprise?.targets.find((t) => t.brainId === ruleTargetBrain);
    try {
      await client.createGatewayRule({
        name: ruleName.trim(),
        matchField,
        matchValue: matchValue.trim(),
        targetBrainId: ruleTargetBrain,
        targetLabel: target?.label ?? ruleTargetBrain,
      });
      setRuleName("");
      setMatchValue("");
      say(`Added routing rule for ${target?.label ?? ruleTargetBrain}`);
      await loadGateway();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not add routing rule");
    }
  };

  const deleteRule = async (id: string) => {
    try {
      await client.deleteGatewayRule(id);
      say("Removed routing rule");
      await loadGateway();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not delete rule");
    }
  };

  const pullDepartmentSkills = async () => {
    setPullingSkills(true);
    try {
      const res = await client.enterprisePullSkills();
      say(
        `Synced ${res.report.pulledCount} authorized department skills into local Skills/ (${res.report.departments.join(", ") || "Enterprise Brain"})`,
      );
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not pull Enterprise Brain skills");
    } finally {
      setPullingSkills(false);
    }
  };

  const previewSensitivityFlags = (batchResults ?? []).flatMap(
    (b) => b.result?.firewall.sensitivityFlags ?? [],
  );
  const batchNeedsFlagAck = previewSensitivityFlags.length > 0 && !batchAcknowledgedFlags;

  const runBatchPush = async (dryRun: boolean) => {
    const chosen = suggestions.filter((s) => selectedIds[`${s.itemKind}:${s.itemId}`]);
    if (chosen.length === 0) {
      say("Select at least one queued note or meeting first");
      return;
    }
    if (!dryRun && batchNeedsFlagAck) {
      say("Review and explicitly acknowledge sensitivity flags before confirming send.");
      return;
    }
    setBatchBusy(true);
    try {
      const res = await client.enterpriseBatchPush({
        dryRun,
        items: chosen.map((s) => ({
          noteId: s.itemKind === "note" ? s.itemId : undefined,
          meetingId: s.itemKind === "meeting" ? s.itemId : undefined,
          targetBrainId: s.targetBrainId,
          acknowledgedFlags: dryRun ? false : batchAcknowledgedFlags,
        })),
      });
      setBatchResults(res.outcomes);
      const okCount = res.outcomes.filter((o) => o.ok).length;
      if (dryRun) {
        setBatchPreviewed(true);
        setBatchAcknowledgedFlags(false);
        say(`Privacy Firewall preview cleared for ${okCount}/${res.outcomes.length} items — click Confirm & Send when ready`);
      } else {
        setBatchPreviewed(false);
        setBatchAcknowledgedFlags(false);
        setSelectedIds({});
        say(`Confirmed & sent ${okCount}/${res.outcomes.length} items to Enterprise Brain`);
        await loadGateway();
      }
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Batch send failed");
    } finally {
      setBatchBusy(false);
    }
  };

  const titleById = new Map<string, string>(suggestions.map((s) => [s.itemId, s.itemTitle]));
  const targetLabelById = new Map<string, string>([
    ...(enterprise?.targets.map((t) => [t.brainId, t.label] as const) ?? []),
    ...suggestions.map((s) => [s.targetBrainId, s.targetLabel] as const),
  ]);
  const syncedEnterpriseSkills = overview.skills.filter((s) => s.status === "enterprise-synced");
  const deviceLabel = overview.device_name || "This Mac";

  return (
    <div className="lb-page" data-testid="lb-gateway-view">
      <header className="view-header">
        <div>
          <h1>Enterprise Brain</h1>
          <p className="view-header-sub">
            Everything in <strong>Mercury Brain</strong> stays strictly on {deviceLabel} until you
            inspect the fail-closed Privacy Firewall diff and explicitly confirm sending to an
            authorized department in <strong>Enterprise Brain</strong>.
          </p>
        </div>
        <div className="view-header-actions">
          {enterprise?.connected ? (
            <button
              type="button"
              className="btn pousse sm"
              disabled={pullingSkills}
              onClick={() => void pullDepartmentSkills()}
              data-testid="lb-pull-skills-btn"
            >
              <Download size={13} />{" "}
              {pullingSkills ? "Pulling Skills…" : `Pull Department Skills (${syncedEnterpriseSkills.length} local)`}
            </button>
          ) : (
            <span className="chip pousse">Local Only · Explicit Confirm Required</span>
          )}
        </div>
      </header>

      {/* Sign-In / Connected Principal Card */}
      <section className="panel-card" data-testid="lb-enterprise-cloud-card">
        <div className="panel-head">
          <h2 className="panel-title">
            <Cloud size={15} /> Mercury Brain → Enterprise Brain Bridge
          </h2>
          <span className={`chip ${enterprise?.connected ? "pousse" : ""}`}>
            {enterprise?.connected ? `Signed in · ${enterprise.email}` : "Disconnected (Local Mac Only)"}
          </span>
        </div>

        {enterprise?.connected ? (
          <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 8, fontSize: 12.5 }}>
              <span style={{ color: "var(--ink-muted)" }}>
                Enterprise Brain Endpoint: <code>{enterprise.serverUrl}</code> · Token:{" "}
                <code>{enterprise.tokenHint}</code>
              </span>
              <button type="button" className="btn sm" disabled={entBusy} onClick={() => void signOut()}>
                <LogOut size={13} /> Sign Out
              </button>
            </div>

            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(240px, 1fr))", gap: 10 }}>
              {enterprise.targets.map((t) => {
                const ont = ontologies.find((o) => o.brainId === t.brainId);
                return (
                  <div key={t.brainId} className="item-row" style={{ flexDirection: "column", gap: 5 }}>
                    <div style={{ display: "flex", justifyContent: "space-between", width: "100%", alignItems: "center" }}>
                      <strong style={{ fontSize: 13.5, display: "inline-flex", alignItems: "center", gap: 5 }}>
                        <Building2 size={13} /> {t.label}
                      </strong>
                      <span className={`chip ${t.canDirectPublish ? "pousse" : ""}`}>
                        {t.canDirectPublish ? "Direct" : "Review Queue"}
                      </span>
                    </div>
                    <div style={{ fontSize: 11.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                      Scope: {t.brainId} · {t.restricted ? "Restricted NDA" : "Department Isolated"}
                      {ont ? ` · ${ont.objectCount ?? 0} objects` : ""}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        ) : (
          <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 12, flexWrap: "wrap" }}>
              <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)", maxWidth: 640 }}>
                Connect to Rain Enterprise Brain in your browser to receive a scoped department
                session, or enter your <code>sec_pat_…</code> token below. Credentials seal into
                macOS Keychain.
              </p>
              <button type="button" className="btn pousse sm" onClick={() => void openBrowserPairing()}>
                <ExternalLink size={13} /> Sign in via Browser
              </button>
            </div>
            <div className="fields">
              <label className="field">
                <span className="field-label">Enterprise Brain URL</span>
                <input
                  type="url"
                  className="input"
                  spellCheck={false}
                  aria-label="Rain Enterprise Server URL"
                  placeholder="https://secondary-mcp-dev.tony-walteur.workers.dev/bridge"
                  value={entUrl}
                  onChange={(e) => setEntUrl(e.target.value)}
                />
              </label>
              <label className="field">
                <span className="field-label">Scoped Access Token (sec_pat_…)</span>
                <input
                  type="password"
                  className="input"
                  spellCheck={false}
                  aria-label="Rain Personal Access Token"
                  placeholder="sec_pat_…"
                  value={entToken}
                  onChange={(e) => setEntToken(e.target.value)}
                />
              </label>
              <button
                type="button"
                className="btn primary"
                disabled={entBusy || !entUrl.trim() || !entToken.trim()}
                onClick={() => void signIn()}
                data-testid="lb-enterprise-signin-btn"
              >
                {entBusy ? "Connecting…" : "Connect Enterprise Brain"}
              </button>
            </div>
          </div>
        )}
      </section>

      {/* Interactive Local Privacy Firewall Preview (Real Rust Engine — Works Even Before Sign-In) */}
      {!enterprise?.connected ? (
        <div className="split" style={{ gridTemplateColumns: "minmax(0, 1.35fr) minmax(280px, 0.75fr)", alignItems: "stretch" }}>
          <section className="panel-card" data-testid="lb-local-firewall-sandbox">
            <div className="panel-head">
              <h2 className="panel-title">
                <ShieldCheck size={15} /> Live On-Device Privacy Firewall Preview
              </h2>
              <button
                type="button"
                className="btn sm"
                disabled={simBusy || !simText.trim()}
                onClick={() => void runFirewallSim()}
              >
                {simBusy ? "Scanning…" : "Scan Draft"}
              </button>
            </div>
            <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
              Test how Mercury inspects a local note in Rust before anything ever leaves your device:
              personal health, finance, and family lines stay local while leaked tokens and financial
              PII (PAN, SSN, IBAN, SWIFT) are blocked.
            </p>
            <textarea
              className="textarea"
              rows={6}
              style={{ fontFamily: "var(--font-mono)", fontSize: 12.5, minHeight: 132 }}
              value={simText}
              onChange={(e) => setSimText(e.target.value)}
              aria-label="Privacy Firewall test note"
            />
            {simResult ? (
              <div className="split" style={{ gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)", gap: 10, alignItems: "stretch" }}>
                <div className="item-row" style={{ flexDirection: "column", gap: 6 }}>
                  <span style={{ fontSize: 12, fontWeight: 600, display: "inline-flex", alignItems: "center", gap: 5 }}>
                    <Lock size={12} /> Stays Local ({simResult.excludedSegments.length})
                  </span>
                  {simResult.blockedBySecrets ? (
                    <span className="chip danger">
                      <AlertTriangle size={11} /> Blocked secrets: {simResult.redactedSecrets.join(", ")}
                    </span>
                  ) : null}
                  {simResult.excludedSegments.length > 0 ? (
                    simResult.excludedSegments.map((seg, i) => (
                      <div key={i} style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                        <span className="chip">{seg.category}</span> {seg.excerpt}
                      </div>
                    ))
                  ) : (
                    <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>No personal passages detected.</span>
                  )}
                </div>
                <div className="item-row" style={{ flexDirection: "column", gap: 6 }}>
                  <span style={{ fontSize: 12, fontWeight: 600 }}>Clean Enterprise Payload</span>
                  <pre className="code-block" style={{ width: "100%", maxHeight: 180 }}>
                    {simResult.cleanText}
                  </pre>
                </div>
              </div>
            ) : null}
          </section>

          <section className="panel-card">
            <h2 className="panel-title">
              <Shield size={15} /> Three-Step Pairing
            </h2>
            <ol style={{ margin: 0, paddingLeft: 18, display: "flex", flexDirection: "column", gap: 10, fontSize: 12.5, color: "var(--ink-secondary)" }}>
              <li>
                Open your Rain Enterprise control plane and select <strong>Connect Mercury</strong>.
              </li>
              <li>
                Generate a 30-day scoped <code>sec_pat_...</code> token bound to your department
                permissions.
              </li>
              <li>
                Paste the token above and click <strong>Connect Enterprise Brain</strong>. Only your
                authorized Department Brains appear for routing and skill sync.
              </li>
            </ol>
            <div className="item-row" style={{ marginTop: "auto", flexDirection: "column", gap: 4 }}>
              <span style={{ fontSize: 12, fontWeight: 600 }}>Fail-Closed Guarantees</span>
              <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                Locked AES-256-GCM notes are excluded from routing rules, batch pushes, FTS5, and
                MCP. Every outbound URL is checked against SSRF IP blocks.
              </span>
            </div>
          </section>
        </div>
      ) : null}

      {/* Enterprise Multi-Tenant Governance, Legal Holds & Tamper-Evident WORM Compliance Audit Trail */}
      {posture ? (
        <section className="panel-card" data-testid="lb-enterprise-governance-card">
          <div className="panel-head">
            <h2 className="panel-title">
              <ShieldCheck size={15} /> Governance, Multi-Tenant Posture &amp; WORM Compliance Audit Trail
            </h2>
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
              <span className="chip pousse" data-testid="lb-posture-mode-chip">
                {posture.deploymentMode} · {posture.isolationModel}
              </span>
              <span className={`chip ${auditChain?.valid ? "pousse" : "danger"}`} data-testid="lb-audit-chain-status">
                {auditChain?.valid
                  ? `Chain Verified · ${auditChain.totalEvents} event${auditChain.totalEvents === 1 ? "" : "s"}`
                  : "Audit Chain Broken"}
              </span>
              <button
                type="button"
                className="btn sm"
                disabled={verifyingChain}
                onClick={() => void verifyAuditChainNow()}
                data-testid="lb-verify-audit-btn"
              >
                <RefreshCw size={12} /> {verifyingChain ? "Verifying…" : "Verify Chain"}
              </button>
              <a
                className="btn sm"
                href={client.enterpriseAuditExportUrl("jsonl", posture.tenant.id)}
                download="mercury-audit.jsonl"
                data-testid="lb-export-audit-jsonl"
              >
                <Download size={12} /> NDJSON
              </a>
              <a
                className="btn sm"
                href={client.enterpriseAuditExportUrl("csv", posture.tenant.id)}
                download="mercury-audit.csv"
                data-testid="lb-export-audit-csv"
              >
                <FileSpreadsheet size={12} /> CSV
              </a>
            </div>
          </div>

          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(180px, 1fr))", gap: 8 }}>
            <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 2 }}>
              <span style={{ fontSize: 11, color: "var(--ink-muted)" }}>Active Tenant</span>
              <strong style={{ fontSize: 13 }}>{posture.tenant.name}</strong>
              <span style={{ fontSize: 11, fontFamily: "var(--font-mono)", color: "var(--ink-muted)" }}>
                {posture.tenant.id} · {posture.tenant.dataResidency}
              </span>
            </div>
            <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 2 }}>
              <span style={{ fontSize: 11, color: "var(--ink-muted)" }}>Retention &amp; Financial DLP</span>
              <strong className="tabular-num" style={{ fontSize: 13 }}>
                {posture.tenant.config.retentionDays} days ·{" "}
                {posture.tenant.config.enforceFinancialDlp ? "DLP Enforced" : "DLP Off"}
              </strong>
              <span style={{ fontSize: 11, color: "var(--ink-muted)" }}>
                {posture.tenant.config.airGapped ? "Air-Gapped Egress Lock" : "SSRF + Review Guarded"}
              </span>
            </div>
            <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 2 }}>
              <span style={{ fontSize: 11, color: "var(--ink-muted)" }}>Ledger Head Hash (SHA-256)</span>
              <strong className="audit-seq" style={{ fontSize: 13 }}>
                Seq #{auditChain?.headSeq ?? 0}
              </strong>
              <span style={{ fontSize: 11, fontFamily: "var(--font-mono)", color: "var(--ink-muted)" }}>
                {(auditChain?.headHash ?? "").slice(0, 18)}…
              </span>
            </div>
            <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 2 }}>
              <span style={{ fontSize: 11, color: "var(--ink-muted)" }}>Compliance Legal Holds</span>
              <strong className="tabular-num" style={{ fontSize: 13 }}>
                {legalHolds.filter((h) => h.releasedAt === 0).length} Active
              </strong>
              <span style={{ fontSize: 11, color: "var(--ink-muted)" }}>
                Key v{posture.tenant.keyVersion} · Role: {posture.role}
              </span>
            </div>
          </div>

          <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center", justifyContent: "space-between" }}>
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }} role="tablist" aria-label="Enterprise governance sections">
              {(
                [
                  ["audit", "Audit & Legal Holds"],
                  ["policy", "Policy & Quotas"],
                  ["access", "Members & API Tokens"],
                  ["lifecycle", "Backup & Lifecycle"],
                  ["onboard", "+ Onboard Tenant"],
                ] as const
              ).map(([tabId, label]) => (
                <button
                  key={tabId}
                  type="button"
                  role="tab"
                  aria-selected={govTab === tabId}
                  className={`btn sm ${govTab === tabId ? "primary" : "ghost"}`}
                  onClick={() => setGovTab(tabId)}
                  data-testid={`lb-gov-tab-${tabId}`}
                >
                  {label}
                </button>
              ))}
            </div>
            <label style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12 }}>
              <span style={{ color: "var(--ink-muted)" }}>Tenant:</span>
              <select
                className="select"
                value={posture.tenant.id}
                onChange={(e) => void switchTenant(e.target.value)}
                data-testid="lb-tenant-switcher"
              >
                {tenants.map((t) => (
                  <option key={t.id} value={t.id}>
                    {t.name} ({t.id} · {t.isolationMode})
                  </option>
                ))}
              </select>
            </label>
          </div>

          <EnterpriseTenantControlPlane
            posture={posture}
            tenants={tenants}
            activeTab={govTab}
            activeLegalHoldsCount={legalHolds.filter((h) => h.releasedAt === 0).length}
            onTenantSwitched={async (nextTid) => {
              await loadGovernance(auditActionFilter, auditDecisionFilter, nextTid);
              setGovTab("policy");
              onRefresh();
            }}
            onRefreshGovernance={async () => {
              await loadGovernance();
            }}
            say={say}
          />

          {govTab === "audit" ? (
          <div className="split" style={{ gridTemplateColumns: "minmax(0, 1.4fr) minmax(260px, 0.85fr)", alignItems: "start" }}>
            <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
                <input
                  type="text"
                  className="input"
                  style={{ flex: 1, minWidth: 160 }}
                  placeholder="Filter by action (e.g. legal_hold.place, tenant.onboard)"
                  value={auditActionFilter}
                  onChange={(e) => setAuditActionFilter(e.target.value)}
                />
                <select
                  className="select"
                  value={auditDecisionFilter}
                  onChange={(e) => {
                    const next = e.target.value;
                    setAuditDecisionFilter(next);
                    void loadGovernance(auditActionFilter, next);
                  }}
                >
                  <option value="">All decisions</option>
                  <option value="ALLOW">ALLOW</option>
                  <option value="DENY">DENY</option>
                </select>
                <button
                  type="button"
                  className="btn sm"
                  onClick={() => void loadGovernance(auditActionFilter, auditDecisionFilter)}
                >
                  Filter
                </button>
              </div>
              {auditEvents.length === 0 ? (
                <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
                  No tamper-evident WORM audit events recorded for this filter yet.
                </p>
              ) : (
                <ul className="item-list" style={{ maxHeight: 240, overflowY: "auto" }} data-testid="lb-audit-events-list">
                  {auditEvents.map((ev) => (
                    <li key={`${ev.tenantId}-${ev.seq}`} className="item-row" style={{ fontSize: 12 }}>
                      <div style={{ minWidth: 0 }}>
                        <div>
                          <span className="audit-seq" style={{ fontFamily: "var(--font-mono)", marginRight: 6 }}>
                            #{ev.seq}
                          </span>
                          <strong>{ev.action}</strong>{" "}
                          <span style={{ color: "var(--ink-muted)" }}>
                            ({ev.resourceKind}:{ev.resourceId || "—"})
                          </span>
                        </div>
                        <div className="audit-ts" style={{ fontSize: 11, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                          {new Date(ev.tsMs).toISOString().slice(0, 19).replace("T", " ")}Z · caller={ev.callerId} · hash={ev.entryHash.slice(0, 12)}…
                        </div>
                      </div>
                      <span className={`chip ${ev.decision === "DENY" ? "danger" : "pousse"}`}>
                        {ev.decision}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </div>

            <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              <strong style={{ fontSize: 12.5, display: "inline-flex", alignItems: "center", gap: 5 }}>
                <Scale size={13} /> Legal Holds (Blocks Deletion &amp; Offboarding)
              </strong>
              <div style={{ display: "flex", gap: 6 }}>
                <input
                  type="text"
                  className="input"
                  style={{ flex: 1 }}
                  placeholder="Matter / regulatory hold reason…"
                  value={holdReason}
                  onChange={(e) => setHoldReason(e.target.value)}
                  data-testid="lb-legal-hold-input"
                />
                <button
                  type="button"
                  className="btn sm"
                  disabled={holdBusy || !holdReason.trim()}
                  onClick={() => void createLegalHold()}
                  data-testid="lb-legal-hold-place-btn"
                >
                  Place Hold
                </button>
              </div>
              {legalHolds.length === 0 ? (
                <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
                  No compliance legal holds placed on this tenant.
                </p>
              ) : (
                <ul className="item-list" style={{ maxHeight: 190, overflowY: "auto" }}>
                  {legalHolds.map((hold) => (
                    <li key={hold.id} className="item-row" style={{ fontSize: 12 }}>
                      <div style={{ minWidth: 0 }}>
                        <strong>{hold.reason}</strong>
                        <div style={{ fontSize: 11, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                          {hold.releasedAt === 0 ? "ACTIVE" : "RELEASED"} · by {hold.placedBy}
                        </div>
                      </div>
                      {hold.releasedAt === 0 ? (
                        <button
                          type="button"
                          className="btn ghost sm"
                          disabled={holdBusy}
                          onClick={() => void releaseHold(hold.id)}
                        >
                          Release
                        </button>
                      ) : (
                        <span className="chip">Released</span>
                      )}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
          ) : null}
        </section>
      ) : null}

      {/* Department Routing Rules + Batch Privacy-Firewalled Queue */}
      {enterprise?.connected ? (
        <div className="split" style={{ gridTemplateColumns: "1fr 1.2fr", alignItems: "stretch" }}>
          <section className="panel-card">
            <h2 className="panel-title">
              <Route size={15} /> Department Routing Rules
            </h2>
            <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
              Automatically match local folders, tags, or connectors to your authorized Department
              Brains. Locked notes are always excluded.
            </p>

            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
              <input
                type="text"
                className="input"
                placeholder="Rule name (e.g. RFP Notes)"
                value={ruleName}
                onChange={(e) => setRuleName(e.target.value)}
              />
              <select className="select" value={matchField} onChange={(e) => setMatchField(e.target.value)}>
                <option value="tag">Tag equals</option>
                <option value="folder">Folder contains</option>
                <option value="source">Connector equals</option>
                <option value="department">Department matches</option>
                <option value="keyword">Keyword contains</option>
              </select>
              <input
                type="text"
                className="input"
                placeholder="Match value (e.g. rfp, apple_notes)"
                value={matchValue}
                onChange={(e) => setMatchValue(e.target.value)}
              />
              <select
                className="select"
                value={ruleTargetBrain}
                onChange={(e) => setRuleTargetBrain(e.target.value)}
              >
                {enterprise.targets.map((t) => (
                  <option key={t.brainId} value={t.brainId}>
                    {t.label}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <button
                type="button"
                className="btn primary sm"
                disabled={!ruleName.trim() || !matchValue.trim() || !ruleTargetBrain}
                onClick={() => void addRule()}
              >
                <Plus size={13} /> Add Routing Rule
              </button>
            </div>

            {rules.length > 0 ? (
              <ul className="item-list">
                {rules.map((r) => (
                  <li key={r.id} className="item-row">
                    <div>
                      <strong style={{ fontSize: 13 }}>{r.name}</strong>
                      <div style={{ fontSize: 11.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                        {r.matchField} = "{r.matchValue}" → {r.targetLabel}
                      </div>
                    </div>
                    <button type="button" className="btn ghost sm icon-only" aria-label={`Delete ${r.name}`} onClick={() => void deleteRule(r.id)}>
                      <Trash2 size={13} />
                    </button>
                  </li>
                ))}
              </ul>
            ) : null}
          </section>

          <section className="panel-card">
            <div className="panel-head">
              <h2 className="panel-title">
                <ShieldCheck size={15} /> Enterprise Brain Staged Queue ({suggestions.length})
              </h2>
              <div style={{ display: "flex", gap: 6 }}>
                <button
                  type="button"
                  className="btn sm"
                  disabled={batchBusy || suggestions.length === 0}
                  onClick={() => void runBatchPush(true)}
                >
                  1. Preview Firewall
                </button>
                <button
                  type="button"
                  className="btn pousse sm"
                  disabled={batchBusy || suggestions.length === 0 || !batchPreviewed || batchNeedsFlagAck}
                  onClick={() => void runBatchPush(false)}
                  title={
                    batchNeedsFlagAck
                      ? "Acknowledge the Privacy Firewall sensitivity notices first"
                      : batchPreviewed
                        ? "Explicitly confirm sending clean redacted payload to Enterprise Brain"
                        : "Run Privacy Firewall preview first before confirming send"
                  }
                >
                  <Send size={12} /> {batchBusy ? "Sending…" : "2. Confirm & Send to Enterprise Brain"}
                </button>
              </div>
            </div>

            {suggestions.length === 0 ? (
              <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
                No unpushed notes or meetings match your current routing rules yet. Add a rule or
                tag a note with a department name.
              </p>
            ) : (
              <ul className="item-list" style={{ maxHeight: 300, overflowY: "auto" }}>
                {suggestions.map((s) => {
                  const key = `${s.itemKind}:${s.itemId}`;
                  return (
                    <li key={key} className="item-row">
                      <label style={{ display: "flex", gap: 8, alignItems: "flex-start", cursor: "pointer", flex: 1 }}>
                        <input
                          type="checkbox"
                          checked={Boolean(selectedIds[key])}
                          disabled={batchBusy}
                          onChange={(e) => {
                            // Only what was previewed may be sent.
                            setBatchPreviewed(false);
                            setBatchAcknowledgedFlags(false);
                            setSelectedIds((prev) => ({ ...prev, [key]: e.target.checked }));
                          }}
                        />
                        <div>
                          <strong style={{ fontSize: 13 }}>{s.itemTitle}</strong>
                          <div style={{ fontSize: 11.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                            {s.itemKind} ({s.folder}) → {s.targetLabel} · {s.matchedRule}
                          </div>
                        </div>
                      </label>
                    </li>
                  );
                })}
              </ul>
            )}

            {batchPreviewed && previewSensitivityFlags.length > 0 ? (
              <label style={{ display: "flex", gap: 8, alignItems: "flex-start", fontSize: 12.5 }} data-testid="lb-batch-ack-flags">
                <input
                  type="checkbox"
                  checked={batchAcknowledgedFlags}
                  onChange={(e) => setBatchAcknowledgedFlags(e.target.checked)}
                />
                <span>
                  I reviewed all {previewSensitivityFlags.length} sensitivity notice(s) in the
                  Privacy Firewall preview and explicitly confirm sending to Enterprise Brain.
                </span>
              </label>
            ) : null}

            {batchResults ? (
              <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                <strong style={{ fontSize: 12 }}>Last Batch Firewall Report</strong>
                {batchResults.map((b) => (
                  <div key={`${b.itemId}-${b.targetBrainId}`} className="item-row" style={{ fontSize: 12 }}>
                    <span>
                      {b.ok ? <CheckCircle2 size={13} style={{ verticalAlign: "-2px", marginRight: 4 }} /> : null}
                      {titleById.get(b.itemId) ?? b.itemId} → {targetLabelById.get(b.targetBrainId) ?? b.targetBrainId}
                    </span>
                    <span className={`chip ${b.ok ? "pousse" : "danger"}`}>
                      {b.ok
                        ? [
                            `${b.result?.firewall.excludedSegments.length ?? 0} private stripped`,
                            `${b.result?.structured.records.length ?? 0} objects`,
                            ...(b.result?.firewall.sensitivityFlags.map((flag) => `check: ${flag.label}`) ?? []),
                          ].join(" · ")
                        : b.error}
                    </span>
                  </div>
                ))}
              </div>
            ) : null}
          </section>
        </div>
      ) : null}

      {/* Audit Trail of Recent Push Receipts */}
      {enterprise?.connected && enterprise.recentPushes.length > 0 ? (
        <section className="panel-card">
          <h2 className="panel-title">Enterprise Push Receipts ({enterprise.recentPushes.length})</h2>
          <ul className="item-list">
            {enterprise.recentPushes.map((p) => (
              <li key={p.id} className="item-row">
                <div>
                  <strong style={{ fontSize: 13 }}>{p.noteTitle}</strong>
                  <div className="audit-ts" style={{ fontSize: 11.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                    → {p.targetLabel} ({p.route}) · {p.createdObjectsCount} ontology objects ·{" "}
                    {p.excludedPrivateCount} private stripped
                    {p.pushedAt ? ` · ${p.pushedAt.slice(0, 19).replace("T", " ")}Z` : ""}
                  </div>
                </div>
                <span className="chip">{p.proposalId ?? "published"}</span>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </div>
  );
}
