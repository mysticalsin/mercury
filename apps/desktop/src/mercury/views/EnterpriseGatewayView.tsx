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
import { useEffect, useRef, useState } from "react";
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
import { canConnectCompany, connectCompany, hasDepartmentServer } from "../department";
import { count, plain } from "../words";
import { EnterpriseTenantControlPlane, type GovernanceTab } from "./EnterpriseTenantControlPlane";

interface EnterpriseGatewayViewProps {
  overview: VaultOverview;
  enterprise: EnterpriseStatus | null;
  onEnterpriseChange: (next: EnterpriseStatus | null) => void;
  onRefresh: () => void;
  say: (msg: string) => void;
}

const SAMPLE_FIREWALL_NOTE = `Decision: Send the project summary after the team review.
Action: @alex will update the plan by Friday.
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
  const [entUrl, setEntUrl] = useState(enterprise?.serverUrl || "");
  // The one server the organization allows, when it names one.
  const [managedUrl, setManagedUrl] = useState<string | null>(null);
  const [policyRead, setPolicyRead] = useState(false);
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
      if (aud?.ok) {
        setAuditEvents(aud.events ?? []);
        if (aud.chain) setAuditChain(aud.chain);
      }
      if (holds?.ok) {
        setLegalHolds(holds.legalHolds ?? []);
      }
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
      notifyPostureChanged();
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
      const res = await client.localFirewallPreview("Sample note", text);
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
    void client
      .policy()
      .then((set) => {
        if (!set?.enterpriseServer) return;
        setManagedUrl(set.enterpriseServer);
        setEntUrl(set.enterpriseServer);
      })
      .catch(() => {})
      .finally(() => setPolicyRead(true));
    void loadGateway();
    void runFirewallSim(SAMPLE_FIREWALL_NOTE);
    void loadGovernance();
  }, []);

  const address = useRef<HTMLInputElement>(null);
  const openBrowserPairing = async () => {
    if (!entUrl.trim()) {
      say("Enter the Enterprise Brain address first.");
      address.current?.focus();
      return;
    }
    try {
      const res = await client.enterpriseBrowserStart(entUrl.trim(), true);
      if (!res.launchedBrowser) {
        window.open(res.pairingUrl, "_blank", "noopener,noreferrer");
      }
      say("Opened the Enterprise Brain sign-in page in your browser.");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not open the sign-in page");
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
      say(`Connected to Enterprise Brain as ${res.email}. You have ${count(res.targets.length, "department")}.`);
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
      onEnterpriseChange({ connected: false, serverUrl: enterprise?.serverUrl, targets: [], recentPushes: [] });
      setOntologies([]);
      setSuggestions([]);
      say("Signed out of Enterprise Brain. Your notes stay on this computer.");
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
      say(`Added a rule for ${target?.label ?? ruleTargetBrain}`);
      await loadGateway();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not add the rule");
    }
  };

  const deleteRule = async (id: string) => {
    try {
      await client.deleteGatewayRule(id);
      say("Removed the rule");
      await loadGateway();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not delete the rule");
    }
  };

  const pullDepartmentSkills = async () => {
    setPullingSkills(true);
    try {
      const res = await client.enterprisePullSkills();
      say(
        `Copied ${count(res.report.pulledCount, "department skill")} to your Skills folder (${res.report.departments.join(", ") || "Enterprise Brain"})`,
      );
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not get department skills");
    } finally {
      setPullingSkills(false);
    }
  };

  const runBatchPush = async (dryRun: boolean) => {
    const chosen = suggestions.filter((s) => selectedIds[`${s.itemKind}:${s.itemId}`]);
    if (chosen.length === 0) {
      say("Tick at least one note or meeting first");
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
          acknowledgedFlags: true,
        })),
      });
      setBatchResults(res.outcomes);
      const okCount = res.outcomes.filter((o) => o.ok).length;
      if (dryRun) {
        setBatchPreviewed(true);
        say(`${okCount} of ${res.outcomes.length} items passed the check. Press Confirm and send when you are ready.`);
      } else {
        setBatchPreviewed(false);
        setSelectedIds({});
        say(`Sent ${okCount} of ${res.outcomes.length} items to Enterprise Brain`);
        await loadGateway();
      }
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not send the items");
    } finally {
      setBatchBusy(false);
    }
  };

  const syncedEnterpriseSkills = overview.skills.filter((s) => s.status === "enterprise-synced");
  const deviceLabel = overview.device_name || "This Mac";

  const governanceCard = posture ? (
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
            {posture.cutOff
              ? "Air-Gapped Egress Lock"
              : posture.tenant.config.airGapped
              ? "Air-Gapped, except agents’ runs"
              : "SSRF + Review Guarded"}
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
                aria-label="Filter by action"
                placeholder="Filter by action (e.g. legal_hold.place, tenant.onboard)"
                value={auditActionFilter}
                onChange={(e) => setAuditActionFilter(e.target.value)}
              />
              <select
                className="select"
                aria-label="Filter by decision"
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
                style={{ flex: 1, minWidth: 0 }}
                aria-label="Hold reason"
                placeholder="Hold reason (e.g. FINMA Audit)"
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
  ) : null;

  // Without an address there is no department server to show: a company is connected to instead.
  if (!hasDepartmentServer(enterprise) && !managedUrl) {
    if (!policyRead) return null;
    return (
      <div className="lb-page" data-testid="lb-gateway-view">
        <header className="view-header">
          <div>
            <h1>Connect to a company</h1>
            <p className="view-header-sub">
              No department server is set up here. A company runs Mercury itself: you connect to it with its
              address and a short code.
            </p>
          </div>
          {canConnectCompany() ? (
            <button type="button" className="btn pousse sm" onClick={connectCompany}>
              <Building2 size={13} /> Connect to a company
            </button>
          ) : (
            <span className="chip">Done in Mercury on a Mac, in the list of workspaces</span>
          )}
        </header>
        {governanceCard}
      </div>
    );
  }

  return (
    <div className="lb-page" data-testid="lb-gateway-view">
      <header className="view-header">
        <div>
          <h1>Enterprise Brain</h1>
          <p className="view-header-sub">
            Share notes and meetings with your departments. Nothing is sent from {deviceLabel} to a
            department until you check what will leave and confirm.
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
              {pullingSkills ? "Getting skills…" : `Get department skills (${syncedEnterpriseSkills.length} here)`}
            </button>
          ) : (
            <span className="chip pousse">You confirm before anything is sent</span>
          )}
        </div>
      </header>
      {governanceCard}

      {/* Sign-In / Connected Principal Card */}
      <section className="panel-card" data-testid="lb-enterprise-cloud-card">
        <div className="panel-head">
          <h2 className="panel-title">
            <Cloud size={15} /> Connection
          </h2>
          <span className={`chip ${enterprise?.connected ? "pousse" : ""}`}>
            {enterprise?.connected ? `Signed in · ${enterprise.email}` : "Not connected"}
          </span>
        </div>

        {enterprise?.connected ? (
          <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 8, fontSize: 12.5 }}>
              <span style={{ color: "var(--ink-muted)" }}>
                Server: <code>{enterprise.serverUrl}</code> · Token:{" "}
                <code>{enterprise.tokenHint}</code>
              </span>
              <button type="button" className="btn sm" disabled={entBusy} onClick={() => void signOut()}>
                <LogOut size={13} /> Sign out
              </button>
            </div>

            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(min(240px, 100%), 1fr))", gap: 10 }}>
              {enterprise.targets.map((t) => {
                const ont = ontologies.find((o) => o.brainId === t.brainId);
                return (
                  <div key={t.brainId} className="item-row" style={{ flexDirection: "column", gap: 5 }}>
                    <div style={{ display: "flex", justifyContent: "space-between", width: "100%", alignItems: "center" }}>
                      <strong style={{ fontSize: 13.5, display: "inline-flex", alignItems: "center", gap: 5 }}>
                        <Building2 size={13} /> {t.label}
                      </strong>
                      <span className={`chip ${t.canDirectPublish ? "pousse" : ""}`}>
                        {t.canDirectPublish ? "Publishes directly" : "Reviewed first"}
                      </span>
                    </div>
                    <div style={{ fontSize: 11.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                      {t.brainId} · {t.restricted ? "Restricted" : "Department only"}
                      {ont ? ` · ${count(ont.objectCount ?? 0, "record")}` : ""}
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
                Sign in through your browser, or paste an access token that starts with{" "}
                <code>sec_pat_</code>. The token is kept in the macOS Keychain.
              </p>
              <button type="button" className="btn pousse sm" onClick={() => void openBrowserPairing()}>
                <ExternalLink size={13} /> Sign in with browser
              </button>
            </div>
            <div className="fields">
              <label className="field">
                <span className="field-label">Enterprise Brain address</span>
                <input
                  ref={address}
                  type="url"
                  className="input"
                  spellCheck={false}
                  aria-label="Enterprise Brain address"
                  placeholder="https://your-company-server/bridge"
                  disabled={managedUrl !== null}
                  value={entUrl}
                  onChange={(e) => setEntUrl(e.target.value)}
                />
                {managedUrl !== null ? <span className="field-label">Set by your organization</span> : null}
              </label>
              <label className="field">
                <span className="field-label">Access token</span>
                <input
                  type="password"
                  className="input"
                  spellCheck={false}
                  aria-label="Access token"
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

      {/* Privacy check on a sample note. It works before sign-in. */}
      {!enterprise?.connected ? (
        <div className="split" style={{ gridTemplateColumns: "minmax(0, 1.35fr) minmax(min(280px, 100%), 0.75fr)", alignItems: "stretch" }}>
          <section className="panel-card" data-testid="lb-local-firewall-sandbox">
            <div className="panel-head">
              <h2 className="panel-title">
                <ShieldCheck size={15} /> Try the privacy check
              </h2>
              <button
                type="button"
                className="btn sm"
                disabled={simBusy || !simText.trim()}
                onClick={() => void runFirewallSim()}
              >
                {simBusy ? "Checking…" : "Check text"}
              </button>
            </div>
            <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
              Type a note to see what would be sent. Lines with health, money or family words are left out,
              and a note with a key in it is blocked. The check looks for words, so read the result yourself.
            </p>
            <textarea
              className="textarea"
              rows={6}
              style={{ fontFamily: "var(--font-mono)", fontSize: 12.5, minHeight: 132 }}
              value={simText}
              onChange={(e) => setSimText(e.target.value)}
              aria-label="Privacy check sample note"
            />
            {simResult ? (
              <div className="split" style={{ gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)", gap: 10, alignItems: "stretch" }}>
                <div className="item-row" style={{ flexDirection: "column", gap: 6 }}>
                  <span style={{ fontSize: 12, fontWeight: 600, display: "inline-flex", alignItems: "center", gap: 5 }}>
                    <Lock size={12} /> Left out ({simResult.excludedSegments.length})
                  </span>
                  {simResult.blockedBySecrets ? (
                    <span className="chip danger">
                      <AlertTriangle size={11} /> Blocked secrets: {simResult.redactedSecrets.join(", ")}
                    </span>
                  ) : null}
                  {simResult.excludedSegments.length > 0 ? (
                    simResult.excludedSegments.map((seg, i) => (
                      <div key={i} style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                        <span className="chip">{plain(seg.category)}</span> {seg.excerpt}
                      </div>
                    ))
                  ) : (
                    <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>No personal lines found.</span>
                  )}
                </div>
                <div className="item-row" style={{ flexDirection: "column", gap: 6 }}>
                  <span style={{ fontSize: 12, fontWeight: 600 }}>What would be sent</span>
                  <pre className="code-block" style={{ width: "100%", maxHeight: 180 }}>
                    {simResult.cleanText}
                  </pre>
                </div>
              </div>
            ) : null}
          </section>

          <section className="panel-card">
            <h2 className="panel-title">
              <Shield size={15} /> How to connect
            </h2>
            <ol style={{ margin: 0, paddingLeft: 18, display: "flex", flexDirection: "column", gap: 10, fontSize: 12.5, color: "var(--ink-secondary)" }}>
              <li>
                Ask for access to your company's Enterprise Brain.
              </li>
              <li>
                Press <strong>Sign in with browser</strong>, or get an access token there.
              </li>
              <li>
                With a token, paste it and press <strong>Connect Enterprise Brain</strong>. You only see the
                departments you belong to.
              </li>
            </ol>
            <div className="item-row" style={{ marginTop: "auto", flexDirection: "column", gap: 4 }}>
              <span style={{ fontSize: 12, fontWeight: 600 }}>Locked notes</span>
              <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                Locked notes are never searched, shown to AI apps or sent to a department.
              </span>
            </div>
          </section>
        </div>
      ) : null}

      {/* Rules for which department gets what, and the list waiting to be sent */}
      {enterprise?.connected ? (
        <div className="split" style={{ gridTemplateColumns: "1fr 1.2fr", alignItems: "stretch" }}>
          <section className="panel-card">
            <h2 className="panel-title">
              <Route size={15} /> Department rules
            </h2>
            <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
              A rule suggests which department a note or meeting is for. Nothing is sent by itself. Locked
              notes are left out.
            </p>

            <div style={{ display: "grid", gridTemplateColumns: "repeat(2, minmax(min(130px, 100%), 1fr))", gap: 8 }}>
              <input
                type="text"
                className="input"
                placeholder="Rule name, e.g. Project notes"
                aria-label="Rule name"
                value={ruleName}
                onChange={(e) => setRuleName(e.target.value)}
              />
              <select className="select" aria-label="Match on" value={matchField} onChange={(e) => setMatchField(e.target.value)}>
                <option value="tag">Tag is</option>
                <option value="folder">Folder name contains</option>
                <option value="source">Copied from</option>
                <option value="department">Department is</option>
                <option value="keyword">Text contains</option>
              </select>
              <input
                type="text"
                className="input"
                placeholder="What to match, e.g. project"
                aria-label="What to match"
                value={matchValue}
                onChange={(e) => setMatchValue(e.target.value)}
              />
              <select
                className="select"
                value={ruleTargetBrain}
                aria-label="Department for this rule"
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
                <Plus size={13} /> Add rule
              </button>
            </div>

            {rules.length > 0 ? (
              <ul className="item-list">
                {rules.map((r) => (
                  <li key={r.id} className="item-row">
                    <div>
                      <strong style={{ fontSize: 13 }}>{r.name}</strong>
                      <div style={{ fontSize: 11.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                        {plain(r.matchField)}: "{r.matchValue}" → {r.targetLabel}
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
                <ShieldCheck size={15} /> Ready to send ({suggestions.length})
              </h2>
              <div style={{ display: "flex", gap: 6 }}>
                <button
                  type="button"
                  className="btn sm"
                  disabled={batchBusy || suggestions.length === 0}
                  onClick={() => void runBatchPush(true)}
                >
                  1. Check items
                </button>
                <button
                  type="button"
                  className="btn pousse sm"
                  disabled={batchBusy || suggestions.length === 0 || !batchPreviewed}
                  onClick={() => void runBatchPush(false)}
                  title={
                    batchPreviewed
                      ? "Sends what you just checked to Enterprise Brain"
                      : "Check the items first"
                  }
                >
                  <Send size={12} /> {batchBusy ? "Sending…" : "2. Confirm and send"}
                </button>
              </div>
            </div>

            {suggestions.length === 0 ? (
              <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
                Nothing matches your rules yet. Add a rule, or tag a note with a department name.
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
                            setSelectedIds((prev) => ({ ...prev, [key]: e.target.checked }));
                          }}
                        />
                        <div>
                          <strong style={{ fontSize: 13 }}>{s.itemTitle}</strong>
                          <div style={{ fontSize: 11.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                            {plain(s.itemKind)} in {s.folder} → {s.targetLabel} · {s.matchedRule}
                          </div>
                        </div>
                      </label>
                    </li>
                  );
                })}
              </ul>
            )}

            {batchResults ? (
              <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                <strong style={{ fontSize: 12 }}>Last check</strong>
                {batchResults.map((b) => (
                  <div key={`${b.itemId}-${b.targetBrainId}`} className="item-row" style={{ fontSize: 12 }}>
                    <span>
                      {b.ok ? <CheckCircle2 size={13} style={{ verticalAlign: "-2px", marginRight: 4 }} /> : null}
                      {suggestions.find((s) => s.itemId === b.itemId)?.itemTitle ?? b.itemId} →{" "}
                      {enterprise.targets.find((t) => t.brainId === b.targetBrainId)?.label ?? b.targetBrainId}
                    </span>
                    <span className="chip pousse">
                      {b.ok
                        ? [
                            `${count(b.result?.firewall.excludedSegments.length ?? 0, "personal line")} left out`,
                            count(b.result?.structured.records.length ?? 0, "record"),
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

      {/* What was sent */}
      {enterprise?.connected && enterprise.recentPushes.length > 0 ? (
        <section className="panel-card">
          <h2 className="panel-title">Sent to departments ({enterprise.recentPushes.length})</h2>
          <ul className="item-list">
            {enterprise.recentPushes.map((p) => (
              <li key={p.id} className="item-row">
                <div>
                  <strong style={{ fontSize: 13 }}>{p.noteTitle}</strong>
                  <div style={{ fontSize: 11.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                    → {p.targetLabel} · {count(p.createdObjectsCount, "record")} ·{" "}
                    {count(p.excludedPrivateCount, "personal line")} left out
                  </div>
                </div>
                <span className="chip">{p.proposalId ? "Waiting for review" : "Published"}</span>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </div>
  );
}
