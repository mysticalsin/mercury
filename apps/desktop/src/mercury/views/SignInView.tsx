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
          Before you can connect an account, the provider needs to know this app. Ask your IT team for a client
          ID, or for the address of a sign-in service that covers every provider.
        </p>
        <label className="field">
          <span className="field-label">Sign-in service address (optional)</span>
          <input
            type="url"
            className="input"
            spellCheck={false}
            value={broker}
            onChange={(event) => setBroker(event.target.value)}
          />
        </label>
        {apps?.unapprovedBrokerUrl ? (
          <p role="status" style={{ margin: 0 }}>
            This vault names the sign-in service {apps.unapprovedBrokerUrl}, which was not entered on this computer, so it is
            not used.{" "}
            <button type="button" className="btn sm" onClick={() => setBroker(apps.unapprovedBrokerUrl ?? "")}>
              Use this address
            </button>{" "}
            Save to confirm it.
          </p>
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
                      : "No client ID yet. Choose the provider above and add one."}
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
