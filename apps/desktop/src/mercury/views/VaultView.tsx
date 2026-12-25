import { Download, FolderOpen, RefreshCw, Upload } from "lucide-react";
import { type ChangeEvent, type MouseEvent, useState } from "react";
import { offered, onServer } from "../../place";
import { ApiError, client, type VaultOverview } from "../api/client";

interface VaultViewProps {
  overview: VaultOverview;
  onRefresh: () => Promise<void>;
  say: (message: string) => void;
}

const count = (n: number, thing: string) => `${n} ${thing}${n === 1 ? "" : "s"}`;

export function VaultView({ overview, onRefresh, say }: VaultViewProps) {
  const [folder, setFolder] = useState(overview.workspace_path);
  const [busy, setBusy] = useState(false);
  // Set while two folders carry one identity, until the person says which is the copy.
  const [twin, setTwin] = useState<{ here: string; other: string; question: string } | null>(null);

  const run = async (work: () => Promise<string>, fallback: string) => {
    setBusy(true);
    try {
      const done = await work();
      await onRefresh();
      say(done);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : fallback);
    } finally {
      setBusy(false);
    }
  };
  const switchFolder = (copy?: "this" | "other") =>
    run(async () => {
      const here = copy && twin ? twin.here : folder.trim();
      setTwin(null);
      let next: VaultOverview;
      try {
        ({ overview: next } = await client.switchVault(here, undefined, copy));
      } catch (ex) {
        if (ex instanceof ApiError && ex.twin) setTwin({ here, other: ex.twin, question: ex.message });
        throw ex;
      }
      setFolder(next.workspace_path);
      // This folder may need the person's yes for cloud models.
      window.dispatchEvent(new Event("mercury-folder-opened"));
      return `Using the vault in ${next.workspace_path}`;
    }, "Couldn’t switch the folder.");
  const readAgain = () =>
    run(async () => {
      await client.overview();
      return "Read the folder again";
    }, "Couldn’t read your vault.");
  // The prompt, where there is one, comes before the download: a link alone could only fail.
  const exportVault = async (event: MouseEvent) => {
    event.preventDefault();
    try {
      await client.checkIdentity();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Couldn’t export the vault.");
      return;
    }
    const link = document.createElement("a");
    link.href = "/api/export/noura";
    link.download = "mercury-vault.zip";
    link.click();
  };
  const importZip = async (event: ChangeEvent<HTMLInputElement>) => {
    const input = event.target;
    const file = input.files?.[0];
    if (!file) return;
    await run(async () => {
      const { report } = await client.importNouraZip(new Uint8Array(await file.arrayBuffer()));
      return `Imported ${report.imported_files} files and removed ${report.scrubbed_secrets} secrets`;
    }, "Couldn’t import the file.");
    input.value = "";
  };

  return (
    <div className="lb-page" data-testid="lb-vault-view">
      <section className="panel-card">
        <h2 className="panel-title">
          <FolderOpen size={15} /> Vault folder
        </h2>
        <p style={{ margin: 0, color: "var(--ink-muted)" }}>
          Your notes, meetings and tasks are plain Markdown files{" "}
          {offered("folders") ? `in this folder on ${overview.device_name || "this computer"}` : `kept on ${onServer()?.name ?? "the server"}`}. It holds {count(overview.notes.length, "note")},{" "}
          {count(overview.meetings.length, "meeting")} and {count(overview.tasks.length, "task")}.
        </p>
        {offered("folders") ? (
          <>
            <form
              style={{ display: "flex", gap: 8, alignItems: "end" }}
              onSubmit={(event) => {
                event.preventDefault();
                void switchFolder();
              }}
            >
              <label className="field" style={{ flex: 1 }}>
                <span className="field-label">Folder</span>
                <input
                  type="text"
                  className="input"
                  spellCheck={false}
                  required
                  value={folder}
                  onChange={(event) => setFolder(event.target.value)}
                />
              </label>
              <button type="submit" className="btn primary" disabled={busy || !folder.trim()}>
                Use this folder
              </button>
            </form>
            {twin ? (
              <div role="alert" className="item-row" style={{ gap: 8, flexWrap: "wrap" }}>
                <span style={{ flex: "1 1 100%" }}>{twin.question}</span>
                <button type="button" className="btn sm" disabled={busy} onClick={() => void switchFolder("this")}>
                  The copy is {twin.here}
                </button>
                <button type="button" className="btn sm" disabled={busy} onClick={() => void switchFolder("other")}>
                  The copy is {twin.other}
                </button>
                <button type="button" className="btn sm ghost" onClick={() => setTwin(null)}>
                  Cancel
                </button>
              </div>
            ) : null}
            <div>
              <button type="button" className="btn sm" disabled={busy} onClick={() => void readAgain()}>
                <RefreshCw size={13} /> Read the folder again
              </button>
            </div>
          </>
        ) : null}
      </section>
      {overview.problems?.length ? (
        <section className="panel-card" aria-label="Files that cannot be read">
          <h2 className="panel-title">Files that cannot be read</h2>
          <p style={{ margin: 0, color: "var(--ink-muted)" }}>
            These are in the folder but not among your notes, meetings or tasks. Nothing is done to them.
          </p>
          <ul style={{ margin: 0 }}>
            {overview.problems.map((problem) => (
              <li key={problem.path + problem.reason}>
                {problem.path ? `${problem.path}: ` : ""}
                {problem.reason}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      <section className="panel-card">
        <h2 className="panel-title">Import and export</h2>
        <p style={{ margin: 0, color: "var(--ink-muted)" }}>
          An export is a zip of every file in the vault folder, with your smart folders and which folders
          and notes are closed to agents. Importing one adds to this vault, and nothing closed here opens.
          Keys and other secrets found in notes, canvases, YAML and JSON files are removed. Other files
          travel as they are.
        </p>
        <p style={{ margin: 0, color: "var(--ink-muted)" }}>
          Not in an export: settings, API keys and connected apps, the Trash, earlier versions of notes, the
          list of who read what, hidden files, and your agents with their chats and Brain. A full backup,
          under Settings, keeps those.
        </p>
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          <label className="btn sm">
            <Upload size={13} /> Import a zip
            <input
              type="file"
              accept=".zip"
              aria-label="Import a zip"
              className="file-input"
              disabled={busy}
              onChange={(event) => void importZip(event)}
            />
          </label>
          <a className="btn sm" href="/api/export/noura" download="mercury-vault.zip" onClick={exportVault}>
            <Download size={13} /> Export the vault
          </a>
        </div>
      </section>
    </div>
  );
}
