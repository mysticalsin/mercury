import { Cpu } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { heldBy, here, offered, runsTheCompany } from "../../place";
import { client, type ConnectStatus, type PrivacySettings } from "../api/client";

interface ModelsViewProps {
  privacy: PrivacySettings;
  onToggleLock: () => void;
  say: (message: string) => void;
}

/** The model that answers questions about your vault, and the on-device lock. */
export function ModelsView({ privacy, onToggleLock, say }: ModelsViewProps) {
  const held = heldBy(privacy);
  const [status, setStatus] = useState<ConnectStatus | null>(null);
  const [provider, setProvider] = useState("rust-local");
  const [endpoint, setEndpoint] = useState("http://127.0.0.1:11434");
  // Sent only when the person typed it. What the form was filled with may come from the vault.
  const [edited, setEdited] = useState(false);
  const [trusted, setTrusted] = useState(false);
  const [model, setModel] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const next = await (offered("assistants") ? client.connectStatus() : client.llmChoice());
      setStatus(next);
      setProvider(next.activeLlm.provider || "rust-local");
      if (next.activeLlm.endpoint) setEndpoint(next.activeLlm.endpoint);
      setEdited(false);
      setTrusted(false);
      setModel(next.activeLlm.model ?? "");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Couldn’t read the model setup.");
    }
  }, [say]);
  useEffect(() => {
    if (runsTheCompany()) void load();
  }, [load]);

  const local = status?.localLlms.find((server) => server.id === provider);
  const choose = (next: string) => {
    const active = status?.activeLlm.provider === next ? status.activeLlm : null;
    setProvider(next);
    setModel(active?.model ?? "");
    setEndpoint(active?.endpoint ?? status?.localLlms.find((server) => server.id === next)?.endpoint ?? "");
    setEdited(false);
    setTrusted(false);
  };

  const active = status?.activeLlm;
  const unapproved =
    active?.provider === provider && active.endpointApproved === false && endpoint === active.endpoint;

  const save = async () => {
    setBusy(true);
    try {
      await client.setLlmConfig({
        provider,
        endpoint: edited ? endpoint.trim() || undefined : undefined,
        confirm_address: unapproved && trusted ? endpoint : undefined,
        model: model.trim() || undefined,
        api_key: apiKey.trim() || undefined,
      });
      setApiKey("");
      say("Model saved");
      window.dispatchEvent(new CustomEvent("models-changed"));
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Couldn’t save the model.");
    } finally {
      setBusy(false);
    }
  };

  if (!runsTheCompany())
    return (
      <div className="lb-page" data-testid="lb-models-view">
        <section className="panel-card">
          <p>
            The owner of the server chooses the models and whether text may leave it.
            {privacy.modelMode === "on_device_only" ? " At the moment nothing is sent to another computer." : ""}
          </p>
        </section>
      </div>
    );

  return (
    <div className="lb-page" data-testid="lb-models-view">
      <section className="panel-card">
        <label className="item-row">
          <span>
            <strong>On-device only</strong>
            <span style={{ display: "block", color: "var(--ink-muted)" }}>
              While this is on, no agent, schedule or command sends anything to another computer.{" "}
              {held
                ? ""
                : "Reading a web page, downloading a model or contacting your company server asks you first, each time. "}
              Online apps and agent browser windows are off. {held}
            </span>
          </span>
          <input
            type="checkbox"
            role="switch"
            checked={privacy.modelMode === "on_device_only"}
            disabled={privacy.managed}
            onChange={onToggleLock}
          />
        </label>
      </section>
      <form
        className="panel-card"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <h2 className="panel-title">
          <Cpu size={15} /> Model for questions about your vault
        </h2>
        {offered("localModels") && status?.localLlms.length ? (
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            {status.localLlms.map((server) => (
              <span key={server.id} className={`chip ${server.online ? "pousse" : ""}`}>
                {server.name}: {server.online ? `running, ${server.models.length} ${server.models.length === 1 ? "model" : "models"}` : "not running"}
              </span>
            ))}
          </div>
        ) : null}
        <div className="field-grid">
          <label className="field">
            <span className="field-label">Runs on</span>
            <select className="select" value={provider} onChange={(event) => choose(event.target.value)}>
              <option value="rust-local">Built-in search answers, no model</option>
              {offered("localModels") ? (
                <>
                  <option value="ollama">Ollama</option>
                  <option value="lmstudio">LM Studio</option>
                </>
              ) : null}
              <option value="anthropic">Anthropic</option>
              <option value="custom">Another server that works like OpenAI</option>
            </select>
          </label>
          {provider !== "rust-local" ? (
            <>
              <label className="field">
                <span className="field-label">Model</span>
                <input
                  type="text"
                  className="input"
                  spellCheck={false}
                  list="mind-models"
                  value={model}
                  onChange={(event) => setModel(event.target.value)}
                />
                <datalist id="mind-models">
                  {local?.models.map((name) => <option key={name} value={name} />)}
                </datalist>
              </label>
              {provider !== "anthropic" ? (
                <label className="field">
                  <span className="field-label">Address</span>
                  <input
                    type="text"
                    className="input"
                    spellCheck={false}
                    value={endpoint}
                    onChange={(event) => {
                      setEndpoint(event.target.value);
                      setEdited(true);
                    }}
                  />
                </label>
              ) : null}
              <label className="field">
                <span className="field-label">API key (kept in your keychain)</span>
                <input
                  type="password"
                  className="input"
                  autoComplete="off"
                  placeholder={status?.activeLlm.hasApiKey ? "Saved. Leave blank to keep it." : ""}
                  value={apiKey}
                  onChange={(event) => setApiKey(event.target.value)}
                />
              </label>
            </>
          ) : null}
        </div>
        {unapproved && provider !== "anthropic" ? (
          <label className="item-row">
            <span>
              <strong>This address was not entered on {here()}</strong>
              <span style={{ display: "block", color: "var(--ink-muted)" }}>
                It came with the vault, so nothing is sent to {endpoint}. Tick only if you trust it.
              </span>
            </span>
            <input type="checkbox" checked={trusted} onChange={(event) => setTrusted(event.target.checked)} />
          </label>
        ) : null}
        <div>
          <button type="submit" className="btn primary sm" disabled={busy}>
            {busy ? "Saving…" : "Save"}
          </button>
        </div>
      </form>
    </div>
  );
}
