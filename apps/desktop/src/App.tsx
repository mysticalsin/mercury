import {
  Bot,
  Building2,
  CheckSquare,
  Compass,
  FileText,
  Mic,
  Moon,
  Network,
  Plug,
  RefreshCw,
  Search,
  Sparkles,
  Sun,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  client,
  type EnterpriseStatus,
  type SearchHit,
  type VaultOverview,
} from "./api/client";
import { RainLockup } from "./components/RainBrand";
import { ConnectionsView } from "./views/ConnectionsView";
import { EnterpriseGatewayView } from "./views/EnterpriseGatewayView";
import { GenUiStudio } from "./views/GenUiStudio";
import { GraphExplorer } from "./views/GraphExplorer";
import { MeetingsView } from "./views/MeetingsView";
import { type AppTabId, MindHomeView } from "./views/MindHomeView";
import { NotesStudio } from "./views/NotesStudio";
import { OrbsConsole } from "./views/OrbsConsole";
import { TasksBoard } from "./views/TasksBoard";

export function App() {
  const [tab, setTab] = useState<AppTabId>("mind");
  const [overview, setOverview] = useState<VaultOverview | null>(null);
  const [enterprise, setEnterprise] = useState<EnterpriseStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [selectedNoteId, setSelectedNoteId] = useState<string | null>(null);
  const [theme, setTheme] = useState<"light" | "dark">("light");
  const [toast, setToast] = useState<string | null>(null);

  // Instant SQLite FTS5 search state
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [searchOpen, setSearchOpen] = useState(false);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const toastTimerRef = useRef<number | null>(null);

  const say = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimerRef.current) {
      window.clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = window.setTimeout(() => setToast(null), 3800);
  }, []);

  const loadOverview = useCallback(async (silent = false) => {
    if (!silent) setLoading(true);
    setRefreshing(true);
    try {
      const [data, ent] = await Promise.all([
        client.overview(),
        client.enterpriseStatus().catch(() => null),
      ]);
      setOverview(data);
      if (ent) setEnterprise(ent);
      setError(null);
    } catch (ex) {
      setError(ex instanceof Error ? ex.message : "Could not reach local Rust brain server.");
    } finally {
      setLoading(false);
      setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    void loadOverview(false);
  }, [loadOverview]);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        searchInputRef.current?.focus();
      } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "n") {
        e.preventDefault();
        setTab("notes");
      } else if (e.key === "Escape") {
        setSearchOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    const trimmed = query.trim();
    if (!trimmed) {
      setHits([]);
      return;
    }
    const id = window.setTimeout(async () => {
      try {
        const res = await client.search(trimmed);
        setHits(res.results);
        setSearchOpen(true);
      } catch {
        setHits([]);
      }
    }, 120);
    return () => window.clearTimeout(id);
  }, [query]);

  const openNote = useCallback((noteId: string) => {
    setSelectedNoteId(noteId);
    setTab("notes");
    setSearchOpen(false);
  }, []);

  const openSearchHit = (hit: SearchHit) => {
    setSearchOpen(false);
    setQuery("");
    if (hit.kind === "note") {
      openNote(hit.id);
    } else if (hit.kind === "meeting") {
      setTab("meetings");
    } else if (hit.kind === "task") {
      setTab("tasks");
    } else if (hit.kind === "orb") {
      setTab("orbs");
    } else {
      setTab("genui");
    }
  };

  const openTasks = overview ? overview.tasks.filter((t) => t.status !== "done" && t.status !== "cancelled").length : 0;
  const activeOrbs = overview ? overview.orbs.filter((o) => !o.paused).length : 0;

  return (
    <div className="lb-shell">
      <aside className="lb-sidebar" aria-label="Primary navigation">
        <RainLockup subtitle="by rain" />

        {overview && (
          <div className="lb-vault-card" title={overview.workspace_path}>
            <div className="lb-vault-name">{overview.manifest.name}</div>
            <div className="lb-vault-path">{overview.workspace_path}</div>
          </div>
        )}

        <nav className="lb-nav">
          <div className="lb-nav-label">Mind</div>
          <button
            type="button"
            className={`lb-nav-btn ${tab === "mind" ? "active" : ""}`}
            onClick={() => setTab("mind")}
          >
            <span className="lb-nav-btn-left">
              <Bot size={15} />
              <span>Mind &amp; Ask</span>
            </span>
            {overview && <span className="lb-nav-badge">{overview.insights.insights.length}</span>}
          </button>

          <button
            type="button"
            className={`lb-nav-btn ${tab === "notes" ? "active" : ""}`}
            onClick={() => setTab("notes")}
          >
            <span className="lb-nav-btn-left">
              <FileText size={15} />
              <span>Notes Studio</span>
            </span>
            {overview && <span className="lb-nav-badge">{overview.notes.length}</span>}
          </button>

          <button
            type="button"
            className={`lb-nav-btn ${tab === "meetings" ? "active" : ""}`}
            onClick={() => setTab("meetings")}
          >
            <span className="lb-nav-btn-left">
              <Mic size={15} />
              <span>Meetings</span>
            </span>
            {overview && <span className="lb-nav-badge">{overview.meetings.length}</span>}
          </button>

          <button
            type="button"
            className={`lb-nav-btn ${tab === "connections" ? "active" : ""}`}
            onClick={() => setTab("connections")}
          >
            <span className="lb-nav-btn-left">
              <Plug size={15} />
              <span>Connections</span>
            </span>
            <span className="lb-nav-badge">8 Mac</span>
          </button>

          <div className="lb-nav-label">Enterprise</div>
          <button
            type="button"
            className={`lb-nav-btn ${tab === "gateway" ? "active" : ""}`}
            onClick={() => setTab("gateway")}
            data-testid="lb-nav-gateway"
          >
            <span className="lb-nav-btn-left">
              <Building2 size={15} />
              <span>Enterprise Gateway</span>
            </span>
            <span className="lb-nav-badge">
              {enterprise?.connected ? `${enterprise.targets.length} dept` : "Sign In"}
            </span>
          </button>

          <div className="lb-nav-label">Intelligence</div>
          <button
            type="button"
            className={`lb-nav-btn ${tab === "genui" ? "active" : ""}`}
            onClick={() => setTab("genui")}
          >
            <span className="lb-nav-btn-left">
              <Sparkles size={15} />
              <span>GenUI Canvas</span>
            </span>
            {overview && <span className="lb-nav-badge">{overview.saved_views.length}</span>}
          </button>

          <button
            type="button"
            className={`lb-nav-btn ${tab === "graph" ? "active" : ""}`}
            onClick={() => setTab("graph")}
          >
            <span className="lb-nav-btn-left">
              <Network size={15} />
              <span>Knowledge Graph</span>
            </span>
            {overview && <span className="lb-nav-badge">{overview.graph.nodes.length}</span>}
          </button>

          <button
            type="button"
            className={`lb-nav-btn ${tab === "tasks" ? "active" : ""}`}
            onClick={() => setTab("tasks")}
          >
            <span className="lb-nav-btn-left">
              <CheckSquare size={15} />
              <span>Tasks &amp; Reminders</span>
            </span>
            <span className="lb-nav-badge">{openTasks}</span>
          </button>

          <button
            type="button"
            className={`lb-nav-btn ${tab === "orbs" ? "active" : ""}`}
            onClick={() => setTab("orbs")}
          >
            <span className="lb-nav-btn-left">
              <Compass size={15} />
              <span>Automations</span>
            </span>
            <span className="lb-nav-badge">{activeOrbs}</span>
          </button>
        </nav>

        <div className="lb-sidebar-foot">
          <button
            type="button"
            className="lb-mcp-pill"
            onClick={() => setTab("connections")}
            title="Inspect stdio and Streamable HTTP MCP endpoints"
            style={{ cursor: "pointer" }}
          >
            <span>MCP Ready · 18 Tools</span>
            <span>●</span>
          </button>
          <div style={{ fontSize: 11, color: "rgba(233, 238, 234, 0.56)", paddingLeft: 2 }}>
            Rain falls. Expertise rises.
          </div>
        </div>
      </aside>

      <div className="lb-main">
        <header className="lb-topbar">
          <div className="lb-search-wrap">
            <Search size={14} className="lb-search-icon" />
            <input
              ref={searchInputRef}
              type="search"
              className="lb-search-input"
              placeholder="Search Notes, Meetings, Messages & Tasks (Cmd/Ctrl + K)..."
              value={query}
              onFocus={() => hits.length > 0 && setSearchOpen(true)}
              onChange={(e) => setQuery(e.target.value)}
              aria-label="Search local vault"
            />
            {searchOpen && hits.length > 0 && (
              <div className="lb-search-dropdown" role="listbox">
                {hits.map((hit) => (
                  <button
                    key={`${hit.kind}:${hit.id}`}
                    type="button"
                    className="lb-search-hit"
                    onClick={() => openSearchHit(hit)}
                  >
                    <div style={{ display: "flex", justifyContent: "space-between", gap: 8 }}>
                      <strong style={{ fontSize: 13 }}>{hit.title}</strong>
                      <span className="chip" style={{ textTransform: "uppercase" }}>
                        {hit.kind}
                      </span>
                    </div>
                    <span style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>
                      {hit.snippet}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            {overview && (
              <button
                type="button"
                className={`chip ${
                  overview.health.score >= 75
                    ? "pousse"
                    : overview.health.score >= 45
                      ? "eclaircie"
                      : ""
                }`}
                onClick={() => setTab("genui")}
                style={{ cursor: "pointer", padding: "5px 10px" }}
                title="Local brain health index"
              >
                Health {overview.health.score}/100
              </button>
            )}
            <button
              type="button"
              className="btn sm"
              onClick={() => void loadOverview(true)}
              disabled={refreshing}
              title="Re-index Markdown files from disk"
            >
              <RefreshCw size={13} />
              <span>{refreshing ? "Syncing..." : "Re-index"}</span>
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

        <main className="lb-scroll" onClick={() => searchOpen && setSearchOpen(false)}>
          {loading && !overview ? (
            <div className="panel-card" style={{ maxWidth: 460, margin: "40px auto", textAlign: "center" }}>
              <h2 style={{ fontFamily: "var(--font-display)", margin: 0 }}>Warming up Local Brain...</h2>
              <p style={{ margin: 0, color: "var(--ink-muted)" }}>
                Indexing Apple Notes, Meetings, Tasks, Autonomous Orbs, and FTS5 graph edges in Rust.
              </p>
            </div>
          ) : error && !overview ? (
            <div className="panel-card" style={{ maxWidth: 520, margin: "40px auto" }}>
              <h2 style={{ fontFamily: "var(--font-display)", margin: 0 }}>Local Rust engine offline</h2>
              <p style={{ margin: 0, color: "var(--ink-muted)" }}>{error}</p>
              <div>
                <button type="button" className="btn primary" onClick={() => void loadOverview(false)}>
                  Retry connection
                </button>
              </div>
            </div>
          ) : overview ? (
            <>
              {tab === "mind" && (
                <MindHomeView
                  overview={overview}
                  enterprise={enterprise}
                  onRefresh={() => void loadOverview(true)}
                  onOpenNote={openNote}
                  onNavigate={setTab}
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
              {tab === "connections" && (
                <ConnectionsView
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
                  onNavigate={(t) => setTab(t === "connect" ? "connections" : t)}
                  say={say}
                />
              )}
              {tab === "graph" && (
                <GraphExplorer
                  overview={overview}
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
            </>
          ) : null}
        </main>
      </div>

      {toast && (
        <div className="toast" role="status" aria-live="polite">
          {toast}
        </div>
      )}
    </div>
  );
}
