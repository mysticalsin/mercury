import type { CSSProperties, ReactNode } from "react";
import { sourceRoute } from "../places";

interface SourceChipProps {
  kind: string;
  id: string;
  tone?: string;
  title: string;
  style?: CSSProperties;
  go: (route: string) => void;
  /** Runs before the page is opened. */
  opening?: () => void;
  children: ReactNode;
}

/** Names where something came from, and opens it when it has a page. */
export function SourceChip({ kind, id, tone = "", title, style, go, opening, children }: SourceChipProps) {
  // A record of the Brain has no page: the workspace screens open it over this one.
  if (kind === "knowledge") {
    return (
      <button type="button" className={`chip clickable ${tone}`} title={title} style={style} data-cmd="knowledge" data-key={id} onClick={opening}>
        {children}
      </button>
    );
  }
  const route = sourceRoute(kind, id);
  return route ? (
    <button type="button" className={`chip clickable ${tone}`} title={title} style={style} onClick={() => {
      opening?.();
      go(route);
    }}>
      {children}
    </button>
  ) : (
    <span className={`chip ${tone}`} title={title} style={style}>
      {children}
    </span>
  );
}
