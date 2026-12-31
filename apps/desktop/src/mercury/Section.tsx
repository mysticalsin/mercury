import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import {
  changePrivacy as savePrivacy,
  client,
  type EnterpriseStatus,
  type PrivacySettings,
  type ProactiveAlert,
  type ProactiveAlertsPayload,
  type VaultOverview,
} from "./api/client";
import { offered, runsTheCompany } from "../place";
import { DropOrb } from "./components/DropOrb";
import { openFolder } from "./kept";
import { type BrainMotionMode, type Place, places } from "./places";
import type { OneTask } from "./views/TasksBoard";

const AlertsView = lazy(() => import("./views/AlertsView").then((m) => ({ default: m.AlertsView })));
const BrainStudioView = lazy(() => import("./views/BrainStudioView").then((m) => ({ default: m.BrainStudioView })));
const ConnectionsView = lazy(() => import("./views/ConnectionsView").then((m) => ({ default: m.ConnectionsView })));
const EnterpriseGatewayView = lazy(() => import("./views/EnterpriseGatewayView").then((m) => ({ default: m.EnterpriseGatewayView })));
const GenUiStudio = lazy(() => import("./views/GenUiStudio").then((m) => ({ default: m.GenUiStudio })));
const GraphExplorer = lazy(() => import("./views/GraphExplorer").then((m) => ({ default: m.GraphExplorer })));
const MeetingsView = lazy(() => import("./views/MeetingsView").then((m) => ({ default: m.MeetingsView })));
const MindHomeView = lazy(() => import("./views/MindHomeView").then((m) => ({ default: m.MindHomeView })));
const ModelsView = lazy(() => import("./views/ModelsView").then((m) => ({ default: m.ModelsView })));
const NotesStudio = lazy(() => import("./views/NotesStudio").then((m) => ({ default: m.NotesStudio })));
const OrbsConsole = lazy(() => import("./views/OrbsConsole").then((m) => ({ default: m.OrbsConsole })));
const SignInView = lazy(() => import("./views/SignInView").then((m) => ({ default: m.SignInView })));
const TasksBoard = lazy(() => import("./views/TasksBoard").then((m) => ({ default: m.TasksBoard })));
const RecallView = lazy(() => import("./views/RecallView").then((m) => ({ default: m.RecallView })));
const TemporaryShares = lazy(() => import("./views/TemporaryShares").then((m) => ({ default: m.TemporaryShares })));
const TodayView = lazy(() => import("./views/TodayView").then((m) => ({ default: m.TodayView })));
const WritingStyleView = lazy(() => import("./views/WritingStyleView").then((m) => ({ default: m.WritingStyleView })));
const VaultView = lazy(() => import("./views/VaultView").then((m) => ({ default: m.VaultView })));

/** What the shell lends the section. */
export interface Host {
  say: (message: string) => void;
  go: (route: string) => void;
  /** Put the open note or meeting in the address without leaving the page. */
  open: (id: string | null) => void;
  alerts: (payload: ProactiveAlertsPayload) => void;
  /** Offers to download a speech model, which dictation needs. */
  speechSetup: () => void;
  /** The agents' schedules, which Automations lists beside its own. */
  schedules?: () => { id: string; name: string; who: string; state: string }[];
  openSchedule?: (id: string) => void;
  /** Every task wherever it is written, and a change to one, written where it is. */
  tasks?: () => Promise<OneTask[]>;
  setTask?: (change: { key: string; version: string; status?: string; due?: string }) => Promise<unknown>;
  openTodo?: (id: string) => void;
  /** The small form of a task of the Tasks page. `saved` runs after each change. */
  editTask?: (task: { id: string; version?: string; title: string; due: string; owner: string; priority: string }, saved: () => void) => void;
  /** Opens a new schedule of an agent with these words. `done` runs once it is saved and says whether it is on. */
  /** One thing asked about a meeting: `brief`, `followup`, `preview`, `share` and the like. */
  meeting?: (op: string, data: unknown) => Promise<unknown>;
  openThread?: (agent: string, thread: string) => void;
  openRecord?: (id: string) => void;
  openKnowledge?: (source: string) => void;
  handOver?: (plan: { name: string; prompt: string; timing: string }, done: (enabled: boolean) => Promise<void> | void) => void;
}

const FLUSH = ["notes", "meetings", "graph/brain", "graph/ask"];
const ITEM = "open:";
const PAGES = new Set<string>(Object.values(places));

function savedMotion(): BrainMotionMode {
  const saved = localStorage.getItem("mercury:motion");
  return saved === "high" || saved === "reduced" ? saved : "balanced";
}

const reason = (error: unknown, fallback: string) =>
  error instanceof Error ? error.message : fallback;

export function Section({ view, sub, host }: { view: string; sub: string; host: Host }) {
  const { say } = host;
  const [overview, setOverview] = useState<VaultOverview | null>(null);
  const [enterprise, setEnterprise] = useState<EnterpriseStatus | null>(null);
  const [privacy, setPrivacy] = useState<PrivacySettings | null>(null);
  const [alerts, setAlerts] = useState<ProactiveAlertsPayload | null>(null);
  const [busyAlert, setBusyAlert] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [prompt, setPrompt] = useState<string | null>(null);
  /** The meeting the next question is about. */
  const [about, setAbout] = useState<string | null>(null);
  const [motion, setMotion] = useState(savedMotion);

  const page = PAGES.has(`${view}/${sub}`) ? `${view}/${sub}` : view;
  const item = sub.startsWith(ITEM) ? sub.slice(ITEM.length) : null;

  const showAlerts = useCallback(
    (payload: ProactiveAlertsPayload) => {
      setAlerts(payload);
      host.alerts(payload);
    },
    [host],
  );
  const loaded = useRef(false);
  const refresh = useCallback(async () => {
    try {
      const [data, status, settings, payload] = await Promise.all([
        client.overview(),
        client.enterpriseStatus().catch(() => null),
        client.privacy(),
        client.alerts().catch(() => null),
      ]);
      setOverview(data);
      if (status) setEnterprise(status);
      setPrivacy(settings);
      if (payload) showAlerts(payload);
      setError(null);
      loaded.current = true;
    } catch (ex) {
      const message = reason(ex, "Couldn’t read your vault.");
      setError(message);
      // Before the first answer the page itself says so.
      if (loaded.current) host.say(message);
    }
  }, [host, showAlerts]);

  // Another editor may change the folder while a page is open. Nothing is asked while the window is hidden.
  useEffect(() => {
    let seen: number | undefined;
    let asking = false;
    const look = () => {
      if (asking || document.visibilityState === "hidden") return;
      asking = true;
      client
        .changes()
        .then(({ revision }) => {
          if (seen !== undefined && revision !== seen) void refresh();
          seen = revision;
        })
        // The page says for itself when the vault cannot be read.
        .catch(() => {})
        .finally(() => (asking = false));
    };
    look();
    const timer = window.setInterval(look, 1000);
    return () => window.clearInterval(timer);
  }, [refresh]);

  // Agents and connectors write to the vault too, so each page starts from fresh data.
  useEffect(() => {
    void refresh();
  }, [refresh, page]);
  // The question about cloud models is answered outside this section.
  useEffect(() => {
    const again = () => void refresh();
    window.addEventListener("mercury-privacy-chosen", again);
    return () => window.removeEventListener("mercury-privacy-chosen", again);
  }, [refresh]);

  const go = (place: Place) => host.go(places[place]);
  const openNote = (id: string) => host.go(`notes/${ITEM}${encodeURIComponent(id)}`);
  const ask = (text: string) => {
    setPrompt(text);
    go("mind");
  };

  const changePrivacy = async (patch: Partial<PrivacySettings>, done: string) => {
    if (!privacy) return;
    try {
      const saved = await savePrivacy(patch);
      setPrivacy(saved.privacy);
      say(done);
    } catch (ex) {
      say(reason(ex, "Couldn’t save the setting."));
    }
  };
  const toggleLock = () =>
    privacy?.managed
      ? say("Set by your organization")
      : privacy?.modelMode === "on_device_only"
      ? void changePrivacy({ modelMode: "cloud_enabled" }, "Cloud models are allowed")
      : void changePrivacy({ modelMode: "on_device_only" }, "On-device only is on");

  const runAlert = async (alert: ProactiveAlert) => {
    const { actionKind, targetId, secondaryId } = alert;
    setBusyAlert(alert.id);
    try {
      if (actionKind === "complete_task" && targetId) {
        await client.patchTask(targetId, { status: "done" });
        say(`Completed “${alert.title}”`);
        await refresh();
      } else if (actionKind === "link_mention" && targetId && secondaryId) {
        await client.linkMention(targetId, secondaryId);
        say("Linked the two notes");
        await refresh();
      } else if (actionKind === "prep_meeting") {
        ask(`Prepare a short briefing for “${secondaryId || alert.title}”: decisions, open risks and next steps.`);
      } else if (actionKind === "open_note" && targetId) openNote(targetId);
      else if (actionKind === "open_graph") go("graph");
      else if (actionKind === "open_task") go("tasks");
      else go(targetId === "mac" || targetId === "mcp" ? targetId : "connections");
    } catch (ex) {
      say(reason(ex, "Couldn’t finish that action."));
    } finally {
      setBusyAlert(null);
    }
  };
  const changeAlert = async (
    alert: ProactiveAlert,
    change: () => Promise<{ alerts: ProactiveAlertsPayload }>,
    done: string,
  ) => {
    setBusyAlert(alert.id);
    try {
      showAlerts((await change()).alerts);
      say(done);
    } catch (ex) {
      say(reason(ex, "Couldn’t change the alert."));
    } finally {
      setBusyAlert(null);
    }
  };

  if (!overview || !privacy) {
    if (!error) return <p role="status" className="mind-note">Reading your vault…</p>;
    return (
      <div role="alert" className="mind-note">
        <h2>Couldn’t read your vault</h2>
        <p>{error}</p>
        <button type="button" className="btn" onClick={() => void refresh()}>
          Retry
        </button>
      </div>
    );
  }

  openFolder(overview.workspace_path);
  const shared = { overview, onRefresh: refresh, say };
  const body = () => {
    switch (page) {
      case "notes/vault":
        return <VaultView {...shared} />;
      case "notes/style":
        return offered("fieldGuide") ? <WritingStyleView {...shared} onOpenNote={openNote} /> : <VaultView {...shared} />;
      case "tasks/today":
        return <TodayView {...shared} motionMode={motion} onOpenNote={openNote} onNavigate={go} onAskMind={ask} host={host} />;
      case "graph/recall":
        return <RecallView overview={overview} onOpenNote={openNote} onAskMind={ask} go={host.go} />;
      case "connections/shares":
        if (offered("fieldGuide")) return <TemporaryShares notes={overview.notes} say={say} />;
        return <ConnectionsView initialSection="oauth" onOpenSettings={() => go("signIn")} onRefresh={refresh} say={say} />;
      case "meetings":
        return (
          <MeetingsView
            {...shared}
            enterprise={enterprise}
            onSetupSpeech={host.speechSetup}
            openId={item}
            onOpen={host.open}
            onAsk={(id) => {
              setAbout(id);
              go("mind");
            }}
            onModels={() => go("models")}
            host={host}
          />
        );
      case "tasks":
        return <TasksBoard {...shared} host={host} />;
      case "graph":
        return <GraphExplorer {...shared} motionMode={motion} onOpenNote={openNote} go={host.go} />;
      case "graph/brain":
        return (
          <BrainStudioView
            {...shared}
            enterprise={enterprise}
            motionMode={motion}
            onChangeMotion={(mode) => {
              localStorage.setItem("mercury:motion", mode);
              setMotion(mode);
            }}
            onOpenNote={openNote}
            onNavigate={go}
            go={host.go}
            onAskMind={ask}
          />
        );
      case "graph/ask":
        return (
          <MindHomeView
            {...shared}
            enterprise={enterprise}
            privacy={privacy}
            onTogglePrivacy={toggleLock}
            pendingPrompt={prompt}
            onConsumePendingPrompt={() => setPrompt(null)}
            about={about}
            onLeaveAbout={() => setAbout(null)}
            onOpenNote={openNote}
            onNavigate={go}
            go={host.go}
          />
        );
      case "graph/canvas":
        return <GenUiStudio {...shared} onOpenNote={openNote} go={host.go} />;
      case "automations":
        return <OrbsConsole {...shared} host={host} />;
      case "automations/alerts":
        return (
          <AlertsView
            payload={alerts}
            busyId={busyAlert}
            onExecute={(alert) => void runAlert(alert)}
            onSnooze={(alert) =>
              void changeAlert(alert, () => client.snoozeAlert(alert.id, 240), "Snoozed for 4 hours")
            }
            onDismiss={(alert) =>
              void changeAlert(alert, () => client.dismissAlert(alert.id), "Alert dismissed")
            }
            onChange={showAlerts}
            say={say}
          />
        );
      case "connections/models":
        return (
          <ModelsView privacy={privacy} onToggleLock={toggleLock} say={say} />
        );
      case "connections/sign-in":
        return runsTheCompany() ? <SignInView say={say} /> : <p className="mind-note">The owner of the server sets up sign-ins for everybody.</p>;
      case "connections":
      case "connections/mac":
      case "connections/mcp":
        return (
          <ConnectionsView
            initialSection={sub === "mac" || sub === "mcp" ? sub : "oauth"}
            onOpenSettings={() => go("signIn")}
            onRefresh={refresh}
            say={say}
          />
        );
      case "enterprise":
        return (
          <EnterpriseGatewayView {...shared} enterprise={enterprise} onEnterpriseChange={setEnterprise} />
        );
      default:
        return <NotesStudio {...shared} selectedNoteId={item} onSelectNote={host.open} />;
    }
  };
  // Another vault folder starts every page afresh.
  return (
    <div key={overview.workspace_path} className={`lb-scroll${FLUSH.includes(page) ? " flush" : ""}`}>
      <Suspense fallback={<p role="status" className="mind-note">Loading view…</p>}>
        {body()}
      </Suspense>
      <DropOrb onRefresh={refresh} onAskMind={ask} onOpenNote={openNote} say={say} />
    </div>
  );
}
