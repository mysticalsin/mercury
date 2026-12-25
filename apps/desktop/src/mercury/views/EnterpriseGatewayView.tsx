import {
  AlertTriangle,
  Building2,
  CheckCircle2,
  Cloud,
  Download,
  ExternalLink,
  Lock,
  LogOut,
  Plus,
  Route,
  Send,
  Shield,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import {
  client,
  type BatchPushOutcome,
  type DepartmentRoutingRule,
  type EnterpriseStatus,
  type LocalFirewallPreview,
  type RoutingSuggestion,
  type VaultOverview,
} from "../api/client";
import { canConnectCompany, connectCompany, hasDepartmentServer } from "../department";
import { count, plain } from "../words";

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
