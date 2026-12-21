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
  Plus,
  Search,
  Shield,
  Sparkles,
  Sun,
  X,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { client, type SearchHit } from "../api/client";
import type { AppTabId } from "../views/MindHomeView";

interface CommandPaletteProps {
  open: boolean;
  onClose: () => void;
  onSelectHit: (hit: SearchHit) => void;
  onNavigate: (tab: AppTabId) => void;
  onQuickAsk: (prompt: string) => void;
  onQuickCapture: (text: string) => void;
  onToggleTheme: () => void;
  onTogglePrivacy: () => void;
  theme: "light" | "dark";
  onDeviceOnly: boolean;
}

interface QuickAction {
  id: string;
  label: string;
  detail: string;
  badge: string;
  icon: "ask" | "capture" | "note" | "meeting" | "nav" | "privacy" | "theme";
  run: () => void;
}

export function CommandPalette({
  open,
  onClose,
  onSelectHit,
  onNavigate,
  onQuickAsk,
  onQuickCapture,
  onToggleTheme,
  onTogglePrivacy,
  theme,
  onDeviceOnly,
}: CommandPaletteProps) {
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [elapsedMs, setElapsedMs] = useState<number | null>(null);
  const [activeIndex, setActiveIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (open) {
      setActiveIndex(0);
      window.setTimeout(() => inputRef.current?.focus(), 10);
    } else {
      setQuery("");
      setHits([]);
      setElapsedMs(null);
    }
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const trimmed = query.trim();
    if (!trimmed) {
      setHits([]);
      setElapsedMs(null);
      return;
    }
    let cancelled = false;
    const id = window.setTimeout(async () => {
      try {
        const res = await client.search(trimmed);
        if (!cancelled) {
          setHits(res.results);
          setElapsedMs(typeof res.elapsedMs === "number" ? res.elapsedMs : null);
          setActiveIndex(0);
        }
      } catch {
        if (!cancelled) {
          setHits([]);
          setElapsedMs(null);
        }
      }
    }, 90);
    return () => {
      cancelled = true;
      window.clearTimeout(id);
    };
  }, [query, open]);

  const actions = useMemo<QuickAction[]>(() => {
    const trimmed = query.trim();
    const list: QuickAction[] = [];
    if (trimmed) {
      list.push({
        id: "ask-inline",
        label: `Ask Mind: "${trimmed}"`,
        detail: "Run grounded Hybrid RRF Personal Agent with citations",
        badge: "Agent",
        icon: "ask",
        run: () => {
          onQuickAsk(trimmed);
          onClose();
        },
      });
      list.push({
        id: "capture-inline",
        label: `Save Note: "${trimmed}"`,
        detail: "Capture locally into Quick Notes on disk",
        badge: "Capture",
        icon: "capture",
        run: () => {
          onQuickCapture(trimmed);
          onClose();
        },
      });
    } else {
      list.push(
        {
          id: "nav-today",
          label: "Today — Command Hub",
          detail: "Daily focus, live schedule, tasks, and quick capture orb",
          badge: "View",
          icon: "nav",
          run: () => {
            onNavigate("today");
            onClose();
          },
        },
        {
          id: "nav-brain",
          label: "Living Brain (3D Obsidian Studio)",
          detail: "Interactive 3D neural brain with firing synapses and instant peek",
          badge: "View",
          icon: "ask",
          run: () => {
            onNavigate("brain");
            onClose();
          },
        },
        {
          id: "nav-mind",
          label: "Mind & Ask",
          detail: "Conversational agent with Hybrid RRF citations",
          badge: "View",
          icon: "ask",
          run: () => {
            onNavigate("mind");
            onClose();
          },
        },
        {
          id: "nav-notes",
          label: "New Note in Notes Studio",
          detail: "3-pane Apple Notes studio with checklists & AES-256-GCM lock",
          badge: "⌘N",
          icon: "note",
          run: () => {
            onNavigate("notes");
            onClose();
          },
        },
        {
          id: "nav-graph",
          label: "Hindsight Knowledge Graph",
          detail: "Cognitive ontology constellation, entities, and CARA Reflect",
          badge: "View",
          icon: "nav",
          run: () => {
            onNavigate("graph");
            onClose();
          },
        },
        {
          id: "nav-connections",
          label: "Connections & Apps (Settings)",
          detail: "Settings → Connections: Gmail, Calendar, Drive, Slack, Notion, GitHub, 8 Mac apps & MCP",
          badge: "Settings",
          icon: "nav",
          run: () => {
            onNavigate("connections");
            onClose();
          },
        },
        {
          id: "nav-gateway",
          label: "Enterprise Brain",
          detail: "Privacy Firewall preview, explicit confirmation gate, and department skill sync",
          badge: "View",
          icon: "nav",
          run: () => {
            onNavigate("gateway");
            onClose();
          },
        },
        {
          id: "nav-settings",
          label: "Settings",
          detail: "Vault, Connections & Apps, Proactive Alerts, AI models, Keychain & theme",
          badge: "⌘,",
          icon: "nav",
          run: () => {
            onNavigate("settings");
            onClose();
          },
        },
        {
          id: "toggle-privacy",
          label: onDeviceOnly ? "Unlock Cloud BYO Models" : "Enable On-Device Only Lock",
          detail: onDeviceOnly
            ? "Currently refusing all outbound cloud LLM calls"
            : "Enforce zero outbound LLM traffic at the Rust server layer",
          badge: "Privacy",
          icon: "privacy",
          run: () => {
            onTogglePrivacy();
            onClose();
          },
        },
        {
          id: "toggle-theme",
          label: `Switch to ${theme === "light" ? "Dark" : "Light"} Appearance`,
          detail: "Toggle Mercury machined desktop palette",
          badge: "Theme",
          icon: "theme",
          run: () => {
            onToggleTheme();
            onClose();
          },
        },
      );
    }
    return list;
  }, [query, onQuickAsk, onQuickCapture, onNavigate, onTogglePrivacy, onToggleTheme, onClose, theme, onDeviceOnly]);

  const combined = useMemo(() => {
    const items: Array<{ key: string; run: () => void }> = [];
    for (const h of hits) {
      items.push({
        key: `hit:${h.kind}:${h.id}`,
        run: () => {
          onSelectHit(h);
          onClose();
        },
      });
    }
    for (const a of actions) {
      items.push({ key: `act:${a.id}`, run: a.run });
    }
    return items;
  }, [hits, actions, onSelectHit, onClose]);

  if (!open) return null;

  const renderIcon = (kind: string) => {
    switch (kind) {
      case "note":
        return <FileText size={15} />;
      case "meeting":
        return <Mic size={15} />;
      case "task":
        return <CheckSquare size={15} />;
      case "orb":
        return <Compass size={15} />;
      case "skill":
        return <Sparkles size={15} />;
      case "ask":
        return <Bot size={15} />;
      case "capture":
        return <Plus size={15} />;
      case "privacy":
        return <Shield size={15} />;
      case "theme":
        return theme === "light" ? <Moon size={15} /> : <Sun size={15} />;
      default:
        return <Plug size={15} />;
    }
  };

  return (
    <div
      className="cmdk-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="Mercury Spotlight Command Bar"
      data-testid="lb-command-palette"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="cmdk-dialog">
        <div className="cmdk-input-row">
          <Search size={16} style={{ color: "var(--ink-muted)", flexShrink: 0 }} />
          <input
            ref={inputRef}
            type="text"
            className="cmdk-input"
            placeholder="Search notes, meetings, tasks — or ask your Mind…"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                onClose();
              } else if (e.key === "ArrowDown") {
                e.preventDefault();
                setActiveIndex((idx) => (combined.length ? (idx + 1) % combined.length : 0));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setActiveIndex((idx) => (combined.length ? (idx - 1 + combined.length) % combined.length : 0));
              } else if (e.key === "Enter" && combined[activeIndex]) {
                e.preventDefault();
                combined[activeIndex].run();
              }
            }}
            aria-label="Spotlight search and command input"
          />
          {elapsedMs !== null ? (
            <span className="chip pousse">{elapsedMs.toFixed(2)} ms · RRF</span>
          ) : null}
          <button
            type="button"
            className="btn ghost sm icon-only"
            onClick={onClose}
            aria-label="Close Spotlight"
          >
            <X size={14} />
          </button>
        </div>

        <div className="cmdk-results" role="listbox">
          {hits.length > 0 ? (
            <>
              <div className="cmdk-section">Hybrid Semantic + FTS5 Matches</div>
              {hits.map((hit, idx) => (
                <button
                  key={`${hit.kind}:${hit.id}`}
                  type="button"
                  className={`cmdk-item ${activeIndex === idx ? "active" : ""}`}
                  onMouseEnter={() => setActiveIndex(idx)}
                  onClick={() => {
                    onSelectHit(hit);
                    onClose();
                  }}
                >
                  <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
                    <span style={{ color: "var(--ink-muted)", display: "inline-flex" }}>
                      {renderIcon(hit.kind)}
                    </span>
                    <div className="cmdk-item-main">
                      <span className="cmdk-item-title">{hit.title}</span>
                      <span className="cmdk-item-sub">{hit.snippet}</span>
                    </div>
                  </div>
                  <span className="chip">{hit.kind}</span>
                </button>
              ))}
            </>
          ) : null}

          <div className="cmdk-section">{query.trim() ? "Instant Actions" : "Jump & Commands"}</div>
          {actions.map((act, i) => {
            const globalIdx = hits.length + i;
            return (
              <button
                key={act.id}
                type="button"
                className={`cmdk-item ${activeIndex === globalIdx ? "active" : ""}`}
                onMouseEnter={() => setActiveIndex(globalIdx)}
                onClick={act.run}
              >
                <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
                  <span style={{ color: "var(--ink-muted)", display: "inline-flex" }}>
                    {act.id === "nav-gateway" ? (
                      <Building2 size={15} />
                    ) : act.id === "nav-graph" ? (
                      <Network size={15} />
                    ) : (
                      renderIcon(act.icon)
                    )}
                  </span>
                  <div className="cmdk-item-main">
                    <span className="cmdk-item-title">{act.label}</span>
                    <span className="cmdk-item-sub">{act.detail}</span>
                  </div>
                </div>
                <span className="chip">{act.badge}</span>
              </button>
            );
          })}
        </div>

        <div className="cmdk-foot">
          <span>
            <span className="kbd">↑</span> <span className="kbd">↓</span> navigate ·{" "}
            <span className="kbd">⏎</span> select · <span className="kbd">Esc</span> close
          </span>
          <span>Local Rust SQLite WAL + Hybrid RRF · Locked notes excluded</span>
        </div>
      </div>
    </div>
  );
}
