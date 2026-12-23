import { Download, FolderOpen, FolderSync, RefreshCw, RotateCcw, Upload } from "lucide-react";
import { type ChangeEvent, useEffect, useState } from "react";
import { client, type TidyPlan, type TidyReport, type VaultOverview } from "../api/client";

interface VaultViewProps {
  overview: VaultOverview;
  onRefresh: () => Promise<void>;
  say: (message: string) => void;
}

const count = (n: number, thing: string) => `${n} ${thing}${n === 1 ? "" : "s"}`;

export function VaultView({ overview, onRefresh, say }: VaultViewProps) {
  const [folder, setFolder] = useState(overview.workspace_path);
  const [busy, setBusy] = useState(false);
  const [tidyPlan, setTidyPlan] = useState<TidyPlan | null>(null);
  const [lastTidy, setLastTidy] = useState<TidyReport | null>(null);

  const loadTidyPlan = () =>
    client
      .previewTidyFolders()
      .then((res) => setTidyPlan(res.plan))
      .catch(() => setTidyPlan(null));

  useEffect(() => {
    void loadTidyPlan();
  }, [overview.workspace_path, overview.notes.length]);

  const run = async (work: () => Promise<string>, fallback: string) => {
    setBusy(true);
    try {
      const done = await work();
      await onRefresh();
      await loadTidyPlan();
      say(done);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : fallback);
    } finally {
      setBusy(false);
    }
  };
  const switchFolder = () =>
    run(async () => {
      const { overview: next } = await client.switchVault(folder.trim());
      setFolder(next.workspace_path);
      setLastTidy(null);
      return `Using the vault in ${next.workspace_path}`;
    }, "Couldn’t switch the folder.");
  const readAgain = () =>
    run(async () => {
      await client.overview();
      return "Read the folder again";
    }, "Couldn’t read your vault.");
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
  const applyTidy = () =>
    run(async () => {
      const { report } = await client.applyTidyFolders();
      setLastTidy(report);
      return `Moved ${count(report.moved.length, "note")}${report.skipped.length ? `, skipped ${report.skipped.length}` : ""}`;
    }, "Couldn’t tidy folders.");
  const undoTidy = () => {
    if (!lastTidy?.moved.length) return;
    return run(async () => {
      const { report } = await client.undoTidyFolders(lastTidy.moved);
      setLastTidy(report.skipped.length ? report : null);
      return `Restored ${count(report.moved.length, "note")}${report.skipped.length ? `, skipped ${report.skipped.length}` : ""}`;
    }, "Couldn’t undo tidy folders.");
  };

  const hasMoves = (tidyPlan?.moves.length ?? 0) > 0;
  const showTidy = hasMoves || !!lastTidy;

  return (
    <div className="lb-page" data-testid="lb-vault-view">
      <section className="panel-card">
        <h2 className="panel-title">
          <FolderOpen size={15} /> Vault folder
        </h2>
        <p style={{ margin: 0, color: "var(--ink-muted)" }}>
          Your notes, meetings and tasks are plain Markdown files in this folder on{" "}
          {overview.device_name || "this computer"}. It holds {count(overview.notes.length, "note")},{" "}
          {count(overview.meetings.length, "meeting")} and {count(overview.tasks.length, "task")}.
        </p>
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
        <div>
          <button type="button" className="btn sm" disabled={busy} onClick={() => void readAgain()}>
            <RefreshCw size={13} /> Read the folder again
          </button>
        </div>
      </section>
      {showTidy ? (
        <section className="panel-card" data-testid="lb-tidy-folders">
          <h2 className="panel-title">
            <FolderSync size={15} /> Tidy folders
          </h2>
          {hasMoves && tidyPlan ? (
            <>
              <p style={{ margin: 0, color: "var(--ink-muted)" }}>
                {count(tidyPlan.moves.length, "note")} would move into subfolders matching their folders in
                Mercury. Links, search, attachments and versions keep working.
              </p>
              <ul className="item-list">
                {tidyPlan.moves.map((mv) => (
                  <li key={mv.noteId} className="item-row">
                    <div>
                      <strong>{mv.title}</strong>
                      <div style={{ color: "var(--ink-muted)", fontSize: "12px" }}>
                        <code>{mv.from}</code> → <code>{mv.to}</code>
                      </div>
                    </div>
                  </li>
                ))}
              </ul>
              <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                <button type="button" className="btn primary sm" disabled={busy} onClick={() => void applyTidy()}>
                  Move files
                </button>
              </div>
            </>
          ) : null}
          {lastTidy ? (
            <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              <p style={{ margin: 0, color: "var(--ink-muted)" }}>
                Moved {count(lastTidy.moved.length, "file")}.
                {lastTidy.skipped.length ? ` Skipped ${count(lastTidy.skipped.length, "file")}.` : ""}
              </p>
              {lastTidy.skipped.length ? (
                <ul className="item-list">
                  {lastTidy.skipped.map((sk) => (
                    <li key={sk.noteId} className="item-row">
                      <span>
                        <code>{sk.path}</code> — {sk.reason}
                      </span>
                    </li>
                  ))}
                </ul>
              ) : null}
              {lastTidy.moved.length ? (
                <div>
                  <button type="button" className="btn sm" disabled={busy} onClick={() => void undoTidy()}>
                    <RotateCcw size={13} /> Undo
                  </button>
                </div>
              ) : null}
            </div>
          ) : null}
        </section>
      ) : null}
      <section className="panel-card">
        <h2 className="panel-title">Import and export</h2>
        <p style={{ margin: 0, color: "var(--ink-muted)" }}>
          An export is a zip of the whole vault. Importing one adds its files to this vault. API keys and
          other secrets found in imported files are removed.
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
          <a className="btn sm" href="/api/export/noura" download="mercury-vault.zip">
            <Download size={13} /> Export the vault
          </a>
        </div>
      </section>
    </div>
  );
}
