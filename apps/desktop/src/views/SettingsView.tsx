import {
  Bell,
  BellRing,
  CheckCircle2,
  Cpu,
  Download,
  FolderOpen,
  KeyRound,
  Lock,
  Moon,
  Palette,
  Plug,
  RefreshCw,
  Rocket,
  Shield,
  ShieldCheck,
  Sliders,
  Sparkles,
  Sun,
  Upload,
} from "lucide-react";
import { type ChangeEvent, useEffect, useState } from "react";
import {
  type AlertPreferences,
  apiUrl,
  client,
  type ConnectStatus,
  type EnterpriseStatus,
  type OAuthAppsSummary,
  type PrivacySettings,
  type ProactiveAlertsPayload,
  type VaultOverview,
} from "../api/client";
import { AppBrandTile } from "../components/BrandIcons";
import { ConnectionsView } from "./ConnectionsView";

export type SettingsSection =
  | "general"
  | "connections"
  | "alerts"
  | "models"
  | "privacy"
  | "appearance"
  | "oauth";

export type BrainMotionMode = "balanced" | "high" | "reduced";

const DEFAULT_ALERT_PREFS: AlertPreferences = {
  enabled: true,
  desktopNotifications: true,
  overdueTaskAlerts: true,
  meetingPrepAlerts: true,
  ontologyDriftAlerts: true,
  connectorNudges: true,
  securityAlerts: true,
  knowledgeBridgeAlerts: true,
  quietHoursEnabled: false,
};

interface SettingsViewProps {
  overview: VaultOverview;
  enterprise: EnterpriseStatus | null;
  privacy: PrivacySettings;
  theme: "light" | "dark";
  motionMode: BrainMotionMode;
  initialSection?: SettingsSection;
  initialConnectionsTab?: "oauth" | "mac" | "mcp";
  alertsPayload?: ProactiveAlertsPayload | null;
  onChangeTheme: (theme: "light" | "dark") => void;
  onChangeMotion: (mode: BrainMotionMode) => void;
  onPrivacyChange: (next: PrivacySettings) => void;
  onAlertsChange?: (next: ProactiveAlertsPayload) => void;
  onOpenOnboarding?: () => void;
  onNavigateEnterprise: () => void;
  onRefresh: () => void;
  say: (msg: string) => void;
}

export function SettingsView({
  overview,
  enterprise,
  privacy,
  theme,
  motionMode,
  initialSection = "general",
  initialConnectionsTab = "oauth",
  alertsPayload,
  onChangeTheme,
  onChangeMotion,
  onPrivacyChange,
  onAlertsChange,
  onOpenOnboarding,
  onNavigateEnterprise,
  onRefresh,
  say,
}: SettingsViewProps) {
  const [section, setSection] = useState<SettingsSection>(initialSection);
  useEffect(() => {
    setSection(initialSection);
  }, [initialSection]);

  const [status, setStatus] = useState<ConnectStatus | null>(null);
  const [apps, setApps] = useState<OAuthAppsSummary | null>(null);
  const [vaultPathInput, setVaultPathInput] = useState(overview.workspace_path);
  const [alertPrefs, setAlertPrefs] = useState<AlertPreferences>(
    alertsPayload?.preferences ?? DEFAULT_ALERT_PREFS,
  );
  const [savingAlerts, setSavingAlerts] = useState(false);

  // LLM config
  const [provider, setProvider] = useState("rust-local");
  const [endpoint, setEndpoint] = useState("http://127.0.0.1:11434");
  const [model, setModel] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [savingLlm, setSavingLlm] = useState(false);

  // OAuth App config
  const [brokerUrl, setBrokerUrl] = useState("");
  const [selectedFamily, setSelectedFamily] = useState("google");
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [savingOAuth, setSavingOAuth] = useState(false);

  const load = async () => {
    try {
      const [st, appRes, prefsRes] = await Promise.all([
        client.connectStatus().catch(() => null),
        client.oauthApps().catch(() => null),
        client.alertPreferences().catch(() => null),
      ]);
      if (st) {
        setStatus(st);
        setProvider(st.activeLlm.provider || "rust-local");
        if (st.activeLlm.endpoint) setEndpoint(st.activeLlm.endpoint);
        if (st.activeLlm.model) setModel(st.activeLlm.model);
        setVaultPathInput(st.vaultPath);
      }
      if (appRes) {
        setApps(appRes);
        setBrokerUrl(appRes.brokerUrl ?? "");
      }
      if (prefsRes?.preferences) {
        setAlertPrefs(prefsRes.preferences);
      }
    } catch {
      // keep existing state
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const updateAlertPref = async (key: keyof AlertPreferences) => {
    const next = { ...alertPrefs, [key]: !alertPrefs[key] };
    setAlertPrefs(next);
    if (
      key === "desktopNotifications" &&
      next.desktopNotifications &&
      typeof Notification !== "undefined" &&
      Notification.permission === "default"
    ) {
      void Notification.requestPermission().catch(() => {});
    }
    setSavingAlerts(true);
    try {
      const res = await client.saveAlertPreferences(next);
      setAlertPrefs(res.preferences);
      if (res.alerts) onAlertsChange?.(res.alerts);
      say("Updated Proactive Alert preferences");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save alert settings");
    } finally {
      setSavingAlerts(false);
    }
  };

  const restoreAlerts = async () => {
    try {
      const res = await client.restoreAlerts();
      onAlertsChange?.(res.alerts);
      say(`Restored dismissed & snoozed alerts (${res.alerts.unreadCount} active)`);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not restore alerts");
    }
  };

  const lockedNotesCount = overview.notes.filter((n) => n.locked).length;
  const deviceLabel = overview.device_name || "This Mac";

  const updatePrivacy = async (patch: Partial<PrivacySettings>, toastMsg: string) => {
    try {
      const res = await client.setPrivacy({ ...privacy, ...patch });
      onPrivacyChange(res.privacy);
      say(toastMsg);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not update privacy setting");
    }
  };

  const saveLlm = async () => {
    setSavingLlm(true);
    try {
      await client.setLlmConfig({
        provider,
        endpoint: endpoint.trim() || undefined,
        model: model.trim() || undefined,
        api_key: apiKey.trim() || undefined,
      });
      setApiKey("");
      say(`Updated Mercury Brain AI engine to ${provider}`);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save model configuration");
    } finally {
      setSavingLlm(false);
    }
  };

  const switchVault = async () => {
    if (!vaultPathInput.trim()) return;
    try {
      await client.switchVault(vaultPathInput.trim(), "Mercury Brain");
      say(`Switched Mercury Brain vault to ${vaultPathInput.trim()}`);
      onRefresh();
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not switch vault path");
    }
  };

  const onZipUpload = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const res = await client.importNouraZip(bytes);
      say(`Imported ${res.report.imported_files} file(s) (${res.report.scrubbed_secrets} secrets scrubbed)`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Import failed");
    } finally {
      e.target.value = "";
    }
  };

  const saveOAuthApp = async () => {
    setSavingOAuth(true);
    try {
      const res = await client.saveOAuthApp({
        family: selectedFamily,
        clientId: clientId.trim() || undefined,
        clientSecret: clientSecret.trim() || undefined,
        brokerUrl: brokerUrl.trim(),
      });
      setApps(res.apps);
      setClientId("");
      setClientSecret("");
      say("Saved OAuth app configuration (secrets sealed in Keychain)");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save OAuth app settings");
    } finally {
      setSavingOAuth(false);
    }
  };

  return (
    <div className="lb-page" data-testid="lb-settings-view">
      <header className="view-header">
        <div>
          <h1>Settings</h1>
          <p className="view-header-sub">
            Configure Mercury Brain on {deviceLabel}, local AI engines, fail-closed security
            guarantees, appearance, and browser OAuth credentials.
          </p>
        </div>
        <div className="view-header-actions">
          <span className="chip pousse">
            <ShieldCheck size={12} /> 100% Local Disk · Zero Telemetry
          </span>
          <button type="button" className="btn sm" onClick={() => { void load(); onRefresh(); }}>
            <RefreshCw size={13} /> Refresh
          </button>
        </div>
      </header>

      <div className="settings-shell">
        <nav className="settings-nav" aria-label="Settings categories">
          <button
            type="button"
            className={`settings-nav-btn ${section === "general" ? "active" : ""}`}
            onClick={() => setSection("general")}
          >
            <Sliders size={15} /> General &amp; Vault
          </button>
          <button
            type="button"
            className={`settings-nav-btn ${section === "connections" ? "active" : ""}`}
            onClick={() => setSection("connections")}
            data-testid="lb-settings-connections-tab"
          >
            <Plug size={15} /> Connections &amp; Apps
          </button>
          <button
            type="button"
            className={`settings-nav-btn ${section === "alerts" ? "active" : ""}`}
            onClick={() => setSection("alerts")}
            data-testid="lb-settings-alerts-tab"
          >
            <BellRing size={15} /> Proactive Alerts
          </button>
          <button
            type="button"
            className={`settings-nav-btn ${section === "models" ? "active" : ""}`}
            onClick={() => setSection("models")}
          >
            <Cpu size={15} /> Models &amp; AI
          </button>
          <button
            type="button"
            className={`settings-nav-btn ${section === "privacy" ? "active" : ""}`}
            onClick={() => setSection("privacy")}
          >
            <Shield size={15} /> Privacy &amp; Keychain
          </button>
          <button
            type="button"
            className={`settings-nav-btn ${section === "appearance" ? "active" : ""}`}
            onClick={() => setSection("appearance")}
          >
            <Palette size={15} /> Appearance &amp; Motion
          </button>
          <button
            type="button"
            className={`settings-nav-btn ${section === "oauth" ? "active" : ""}`}
            onClick={() => setSection("oauth")}
          >
            <KeyRound size={15} /> OAuth &amp; Enterprise
          </button>
        </nav>

        <div style={{ display: "flex", flexDirection: "column", gap: 14, minWidth: 0 }}>
          {section === "general" ? (
            <>
              <section className="panel-card">
                <div className="panel-head">
                  <h2 className="panel-title">Mercury Brain Identity</h2>
                  <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
                    <span className="chip pousse">{deviceLabel}</span>
                    {onOpenOnboarding ? (
                      <button
                        type="button"
                        className="btn pousse sm"
                        onClick={onOpenOnboarding}
                        data-testid="lb-launch-onboarding-btn"
                      >
                        <Rocket size={13} /> Plug-and-Play Setup
                      </button>
                    ) : null}
                  </div>
                </div>
                <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
                  Everything in Mercury Brain stays strictly on this local Mac as open Markdown +
                  YAML files. Nothing is ever sent to Enterprise Brain until you inspect the Privacy
                  Firewall preview and click confirm.
                </p>
                <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(170px, 1fr))", gap: 10 }}>
                  <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 2 }}>
                    <span style={{ fontSize: 11, color: "var(--ink-muted)" }}>Workspace</span>
                    <strong style={{ fontSize: 13.5 }}>Mercury Brain</strong>
                  </div>
                  <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 2 }}>
                    <span style={{ fontSize: 11, color: "var(--ink-muted)" }}>Device</span>
                    <strong style={{ fontSize: 13.5 }}>{deviceLabel}</strong>
                  </div>
                  <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 2 }}>
                    <span style={{ fontSize: 11, color: "var(--ink-muted)" }}>Indexed Corpus</span>
                    <strong style={{ fontSize: 13.5 }}>
                      {overview.notes.length} notes · {overview.meetings.length} meetings · {overview.tasks.length} tasks
                    </strong>
                  </div>
                </div>
              </section>

              <section className="panel-card">
                <h2 className="panel-title">
                  <FolderOpen size={15} /> Local Vault Location &amp; Backup (Noura v1 .zip)
                </h2>
                <div style={{ display: "flex", gap: 8, alignItems: "end" }}>
                  <label className="field" style={{ flex: 1 }}>
                    <span className="field-label">Active vault directory</span>
                    <input
                      type="text"
                      className="input"
                      spellCheck={false}
                      value={vaultPathInput}
                      onChange={(e) => setVaultPathInput(e.target.value)}
                    />
                  </label>
                  <button type="button" className="btn primary" onClick={() => void switchVault()}>
                    Switch Folder
                  </button>
                </div>
                <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                  <label className="btn pousse sm" style={{ cursor: "pointer" }}>
                    <Upload size={13} /> Import Noura .zip
                    <input type="file" accept=".zip" onChange={onZipUpload} hidden />
                  </label>
                  <a
                    className="btn sm"
                    href={apiUrl("/api/export/noura")}
                    download="mercury-brain-noura-v1.zip"
                    style={{ textDecoration: "none" }}
                  >
                    <Download size={13} /> Export Full Backup (.zip)
                  </a>
                </div>
              </section>
            </>
          ) : null}

          {section === "connections" ? (
            <ConnectionsView
              embedded
              initialSection={initialConnectionsTab}
              onRefresh={onRefresh}
              say={say}
            />
          ) : null}

          {section === "alerts" ? (
            <section className="panel-card" data-testid="lb-settings-alerts-panel">
              <div className="panel-head">
                <div>
                  <h2 className="panel-title">
                    <Bell size={15} /> Proactive Alerts Engine
                  </h2>
                  <p style={{ margin: "4px 0 0", fontSize: 12, color: "var(--ink-muted)" }}>
                    Mercury continuously analyzes tasks, meetings, Hindsight mental models,
                    connectors, and unlocked notes in pure Rust to surface high-signal alerts before
                    deadlines or risks slip.
                  </p>
                </div>
                <div style={{ display: "flex", gap: 6, flexShrink: 0 }}>
                  <button
                    type="button"
                    className="btn sm"
                    disabled={savingAlerts}
                    onClick={() => void restoreAlerts()}
                  >
                    Restore Dismissed
                  </button>
                  <button
                    type="button"
                    className={`btn sm ${alertPrefs.enabled ? "pousse" : ""}`}
                    disabled={savingAlerts}
                    onClick={() => void updateAlertPref("enabled")}
                  >
                    {alertPrefs.enabled ? "Alerts Active" : "Alerts Paused"}
                  </button>
                </div>
              </div>

              <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(290px, 1fr))", gap: 10 }}>
                {(
                  [
                    {
                      key: "overdueTaskAlerts" as const,
                      app: "apple_reminders",
                      label: "Overdue & Urgent Task Alerts",
                      desc: "Flag tasks due today, overdue, or marked urgent with 1-click Complete.",
                    },
                    {
                      key: "meetingPrepAlerts" as const,
                      app: "google_calendar",
                      label: "Meeting Prep & Risk Alerts",
                      desc: "Surface unresolved meeting risks & follow-ups with 1-click Prep Brief.",
                    },
                    {
                      key: "ontologyDriftAlerts" as const,
                      app: "mercury",
                      label: "Hindsight Contradiction Alerts",
                      desc: "Warn when new evidence conflicts with an active Mental Model.",
                    },
                    {
                      key: "securityAlerts" as const,
                      app: "enterprise_brain",
                      label: "Secret & Prompt-Injection Guard",
                      desc: "Critical alert if an unlocked note holds an unredacted API key or prompt lure.",
                    },
                    {
                      key: "connectorNudges" as const,
                      app: "google_gmail",
                      label: "Connector Health & OAuth Alerts",
                      desc: "Notify if an account sync fails or core apps are not yet connected.",
                    },
                    {
                      key: "knowledgeBridgeAlerts" as const,
                      app: "obsidian",
                      label: "Unlinked Synapse Bridges",
                      desc: "Suggest 1-click [[wikilink]] connections for high-value prose mentions.",
                    },
                    {
                      key: "desktopNotifications" as const,
                      app: "slack",
                      label: "Native Desktop Notifications",
                      desc: "Dispatch OS notifications for critical alerts while Mercury runs in background.",
                    },
                    {
                      key: "quietHoursEnabled" as const,
                      app: "apple_podcasts",
                      label: "Quiet Hours Mode",
                      desc: "Hold non-critical banners outside working hours (critical security still fires).",
                    },
                  ]
                ).map((item) => {
                  const on = alertPrefs[item.key];
                  return (
                    <div key={item.key} className="item-row" style={{ alignItems: "center", gap: 10 }}>
                      <AppBrandTile id={item.app} size={34} connected={on && alertPrefs.enabled} />
                      <div style={{ flex: 1, minWidth: 0 }}>
                        <strong style={{ fontSize: 13 }}>{item.label}</strong>
                        <div style={{ fontSize: 11.5, color: "var(--ink-muted)", lineHeight: 1.4 }}>
                          {item.desc}
                        </div>
                      </div>
                      <button
                        type="button"
                        className={`chip clickable ${on ? "pousse" : ""}`}
                        disabled={savingAlerts}
                        onClick={() => void updateAlertPref(item.key)}
                      >
                        {on ? "On" : "Off"}
                      </button>
                    </div>
                  );
                })}
              </div>
            </section>
          ) : null}

          {section === "models" ? (
            <section className="panel-card">
              <div className="panel-head">
                <h2 className="panel-title">
                  <Cpu size={15} /> AI Engine &amp; On-Device Lock
                </h2>
                <button
                  type="button"
                  className={`chip clickable ${privacy.modelMode === "on_device_only" ? "pousse" : "eclaircie"}`}
                  onClick={() =>
                    void updatePrivacy(
                      {
                        modelMode:
                          privacy.modelMode === "on_device_only"
                            ? "cloud_enabled"
                            : "on_device_only",
                      },
                      privacy.modelMode === "on_device_only"
                        ? "Cloud BYO models unlocked"
                        : "On-device lock enabled: Rust & local Ollama only",
                    )
                  }
                >
                  {privacy.modelMode === "on_device_only" ? "On-Device Lock Active" : "Cloud BYO Unlocked"}
                </button>
              </div>
              <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
                When On-Device Lock is active, the Rust server refuses all outbound cloud LLM calls
                at the network layer — only local Rust Hybrid RRF and local Ollama/LM Studio run.
              </p>

              {status?.localLlms?.length ? (
                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  {status.localLlms.map((l) => (
                    <span key={l.id} className={`chip ${l.online ? "pousse" : ""}`}>
                      {l.name}: {l.online ? `online (${l.models.length} models)` : "offline"}
                    </span>
                  ))}
                </div>
              ) : null}

              <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}>
                <label className="field">
                  <span className="field-label">Inference engine</span>
                  <select
                    className="select"
                    value={provider}
                    onChange={(e) => {
                      setProvider(e.target.value);
                      const local = status?.localLlms.find((l) => l.id === e.target.value);
                      if (local) setEndpoint(local.endpoint);
                    }}
                  >
                    <option value="rust-local">Rust Local Engine (100% Offline)</option>
                    <option value="ollama">Ollama (On-Device Local Models)</option>
                    <option value="lmstudio">LM Studio (Local OpenAI-Compatible)</option>
                    <option value="anthropic">Anthropic Claude (BYO Cloud Key)</option>
                    <option value="custom">Custom OpenAI / Gemini Compatible</option>
                  </select>
                </label>
                <label className="field">
                  <span className="field-label">Model ID</span>
                  <input
                    type="text"
                    className="input"
                    spellCheck={false}
                    placeholder="Exact name of the model"
                    list="known-models"
                    value={model}
                    onChange={(e) => setModel(e.target.value)}
                  />
                  <datalist id="known-models">
                    {status?.localLlms.find((l) => l.id === provider)?.models.map((m) => <option key={m} value={m} />)}
                  </datalist>
                </label>
              </div>

              {provider !== "rust-local" ? (
                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}>
                  <label className="field">
                    <span className="field-label">Endpoint URL</span>
                    <input
                      type="text"
                      className="input"
                      spellCheck={false}
                      value={endpoint}
                      onChange={(e) => setEndpoint(e.target.value)}
                    />
                  </label>
                  <label className="field">
                    <span className="field-label">API key (sealed in Keychain)</span>
                    <input
                      type="password"
                      className="input"
                      spellCheck={false}
                      placeholder={status?.activeLlm.hasApiKey ? "Saved in Keychain (leave blank to keep)" : "Paste optional key"}
                      value={apiKey}
                      onChange={(e) => setApiKey(e.target.value)}
                    />
                  </label>
                </div>
              ) : null}

              <div>
                <button type="button" className="btn primary sm" disabled={savingLlm} onClick={() => void saveLlm()}>
                  {savingLlm ? "Saving…" : "Apply AI Engine"}
                </button>
              </div>
            </section>
          ) : null}

          {section === "privacy" ? (
            <section className="panel-card">
              <div className="panel-head">
                <h2 className="panel-title">
                  <ShieldCheck size={15} /> Fail-Closed Security Invariants
                </h2>
                <span className="chip pousse">12 / 12 Enforced in Rust</span>
              </div>

              <label className="item-row" style={{ cursor: "pointer" }}>
                <div>
                  <strong style={{ fontSize: 13 }}>Safe Append-Only MCP Guard</strong>
                  <div style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                    External MCP clients (Claude, Cursor, Windsurf) can search, read unlocked notes,
                    and save new notes, but cannot overwrite or delete existing notes.
                  </div>
                </div>
                <input
                  type="checkbox"
                  checked={privacy.mcpSafeAppendOnly}
                  onChange={() =>
                    void updatePrivacy(
                      { mcpSafeAppendOnly: !privacy.mcpSafeAppendOnly },
                      !privacy.mcpSafeAppendOnly
                        ? "Safe Append-Only MCP Guard enabled"
                        : "Safe Append-Only MCP Guard disabled",
                    )
                  }
                />
              </label>

              <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(240px, 1fr))", gap: 10 }}>
                <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 4 }}>
                  <span style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12.5, fontWeight: 600 }}>
                    <Lock size={13} /> AES-256-GCM Locked Notes
                  </span>
                  <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                    {lockedNotesCount} locked note{lockedNotesCount === 1 ? "" : "s"} strictly excluded
                    from FTS5, 256-dim vectors, Hindsight ontology, MCP, and Enterprise pushes.
                  </span>
                </div>
                <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 4 }}>
                  <span style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12.5, fontWeight: 600 }}>
                    <CheckCircle2 size={13} /> Keychain Secret Sealing
                  </span>
                  <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                    OAuth refresh tokens, Enterprise PATs, and BYO keys seal into macOS Keychain
                    (<code>dev.rain.mercury</code>) with AES-256-GCM fallback. Zero plaintext on disk.
                  </span>
                </div>
                <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 4 }}>
                  <span style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12.5, fontWeight: 600 }}>
                    <Shield size={13} /> SSRF &amp; DNS-Rebinding Guard
                  </span>
                  <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                    Loopback-only Host/Origin allowlist + outbound DNS/IP SSRF filter blocking
                    RFC1918, metadata IPs, and redirects.
                  </span>
                </div>
                <div className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 4 }}>
                  <span style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12.5, fontWeight: 600 }}>
                    <Sparkles size={13} /> Prompt-Injection Quarantine
                  </span>
                  <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                    Every imported email, message, and external note is scanned and quarantined before
                    reaching Mind &amp; Ask prompts.
                  </span>
                </div>
              </div>
            </section>
          ) : null}

          {section === "appearance" ? (
            <section className="panel-card">
              <h2 className="panel-title">
                <Palette size={15} /> Theme &amp; Neural Brain Motion
              </h2>
              <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}>
                <button
                  type="button"
                  className={`panel-card`}
                  style={{
                    cursor: "pointer",
                    textAlign: "left",
                    borderColor: theme === "dark" ? "var(--pousse-border)" : "var(--border)",
                    background: theme === "dark" ? "var(--pousse-soft)" : "var(--surface)",
                  }}
                  onClick={() => onChangeTheme("dark")}
                >
                  <div className="panel-head">
                    <strong style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                      <Moon size={14} /> Obsidian Dark (Signature)
                    </strong>
                    {theme === "dark" ? <span className="chip pousse">Active</span> : null}
                  </div>
                  <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                    Deep Rain Averse surfaces with luminous Pousse &amp; Ardoise neural accents.
                  </span>
                </button>
                <button
                  type="button"
                  className={`panel-card`}
                  style={{
                    cursor: "pointer",
                    textAlign: "left",
                    borderColor: theme === "light" ? "var(--pousse-border)" : "var(--border)",
                    background: theme === "light" ? "var(--pousse-soft)" : "var(--surface)",
                  }}
                  onClick={() => onChangeTheme("light")}
                >
                  <div className="panel-head">
                    <strong style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                      <Sun size={14} /> Architectural Light
                    </strong>
                    {theme === "light" ? <span className="chip pousse">Active</span> : null}
                  </div>
                  <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                    Mineral paper surfaces with high-contrast slate typography for daylight studios.
                  </span>
                </button>
              </div>

              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <span className="field-label">3D Living Brain &amp; Constellation animation intensity</span>
                <div className="seg-tabs" role="tablist" aria-label="Animation intensity">
                  {(["balanced", "high", "reduced"] as BrainMotionMode[]).map((m) => (
                    <button
                      key={m}
                      type="button"
                      role="tab"
                      aria-selected={motionMode === m}
                      className={`seg-tab ${motionMode === m ? "active" : ""}`}
                      onClick={() => onChangeMotion(m)}
                    >
                      {m === "balanced" ? "Balanced (60fps)" : m === "high" ? "High Density" : "Reduced Motion"}
                    </button>
                  ))}
                </div>
              </div>
            </section>
          ) : null}

          {section === "oauth" ? (
            <>
              <section className="panel-card">
                <div className="panel-head">
                  <h2 className="panel-title">
                    <KeyRound size={15} /> Plug-and-Play Browser OAuth Setup
                  </h2>
                  <span className="chip">RFC 8252 PKCE S256</span>
                </div>
                <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
                  Configure a Rain Edge OAuth Broker URL (zero per-provider setup) or register a
                  Desktop OAuth Client ID once per provider family so clicking <strong>Connect</strong>{" "}
                  in Connections opens Google, Microsoft, GitHub, Linear, Slack, or Notion directly in
                  your browser.
                </p>

                <label className="field">
                  <span className="field-label">Rain Edge OAuth Broker URL (optional — enables all providers at once)</span>
                  <input
                    type="url"
                    className="input"
                    spellCheck={false}
                    placeholder="https://secondary-mcp-dev.tony-walteur.workers.dev/oauth"
                    value={brokerUrl}
                    onChange={(e) => setBrokerUrl(e.target.value)}
                  />
                </label>

                <div style={{ display: "grid", gridTemplateColumns: "1fr 1.2fr 1fr", gap: 10 }}>
                  <label className="field">
                    <span className="field-label">Provider family</span>
                    <select
                      className="select"
                      value={selectedFamily}
                      onChange={(e) => setSelectedFamily(e.target.value)}
                    >
                      <option value="google">Google (Gmail, Calendar, Drive)</option>
                      <option value="microsoft">Microsoft 365 (Outlook &amp; Calendar)</option>
                      <option value="github">GitHub</option>
                      <option value="linear">Linear</option>
                      <option value="slack">Slack</option>
                      <option value="notion">Notion</option>
                    </select>
                  </label>
                  <label className="field">
                    <span className="field-label">Desktop OAuth Client ID</span>
                    <input
                      type="text"
                      className="input"
                      spellCheck={false}
                      placeholder="e.g. 123456.apps.googleusercontent.com"
                      value={clientId}
                      onChange={(e) => setClientId(e.target.value)}
                    />
                  </label>
                  <label className="field">
                    <span className="field-label">Client Secret (optional, Keychain-sealed)</span>
                    <input
                      type="password"
                      className="input"
                      spellCheck={false}
                      placeholder="Not needed for public PKCE"
                      value={clientSecret}
                      onChange={(e) => setClientSecret(e.target.value)}
                    />
                  </label>
                </div>

                <div>
                  <button
                    type="button"
                    className="btn pousse sm"
                    disabled={savingOAuth}
                    onClick={() => void saveOAuthApp()}
                  >
                    {savingOAuth ? "Saving…" : "Save OAuth Configuration"}
                  </button>
                </div>

                {apps?.families?.length ? (
                  <ul className="item-list">
                    {apps.families.map((f) => (
                      <li key={f.family} className="item-row">
                        <div>
                          <strong style={{ fontSize: 13 }}>{f.label}</strong>
                          <div style={{ fontSize: 11.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                            {f.configured
                              ? `${f.source} · ${f.clientIdHint ?? "configured"}`
                              : `Set above or env ${f.envVarHint}`}
                          </div>
                        </div>
                        <span className={`chip ${f.configured ? "pousse" : ""}`}>
                          {f.configured ? "1-Click Ready" : "Needs Client ID"}
                        </span>
                      </li>
                    ))}
                  </ul>
                ) : null}
              </section>

              <section className="panel-card">
                <div className="panel-head">
                  <h2 className="panel-title">Enterprise Brain Connection</h2>
                  <span className={`chip ${enterprise?.connected ? "pousse" : ""}`}>
                    {enterprise?.connected ? `Connected · ${enterprise.email}` : "Local Only"}
                  </span>
                </div>
                <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
                  Manage authorized Department Brains, routing rules, and your explicit Privacy
                  Firewall confirmation gate inside Enterprise Brain.
                </p>
                <div>
                  <button type="button" className="btn sm" onClick={onNavigateEnterprise}>
                    Open Enterprise Brain
                  </button>
                </div>
              </section>
            </>
          ) : null}
        </div>
      </div>
    </div>
  );
}
