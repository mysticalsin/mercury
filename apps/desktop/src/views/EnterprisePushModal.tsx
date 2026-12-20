import { AlertTriangle, CheckCircle2, Lock, Send, ShieldCheck, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import {
  client,
  type EnterprisePushResult,
  type EnterpriseStatus,
} from "../api/client";

export function EnterprisePushModal({
  noteId,
  noteTitle,
  noteBody,
  enterprise,
  onClose,
  onPushed,
  say,
}: {
  noteId?: string;
  noteTitle: string;
  noteBody: string;
  enterprise: EnterpriseStatus;
  onClose: () => void;
  onPushed: () => void;
  say: (msg: string) => void;
}) {
  const [targetBrainId, setTargetBrainId] = useState(enterprise.targets[0]?.brainId ?? "");
  const [preview, setPreview] = useState<EnterprisePushResult | null>(null);
  const [committed, setCommitted] = useState<EnterprisePushResult | null>(null);
  const [acknowledged, setAcknowledged] = useState(false);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  const runPreview = useCallback(
    async (brainId: string) => {
      if (!brainId) return;
      setBusy(true);
      setErr(null);
      try {
        const res = await client.enterprisePush({
          noteId,
          title: noteTitle,
          content: noteBody,
          targetBrainId: brainId,
          dryRun: true,
        });
        setPreview(res);
        setAcknowledged(false);
      } catch (ex) {
        setErr(ex instanceof Error ? ex.message : "Privacy Firewall preview failed.");
      } finally {
        setBusy(false);
      }
    },
    [noteBody, noteId, noteTitle],
  );

  useEffect(() => {
    if (targetBrainId) {
      void runPreview(targetBrainId);
    }
  }, [targetBrainId, runPreview]);

  const commit = async () => {
    if (!targetBrainId) return;
    setBusy(true);
    setErr(null);
    try {
      const res = await client.enterprisePush({
        noteId,
        title: noteTitle,
        content: noteBody,
        targetBrainId,
        dryRun: false,
        acknowledgedFlags: acknowledged,
      });
      setCommitted(res);
      say(
        `Pushed "${noteTitle}" to ${res.targetLabel} (${res.willQueueForReview ? "Waiting review queue" : "Published"} + ${res.createdObjects.length} objects).`,
      );
      onPushed();
    } catch (ex) {
      setErr(ex instanceof Error ? ex.message : "Push to Enterprise failed.");
    } finally {
      setBusy(false);
    }
  };

  const active = committed ?? preview;
  const blocked = Boolean(active?.firewall.blockedBySecrets);
  const needsAck = (active?.firewall.sensitivityFlags.length ?? 0) > 0 && !acknowledged;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Push local note to Rain Enterprise"
      data-testid="lb-enterprise-push-modal"
      style={{
        position: "fixed",
        inset: 0,
        background: "rgba(22, 35, 42, 0.55)",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        padding: 20,
        zIndex: 100,
      }}
    >
      <div
        className="panel-card"
        style={{ width: "min(720px, 100%)", maxHeight: "88vh", overflowY: "auto", gap: 14 }}
      >
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
          <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 18 }}>
            Push to Rain Enterprise
          </h2>
          <button type="button" className="btn ghost sm" aria-label="Close" onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        {committed ? (
          <div style={{ display: "flex", flexDirection: "column", gap: 10 }} data-testid="lb-enterprise-push-done">
            <div className="item-row" style={{ background: "rgba(199, 223, 78, 0.16)" }}>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <CheckCircle2 size={16} />
                <strong>
                  Pushed to {committed.targetLabel} (
                  {committed.willQueueForReview ? "Queued in Waiting" : "Published"})
                </strong>
              </div>
              <span className="chip pousse">{committed.createdObjects.length} objects</span>
            </div>
            <p style={{ margin: 0, fontSize: 13, color: "var(--ink-muted)" }}>
              {committed.firewall.excludedSegments.length} private passage(s) stayed strictly local on
              your machine.
            </p>
            <div style={{ display: "flex", justifyContent: "flex-end" }}>
              <button type="button" className="btn primary sm" onClick={onClose}>
                Done
              </button>
            </div>
          </div>
        ) : (
          <>
            <div style={{ display: "flex", gap: 10, alignItems: "center", flexWrap: "wrap" }}>
              <label htmlFor="lb-ent-target" style={{ fontSize: 12.5, color: "var(--ink-muted)" }}>
                Enterprise Department Brain:
              </label>
              <select
                id="lb-ent-target"
                className="select"
                style={{ flex: 1, minWidth: 200 }}
                value={targetBrainId}
                onChange={(e) => setTargetBrainId(e.target.value)}
              >
                {enterprise.targets.map((t) => (
                  <option key={t.brainId} value={t.brainId}>
                    {t.label} ({t.canDirectPublish ? "Direct" : "Review Queue"})
                  </option>
                ))}
              </select>
            </div>

            {active ? (
              <div style={{ display: "flex", flexDirection: "column", gap: 10 }} data-testid="lb-firewall-preview">
                <div className="item-row">
                  <span style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 13 }}>
                    <ShieldCheck size={15} />
                    <strong>Routing:</strong>{" "}
                    {active.willQueueForReview ? "Waiting review queue" : "Direct publish"}
                  </span>
                  <span className="chip">
                    {active.firewall.excludedSegments.length} private stripped ·{" "}
                    {active.structured.records.length} ontology objects
                  </span>
                </div>

                {active.firewall.redactedSecrets.length > 0 ? (
                  <div className="item-row" style={{ borderColor: "#D4644A", color: "#9C341F" }}>
                    <AlertTriangle size={14} /> Blocked secrets:{" "}
                    {active.firewall.redactedSecrets.join(", ")}
                  </div>
                ) : null}

                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}>
                  <div className="panel-card" style={{ padding: 12, gap: 6 }}>
                    <strong style={{ fontSize: 12, display: "inline-flex", alignItems: "center", gap: 5 }}>
                      <Lock size={12} /> Stays Local ({active.firewall.excludedSegments.length})
                    </strong>
                    {active.firewall.excludedSegments.length ? (
                      active.firewall.excludedSegments.map((s, idx) => (
                        <div key={idx} style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                          <span className="chip">{s.category}</span> {s.excerpt}
                        </div>
                      ))
                    ) : (
                      <div style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                        No private passages detected.
                      </div>
                    )}
                  </div>

                  <div className="panel-card" style={{ padding: 12, gap: 6 }}>
                    <strong style={{ fontSize: 12 }}>Clean Payload -&gt; {active.targetLabel}</strong>
                    <pre className="code-block" style={{ maxHeight: 140, margin: 0 }}>
                      {active.firewall.cleanText}
                    </pre>
                  </div>
                </div>

                {active.structured.records.length > 0 ? (
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                    {active.structured.records.map((r, i) => (
                      <span key={i} className="chip pousse">
                        {r.typeId}: {r.title}
                      </span>
                    ))}
                  </div>
                ) : null}

                {active.firewall.sensitivityFlags.length > 0 ? (
                  <label style={{ display: "flex", gap: 8, fontSize: 12.5 }}>
                    <input
                      type="checkbox"
                      checked={acknowledged}
                      onChange={(e) => setAcknowledged(e.target.checked)}
                    />
                    <span>
                      I reviewed the Privacy Firewall preview ({active.firewall.sensitivityFlags.length}{" "}
                      sensitivity notice(s)) and approve pushing to {active.targetLabel}.
                    </span>
                  </label>
                ) : null}
              </div>
            ) : (
              <div style={{ fontSize: 13, color: "var(--ink-muted)" }}>
                Running Privacy Firewall preview against {enterprise.serverUrl}...
              </div>
            )}

            {err ? (
              <div style={{ color: "#9C341F", fontSize: 12.5 }} role="alert">
                {err}
              </div>
            ) : null}

            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              <button type="button" className="btn ghost sm" onClick={onClose}>
                Cancel
              </button>
              <button
                type="button"
                className="btn pousse sm"
                disabled={busy || !active || blocked || needsAck}
                onClick={() => void commit()}
                data-testid="lb-enterprise-confirm-btn"
              >
                <Send size={13} /> {busy ? "Pushing..." : `Push to ${active?.targetLabel ?? "Enterprise"}`}
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
