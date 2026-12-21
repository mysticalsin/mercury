import {
  BellRing,
  CheckCircle2,
  Clock,
  RefreshCw,
  RotateCcw,
  Settings,
  Sparkles,
  X,
} from "lucide-react";
import { useEffect, useState } from "react";
import type { ProactiveAlert, ProactiveAlertsPayload } from "../api/client";
import { AppBrandTile } from "./BrandIcons";

interface ProactiveAlertsDrawerProps {
  open: boolean;
  payload: ProactiveAlertsPayload | null;
  busyId: string | null;
  onClose: () => void;
  onExecute: (alert: ProactiveAlert) => void;
  onSnooze: (alert: ProactiveAlert, minutes?: number) => void;
  onDismiss: (alert: ProactiveAlert) => void;
  onRestore: () => void;
  onRefresh: () => void;
  onOpenAlertSettings: () => void;
}

type FilterMode = "all" | "critical" | "attention" | "info";

export function ProactiveAlertsDrawer({
  open,
  payload,
  busyId,
  onClose,
  onExecute,
  onSnooze,
  onDismiss,
  onRestore,
  onRefresh,
  onOpenAlertSettings,
}: ProactiveAlertsDrawerProps) {
  const [filter, setFilter] = useState<FilterMode>("all");

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const alerts = payload?.alerts ?? [];
  const filtered =
    filter === "all" ? alerts : alerts.filter((a) => a.severity === filter);

  return (
    <div
      className="alerts-backdrop"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <aside
        className="alerts-drawer"
        role="dialog"
        aria-modal="true"
        aria-label="Mercury Proactive Alerts Center"
        data-testid="lb-alerts-drawer"
      >
        <header className="alerts-drawer-head">
          <div style={{ display: "flex", alignItems: "center", gap: 9 }}>
            <span className="alerts-icon-ring">
              <BellRing size={15} />
            </span>
            <div>
              <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 16, fontWeight: 600 }}>
                Proactive Alerts
              </h2>
              <div style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>
                {payload
                  ? `${payload.unreadCount} live signal${payload.unreadCount === 1 ? "" : "s"} · pure-Rust local scan`
                  : "Scanning local brain…"}
              </div>
            </div>
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 4 }}>
            <button
              type="button"
              className="btn ghost sm icon-only"
              onClick={onRefresh}
              title="Re-scan proactive alerts now"
              aria-label="Refresh proactive alerts"
            >
              <RefreshCw size={14} />
            </button>
            <button
              type="button"
              className="btn ghost sm icon-only"
              onClick={onClose}
              aria-label="Close proactive alerts"
            >
              <X size={15} />
            </button>
          </div>
        </header>

        <div className="alerts-filter-bar">
          {(
            [
              ["all", `All (${alerts.length})`],
              ["critical", `Critical (${payload?.criticalCount ?? 0})`],
              ["attention", `Attention (${payload?.attentionCount ?? 0})`],
              ["info", "Proactive"],
            ] as [FilterMode, string][]
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              className={`chip clickable ${filter === id ? "pousse" : ""}`}
              onClick={() => setFilter(id)}
            >
              {label}
            </button>
          ))}
        </div>

        <div className="alerts-list">
          {filtered.length === 0 ? (
            <div className="alerts-empty">
              <CheckCircle2 size={24} style={{ color: "var(--pousse)" }} />
              <strong>All clear</strong>
              <span>
                No {filter === "all" ? "active" : filter} proactive alerts right now. Mercury is
                monitoring your tasks, meetings, ontology, and connectors locally.
              </span>
            </div>
          ) : (
            filtered.map((alert) => {
              const isBusy = busyId === alert.id;
              return (
                <article
                  key={alert.id}
                  className={`alert-card severity-${alert.severity}`}
                  data-testid={`lb-alert-card-${alert.category}`}
                >
                  <div className="alert-card-top">
                    <AppBrandTile id={alert.sourceApp} size={34} />
                    <div style={{ flex: 1, minWidth: 0 }}>
                      <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap", marginBottom: 3 }}>
                        <span
                          className={`chip ${
                            alert.severity === "critical"
                              ? "danger"
                              : alert.severity === "attention"
                                ? "eclaircie"
                                : "pousse"
                          }`}
                          style={{ fontSize: 10, padding: "1px 7px" }}
                        >
                          {alert.severity === "critical"
                            ? "Critical"
                            : alert.severity === "attention"
                              ? "Attention"
                              : "Proactive"}
                        </span>
                        <span style={{ fontSize: 10.5, fontFamily: "var(--font-mono)", color: "var(--ink-muted)" }}>
                          {alert.category.replace("_", " ")}
                        </span>
                      </div>
                      <strong style={{ fontSize: 13.5, lineHeight: 1.3, display: "block" }}>
                        {alert.title}
                      </strong>
                    </div>
                    <button
                      type="button"
                      className="btn ghost sm icon-only"
                      disabled={isBusy}
                      onClick={() => onDismiss(alert)}
                      title="Dismiss alert"
                      aria-label={`Dismiss ${alert.title}`}
                    >
                      <X size={13} />
                    </button>
                  </div>

                  <p style={{ margin: 0, fontSize: 12, color: "var(--ink-secondary)", lineHeight: 1.45 }}>
                    {alert.detail}
                  </p>

                  <div className="alert-card-actions">
                    <button
                      type="button"
                      className="btn pousse sm"
                      disabled={isBusy}
                      onClick={() => onExecute(alert)}
                    >
                      <Sparkles size={12} /> {isBusy ? "Running…" : alert.actionLabel}
                    </button>
                    <button
                      type="button"
                      className="btn ghost sm"
                      disabled={isBusy}
                      onClick={() => onSnooze(alert, 240)}
                      title="Snooze for 4 hours"
                    >
                      <Clock size={12} /> Snooze 4h
                    </button>
                  </div>
                </article>
              );
            })
          )}
        </div>

        <footer className="alerts-drawer-foot">
          <button type="button" className="btn ghost sm" onClick={onOpenAlertSettings}>
            <Settings size={13} /> Configure Alert Rules
          </button>
          {(payload?.dismissedCount ?? 0) + (payload?.snoozedCount ?? 0) > 0 ? (
            <button type="button" className="btn ghost sm" onClick={onRestore}>
              <RotateCcw size={12} /> Restore ({(payload?.dismissedCount ?? 0) + (payload?.snoozedCount ?? 0)})
            </button>
          ) : null}
        </footer>
      </aside>
    </div>
  );
}
