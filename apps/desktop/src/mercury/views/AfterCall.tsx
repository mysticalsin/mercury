// After a meeting: the follow-up as a mail card, the note as words or a file, the people's pages,
// and chosen parts for the company Brain. Nothing here sends or shares without a press that says so.
import { useEffect, useState } from "react";
import { client, type MeetingPerson, type MeetingRecord, type SharedPart } from "../api/client";
import type { Host } from "../Section";

interface Props {
  meeting: MeetingRecord;
  host?: Host;
  say: (message: string) => void;
}

const PARTS = [
  ["summary", "Summary"],
  ["decisions", "Decisions"],
  ["actions", "Actions"],
  ["questions", "Open questions"],
  ["risks", "Risks"],
  ["transcript", "Transcript"],
] as const;

const why = (ex: unknown, or: string) => (ex instanceof Error ? ex.message : or);

const bytes = (data: string) => Uint8Array.from(atob(data), (c) => c.charCodeAt(0));

function save(name: string, data: string) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([bytes(data)]));
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 5000);
}

/** What is in the company Brain, or waits to be, with the way back. */
function useShared(host: Host | undefined, id: string | null, say: (message: string) => void) {
  const [shared, setShared] = useState<SharedPart[]>([]);
  const [doomed, setDoomed] = useState("");
  const [busy, setBusy] = useState(false);
  const ask = host?.meeting;
  const load = async () => {
    const answer = (await ask!("shared", id ? { id } : {})) as { shared: SharedPart[] };
    setShared(answer.shared);
  };
  useEffect(() => {
    if (ask) load().catch(() => {});
  }, []);

  const takeBack = async (source: string) => {
    if (doomed !== source) return setDoomed(source);
    setBusy(true);
    try {
      await ask!("unshare", { source });
      await load();
      say("Taken back from the company Brain");
    } catch (ex) {
      say(why(ex, "Could not take it back"));
    } finally {
      setBusy(false);
    }
  };

  const list = shared.length ? (
    <ul className="item-list" aria-label="Shared from this meeting">
      {shared.map((item) => (
        <li key={item.source} className="item-row" style={{ fontSize: 12.5 }}>
          <span>
            {item.title} <small>{item.state === "approved" ? "In use" : "Waiting for review"}</small>
          </span>
          <button type="button" className="btn ghost sm" disabled={busy} onClick={() => void takeBack(item.source)}>
            {doomed === item.source ? "Take back for good" : "Take back"}
          </button>
        </li>
      ))}
    </ul>
  ) : null;
  return { list, load };
}

/** Shared parts of meetings that were deleted or locked since: no page of a meeting lists them any more. */
export function SharedLeft({ host, say }: { host?: Host; say: (message: string) => void }) {
  const { list } = useShared(host, null, say);
  return list ? (
    <div>
      <small>Shared from meetings you deleted or locked</small>
      {list}
    </div>
  ) : null;
}

/** Said before a meeting is deleted: these parts stay in the company Brain unless they are taken back. */
export function SharedHere({ id, host, say }: { id: string; host?: Host; say: (message: string) => void }) {
  const { list } = useShared(host, id, say);
  return list ? (
    <div>
      <p className="mind-note">These parts are in the company Brain. Deleting here does not take them back.</p>
      {list}
    </div>
  ) : null;
}

export function AfterCall({ meeting, host, say }: Props) {
  const [to, setTo] = useState("");
  const [transcript, setTranscript] = useState(false);
  const [people, setPeople] = useState<MeetingPerson[] | null>(null);
  const [sharing, setSharing] = useState(false);
  const [parts, setParts] = useState<string[]>(["summary", "decisions", "actions"]);
  const [preview, setPreview] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const ask = host?.meeting;
  const id = meeting.id;
  const shared = useShared(host, id, say);
  // Words looked at before the meeting changed are not the words that would go now.
  useEffect(() => setPreview(null), [meeting.version]);

  const run = async (work: () => Promise<unknown>, or: string) => {
    setBusy(true);
    try {
      await work();
    } catch (ex) {
      say(why(ex, or));
    } finally {
      setBusy(false);
    }
  };

  const addresses = to.split(/[,;\s]+/).filter(Boolean);
  const followUp = () =>
    run(async () => {
      const made = (await ask!("followup", { id, to: addresses })) as { agent: string; thread: string };
      host!.openThread?.(made.agent, made.thread);
      say("A mail card is waiting in the chat. Nothing is sent until you press Send there.");
    }, "Could not draft the follow-up");

  const copy = () =>
    run(async () => {
      const file = await client.exportMeeting(id, "md", transcript);
      await navigator.clipboard.writeText(new TextDecoder().decode(bytes(file.data)));
      say("Copied as Markdown");
    }, "Could not copy the meeting");

  const keep = (format: "docx" | "pdf") =>
    run(async () => {
      const file = await client.exportMeeting(id, format, transcript);
      save(file.name, file.data);
    }, "Could not save the file");

  const loadPeople = () => run(async () => setPeople(((await ask!("people", { id })) as { people: MeetingPerson[] }).people), "Could not look them up");

  const link = (name: string, page: string) =>
    run(async () => {
      await ask!("link", { id, name, page });
      await loadPeople();
    }, "Could not link them");

  const look = () =>
    run(async () => {
      const found = (await ask!("preview", { id, parts })) as { title: string; text: string };
      // The title goes too, so it is shown and counted among the words.
      setPreview(`${found.title}\n\n${found.text}`);
    }, "Could not show it");

  const share = () =>
    run(async () => {
      try {
        await ask!("share", { id, parts, seen: preview });
      } finally {
        setPreview(null);
      }
      setSharing(false);
      await shared.load();
      say("Sent for review. The company Brain uses it once it is approved.");
    }, "Could not share it");

  return (
    <section className="panel-card" aria-label="After the meeting" style={{ padding: 12, gap: 10 }}>
      {ask ? (
        <div className="recorder-row">
          <input className="input" aria-label="Send the follow-up to" placeholder="Addresses, separated by commas" value={to} onChange={(e) => setTo(e.target.value)} />
          <button type="button" className="btn sm" disabled={busy || !addresses.length} onClick={() => void followUp()}>
            Draft the follow-up
          </button>
        </div>
      ) : null}

      <div className="recorder-row">
        <button type="button" className="btn sm" disabled={busy} onClick={() => void copy()}>
          Copy as Markdown
        </button>
        <button type="button" className="btn sm" disabled={busy} onClick={() => void keep("docx")}>
          Save as Word
        </button>
        <button type="button" className="btn sm" disabled={busy} onClick={() => void keep("pdf")}>
          Save as PDF
        </button>
        <label className="recorder-row">
          <input type="checkbox" checked={transcript} onChange={(e) => setTranscript(e.target.checked)} />
          With the transcript
        </label>
      </div>

      {ask && meeting.attendees.length ? (
        people ? (
          <ul className="item-list" aria-label="People of this meeting">
            {people.map((person) => (
              <li key={person.name} className="item-row" style={{ fontSize: 12.5 }}>
                <span>{person.name}</span>
                {person.page ? (
                  <>
                    <button type="button" className="btn ghost sm" onClick={() => host!.openRecord?.(person.page!.id)}>
                      Open {person.page.name}
                    </button>
                    <button type="button" className="btn ghost sm" disabled={busy} onClick={() => void link(person.name, "")}>
                      Unlink
                    </button>
                  </>
                ) : person.offered.length ? (
                  person.offered.map((page) => (
                    <button key={page.id} type="button" className="btn sm" disabled={busy} onClick={() => void link(person.name, page.id)}>
                      Link to {page.name}
                    </button>
                  ))
                ) : (
                  <small>No page yet</small>
                )}
              </li>
            ))}
          </ul>
        ) : (
          <div>
            <button type="button" className="btn sm" disabled={busy} onClick={() => void loadPeople()}>
              Link people to their pages
            </button>
          </div>
        )
      ) : null}

      {ask ? (
        sharing ? (
          <fieldset>
            <legend>Share to the company Brain</legend>
            {PARTS.map(([part, label]) => (
              <label key={part} className="recorder-row">
                <input
                  type="checkbox"
                  checked={parts.includes(part)}
                  onChange={(e) => {
                    setParts(e.target.checked ? [...parts, part] : parts.filter((p) => p !== part));
                    setPreview(null);
                  }}
                />
                {label}
              </label>
            ))}
            {preview !== null ? <pre className="code-block" aria-label="What will be shared" style={{ maxHeight: 220 }}>{preview}</pre> : null}
            <div className="recorder-row">
              {preview === null ? (
                <button type="button" className="btn sm" disabled={busy || !parts.length} onClick={() => void look()}>
                  Show what would be shared
                </button>
              ) : (
                <button type="button" className="btn primary sm" disabled={busy} onClick={() => void share()}>
                  Share these words for review
                </button>
              )}
              <button
                type="button"
                className="btn ghost sm"
                onClick={() => {
                  setPreview(null);
                  setSharing(false);
                }}
              >
                Cancel
              </button>
            </div>
          </fieldset>
        ) : (
          <div>
            <button type="button" className="btn sm" onClick={() => setSharing(true)}>
              Share to the company Brain
            </button>
          </div>
        )
      ) : null}

      {shared.list}
    </section>
  );
}
