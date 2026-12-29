import { useState } from "react";
import { client, type ChatThread, type SavedView } from "../api/client";

interface BriefsProps {
  briefs: SavedView[];
  threads: ChatThread[];
  /** Notes that are locked now: an answer that quotes one is not shown. */
  locked: Set<string>;
  includeEnterprise: boolean;
  onThreads: (change: (threads: ChatThread[]) => ChatThread[]) => void;
  onRefresh: () => void;
  say: (msg: string) => void;
}

/** Questions the person keeps, each with its newest answer. A model is asked again only on Update. */
export function Briefs({ briefs, threads, locked, includeEnterprise, onThreads, onRefresh, say }: BriefsProps) {
  const [busy, setBusy] = useState("");
  if (!briefs.length) return null;

  const update = async (brief: SavedView) => {
    setBusy(brief.id);
    try {
      const res = await client.askMind({ prompt: brief.prompt, includeEnterprise });
      await client.saveView(brief.title, brief.prompt, "brief", res.thread.id);
      const old = threads.find((t) => t.id === brief.thread);
      // The chat that held the older answer goes, unless the person went on talking in it.
      const spent = old && old.messages.length <= 2 ? old.id : null;
      if (spent) await client.deleteThread(spent);
      onThreads((now) => [res.thread, ...now.filter((t) => t.id !== res.thread.id && t.id !== spent)]);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "The brief could not be updated. Try again.");
    } finally {
      setBusy("");
    }
  };

  const remove = async (brief: SavedView) => {
    try {
      await client.deleteView(brief.id);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "The brief could not be removed. Try again.");
    }
  };

  return (
    <section className="panel-card" aria-label="Briefs">
      <h2 className="panel-title">Briefs</h2>
      {briefs.map((brief) => {
        const reply = threads.find((t) => t.id === brief.thread)?.messages.filter((m) => m.role !== "user").pop();
        const held = reply?.citations?.some((c) => c.kind === "note" && locked.has(c.id));
        return (
          <article key={brief.id} aria-label={brief.prompt} style={{ marginTop: 12 }}>
            <strong style={{ overflowWrap: "anywhere" }}>{brief.prompt}</strong>
            {reply ? (
              <div style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                Answered {new Date(reply.createdAt).toLocaleDateString("en-US", { day: "numeric", month: "long", year: "numeric" })}
              </div>
            ) : null}
            <p style={{ margin: "4px 0", fontSize: 13, whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>
              {held
                ? "This answer quotes a note that is locked now. Press Update for a new one."
                : reply
                  ? reply.text.replace(/\*\*/g, "")
                  : "The chat that held this answer is gone. Press Update for a new one."}
            </p>
            <div style={{ display: "flex", gap: 6 }}>
              <button type="button" className="btn sm" disabled={Boolean(busy)} onClick={() => void update(brief)}>
                {busy === brief.id ? "Updating…" : "Update"}
              </button>
              <button type="button" className="btn ghost sm" disabled={Boolean(busy)} onClick={() => void remove(brief)}>
                Remove
              </button>
            </div>
          </article>
        );
      })}
    </section>
  );
}
