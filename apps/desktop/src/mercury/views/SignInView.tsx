import { KeyRound } from "lucide-react";
import { useEffect, useState } from "react";
import { client, type OAuthAppsSummary } from "../api/client";

/** Sign-in details each provider needs once, before its Connect button works. */
export function SignInView({ say }: { say: (message: string) => void }) {
  const [apps, setApps] = useState<OAuthAppsSummary | null>(null);
  const [broker, setBroker] = useState("");
  const [family, setFamily] = useState("google");
  const [clientId, setClientId] = useState("");
  const [secret, setSecret] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    client
      .oauthApps()
      .then((saved) => {
        setApps(saved);
        setBroker(saved.brokerUrl ?? "");
      })
      .catch((ex: unknown) => say(ex instanceof Error ? ex.message : "Couldn’t read the sign-in setup."));
  }, [say]);

  const save = async () => {
    setBusy(true);
    try {
      const saved = await client.saveOAuthApp({
        family,
        clientId: clientId.trim() || undefined,
        clientSecret: secret.trim() || undefined,
        brokerUrl: broker.trim(),
      });
      setApps(saved.apps);
      setClientId("");
      setSecret("");
      say("Sign-in setup saved");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Couldn’t save the sign-in setup.");
    } finally {
      setBusy(false);
    }
  };

  const clearUnapprovedBroker = async () => {
    setBusy(true);
    try {
      const saved = await client.saveOAuthApp({
        family: "",
        clearUnapprovedBroker: true,
      });
      setApps(saved.apps);
      setBroker(saved.apps.brokerUrl ?? "");
      say("Shared broker cleared");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Couldn’t clear the shared broker.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="lb-page" data-testid="lb-sign-in-view">
      <form
        className="panel-card"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <h2 className="panel-title">
          <KeyRound size={15} /> Sign-in setup
        </h2>
        <p style={{ margin: 0, color: "var(--ink-muted)" }}>
          An account needs a sign-in client before you can connect it. Add the client ID you registered with
          the provider, or the address of a sign-in broker that covers all of them.
        </p>
        <label className="field">
          <span className="field-label">Sign-in broker address (optional)</span>
          <input
            type="url"
            className="input"
            spellCheck={false}
            value={broker}
            onChange={(event) => setBroker(event.target.value)}
          />
        </label>
        {apps?.unapprovedBrokerUrl ? (
          <div
            role="status"
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: "12px",
              padding: "10px 12px",
              borderRadius: "8px",
              border: "1px solid var(--border-subtle, rgba(255,255,255,0.12))",
              color: "var(--ink-muted)",
              fontSize: "13px",
            }}
          >
            <span>
              Unapproved shared broker in this vault: <code>{apps.unapprovedBrokerUrl}</code>. It will not
              be used on this computer until you enter it above and save.
            </span>
            <button
              type="button"
              className="btn sm"
              disabled={busy}
              onClick={() => void clearUnapprovedBroker()}
            >
              Clear shared broker
            </button>
          </div>
        ) : null}
        <div className="field-grid">
          <label className="field">
            <span className="field-label">Provider</span>
            <select className="select" value={family} onChange={(event) => setFamily(event.target.value)}>
              <option value="google">Google</option>
              <option value="microsoft">Microsoft 365</option>
              <option value="github">GitHub</option>
              <option value="linear">Linear</option>
              <option value="slack">Slack</option>
              <option value="notion">Notion</option>
            </select>
          </label>
          <label className="field">
            <span className="field-label">Client ID</span>
            <input
              type="text"
              className="input"
              spellCheck={false}
              value={clientId}
              onChange={(event) => setClientId(event.target.value)}
            />
          </label>
          <label className="field">
            <span className="field-label">Client secret (optional)</span>
            <input
              type="password"
              className="input"
              autoComplete="off"
              value={secret}
              onChange={(event) => setSecret(event.target.value)}
            />
          </label>
        </div>
        <div>
          <button type="submit" className="btn primary sm" disabled={busy}>
            {busy ? "Saving…" : "Save"}
          </button>
        </div>
        {apps?.families?.length ? (
          <ul className="item-list">
            {apps.families.map((item) => (
              <li key={item.family} className="item-row">
                <div>
                  <strong>{item.label}</strong>
                  <div style={{ color: "var(--ink-muted)" }}>
                    {item.configured
                      ? `Client ID ${item.clientIdHint ?? "saved"}`
                      : `No client ID. You can also set ${item.envVarHint}.`}
                  </div>
                </div>
                <span className={`chip ${item.configured ? "pousse" : ""}`}>
                  {item.configured ? "Ready" : "Needs a client ID"}
                </span>
              </li>
            ))}
          </ul>
        ) : null}
      </form>
    </div>
  );
}
