import { useEffect, useRef, useState } from "react";
import type { GraphEdge, GraphNode } from "../api/client";
import { plain } from "../words";

const NODE_COLORS: Record<string, string> = {
  note: "#E9EEEA",
  task: "#FF9A62",
  orb: "#C7DF4E",
  skill: "#7BB5C2",
};

interface ForceGraphCanvasProps {
  nodes: GraphNode[];
  edges: GraphEdge[];
  highlightIds?: string[];
  tall?: boolean;
  onSelectNode?: (node: GraphNode) => void;
}

export function ForceGraphCanvas({
  nodes,
  edges,
  highlightIds = [],
  tall = false,
  onSelectNode,
}: ForceGraphCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [hovered, setHovered] = useState<GraphNode | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [zoom, setZoom] = useState(1);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const width = canvas.clientWidth || 720;
    const height = tall ? 540 : 340;
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    // Seamless Rain Averse depth canvas
    ctx.fillStyle = "#111c22";
    ctx.fillRect(0, 0, width, height);

    const padX = 26;
    const padTop = 10;
    const padBottom = 46;
    const usableW = Math.max(200, width - padX * 2);
    const usableH = Math.max(180, height - padTop - padBottom);
    const sx = (usableW / 1040) * zoom;
    const sy = (usableH / 600) * zoom;
    const ox = padX + (usableW * (1 - zoom)) / 2;
    const oy = padTop + (usableH * (1 - zoom)) / 2;

    const toScreen = (x: number, y: number) => [x * sx + ox, y * sy + oy] as const;
    const byId = new Map(nodes.map((n) => [n.id, n]));
    const hiSet = new Set(highlightIds);

    // Draw edges
    for (const e of edges) {
      const a = byId.get(e.from);
      const b = byId.get(e.to);
      if (!a || !b) continue;
      const [x1, y1] = toScreen(a.fx, a.fy);
      const [x2, y2] = toScreen(b.fx, b.fy);

      const active =
        selectedId === a.id ||
        selectedId === b.id ||
        hovered?.id === a.id ||
        hovered?.id === b.id;

      ctx.save();
      ctx.beginPath();
      if (e.kind === "unlinked_mention") {
        ctx.setLineDash([5, 4]);
        ctx.strokeStyle = active ? "#FF9A62" : "rgba(255, 154, 98, 0.48)";
        ctx.lineWidth = active ? 2 : 1.25;
      } else if (e.kind === "orb_owner") {
        ctx.strokeStyle = active ? "#C7DF4E" : "rgba(199, 223, 78, 0.4)";
        ctx.lineWidth = active ? 1.8 : 1.1;
      } else {
        ctx.strokeStyle = active ? "#E9EEEA" : "rgba(233, 238, 234, 0.24)";
        ctx.lineWidth = active ? 2 : 1.1;
      }
      ctx.moveTo(x1, y1);
      ctx.lineTo(x2, y2);
      ctx.stroke();
      ctx.restore();
    }

    // Draw nodes
    for (const n of nodes) {
      const [x, y] = toScreen(n.fx, n.fy);
      const r = Math.min(13, 6 + Math.sqrt(n.degree + 1) * 1.8);
      const isFocus = n.id === selectedId || n.id === hovered?.id || hiSet.has(n.id);
      const color = NODE_COLORS[n.kind] ?? "#E9EEEA";

      if (isFocus) {
        ctx.beginPath();
        ctx.arc(x, y, r + 5, 0, Math.PI * 2);
        ctx.fillStyle = "rgba(199, 223, 78, 0.22)";
        ctx.fill();
      }

      ctx.beginPath();
      ctx.arc(x, y, r, 0, Math.PI * 2);
      ctx.fillStyle = color;
      ctx.fill();
      ctx.lineWidth = isFocus ? 2 : 1.2;
      ctx.strokeStyle = "#111c22";
      ctx.stroke();

      // Label with crisp translucent Averse backing pill
      ctx.font = `${isFocus ? "600 11px" : "500 10.5px"} Inter, system-ui, sans-serif`;
      const short = n.label.length > 24 ? `${n.label.slice(0, 22).trimEnd()}…` : n.label;
      const tw = ctx.measureText(short).width;
      const ly = y + r + 14;
      ctx.fillStyle = isFocus ? "rgba(14, 23, 28, 0.94)" : "rgba(14, 23, 28, 0.74)";
      ctx.fillRect(x - tw / 2 - 5, ly - 10, tw + 10, 15);
      ctx.fillStyle = isFocus ? "#FFFFFF" : "rgba(233, 238, 234, 0.9)";
      ctx.textAlign = "center";
      ctx.fillText(short, x, ly);
    }
  }, [nodes, edges, highlightIds, hovered, selectedId, tall, zoom]);

  const hitTest = (clientX: number, clientY: number): GraphNode | null => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    const mx = clientX - rect.left;
    const my = clientY - rect.top;
    const width = rect.width || 720;
    const height = rect.height || (tall ? 540 : 340);
    const padX = 26;
    const padTop = 10;
    const padBottom = 46;
    const usableW = Math.max(200, width - padX * 2);
    const usableH = Math.max(180, height - padTop - padBottom);
    const sx = (usableW / 1040) * zoom;
    const sy = (usableH / 600) * zoom;
    const ox = padX + (usableW * (1 - zoom)) / 2;
    const oy = padTop + (usableH * (1 - zoom)) / 2;

    for (let i = nodes.length - 1; i >= 0; i--) {
      const n = nodes[i];
      if (!n) continue;
      const x = n.fx * sx + ox;
      const y = n.fy * sy + oy;
      if (Math.hypot(mx - x, my - y) <= 16) return n;
    }
    return null;
  };

  const controlStyle = {
    background: "rgba(14, 23, 28, 0.88)",
    color: "#e9eeea",
    borderColor: "rgba(233, 238, 234, 0.16)",
    boxShadow: "none",
  };

  return (
    <div className={`graph-stage${tall ? " tall" : ""}`}>
      <canvas
        role="img"
        aria-label="Map of notes and their links"
        ref={canvasRef}
        style={{
          width: "100%",
          height: tall ? 540 : 340,
          display: "block",
          cursor: hovered ? "pointer" : "default",
        }}
        onMouseMove={(e) => setHovered(hitTest(e.clientX, e.clientY))}
        onMouseLeave={() => setHovered(null)}
        onClick={(e) => {
          const hit = hitTest(e.clientX, e.clientY);
          if (hit) {
            setSelectedId(hit.id);
            onSelectNode?.(hit);
          }
        }}
      />
      <div
        style={{
          position: "absolute",
          top: 10,
          right: 10,
          display: "flex",
          gap: 4,
        }}
      >
        <button
          type="button"
          className="btn sm"
          style={controlStyle}
          onClick={() => setZoom((z) => Math.min(1.8, Number((z + 0.15).toFixed(2))))}
          aria-label="Zoom in graph"
        >
          +
        </button>
        <button
          type="button"
          className="btn sm"
          style={controlStyle}
          onClick={() => setZoom((z) => Math.max(0.7, Number((z - 0.15).toFixed(2))))}
          aria-label="Zoom out graph"
        >
          −
        </button>
        <button type="button" className="btn sm" style={controlStyle} onClick={() => setZoom(1)}>
          Reset
        </button>
      </div>
      {hovered ? (
        <div
          style={{
            position: "absolute",
            top: 10,
            left: 12,
            background: "rgba(16, 27, 33, 0.92)",
            color: "#FFFFFF",
            padding: "6px 10px",
            borderRadius: 8,
            fontSize: 12,
            border: "1px solid rgba(199, 223, 78, 0.35)",
            pointerEvents: "none",
          }}
        >
          <b>{hovered.label}</b>{" "}
          <span style={{ color: "#C7DF4E", fontFamily: "var(--font-mono)", fontSize: 11 }}>
            [{plain(hovered.kind)}]
          </span>
          <div style={{ color: "rgba(233, 238, 234, 0.72)", fontSize: 11 }}>{hovered.meta}</div>
        </div>
      ) : null}
      <div className="graph-legend" aria-label="Graph legend">
        <span className="graph-legend-item">
          <span className="graph-dot" style={{ background: "#E9EEEA" }} /> Notes
        </span>
        <span className="graph-legend-item">
          <span className="graph-dot" style={{ background: "#FF9A62" }} /> Tasks
        </span>
        <span className="graph-legend-item">
          <span className="graph-dot" style={{ background: "#C7DF4E" }} /> Automations
        </span>
        <span className="graph-legend-item">
          <span className="graph-dot" style={{ background: "#7BB5C2" }} /> Skills
        </span>
        <span className="graph-legend-item" style={{ color: "#FF9A62" }}>
          --- Mention without a link
        </span>
      </div>
    </div>
  );
}
