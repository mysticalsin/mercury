import {
  Building2,
  CheckCircle2,
  Cloud,
  Download,
  LogOut,
  Plus,
  Route,
  Send,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { useEffect, useState } from "react";
import {
  client,
  type BatchPushOutcome,
  type DepartmentRoutingRule,
  type EnterpriseStatus,
  type RoutingSuggestion,
  type VaultOverview,
} from "../api/client";

interface EnterpriseGatewayViewProps {
  overview: VaultOverview;
  enterprise: EnterpriseStatus | null;
  onEnterpriseChange: (next: EnterpriseStatus | null) => void;
  onRefresh: () => void;
  say: (msg: string) => void;
}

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
  const [batchResults, setBatchResults] = useState<BatchPushOutcome[] | null>(null);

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

      if (ent.connected) {
        void client
          .enterpriseOntologies()
          .then((res) => setOntologies(res.brains ?? []))
          .catch(() => setOntologies([]));
      } else {
        setOntologies([]);
      }
    } catch {
      // keep existing state
    }
  };

  useEffect(() => {
    void loadGateway();
  }, []);

  const signIn = async () => {
    if (!entUrl.trim() || !entToken.trim()) return;
    setEntBusy(true);
    try {
      const res = await client.enterpriseConnect(entUrl.trim(), entToken.trim());
      onEnterpriseChange(res);
      setEntToken("");
      if (res.targets[0]) setRuleTargetBrain(res.targets[0].brainId);
      say(`Connected to Rain Enterprise as ${res.email} (${res.targets.length} authorized department brain(s)).`);
      await loadGateway();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Rain Enterprise sign-in failed.");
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
      say("Signed out of Rain Enterprise Cloud. Everything remains local on your Mac.");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Sign out failed.");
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
      say(`Added department routing rule for ${target?.label ?? ruleTargetBrain}.`);
      await loadGateway();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not add routing rule.");
    }
  };

  const deleteRule = async (id: string) => {
    try {
      await client.deleteGatewayRule(id);
      say("Removed routing rule.");
      await loadGateway();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not delete rule.");
    }
  };

  const pullDepartmentSkills = async () => {
    setPullingSkills(true);
    try {
      const res = await client.enterprisePullSkills();
      say(
        `Synced ${res.report.pulledCount} authorized department skill(s) into local Skills/ (${res.report.departments.join(", ") || "Enterprise"}).`,
      );
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not pull Enterprise skills.");
    } finally {
      setPullingSkills(false);
    }
  };

  const runBatchPush = async (dryRun: boolean) => {
    const chosen = suggestions.filter((s) => selectedIds[`${s.itemKind}:${s.itemId}`]);
    if (chosen.length === 0) {
      say("Select at least one queued note or meeting to push.");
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
      say(
        dryRun
          ? `Privacy Firewall preview complete for ${okCount}/${res.outcomes.length} item(s).`
          : `Pushed ${okCount}/${res.outcomes.length} item(s) through the Privacy Firewall into Department Brains.`,
      );
      if (!dryRun) {
        setSelectedIds({});
        await loadGateway();
      }
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Batch push failed.");
    } finally {
      setBatchBusy(false);
    }
  };

  const syncedEnterpriseSkills = overview.skills.filter((s) => s.status === "enterprise-synced");

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16 }} data-testid="lb-gateway-view">
      <section className="rain-hero">
        <div className="rain-hero-inner">
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-end", flexWrap: "wrap", gap: 12 }}>
            <div>
              <h1>Enterprise Department Brain Gateway</h1>
              <p className="rain-hero-sub">
                Bridge each employee's private Mac Mind to their strictly authorized company
                Department Brains via the Privacy Firewall, routing rules, structured Ontology
                extraction, and bidirectional Rainmaker Skills sync.
              </p>
            </div>
            {enterprise?.connected ? (
              <button
                type="button"
                className="btn pousse"
                disabled={pullingSkills}
                onClick={() => void pullDepartmentSkills()}
                data-testid="lb-pull-skills-btn"
              >
                <Download size={14} />{" "}
                {pullingSkills ? "Pulling Skills..." : `Pull Department Skills (${syncedEnterpriseSkills.length} local)`}
              </button>
            ) : null}
          </div>
        </div>
      </section>

      {/* Sign-In / Connected Principal Card */}
      <section className="panel-card" data-testid="lb-enterprise-cloud-card">
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <Cloud size={17} />
            <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 16 }}>
              Rain Enterprise Cloud Bridge
            </h2>
          </div>
          <span className={`chip ${enterprise?.connected ? "pousse" : ""}`}>
            {enterprise?.connected ? `Signed in · ${enterprise.email}` : "Local Only"}
          </span>
        </div>

        {enterprise?.connected ? (
          <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 8, fontSize: 12.5 }}>
              <span style={{ color: "var(--ink-muted)" }}>
                Cloudflare Edge Bridge: <code>{enterprise.serverUrl}</code> · Token:{" "}
                <code>{enterprise.tokenHint}</code>
              </span>
              <button type="button" className="btn ghost sm" disabled={entBusy} onClick={() => void signOut()}>
                <LogOut size={13} /> Sign Out
              </button>
            </div>

            {/* Department Brain Isolation Matrix */}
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
          <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
            <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
              Sign in with your scoped Personal Access Token from{" "}
              <strong>Rain Enterprise -&gt; My Mind -&gt; Connect Mac App</strong>. You will ONLY see
              and push into departments you are authorized for.
            </p>
            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr auto", gap: 8 }}>
              <input
                type="url"
                className="input"
                aria-label="Rain Enterprise Server URL"
                placeholder="https://secondary-mcp-dev.tony-walteur.workers.dev/bridge"
                value={entUrl}
                onChange={(e) => setEntUrl(e.target.value)}
              />
              <input
                type="password"
                className="input"
                aria-label="Rain Personal Access Token"
                placeholder="sec_pat_..."
                value={entToken}
                onChange={(e) => setEntToken(e.target.value)}
              />
              <button
                type="button"
                className="btn pousse sm"
                disabled={entBusy || !entUrl.trim() || !entToken.trim()}
                onClick={() => void signIn()}
                data-testid="lb-enterprise-signin-btn"
              >
                {entBusy ? "Signing in..." : "Sign In"}
              </button>
            </div>
          </div>
        )}
      </section>

      {/* Department Routing Rules + Batch Privacy-Firewalled Queue */}
      {enterprise?.connected ? (
        <div style={{ display: "grid", gridTemplateColumns: "1fr 1.2fr", gap: 14 }}>
          <section className="panel-card">
            <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
              <Route size={16} />
              <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 16 }}>
                Department Routing Rules
              </h2>
            </div>
            <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
              Automatically match local folders, tags, or Apple connectors to your authorized
              Department Brains. Locked notes are always excluded.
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
                        {r.matchField} = "{r.matchValue}" -&gt; {r.targetLabel}
                      </div>
                    </div>
                    <button type="button" className="btn ghost sm" onClick={() => void deleteRule(r.id)}>
                      <Trash2 size={13} />
                    </button>
                  </li>
                ))}
              </ul>
            ) : null}
          </section>

          <section className="panel-card">
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
              <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
                <ShieldCheck size={16} />
                <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 16 }}>
                  Matched Gateway Queue ({suggestions.length})
                </h2>
              </div>
              <div style={{ display: "flex", gap: 6 }}>
                <button
                  type="button"
                  className="btn sm"
                  disabled={batchBusy || suggestions.length === 0}
                  onClick={() => void runBatchPush(true)}
                >
                  Preview Firewall
                </button>
                <button
                  type="button"
                  className="btn pousse sm"
                  disabled={batchBusy || suggestions.length === 0}
                  onClick={() => void runBatchPush(false)}
                >
                  <Send size={12} /> {batchBusy ? "Pushing..." : "Batch Push Selected"}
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
                          onChange={(e) =>
                            setSelectedIds((prev) => ({ ...prev, [key]: e.target.checked }))
                          }
                        />
                        <div>
                          <strong style={{ fontSize: 13 }}>{s.itemTitle}</strong>
                          <div style={{ fontSize: 11.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                            {s.itemKind} ({s.folder}) -&gt; {s.targetLabel} · {s.matchedRule}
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
                <strong style={{ fontSize: 12 }}>Last Batch Firewall Report</strong>
                {batchResults.map((b) => (
                  <div key={`${b.itemId}-${b.targetBrainId}`} className="item-row" style={{ fontSize: 12 }}>
                    <span>
                      {b.ok ? <CheckCircle2 size={13} style={{ verticalAlign: "-2px", marginRight: 4 }} /> : null}
                      {b.itemId} -&gt; {b.targetBrainId}
                    </span>
                    <span className="chip pousse">
                      {b.ok
                        ? `${b.result?.firewall.excludedSegments.length ?? 0} private stripped · ${b.result?.structured.records.length ?? 0} objects`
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
          <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 16 }}>
            Enterprise Push Receipts ({enterprise.recentPushes.length})
          </h2>
          <ul className="item-list">
            {enterprise.recentPushes.map((p) => (
              <li key={p.id} className="item-row">
                <div>
                  <strong style={{ fontSize: 13 }}>{p.noteTitle}</strong>
                  <div style={{ fontSize: 11.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                    -&gt; {p.targetLabel} ({p.route}) · {p.createdObjectsCount} ontology objects ·{" "}
                    {p.excludedPrivateCount} private stripped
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
