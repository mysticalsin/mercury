import {
  ArrowRight,
  Bot,
  Building2,
  Cpu,
  Laptop,
  MessageSquarePlus,
  Plus,
  Send,
  Shield,
  Sparkles,
  Trash2,
  Wrench,
} from "lucide-react";
import { useEffect, useState } from "react";
import {
  client,
  type ChatThread,
  type EnterpriseStatus,
  type PrivacySettings,
  type VaultOverview,
} from "../api/client";

export type AppTabId =
  | "mind"
  | "notes"
  | "meetings"
  | "connections"
  | "gateway"
  | "genui"
  | "graph"
  | "tasks"
  | "orbs";

interface MindHomeViewProps {
  overview: VaultOverview;
  enterprise: EnterpriseStatus | null;
  onRefresh: () => void;
  onOpenNote: (noteId: string) => void;
  onNavigate: (tab: AppTabId) => void;
  say: (msg: string) => void;
}

const STARTER_PROMPTS = [
  "What is due this week across my tasks?",
  "Summarize my DORA margin rules and key notes",
  "Remind me tomorrow at 10 to review the Solara Wind bid",
  "What enterprise decisions are ready to share?",
];

export function MindHomeView({
  overview,
  enterprise,
  onRefresh,
  onOpenNote,
  onNavigate,
  say,
}: MindHomeViewProps) {
  const [threads, setThreads] = useState<ChatThread[]>([]);
  const [activeThreadId, setActiveThreadId] = useState<string | null>(null);
  const [prompt, setPrompt] = useState("");
  const [includeEnterprise, setIncludeEnterprise] = useState(Boolean(enterprise?.connected));
  const [asking, setAsking] = useState(false);

  // Quick capture bar
  const [captureTitle, setCaptureTitle] = useState("");
  const [captureBody, setCaptureBody] = useState("");
  const [capturing, setCapturing] = useState(false);

  // Sovereignty / privacy bar
  const [privacy, setPrivacy] = useState<PrivacySettings>({
    storageMode: "this_mac",
    modelMode: "on_device_only",
    mcpSafeAppendOnly: true,
  });

  useEffect(() => {
    void client
      .agentThreads()
      .then((res) => {
        setThreads(res.threads);
        if (res.threads.length > 0 && !activeThreadId) {
          setActiveThreadId(res.threads[0].id);
        }
      })
      .catch(() => {});
    void client
      .privacy()
      .then(setPrivacy)
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (enterprise?.connected) {
      setIncludeEnterprise(true);
    }
  }, [enterprise?.connected]);

  const activeThread = threads.find((t) => t.id === activeThreadId) ?? null;

  const submitAsk = async (textOverride?: string) => {
    const q = (textOverride ?? prompt).trim();
    if (!q || asking) return;
    setAsking(true);
    try {
      const res = await client.askMind({
        prompt: q,
        threadId: activeThreadId ?? undefined,
        includeEnterprise: includeEnterprise && Boolean(enterprise?.connected),
      });
      setThreads((prev) => [res.thread, ...prev.filter((t) => t.id !== res.thread.id)]);
      setActiveThreadId(res.thread.id);
      setPrompt("");
      if (res.reply.toolCalls.some((tc) => tc.tool === "create_reminder_task" && tc.ok)) {
        onRefresh();
      }
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not reach local Mind agent.");
    } finally {
      setAsking(false);
    }
  };

  const quickCapture = async () => {
    const title = captureTitle.trim();
    const rawBody = captureBody.trim();
    if (!title && !rawBody) return;
    setCapturing(true);
    try {
      const finalTitle = title || rawBody.slice(0, 56);
      const formattedBody = (rawBody || finalTitle).replace(/\s+(?=-\s\[[ xX]\]\s)/g, "\n");
      const res = await client.upsertNote({
        title: finalTitle,
        body: formattedBody,
        folder: "Quick Notes",
        category: "capture",
        tags: ["quick-capture"],
      });
      setCaptureTitle("");
      setCaptureBody("");
      say(`Captured "${res.note.title}" locally in Quick Notes.`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Quick capture failed.");
    } finally {
      setCapturing(false);
    }
  };

  const toggleModelMode = async () => {
    const next: PrivacySettings = {
      ...privacy,
      modelMode: privacy.modelMode === "on_device_only" ? "cloud_enabled" : "on_device_only",
    };
    try {
      const res = await client.setPrivacy(next);
      setPrivacy(res.privacy);
      say(
        res.privacy.modelMode === "on_device_only"
          ? "Privacy lock on: on-device Rust & local Ollama models only."
          : "Cloud BYO models unlocked (Claude / OpenAI-compatible).",
      );
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not update privacy mode.");
    }
  };

  const removeThread = async (id: string) => {
    try {
      await client.deleteThread(id);
      setThreads((prev) => prev.filter((t) => t.id !== id));
      if (activeThreadId === id) setActiveThreadId(null);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not delete chat thread.");
    }
  };

  const insights = overview.insights;

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16 }} data-testid="lb-mind-home">
      {/* Sovereignty & Mind Status Bar */}
      <section className="rain-hero">
        <div className="rain-hero-inner">
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-start", gap: 12, flexWrap: "wrap" }}>
            <div>
              <h1>Your Mind, Sovereign on This Mac</h1>
              <p className="rain-hero-sub">
                {overview.notes.length} local notes, {overview.meetings.length} meetings,{" "}
                {overview.tasks.filter((t) => t.status !== "done").length} open tasks, and{" "}
                {overview.skills.length} skills indexed in Rust SQLite FTS5.
              </p>
            </div>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <button
                type="button"
                className="lens-pill active"
                onClick={() => void toggleModelMode()}
                data-testid="lb-model-privacy-toggle"
              >
                <Cpu size={12} style={{ marginRight: 5, verticalAlign: "-2px" }} />
                {privacy.modelMode === "on_device_only" ? "On-Device Only" : "Cloud Models Allowed"}
              </button>
              <button
                type="button"
                className="lens-pill"
                onClick={() => onNavigate("gateway")}
              >
                {enterprise?.connected ? (
                  <>
                    <Building2 size={12} style={{ marginRight: 5, verticalAlign: "-2px" }} />
                    Gateway: {enterprise.targets.length} Dept Brain(s)
                  </>
                ) : (
                  <>
                    <Laptop size={12} style={{ marginRight: 5, verticalAlign: "-2px" }} />
                    This Mac Only · Connect Enterprise
                  </>
                )}
              </button>
            </div>
          </div>

          {/* Quick Capture Bar */}
          <div className="genui-prompt-form" style={{ marginTop: 4 }}>
            <input
              type="text"
              className="genui-prompt-input"
              style={{ maxWidth: 240 }}
              placeholder="Quick Note title..."
              value={captureTitle}
              onChange={(e) => setCaptureTitle(e.target.value)}
            />
            <input
              type="text"
              className="genui-prompt-input"
              placeholder="Capture thought, link, client fact, or - [ ] checklist item locally..."
              value={captureBody}
              onChange={(e) => setCaptureBody(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && void quickCapture()}
            />
            <button
              type="button"
              className="btn pousse"
              disabled={capturing || (!captureTitle.trim() && !captureBody.trim())}
              onClick={() => void quickCapture()}
              data-testid="lb-quick-capture-btn"
            >
              <Plus size={14} /> Capture
            </button>
          </div>
        </div>
      </section>

      {/* Main Halos Split: Ask your Mind Agent + Proactive Insights */}
      <div className="mind-grid">
        {/* Left: Conversational Personal Agent Harness */}
        <section className="panel-card mind-chat-panel" aria-label="Ask your Mind Personal Agent">
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <Bot size={17} />
              <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 16 }}>
                Ask your Mind
              </h2>
            </div>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              {enterprise?.connected ? (
                <label style={{ display: "inline-flex", alignItems: "center", gap: 5, fontSize: 12, cursor: "pointer" }}>
                  <input
                    type="checkbox"
                    checked={includeEnterprise}
                    onChange={(e) => setIncludeEnterprise(e.target.checked)}
                  />
                  <span>Include Enterprise Brains ({enterprise.targets.length})</span>
                </label>
              ) : null}
              <button
                type="button"
                className="btn sm ghost"
                onClick={() => setActiveThreadId(null)}
                title="Start fresh thread"
              >
                <MessageSquarePlus size={13} /> New Chat
              </button>
            </div>
          </div>

          {threads.length > 0 ? (
            <div style={{ display: "flex", gap: 6, overflowX: "auto", paddingBottom: 2 }}>
              {threads.slice(0, 6).map((t) => (
                <span
                  key={t.id}
                  className={`chip ${activeThread?.id === t.id ? "pousse" : ""}`}
                  style={{ cursor: "pointer", maxWidth: 210 }}
                >
                  <button
                    type="button"
                    onClick={() => setActiveThreadId(t.id)}
                    style={{
                      background: "transparent",
                      border: 0,
                      color: "inherit",
                      cursor: "pointer",
                      font: "inherit",
                      padding: 0,
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      whiteSpace: "nowrap",
                    }}
                  >
                    {t.title}
                  </button>
                  <button
                    type="button"
                    aria-label="Delete thread"
                    onClick={() => void removeThread(t.id)}
                    style={{ background: "transparent", border: 0, color: "inherit", cursor: "pointer", padding: 0, display: "inline-flex" }}
                  >
                    <Trash2 size={10} />
                  </button>
                </span>
              ))}
            </div>
          ) : null}

          <div className="mind-messages" data-testid="lb-mind-messages">
            {!activeThread || activeThread.messages.length === 0 ? (
              <div style={{ display: "flex", flexDirection: "column", gap: 10, padding: "18px 8px" }}>
                <p style={{ margin: 0, color: "var(--ink-muted)", fontSize: 13 }}>
                  Ask anything across your Apple Notes, Obsidian vault, Messages, Meetings, Tasks,
                  and authorized Enterprise Department Brains. Every answer cites its source.
                </p>
                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  {STARTER_PROMPTS.map((sp) => (
                    <button
                      key={sp}
                      type="button"
                      className="btn sm"
                      onClick={() => void submitAsk(sp)}
                    >
                      <Sparkles size={12} /> {sp}
                    </button>
                  ))}
                </div>
              </div>
            ) : (
              activeThread.messages.map((m) => (
                <div
                  key={m.id}
                  className={`mind-bubble ${m.role === "user" ? "user" : "assistant"}`}
                >
                  <div style={{ fontSize: 13, whiteSpace: "pre-wrap" }}>
                    {m.text.split(/(\*\*[^*]+\*\*)/g).map((part, idx) =>
                      part.startsWith("**") && part.endsWith("**") && part.length > 4 ? (
                        <strong key={idx}>{part.slice(2, -2)}</strong>
                      ) : (
                        <span key={idx}>{part}</span>
                      ),
                    )}
                  </div>

                  {m.toolCalls && m.toolCalls.length > 0 ? (
                    <div style={{ display: "flex", gap: 5, flexWrap: "wrap", marginTop: 8 }}>
                      {m.toolCalls.map((tc, i) => (
                        <span key={i} className="chip" title={tc.summary}>
                          <Wrench size={10} /> {tc.tool}: {tc.summary.slice(0, 48)}
                        </span>
                      ))}
                    </div>
                  ) : null}

                  {m.citations && m.citations.length > 0 ? (
                    <div style={{ display: "flex", gap: 5, flexWrap: "wrap", marginTop: 8 }}>
                      {m.citations.map((c) => (
                        <button
                          key={`${c.kind}-${c.id}-${c.index}`}
                          type="button"
                          className={`chip ${c.kind === "enterprise" ? "eclaircie" : "pousse"}`}
                          style={{ cursor: "pointer" }}
                          onClick={() => {
                            if (c.kind === "note") onOpenNote(c.id);
                            else if (c.kind === "task") onNavigate("tasks");
                            else if (c.kind === "meeting") onNavigate("meetings");
                            else if (c.kind === "enterprise") onNavigate("gateway");
                          }}
                          title={c.excerpt}
                        >
                          [{c.index}] {c.title}
                        </button>
                      ))}
                    </div>
                  ) : null}
                </div>
              ))
            )}
          </div>

          <form
            style={{ display: "flex", gap: 8 }}
            onSubmit={(e) => {
              e.preventDefault();
              void submitAsk();
            }}
          >
            <input
              type="text"
              className="input"
              placeholder="Ask your Mind or type 'Remind me tomorrow at 10...' "
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
              data-testid="lb-mind-ask-input"
            />
            <button
              type="submit"
              className="btn primary"
              disabled={asking || !prompt.trim()}
              data-testid="lb-mind-ask-submit"
            >
              <Send size={14} /> {asking ? "Thinking..." : "Ask"}
            </button>
          </form>
        </section>

        {/* Right: Proactive Daily Brief & Insights */}
        <aside style={{ display: "flex", flexDirection: "column", gap: 12 }}>
          <section className="panel-card" aria-label="Proactive Insights">
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
              <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 16 }}>
                Proactive Insights
              </h2>
              <span className="chip pousse">{insights.insights.length} live</span>
            </div>
            <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
              {insights.headline}
            </p>
            <ul className="item-list">
              {insights.insights.map((ins) => (
                <li key={ins.id} className="item-row" style={{ flexDirection: "column", gap: 6 }}>
                  <div style={{ display: "flex", justifyContent: "space-between", width: "100%", gap: 8 }}>
                    <strong style={{ fontSize: 13 }}>{ins.title}</strong>
                    <span className={`chip ${ins.urgency === "high" ? "eclaircie" : ""}`}>
                      {ins.kind.replace("_", " ")}
                    </span>
                  </div>
                  <div style={{ fontSize: 12, color: "var(--ink-muted)" }}>{ins.detail}</div>
                  <div>
                    <button
                      type="button"
                      className="btn sm"
                      onClick={() => {
                        if (ins.targetTab === "notes" && ins.itemId) onOpenNote(ins.itemId);
                        else onNavigate(ins.targetTab as AppTabId);
                      }}
                    >
                      {ins.actionLabel} <ArrowRight size={12} />
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          </section>

          <section className="panel-card" aria-label="Sovereignty Guarantee">
            <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
              <Shield size={15} />
              <strong style={{ fontSize: 13.5 }}>Privacy-Firewalled Gateway</strong>
            </div>
            <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
              Personal notes, iMessages, and Locked Notes stay strictly on your Mac. Nothing reaches
              a company Department Brain until it clears the Privacy Firewall preview.
            </p>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <button type="button" className="btn sm pousse" onClick={() => onNavigate("gateway")}>
                Open Gateway
              </button>
              <button type="button" className="btn sm" onClick={() => onNavigate("connections")}>
                Mac Connectors
              </button>
            </div>
          </section>
        </aside>
      </div>
    </div>
  );
}
