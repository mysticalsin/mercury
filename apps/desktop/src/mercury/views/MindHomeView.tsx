import {
  ArrowRight,
  Bot,
  Building2,
  Calendar,
  Cpu,
  FileText,
  Link as LinkIcon,
  MessageSquarePlus,
  Paperclip,
  Plus,
  Send,
  Shield,
  Sparkles,
  Square,
  Trash2,
  Volume2,
  Wrench,
} from "lucide-react";
import { type ChangeEvent, useEffect, useRef, useState } from "react";
import {
  client,
  type ChatThread,
  type EnterpriseStatus,
  type PrivacySettings,
  type VaultOverview,
} from "../api/client";
import { SourceChip } from "../components/SourceChip";
import { useKept } from "../kept";
import type { Place } from "../places";
import {
  isSpeechSupported,
  listVoices,
  savedVoiceUri,
  saveVoiceUri,
  speakText,
  stopSpeaking,
  type VoiceChoice,
} from "../speech";

interface MindHomeViewProps {
  overview: VaultOverview;
  enterprise: EnterpriseStatus | null;
  privacy: PrivacySettings;
  onTogglePrivacy: () => void;
  pendingPrompt?: string | null;
  onConsumePendingPrompt?: () => void;
  onRefresh: () => void;
  onOpenNote: (noteId: string) => void;
  onNavigate: (place: Place) => void;
  go: (route: string) => void;
  say: (msg: string) => void;
}

const STARTER_PROMPTS = [
  {
    icon: "tasks",
    text: "What is due this week across my tasks?",
  },
  {
    icon: "notes",
    text: "Summarize our DORA profitability rules and margin floor",
  },
  {
    icon: "meeting",
    text: "What decisions and risks came out of recent meetings?",
  },
  {
    icon: "remind",
    text: "Remind me tomorrow to review the Frankfurt Bank redline",
  },
];

type CaptureTab = "note" | "link" | "file";

function renderFormattedLine(line: string, lineIdx: number) {
  const tokens = line.split(/(\*\*[^*]+\*\*|`[^`]+`)/g);
  return (
    <span key={lineIdx}>
      {tokens.map((part, idx) => {
        if (part.startsWith("**") && part.endsWith("**") && part.length > 4) {
          return <strong key={idx}>{part.slice(2, -2)}</strong>;
        }
        if (part.startsWith("`") && part.endsWith("`") && part.length > 2) {
          return (
            <code
              key={idx}
              style={{
                padding: "1px 5px",
                borderRadius: 4,
                background: "var(--surface)",
                border: "1px solid var(--border)",
              }}
            >
              {part.slice(1, -1)}
            </code>
          );
        }
        return <span key={idx}>{part}</span>;
      })}
    </span>
  );
}

export function MindHomeView({
  overview,
  enterprise,
  privacy,
  onTogglePrivacy,
  pendingPrompt,
  onConsumePendingPrompt,
  onRefresh,
  onOpenNote,
  onNavigate,
  go,
  say,
}: MindHomeViewProps) {
  const [threads, setThreads] = useState<ChatThread[]>([]);
  const [activeThreadId, setActiveThreadId] = useState<string | null>(null);
  const [prompt, setPrompt] = useKept("ask");
  const [includeEnterprise, setIncludeEnterprise] = useState(Boolean(enterprise?.connected));
  const [asking, setAsking] = useState(false);

  // Context Store Quick Capture (Note | Link | File)
  const [captureTab, setCaptureTab] = useState<CaptureTab>("note");
  const [captureTitle, setCaptureTitle] = useKept("capture.title");
  const [captureBody, setCaptureBody] = useKept("capture.body");
  const [linkUrl, setLinkUrl] = useState("");
  const [linkNote, setLinkNote] = useState("");
  const [capturing, setCapturing] = useState(false);
  const [voices, setVoices] = useState<VoiceChoice[]>(() => listVoices());
  const [voiceUri, setVoiceUri] = useState<string>(() => savedVoiceUri());
  const [speakingMsgId, setSpeakingMsgId] = useState<string | null>(null);

  const messagesEndRef = useRef<HTMLDivElement | null>(null);
  const question = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!isSpeechSupported()) return;
    const syncVoices = () => setVoices(listVoices());
    syncVoices();
    const synth = window.speechSynthesis;
    if ("addEventListener" in synth) {
      synth.addEventListener("voiceschanged", syncVoices);
      return () => {
        synth.removeEventListener("voiceschanged", syncVoices);
        stopSpeaking();
      };
    }
    return () => stopSpeaking();
  }, []);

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
  }, []);

  useEffect(() => {
    if (enterprise?.connected) {
      setIncludeEnterprise(true);
    }
  }, [enterprise?.connected]);

  const activeThread = threads.find((t) => t.id === activeThreadId) ?? null;

  useEffect(() => {
    messagesEndRef.current?.scrollIntoView?.({ behavior: "smooth" });
  }, [activeThread?.messages.length]);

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
      setPrompt((now) => (now.trim() === q ? "" : now));
      if (
        res.reply.toolCalls.some(
          (tc) => (tc.tool === "create_reminder_task" || tc.tool === "save_memory_note") && tc.ok,
        )
      ) {
        onRefresh();
      }
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not reach local Mind agent");
    } finally {
      setAsking(false);
    }
  };

  useEffect(() => {
    if (pendingPrompt && pendingPrompt.trim()) {
      const q = pendingPrompt;
      onConsumePendingPrompt?.();
      void submitAsk(q);
    }
  }, [pendingPrompt]);

  const quickCaptureNote = async () => {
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
      say(`Saved "${res.note.title}" in Quick Notes`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Quick capture failed");
    } finally {
      setCapturing(false);
    }
  };

  const quickCaptureLink = async () => {
    const url = linkUrl.trim();
    if (!url) return;
    setCapturing(true);
    try {
      const normalized = url.startsWith("http://") || url.startsWith("https://") ? url : `https://${url}`;
      const res = await client.captureLink({
        url: normalized,
        title: captureTitle.trim() || undefined,
        note: linkNote.trim() || undefined,
        tags: ["link", "store"],
      });
      setCaptureTitle("");
      setLinkUrl("");
      setLinkNote("");
      say(`Saved link "${res.note.title}" in Links`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save link");
    } finally {
      setCapturing(false);
    }
  };

  const quickCaptureFile = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setCapturing(true);
    try {
      const created = await client.upsertNote({
        title: file.name,
        body: `Stored locally in Mercury Context Store.\n\n- File: \`${file.name}\`\n- Type: \`${file.type || "application/octet-stream"}\`\n- Size: ${Math.max(1, Math.round(file.size / 1024))} KB\n`,
        folder: "Store",
        category: file.type.startsWith("image/") ? "photo" : "file",
        tags: ["store", file.type.startsWith("image/") ? "photo" : "file"],
      });
      const buf = new Uint8Array(await file.arrayBuffer());
      let bin = "";
      for (const b of buf) bin += String.fromCharCode(b);
      await client.addAttachment(created.note.id, file.name, file.type || "application/octet-stream", btoa(bin));
      say(`Stored "${file.name}" locally in Store`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "File capture failed");
    } finally {
      setCapturing(false);
      e.target.value = "";
    }
  };

  const removeThread = async (id: string) => {
    try {
      await client.deleteThread(id);
      setThreads((prev) => prev.filter((t) => t.id !== id));
      if (activeThreadId === id) setActiveThreadId(null);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not delete chat thread");
    }
  };

  const insights = overview.insights;
  const openTasksCount = overview.tasks.filter(
    (t) => t.status !== "done" && t.status !== "cancelled",
  ).length;

  return (
    <div className="mind-workspace" data-testid="lb-mind-home">
      {/* Focal Moment #1: Serene Personal Agent + Context Capture Stage */}
      <section className="mind-stage" aria-label="Ask your Mind Personal Agent">
        <div className="mind-stage-head">
          <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
            <Bot size={16} />
            <h2 className="panel-title">Ask your Mind</h2>
            <span className="chip pousse">Hybrid RRF</span>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
            {isSpeechSupported() && voices.length > 0 ? (
              <select
                className="voice-select"
                aria-label="Spoken answer voice"
                value={voiceUri}
                onChange={(ev) => {
                  const next = ev.target.value;
                  setVoiceUri(next);
                  saveVoiceUri(next);
                }}
                data-testid="lb-voice-select"
              >
                <option value="">System voice</option>
                {voices.slice(0, 24).map((v) => (
                  <option key={v.uri} value={v.uri}>
                    {v.name} ({v.lang})
                  </option>
                ))}
              </select>
            ) : null}
            {enterprise?.connected ? (
              <label style={{ display: "inline-flex", alignItems: "center", gap: 5, fontSize: 12, cursor: "pointer", color: "var(--ink-secondary)" }}>
                <input
                  type="checkbox"
                  checked={includeEnterprise}
                  onChange={(e) => setIncludeEnterprise(e.target.checked)}
                />
                <span>Enterprise ({enterprise.targets.length})</span>
              </label>
            ) : null}
            <button
              type="button"
              className="btn sm"
              onClick={() => {
                stopSpeaking();
                setSpeakingMsgId(null);
                setActiveThreadId(null);
                question.current?.focus();
              }}
              title="Start a new thread"
            >
              <MessageSquarePlus size={13} /> New chat
            </button>
          </div>
        </div>

        {threads.length > 0 ? (
          <div className="mind-threads-bar" aria-label="Recent threads">
            {threads.slice(0, 7).map((t) => (
              <span
                key={t.id}
                className={`chip ${activeThread?.id === t.id ? "pousse" : ""}`}
                style={{ maxWidth: 220 }}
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
                    display: "block",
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
                  style={{
                    background: "transparent",
                    border: 0,
                    color: "inherit",
                    cursor: "pointer",
                    padding: 0,
                    display: "inline-flex",
                    opacity: 0.7,
                  }}
                >
                  <Trash2 size={10} />
                </button>
              </span>
            ))}
          </div>
        ) : null}

        <div className="mind-messages" data-testid="lb-mind-messages">
          {!activeThread || activeThread.messages.length === 0 ? (
            <div className="mind-welcome">
              <div>
                <h1>Your Mind, Sovereign on Disk</h1>
                <p className="mind-welcome-sub">
                  {overview.notes.length} notes, {overview.meetings.length} meeting
                  {overview.meetings.length === 1 ? "" : "s"}, {openTasksCount} open task
                  {openTasksCount === 1 ? "" : "s"}, and {overview.skills.length} skills indexed in
                  local Rust SQLite WAL + Hybrid RRF.
                </p>
              </div>

              {/* Quick Context Store Capture: Note | Link | File */}
              <div className="mind-capture-box" aria-label="Add context to your Mind">
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                  <div className="seg-tabs" role="tablist" aria-label="Capture type">
                    <button
                      type="button"
                      role="tab"
                      aria-selected={captureTab === "note"}
                      className={`seg-tab ${captureTab === "note" ? "active" : ""}`}
                      onClick={() => setCaptureTab("note")}
                    >
                      <FileText size={13} /> Note
                    </button>
                    <button
                      type="button"
                      role="tab"
                      aria-selected={captureTab === "link"}
                      className={`seg-tab ${captureTab === "link" ? "active" : ""}`}
                      onClick={() => setCaptureTab("link")}
                    >
                      <LinkIcon size={13} /> Link
                    </button>
                    <button
                      type="button"
                      role="tab"
                      aria-selected={captureTab === "file"}
                      className={`seg-tab ${captureTab === "file" ? "active" : ""}`}
                      onClick={() => setCaptureTab("file")}
                    >
                      <Paperclip size={13} /> File / Photo
                    </button>
                  </div>
                  <span style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>
                    Saved locally as plain Markdown
                  </span>
                </div>

                {captureTab === "note" ? (
                  <div className="fields">
                    <input
                      type="text"
                      className="input"
                      placeholder="Title (optional)"
                      value={captureTitle}
                      onChange={(e) => setCaptureTitle(e.target.value)}
                    />
                    <input
                      type="text"
                      className="input"
                      placeholder="Capture a thought, client fact, or - [ ] checklist…"
                      value={captureBody}
                      onChange={(e) => setCaptureBody(e.target.value)}
                      onKeyDown={(e) => e.key === "Enter" && void quickCaptureNote()}
                    />
                    <button
                      type="button"
                      className="btn pousse"
                      disabled={capturing || (!captureTitle.trim() && !captureBody.trim())}
                      onClick={() => void quickCaptureNote()}
                      data-testid="lb-quick-capture-btn"
                    >
                      <Plus size={14} /> Capture
                    </button>
                  </div>
                ) : captureTab === "link" ? (
                  <div className="fields">
                    <input
                      type="url"
                      className="input"
                      placeholder="https://example.com/article"
                      value={linkUrl}
                      onChange={(e) => setLinkUrl(e.target.value)}
                      onKeyDown={(e) => e.key === "Enter" && void quickCaptureLink()}
                      data-testid="lb-capture-link-url"
                    />
                    <input
                      type="text"
                      className="input"
                      placeholder="Note or context (optional)"
                      value={linkNote}
                      onChange={(e) => setLinkNote(e.target.value)}
                      onKeyDown={(e) => e.key === "Enter" && void quickCaptureLink()}
                    />
                    <button
                      type="button"
                      className="btn pousse"
                      disabled={capturing || !linkUrl.trim()}
                      onClick={() => void quickCaptureLink()}
                      data-testid="lb-capture-link-btn"
                    >
                      <LinkIcon size={13} /> Save Link
                    </button>
                  </div>
                ) : (
                  <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 12 }}>
                    <span style={{ fontSize: 12.5, color: "var(--ink-secondary)" }}>
                      Attach a PDF, image, screenshot, or document directly into your private local Store.
                    </span>
                    <label className="btn pousse" style={{ cursor: "pointer" }}>
                      <Paperclip size={13} /> {capturing ? "Saving…" : "Choose File"}
                      <input type="file" onChange={quickCaptureFile} hidden disabled={capturing} />
                    </label>
                  </div>
                )}
              </div>

              {/* Starter Prompts */}
              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <span style={{ fontSize: 12, fontWeight: 500, color: "var(--ink-muted)" }}>
                  Try asking your Mind
                </span>
                <div className="starter-grid">
                  {STARTER_PROMPTS.map((sp) => (
                    <button
                      key={sp.text}
                      type="button"
                      className="starter-card"
                      onClick={() => void submitAsk(sp.text)}
                    >
                      {sp.icon === "tasks" ? (
                        <Calendar size={14} />
                      ) : sp.icon === "notes" ? (
                        <FileText size={14} />
                      ) : (
                        <Sparkles size={14} />
                      )}
                      <span>{sp.text}</span>
                    </button>
                  ))}
                </div>
              </div>
            </div>
          ) : (
            <>
              {activeThread.messages.map((m) => (
                <div
                  key={m.id}
                  className={`mind-bubble ${m.role === "user" ? "user" : "assistant"}`}
                >
                  <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                    {m.text.split("\n").map((line, i) => {
                      const trimmed = line.trim();
                      if (!trimmed) return <div key={i} style={{ height: 4 }} />;
                      if (trimmed.startsWith("- ")) {
                        return (
                          <div key={i} style={{ display: "flex", gap: 8, paddingLeft: 4 }}>
                            <span style={{ color: "var(--ink-muted)" }}>·</span>
                            <div>{renderFormattedLine(trimmed.slice(2), i)}</div>
                          </div>
                        );
                      }
                      return <div key={i}>{renderFormattedLine(line, i)}</div>;
                    })}
                  </div>

                  {m.toolCalls && m.toolCalls.length > 0 ? (
                    <div style={{ display: "flex", gap: 5, flexWrap: "wrap", marginTop: 10 }}>
                      {m.toolCalls.map((tc, i) => (
                        <span
                          key={i}
                          className={`chip ${tc.tool === "prompt_injection_guard" ? "eclaircie" : ""}`}
                          style={{ maxWidth: "100%", overflow: "hidden", textOverflow: "ellipsis" }}
                          title={tc.summary}
                        >
                          <Wrench size={10} style={{ flexShrink: 0 }} /> {tc.tool}: {tc.summary}
                        </span>
                      ))}
                    </div>
                  ) : null}

                  {m.citations && m.citations.length > 0 ? (
                    <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 8 }}>
                      {m.citations.map((c) => (
                        <SourceChip
                          key={`${c.kind}-${c.id}-${c.index}`}
                          kind={c.kind}
                          id={c.id}
                          go={go}
                          tone={c.kind === "enterprise" ? "eclaircie" : "pousse"}
                          title={`${c.source}: ${c.excerpt}`}
                        >
                          [{c.index}] {c.title}
                        </SourceChip>
                      ))}
                    </div>
                  ) : null}

                  {m.role !== "user" && isSpeechSupported() ? (
                    <div className="bubble-voice-row">
                      <button
                        type="button"
                        className={`btn sm ${speakingMsgId === m.id ? "pousse" : "ghost"}`}
                        onClick={() => {
                          if (speakingMsgId === m.id) {
                            stopSpeaking();
                            setSpeakingMsgId(null);
                            return;
                          }
                          const ok = speakText(m.text, {
                            voiceUri: voiceUri || undefined,
                            onEnd: () => setSpeakingMsgId((cur) => (cur === m.id ? null : cur)),
                            onError: (msg) => {
                              setSpeakingMsgId((cur) => (cur === m.id ? null : cur));
                              say(msg);
                            },
                          });
                          if (ok) setSpeakingMsgId(m.id);
                        }}
                        aria-label={speakingMsgId === m.id ? "Stop speaking answer" : "Speak answer aloud"}
                        data-testid="lb-speak-reply-btn"
                      >
                        {speakingMsgId === m.id ? <Square size={11} /> : <Volume2 size={12} />}
                        {speakingMsgId === m.id ? "Stop" : "Speak"}
                      </button>
                    </div>
                  ) : null}
                </div>
              ))}
              <div ref={messagesEndRef} />
            </>
          )}
        </div>

        <form
          className="mind-composer-wrap"
          onSubmit={(e) => {
            e.preventDefault();
            void submitAsk();
          }}
        >
          <div className="mind-composer-row">
            <input
              ref={question}
              type="text"
              className="input"
              style={{ height: 38 }}
              placeholder='Ask your Mind, or say "Remember that…" / "Remind me tomorrow…"'
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
              data-testid="lb-mind-ask-input"
            />
            <button
              type="submit"
              className="btn primary"
              style={{ height: 38, padding: "0 16px" }}
              disabled={asking || !prompt.trim()}
              data-testid="lb-mind-ask-submit"
            >
              <Send size={14} /> {asking ? "Thinking…" : "Ask"}
            </button>
          </div>
          <div className="mind-composer-foot">
            <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
              <span className={`live-dot ${privacy.modelMode === "on_device_only" ? "" : "warn"}`} />
              <button
                type="button"
                onClick={onTogglePrivacy}
                style={{
                  background: "transparent",
                  border: 0,
                  padding: 0,
                  color: "var(--ink-secondary)",
                  cursor: "pointer",
                  fontSize: "inherit",
                  display: "inline-flex",
                  alignItems: "center",
                  gap: 4,
                }}
              >
                <Cpu size={11} />
                {privacy.modelMode === "on_device_only"
                  ? "On-device Rust engine (0 cloud calls)"
                  : "Cloud BYO models unlocked"}
              </button>
            </span>
            <span>Every answer cites disk sources · Prompt-injection guard active</span>
          </div>
        </form>
      </section>

      {/* Right Rail: Mind Pulse, Daily Brief & Sovereignty */}
      <aside className="mind-rail" aria-label="Daily Brief and Mind status">
        <section className="panel-card" style={{ padding: 14, gap: 10 }}>
          <div className="pulse-grid">
            <button type="button" className="pulse-stat" onClick={() => onNavigate("notes")}>
              <span className="pulse-stat-val">{overview.notes.length}</span>
              <span className="pulse-stat-label">{overview.notes.length === 1 ? "Note" : "Notes"}</span>
            </button>
            <button type="button" className="pulse-stat" onClick={() => onNavigate("meetings")}>
              <span className="pulse-stat-val">{overview.meetings.length}</span>
              <span className="pulse-stat-label">{overview.meetings.length === 1 ? "Meeting" : "Meetings"}</span>
            </button>
            <button type="button" className="pulse-stat" onClick={() => onNavigate("tasks")}>
              <span className="pulse-stat-val">{openTasksCount}</span>
              <span className="pulse-stat-label">{openTasksCount === 1 ? "Open task" : "Open tasks"}</span>
            </button>
            <button type="button" className="pulse-stat" onClick={() => onNavigate("graph")}>
              <span className="pulse-stat-val">{overview.graph.edges.length}</span>
              <span className="pulse-stat-label">{overview.graph.edges.length === 1 ? "Graph edge" : "Graph edges"}</span>
            </button>
          </div>
        </section>

        <section className="panel-card" style={{ padding: 14, gap: 10 }} aria-label="Proactive Insights">
          <div className="panel-head">
            <h2 className="panel-title">Daily Brief</h2>
            <span className="chip pousse">{insights.insights.length} live</span>
          </div>
          <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)", lineHeight: 1.45 }}>
            {insights.headline}
          </p>
          <ul className="item-list">
            {insights.insights.map((ins) => (
              <li key={ins.id} className="item-row" style={{ flexDirection: "column", gap: 6, padding: "9px 11px" }}>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-start", width: "100%", gap: 8 }}>
                  <span style={{ fontSize: 12.5, fontWeight: 600, lineHeight: 1.35 }}>{ins.title}</span>
                  <span className={`chip ${ins.urgency === "high" ? "eclaircie" : ""}`}>
                    {ins.kind.replace(/_/g, " ")}
                  </span>
                </div>
                <div style={{ fontSize: 12, color: "var(--ink-muted)", lineHeight: 1.4 }}>{ins.detail}</div>
                <div>
                  <button
                    type="button"
                    className="btn sm"
                    onClick={() => {
                      if (ins.targetTab === "notes" && ins.itemId) onOpenNote(ins.itemId);
                      else onNavigate(ins.targetTab as Place);
                    }}
                  >
                    {ins.actionLabel} <ArrowRight size={12} />
                  </button>
                </div>
              </li>
            ))}
          </ul>
        </section>

        <section className="panel-card" style={{ padding: 14, gap: 8 }} aria-label="Sovereignty Guarantee">
          <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
            <span style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 13, fontWeight: 600 }}>
              <Shield size={14} /> Privacy Firewall
            </span>
            <span className={`chip ${enterprise?.connected ? "pousse" : ""}`}>
              {enterprise?.connected ? `${enterprise.targets.length} dept` : "Local only"}
            </span>
          </div>
          <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)", lineHeight: 1.45 }}>
            Mercury Brain notes, messages, and AES-256-GCM locked notes stay on this local Mac.
            Nothing reaches an Enterprise Brain until you preview and explicitly confirm.
          </p>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            <button type="button" className="btn sm pousse" onClick={() => onNavigate("gateway")}>
              <Building2 size={12} /> Enterprise Brain
            </button>
            <button type="button" className="btn sm" onClick={() => onNavigate("connections")}>
              Connections
            </button>
          </div>
        </section>
      </aside>
    </div>
  );
}
