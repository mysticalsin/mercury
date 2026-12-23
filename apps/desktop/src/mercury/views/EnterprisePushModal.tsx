import { AlertTriangle, CheckCircle2, Lock, Send, ShieldCheck, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  client,
  type EnterprisePushResult,
  type EnterpriseStatus,
} from "../api/client";
import { Modal } from "../components/Modal";
import { count, plain } from "../words";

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

  const wanted = useRef("");
  const runPreview = useCallback(
    async (brainId: string) => {
      if (!brainId) return;
      wanted.current = brainId;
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
        // A slow answer for another department must not stand in for this one.
        if (wanted.current !== brainId) return;
        setPreview(res);
        setAcknowledged(false);
      } catch (ex) {
        if (wanted.current !== brainId) return;
        setPreview(null);
        setErr(ex instanceof Error ? ex.message : "Could not check what would be sent.");
      } finally {
        if (wanted.current === brainId) setBusy(false);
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
        `Sent "${noteTitle}" to ${res.targetLabel}. ${res.willQueueForReview ? "It waits for review." : "It is published."}`,
      );
      onPushed();
    } catch (ex) {
      setErr(ex instanceof Error ? ex.message : "Could not send it.");
    } finally {
      setBusy(false);
    }
  };

  const active = committed ?? preview;
  const blocked = Boolean(active?.firewall.blockedBySecrets);
  const needsAck = (active?.firewall.sensitivityFlags.length ?? 0) > 0 && !acknowledged;

  return (
    <Modal
      label="Send to a department"
      width={720}
      testId="lb-enterprise-push-modal"
      onClose={onClose}
    >
      <div className="panel-head">
        <h2 className="panel-title" style={{ fontSize: 17 }}>
          Check before sending
        </h2>
        <button type="button" className="btn ghost sm icon-only" aria-label="Close" onClick={onClose}>
          <X size={15} />
        </button>
      </div>

      {committed ? (
        <div style={{ display: "flex", flexDirection: "column", gap: 10 }} data-testid="lb-enterprise-push-done">
          <div className="item-row" style={{ background: "rgba(199, 223, 78, 0.16)" }}>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <CheckCircle2 size={16} />
              <strong>
                Sent to {committed.targetLabel} (
                {committed.willQueueForReview ? "Waiting for review" : "Published"})
              </strong>
            </div>
            <span className="chip pousse">{count(committed.createdObjects.length, "record")}</span>
          </div>
          <p style={{ margin: 0, fontSize: 13, color: "var(--ink-muted)" }}>
            {count(committed.firewall.excludedSegments.length, "personal line")} stayed on this computer.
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
              Department:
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
                  {t.label} ({t.canDirectPublish ? "publishes directly" : "reviewed first"})
                </option>
              ))}
            </select>
          </div>

          {active ? (
            <div style={{ display: "flex", flexDirection: "column", gap: 10 }} data-testid="lb-firewall-preview">
              <div className="item-row">
                <span style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 13 }}>
                  <ShieldCheck size={15} />
                  <strong>After you send:</strong>{" "}
                  {active.willQueueForReview ? "waits for review" : "published directly"}
                </span>
                <span className="chip">
                  {count(active.firewall.excludedSegments.length, "personal line")} left out ·{" "}
                  {count(active.structured.records.length, "record")}
                </span>
              </div>

              {active.firewall.redactedSecrets.length > 0 ? (
                <div className="item-row" style={{ borderColor: "#D4644A", color: "#9C341F" }}>
                  <AlertTriangle size={14} /> Blocked secrets:{" "}
                  {active.firewall.redactedSecrets.join(", ")}
                </div>
              ) : null}

              <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(min(200px, 100%), 1fr))", gap: 10 }}>
                <div className="panel-card" style={{ padding: 12, gap: 6 }}>
                  <strong style={{ fontSize: 12, display: "inline-flex", alignItems: "center", gap: 5 }}>
                    <Lock size={12} /> Stays on this computer ({active.firewall.excludedSegments.length})
                  </strong>
                  {active.firewall.excludedSegments.length ? (
                    active.firewall.excludedSegments.map((s, idx) => (
                      <div key={idx} style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                        <span className="chip">{plain(s.category)}</span> {s.excerpt}
                      </div>
                    ))
                  ) : (
                    <div style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                      No personal lines found.
                    </div>
                  )}
                </div>

                <div className="panel-card" style={{ padding: 12, gap: 6 }}>
                  <strong style={{ fontSize: 12 }}>What {active.targetLabel} will get</strong>
                  <pre className="code-block" style={{ maxHeight: 140, margin: 0 }}>
                    {active.firewall.cleanText}
                  </pre>
                </div>
              </div>

              {active.structured.records.length > 0 ? (
                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  {active.structured.records.map((r, i) => (
                    <span key={i} className="chip pousse">
                      {plain(r.typeId)}: {r.title}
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
                    I read the preview and its {count(active.firewall.sensitivityFlags.length, "warning")}. Send to{" "}
                    {active.targetLabel}.
                  </span>
                </label>
              ) : null}
            </div>
          ) : err ? null : (
            <div style={{ fontSize: 13, color: "var(--ink-muted)" }}>
              Checking what would be sent…
            </div>
          )}

          {err ? (
            <div style={{ color: "#9C341F", fontSize: 12.5 }} role="alert">
              {err}
            </div>
          ) : null}

          <div style={{ display: "flex", justifyContent: "flex-end", gap: 8, flexWrap: "wrap" }}>
            <button type="button" className="btn ghost sm" onClick={onClose}>
              Keep it here
            </button>
            <button
              type="button"
              className="btn pousse sm"
              disabled={busy || !active || blocked || needsAck}
              onClick={() => void commit()}
              data-testid="lb-enterprise-confirm-btn"
            >
              <Send size={13} />{" "}
              {busy
                ? "Sending…"
                : `Confirm and send to ${active?.targetLabel ?? "Enterprise Brain"}`}
            </button>
          </div>
        </>
      )}
    </Modal>
  );
}
