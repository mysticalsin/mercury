import { SpokenAnswer } from "./SpokenAnswer";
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
  Trash2,
  Wrench,
} from "lucide-react";
import { type ChangeEvent, useEffect, useRef, useState } from "react";
import {
  client,
  type ChatMessage,
  type ChatThread,
  type EnterpriseStatus,
  type PrivacySettings,
  type VaultOverview,
} from "../api/client";
import { tabKeys } from "../tabs";
import { SourceChip } from "../components/SourceChip";
import { Briefs } from "./Briefs";
import { markNext } from "../../mark";
import { useKept } from "../kept";
import { here } from "../../place";
import type { Place } from "../places";
import { canConnectCompany, connectCompany, hasDepartmentServer } from "../department";
import { count, plain } from "../words";

interface MindHomeViewProps {
  overview: VaultOverview;
  enterprise: EnterpriseStatus | null;
  privacy: PrivacySettings;
  onTogglePrivacy: () => void;
  pendingPrompt?: string | null;
  onConsumePendingPrompt?: () => void;
  /** The meeting a new conversation is to be about. */
  about?: string | null;
  onLeaveAbout?: () => void;
  onRefresh: () => void;
  onOpenNote: (noteId: string) => void;
  onNavigate: (place: Place) => void;
  go: (route: string) => void;
  say: (msg: string) => void;
}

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
  about = null,
  onLeaveAbout,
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
  const [linkUrl, setLinkUrl] = useKept("capture.link");
  const [linkNote, setLinkNote] = useKept("capture.linkNote");
  const [capturing, setCapturing] = useState(false);

  const messages = useRef<HTMLDivElement>(null);
  const question = useRef<HTMLInputElement>(null);

  useEffect(() => {
    void client
      .agentThreads()
      .then((res) => {
        setThreads(res.threads);
        if (res.threads.length > 0 && !activeThreadId && !about) {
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
  const aboutId = activeThread ? activeThread.meeting : about;
  const aboutTitle = overview.meetings.find((m) => m.id === aboutId)?.title;

  // Only as far as needed: first the answer, then the question above it, which wins if both do not fit.
  useEffect(() => {
    const bubbles = messages.current?.querySelectorAll(".mind-bubble") ?? [];
    const asked = messages.current?.querySelectorAll(".mind-bubble.user") ?? [];
    bubbles[bubbles.length - 1]?.scrollIntoView?.({ block: "nearest" });
    asked[asked.length - 1]?.scrollIntoView?.({ block: "nearest" });
  }, [activeThread?.id, activeThread?.messages.length]);

  /** A note named after the question, for the person to write the answer into. */
  const addMissing = async (question: string) => {
    try {
      const made = await client.upsertNote({ title: question.slice(0, 90), body: "" });
      onOpenNote(made.note.id);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "The note could not be made.");
    }
  };

  const submitAsk = async (textOverride?: string) => {
    const q = (textOverride ?? prompt).trim();
    if (!q || asking) return;
    setAsking(true);
    try {
      const res = await client.askMind({
        prompt: q,
        threadId: activeThreadId ?? undefined,
        includeEnterprise: !aboutId && includeEnterprise && Boolean(enterprise?.connected),
        meeting: activeThreadId ? undefined : (about ?? undefined),
      });
      onLeaveAbout?.();
      setThreads((prev) => [res.thread, ...prev.filter((t) => t.id !== res.thread.id)]);
      setActiveThreadId(res.thread.id);
      setPrompt((now) => (now.trim() === q ? "" : now));
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Mercury could not answer. Try again.");
    } finally {
      setAsking(false);
    }
  };

  /** The answer as a note of the person's own, with what it was answered from. */
  const saveAnswer = async (question: string, answer: ChatMessage) => {
    const sources = (answer.citations ?? []).map((c) => (c.kind === "note" ? `- [${c.index}] [[${c.title}]]` : `- [${c.index}] ${c.title} (${c.source})`));
    try {
      const made = await client.upsertNote({
        title: question.slice(0, 90),
        body: [question, answer.text, sources.length ? `Sources:\n${sources.join("\n")}` : ""].filter(Boolean).join("\n\n"),
        folder: "Quick Notes",
        tags: ["saved-answer"],
      });
      say(`Saved "${made.note.title}" in Quick Notes`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "The answer could not be saved. Try again.");
    }
  };

  const keepBrief = async (question: string, thread: string) => {
    try {
      await client.saveView(question.slice(0, 90), question, "brief", thread);
      say("Kept. It is under Briefs, with an Update button.");
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "The brief could not be kept. Try again.");
    }
  };

  const [resolving, setResolving] = useState(false);
  const resolveDraft = async (message: string, index: number, save: boolean) => {
    if (!activeThread || resolving) return;
    setResolving(true);
    try {
      const { thread } = await client.resolveDraft(activeThread.id, message, index, save);
      setThreads((prev) => prev.map((t) => (t.id === thread.id ? thread : t)));
      if (save) onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Couldn’t finish that action.");
    } finally {
      setResolving(false);
    }
  };

  useEffect(() => {
    if (pendingPrompt && pendingPrompt.trim()) {
      // Ask is still answering. Keep the handoff until it can be sent, instead of dropping it.
      if (asking) return;
      const q = pendingPrompt;
      onConsumePendingPrompt?.();
      void submitAsk(q);
    }
  }, [pendingPrompt, asking]);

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
      say(ex instanceof Error ? ex.message : "Could not save the note");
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
      // The link is kept already. Saying yes to the question, which the request asks, reads its page too.
      const page = res.page?.ask
        ? await client.capturePage(res.note.id).catch((error: Error) => ({ read: false, why: error.message }))
        : res.page;
      say(`Saved link "${res.note.title}" in ${res.note.folder}.${page && !page.read ? ` ${page.why}` : ""}`);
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
    const refusal = !file.size ? `${file.name} is empty, so nothing was saved.` : file.size > 10 * 1024 * 1024 ? `${file.name} is larger than 10 MB, which is the most a note can hold.` : "";
    if (refusal) {
      say(refusal);
      e.target.value = "";
      return;
    }
    setCapturing(true);
    try {
      const created = await client.upsertNote({
        title: file.name,
        body: `Added from a file.\n\n- File: \`${file.name}\`\n- Type: \`${file.type || "application/octet-stream"}\`\n- Size: ${Math.max(1, Math.round(file.size / 1024))} KB\n`,
        folder: "Store",
        category: file.type.startsWith("image/") ? "photo" : "file",
        tags: ["store", file.type.startsWith("image/") ? "photo" : "file"],
      });
      const buf = new Uint8Array(await file.arrayBuffer());
      let bin = "";
      for (const b of buf) bin += String.fromCharCode(b);
      const type = file.type || "application/octet-stream";
      const res = await client.addAttachment(created.note.id, file.name, type, btoa(bin)).catch(async (ex: unknown) => {
        // A note that says a file was added must not stay without it.
        await client.deleteNote(created.note.id).catch(() => {});
        throw ex;
      });
      say(res?.notice ? `Saved "${file.name}" in the Store folder. ${res.notice}` : `Saved "${file.name}" in the Store folder`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save the file");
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
      say(ex instanceof Error ? ex.message : "Could not delete the chat");
    }
  };

  const insights = overview.insights;
  const openTasksCount = overview.tasks.filter(
    (t) => t.status !== "done" && t.status !== "cancelled",
  ).length;

  // A question is offered only when the vault holds something to answer it with.
  const latestNote = overview.notes.find((n) => !n.locked && !n.tags?.includes("saved-answer"));
  const starters = [
    openTasksCount ? { icon: "tasks", text: "What is due this week across my tasks?" } : null,
    latestNote ? { icon: "notes", text: `What do my notes say about ${latestNote.title}?` } : null,
    overview.meetings.length ? { icon: "meeting", text: "What decisions and risks came out of recent meetings?" } : null,
    { icon: "remind", text: "Remind me tomorrow to plan my week" },
  ].filter((s) => s !== null);

  return (
    <div className="mind-workspace" data-testid="lb-mind-home">
      {/* Focal Moment #1: Serene Personal Agent + Context Capture Stage */}
      <section className="mind-stage" aria-label="Ask your Mind">
        <div className="mind-stage-head">
          <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
            <Bot size={16} />
            <h2 className="panel-title">Ask your Mind</h2>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            {enterprise?.connected && !aboutId ? (
              <label style={{ display: "inline-flex", alignItems: "center", gap: 5, fontSize: 12, cursor: "pointer", color: "var(--ink-secondary)" }}>
                <input
                  type="checkbox"
                  checked={includeEnterprise}
                  onChange={(e) => setIncludeEnterprise(e.target.checked)}
                />
                <span>Include department brains ({enterprise.targets.length})</span>
              </label>
            ) : null}
            <button
              type="button"
              className="btn sm"
              onClick={() => {
                onLeaveAbout?.();
                setActiveThreadId(null);
                question.current?.focus();
              }}
              title="Start a new chat"
            >
              <MessageSquarePlus size={13} /> New chat
            </button>
          </div>
        </div>

        {threads.length > 0 ? (
          <div className="mind-threads-bar" role="group" aria-label="Recent chats">
            {threads.slice(0, 7).map((t) => (
              <span
                key={t.id}
                className={`chip ${activeThread?.id === t.id ? "pousse" : ""}`}
                style={{ maxWidth: 220 }}
              >
                <button
                  type="button"
                  onClick={() => {
                    onLeaveAbout?.();
                    setActiveThreadId(t.id);
                  }}
                  aria-current={activeThread?.id === t.id || undefined}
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
                  aria-label="Delete chat"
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

        <div ref={messages} className="mind-messages" data-testid="lb-mind-messages">
          {!activeThread || activeThread.messages.length === 0 ? (
            <div className="mind-welcome">
              <div>
                <h1>Ask about your work</h1>
                <p className="mind-welcome-sub">
                  Mercury searches {count(overview.notes.length, "note")}, {count(overview.meetings.length, "meeting")},{" "}
                  {count(openTasksCount, "open task")} and {count(overview.skills.length, "skill")} saved on {here()}.
                </p>
              </div>

              {/* Quick Context Store Capture: Note | Link | File */}
              <div className="mind-capture-box" aria-label="Add context to your Mind">
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                  <div className="seg-tabs" role="tablist" onKeyDown={tabKeys} aria-label="Capture type">
                    <button
                      type="button"
                      role="tab"
                      aria-selected={captureTab === "note"}
                      tabIndex={captureTab === "note" ? 0 : -1}
                      className={`seg-tab ${captureTab === "note" ? "active" : ""}`}
                      onClick={() => setCaptureTab("note")}
                    >
                      <FileText size={13} /> Note
                    </button>
                    <button
                      type="button"
                      role="tab"
                      aria-selected={captureTab === "link"}
                      tabIndex={captureTab === "link" ? 0 : -1}
                      className={`seg-tab ${captureTab === "link" ? "active" : ""}`}
                      onClick={() => setCaptureTab("link")}
                    >
                      <LinkIcon size={13} /> Link
                    </button>
                    <button
                      type="button"
                      role="tab"
                      aria-selected={captureTab === "file"}
                      tabIndex={captureTab === "file" ? 0 : -1}
                      className={`seg-tab ${captureTab === "file" ? "active" : ""}`}
                      onClick={() => setCaptureTab("file")}
                    >
                      <Paperclip size={13} /> File / Photo
                    </button>
                  </div>
                  <span style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>
                    Saved on {here()} as plain Markdown
                  </span>
                </div>

                {captureTab === "note" ? (
                  <div className="fields">
                    <input
                      type="text"
                      className="input"
                      placeholder="Title (optional)"
                      aria-label="Note title"
                      value={captureTitle}
                      onChange={(e) => setCaptureTitle(e.target.value)}
                    />
                    <input
                      type="text"
                      className="input"
                      placeholder="Write a thought, a fact or a checklist item…"
                      aria-label="Note text"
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
                      <Plus size={14} /> Save note
                    </button>
                  </div>
                ) : captureTab === "link" ? (
                  <div className="fields">
                    <input
                      type="url"
                      className="input"
                      placeholder="https://example.com/article"
                      aria-label="Link address"
                      value={linkUrl}
                      onChange={(e) => setLinkUrl(e.target.value)}
                      onKeyDown={(e) => e.key === "Enter" && void quickCaptureLink()}
                      data-testid="lb-capture-link-url"
                    />
                    <input
                      type="text"
                      className="input"
                      placeholder="Note or context (optional)"
                      aria-label="Note about the link"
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
                      <LinkIcon size={13} /> Save link
                    </button>
                  </div>
                ) : (
                  <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 12 }}>
                    <span style={{ fontSize: 12.5, color: "var(--ink-secondary)" }}>
                      Add a PDF, picture or document. It is saved in your Store folder.
                    </span>
                    <label className="btn pousse" style={{ cursor: "pointer" }}>
                      <Paperclip size={13} /> {capturing ? "Saving…" : "Choose file"}
                      <input type="file" className="file-input" onChange={quickCaptureFile} disabled={capturing} />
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
                  {starters.map((sp) => (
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
              {activeThread.messages.map((m, at) => (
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

                  {m.drafts?.map((draft, index) =>
                    draft.state === "open" ? (
                      <div
                        key={index}
                        role="group"
                        aria-label={`Draft ${draft.kind}: ${draft.title}`}
                        style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap", marginTop: 10 }}
                      >
                        <span style={{ overflowWrap: "anywhere" }}>
                          <strong>{draft.title}</strong>
                          <span style={{ color: "var(--ink-muted)" }}>
                            {" "}
                            {draft.kind === "note" ? "Note for Quick Notes" : draft.due ? `Task, due ${draft.due}` : "Task"}
                          </span>
                        </span>
                        <button
                          type="button"
                          className="btn primary sm"
                          disabled={resolving}
                          onClick={() => void resolveDraft(m.id, index, true)}
                        >
                          Save
                        </button>
                        <button
                          type="button"
                          className="btn sm"
                          disabled={resolving}
                          onClick={() => void resolveDraft(m.id, index, false)}
                        >
                          Discard
                        </button>
                      </div>
                    ) : null,
                  )}

                  {m.toolCalls && m.toolCalls.length > 0 ? (
                    <div style={{ display: "flex", gap: 5, flexWrap: "wrap", marginTop: 10 }}>
                      {m.toolCalls.map((tc, i) => (
                        <span
                          key={i}
                          className={`chip ${tc.tool === "prompt_injection_guard" ? "eclaircie" : ""}`}
                          style={{ maxWidth: "100%", overflow: "hidden", textOverflow: "ellipsis" }}
                          title={tc.summary || plain(tc.tool)}
                        >
                          <Wrench size={10} style={{ flexShrink: 0 }} /> {tc.summary || plain(tc.tool)}
                        </span>
                      ))}
                    </div>
                  ) : null}

                  {m.toolCalls?.some((t) => t.tool === "not_found") ? (
                    <button
                      type="button"
                      className="btn sm pousse"
                      style={{ marginTop: 8 }}
                      onClick={() => void addMissing(activeThread?.messages[at - 1]?.text ?? "")}
                    >
                      Add it to your notes
                    </button>
                  ) : null}

                  {m.role !== "user" && m.citations?.length && !m.drafts?.length ? (
                    <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 8 }}>
                      <button type="button" className="btn sm" onClick={() => void saveAnswer(activeThread.messages[at - 1]?.text ?? activeThread.title, m)}>
                        Save as note
                      </button>
                      {activeThread.meeting ? null : (
                        <button type="button" className="btn sm" onClick={() => void keepBrief(activeThread.messages[at - 1]?.text ?? activeThread.title, activeThread.id)}>
                          Keep as brief
                        </button>
                      )}
                    </div>
                  ) : null}

                  {m.role !== "user" ? <SpokenAnswer text={m.text} say={say} /> : null}

                  {m.citations && m.citations.length > 0 ? (
                    <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 8 }}>
                      {m.citations.map((c) => (
                        <SourceChip
                          key={`${c.kind}-${c.id}-${c.index}`}
                          kind={c.kind}
                          id={c.id}
                          go={go}
                          opening={() => markNext(c.id, c.passage ?? "")}
                          tone={c.kind === "enterprise" ? "eclaircie" : "pousse"}
                          title={`${c.title}. ${c.source}: ${c.excerpt}`}
                          style={{
                            display: "inline-block",
                            maxWidth: "100%",
                            overflow: "hidden",
                            textOverflow: "ellipsis",
                            whiteSpace: "nowrap",
                          }}
                        >
                          [{c.index}] {c.title}
                          {c.kind === "meeting" && / at [\d:]+$/.test(c.source) ? ` · ${c.source.split(" at ")[1]}` : ""}
                        </SourceChip>
                      ))}
                    </div>
                  ) : null}
                </div>
              ))}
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
          {aboutId ? (
            <p className="mind-note" role="status">
              About the meeting {aboutTitle ?? "that is no longer here"}. Answers come from it alone.
            </p>
          ) : null}
          <div className="mind-composer-row">
            <input
              ref={question}
              type="text"
              className="input"
              style={{ height: 38 }}
              placeholder='Ask your Mind, or say "Remember that…" / "Remind me tomorrow…"'
              aria-label="Question for your Mind"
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
                disabled={privacy.managed}
                title={privacy.managed ? "Set by your organization" : undefined}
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
                  ? "On-device only"
                  : "Cloud models allowed"}
              </button>
            </span>
            <span>Answers list their sources · Text that gives an AI orders is held back</span>
          </div>
        </form>
      </section>

      {/* Right Rail: Mind Pulse, Daily Brief & Sovereignty */}
      <aside className="mind-rail" aria-label="Daily brief and privacy">
        <Briefs
          briefs={(overview.saved_views ?? []).filter((v) => v.lens === "brief")}
          threads={threads}
          locked={new Set(overview.notes.filter((n) => n.locked).map((n) => n.id))}
          includeEnterprise={includeEnterprise && Boolean(enterprise?.connected)}
          onThreads={setThreads}
          onRefresh={onRefresh}
          say={say}
        />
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
              <span className="pulse-stat-label">{overview.graph.edges.length === 1 ? "Link" : "Links"}</span>
            </button>
          </div>
        </section>

        <section className="panel-card" style={{ padding: 14, gap: 10 }} aria-label="Daily brief">
          <div className="panel-head">
            <h2 className="panel-title">Daily brief</h2>
            <span className="chip pousse">{count(insights.insights.length, "item")}</span>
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
                    {plain(ins.kind)}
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

        <section className="panel-card" style={{ padding: 14, gap: 8 }} aria-label="Privacy">
          <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
            <span style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 13, fontWeight: 600 }}>
              <Shield size={14} /> Privacy
            </span>
            {hasDepartmentServer(enterprise) ? (
              <span className={`chip ${enterprise?.connected ? "pousse" : ""}`}>
                {enterprise?.connected ? count(enterprise.targets.length, "department") : "Not connected"}
              </span>
            ) : null}
          </div>
          <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)", lineHeight: 1.45 }}>
            Your notes, meetings and tasks are saved on {here()}.
            {privacy.modelMode === "on_device_only" ? "" : " A cloud model you choose receives the parts it needs to answer."}
            {hasDepartmentServer(enterprise) ? " No note or meeting goes to a department until you check it and confirm." : ""}
          </p>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            {hasDepartmentServer(enterprise) ? (
              <button type="button" className="btn sm pousse" onClick={() => onNavigate("gateway")}>
                <Building2 size={12} /> Enterprise Brain
              </button>
            ) : canConnectCompany() ? (
              <button type="button" className="btn sm pousse" onClick={connectCompany}>
                <Building2 size={12} /> Connect to a company
              </button>
            ) : null}
            <button type="button" className="btn sm" onClick={() => onNavigate("connections")}>
              Connections
            </button>
          </div>
        </section>
      </aside>
    </div>
  );
}
