import type { CSSProperties, ReactNode } from "react";
import { sourceRoute } from "../places";

interface SourceChipProps {
  kind: string;
  id: string;
  tone?: string;
  title: string;
  style?: CSSProperties;
  go: (route: string) => void;
  children: ReactNode;
}

/** Names where something came from, and opens it when it has a page. */
export function SourceChip({ kind, id, tone = "", title, style, go, children }: SourceChipProps) {
  const route = sourceRoute(kind, id);
  return route ? (
    <button type="button" className={`chip clickable ${tone}`} title={title} style={style} onClick={() => go(route)}>
      {children}
    </button>
  ) : (
    <span className={`chip ${tone}`} title={title} style={style}>
      {children}
    </span>
  );
}
