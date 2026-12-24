import {
  Check,
  Copy,
  ExternalLink,
  HardDrive,
  KeyRound,
  Pause,
  Play,
  Plus,
  RefreshCw,
  Server,
  Settings,
  Shield,
  Trash2,
  Zap,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import {
  changePrivacy,
  client,
  type ConnectStatus,
  type ConnectorDescriptor,
  type CustomMcpServer,
  type OAuthProviderView,
  type PrivacySettings,
} from "../api/client";
import { offered, onServer, runsTheCompany } from "../../place";
import { tabKeys } from "../tabs";
import { AppBrandTile } from "../components/BrandIcons";
import { count, plain } from "../words";
import { OutsideTools } from "./OutsideTools";
import { FailedCopies, KeptCopies } from "./SourceCopies";

interface ConnectionsViewProps {
  onRefresh: () => void;
  onOpenSettings?: () => void;
  initialSection?: "oauth" | "mac" | "mcp";
  say: (msg: string) => void;
}

type SectionTab = "oauth" | "mac" | "mcp";

function formatPlatform(os: string): string {
  if (os === "macos") return "macOS";
  if (os === "linux") return "Linux";
  if (os === "windows") return "Windows";
  return os;
}

const lapsed = /sign[- ]?in|reconnect|connect it again/i;

/** Disconnect, asking first what becomes of the copies. Keeping them is the first choice. */
function Leave({ copies, title, onLeave }: { copies: number; title: string; onLeave: (purge: boolean) => void }) {
  const [asking, setAsking] = useState(false);
  const many = `${copies} ${copies === 1 ? "copy" : "copies"}`;
  const answer = (purge: boolean) => {
    setAsking(false);
    onLeave(purge);
  };
  if (!asking) {
    return (
      <button
        type="button"
        className="btn ghost sm"
        style={{ marginLeft: "auto" }}
        onClick={() => (copies > 0 ? setAsking(true) : answer(false))}
        title={title}
      >
        <Trash2 size={12} /> Disconnect
      </button>
    );
  }
  return (
    <div role="group" aria-label="What becomes of the copies" style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
      <span style={{ fontSize: 12, width: "100%" }}>Mercury holds {many} from here.</span>
      <button type="button" className="btn pousse sm" autoFocus onClick={() => answer(false)}>
        Keep the {many}
      </button>
      <button type="button" className="btn sm" onClick={() => answer(true)}>
        Remove the {many}
      </button>
      <button type="button" className="btn ghost sm" onClick={() => setAsking(false)}>
        Cancel
      </button>
    </div>
  );
}

export function ConnectionsView({
  onRefresh,
  onOpenSettings,
  initialSection = "oauth",
  say,
}: ConnectionsViewProps) {
  // Apps of this computer have no tab where there is no computer of the person's own.
  const reachable = (tab: SectionTab): SectionTab => (tab === "mac" && !offered("macApps") ? "oauth" : tab);
  const [section, setSection] = useState<SectionTab>(reachable(initialSection));
  useEffect(() => {
    setSection(reachable(initialSection));
  }, [initialSection]);
  const [oauthProviders, setOauthProviders] = useState<OAuthProviderView[]>([]);
  const [connectingProvider, setConnectingProvider] = useState<string | null>(null);
  const [syncingOAuth, setSyncingOAuth] = useState<string | null>(null);
  const [setupFamily, setSetupFamily] = useState<{ family: string; label: string; redirectUri: string } | null>(null);
  const [setupClientId, setSetupClientId] = useState("");
  const [setupClientSecret, setSetupClientSecret] = useState("");
  const [savingSetup, setSavingSetup] = useState(false);

  const [connectors, setConnectors] = useState<ConnectorDescriptor[]>([]);
  const [platform, setPlatform] = useState("macos");
  const [loadError, setLoadError] = useState<string | null>(null);
  // Only what the person typed. Reading the connectors again must not replace it.
  const [pathDrafts, setPathDrafts] = useState<Record<string, string>>({});
  const [chatDrafts, setChatDrafts] = useState<Record<string, string>>({});
  const pathOf = (c: ConnectorDescriptor) =>
    pathDrafts[c.id] ?? (c.id === "feeds" ? c.watchedFolders.join("\n") : (c.effectivePath ?? c.defaultPath ?? ""));
  const chatsOf = (c: ConnectorDescriptor) => chatDrafts[c.id] ?? c.selectedChats.join(", ");
  const forgetDrafts = (id: string) => {
    setPathDrafts(({ [id]: _, ...others }) => others);
    setChatDrafts(({ [id]: _, ...others }) => others);
  };
  const [syncingId, setSyncingId] = useState<string | null>(null);

  const [customServers, setCustomServers] = useState<CustomMcpServer[]>([]);
  const [copyCounts, setCopyCounts] = useState<Record<string, number>>({});

  // Undefined until the server has said, null if it could not be read. The switch works only once it is read.
  const [privacy, setPrivacy] = useState<PrivacySettings | null>();

  const [status, setStatus] = useState<ConnectStatus | null>(null);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [installingId, setInstallingId] = useState<string | null>(null);
  const [mcpToolNames, setMcpToolNames] = useState<string[] | null>(null);
  const pollRef = useRef<number | null>(null);

  const load = async (done?: string) => {
    // Read on its own, so that another failure on this page does not leave the switch off.
    void client.privacy().then(setPrivacy, () => setPrivacy((now) => now ?? null));
    try {
      const [oauthRes, connRes, mcpRes, stRes] = await Promise.all([
        client.oauthProviders().catch(() => ({ providers: [], apps: { families: [] } })),
        offered("macApps") ? client.connectors() : { connectors: [], platform: "server" },
        client.customMcpList(),
        offered("assistants") ? client.connectStatus() : null,
      ]);
      setLoadError(null);
      void client.copyCounts().then((r) => setCopyCounts(r.counts ?? {}), () => setCopyCounts({}));
      setOauthProviders(oauthRes.providers);
      setConnectors(connRes.connectors);
      setPlatform(connRes.platform);
      setCustomServers(mcpRes.servers);
      setStatus(stRes);
      if (done) say(done);
    } catch (ex) {
      const msg = ex instanceof Error ? ex.message : "Could not load Connections";
      setLoadError(msg);
      say(msg);
    }
  };

  useEffect(() => {
    void load();
    const onMsg = (ev: MessageEvent) => {
      if (ev.data && typeof ev.data === "object" && ev.data.type === "mercury:oauth:complete") {
        void load();
        onRefresh();
      }
    };
    window.addEventListener("message", onMsg);
    return () => {
      window.removeEventListener("message", onMsg);
      if (pollRef.current) window.clearInterval(pollRef.current);
    };
  }, []);

  const startBrowserOAuth = async (p: OAuthProviderView) => {
    if (!p.readyForOneClick) {
      if (!runsTheCompany()) return say(`The owner of the server has to set up ${p.category} sign-in first.`);
      setSetupFamily({ family: p.family, label: p.category, redirectUri: p.redirectUri });
      return;
    }
    setConnectingProvider(p.id);
    try {
      const res = await client.oauthStart(p.id, true);
      if (!res.launchedBrowser) {
        window.open(res.authorizeUrl, "_blank", "noopener,noreferrer");
      }
      say(`Opened the ${p.name} sign-in in your browser. Waiting for you to finish.`);
      // Poll for browser OAuth callback completion for up to 2 minutes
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
            say(`Connected ${p.name}${nowConn.accountEmail ? ` (${nowConn.accountEmail})` : ""} . Mercury is copying your items.`);
            onRefresh();
          } else if (ticks > 60) {
            if (pollRef.current) window.clearInterval(pollRef.current);
            pollRef.current = null;
            setConnectingProvider(null);
            say(`${p.name} is not connected yet. Open the sign-in page again to finish.`);
          }
        } catch {
          // keep polling
        }
      }, 2000);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : `Could not start ${p.name} browser sign-in`);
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
      say(`Saved the ${setupFamily.label} client ID. Press Connect to sign in.`);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save the client ID");
    } finally {
      setSavingSetup(false);
    }
  };

  const syncOAuthOne = async (p: OAuthProviderView) => {
    setSyncingOAuth(p.id);
    try {
      const res = await client.oauthSync(p.id);
      say(res.report.message);
      await load();
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : `Sync failed for ${p.name}`);
      await load();
    } finally {
      setSyncingOAuth(null);
    }
  };

  const toggleOAuthPause = async (p: OAuthProviderView) => {
    try {
      await client.oauthUpdate(p.id, { paused: !p.paused });
      say(p.paused ? `Resumed ${p.name}` : `Paused ${p.name}`);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not change the connection");
    }
  };

  const disconnectOAuthOne = async (p: OAuthProviderView, purgeCopies: boolean) => {
    try {
      const res = await client.oauthDisconnect(p.id, purgeCopies);
      setOauthProviders(res.providers);
      say(
        purgeCopies
          ? `Disconnected ${p.name}. Removed its sign-in and ${count(res.removedCopies, "copied item")}.`
          : `Disconnected ${p.name} and removed its sign-in. Its copies are kept.`,
      );
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Disconnect failed");
    }
  };

  const syncOne = async (c: ConnectorDescriptor) => {
    setSyncingId(c.id);
    try {
      const customPath = pathOf(c).trim();
      const chats = chatsOf(c)
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean);
      if (c.id === "imessage" || c.id === "whatsapp") {
        await client.updateConnector(c.id, { selectedChats: chats, customPath });
      } else if (c.id === "local_folders" && customPath) {
        await client.updateConnector(c.id, { watchedFolders: [customPath], customPath });
      }
      if (c.id === "feeds") {
        await client.updateConnector(c.id, { watchedFolders: customPath.split(/\s+/).filter(Boolean) });
      }
      const res = await client.syncConnector(c.id, c.id === "feeds" ? undefined : customPath || undefined);
      say(res.report.message);
      await load();
      forgetDrafts(c.id);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : `Sync failed for ${c.name}`);
      await load();
    } finally {
      setSyncingId(null);
    }
  };

  const togglePause = async (c: ConnectorDescriptor) => {
    try {
      await client.updateConnector(c.id, { paused: !c.paused });
      say(c.paused ? `Resumed ${c.name}` : `Paused ${c.name}. Copied items are kept.`);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not change the connection");
    }
  };

  const disconnectOne = async (c: ConnectorDescriptor, purge: boolean) => {
    try {
      const res = await client.disconnectConnector(c.id, purge);
      say(
        purge
          ? `Disconnected ${c.name} and removed ${count(res.removedCopies, "copy", "copies")}. The originals were not changed.`
          : `Disconnected ${c.name}. Its copies are kept.`,
      );
      await load();
      forgetDrafts(c.id);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Disconnect failed");
    }
  };

  const moveCustomMcp = async (server: CustomMcpServer) => {
    try {
      const res = await client.moveCustomMcp(server.id);
      say(
        res.signIn
          ? `${server.name} is in Settings, Connections, waiting for you to sign in there. Remove it here once that is done.`
          : `${server.name} is now in Settings, Connections. Choose there which agents may use it.`,
      );
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not move the server");
    }
  };

  const removeCustomMcp = async (id: string) => {
    try {
      await client.deleteCustomMcp(id);
      say("Removed the server");
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not remove server");
    }
  };

  const toggleSafeMcp = async () => {
    if (!privacy) return;
    try {
      const res = await changePrivacy({ mcpSafeAppendOnly: !privacy.mcpSafeAppendOnly });
      setPrivacy(res.privacy);
      say(
        res.privacy.mcpSafeAppendOnly
          ? "Assistants can no longer change existing notes or tasks"
          : "Assistants can now change existing notes and tasks, if their access allows it",
      );
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not update privacy setting");
    }
  };

  const copyText = async (id: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedId(id);
      setTimeout(() => setCopiedId(null), 1600);
      say("Copied to clipboard");
    } catch {
      say("Select and copy manually");
    }
  };

  const installClient = async (clientId: string) => {
    setInstallingId(clientId);
    try {
      const res = await client.installClient(clientId);
      say(res.message);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not add Mercury to the app");
    } finally {
      setInstallingId(null);
    }
  };

  const showMcpTools = async () => {
    try {
      setMcpToolNames((await client.mcpTools()).tools.map((t) => t.name));
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "The tools could not be listed.");
    }
  };

  const connectedOAuthCount = oauthProviders.filter((p) => p.connected).length;

  return (
    <div className="lb-page" data-testid="lb-connections-view">
        <header className="view-header">
          <div>
            <h1>Connections</h1>
            <p className="view-header-sub">
              {offered("macApps")
                ? "Copy items from your online accounts and Mac apps into Mercury, and let AI apps on this computer search them. Sign-ins are kept in the macOS Keychain."
                : "Copy items from your online accounts into Mercury. Sign-ins are kept sealed on the server."}
            </p>
          </div>
          <div className="view-header-actions">
            <div className="seg-tabs" role="tablist" onKeyDown={tabKeys} aria-label="Kinds of connection">
              <button
                type="button"
                role="tab"
                aria-selected={section === "oauth"}
                tabIndex={section === "oauth" ? 0 : -1}
                className={`seg-tab ${section === "oauth" ? "active" : ""}`}
                onClick={() => setSection("oauth")}
              >
                Online accounts ({connectedOAuthCount}/{oauthProviders.length})
              </button>
              {offered("macApps") ? (
                <button
                  type="button"
                  role="tab"
                  aria-selected={section === "mac"}
                  tabIndex={section === "mac" ? 0 : -1}
                  className={`seg-tab ${section === "mac" ? "active" : ""}`}
                  onClick={() => setSection("mac")}
                >
                  On this Mac ({connectors.length})
                </button>
              ) : null}
              <button
                type="button"
                role="tab"
                aria-selected={section === "mcp"}
                tabIndex={section === "mcp" ? 0 : -1}
                className={`seg-tab ${section === "mcp" ? "active" : ""}`}
                onClick={() => setSection("mcp")}
              >
                {offered("assistants") || onServer() ? "AI apps" : "Tool servers"}
              </button>
            </div>
            {onOpenSettings && runsTheCompany() ? (
              <button type="button" className="btn sm" onClick={onOpenSettings}>
                <Settings size={13} /> Sign-in setup
              </button>
            ) : null}
            <button type="button" className="btn sm" onClick={() => void load("Connections checked")}>
              <RefreshCw size={13} /> Refresh
            </button>
          </div>
        </header>

      {loadError ? (
        <div className="panel-card" style={{ borderColor: "var(--danger-border)" }}>
          <div className="panel-head">
            <strong style={{ color: "var(--danger)" }}>Could not load connections</strong>
            <button type="button" className="btn sm" onClick={() => void load()}>
              Retry
            </button>
          </div>
          <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>{loadError}</p>
        </div>
      ) : null}

      {/* SECTION 1: REAL BROWSER OAUTH 2.0 + PKCE ACCOUNTS */}
      {section === "oauth" ? (
        <section style={{ display: "flex", flexDirection: "column", gap: 12 }}>
          <div className="panel-head">
            <h2 className="panel-title">Online accounts</h2>
            <span className="chip pousse">
              <Shield size={11} /> Mercury only reads from these accounts
            </span>
          </div>

          {setupFamily ? (
            <div className="panel-card" style={{ borderColor: "var(--pousse-border)" }} data-testid="lb-oauth-quick-setup">
              <div className="panel-head">
                <h3 className="panel-title" style={{ fontSize: 15 }}>
                  <KeyRound size={15} /> Set up {setupFamily.label} sign-in (once)
                </h3>
                <button type="button" className="btn ghost sm" onClick={() => setSetupFamily(null)}>
                  Close
                </button>
              </div>
              <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
                {setupFamily.label} needs a desktop client ID before you can sign in. Ask your IT team for one,
                or for a sign-in service and add it under Sign-in setup. The redirect address to register is{" "}
                <code>{setupFamily.redirectUri}</code>
              </p>
              <div className="fields">
                <label className="field">
                  <span className="field-label">Client ID</span>
                  <input
                    type="text"
                    className="input"
                    spellCheck={false}
                    placeholder="Paste the client ID"
                    value={setupClientId}
                    onChange={(e) => setSetupClientId(e.target.value)}
                  />
                </label>
                <label className="field">
                  <span className="field-label">Client secret (optional, kept in the Keychain)</span>
                  <input
                    type="password"
                    className="input"
                    spellCheck={false}
                    placeholder="Leave empty if you were not given one"
                    value={setupClientSecret}
                    onChange={(e) => setSetupClientSecret(e.target.value)}
                  />
                </label>
                <button
                  type="button"
                  className="btn pousse"
                  disabled={savingSetup || !setupClientId.trim()}
                  onClick={() => void saveQuickOAuthSetup()}
                >
                  {savingSetup ? "Saving…" : "Save client ID"}
                </button>
              </div>
            </div>
          ) : null}

          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(min(300px, 100%), 1fr))", gap: 12 }}>
            {oauthProviders.map((p) => {
              const isWaiting = connectingProvider === p.id || p.pendingBrowserAuth;
              return (
                <article
                  key={p.id}
                  className={`panel-card orb-card connector-card${p.connected ? " connected" : ""}`}
                  data-testid={`lb-oauth-${p.id}`}
                >
                  <div className="oauth-card-head">
                    <div style={{ display: "flex", gap: 11, alignItems: "center", minWidth: 0 }}>
                      <AppBrandTile id={p.id} size={42} connected={p.connected} />
                      <div style={{ minWidth: 0 }}>
                        <div style={{ fontFamily: "var(--font-display)", fontSize: 15, fontWeight: 600 }}>
                          {p.name}
                        </div>
                        <div style={{ fontSize: 11.5, color: "var(--ink-muted)", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                          {p.connected
                            ? p.accountEmail || p.accountName || "Connected"
                            : p.category}
                        </div>
                      </div>
                    </div>
                    <span className={`chip ${p.connected ? "pousse" : isWaiting ? "eclaircie" : ""}`} style={{ flexShrink: 0 }}>
                      {p.connected
                        ? count(p.syncedCount, "item")
                        : isWaiting
                          ? "Waiting in browser…"
                          : p.readyForOneClick
                            ? "Ready to connect"
                            : "Needs setup"}
                    </span>
                  </div>

                  <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)", lineHeight: 1.45 }}>
                    {p.description}
                  </p>

                  {p.connected && p.restarted ? (
                    <p style={{ margin: 0, fontSize: 12 }}>The first copy was not complete after a day, so Mercury started it again.</p>
                  ) : null}
                  {p.connected ? <FailedCopies account={p} say={say} onChange={() => void load()} /> : null}
                  {!p.connected && copyCounts[p.id] ? (
                    <KeptCopies source={p.id} name={p.name} kept={copyCounts[p.id]} say={say} onChange={() => void load()} />
                  ) : null}

                  {p.lastSyncAt ? (
                    <div style={{ fontSize: 11, fontFamily: "var(--font-mono)", color: "var(--ink-muted)" }}>
                      Last sync: {new Date(p.lastSyncAt).toLocaleString()} ·{" "}
                      {p.syncIntervalMins === 0 ? "only when you press Sync now" : `every ${p.syncIntervalMins} minutes`}
                    </div>
                  ) : null}

                  {p.lastError ? (
                    <div style={{ fontSize: 11.5, color: "var(--danger)" }}>{p.lastError}</div>
                  ) : null}

                  <div className="orb-card-footer">
                    <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                      {p.connected ? (
                        <>
                          <button
                            type="button"
                            className="btn pousse sm"
                            disabled={syncingOAuth === p.id || p.paused}
                            onClick={() => void syncOAuthOne(p)}
                          >
                            <RefreshCw size={12} /> {syncingOAuth === p.id ? "Syncing…" : "Sync now"}
                          </button>
                          <button type="button" className="btn sm" onClick={() => void toggleOAuthPause(p)}>
                            {p.paused ? <Play size={12} /> : <Pause size={12} />} {p.paused ? "Resume" : "Pause"}
                          </button>
                          {p.lastError && lapsed.test(p.lastError) ? (
                            <button type="button" className="btn pousse sm" onClick={() => void startBrowserOAuth(p)}>
                              <ExternalLink size={12} /> Reconnect
                            </button>
                          ) : null}
                          <Leave
                            copies={p.syncedCount}
                            title="Removes the sign-in. Your account is not changed."
                            onLeave={(purge) => void disconnectOAuthOne(p, purge)}
                          />
                        </>
                      ) : (
                        <button
                          type="button"
                          className="btn pousse sm"
                          onClick={() => void startBrowserOAuth(p)}
                        >
                          <ExternalLink size={12} />
                          {isWaiting
                            ? "Open the sign-in page again"
                            : `Connect ${p.name}`}
                        </button>
                      )}
                    </div>
                  </div>
                </article>
              );
            })}
          </div>
        </section>
      ) : null}

      {/* SECTION 2: ON THIS MAC */}
      {section === "mac" ? (
        <section style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          <div className="panel-head">
            <h2 className="panel-title">On this Mac ({connectors.length})</h2>
            <span className="chip">
              <HardDrive size={11} /> {formatPlatform(platform)} · originals are never changed
            </span>
          </div>

          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(min(300px, 100%), 1fr))", gap: 12 }}>
            {connectors.map((c) => (
              <article
                key={c.id}
                className={`panel-card orb-card connector-card${c.syncedCount > 0 || c.detectedOnDisk ? " connected" : ""}`}
                data-testid={`lb-connector-${c.id}`}
              >
                <div className="oauth-card-head">
                  <div style={{ display: "flex", gap: 11, alignItems: "center", minWidth: 0 }}>
                    <AppBrandTile id={c.id} size={40} connected={c.syncedCount > 0 || c.detectedOnDisk} />
                    <div style={{ minWidth: 0 }}>
                      <div style={{ fontFamily: "var(--font-display)", fontSize: 15, fontWeight: 600 }}>
                        {c.name}
                      </div>
                      <div style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>
                        Mercury reads only
                      </div>
                    </div>
                  </div>
                  <div style={{ display: "flex", gap: 5, flexShrink: 0 }}>
                    {c.syncedCount > 0 ? <span className="chip pousse">{count(c.syncedCount, "item")}</span> : null}
                    <span className={`chip ${c.detectedOnDisk ? "pousse" : ""}`}>
                      {c.paused
                        ? "Paused"
                        : c.detectedOnDisk
                          ? "Found"
                          : c.requiresFda && platform === "macos"
                            ? "Needs Full Disk Access"
                            : c.id === "feeds"
                            ? "Add an address"
                            : "Choose a location"}
                    </span>
                  </div>
                </div>

                <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>{c.description}</p>

                {c.id === "feeds" ? (
                  <label className="field">
                    <span className="field-label">Feed addresses, one on each line</span>
                    <textarea
                      className="input"
                      rows={3}
                      spellCheck={false}
                      aria-label={`${c.name} addresses`}
                      value={pathOf(c)}
                      onChange={(e) => setPathDrafts((prev) => ({ ...prev, [c.id]: e.target.value }))}
                    />
                  </label>
                ) : (
                  <label className="field">
                    <span className="field-label">File or folder location</span>
                    <input
                      type="text"
                      className="input"
                      spellCheck={false}
                      aria-label={`${c.name} path`}
                      placeholder={c.defaultPath ?? "Paste the location"}
                      value={pathOf(c)}
                      onChange={(e) => setPathDrafts((prev) => ({ ...prev, [c.id]: e.target.value }))}
                    />
                  </label>
                )}

                {c.id === "imessage" || c.id === "whatsapp" ? (
                  <label className="field">
                    <span className="field-label">Only these chats (optional)</span>
                    <input
                      type="text"
                      className="input"
                      placeholder="Names separated by commas, empty for all"
                      value={chatsOf(c)}
                      onChange={(e) => setChatDrafts((prev) => ({ ...prev, [c.id]: e.target.value }))}
                    />
                  </label>
                ) : null}

                {c.lastError ? (
                  <div style={{ fontSize: 11.5, color: "var(--danger)" }}>{c.lastError}</div>
                ) : null}

                {!c.enabled && c.syncedCount > 0 ? (
                  <KeptCopies source={c.id} name={c.name} kept={c.syncedCount} say={say} onChange={() => void load()} />
                ) : null}

                <div className="orb-card-footer">
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                    <button
                      type="button"
                      className="btn pousse sm"
                      disabled={syncingId === c.id || c.paused}
                      onClick={() => void syncOne(c)}
                    >
                      <RefreshCw size={12} /> {syncingId === c.id ? "Syncing…" : "Sync now"}
                    </button>
                    <button type="button" className="btn sm" onClick={() => void togglePause(c)}>
                      {c.paused ? <Play size={12} /> : <Pause size={12} />} {c.paused ? "Resume" : "Pause"}
                    </button>
                    {c.syncedCount > 0 || c.enabled ? (
                      <Leave
                        copies={c.syncedCount}
                        title="Stops reading this app. The original app is not changed."
                        onLeave={(purge) => void disconnectOne(c, purge)}
                      />
                    ) : null}
                  </div>
                </div>
              </article>
            ))}
          </div>
        </section>
      ) : null}

      {/* SECTION 3: AI APPS AND OTHER TOOL SERVERS */}
      {section === "mcp" ? (
        <>
          {offered("assistants") ? (
            <>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
                <button type="button" className="btn pousse sm" onClick={() => void showMcpTools()}>
                  <Zap size={13} /> Show tools for assistants
                </button>
                <label style={{ display: "inline-flex", alignItems: "center", gap: 7, fontSize: 12.5, cursor: "pointer", color: "var(--ink-secondary)" }}>
                  <input
                    type="checkbox"
                    checked={Boolean(privacy?.mcpSafeAppendOnly)}
                    disabled={!privacy}
                    onChange={() => void toggleSafeMcp()}
                  />
                  <Shield size={13} />
                  <span>Assistants can add notes and tasks but cannot change existing ones</span>
                </label>
              </div>
              {privacy === null ? (
                <p role="alert" style={{ margin: 0, fontSize: 12.5 }}>
                  The privacy settings could not be read, so this box may not show what is set. Nothing was changed.
                </p>
              ) : null}

              {mcpToolNames ? (
                <section className="panel-card" style={{ padding: 12 }}>
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                    <span className="chip pousse">{mcpToolNames.length} tools for assistants</span>
                    {mcpToolNames.map((name) => (
                      <span key={name} className="chip">{name}</span>
                    ))}
                  </div>
                </section>
              ) : null}
            </>
          ) : null}

          <OutsideTools say={say} appendOnly={Boolean(privacy?.mcpSafeAppendOnly)} reloadWhen={status} />

          <section className="panel-card" aria-label="Other tool servers">
            <h2 className="panel-title">
              <Server size={15} /> Other tool servers (MCP)
            </h2>
            <p style={{ margin: 0, fontSize: 12.5 }}>
              Add a server in the one list of connections, where you choose which agents may use it.
            </p>
            <div>
              <button type="button" className="btn sm" onClick={() => { window.location.hash = "#settings/connections"; }}>
                <Plus size={13} /> Open Settings, Connections
              </button>
            </div>

            {customServers.length > 0 ? (
              <>
                <p style={{ margin: 0, fontSize: 12.5 }}>
                  These were added here earlier. No agent can use one until you move it to that list.
                </p>
                <ul className="item-list">
                  {customServers.map((s) => (
                    <li key={s.id} className="item-row">
                      <div>
                        <strong style={{ fontSize: 13 }}>{s.name}</strong>{" "}
                        <span className={`chip ${s.status === "connected" ? "pousse" : ""}`}>{plain(s.status)}</span>
                        <div style={{ fontSize: 11.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                          {s.url} · {count(s.tools.length, "tool")}
                        </div>
                      </div>
                      <div style={{ display: "flex", gap: 6 }}>
                        <button type="button" className="btn sm" aria-label={`Move ${s.name}`} onClick={() => void moveCustomMcp(s)}>
                          Move to the list
                        </button>
                        <button type="button" className="btn ghost sm icon-only" aria-label={`Remove ${s.name}`} onClick={() => void removeCustomMcp(s.id)}>
                          <Trash2 size={13} />
                        </button>
                      </div>
                    </li>
                  ))}
                </ul>
              </>
            ) : null}
          </section>

          {status ? (
            <section style={{ display: "flex", flexDirection: "column", gap: 10 }}>
              <div className="panel-head">
                <h2 className="panel-title">Let AI apps use Mercury</h2>
                <span className="chip pousse">The link runs on this computer</span>
              </div>
              <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(min(300px, 100%), 1fr))", gap: 12 }}>
                {status.clients.map((cl) => (
                  <article key={cl.id} className={`panel-card orb-card connector-card${cl.installed ? " connected" : ""}`}>
                    <div className="oauth-card-head">
                      <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
                        <AppBrandTile id={cl.id} size={38} connected={cl.installed} />
                        <div style={{ minWidth: 0 }}>
                          <div style={{ fontFamily: "var(--font-display)", fontSize: 15, fontWeight: 600 }}>
                            {cl.name}
                          </div>
                          <div style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>
                            Runs on this computer
                          </div>
                        </div>
                      </div>
                      <span className={`chip ${cl.installed ? "pousse" : ""}`} style={{ flexShrink: 0 }}>
                        {cl.installed ? "Added" : "Not added"}
                      </span>
                    </div>
                    <pre className="code-block" style={{ fontSize: 11 }}>{cl.snippet_json}</pre>
                    <div className="orb-card-footer">
                      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                        {cl.one_click_supported ? (
                          <button
                            type="button"
                            className="btn pousse sm"
                            disabled={installingId === cl.id}
                            onClick={() => void installClient(cl.id)}
                          >
                            {installingId === cl.id ? "Adding…" : cl.installed ? "Update settings" : `Add to ${cl.name}`}
                          </button>
                        ) : null}
                        <button type="button" className="btn sm" onClick={() => void copyText(cl.id, cl.snippet_json)}>
                          {copiedId === cl.id ? <Check size={12} /> : <Copy size={12} />} Copy settings
                        </button>
                      </div>
                    </div>
                  </article>
                ))}
              </div>
            </section>
          ) : null}
        </>
      ) : null}
    </div>
  );
}
