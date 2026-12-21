import {
  Bell,
  Bot,
  Brain,
  Building2,
  CheckSquare,
  ChevronDown,
  Compass,
  Cpu,
  FileText,
  Mic,
  Moon,
  Network,
  PanelLeftClose,
  PanelLeftOpen,
  Plus,
  RefreshCw,
  Search,
  Settings,
  Sparkles,
  Sun,
  Sunrise,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  type AlertPreferences,
  client,
  type EnterpriseStatus,
  type OnboardingState,
  type PrivacySettings,
  type ProactiveAlert,
  type ProactiveAlertsPayload,
  type SearchHit,
  type VaultOverview,
} from "./api/client";
import { CommandPalette } from "./components/CommandPalette";
import { ProactiveAlertsDrawer } from "./components/ProactiveAlertsDrawer";
import { RainLockup, RainMark } from "./components/RainBrand";
import { BrainStudioView } from "./views/BrainStudioView";
import { EnterpriseGatewayView } from "./views/EnterpriseGatewayView";
import { GenUiStudio } from "./views/GenUiStudio";
import { GraphExplorer } from "./views/GraphExplorer";
import { MeetingsView } from "./views/MeetingsView";
import { type AppTabId, MindHomeView } from "./views/MindHomeView";
import { NotesStudio } from "./views/NotesStudio";
import { OnboardingView } from "./views/OnboardingView";
import { OrbsConsole } from "./views/OrbsConsole";
import {
  type BrainMotionMode,
  type SettingsSection,
  SettingsView,
} from "./views/SettingsView";
import { TasksBoard } from "./views/TasksBoard";
import { TodayView } from "./views/TodayView";

type AccordionGroupId = "daily" | "knowledge" | "automation";

function groupForTab(tab: AppTabId): AccordionGroupId | null {
  if (tab === "today" || tab === "brain" || tab === "mind") return "daily";
  if (tab === "notes" || tab === "graph" || tab === "meetings" || tab === "tasks") {
    return "knowledge";
  }
  if (tab === "orbs" || tab === "genui" || tab === "gateway") return "automation";
  return null;
}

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

export function App() {
  const [tab, setTab] = useState<AppTabId>("today");
  const [openGroup, setOpenGroup] = useState<AccordionGroupId>("daily");
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [settingsSection, setSettingsSection] = useState<SettingsSection>("general");
  const [settingsConnTab, setSettingsConnTab] = useState<"oauth" | "mac" | "mcp">("oauth");

  const [overview, setOverview] = useState<VaultOverview | null>(null);
  const [enterprise, setEnterprise] = useState<EnterpriseStatus | null>(null);
  const [privacy, setPrivacy] = useState<PrivacySettings>({
    storageMode: "this_mac",
    modelMode: "on_device_only",
    mcpSafeAppendOnly: true,
  });
  const [alertsPayload, setAlertsPayload] = useState<ProactiveAlertsPayload | null>(null);
  const [alertsOpen, setAlertsOpen] = useState(false);
  const [busyAlertId, setBusyAlertId] = useState<string | null>(null);

  const [onboarding, setOnboarding] = useState<OnboardingState | null>(null);
  const [showOnboarding, setShowOnboarding] = useState(false);

  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [selectedNoteId, setSelectedNoteId] = useState<string | null>(null);
  const [pendingAskPrompt, setPendingAskPrompt] = useState<string | null>(null);
  const [theme, setTheme] = useState<"light" | "dark">(() => {
    try {
      const saved = window.localStorage?.getItem("mercury:theme");
      if (saved === "light" || saved === "dark") return saved;
    } catch {
      // ignore storage restrictions
    }
    return "dark";
  });
  const [motionMode, setMotionMode] = useState<BrainMotionMode>(() => {
    try {
      const saved = window.localStorage?.getItem("mercury:motion");
      if (saved === "balanced" || saved === "high" || saved === "reduced") return saved;
    } catch {
      // ignore storage restrictions
    }
    return "balanced";
  });
  const [toast, setToast] = useState<string | null>(null);
  const [cmdkOpen, setCmdkOpen] = useState(false);

  const toastTimerRef = useRef<number | null>(null);
  const notifiedAlertsRef = useRef<Set<string>>(new Set());

  const say = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimerRef.current) {
      window.clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = window.setTimeout(() => setToast(null), 4000);
  }, []);

  const openSettings = useCallback(
    (section: SettingsSection = "general", connSubTab: "oauth" | "mac" | "mcp" = "oauth") => {
      setSettingsSection(section);
      if (section === "connections") setSettingsConnTab(connSubTab);
      setTab("settings");
    },
    [],
  );

  const navigate = useCallback(
    (next: AppTabId) => {
      if (next === "connections") {
        openSettings("connections", "oauth");
        return;
      }
      if (next === "settings") {
        setSettingsSection("general");
        setTab("settings");
        return;
      }
      setTab(next);
      const grp = groupForTab(next);
      if (grp) setOpenGroup(grp);
    },
    [openSettings],
  );

  const dispatchDesktopNotification = useCallback((payload: ProactiveAlertsPayload) => {
    if (
      !payload.preferences.enabled ||
      !payload.preferences.desktopNotifications ||
      typeof Notification === "undefined" ||
      Notification.permission !== "granted"
    ) {
      return;
    }
    for (const a of payload.alerts) {
      if (a.severity === "critical" && !notifiedAlertsRef.current.has(a.id)) {
        notifiedAlertsRef.current.add(a.id);
        try {
          new Notification(`Mercury Brain · ${a.title}`, { body: a.detail });
        } catch {
          // ignore browser notification restrictions
        }
      }
    }
  }, []);

  const refreshAlerts = useCallback(async () => {
    try {
      const payload = await client.alerts();
      setAlertsPayload(payload);
      dispatchDesktopNotification(payload);
    } catch {
      // keep existing alerts
    }
  }, [dispatchDesktopNotification]);

  const loadOverview = useCallback(
    async (silent = false) => {
      if (!silent) setLoading(true);
      setRefreshing(true);
      try {
        const [data, ent, priv, alertsRes, onbRes] = await Promise.all([
          client.overview(),
          client.enterpriseStatus().catch(() => null),
          client.privacy().catch(() => null),
          client.alerts().catch(() => null),
          !silent ? client.onboardingStatus().catch(() => null) : Promise.resolve(null),
        ]);
        setOverview(data);
        if (ent) setEnterprise(ent);
        if (priv) setPrivacy(priv);
        if (alertsRes) {
          setAlertsPayload(alertsRes);
          dispatchDesktopNotification(alertsRes);
        }
        if (onbRes) {
          setOnboarding(onbRes);
          if (!onbRes.completed) {
            setShowOnboarding(true);
          }
        }
        setError(null);
      } catch (ex) {
        setError(ex instanceof Error ? ex.message : "Could not reach local Rust Mercury server.");
      } finally {
        setLoading(false);
        setRefreshing(false);
      }
    },
    [dispatchDesktopNotification],
  );

  useEffect(() => {
    void loadOverview(false);
  }, [loadOverview]);

  // Proactive background evaluation every 60 seconds
  useEffect(() => {
    const id = window.setInterval(() => {
      if (!document.hidden) void refreshAlerts();
    }, 60_000);
    return () => window.clearInterval(id);
  }, [refreshAlerts]);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    const metaTheme = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]');
    if (metaTheme) {
      metaTheme.content = theme === "dark" ? "#0f171b" : "#f5f6f4";
    }
    try {
      window.localStorage?.setItem("mercury:theme", theme);
    } catch {
      // ignore
    }
  }, [theme]);

  useEffect(() => {
    try {
      window.localStorage?.setItem("mercury:motion", motionMode);
    } catch {
      // ignore
    }
  }, [motionMode]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      if (mod && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setCmdkOpen((v) => !v);
      } else if (mod && e.shiftKey && e.code === "Space") {
        e.preventDefault();
        setCmdkOpen((v) => !v);
      } else if (mod && e.key.toLowerCase() === "n") {
        e.preventDefault();
        navigate("notes");
      } else if (mod && e.key === ",") {
        e.preventDefault();
        openSettings("general");
      } else if (mod && e.key === "\\") {
        e.preventDefault();
        setSidebarCollapsed((v) => !v);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [navigate, openSettings]);

  const toggleModelMode = useCallback(async () => {
    const next: PrivacySettings = {
      ...privacy,
      modelMode: privacy.modelMode === "on_device_only" ? "cloud_enabled" : "on_device_only",
    };
    try {
      const res = await client.setPrivacy(next);
      setPrivacy(res.privacy);
      say(
        res.privacy.modelMode === "on_device_only"
          ? "On-device lock active: Rust engine and local Ollama models only"
          : "Cloud BYO models enabled",
      );
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not update privacy mode");
    }
  }, [privacy, say]);

  const openNote = useCallback(
    (noteId: string) => {
      setSelectedNoteId(noteId);
      navigate("notes");
    },
    [navigate],
  );

  const openSearchHit = useCallback(
    (hit: SearchHit) => {
      if (hit.kind === "note") {
        openNote(hit.id);
      } else if (hit.kind === "meeting") {
        navigate("meetings");
      } else if (hit.kind === "task") {
        navigate("tasks");
      } else if (hit.kind === "orb") {
        navigate("orbs");
      } else {
        navigate("genui");
      }
    },
    [openNote, navigate],
  );

  const quickCaptureFromPalette = useCallback(
    async (text: string) => {
      try {
        const res = await client.upsertNote({
          title: text.slice(0, 56),
          body: text,
          folder: "Quick Notes",
          category: "capture",
          tags: ["quick-capture"],
        });
        say(`Captured "${res.note.title}" in Quick Notes`);
        void loadOverview(true);
      } catch (ex) {
        say(ex instanceof Error ? ex.message : "Quick capture failed");
      }
    },
    [loadOverview, say],
  );

  const askMindFromAnywhere = useCallback(
    (q: string) => {
      setPendingAskPrompt(q);
      navigate("mind");
    },
    [navigate],
  );

  const handleExecuteAlert = useCallback(
    async (alert: ProactiveAlert) => {
      setBusyAlertId(alert.id);
      try {
        if (alert.actionKind === "complete_task" && alert.targetId) {
          await client.patchTask(alert.targetId, { status: "done" });
          say(`Completed "${alert.title}"`);
          await loadOverview(true);
        } else if (alert.actionKind === "prep_meeting") {
          const mtgTitle = alert.secondaryId || alert.title;
          setAlertsOpen(false);
          askMindFromAnywhere(
            `Prepare a concise executive briefing for "${mtgTitle}" summarizing key decisions, open risks, and next steps.`,
          );
        } else if (alert.actionKind === "link_mention" && alert.targetId && alert.secondaryId) {
          await client.linkMention(alert.targetId, alert.secondaryId);
          say(`Linked canonical [[wikilink]] on disk`);
          await loadOverview(true);
        } else if (alert.actionKind === "open_connections") {
          const sub =
            alert.targetId === "mac" ? "mac" : alert.targetId === "mcp" ? "mcp" : "oauth";
          setAlertsOpen(false);
          openSettings("connections", sub);
        } else if (alert.actionKind === "open_graph") {
          setAlertsOpen(false);
          navigate("graph");
        } else if (alert.actionKind === "open_note" && alert.targetId) {
          setAlertsOpen(false);
          openNote(alert.targetId);
        } else if (alert.actionKind === "open_task") {
          setAlertsOpen(false);
          navigate("tasks");
        } else if (alert.actionKind === "open_onboarding") {
          setAlertsOpen(false);
          setShowOnboarding(true);
        }
      } catch (ex) {
        say(ex instanceof Error ? ex.message : "Could not execute proactive action");
      } finally {
        setBusyAlertId(null);
      }
    },
    [askMindFromAnywhere, loadOverview, navigate, openNote, openSettings, say],
  );

  const handleDismissAlert = useCallback(
    async (alert: ProactiveAlert) => {
      setBusyAlertId(alert.id);
      try {
        const res = await client.dismissAlert(alert.id);
        setAlertsPayload(res.alerts);
        say(`Dismissed alert: ${alert.title}`);
      } catch (ex) {
        say(ex instanceof Error ? ex.message : "Could not dismiss alert");
      } finally {
        setBusyAlertId(null);
      }
    },
    [say],
  );

  const handleSnoozeAlert = useCallback(
    async (alert: ProactiveAlert, minutes = 240) => {
      setBusyAlertId(alert.id);
      try {
        const res = await client.snoozeAlert(alert.id, minutes);
        setAlertsPayload(res.alerts);
        say(`Snoozed "${alert.title}" for ${Math.round(minutes / 60)}h`);
      } catch (ex) {
        say(ex instanceof Error ? ex.message : "Could not snooze alert");
      } finally {
        setBusyAlertId(null);
      }
    },
    [say],
  );

  const handleRestoreAlerts = useCallback(async () => {
    try {
      const res = await client.restoreAlerts();
      setAlertsPayload(res.alerts);
      say(`Restored proactive alerts (${res.alerts.unreadCount} active)`);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not restore alerts");
    }
  }, [say]);

  const handleCompleteOnboarding = useCallback(
    async (selectedPosture: "on_device_only" | "cloud_enabled", skipped: boolean) => {
      try {
        const res = await client.completeOnboarding({ skipped, selectedPosture });
        setOnboarding(res.onboarding);
        setPrivacy((prev) => ({ ...prev, modelMode: selectedPosture }));
      } catch {
        // still let the user enter Today cleanly
      }
      setShowOnboarding(false);
      navigate("today");
      void loadOverview(true);
      say(
        skipped
          ? "Welcome to Mercury Brain — configure apps anytime in Settings → Connections"
          : "Mercury Brain is ready on your Mac",
      );
    },
    [loadOverview, navigate, say],
  );

  const openTasks = overview
    ? overview.tasks.filter((t) => t.status !== "done" && t.status !== "cancelled").length
    : 0;
  const activeOrbs = overview ? overview.orbs.filter((o) => !o.paused).length : 0;
  const deviceLabel = overview?.device_name || "This Mac";
  const isFlushView = tab === "brain" || tab === "mind" || tab === "notes" || tab === "meetings";
  const unreadAlerts = alertsPayload?.unreadCount ?? 0;
  const criticalAlerts = alertsPayload?.criticalCount ?? 0;

  // Logical 3-group zero-scroll exclusive accordion:
  // Daily -> Knowledge -> Automation & Enterprise (Connections live inside Onboarding + Settings!)
  const accordionSections: {
    id: AccordionGroupId;
    label: string;
    items: {
      id: AppTabId;
      label: string;
      icon: typeof Sunrise;
      badge?: string | number;
      testId?: string;
    }[];
  }[] = [
    {
      id: "daily",
      label: "Daily",
      items: [
        { id: "today", label: "Today", icon: Sunrise, testId: "lb-nav-today" },
        {
          id: "brain",
          label: "Living Brain",
          icon: Brain,
          badge: overview?.notes.length,
          testId: "lb-nav-brain",
        },
        {
          id: "mind",
          label: "Mind & Ask",
          icon: Bot,
          badge: overview?.insights.insights.length,
          testId: "lb-nav-mind",
        },
      ],
    },
    {
      id: "knowledge",
      label: "Knowledge",
      items: [
        { id: "notes", label: "Notes Studio", icon: FileText, badge: overview?.notes.length },
        {
          id: "graph",
          label: "Knowledge Graph",
          icon: Network,
          badge: overview?.graph.nodes.length,
        },
        { id: "meetings", label: "Meetings", icon: Mic, badge: overview?.meetings.length },
        { id: "tasks", label: "Tasks & Reminders", icon: CheckSquare, badge: openTasks },
      ],
    },
    {
      id: "automation",
      label: "Automation & Enterprise",
      items: [
        { id: "orbs", label: "Automations", icon: Compass, badge: activeOrbs },
        { id: "genui", label: "GenUI Canvas", icon: Sparkles, badge: overview?.saved_views.length },
        {
          id: "gateway",
          label: "Enterprise Brain",
          icon: Building2,
          badge: enterprise?.connected ? `${enterprise.targets.length} dept` : "Local",
          testId: "lb-nav-gateway",
        },
      ],
    },
  ];

  // Full-bleed Plug-and-Play Onboarding Wizard on first run (or when re-launched from Settings)
  if (showOnboarding && overview) {
    return (
      <>
        <OnboardingView
          deviceName={deviceLabel}
          motionMode={motionMode}
          initialPosture={
            (onboarding?.selectedPosture as "on_device_only" | "cloud_enabled") ||
            (privacy.modelMode === "cloud_enabled" ? "cloud_enabled" : "on_device_only")
          }
          initialAlertPrefs={alertsPayload?.preferences ?? DEFAULT_ALERT_PREFS}
          onComplete={handleCompleteOnboarding}
          onAlertPrefsSaved={(prefs) =>
            setAlertsPayload((prev) => (prev ? { ...prev, preferences: prefs } : prev))
          }
          onRefresh={() => void loadOverview(true)}
          say={say}
        />
        {toast ? (
          <div className="toast" role="status" aria-live="polite">
            {toast}
          </div>
        ) : null}
      </>
    );
  }

  return (
    <div className={`lb-shell${sidebarCollapsed ? " collapsed" : ""}`}>
      <a href="#main-content" className="skip-link">
        Skip to main content
      </a>
      <aside className="lb-sidebar" aria-label="Mercury Brain primary navigation" data-testid="lb-sidebar">
        <div className="lb-sidebar-head">
          {sidebarCollapsed ? (
            <button
              type="button"
              className="lb-rail-icon-btn"
              onClick={() => setSidebarCollapsed(false)}
              title="Expand sidebar (Cmd/Ctrl + \)"
              aria-label="Expand sidebar"
            >
              <RainMark size={22} variant="dark" />
            </button>
          ) : (
            <>
              <RainLockup title="Mercury Brain" subtitle="by rain" />
              <button
                type="button"
                className="lb-rail-icon-btn"
                onClick={() => setSidebarCollapsed(true)}
                title="Collapse sidebar (Cmd/Ctrl + \)"
                aria-label="Collapse sidebar"
              >
                <PanelLeftClose size={15} />
              </button>
            </>
          )}
        </div>

        {sidebarCollapsed ? (
          <button
            type="button"
            className="lb-rail-icon-btn"
            style={{ alignSelf: "center" }}
            onClick={() => setSidebarCollapsed(false)}
            title="Expand sidebar"
            aria-label="Expand sidebar"
          >
            <PanelLeftOpen size={15} />
          </button>
        ) : (
          <>
            <div className="lb-mercury-id" title={overview?.workspace_path ?? "Local Mercury Brain"}>
              <div className="lb-mercury-id-meta">
                <span className="live-dot" />
                <span className="lb-mercury-device">{deviceLabel}</span>
              </div>
              <span className="lb-local-tag">Local</span>
            </div>

            <button
              type="button"
              className="lb-capture-cta"
              onClick={() => navigate("notes")}
              title="Quick capture note (Cmd/Ctrl + N)"
            >
              <span style={{ display: "inline-flex", alignItems: "center", gap: 7 }}>
                <Plus size={14} /> Quick capture
              </span>
              <span className="kbd">⌘N</span>
            </button>
          </>
        )}

        {/* Zero-Scroll Exclusive Animated 3-Group Accordion Navigation */}
        {sidebarCollapsed ? (
          <nav className="lb-acc-nav" style={{ alignItems: "center", gap: 6 }}>
            {[
              { id: "today" as AppTabId, label: "Today", icon: Sunrise },
              { id: "brain" as AppTabId, label: "Living Brain", icon: Brain },
              { id: "mind" as AppTabId, label: "Mind & Ask", icon: Bot },
              { id: "notes" as AppTabId, label: "Notes Studio", icon: FileText },
              { id: "graph" as AppTabId, label: "Knowledge Graph", icon: Network },
              { id: "gateway" as AppTabId, label: "Enterprise Brain", icon: Building2 },
            ].map((item) => {
              const Icon = item.icon;
              return (
                <button
                  key={item.id}
                  type="button"
                  className={`lb-nav-btn ${tab === item.id ? "active" : ""}`}
                  style={{ width: 38, justifyContent: "center", padding: "7px 0" }}
                  onClick={() => navigate(item.id)}
                  title={item.label}
                  aria-label={item.label}
                >
                  <Icon size={16} strokeWidth={1.7} />
                </button>
              );
            })}
          </nav>
        ) : (
          <nav className="lb-acc-nav" aria-label="Workspace sections">
            {accordionSections.map((sec) => {
              const isOpen = openGroup === sec.id;
              const containsActive = sec.items.some((i) => i.id === tab);
              return (
                <div
                  key={sec.id}
                  className={`lb-acc-group${isOpen ? " open" : ""}`}
                  data-testid={`lb-acc-${sec.id}`}
                >
                  <button
                    type="button"
                    className="lb-acc-trigger"
                    aria-expanded={isOpen}
                    onClick={() => setOpenGroup(sec.id)}
                  >
                    <span className="lb-acc-trigger-left">
                      {containsActive ? <span className="lb-acc-dot" /> : null}
                      <span>{sec.label}</span>
                    </span>
                    <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                      {!isOpen ? <span className="lb-acc-count">{sec.items.length}</span> : null}
                      <ChevronDown size={13} className="lb-acc-chevron" />
                    </span>
                  </button>

                  <div className="lb-acc-panel" aria-hidden={!isOpen}>
                    <div className="lb-acc-inner">
                      {sec.items.map((item) => {
                        const Icon = item.icon;
                        return (
                          <button
                            key={item.id}
                            type="button"
                            className={`lb-nav-btn ${tab === item.id ? "active" : ""}`}
                            tabIndex={isOpen ? 0 : -1}
                            onClick={() => navigate(item.id)}
                            data-testid={item.testId}
                            title={item.label}
                          >
                            <span className="lb-nav-btn-left">
                              <Icon size={15} strokeWidth={1.7} />
                              <span>{item.label}</span>
                            </span>
                            {item.badge !== undefined ? (
                              <span className="lb-nav-badge">{item.badge}</span>
                            ) : null}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                </div>
              );
            })}
          </nav>
        )}

        {/* Pinned Settings & Connections Footer (Zero Scroll) */}
        <div className="lb-sidebar-foot-v2">
          <button
            type="button"
            className={`lb-nav-btn ${tab === "settings" ? "active" : ""}`}
            style={
              sidebarCollapsed
                ? { width: 38, alignSelf: "center", justifyContent: "center", padding: "7px 0" }
                : undefined
            }
            onClick={() => openSettings("general")}
            data-testid="lb-nav-settings"
            title="Settings, Connections & Alerts (Cmd/Ctrl + ,)"
          >
            <span className="lb-nav-btn-left">
              <Settings size={15} strokeWidth={1.7} />
              {!sidebarCollapsed && <span>Settings &amp; Apps</span>}
            </span>
            {!sidebarCollapsed ? <span className="lb-nav-badge">⌘,</span> : null}
          </button>

          {!sidebarCollapsed ? (
            <button
              type="button"
              className="lb-mcp-pill"
              onClick={() => openSettings("connections", "mcp")}
              title="Open Local MCP & App Connections inside Settings"
            >
              <span>Local MCP · 18 tools</span>
              <span className="live-dot" />
            </button>
          ) : null}
        </div>
      </aside>

      <div className="lb-main">
        <header className="lb-topbar">
          <button
            type="button"
            className="lb-search-trigger"
            onClick={() => setCmdkOpen(true)}
            aria-label="Open Spotlight search and commands"
            data-testid="lb-spotlight-trigger"
          >
            <span className="lb-search-trigger-left">
              <Search size={14} />
              <span>Search Mercury Brain, notes, meetings, or jump anywhere…</span>
            </span>
            <span className="kbd">⌘K</span>
          </button>

          <div className="lb-topbar-actions">
            {/* Live Proactive Alerts Bell */}
            <button
              type="button"
              className={`alerts-bell-btn${criticalAlerts > 0 ? " has-critical" : unreadAlerts > 0 ? " has-alerts" : ""}`}
              onClick={() => setAlertsOpen((v) => !v)}
              aria-label={`Proactive Alerts (${unreadAlerts} unread)`}
              data-testid="lb-alerts-bell"
              title="Open Mercury Proactive Alerts Center"
            >
              <Bell size={14} />
              {unreadAlerts > 0 ? (
                <span className="alerts-bell-count">{unreadAlerts}</span>
              ) : null}
            </button>

            <button
              type="button"
              className={`chip clickable ${privacy.modelMode === "on_device_only" ? "pousse" : "eclaircie"}`}
              onClick={() => void toggleModelMode()}
              data-testid="lb-model-privacy-toggle"
              title="Toggle server-enforced On-Device Model Lock"
            >
              <Cpu size={12} />
              <span>
                {privacy.modelMode === "on_device_only" ? "On-Device Only" : "Cloud Models Allowed"}
              </span>
            </button>

            {overview ? (
              <button
                type="button"
                className={`chip clickable ${
                  overview.health.score >= 75
                    ? "pousse"
                    : overview.health.score >= 45
                      ? "eclaircie"
                      : ""
                }`}
                onClick={() => navigate("graph")}
                title="Mercury Brain health index"
              >
                Health {overview.health.score}/100
              </button>
            ) : null}

            <button
              type="button"
              className="btn sm"
              onClick={() => void loadOverview(true)}
              disabled={refreshing}
              title="Re-index Markdown files from disk"
            >
              <RefreshCw size={13} />
              <span>{refreshing ? "Syncing…" : "Re-index"}</span>
            </button>

            <button
              type="button"
              className="btn sm"
              onClick={() => setTheme((prev) => (prev === "light" ? "dark" : "light"))}
              aria-label="Toggle color theme"
            >
              {theme === "light" ? <Moon size={13} /> : <Sun size={13} />}
              <span>{theme === "light" ? "Dark" : "Light"}</span>
            </button>
          </div>
        </header>

        <main id="main-content" className={`lb-scroll${isFlushView ? " flush" : ""}`}>
          {loading && !overview ? (
            <div className="panel-card" style={{ maxWidth: 440, margin: "48px auto", textAlign: "center" }}>
              <h2 className="panel-title" style={{ justifyContent: "center" }}>
                Warming up Mercury Brain
              </h2>
              <p style={{ margin: 0, color: "var(--ink-muted)", fontSize: 13 }}>
                Indexing local Markdown notes, meetings, Hindsight ontology, and Hybrid RRF vectors
                in pure Rust.
              </p>
            </div>
          ) : error && !overview ? (
            <div className="panel-card" style={{ maxWidth: 500, margin: "48px auto" }}>
              <h2 className="panel-title">Local Rust engine offline</h2>
              <p style={{ margin: 0, color: "var(--ink-muted)", fontSize: 13 }}>{error}</p>
              <div>
                <button type="button" className="btn primary" onClick={() => void loadOverview(false)}>
                  Retry connection
                </button>
              </div>
            </div>
          ) : overview ? (
            <>
              {tab === "today" && (
                <TodayView
                  overview={overview}
                  enterprise={enterprise}
                  motionMode={motionMode}
                  alertsPayload={alertsPayload}
                  onExecuteAlert={(a) => void handleExecuteAlert(a)}
                  onDismissAlert={(a) => void handleDismissAlert(a)}
                  onOpenAlertsCenter={() => setAlertsOpen(true)}
                  onRefresh={() => void loadOverview(true)}
                  onOpenNote={openNote}
                  onNavigate={navigate}
                  onAskMind={askMindFromAnywhere}
                  say={say}
                />
              )}
              {tab === "brain" && (
                <BrainStudioView
                  overview={overview}
                  enterprise={enterprise}
                  motionMode={motionMode}
                  onOpenNote={openNote}
                  onNavigate={navigate}
                  onAskMind={askMindFromAnywhere}
                  onRefresh={() => void loadOverview(true)}
                  say={say}
                />
              )}
              {tab === "mind" && (
                <MindHomeView
                  overview={overview}
                  enterprise={enterprise}
                  privacy={privacy}
                  onTogglePrivacy={() => void toggleModelMode()}
                  pendingPrompt={pendingAskPrompt}
                  onConsumePendingPrompt={() => setPendingAskPrompt(null)}
                  onRefresh={() => void loadOverview(true)}
                  onOpenNote={openNote}
                  onNavigate={navigate}
                  say={say}
                />
              )}
              {tab === "notes" && (
                <NotesStudio
                  overview={overview}
                  selectedNoteId={selectedNoteId}
                  onSelectNote={setSelectedNoteId}
                  onRefresh={() => void loadOverview(true)}
                  say={say}
                />
              )}
              {tab === "meetings" && (
                <MeetingsView
                  overview={overview}
                  enterprise={enterprise}
                  onRefresh={() => void loadOverview(true)}
                  say={say}
                />
              )}
              {tab === "gateway" && (
                <EnterpriseGatewayView
                  overview={overview}
                  enterprise={enterprise}
                  onEnterpriseChange={setEnterprise}
                  onRefresh={() => void loadOverview(true)}
                  say={say}
                />
              )}
              {tab === "genui" && (
                <GenUiStudio
                  overview={overview}
                  onRefresh={() => void loadOverview(true)}
                  onOpenNote={openNote}
                  onNavigate={(t) => navigate(t === "connect" ? "connections" : t)}
                  say={say}
                />
              )}
              {tab === "graph" && (
                <GraphExplorer
                  overview={overview}
                  motionMode={motionMode}
                  onRefresh={() => void loadOverview(true)}
                  onOpenNote={openNote}
                  say={say}
                />
              )}
              {tab === "tasks" && (
                <TasksBoard
                  overview={overview}
                  onRefresh={() => void loadOverview(true)}
                  say={say}
                />
              )}
              {tab === "orbs" && (
                <OrbsConsole
                  overview={overview}
                  onRefresh={() => void loadOverview(true)}
                  say={say}
                />
              )}
              {tab === "settings" && (
                <SettingsView
                  overview={overview}
                  enterprise={enterprise}
                  privacy={privacy}
                  theme={theme}
                  motionMode={motionMode}
                  initialSection={settingsSection}
                  initialConnectionsTab={settingsConnTab}
                  alertsPayload={alertsPayload}
                  onChangeTheme={setTheme}
                  onChangeMotion={setMotionMode}
                  onPrivacyChange={setPrivacy}
                  onAlertsChange={setAlertsPayload}
                  onOpenOnboarding={() => setShowOnboarding(true)}
                  onNavigateEnterprise={() => navigate("gateway")}
                  onRefresh={() => void loadOverview(true)}
                  say={say}
                />
              )}
            </>
          ) : null}
        </main>
      </div>

      <ProactiveAlertsDrawer
        open={alertsOpen}
        payload={alertsPayload}
        busyId={busyAlertId}
        onClose={() => setAlertsOpen(false)}
        onExecute={(a) => void handleExecuteAlert(a)}
        onSnooze={(a, mins) => void handleSnoozeAlert(a, mins)}
        onDismiss={(a) => void handleDismissAlert(a)}
        onRestore={() => void handleRestoreAlerts()}
        onRefresh={() => void refreshAlerts()}
        onOpenAlertSettings={() => {
          setAlertsOpen(false);
          openSettings("alerts");
        }}
      />

      <CommandPalette
        open={cmdkOpen}
        onClose={() => setCmdkOpen(false)}
        onSelectHit={openSearchHit}
        onNavigate={navigate}
        onQuickAsk={askMindFromAnywhere}
        onQuickCapture={(text) => void quickCaptureFromPalette(text)}
        onToggleTheme={() => setTheme((prev) => (prev === "light" ? "dark" : "light"))}
        onTogglePrivacy={() => void toggleModelMode()}
        theme={theme}
        onDeviceOnly={privacy.modelMode === "on_device_only"}
      />

      {toast ? (
        <div className="toast" role="status" aria-live="polite">
          {toast}
        </div>
      ) : null}
    </div>
  );
}
