import { CheckCircle2, Clock, RefreshCw, RotateCcw, X } from "lucide-react";
import { useState } from "react";
import {
  type AlertPreferences,
  client,
  type ProactiveAlert,
  type ProactiveAlertsPayload,
} from "../api/client";
import { AppBrandTile } from "../components/BrandIcons";

interface AlertsViewProps {
  payload: ProactiveAlertsPayload | null;
  busyId: string | null;
  onExecute: (alert: ProactiveAlert) => void;
  onSnooze: (alert: ProactiveAlert) => void;
  onDismiss: (alert: ProactiveAlert) => void;
  onChange: (payload: ProactiveAlertsPayload) => void;
  say: (message: string) => void;
}

type Filter = "all" | ProactiveAlert["severity"];

const mayNotify = () => typeof Notification !== "undefined" && Notification.permission === "granted";
async function askToNotify() {
  if (typeof Notification !== "undefined" && Notification.permission === "default") await Notification.requestPermission();
  return mayNotify();
}

const severities: Record<string, [string, string]> = {
  critical: ["Critical", "danger"],
  attention: ["Attention", "eclaircie"],
  info: ["Suggestion", ""],
};

const preferences: [keyof AlertPreferences, string, string][] = [
  ["enabled", "Alerts", "Check your tasks, meetings, notes and connections for things that need you."],
  ["overdueTaskAlerts", "Tasks", "Due today, overdue or urgent."],
  ["meetingPrepAlerts", "Meetings", "Open risks and follow-ups."],
  ["ontologyDriftAlerts", "Risks", "Open risks from meetings about names that come up often."],
  ["securityAlerts", "Security", "A note that holds a password or key, or text written to give an AI orders."],
  ["connectorNudges", "Connections", "An account that failed to sync or is not connected."],
  ["knowledgeBridgeAlerts", "Links between notes", "A note that mentions another one without linking to it."],
  ["desktopNotifications", "Desktop notifications", "Also show each new critical alert as a notification."],
];

export function AlertsView({
  payload,
  busyId,
  onExecute,
  onSnooze,
  onDismiss,
  onChange,
  say,
}: AlertsViewProps) {
  const [filter, setFilter] = useState<Filter>("all");
  const [saving, setSaving] = useState(false);
  if (!payload) return <p className="mind-note">Alerts are not available. Make sure Mercury is running, then open this page again.</p>;

  const { alerts, preferences: chosen } = payload;
  const shown = alerts.filter((alert) => filter === "all" || alert.severity === filter);
  const hidden = payload.dismissedCount + payload.snoozedCount;
  const filters: [Filter, string][] = [
    ["all", `All ${alerts.length}`],
    ["critical", `Critical ${payload.criticalCount}`],
    ["attention", `Attention ${payload.attentionCount}`],
    ["info", "Suggestions"],
  ];

  const change = async (work: () => Promise<ProactiveAlertsPayload>, done: string) => {
    setSaving(true);
    try {
      onChange(await work());
      say(done);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Couldn’t change the alerts.");
    } finally {
      setSaving(false);
    }
  };
  // The setting alone shows nothing. The system has to allow notifications too.
  const on = (key: keyof AlertPreferences) => chosen[key] && (key !== "desktopNotifications" || mayNotify());
  const toggle = async (key: keyof AlertPreferences) => {
    const next = { ...chosen, [key]: !on(key) };
    if (key === "desktopNotifications" && next.desktopNotifications && !(await askToNotify())) {
      say("Allow notifications for Mercury in your system settings first.");
      return;
    }
    await change(async () => {
      const saved = await client.saveAlertPreferences(next);
      return saved.alerts ?? { ...payload, preferences: saved.preferences };
    }, "Alert settings saved");
  };

  return (
    <div className="lb-page" data-testid="lb-alerts-view">
      <div className="panel-head">
        <div className="alerts-filter-bar" role="group" aria-label="Show">
          {filters.map(([id, label]) => (
            <button
              key={id}
              type="button"
              aria-pressed={filter === id}
              className={`chip clickable ${filter === id ? "pousse" : ""}`}
              onClick={() => setFilter(id)}
            >
              {label}
            </button>
          ))}
        </div>
        <div style={{ display: "flex", gap: 6 }}>
          {hidden ? (
            <button
              type="button"
              className="btn sm"
              disabled={saving}
              onClick={() =>
                void change(async () => (await client.restoreAlerts()).alerts, "Hidden alerts are back")
              }
            >
              <RotateCcw size={12} /> Restore {hidden} hidden
            </button>
          ) : null}
          <button
            type="button"
            className="btn sm"
            disabled={saving}
            onClick={() => void change(client.alerts, "Alerts checked")}
          >
            <RefreshCw size={13} /> Check now
          </button>
        </div>
      </div>

      {shown.length ? (
        shown.map((alert) => {
          const [label, tone] = severities[alert.severity] ?? severities.info;
          const busy = busyId === alert.id;
          return (
            <article
              key={alert.id}
              className={`alert-card severity-${alert.severity}`}
              data-testid={`lb-alert-card-${alert.category}`}
            >
              <div className="alert-card-top">
                <AppBrandTile id={alert.sourceApp} size={34} />
                <div style={{ flex: 1, minWidth: 0 }}>
                  <span className={`chip ${tone}`}>{label}</span>
                  <h2 style={{ fontSize: 14, margin: "4px 0 0" }}>{alert.title}</h2>
                </div>
                <button
                  type="button"
                  className="btn ghost sm icon-only"
                  disabled={busy}
                  onClick={() => onDismiss(alert)}
                  aria-label={`Dismiss ${alert.title}`}
                >
                  <X size={13} />
                </button>
              </div>
              <p style={{ margin: 0, color: "var(--ink-secondary)" }}>{alert.detail}</p>
              <div className="alert-card-actions">
                <button
                  type="button"
                  className="btn primary sm"
                  disabled={busy}
                  onClick={() => onExecute(alert)}
                >
                  {alert.actionLabel}
                </button>
                {alert.category === "task_due" ? (
                  <button type="button" className="btn sm" disabled={busy} onClick={() => onExecute({ ...alert, actionKind: "open_task" })}>
                    Open task
                  </button>
                ) : null}
                <button type="button" className="btn ghost sm" disabled={busy} onClick={() => onSnooze(alert)}>
                  <Clock size={12} /> Snooze for 4 hours
                </button>
              </div>
            </article>
          );
        })
      ) : (
        <div className="alerts-empty">
          <CheckCircle2 size={24} />
          <strong>Nothing needs you</strong>
        </div>
      )}

      <section className="panel-card" data-testid="lb-alert-preferences">
        <h2 className="panel-title">What to watch</h2>
        {preferences.map(([key, label, detail]) => (
          <label key={key} className="item-row">
            <span>
              <strong>{label}</strong>
              <span style={{ display: "block", color: "var(--ink-muted)" }}>{detail}</span>
            </span>
            <input
              type="checkbox"
              role="switch"
              checked={on(key)}
              disabled={saving || (key !== "enabled" && !chosen.enabled)}
              onChange={() => void toggle(key)}
            />
          </label>
        ))}
      </section>
    </div>
  );
}
