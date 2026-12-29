// "Send to <company>" beside a note, a meeting or a Brain item of this Mac. The dialog that shows what
// would leave is the shell's. An old department server's own button stays only while no company is
// connected.
import { Building2 } from "lucide-react";
import { type CSSProperties, type ReactNode, useEffect, useState } from "react";
import { onServer } from "../../place.ts";
import { canConnectCompany } from "../department";

interface Props {
  kind: "note" | "meeting";
  /** None for a note that is not saved yet. */
  id: string | null;
  className?: string;
  style?: CSSProperties;
  /** The old button, for a department server that is already set up. */
  old?: ReactNode;
  /** Says why it cannot be sent right now, such as unsaved changes. */
  wait?: () => string | null;
  say?: (message: string) => void;
}

const ask = (path: string) => fetch("/api/" + path, { headers: { "X-Mercury": "local" } }).then((response) => response.json());

/** The companies a note or a meeting was sent to, said before it is deleted here. */
export function SentToCompanies({ kind, id }: { kind: Props["kind"]; id: string }) {
  const [names, setNames] = useState<string[]>([]);
  useEffect(() => {
    if (!canConnectCompany() || onServer()) return;
    void ask("company/sent")
      .then((answer: { items?: { kind: string; id: string; name: string }[] }) => {
        const sent = (answer.items ?? []).filter((item) => item.kind === kind && item.id === id);
        setNames([...new Set(sent.map((item) => item.name))]);
      })
      .catch(() => {});
  }, [kind, id]);
  return names.length ? (
    <p className="mind-note">
      It was also sent to {names.join(" and ")}. Deleting here does not take that back. Settings, Workspace does.
    </p>
  ) : null;
}

export function SendToCompany({ kind, id, className = "btn sm", style, old, wait, say }: Props) {
  const here = canConnectCompany() && !onServer();
  const [names, setNames] = useState<string[] | null>(null);
  useEffect(() => {
    if (!here) return;
    let gone = false;
    void ask("company")
      .then((answer: { companies?: { name: string }[] }) => {
        if (!gone) setNames((answer.companies ?? []).map((company) => company.name));
      })
      // Without the list the button still leads to the dialog, which says what is wrong.
      .catch(() => {
        if (!gone) setNames([]);
      });
    return () => {
      gone = true;
    };
  }, [here]);
  if (!here || !id || (old && !names?.length)) return <>{old}</>;
  return (
    <button
      type="button"
      className={className}
      style={style}
      title="You see exactly what would leave this Mac before anything is sent"
      onClick={() => {
        const why = wait?.();
        if (why) say?.(why);
        else window.dispatchEvent(new CustomEvent("mercury:send-to-company", { detail: { kind, id } }));
      }}
    >
      <Building2 size={12} /> Send to {names?.length === 1 ? names[0] : "a company"}
    </button>
  );
}
