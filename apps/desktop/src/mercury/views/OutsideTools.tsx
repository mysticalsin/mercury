import { Check, Copy, Plug, Plus } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { onServer } from "../../place";
import { client, type OutsideKey, type OutsideKeys } from "../api/client";
import { Modal } from "../components/Modal";
import { count } from "../words";

const ACCESS = { read: "Read only", append: "Can add", full: "Can change" } as const;
type Access = keyof typeof ACCESS;

const PROGRAMS = {
  "claude-code": "Claude Code",
  "claude-desktop": "Claude Desktop",
  cursor: "Cursor",
  codex: "Codex",
  windsurf: "Windsurf",
  vscode: "VS Code",
  other: "Another program",
} as const;
type Program = keyof typeof PROGRAMS;

/** Our own words. The person pastes them into the other assistant when a talk is worth keeping. */
export const SUMMARY_REQUEST = `Please send what we settled in this conversation to Mercury with its save_conversation tool.
Give it a short title, a summary in plain words of what we discussed and why, the decisions we made (one each), and the sources you relied on (files or links, one each).
Leave out passwords, keys and anything I asked you to keep to yourself. I will read and edit it in Mercury before anything is kept.`;

interface Made {
  program: Program;
  name: string;
  token: string;
  stdio: string;
}

/** Where the key goes for each program, ready to paste. */
function steps(made: Made, url: string): { how: string; text: string } {
  const headers = { Authorization: `Bearer ${made.token}` };
  const json = (value: unknown) => JSON.stringify(value, null, 2);
  switch (made.program) {
    case "claude-code":
      return {
        how: "Run this in Terminal, then start Claude Code again. If it says mercury already exists, run claude mcp remove --scope user mercury first.",
        text: `claude mcp add --scope user --transport http mercury ${url} --header "Authorization: Bearer ${made.token}"`,
      };
    case "claude-desktop":
      return {
        how: "In Claude Desktop open Settings, Developer, Edit Config. Add this and restart it. This way it reads the company Brain but cannot write to it.",
        text: made.stdio,
      };
    case "cursor":
      return { how: "Add this to ~/.cursor/mcp.json, then restart Cursor.", text: json({ mcpServers: { mercury: { url, headers } } }) };
    case "codex":
      return {
        how: "Add this to ~/.codex/config.toml, then start Codex again.",
        text: `[mcp_servers.mercury]\nurl = "${url}"\nhttp_headers = { "Authorization" = "Bearer ${made.token}" }`,
      };
    case "windsurf":
      return {
        how: "In Windsurf open the MCP settings, add this to mcp_config.json and refresh.",
        text: json({ mcpServers: { mercury: { serverUrl: url, headers } } }),
      };
    case "vscode":
      return {
        how: "Run the command MCP: Open User Configuration, add this and start the server.",
        text: json({ servers: { mercury: { type: "http", url, headers } } }),
      };
    default:
      return {
        how: "Give the program this address as a Streamable HTTP server, with this header.",
        text: `${url}\nAuthorization: Bearer ${made.token}`,
      };
  }
}

const covers = (key: OutsideKey) =>
  [key.notes && (key.only?.length ? `Only ${count(key.only.length, "chosen note", "chosen notes")}` : "My notes"), key.brain && "Company Brain", key.rooms?.length && count(key.rooms.length, "room", "rooms")].filter(Boolean).join(" and ") || "Reaches nothing";

/** "3 searches, 1 note" for the last seven days. Kinds and counts only. */
function lately(key: OutsideKey): string {
  const sum: Record<string, number> = {};
  const from = new Date(Date.now() - 7 * 86_400_000).toISOString().slice(0, 10);
  for (const [day, kinds] of Object.entries(key.reads ?? {})) {
    if (day <= from) continue;
    for (const [kind, n] of Object.entries(kinds)) sum[kind] = (sum[kind] ?? 0) + n;
  }
  // The server names each kind in the plural.
  const one = (kind: string) => kind.replace(/searches$/, "search").replace(/s$/, "");
  return Object.entries(sum).map(([kind, n]) => count(n, one(kind), kind)).join(", ");
}

const ended = (key: OutsideKey) => !!key.ends && new Date(key.ends).getTime() <= Date.now();
const until = (key: OutsideKey) =>
  key.ends ? `${ended(key) ? "Ended" : "Ends"} ${new Date(key.ends).toLocaleString()}` : "No end";

/** How long a new end lies ahead, in hours. */
const LASTS = { hour: 1, day: 24, week: 168 } as const;

/** The end to send. "" is never, and nothing means the end stays as it is. */
function endOf(d: Draft): string | undefined {
  if (d.lasts === "keep") return undefined;
  if (d.lasts === "") return "";
  // A chosen day lasts to its end.
  if (d.lasts === "date") return new Date(`${d.date}T23:59:59`).toISOString();
  return new Date(Date.now() + LASTS[d.lasts] * 3_600_000).toISOString();
}

const lastUsed = (key: OutsideKey) => (key.lastUsed ? `Last used ${new Date(key.lastUsed).toLocaleString()}` : "Never used");

interface Draft {
  id?: string;
  program: Program;
  name: string;
  access: Access;
  notes: boolean;
  brain: string;
  rooms: string[];
  /** The chosen notes, or null for all of them. */
  only: string[] | null;
  lasts: keyof typeof LASTS | "date" | "" | "keep";
  date: string;
  ends?: string | null;
}

const NEW: Draft = { program: "claude-code", name: "", access: "read", notes: true, brain: "", rooms: [], only: null, lasts: "", date: "" };

/** The notes to pick from. Locked notes are never offered. */
function ChooseNotes({ chosen, choose }: { chosen: string[]; choose: (ids: string[]) => void }) {
  const [notes, setNotes] = useState<{ id: string; title: string; folder: string }[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [find, setFind] = useState("");
  useEffect(() => {
    client.overview().then(
      (all) => setNotes(all.notes.filter((note) => !note.locked)),
      () => setFailed(true),
    );
  }, []);
  if (failed) return <p role="alert" style={{ margin: 0, fontSize: 12 }}>Your notes could not be listed. Close this window and try again.</p>;
  if (!notes) return <p role="status" style={{ margin: 0, fontSize: 12 }}>Listing your notes</p>;
  const words = find.trim().toLowerCase();
  const shown = notes.filter((note) => `${note.folder} ${note.title}`.toLowerCase().includes(words));
  return (
    <fieldset style={{ border: 0, margin: 0, padding: 0, display: "flex", flexDirection: "column", gap: 4 }}>
      <legend className="field-label">{count(chosen.length, "note", "notes")} chosen. The tool sees nothing else.</legend>
      <input className="input" aria-label="Find a note" placeholder="Find a note" value={find} onChange={(e) => setFind(e.target.value)} />
      <div style={{ maxHeight: 180, overflowY: "auto", display: "flex", flexDirection: "column", gap: 4 }}>
        {shown.map((note) => (
          <label className="check" key={note.id}>
            <input type="checkbox" checked={chosen.includes(note.id)} onChange={(e) => choose(e.target.checked ? [...chosen, note.id] : chosen.filter((id) => id !== note.id))} />
            {note.title}
          </label>
        ))}
      </div>
    </fieldset>
  );
}

interface OutsideToolsProps {
  say: (msg: string) => void;
  /** The switch above the list, which is the upper limit for every key. */
  appendOnly: boolean;
  /** Read the list again when this changes. */
  reloadWhen?: unknown;
}

export function OutsideTools({ say, appendOnly, reloadWhen }: OutsideToolsProps) {
  const [keys, setKeys] = useState<OutsideKeys | null>(null);
  const [failed, setFailed] = useState("");
  const [draft, setDraft] = useState<Draft | null>(null);
  const [made, setMade] = useState<Made | null>(null);
  const [copied, setCopied] = useState("");
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const listed = await client.outsideKeys();
      if (!Array.isArray(listed?.clients)) throw new Error("The list could not be read.");
      setKeys(listed);
      setFailed("");
    } catch (error) {
      setFailed(error instanceof Error ? error.message : "The list could not be read.");
    }
  }, []);
  useEffect(() => {
    void load();
  }, [load, reloadWhen]);

  const attempt = async (work: () => Promise<void>) => {
    setBusy(true);
    try {
      await work();
    } catch (error) {
      say(error instanceof Error ? error.message : "That did not work.");
    }
    await load();
    setBusy(false);
  };

  const save = (d: Draft) =>
    attempt(async () => {
      const rights = d.only
        ? { access: "read", notes: true, brain: "", rooms: [] as string[] }
        : { access: d.access, notes: d.notes, brain: d.brain, rooms: d.rooms };
      const ends = endOf(d);
      if (d.id) {
        await client.changeOutsideKey(d.id, { ...rights, only: d.only ?? [], ...(ends === undefined ? {} : { ends }) });
      } else {
        const name = d.name.trim() || PROGRAMS[d.program];
        const added = await client.addOutsideKey({ name, program: d.program, ...rights, ...(d.only ? { only: d.only } : {}), ...(ends ? { ends } : {}) });
        setMade({ program: d.program, name, token: added.token, stdio: added.stdio });
      }
      setDraft(null);
    });

  const remove = (key: OutsideKey) =>
    attempt(async () => {
      await client.removeOutsideKey(key.id);
      say(`${key.name} can no longer reach Mercury.`);
    });

  const copy = async (what: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(what);
    } catch {
      say("Select the text and copy it yourself.");
    }
  };

  // A Mac has one switch above this list. A server keeps each person's own here.
  const addingOnly = onServer() ? (keys?.addingOnly ?? true) : appendOnly;
  const workspaceName = (id: string) => keys?.workspaces.find((w) => w.id === id)?.name;
  const shown = made && keys ? steps(made, keys.url) : null;

  return (
    <section className="panel-card" aria-label="AI tools with a key">
      <div className="panel-head">
        <h2 className="panel-title">
          <Plug size={15} /> AI tools with a key
        </h2>
        <button type="button" className="btn primary sm" disabled={!keys || keys.clients.length >= keys.max} onClick={() => setDraft(NEW)}>
          <Plus size={13} /> Add a tool
        </button>
      </div>
      <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-secondary)" }}>
        {onServer()
          ? "Each program gets its own key, and you can take it back at once. It has to be able to reach this server's address. Signing you out everywhere ends your keys."
          : "Each program on this Mac gets its own key, and you can take it back at once. Web services such as ChatGPT or Claude in a browser cannot reach this Mac, so they cannot be connected."}
      </p>
      {onServer() ? (
        <label className="check">
          <input
            type="checkbox"
            checked={addingOnly}
            disabled={!keys || busy}
            onChange={() => void attempt(async () => void (await client.setAddingOnly(!addingOnly)))}
          />
          Your tools can add notes and tasks but cannot change existing ones
        </label>
      ) : null}
      {failed ? (
        <p role="alert" style={{ margin: 0, fontSize: 12.5 }}>
          {failed}
        </p>
      ) : null}
      {keys && keys.clients.length >= keys.max ? (
        <p style={{ margin: 0, fontSize: 12.5 }}>{keys.max} tools are connected, which is the most. Remove one to add another.</p>
      ) : null}
      {keys && keys.clients.length > 0 ? (
        <ul className="item-list">
          {keys.clients.map((key) => (
            <li key={key.id} className="item-row" style={{ flexWrap: "wrap" }}>
              <div style={{ flex: "1 1 240px", minWidth: 0, overflowWrap: "anywhere" }}>
                <strong style={{ fontSize: 13 }}>{key.name}</strong> <span className="chip">
                  {ended(key) ? "Ended" : key.access === "full" && addingOnly ? "Can add (changes are switched off above)" : ACCESS[key.access]}
                </span>
                <div style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>
                  {covers(key)}
                  {key.brain && workspaceName(key.brain.workspace) ? ` (${workspaceName(key.brain.workspace)})` : ""}
                  {key.brain && key.kind === "claude-desktop" ? ", read only" : ""} ·{" "}
                  {lastUsed(key)} · {until(key)}
                </div>
                <div style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>
                  {lately(key) ? `Read in the last 7 days: ${lately(key)}` : "Read nothing in the last 7 days"}
                </div>
              </div>
              <div style={{ display: "flex", gap: 6, marginLeft: "auto" }}>
                <button
                  type="button"
                  className="btn ghost sm"
                  aria-label={`Change ${key.name}`}
                  onClick={() =>
                    setDraft({ id: key.id, program: key.kind as Program, name: key.name, access: key.access, notes: key.notes, brain: key.brain?.workspace ?? "", rooms: key.rooms?.map((r) => r.room) ?? [], only: key.only?.length ? key.only : null, lasts: key.ends ? "keep" : "", date: "", ends: key.ends })
                  }
                >
                  Change
                </button>
                <button type="button" className="btn ghost sm" aria-label={`Remove ${key.name}`} disabled={busy} onClick={() => void remove(key)}>
                  Remove
                </button>
              </div>
            </li>
          ))}
        </ul>
      ) : null}
      <div>
        <button type="button" className="btn sm" onClick={() => void copy("request", SUMMARY_REQUEST)}>
          {copied === "request" ? <Check size={12} /> : <Copy size={12} />} Copy a request for the other assistant
        </button>
        <p style={{ margin: "6px 0 0", fontSize: 11.5, color: "var(--ink-muted)" }}>
          It asks a tool that covers the Company Brain and has Can add to summarise your conversation. Claude Desktop cannot
          do this, and nor can a tool set up with one click. The summary waits in Needs you until you have read it.
        </p>
      </div>

      {draft && keys ? (
        <Modal label={draft.id ? `Change ${draft.name}` : "Add a tool"} width={420} onClose={() => setDraft(null)}>
          <form
            style={{ display: "flex", flexDirection: "column", gap: 10 }}
            onSubmit={(event) => {
              event.preventDefault();
              void save(draft);
            }}
          >
            <h2 className="panel-title">{draft.id ? `Change ${draft.name}` : "Add a tool"}</h2>
            {draft.id ? null : (
              <>
                <label className="field">
                  <span className="field-label">Program</span>
                  <select className="select" value={draft.program} onChange={(e) => setDraft({ ...draft, program: e.target.value as Program })}>
                    {Object.entries(PROGRAMS)
                      // Claude Desktop starts a program on its own computer, which a server cannot give it.
                      .filter(([value]) => value !== "claude-desktop" || !onServer())
                      .map(([value, label]) => (
                      <option key={value} value={value}>
                        {label}
                      </option>
                      ))}
                  </select>
                </label>
                <label className="field">
                  <span className="field-label">Name</span>
                  <input className="input" maxLength={64} placeholder={PROGRAMS[draft.program]} value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
                </label>
              </>
            )}
            <label className="check">
              <input type="checkbox" checked={draft.notes} disabled={!!draft.only} onChange={(e) => setDraft({ ...draft, notes: e.target.checked })} />
              My notes (never the locked ones)
            </label>
            {draft.notes || draft.only ? (
              <label className="field">
                <span className="field-label">Which notes</span>
                <select className="select" value={draft.only ? "some" : "all"} onChange={(e) => setDraft({ ...draft, only: e.target.value === "some" ? [] : null, notes: true })}>
                  <option value="all">All my notes, with tasks and meetings</option>
                  <option value="some">Only the notes I choose</option>
                </select>
              </label>
            ) : null}
            {draft.only ? <ChooseNotes chosen={draft.only} choose={(only) => setDraft({ ...draft, only })} /> : null}
            <label className="field">
              <span className="field-label">Company Brain</span>
              <select className="select" value={draft.only ? "" : draft.brain} disabled={!!draft.only} onChange={(e) => setDraft({ ...draft, brain: e.target.value })}>
                <option value="">Not covered</option>
                {keys.workspaces.map((w) => (
                  <option key={w.id} value={w.id}>
                    {w.name}
                  </option>
                ))}
              </select>
            </label>
            {keys.rooms?.length && !draft.only ? (
              <fieldset style={{ border: 0, margin: 0, padding: 0, display: "flex", flexDirection: "column", gap: 4 }}>
                <legend className="field-label">Rooms it takes part in</legend>
                {keys.rooms.map((room) => (
                  <label className="check" key={room.id}>
                    <input
                      type="checkbox"
                      checked={draft.rooms.includes(room.id)}
                      onChange={(e) => setDraft({ ...draft, rooms: e.target.checked ? [...draft.rooms, room.id] : draft.rooms.filter((id) => id !== room.id) })}
                    />
                    {room.name}
                  </label>
                ))}
              </fieldset>
            ) : null}
            {draft.rooms.length && !draft.only ? (
              <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
                In a room the tool reads what is written from now on.{" "}
                {draft.access === "read" || draft.program === "claude-desktop" ? "It cannot write there." : "It writes there under its own name."}
              </p>
            ) : null}
            <label className="field">
              <span className="field-label">Access</span>
              <select className="select" value={draft.only ? "read" : draft.access} disabled={!!draft.only} onChange={(e) => setDraft({ ...draft, access: e.target.value as Access })}>
                {Object.entries(ACCESS).map(([value, label]) => (
                  <option key={value} value={value}>
                    {label}
                  </option>
                ))}
              </select>
            </label>
            <label className="field">
              <span className="field-label">Access ends</span>
              <select className="select" value={draft.lasts} onChange={(e) => setDraft({ ...draft, lasts: e.target.value as Draft["lasts"] })}>
                {draft.ends ? <option value="keep">{`As it is: ${new Date(draft.ends).toLocaleString()}`}</option> : null}
                <option value="">Never</option>
                <option value="hour">In one hour</option>
                <option value="day">In one day</option>
                <option value="week">In one week</option>
                <option value="date">On a date</option>
              </select>
            </label>
            {draft.lasts === "date" ? (
              <label className="field">
                <span className="field-label">Last day</span>
                <input className="input" type="date" required value={draft.date} onChange={(e) => setDraft({ ...draft, date: e.target.value })} />
              </label>
            ) : null}
            {draft.access === "full" && !draft.only && addingOnly ? (
              <p role="status" style={{ margin: 0, fontSize: 12 }}>
                The switch above allows adding only, so this tool cannot change anything until you turn it off.
              </p>
            ) : null}
            {draft.brain && !draft.only ? (
              <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
                The tool reads what the whole workspace shares, never anyone's private items.{" "}
                {draft.program === "claude-desktop"
                  ? "Claude Desktop can only read the Company Brain. Can add and Can change count for your notes."
                  : `Only an owner or admin's tool with Can change writes to it.${draft.id ? " A tool set up with one click only reads it." : ""}`}
              </p>
            ) : null}
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              <button type="button" className="btn ghost sm" onClick={() => setDraft(null)}>
                Cancel
              </button>
              <button type="submit" className="btn primary sm" disabled={busy || (draft.only ? !draft.only.length : !draft.notes && !draft.brain && !draft.rooms.length) || (draft.lasts === "date" && !draft.date)}>
                {draft.id ? "Save" : "Make the key"}
              </button>
            </div>
          </form>
        </Modal>
      ) : null}

      {made && shown ? (
        <Modal label={`Connect ${made.name}`} width={560} onClose={() => setMade(null)}>
          <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
            <h2 className="panel-title">Connect {made.name}</h2>
            <p style={{ margin: 0, fontSize: 12.5 }}>
              This key is shown once. Mercury keeps only a fingerprint of it, so copy it now.
            </p>
            <pre className="code-block" tabIndex={0} aria-label="Key">
              {made.token}
            </pre>
            <button type="button" className="btn sm" onClick={() => void copy("key", made.token)}>
              {copied === "key" ? <Check size={12} /> : <Copy size={12} />} Copy the key
            </button>
            <p style={{ margin: 0, fontSize: 12.5 }}>{shown.how}</p>
            <pre className="code-block" tabIndex={0} aria-label="Steps" style={{ fontSize: 11 }}>
              {shown.text}
            </pre>
            <div style={{ display: "flex", justifyContent: "space-between", gap: 8 }}>
              <button type="button" className="btn sm" onClick={() => void copy("steps", shown.text)}>
                {copied === "steps" ? <Check size={12} /> : <Copy size={12} />} Copy
              </button>
              <button type="button" className="btn primary sm" onClick={() => setMade(null)}>
                Done
              </button>
            </div>
            {onServer() ? null : (
              <p style={{ margin: 0, fontSize: 11.5, color: "var(--ink-muted)" }}>
                The address works while Mercury is open. If another program takes its port, the port can change.
              </p>
            )}
          </div>
        </Modal>
      ) : null}
    </section>
  );
}
