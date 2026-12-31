import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { type Host, Section } from "./Section";
import "./styles/rain.css";
import "./styles/field-guide.css";

/** The shell owns the frame and the address. It calls `show` whenever either changes. */
export function mount(box: HTMLElement, host: Host) {
  const root = createRoot(box);
  return {
    show: (view: string, sub: string) =>
      root.render(
        <StrictMode>
          <Section view={view} sub={sub} host={host} />
        </StrictMode>,
      ),
    close: () => root.unmount(),
  };
}
