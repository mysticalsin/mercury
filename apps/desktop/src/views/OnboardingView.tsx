import {
  ArrowLeft,
  ArrowRight,
  Bell,
  BellRing,
  Check,
  CheckCircle2,
  Cpu,
  ExternalLink,
  HardDrive,
  KeyRound,
  Lock,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Zap,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import {
  type AlertPreferences,
  client,
  type ConnectStatus,
  type ConnectorDescriptor,
  type OAuthProviderView,
} from "../api/client";
import { AppBrandTile } from "../components/BrandIcons";
import { NeuralBrainCanvas } from "../components/NeuralBrainCanvas";
import { RainLockup } from "../components/RainBrand";
import type { BrainMotionMode } from "./SettingsView";

interface OnboardingViewProps {
  deviceName: string;
  motionMode: BrainMotionMode;
  initialPosture: "on_device_only" | "cloud_enabled";
  initialAlertPrefs: AlertPreferences;
  onComplete: (posture: "on_device_only" | "cloud_enabled", skipped: boolean) => Promise<void>;
  onAlertPrefsSaved: (prefs: AlertPreferences) => void;
  onRefresh: () => void;
  say: (msg: string) => void;
}

type StepIdx = 0 | 1 | 2;
type AppTab = "cloud" | "mac" | "mcp";

export function OnboardingView({
  deviceName,
  motionMode,
  initialPosture,
  initialAlertPrefs,
  onComplete,
  onAlertPrefsSaved,
  onRefresh,
  say,
}: OnboardingViewProps) {
  const [step, setStep] = useState<StepIdx>(0);
  const [posture, setPosture] = useState<"on_device_only" | "cloud_enabled">(initialPosture);
  const [appTab, setAppTab] = useState<AppTab>("cloud");

  // Live connectors state
  const [oauthProviders, setOauthProviders] = useState<OAuthProviderView[]>([]);
  const [macConnectors, setMacConnectors] = useState<ConnectorDescriptor[]>([]);
  const [mcpStatus, setMcpStatus] = useState<ConnectStatus | null>(null);
  const [connectingProvider, setConnectingProvider] = useState<string | null>(null);
  const [syncingMac, setSyncingMac] = useState<string | null>(null);
  const [installingMcp, setInstallingMcp] = useState<string | null>(null);
  const [setupFamily, setSetupFamily] = useState<{ family: string; label: string; redirectUri: string } | null>(null);
  const [setupClientId, setSetupClientId] = useState("");
  const [setupClientSecret, setSetupClientSecret] = useState("");
  const [savingSetup, setSavingSetup] = useState(false);

  // Proactive alerts preferences
  const [alertPrefs, setAlertPrefs] = useState<AlertPreferences>(initialAlertPrefs);
  const [finishing, setFinishing] = useState(false);
  const pollRef = useRef<number | null>(null);

  const loadConnectors = async () => {
    const [oauthRes, macRes, stRes] = await Promise.all([
      client.oauthProviders().catch(() => ({ providers: [], apps: { families: [] } })),
      client.connectors().catch(() => ({ platform: "macos", connectors: [] })),
      client.connectStatus().catch(() => null),
    ]);
    setOauthProviders(oauthRes.providers);
    setMacConnectors(macRes.connectors);
    if (stRes) setMcpStatus(stRes);
  };

  useEffect(() => {
    void loadConnectors();
    const onMsg = (ev: MessageEvent) => {
      if (ev.data && typeof ev.data === "object" && ev.data.type === "mercury:oauth:complete") {
        void loadConnectors();
        onRefresh();
      }
    };
    window.addEventListener("message", onMsg);
    return () => {
      window.removeEventListener("message", onMsg);
      if (pollRef.current) window.clearInterval(pollRef.current);
    };
  }, []);

  const connectOAuth = async (p: OAuthProviderView) => {
    if (!p.readyForOneClick) {
      setSetupFamily({ family: p.family, label: p.category, redirectUri: p.redirectUri });
      return;
    }
    setConnectingProvider(p.id);
    try {
      const res = await client.oauthStart(p.id, true);
      if (!res.launchedBrowser) {
        window.open(res.authorizeUrl, "_blank", "noopener,noreferrer");
      }
      say(`Opened ${p.name} sign-in in your browser…`);
      if (pollRef.current) window.clearInterval(pollRef.current);
      let ticks = 0;
      pollRef.current = window.setInterval(async () => {
        ticks += 1;
        try {
          const latest = await client.oauthProviders();
          setOauthProviders(latest.providers);
          const nowConn = latest.providers.find((x) => x.id === p.id);
          if (nowConn?.connected) {
            if (pollRef.current) window.clearInterval(pollRef.current);
            pollRef.current = null;
            setConnectingProvider(null);
            say(`Connected ${p.name}!`);
            onRefresh();
          } else if (ticks > 60) {
            if (pollRef.current) window.clearInterval(pollRef.current);
            pollRef.current = null;
            setConnectingProvider(null);
          }
        } catch {
          // keep polling
        }
      }, 2000);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : `Could not start ${p.name} sign-in`);
      setConnectingProvider(null);
    }
  };

  const saveQuickOAuthSetup = async () => {
    if (!setupFamily || !setupClientId.trim() || savingSetup) return;
    setSavingSetup(true);
    try {
      await client.saveOAuthApp({
        family: setupFamily.family,
        clientId: setupClientId.trim(),
        clientSecret: setupClientSecret.trim() || undefined,
      });
      setSetupClientId("");
      setSetupClientSecret("");
      setSetupFamily(null);
      say(`Bound ${setupFamily.label} OAuth App — click Connect to sign in directly in your browser!`);
      await loadConnectors();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save OAuth app");
    } finally {
      setSavingSetup(false);
    }
  };

  const syncMacOne = async (c: ConnectorDescriptor) => {
    setSyncingMac(c.id);
    try {
      const res = await client.syncConnector(c.id, c.effectivePath ?? c.defaultPath ?? undefined);
      say(res.report.message);
      await loadConnectors();
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : `Could not sync ${c.name}`);
    } finally {
      setSyncingMac(null);
    }
  };

  const installMcpOne = async (clientId: string) => {
    setInstallingMcp(clientId);
    try {
      const res = await client.installClient(clientId);
      say(res.message);
      await loadConnectors();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Install failed");
    } finally {
      setInstallingMcp(null);
    }
  };

  const toggleAlertPref = (key: keyof AlertPreferences) => {
    setAlertPrefs((prev) => {
      const next = { ...prev, [key]: !prev[key] };
      if (key === "desktopNotifications" && next.desktopNotifications && typeof Notification !== "undefined" && Notification.permission === "default") {
        void Notification.requestPermission().catch(() => {});
      }
      return next;
    });
  };

  const finishOnboarding = async (skipped: boolean) => {
    if (finishing) return;
    setFinishing(true);
    try {
      const savedPrefs = await client.saveAlertPreferences(alertPrefs).catch(() => null);
      if (savedPrefs?.preferences) onAlertPrefsSaved(savedPrefs.preferences);
      await onComplete(posture, skipped);
    } finally {
      setFinishing(false);
    }
  };

  const connectedCount =
    oauthProviders.filter((p) => p.connected).length +
    macConnectors.filter((c) => c.syncedCount > 0 || c.enabled).length +
    (mcpStatus?.clients.filter((c) => c.installed).length ?? 0);

  return (
    <div className="onboarding-backdrop" data-testid="lb-onboarding-view">
      <div className="onboarding-shell">
        <header className="onboarding-top">
          <RainLockup title="Mercury Brain" subtitle="by rain" />
          <div className="onboarding-stepper" role="tablist" aria-label="Setup steps">
            {[
              { idx: 0 as StepIdx, label: "1. Sovereignty" },
              { idx: 1 as StepIdx, label: "2. Plug & Play Apps" },
              { idx: 2 as StepIdx, label: "3. Proactive Alerts" },
            ].map((s) => (
              <button
                key={s.idx}
                type="button"
                role="tab"
                aria-selected={step === s.idx}
                className={`onboarding-step-pill${step === s.idx ? " active" : step > s.idx ? " done" : ""}`}
                onClick={() => setStep(s.idx)}
              >
                {step > s.idx ? <Check size={12} /> : null}
                <span>{s.label}</span>
              </button>
            ))}
          </div>
          <button
            type="button"
            className="btn ghost sm"
            style={{ color: "#9eb1b8" }}
            disabled={finishing}
            onClick={() => void finishOnboarding(true)}
            data-testid="lb-onboarding-skip"
          >
            Skip setup →
          </button>
        </header>

        <div className="onboarding-body">
          {/* STEP 1: WELCOME & PRIVACY POSTURE */}
          {step === 0 ? (
            <div className="onboarding-welcome-grid">
              <div style={{ display: "flex", flexDirection: "column", gap: 18, justifyContent: "center" }}>
                <span className="chip pousse" style={{ alignSelf: "flex-start" }}>
                  <ShieldCheck size={12} /> {deviceName} · Pure-Rust Local Core
                </span>
                <h1 className="onboarding-title">
                  Your private cognitive brain, plug-and-play on {deviceName}.
                </h1>
                <p className="onboarding-sub">
                  Mercury unifies your email, calendar, notes, messages, and meetings into an
                  animated 3D Living Brain and Hindsight ontology. Nothing leaves your Mac until you
                  review the Privacy Firewall diff and explicitly confirm sending to Enterprise Brain.
                </p>

                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 12 }}>
                  <button
                    type="button"
                    className={`onboarding-posture-card${posture === "on_device_only" ? " active" : ""}`}
                    onClick={() => setPosture("on_device_only")}
                    data-testid="lb-onboarding-posture-local"
                  >
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", width: "100%" }}>
                      <Lock size={16} style={{ color: "#C7DF4E" }} />
                      <span className="chip pousse">Recommended</span>
                    </div>
                    <strong>100% On-Device Only</strong>
                    <span>
                      Enforced in Rust. Local SQLite FTS5 + Hybrid RRF + Ollama/Metal. Outbound
                      cloud LLM calls hard-blocked.
                    </span>
                  </button>

                  <button
                    type="button"
                    className={`onboarding-posture-card${posture === "cloud_enabled" ? " active" : ""}`}
                    onClick={() => setPosture("cloud_enabled")}
                    data-testid="lb-onboarding-posture-hybrid"
                  >
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", width: "100%" }}>
                      <Cpu size={16} style={{ color: "#7BB5C2" }} />
                      <span className="chip">BYO Key</span>
                    </div>
                    <strong>Hybrid Local + Cloud AI</strong>
                    <span>
                      Keep your vault local while allowing optional Anthropic / OpenAI reasoning
                      with keys sealed in macOS Keychain.
                    </span>
                  </button>
                </div>

                <div style={{ display: "flex", alignItems: "center", gap: 10, marginTop: 4 }}>
                  <button
                    type="button"
                    className="btn pousse"
                    onClick={() => setStep(1)}
                    data-testid="lb-onboarding-next-1"
                  >
                    Connect Your Apps <ArrowRight size={14} />
                  </button>
                  <span style={{ fontSize: 12, color: "#8ba0a7" }}>
                    Takes ~30 seconds · Zero telemetry
                  </span>
                </div>
              </div>

              <div className="onboarding-orb-panel">
                <div style={{ width: 250, height: 250, borderRadius: "50%", overflow: "hidden" }}>
                  <NeuralBrainCanvas variant="orb" active motionMode={motionMode} />
                </div>
                <div className="onboarding-logo-orbit" aria-label="Supported apps">
                  {["google_gmail", "google_calendar", "apple_notes", "obsidian", "slack", "notion", "github", "linear"].map((id) => (
                    <AppBrandTile key={id} id={id} size={34} />
                  ))}
                </div>
                <span style={{ fontSize: 11.5, color: "#8ba0a7", textAlign: "center", maxWidth: 280 }}>
                  1-click browser OAuth for 8 cloud apps + 8 read-only Mac connectors + 18 local MCP tools
                </span>
              </div>
            </div>
          ) : null}

          {/* STEP 2: PLUG-AND-PLAY CONNECTORS WITH REAL OFFICIAL LOGOS */}
          {step === 1 ? (
            <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
              <div style={{ display: "flex", alignItems: "flex-end", justifyContent: "space-between", flexWrap: "wrap", gap: 12 }}>
                <div>
                  <h1 className="onboarding-title" style={{ fontSize: 26 }}>
                    Plug in your daily apps
                  </h1>
                  <p className="onboarding-sub" style={{ marginTop: 4 }}>
                    Sign in directly in your browser (PKCE OAuth) or sync read-only snapshots from
                    your Mac. Everything is editable anytime in <strong>Settings → Connections</strong>.
                  </p>
                </div>
                <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                  <span className="chip pousse">{connectedCount} connected</span>
                  <div className="seg-tabs" role="tablist" aria-label="Onboarding connector groups">
                    <button
                      type="button"
                      role="tab"
                      aria-selected={appTab === "cloud"}
                      className={`seg-tab ${appTab === "cloud" ? "active" : ""}`}
                      onClick={() => setAppTab("cloud")}
                    >
                      Online Apps ({oauthProviders.length})
                    </button>
                    <button
                      type="button"
                      role="tab"
                      aria-selected={appTab === "mac"}
                      className={`seg-tab ${appTab === "mac" ? "active" : ""}`}
                      onClick={() => setAppTab("mac")}
                    >
                      On This Mac ({macConnectors.length})
                    </button>
                    <button
                      type="button"
                      role="tab"
                      aria-selected={appTab === "mcp"}
                      className={`seg-tab ${appTab === "mcp" ? "active" : ""}`}
                      onClick={() => setAppTab("mcp")}
                    >
                      AI Clients
                    </button>
                  </div>
                </div>
              </div>

              {setupFamily ? (
                <div className="panel-card" style={{ borderColor: "var(--pousse-border)" }}>
                  <div className="panel-head">
                    <h3 className="panel-title" style={{ fontSize: 14.5 }}>
                      <KeyRound size={14} /> One-Time {setupFamily.label} Desktop OAuth App Binding
                    </h3>
                    <button type="button" className="btn ghost sm" onClick={() => setSetupFamily(null)}>
                      Close
                    </button>
                  </div>
                  <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
                    Bind your {setupFamily.label} OAuth Client ID once (or point to a Rain Edge OAuth
                    Broker in Settings). Loopback URI: <code>{setupFamily.redirectUri}</code>
                  </p>
                  <div style={{ display: "grid", gridTemplateColumns: "1.2fr 1fr auto", gap: 8, alignItems: "end" }}>
                    <input
                      type="text"
                      className="input"
                      spellCheck={false}
                      placeholder="Desktop OAuth Client ID"
                      value={setupClientId}
                      onChange={(e) => setSetupClientId(e.target.value)}
                    />
                    <input
                      type="password"
                      className="input"
                      spellCheck={false}
                      placeholder="Client Secret (optional)"
                      value={setupClientSecret}
                      onChange={(e) => setSetupClientSecret(e.target.value)}
                    />
                    <button
                      type="button"
                      className="btn pousse sm"
                      disabled={savingSetup || !setupClientId.trim()}
                      onClick={() => void saveQuickOAuthSetup()}
                    >
                      {savingSetup ? "Saving…" : "Save & Enable"}
                    </button>
                  </div>
                </div>
              ) : null}

              {appTab === "cloud" ? (
                <div className="onboarding-apps-grid">
                  {oauthProviders.map((p) => {
                    const waiting = connectingProvider === p.id || p.pendingBrowserAuth;
                    return (
                      <div
                        key={p.id}
                        className={`onboarding-app-card${p.connected ? " connected" : ""}`}
                        data-testid={`lb-onboard-oauth-${p.id}`}
                      >
                        <div style={{ display: "flex", alignItems: "center", gap: 11, minWidth: 0 }}>
                          <AppBrandTile id={p.id} size={40} connected={p.connected} />
                          <div style={{ minWidth: 0, flex: 1 }}>
                            <div style={{ fontWeight: 600, fontSize: 14, color: "#ffffff" }}>{p.name}</div>
                            <div style={{ fontSize: 11.5, color: "#8ba0a7", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
                              {p.connected ? p.accountEmail || "Connected" : p.category}
                            </div>
                          </div>
                        </div>
                        <button
                          type="button"
                          className={`btn sm ${p.connected ? "" : "pousse"}`}
                          disabled={waiting}
                          onClick={() => void connectOAuth(p)}
                        >
                          {p.connected ? (
                            <>
                              <CheckCircle2 size={12} /> Connected
                            </>
                          ) : waiting ? (
                            "Waiting…"
                          ) : (
                            <>
                              <ExternalLink size={12} /> Connect
                            </>
                          )}
                        </button>
                      </div>
                    );
                  })}
                </div>
              ) : null}

              {appTab === "mac" ? (
                <div className="onboarding-apps-grid">
                  {macConnectors.map((c) => {
                    const active = c.syncedCount > 0 || c.detectedOnDisk;
                    return (
                      <div
                        key={c.id}
                        className={`onboarding-app-card${active ? " connected" : ""}`}
                        data-testid={`lb-onboard-mac-${c.id}`}
                      >
                        <div style={{ display: "flex", alignItems: "center", gap: 11, minWidth: 0 }}>
                          <AppBrandTile id={c.id} size={40} connected={active} />
                          <div style={{ minWidth: 0, flex: 1 }}>
                            <div style={{ fontWeight: 600, fontSize: 14, color: "#ffffff" }}>{c.name}</div>
                            <div style={{ fontSize: 11.5, color: "#8ba0a7" }}>
                              {c.syncedCount > 0
                                ? `${c.syncedCount} synced locally`
                                : c.detectedOnDisk
                                  ? "Detected on disk"
                                  : "Read-only snapshot"}
                            </div>
                          </div>
                        </div>
                        <button
                          type="button"
                          className={`btn sm ${c.syncedCount > 0 ? "" : "pousse"}`}
                          disabled={syncingMac === c.id}
                          onClick={() => void syncMacOne(c)}
                        >
                          <RefreshCw size={12} />
                          {syncingMac === c.id ? "Syncing…" : c.syncedCount > 0 ? "Re-sync" : "Sync"}
                        </button>
                      </div>
                    );
                  })}
                </div>
              ) : null}

              {appTab === "mcp" ? (
                <div className="onboarding-apps-grid">
                  {(mcpStatus?.clients ?? []).map((cl) => (
                    <div
                      key={cl.id}
                      className={`onboarding-app-card${cl.installed ? " connected" : ""}`}
                    >
                      <div style={{ display: "flex", alignItems: "center", gap: 11, minWidth: 0 }}>
                        <AppBrandTile id={cl.id} size={40} connected={cl.installed} />
                        <div style={{ minWidth: 0, flex: 1 }}>
                          <div style={{ fontWeight: 600, fontSize: 14, color: "#ffffff" }}>{cl.name}</div>
                          <div style={{ fontSize: 11.5, color: "#8ba0a7" }}>
                            {cl.installed ? "18 MCP tools active" : `${cl.transport.toUpperCase()} local bridge`}
                          </div>
                        </div>
                      </div>
                      {cl.one_click_supported ? (
                        <button
                          type="button"
                          className={`btn sm ${cl.installed ? "" : "pousse"}`}
                          disabled={installingMcp === cl.id}
                          onClick={() => void installMcpOne(cl.id)}
                        >
                          <Zap size={12} /> {installingMcp === cl.id ? "Installing…" : cl.installed ? "Installed" : "Install"}
                        </button>
                      ) : (
                        <span className="chip">HTTP Ready</span>
                      )}
                    </div>
                  ))}
                </div>
              ) : null}

              <div className="onboarding-foot">
                <button type="button" className="btn sm" onClick={() => setStep(0)}>
                  <ArrowLeft size={13} /> Back
                </button>
                <span style={{ fontSize: 12, color: "#8ba0a7" }}>
                  <HardDrive size={12} style={{ verticalAlign: "-2px", marginRight: 5 }} />
                  Manage connectors anytime inside <strong>Settings &amp; Apps → Connections &amp; Apps</strong>
                </span>
                <button
                  type="button"
                  className="btn pousse"
                  onClick={() => setStep(2)}
                  data-testid="lb-onboarding-next-2"
                >
                  Configure Proactive Alerts <ArrowRight size={14} />
                </button>
              </div>
            </div>
          ) : null}

          {/* STEP 3: PROACTIVE ALERTS & LAUNCH */}
          {step === 2 ? (
            <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
              <div>
                <span className="chip pousse" style={{ marginBottom: 8 }}>
                  <BellRing size={12} /> Always-On Chief of Staff
                </span>
                <h1 className="onboarding-title" style={{ fontSize: 26 }}>
                  Make Mercury proactive with smart alerts
                </h1>
                <p className="onboarding-sub" style={{ marginTop: 4 }}>
                  Mercury continuously evaluates your local vault in pure Rust — catching overdue
                  tasks, meeting risks, Hindsight contradictions, and accidental secrets before they
                  slip through the cracks.
                </p>
              </div>

              <div style={{ display: "grid", gridTemplateColumns: "repeat(2, minmax(0, 1fr))", gap: 10 }}>
                {(
                  [
                    {
                      key: "overdueTaskAlerts" as const,
                      app: "apple_reminders",
                      title: "Urgent & Overdue Task Nudges",
                      desc: "Surface tasks due today or overdue with 1-click Complete & Snooze.",
                    },
                    {
                      key: "meetingPrepAlerts" as const,
                      app: "google_calendar",
                      title: "Meeting Prep & Risk Alerts",
                      desc: "Flag unresolved meeting risks and generate 1-click grounded prep briefs.",
                    },
                    {
                      key: "ontologyDriftAlerts" as const,
                      app: "mercury",
                      title: "Hindsight Contradiction Detection",
                      desc: "Alert when new notes contradict an established Mental Model or guardrail.",
                    },
                    {
                      key: "securityAlerts" as const,
                      app: "enterprise_brain",
                      title: "Secret Hygiene & Injection Guard",
                      desc: "Warn immediately if an unlocked note contains an API key or prompt lure.",
                    },
                    {
                      key: "connectorNudges" as const,
                      app: "google_gmail",
                      title: "Connector Health & Sync Alerts",
                      desc: "Alert if an OAuth token expires or a Mac connector needs attention.",
                    },
                    {
                      key: "desktopNotifications" as const,
                      app: "slack",
                      title: "Native Desktop Notifications",
                      desc: "Deliver critical alerts via native OS notifications when Mercury is in background.",
                    },
                  ]
                ).map((item) => {
                  const active = alertPrefs[item.key];
                  return (
                    <button
                      key={item.key}
                      type="button"
                      className={`onboarding-app-card${active ? " connected" : ""}`}
                      style={{ textAlign: "left", cursor: "pointer" }}
                      onClick={() => toggleAlertPref(item.key)}
                    >
                      <div style={{ display: "flex", alignItems: "center", gap: 11, minWidth: 0, flex: 1 }}>
                        <AppBrandTile id={item.app} size={36} connected={active} />
                        <div style={{ minWidth: 0 }}>
                          <div style={{ fontWeight: 600, fontSize: 13.5, color: "#ffffff" }}>{item.title}</div>
                          <div style={{ fontSize: 11.5, color: "#8ba0a7", lineHeight: 1.4 }}>{item.desc}</div>
                        </div>
                      </div>
                      <span className={`chip ${active ? "pousse" : ""}`} style={{ flexShrink: 0 }}>
                        {active ? "Active" : "Off"}
                      </span>
                    </button>
                  );
                })}
              </div>

              <div className="onboarding-foot">
                <button type="button" className="btn sm" onClick={() => setStep(1)}>
                  <ArrowLeft size={13} /> Back to Apps
                </button>
                <span style={{ fontSize: 12, color: "#8ba0a7" }}>
                  <Bell size={12} style={{ verticalAlign: "-2px", marginRight: 5 }} />
                  Fine-tune anytime in <strong>Settings → Proactive Alerts</strong>
                </span>
                <button
                  type="button"
                  className="btn pousse"
                  disabled={finishing}
                  onClick={() => void finishOnboarding(false)}
                  data-testid="lb-onboarding-finish"
                >
                  <Sparkles size={14} /> {finishing ? "Launching…" : "Enter Mercury Brain"}
                </button>
              </div>
            </div>
          ) : null}
        </div>
      </div>
    </div>
  );
}
