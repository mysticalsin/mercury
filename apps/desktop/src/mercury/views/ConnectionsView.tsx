import {
  Check,
  Clock,
  Copy,
  ExternalLink,
  HardDrive,
  KeyRound,
  Lock,
  Pause,
  Play,
  Plus,
  RefreshCw,
  Server,
  Settings,
  Share2,
  Shield,
  Trash2,
  Zap,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import {
  client,
  type ConnectStatus,
  type ConnectorDescriptor,
  type CreateShareGrantResponse,
  type CustomMcpServer,
  type NoteItem,
  type OAuthProviderView,
  type PrivacySettings,
  type PublicShareGrant,
} from "../api/client";
import { AppBrandTile } from "../components/BrandIcons";
import { Modal } from "../components/Modal";

interface ConnectionsViewProps {
  onRefresh: () => void;
  onOpenSettings?: () => void;
  initialSection?: "oauth" | "mac" | "mcp";
  notes?: NoteItem[];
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
  initialSection = "oauth",
  notes = [],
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
  // Only what the person typed. Reading the connectors again must not replace it.
  const [pathDrafts, setPathDrafts] = useState<Record<string, string>>({});
  const [chatDrafts, setChatDrafts] = useState<Record<string, string>>({});
  const pathOf = (c: ConnectorDescriptor) => pathDrafts[c.id] ?? c.effectivePath ?? c.defaultPath ?? "";
  const chatsOf = (c: ConnectorDescriptor) => chatDrafts[c.id] ?? c.selectedChats.join(", ");
  const forgetDrafts = (id: string) => {
    setPathDrafts(({ [id]: _, ...others }) => others);
    setChatDrafts(({ [id]: _, ...others }) => others);
  };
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
  const [shareGrants, setShareGrants] = useState<PublicShareGrant[]>([]);
  const [shareClientName, setShareClientName] = useState("");
  const [shareNoteIds, setShareNoteIds] = useState<string[]>([]);
  const [shareTtlMinutes, setShareTtlMinutes] = useState(15);
  const [creatingShare, setCreatingShare] = useState(false);
  const [latestShare, setLatestShare] = useState<CreateShareGrantResponse | null>(null);
  const [disconnectTarget, setDisconnectTarget] = useState<
    | { kind: "oauth"; provider: OAuthProviderView }
    | { kind: "mac"; connector: ConnectorDescriptor }
    | null
  >(null);
  const [disconnecting, setDisconnecting] = useState(false);
  const pollRef = useRef<number | null>(null);

  const unlockedNotes = notes.filter((n) => !n.locked);
  const lockedNotesCount = notes.length - unlockedNotes.length;

  const load = async (done?: string) => {
    try {
      const [oauthRes, connRes, mcpRes, privRes, stRes, shareRes] = await Promise.all([
        client.oauthProviders().catch(() => ({ providers: [], apps: { families: [] } })),
        client.connectors(),
        client.customMcpList(),
        client.privacy(),
        client.connectStatus(),
        client.shareGrants().catch(() => ({ ok: true, grants: [], maxNotes: 8, maxMinutes: 15 })),
      ]);
      setLoadError(null);
      setOauthProviders(oauthRes.providers);
      setConnectors(connRes.connectors);
      setPlatform(connRes.platform);
      setCustomServers(mcpRes.servers);
      setPrivacy(privRes);
      setStatus(stRes);
      setShareGrants(Array.isArray(shareRes?.grants) ? shareRes.grants : []);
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
      const res = await client.syncConnector(c.id, customPath || undefined);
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
      forgetDrafts(c.id);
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

  const toggleShareNote = (id: string) => {
    setShareNoteIds((prev) => {
      if (prev.includes(id)) return prev.filter((item) => item !== id);
      if (prev.length >= 8) {
        say("Temporary shares allow up to 8 unlocked notes at a time.");
        return prev;
      }
      return [...prev, id];
    });
  };

  const createTemporaryShare = async () => {
    if (!shareClientName.trim() || shareNoteIds.length === 0 || creatingShare) return;
    setCreatingShare(true);
    try {
      const res = await client.createShareGrant({
        clientName: shareClientName.trim(),
        noteIds: shareNoteIds,
        ttlMinutes: shareTtlMinutes,
      });
      setLatestShare(res);
      setShareClientName("");
      setShareNoteIds([]);
      setShareGrants((prev) => [res.grant, ...prev.filter((g) => g.id !== res.grant.id)]);
      say(
        `Created ${shareTtlMinutes}-minute read-only share for ${res.grant.clientName} (${res.grant.noteIds.length} note${res.grant.noteIds.length === 1 ? "" : "s"}).`,
      );
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not create temporary share");
    } finally {
      setCreatingShare(false);
    }
  };

  const revokeTemporaryShare = async (id: string) => {
    try {
      const res = await client.revokeShareGrant(id);
      setShareGrants((prev) => prev.map((g) => (g.id === id ? res.grant : g)));
      if (latestShare?.grant.id === id) setLatestShare(null);
      say(`Revoked temporary share for ${res.grant.clientName}`);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not revoke share");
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
    <div className="lb-page" data-testid="lb-connections-view">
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
              <div className="fields">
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
                            onClick={() => setDisconnectTarget({ kind: "oauth", provider: p })}
                            title="Revoke Keychain token and choose whether to keep or remove synced local copies"
                          >
                            <Trash2 size={12} /> Disconnect
                          </button>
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
                    value={pathOf(c)}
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
                      value={chatsOf(c)}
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
                        onClick={() => setDisconnectTarget({ kind: "mac", connector: c })}
                        title="Disconnect and choose whether to keep or remove synced local copies (never touches source apps)"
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

          <section className="panel-card share-panel" aria-label="Temporary Note Shares" data-testid="lb-temp-shares-card">
            <div className="panel-head">
              <div>
                <h2 className="panel-title">
                  <Share2 size={15} /> Temporary Scoped Note Shares
                </h2>
                <p className="share-sub">
                  Grant one named local client temporary read-only access to up to 8 unlocked notes
                  for at most 15 minutes. Locked notes are excluded automatically and re-checked on
                  every read.
                </p>
              </div>
              {lockedNotesCount > 0 ? (
                <span className="chip" data-testid="lb-share-locked-badge">
                  <Lock size={11} /> {lockedNotesCount} locked excluded
                </span>
              ) : null}
            </div>

            <div className="fields">
              <label className="field">
                <span className="field-label">Named client (1 client per share)</span>
                <input
                  type="text"
                  className="input"
                  placeholder="e.g. Claude Desktop or Cursor"
                  value={shareClientName}
                  onChange={(e) => setShareClientName(e.target.value)}
                  data-testid="lb-share-client-input"
                />
              </label>
              <label className="field">
                <span className="field-label">Expires in (max 15 min)</span>
                <select
                  className="input"
                  value={shareTtlMinutes}
                  onChange={(e) => setShareTtlMinutes(Number(e.target.value))}
                  data-testid="lb-share-ttl-select"
                >
                  <option value={5}>5 minutes</option>
                  <option value={10}>10 minutes</option>
                  <option value={15}>15 minutes</option>
                </select>
              </label>
              <button
                type="button"
                className="btn primary"
                disabled={creatingShare || !shareClientName.trim() || shareNoteIds.length === 0}
                onClick={() => void createTemporaryShare()}
                data-testid="lb-share-create-btn"
              >
                <Clock size={13} /> {creatingShare ? "Creating…" : `Share ${shareNoteIds.length || 0} note${shareNoteIds.length === 1 ? "" : "s"}`}
              </button>
            </div>

            <div className="share-note-picker" role="group" aria-label="Choose up to 8 unlocked notes to share">
              <div className="panel-head">
                <span className="field-label">Unlocked notes ({shareNoteIds.length} / 8 selected)</span>
                {shareNoteIds.length > 0 ? (
                  <button type="button" className="btn ghost sm" onClick={() => setShareNoteIds([])}>
                    Clear selection
                  </button>
                ) : null}
              </div>
              {unlockedNotes.length === 0 ? (
                <p className="today-empty">No unlocked notes available to share.</p>
              ) : (
                <div className="share-note-grid">
                  {unlockedNotes.slice(0, 24).map((note) => {
                    const checked = shareNoteIds.includes(note.id);
                    const maxed = !checked && shareNoteIds.length >= 8;
                    return (
                      <label
                        key={note.id}
                        className={`share-note-chip${checked ? " selected" : ""}${maxed ? " disabled" : ""}`}
                      >
                        <input
                          type="checkbox"
                          checked={checked}
                          disabled={maxed}
                          onChange={() => toggleShareNote(note.id)}
                          data-testid={`lb-share-note-${note.id}`}
                        />
                        <span className="share-note-title">{note.title}</span>
                      </label>
                    );
                  })}
                </div>
              )}
            </div>

            {latestShare ? (
              <div className="share-token-reveal" data-testid="lb-share-token-reveal">
                <div className="panel-head">
                  <span className="chip pousse">
                    One-time token for {latestShare.grant.clientName} · shown once
                  </span>
                  <div style={{ display: "flex", gap: 6 }}>
                    <button
                      type="button"
                      className="btn sm"
                      onClick={() => void copyText("share-token", latestShare.token)}
                    >
                      {copiedId === "share-token" ? <Check size={12} /> : <Copy size={12} />} Copy token
                    </button>
                    <button
                      type="button"
                      className="btn sm"
                      onClick={() =>
                        void copyText(
                          "share-curl",
                          `curl -H "Authorization: Bearer ${latestShare.token}" "${latestShare.readUrl}"`,
                        )
                      }
                    >
                      {copiedId === "share-curl" ? <Check size={12} /> : <Copy size={12} />} Copy curl
                    </button>
                    <button
                      type="button"
                      className="btn ghost sm"
                      onClick={() => setLatestShare(null)}
                    >
                      Hide
                    </button>
                  </div>
                </div>
                <pre className="code-block" style={{ fontSize: 11 }}>{`Authorization: Bearer ${latestShare.token}\nGET ${latestShare.readUrl}`}</pre>
              </div>
            ) : null}

            {shareGrants.length > 0 ? (
              <ul className="item-list" data-testid="lb-share-grants-list">
                {shareGrants.map((grant) => (
                  <li key={grant.id} className="item-row">
                    <div>
                      <strong style={{ fontSize: 13 }}>{grant.clientName}</strong>{" "}
                      <span className={`chip ${grant.active ? "pousse" : ""}`}>
                        {grant.active
                          ? `Active · ${Math.max(1, Math.ceil(grant.remainingSeconds / 60))}m left`
                          : grant.revoked
                            ? "Revoked"
                            : "Expired"}
                      </span>{" "}
                      <span className="chip">
                        {grant.readCount} read{grant.readCount === 1 ? "" : "s"}
                      </span>
                      {grant.lastReadAt ? (
                        <span className="chip" style={{ marginLeft: 4 }}>
                          Last read {grant.lastReadAt.slice(0, 16).replace("T", " ")}
                        </span>
                      ) : null}
                      <div style={{ fontSize: 11.5, color: "var(--ink-muted)", marginTop: 3 }}>
                        Notes: {grant.noteTitles.join(", ")}
                      </div>
                      {grant.audit && grant.audit.length > 0 ? (
                        <div
                          style={{
                            fontSize: 11,
                            color: "var(--ink-muted)",
                            fontFamily: "var(--font-mono)",
                            marginTop: 4,
                          }}
                        >
                          Audit log:{" "}
                          {grant.audit
                            .slice(-3)
                            .reverse()
                            .map((ev) => `${ev.at.slice(0, 19).replace("T", " ")} (${ev.noteIds.length} note${ev.noteIds.length === 1 ? "" : "s"})`)
                            .join(" · ")}
                        </div>
                      ) : null}
                    </div>
                    {grant.active ? (
                      <button
                        type="button"
                        className="btn danger sm"
                        onClick={() => void revokeTemporaryShare(grant.id)}
                        data-testid={`lb-share-revoke-${grant.id}`}
                      >
                        Revoke now
                      </button>
                    ) : null}
                  </li>
                ))}
              </ul>
            ) : null}
          </section>

          <section className="panel-card" aria-label="Custom Remote MCP Servers">
            <h2 className="panel-title">
              <Server size={15} /> Custom Remote MCP Servers
            </h2>

            <div className="fields">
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
                    <button type="button" className="btn ghost sm icon-only" aria-label={`Remove ${s.name}`} onClick={() => void removeCustomMcp(s.id)}>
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

      {disconnectTarget ? (
        <Modal
          label={`Disconnect ${disconnectTarget.kind === "oauth" ? disconnectTarget.provider.name : disconnectTarget.connector.name}`}
          width={440}
          testId="lb-disconnect-confirm-modal"
          onClose={() => {
            if (!disconnecting) setDisconnectTarget(null);
          }}
        >
          <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
            <h3 className="panel-title" style={{ margin: 0 }}>
              Disconnect{" "}
              {disconnectTarget.kind === "oauth"
                ? disconnectTarget.provider.name
                : disconnectTarget.connector.name}
            </h3>
            <p style={{ margin: 0, fontSize: 13, color: "var(--ink-secondary)", lineHeight: 1.5 }}>
              {disconnectTarget.kind === "oauth"
                ? `This revokes the Keychain token for ${disconnectTarget.provider.name} and stops future syncs.`
                : `This disconnects ${disconnectTarget.connector.name} from Mercury. Source app data on your Mac is never modified.`}{" "}
              Choose whether to keep or permanently remove the synced copies already stored in your vault.
            </p>
            <div style={{ display: "flex", flexDirection: "column", gap: 8, marginTop: 4 }}>
              <button
                type="button"
                className="btn pousse"
                disabled={disconnecting}
                data-testid="lb-disconnect-keep-btn"
                onClick={() => {
                  const target = disconnectTarget;
                  setDisconnecting(true);
                  const run =
                    target.kind === "oauth"
                      ? disconnectOAuthOne(target.provider, false)
                      : disconnectOne(target.connector, false);
                  void run.finally(() => {
                    setDisconnecting(false);
                    setDisconnectTarget(null);
                  });
                }}
              >
                Disconnect &amp; Keep Local Copies
              </button>
              <button
                type="button"
                className="btn danger"
                disabled={disconnecting}
                data-testid="lb-disconnect-purge-btn"
                onClick={() => {
                  const target = disconnectTarget;
                  setDisconnecting(true);
                  const run =
                    target.kind === "oauth"
                      ? disconnectOAuthOne(target.provider, true)
                      : disconnectOne(target.connector, true);
                  void run.finally(() => {
                    setDisconnecting(false);
                    setDisconnectTarget(null);
                  });
                }}
              >
                <Trash2 size={13} /> Disconnect &amp; Delete Synced Copies
              </button>
              <button
                type="button"
                className="btn ghost"
                disabled={disconnecting}
                onClick={() => setDisconnectTarget(null)}
              >
                Cancel
              </button>
            </div>
          </div>
        </Modal>
      ) : null}
    </div>
  );
}
