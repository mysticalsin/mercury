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
  client,
  type ConnectStatus,
  type ConnectorDescriptor,
  type CustomMcpServer,
  type OAuthProviderView,
  type PrivacySettings,
} from "../api/client";
import { AppBrandTile } from "../components/BrandIcons";

interface ConnectionsViewProps {
  onRefresh: () => void;
  onOpenSettings?: () => void;
  embedded?: boolean;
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

export function ConnectionsView({
  onRefresh,
  onOpenSettings,
  embedded = false,
  initialSection = "oauth",
  say,
}: ConnectionsViewProps) {
  const [section, setSection] = useState<SectionTab>(initialSection);
  useEffect(() => {
    setSection(initialSection);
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
  const [pathDrafts, setPathDrafts] = useState<Record<string, string>>({});
  const [chatDrafts, setChatDrafts] = useState<Record<string, string>>({});
  const [syncingId, setSyncingId] = useState<string | null>(null);

  const [customServers, setCustomServers] = useState<CustomMcpServer[]>([]);
  const [mcpName, setMcpName] = useState("");
  const [mcpUrl, setMcpUrl] = useState("");
  const [mcpToken, setMcpToken] = useState("");
  const [addingMcp, setAddingMcp] = useState(false);

  const [privacy, setPrivacy] = useState<PrivacySettings>({
    storageMode: "this_mac",
    modelMode: "on_device_only",
    mcpSafeAppendOnly: true,
  });

  const [status, setStatus] = useState<ConnectStatus | null>(null);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [installingId, setInstallingId] = useState<string | null>(null);
  const [mcpTestTools, setMcpTestTools] = useState<string[] | null>(null);
  const pollRef = useRef<number | null>(null);

  const load = async () => {
    try {
      const [oauthRes, connRes, mcpRes, privRes, stRes] = await Promise.all([
        client.oauthProviders().catch(() => ({ providers: [], apps: { families: [] } })),
        client.connectors(),
        client.customMcpList(),
        client.privacy(),
        client.connectStatus(),
      ]);
      setLoadError(null);
      setOauthProviders(oauthRes.providers);
      setConnectors(connRes.connectors);
      setPlatform(connRes.platform);
      const drafts: Record<string, string> = {};
      const chats: Record<string, string> = {};
      for (const c of connRes.connectors) {
        drafts[c.id] = c.effectivePath ?? c.defaultPath ?? "";
        chats[c.id] = c.selectedChats.join(", ");
      }
      setPathDrafts(drafts);
      setChatDrafts(chats);
      setCustomServers(mcpRes.servers);
      setPrivacy(privRes);
      setStatus(stRes);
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
      setSetupFamily({ family: p.family, label: p.category, redirectUri: p.redirectUri });
      return;
    }
    setConnectingProvider(p.id);
    try {
      const res = await client.oauthStart(p.id, true);
      if (!res.launchedBrowser) {
        window.open(res.authorizeUrl, "_blank", "noopener,noreferrer");
      }
      say(`Opened ${p.name} sign-in in your browser — waiting for confirmation…`);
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
            say(`Connected ${p.name}${nowConn.accountEmail ? ` (${nowConn.accountEmail})` : ""} — syncing into Mercury Brain`);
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
      say(`Bound ${setupFamily.label} OAuth App — click Connect to sign in directly in your browser!`);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save OAuth app registration");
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
      say(p.paused ? `Resumed ${p.name} background sync` : `Paused ${p.name}`);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not update OAuth connection");
    }
  };

  const disconnectOAuthOne = async (p: OAuthProviderView, purgeCopies: boolean) => {
    try {
      const res = await client.oauthDisconnect(p.id, purgeCopies);
      setOauthProviders(res.providers);
      say(
        purgeCopies
          ? `Disconnected ${p.name}, cleared Keychain tokens, and removed ${res.removedCopies} synced copy(ies).`
          : `Disconnected ${p.name} and cleared Keychain tokens.`,
      );
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Disconnect failed");
    }
  };

  const syncOne = async (c: ConnectorDescriptor) => {
    setSyncingId(c.id);
    try {
      const customPath = pathDrafts[c.id]?.trim();
      const chats = (chatDrafts[c.id] ?? "")
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean);
      if (c.id === "imessage" || c.id === "whatsapp") {
        await client.updateConnector(c.id, { selectedChats: chats, customPath });
      } else if (c.id === "local_folders" && customPath) {
        await client.updateConnector(c.id, { watchedFolders: [customPath], customPath });
      }
      const res = await client.syncConnector(c.id, customPath || undefined);
      say(res.report.message);
      await load();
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
      say(c.paused ? `Resumed ${c.name}` : `Paused ${c.name} (synced notes kept)`);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not update connector");
    }
  };

  const disconnectOne = async (c: ConnectorDescriptor, purge: boolean) => {
    try {
      const res = await client.disconnectConnector(c.id, purge);
      say(
        purge
          ? `Disconnected ${c.name} and removed ${res.removedCopies} synced copy${res.removedCopies === 1 ? "" : "ies"}. Originals untouched.`
          : `Disconnected ${c.name}`,
      );
      await load();
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Disconnect failed");
    }
  };

  const addCustomMcp = async () => {
    if (!mcpName.trim() || !mcpUrl.trim() || addingMcp) return;
    setAddingMcp(true);
    try {
      const res = await client.addCustomMcp({
        name: mcpName.trim(),
        url: mcpUrl.trim(),
        bearerToken: mcpToken.trim() || undefined,
      });
      setMcpName("");
      setMcpUrl("");
      setMcpToken("");
      say(`Connected MCP server "${res.server.name}" (${res.server.tools.length} tools discovered)`);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not attach MCP server");
    } finally {
      setAddingMcp(false);
    }
  };

  const removeCustomMcp = async (id: string) => {
    try {
      await client.deleteCustomMcp(id);
      say("Removed custom MCP server");
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not remove server");
    }
  };

  const toggleSafeMcp = async () => {
    try {
      const next = { ...privacy, mcpSafeAppendOnly: !privacy.mcpSafeAppendOnly };
      const res = await client.setPrivacy(next);
      setPrivacy(res.privacy);
      say(
        res.privacy.mcpSafeAppendOnly
          ? "Safe Append-Only MCP Guard enabled"
          : "Safe Append-Only MCP Guard disabled",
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
      say(ex instanceof Error ? ex.message : "Auto-install failed");
    } finally {
      setInstallingId(null);
    }
  };

  const testMcp = async () => {
    try {
      const res = await client.testMcpTools();
      const names = (res.result?.tools ?? []).map((t) => t.name);
      setMcpTestTools(names);
      say(`Live MCP probe succeeded: ${names.length} tools ready`);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "MCP probe failed");
    }
  };

  const connectedOAuthCount = oauthProviders.filter((p) => p.connected).length;

  return (
    <div className={embedded ? "connections-embedded" : "lb-page"} data-testid="lb-connections-view">
      {embedded ? (
        <div className="panel-head" style={{ flexWrap: "wrap", gap: 10 }}>
          <div className="seg-tabs" role="tablist" aria-label="Connections categories">
            <button
              type="button"
              role="tab"
              aria-selected={section === "oauth"}
              className={`seg-tab ${section === "oauth" ? "active" : ""}`}
              onClick={() => setSection("oauth")}
            >
              Online Accounts ({connectedOAuthCount}/{oauthProviders.length})
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={section === "mac"}
              className={`seg-tab ${section === "mac" ? "active" : ""}`}
              onClick={() => setSection("mac")}
            >
              On This Mac ({connectors.length})
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={section === "mcp"}
              className={`seg-tab ${section === "mcp" ? "active" : ""}`}
              onClick={() => setSection("mcp")}
            >
              MCP Clients
            </button>
          </div>
        </div>
      ) : (
        <header className="view-header">
          <div>
            <h1>Plug-and-Play Connections</h1>
            <p className="view-header-sub">
              Real browser OAuth 2.0 + PKCE for Gmail, Calendar, Drive, Outlook, GitHub, Linear,
              Slack, and Notion — plus 8 read-only Mac connectors and 100% local MCP. Credentials
              seal into macOS Keychain.
            </p>
          </div>
          <div className="view-header-actions">
            <div className="seg-tabs" role="tablist" aria-label="Connections categories">
              <button
                type="button"
                role="tab"
                aria-selected={section === "oauth"}
                className={`seg-tab ${section === "oauth" ? "active" : ""}`}
                onClick={() => setSection("oauth")}
              >
                Online Accounts ({connectedOAuthCount}/{oauthProviders.length})
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={section === "mac"}
                className={`seg-tab ${section === "mac" ? "active" : ""}`}
                onClick={() => setSection("mac")}
              >
                On This Mac ({connectors.length})
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={section === "mcp"}
                className={`seg-tab ${section === "mcp" ? "active" : ""}`}
                onClick={() => setSection("mcp")}
              >
                MCP Clients
              </button>
            </div>
            {onOpenSettings ? (
              <button type="button" className="btn sm" onClick={onOpenSettings}>
                <Settings size={13} /> OAuth &amp; Models
              </button>
            ) : null}
            <button type="button" className="btn sm" onClick={() => void load()}>
              <RefreshCw size={13} /> Refresh
            </button>
          </div>
        </header>
      )}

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
            <h2 className="panel-title">One-Click Browser OAuth Accounts</h2>
            <span className="chip pousse">
              <Shield size={11} /> RFC 8252 PKCE S256 · Keychain-sealed · Read-only sync
            </span>
          </div>

          {setupFamily ? (
            <div className="panel-card" style={{ borderColor: "var(--pousse-border)" }} data-testid="lb-oauth-quick-setup">
              <div className="panel-head">
                <h3 className="panel-title" style={{ fontSize: 15 }}>
                  <KeyRound size={15} /> One-Time {setupFamily.label} OAuth App Binding
                </h3>
                <button type="button" className="btn ghost sm" onClick={() => setSetupFamily(null)}>
                  Close
                </button>
              </div>
              <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
                This self-compiled build needs a {setupFamily.label} Desktop OAuth Client ID once (or
                configure a Rain Edge OAuth Broker in Settings). After saving, every Connect click
                opens {setupFamily.label} directly in your browser with zero API keys.
                Loopback redirect URI: <code>{setupFamily.redirectUri}</code>
              </p>
              <div style={{ display: "grid", gridTemplateColumns: "1.2fr 1fr auto", gap: 8, alignItems: "end" }}>
                <label className="field">
                  <span className="field-label">Desktop OAuth Client ID</span>
                  <input
                    type="text"
                    className="input"
                    spellCheck={false}
                    placeholder="Client ID from Google / Microsoft / GitHub developer console"
                    value={setupClientId}
                    onChange={(e) => setSetupClientId(e.target.value)}
                  />
                </label>
                <label className="field">
                  <span className="field-label">Client Secret (optional, sealed in Keychain)</span>
                  <input
                    type="password"
                    className="input"
                    spellCheck={false}
                    placeholder="Optional for public PKCE"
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
                  {savingSetup ? "Saving…" : "Save & Enable 1-Click"}
                </button>
              </div>
            </div>
          ) : null}

          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(300px, 1fr))", gap: 12 }}>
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
                        ? `${p.syncedCount} synced`
                        : isWaiting
                          ? "Waiting in browser…"
                          : p.readyForOneClick
                            ? "1-Click Ready"
                            : "Bind App"}
                    </span>
                  </div>

                  <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)", lineHeight: 1.45 }}>
                    {p.description}
                  </p>

                  {p.lastSyncAt ? (
                    <div style={{ fontSize: 11, fontFamily: "var(--font-mono)", color: "var(--ink-muted)" }}>
                      Last sync: {p.lastSyncAt.slice(0, 16).replace("T", " ")} · Interval:{" "}
                      {p.syncIntervalMins === 0 ? "manual" : `${p.syncIntervalMins}m`}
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
                            <RefreshCw size={12} /> {syncingOAuth === p.id ? "Syncing…" : "Sync Now"}
                          </button>
                          <button type="button" className="btn sm" onClick={() => void toggleOAuthPause(p)}>
                            {p.paused ? <Play size={12} /> : <Pause size={12} />} {p.paused ? "Resume" : "Pause"}
                          </button>
                          <button
                            type="button"
                            className="btn ghost sm"
                            style={{ marginLeft: "auto" }}
                            onClick={() => void disconnectOAuthOne(p, true)}
                            title="Revoke Keychain token and remove synced local copies"
                          >
                            <Trash2 size={12} /> Disconnect
                          </button>
                        </>
                      ) : (
                        <button
                          type="button"
                          className="btn pousse sm"
                          disabled={isWaiting}
                          onClick={() => void startBrowserOAuth(p)}
                        >
                          <ExternalLink size={12} />
                          {isWaiting
                            ? "Finish sign-in in browser…"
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

      {/* SECTION 2: ON THIS MAC — 8 READ-ONLY LOCAL CONNECTORS */}
      {section === "mac" ? (
        <section style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          <div className="panel-head">
            <h2 className="panel-title">On-Device Read-Only Mac Connectors ({connectors.length})</h2>
            <span className="chip">
              <HardDrive size={11} /> Platform: {formatPlatform(platform)} · WAL snapshot read-only
            </span>
          </div>

          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(300px, 1fr))", gap: 12 }}>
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
                        Read-only local snapshot
                      </div>
                    </div>
                  </div>
                  <div style={{ display: "flex", gap: 5, flexShrink: 0 }}>
                    {c.syncedCount > 0 ? <span className="chip pousse">{c.syncedCount} synced</span> : null}
                    <span className={`chip ${c.detectedOnDisk ? "pousse" : ""}`}>
                      {c.paused
                        ? "Paused"
                        : c.detectedOnDisk
                          ? "Detected"
                          : c.requiresFda && platform === "macos"
                            ? "Needs FDA"
                            : "Pick Path"}
                    </span>
                  </div>
                </div>

                <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>{c.description}</p>

                <label className="field">
                  <span className="field-label">Database or folder path</span>
                  <input
                    type="text"
                    className="input"
                    spellCheck={false}
                    aria-label={`${c.name} path`}
                    placeholder={c.defaultPath ?? "Custom DB or folder path…"}
                    value={pathDrafts[c.id] ?? ""}
                    onChange={(e) => setPathDrafts((prev) => ({ ...prev, [c.id]: e.target.value }))}
                  />
                </label>

                {c.id === "imessage" || c.id === "whatsapp" ? (
                  <label className="field">
                    <span className="field-label">Chat filter (optional)</span>
                    <input
                      type="text"
                      className="input"
                      placeholder="Comma separated contact names (blank for all)"
                      value={chatDrafts[c.id] ?? ""}
                      onChange={(e) => setChatDrafts((prev) => ({ ...prev, [c.id]: e.target.value }))}
                    />
                  </label>
                ) : null}

                {c.lastError ? (
                  <div style={{ fontSize: 11.5, color: "var(--danger)" }}>{c.lastError}</div>
                ) : null}

                <div className="orb-card-footer">
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                    <button
                      type="button"
                      className="btn pousse sm"
                      disabled={syncingId === c.id || c.paused}
                      onClick={() => void syncOne(c)}
                    >
                      <RefreshCw size={12} /> {syncingId === c.id ? "Syncing…" : "Sync Now"}
                    </button>
                    <button type="button" className="btn sm" onClick={() => void togglePause(c)}>
                      {c.paused ? <Play size={12} /> : <Pause size={12} />} {c.paused ? "Resume" : "Pause"}
                    </button>
                    {c.syncedCount > 0 || c.enabled ? (
                      <button
                        type="button"
                        className="btn ghost sm"
                        style={{ marginLeft: "auto" }}
                        onClick={() => void disconnectOne(c, true)}
                        title="Disconnect and remove synced copies from Mercury (never touches source apps)"
                      >
                        <Trash2 size={12} /> Disconnect
                      </button>
                    ) : null}
                  </div>
                </div>
              </article>
            ))}
          </div>
        </section>
      ) : null}

      {/* SECTION 3: LOCAL MCP CLIENTS & CUSTOM REMOTE MCP */}
      {section === "mcp" ? (
        <>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
            <button type="button" className="btn pousse sm" onClick={() => void testMcp()}>
              <Zap size={13} /> Test 18 Live MCP Tools
            </button>
            <label style={{ display: "inline-flex", alignItems: "center", gap: 7, fontSize: 12.5, cursor: "pointer", color: "var(--ink-secondary)" }}>
              <input
                type="checkbox"
                checked={privacy.mcpSafeAppendOnly}
                onChange={() => void toggleSafeMcp()}
              />
              <Shield size={13} />
              <span>Safe Append-Only MCP Guard (assistants cannot overwrite existing notes)</span>
            </label>
          </div>

          {mcpTestTools ? (
            <section className="panel-card" style={{ padding: 12 }}>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                <span className="chip pousse">Local MCP Live · {mcpTestTools.length} tools</span>
                {mcpTestTools.map((name) => (
                  <span key={name} className="chip">{name}</span>
                ))}
              </div>
            </section>
          ) : null}

          <section className="panel-card" aria-label="Custom Remote MCP Servers">
            <h2 className="panel-title">
              <Server size={15} /> Custom Remote MCP Servers
            </h2>

            <div style={{ display: "grid", gridTemplateColumns: "1fr 1.4fr 1fr auto", gap: 8, alignItems: "end" }}>
              <label className="field">
                <span className="field-label">Server name</span>
                <input
                  type="text"
                  className="input"
                  placeholder="e.g. Linear MCP"
                  value={mcpName}
                  onChange={(e) => setMcpName(e.target.value)}
                />
              </label>
              <label className="field">
                <span className="field-label">Streamable HTTP endpoint</span>
                <input
                  type="url"
                  className="input"
                  spellCheck={false}
                  placeholder="https://mcp.example.com/mcp"
                  value={mcpUrl}
                  onChange={(e) => setMcpUrl(e.target.value)}
                />
              </label>
              <label className="field">
                <span className="field-label">Bearer token (optional)</span>
                <input
                  type="password"
                  className="input"
                  spellCheck={false}
                  placeholder="Sealed in Keychain"
                  value={mcpToken}
                  onChange={(e) => setMcpToken(e.target.value)}
                />
              </label>
              <button
                type="button"
                className="btn primary"
                disabled={addingMcp || !mcpName.trim() || !mcpUrl.trim()}
                onClick={() => void addCustomMcp()}
              >
                <Plus size={13} /> {addingMcp ? "Probing…" : "Attach MCP"}
              </button>
            </div>

            {customServers.length > 0 ? (
              <ul className="item-list">
                {customServers.map((s) => (
                  <li key={s.id} className="item-row">
                    <div>
                      <strong style={{ fontSize: 13 }}>{s.name}</strong>{" "}
                      <span className={`chip ${s.status === "connected" ? "pousse" : ""}`}>{s.status}</span>
                      <div style={{ fontSize: 11.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                        {s.url} · {s.tools.length} tools
                      </div>
                    </div>
                    <button type="button" className="btn ghost sm icon-only" onClick={() => void removeCustomMcp(s.id)}>
                      <Trash2 size={13} />
                    </button>
                  </li>
                ))}
              </ul>
            ) : null}
          </section>

          {status ? (
            <section style={{ display: "flex", flexDirection: "column", gap: 10 }}>
              <div className="panel-head">
                <h2 className="panel-title">Plug Mercury Brain into Claude, Cursor &amp; Any AI</h2>
                <span className="chip pousse">100% local stdio &amp; loopback HTTP</span>
              </div>
              <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(300px, 1fr))", gap: 12 }}>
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
                            {cl.transport.toUpperCase()} · Local loopback
                          </div>
                        </div>
                      </div>
                      <span className={`chip ${cl.installed ? "pousse" : ""}`} style={{ flexShrink: 0 }}>
                        {cl.installed ? "Connected" : cl.transport.toUpperCase()}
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
                            {installingId === cl.id ? "Installing…" : cl.installed ? "Re-Sync Config" : "1-Click Auto-Install"}
                          </button>
                        ) : null}
                        <button type="button" className="btn sm" onClick={() => void copyText(cl.id, cl.snippet_json)}>
                          {copiedId === cl.id ? <Check size={12} /> : <Copy size={12} />} Copy JSON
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
