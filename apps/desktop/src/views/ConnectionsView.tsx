import {
  Check,
  Copy,
  Cpu,
  Download,
  FolderOpen,
  HardDrive,
  Pause,
  Play,
  Plug,
  Plus,
  RefreshCw,
  Server,
  Shield,
  Trash2,
  Upload,
  Zap,
} from "lucide-react";
import { type ChangeEvent, useEffect, useState } from "react";
import {
  apiUrl,
  client,
  type ConnectStatus,
  type ConnectorDescriptor,
  type CustomMcpServer,
  type PrivacySettings,
} from "../api/client";

interface ConnectionsViewProps {
  onRefresh: () => void;
  say: (msg: string) => void;
}

export function ConnectionsView({ onRefresh, say }: ConnectionsViewProps) {
  const [connectors, setConnectors] = useState<ConnectorDescriptor[]>([]);
  const [platform, setPlatform] = useState("macos");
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

  // LLM config
  const [provider, setProvider] = useState("rust-local");
  const [endpoint, setEndpoint] = useState("http://127.0.0.1:11434");
  const [model, setModel] = useState("llama3.2");
  const [apiKey, setApiKey] = useState("");
  const [vaultPathInput, setVaultPathInput] = useState("");

  const load = async () => {
    try {
      const [connRes, mcpRes, privRes, stRes] = await Promise.all([
        client.connectors(),
        client.customMcpList(),
        client.privacy(),
        client.connectStatus(),
      ]);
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
      setProvider(stRes.activeLlm.provider || "rust-local");
      if (stRes.activeLlm.endpoint) setEndpoint(stRes.activeLlm.endpoint);
      if (stRes.activeLlm.model) setModel(stRes.activeLlm.model);
      setVaultPathInput(stRes.vaultPath);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not load Connections.");
    }
  };

  useEffect(() => {
    void load();
  }, []);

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
      say(ex instanceof Error ? ex.message : `Sync failed for ${c.name}.`);
      await load();
    } finally {
      setSyncingId(null);
    }
  };

  const togglePause = async (c: ConnectorDescriptor) => {
    try {
      await client.updateConnector(c.id, { paused: !c.paused });
      say(c.paused ? `Resumed ${c.name}.` : `Paused ${c.name} (synced notes kept).`);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not update connector.");
    }
  };

  const disconnectOne = async (c: ConnectorDescriptor, purge: boolean) => {
    try {
      const res = await client.disconnectConnector(c.id, purge);
      say(
        purge
          ? `Disconnected ${c.name} and removed ${res.removedCopies} synced copy(ies). Original Mac data untouched.`
          : `Disconnected ${c.name}.`,
      );
      await load();
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Disconnect failed.");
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
      say(`Connected MCP server "${res.server.name}" (${res.server.tools.length} tool(s) discovered).`);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not attach MCP server.");
    } finally {
      setAddingMcp(false);
    }
  };

  const removeCustomMcp = async (id: string) => {
    try {
      await client.deleteCustomMcp(id);
      say("Removed custom MCP server.");
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not remove server.");
    }
  };

  const toggleSafeMcp = async () => {
    try {
      const next = { ...privacy, mcpSafeAppendOnly: !privacy.mcpSafeAppendOnly };
      const res = await client.setPrivacy(next);
      setPrivacy(res.privacy);
      say(
        res.privacy.mcpSafeAppendOnly
          ? "Safe Append-Only MCP Guard enabled: AI assistants cannot overwrite existing notes."
          : "Safe Append-Only MCP Guard disabled: AI assistants may edit existing notes.",
      );
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not update privacy setting.");
    }
  };

  const copyText = async (id: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedId(id);
      setTimeout(() => setCopiedId(null), 1600);
      say("Copied snippet to clipboard.");
    } catch {
      say("Select and copy the snippet manually.");
    }
  };

  const installClient = async (clientId: string) => {
    setInstallingId(clientId);
    try {
      const res = await client.installClient(clientId);
      say(res.message);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Auto-install failed.");
    } finally {
      setInstallingId(null);
    }
  };

  const testMcp = async () => {
    try {
      const res = await client.testMcpTools();
      const names = (res.result?.tools ?? []).map((t) => t.name);
      setMcpTestTools(names);
      say(`Live MCP probe succeeded: ${names.length} tools ready.`);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "MCP probe failed.");
    }
  };

  const saveLlm = async () => {
    try {
      await client.setLlmConfig({
        provider,
        endpoint: endpoint.trim() || undefined,
        model: model.trim() || undefined,
        api_key: apiKey.trim() || undefined,
      });
      say(`Updated Mind AI engine to ${provider}.`);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save LLM config.");
    }
  };

  const onZipUpload = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const res = await client.importNouraZip(bytes);
      say(`Imported ${res.report.imported_files} file(s) (${res.report.scrubbed_secrets} secrets scrubbed).`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Import failed.");
    } finally {
      e.target.value = "";
    }
  };

  const switchVault = async () => {
    if (!vaultPathInput.trim()) return;
    try {
      await client.switchVault(vaultPathInput.trim());
      say(`Switched vault to ${vaultPathInput.trim()}.`);
      onRefresh();
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not switch vault.");
    }
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 18 }} data-testid="lb-connections-view">
      <section className="rain-hero">
        <div className="rain-hero-inner">
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-end", flexWrap: "wrap", gap: 12 }}>
            <div>
              <h1>Mac On-Device Connectors &amp; Portable MCP</h1>
              <p className="rain-hero-sub">
                Strictly read-only sync from Apple Notes, iMessage, Reminders, Things 3, Obsidian,
                WhatsApp, Podcasts, and Local Folders into your private Mind, then plug into
                Claude, ChatGPT, Gemini, Cursor, or any custom MCP server.
              </p>
            </div>
            <div style={{ display: "flex", gap: 8 }}>
              <button type="button" className="btn pousse" onClick={() => void testMcp()}>
                <Zap size={14} /> Test 18 MCP Tools
              </button>
              <button
                type="button"
                className="btn"
                style={{ background: "rgba(255,255,255,0.1)", color: "#fff", borderColor: "rgba(255,255,255,0.2)" }}
                onClick={() => void load()}
              >
                <RefreshCw size={14} /> Rescan Mac
              </button>
            </div>
          </div>

          {mcpTestTools ? (
            <div style={{ display: "flex", gap: 5, flexWrap: "wrap" }}>
              <span className="chip pousse">MCP Live ({mcpTestTools.length} tools)</span>
              {mcpTestTools.map((name) => (
                <span key={name} className="chip" style={{ background: "rgba(255,255,255,0.12)", color: "#fff", borderColor: "rgba(255,255,255,0.18)" }}>
                  {name}
                </span>
              ))}
            </div>
          ) : null}
        </div>
      </section>

      {/* Section 1: All 8 Halos Mac On-Device Read-Only Connectors */}
      <section style={{ display: "flex", flexDirection: "column", gap: 10 }}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 8 }}>
          <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 18 }}>
            On-Device Mac Connectors ({connectors.length})
          </h2>
          <span className="chip">
            <HardDrive size={11} /> Read-Only · Platform: {platform} · Never edits source apps
          </span>
        </div>

        <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(340px, 1fr))", gap: 12 }}>
          {connectors.map((c) => (
            <article key={c.id} className="panel-card" data-testid={`lb-connector-${c.id}`}>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
                <strong style={{ fontFamily: "var(--font-display)", fontSize: 15 }}>{c.name}</strong>
                <div style={{ display: "flex", gap: 5 }}>
                  {c.syncedCount > 0 ? <span className="chip pousse">{c.syncedCount} synced</span> : null}
                  <span className={`chip ${c.detectedOnDisk ? "pousse" : ""}`}>
                    {c.paused ? "Paused" : c.detectedOnDisk ? "Detected" : c.requiresFda ? "Needs FDA / Path" : "Pick Path"}
                  </span>
                </div>
              </div>

              <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>{c.description}</p>

              <input
                type="text"
                className="input"
                aria-label={`${c.name} path`}
                placeholder={c.defaultPath ?? "Custom DB / Folder path..."}
                value={pathDrafts[c.id] ?? ""}
                onChange={(e) => setPathDrafts((prev) => ({ ...prev, [c.id]: e.target.value }))}
              />

              {c.id === "imessage" || c.id === "whatsapp" ? (
                <input
                  type="text"
                  className="input"
                  placeholder="Optional chat filter (comma separated names, leave blank for all)"
                  value={chatDrafts[c.id] ?? ""}
                  onChange={(e) => setChatDrafts((prev) => ({ ...prev, [c.id]: e.target.value }))}
                />
              ) : null}

              {c.lastError ? (
                <div style={{ fontSize: 11.5, color: "#9C341F" }}>{c.lastError}</div>
              ) : null}

              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                <button
                  type="button"
                  className="btn pousse sm"
                  disabled={syncingId === c.id || c.paused}
                  onClick={() => void syncOne(c)}
                >
                  <RefreshCw size={12} /> {syncingId === c.id ? "Syncing..." : "Sync Now"}
                </button>
                <button type="button" className="btn sm" onClick={() => void togglePause(c)}>
                  {c.paused ? <Play size={12} /> : <Pause size={12} />} {c.paused ? "Resume" : "Pause"}
                </button>
                {c.syncedCount > 0 || c.enabled ? (
                  <button
                    type="button"
                    className="btn ghost sm"
                    onClick={() => void disconnectOne(c, true)}
                    title="Disconnect and remove synced copies from Local Brain (never touches original Mac data)"
                  >
                    <Trash2 size={12} /> Disconnect &amp; Purge
                  </button>
                ) : null}
              </div>
            </article>
          ))}
        </div>
      </section>

      {/* Section 2: Custom Remote MCP Servers (Halos Pro) + Safe Append-Only Guard */}
      <section className="panel-card" aria-label="Custom Remote MCP Servers">
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 10 }}>
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <Server size={16} />
            <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 16 }}>
              Custom Remote MCP Servers
            </h2>
          </div>
          <label style={{ display: "inline-flex", alignItems: "center", gap: 7, fontSize: 12.5, cursor: "pointer" }}>
            <input
              type="checkbox"
              checked={privacy.mcpSafeAppendOnly}
              onChange={() => void toggleSafeMcp()}
            />
            <Shield size={13} />
            <span>Safe Append-Only MCP Guard (assistants cannot overwrite existing notes)</span>
          </label>
        </div>

        <div style={{ display: "grid", gridTemplateColumns: "1fr 1.5fr 1fr auto", gap: 8 }}>
          <input
            type="text"
            className="input"
            placeholder="Server Name (e.g. Linear MCP)"
            value={mcpName}
            onChange={(e) => setMcpName(e.target.value)}
          />
          <input
            type="url"
            className="input"
            placeholder="https://mcp.example.com/mcp (or http://localhost:...)"
            value={mcpUrl}
            onChange={(e) => setMcpUrl(e.target.value)}
          />
          <input
            type="password"
            className="input"
            placeholder="Optional Bearer token"
            value={mcpToken}
            onChange={(e) => setMcpToken(e.target.value)}
          />
          <button
            type="button"
            className="btn primary sm"
            disabled={addingMcp || !mcpName.trim() || !mcpUrl.trim()}
            onClick={() => void addCustomMcp()}
          >
            <Plus size={13} /> {addingMcp ? "Probing..." : "Attach MCP"}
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
                    {s.url} · {s.tools.length} tool(s)
                  </div>
                </div>
                <button type="button" className="btn ghost sm" onClick={() => void removeCustomMcp(s.id)}>
                  <Trash2 size={13} />
                </button>
              </li>
            ))}
          </ul>
        ) : null}
      </section>

      {/* Section 3: Connect Claude, Cursor, Windsurf, ChatGPT + Local/BYO LLM Engine */}
      {status ? (
        <>
          <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 18 }}>
            Plug Your Mind into Claude, Cursor &amp; Any AI
          </h2>
          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(340px, 1fr))", gap: 12 }}>
            {status.clients.map((cl) => (
              <article key={cl.id} className="panel-card">
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
                  <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                    <Plug size={15} />
                    <strong style={{ fontFamily: "var(--font-display)", fontSize: 15 }}>{cl.name}</strong>
                  </div>
                  <span className={`chip ${cl.installed ? "pousse" : ""}`}>
                    {cl.installed ? "Connected" : cl.transport.toUpperCase()}
                  </span>
                </div>
                <pre className="code-block">{cl.snippet_json}</pre>
                <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                  {cl.one_click_supported ? (
                    <button
                      type="button"
                      className="btn pousse sm"
                      disabled={installingId === cl.id}
                      onClick={() => void installClient(cl.id)}
                    >
                      {installingId === cl.id ? "Installing..." : cl.installed ? "Re-Sync Config" : "1-Click Auto-Install"}
                    </button>
                  ) : null}
                  <button type="button" className="btn sm" onClick={() => void copyText(cl.id, cl.snippet_json)}>
                    {copiedId === cl.id ? <Check size={12} /> : <Copy size={12} />} Copy JSON
                  </button>
                </div>
              </article>
            ))}
          </div>

          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(340px, 1fr))", gap: 12 }}>
            <section className="panel-card">
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <Cpu size={16} />
                <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 16 }}>
                  Models (On-Device &amp; BYO Frontier)
                </h2>
              </div>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                {status.localLlms.map((l) => (
                  <span key={l.id} className={`chip ${l.online ? "pousse" : ""}`}>
                    {l.name}: {l.online ? `online (${l.models.length})` : "offline"}
                  </span>
                ))}
              </div>
              <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
                <select className="select" value={provider} onChange={(e) => setProvider(e.target.value)}>
                  <option value="rust-local">Rust Local Engine (100% Offline)</option>
                  <option value="ollama">Ollama (On-Device Local Models)</option>
                  <option value="lmstudio">LM Studio (Local OpenAI-Compatible)</option>
                  <option value="anthropic">Anthropic Claude (Cloud BYO Key)</option>
                  <option value="custom">Custom OpenAI / Gemini Compatible</option>
                </select>
                <input
                  type="text"
                  className="input"
                  placeholder="Model (e.g. qwen2.5, llama3.2, claude-3-7-sonnet-latest)"
                  value={model}
                  onChange={(e) => setModel(e.target.value)}
                />
              </div>
              {provider !== "rust-local" ? (
                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
                  <input type="text" className="input" placeholder="Endpoint URL" value={endpoint} onChange={(e) => setEndpoint(e.target.value)} />
                  <input type="password" className="input" placeholder="API Key (memory only)" value={apiKey} onChange={(e) => setApiKey(e.target.value)} />
                </div>
              ) : null}
              <div>
                <button type="button" className="btn primary sm" onClick={() => void saveLlm()}>
                  Apply Model Engine
                </button>
              </div>
            </section>

            <section className="panel-card">
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <FolderOpen size={16} />
                <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 16 }}>
                  Vault Portability (Noura v1 .zip)
                </h2>
              </div>
              <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                <label className="btn pousse sm" style={{ cursor: "pointer" }}>
                  <Upload size={13} /> Import .zip
                  <input type="file" accept=".zip" onChange={onZipUpload} hidden />
                </label>
                <a className="btn sm" href={apiUrl("/api/export/noura")} download="rain-local-brain-noura-v1.zip">
                  <Download size={13} /> Export .zip
                </a>
              </div>
              <div style={{ display: "flex", gap: 8 }}>
                <input type="text" className="input" value={vaultPathInput} onChange={(e) => setVaultPathInput(e.target.value)} />
                <button type="button" className="btn sm" onClick={() => void switchVault()}>
                  Open Folder
                </button>
              </div>
            </section>
          </div>
        </>
      ) : null}
    </div>
  );
}
