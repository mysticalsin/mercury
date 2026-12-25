import { useEffect, useRef, useState } from "react";
import type { HindsightGraphEdge, HindsightGraphNode } from "../api/client";
import type { BrainMotionMode } from "../places";

export type ConstellationColorMode = "fact_type" | "connectivity" | "recency";

const FACT_COLORS: Record<string, string> = {
  world: "#E9EEEA",
  experience: "#7BB5C2",
  observation: "#C7DF4E",
  mental_model: "#FF9A62",
};

const CLUSTER_PALETTE = [
  "rgba(123, 181, 194, 0.10)",
  "rgba(199, 223, 78, 0.09)",
  "rgba(255, 154, 98, 0.09)",
  "rgba(159, 216, 203, 0.09)",
  "rgba(218, 232, 224, 0.08)",
];

const CLUSTER_STROKES = [
  "rgba(123, 181, 194, 0.30)",
  "rgba(199, 223, 78, 0.28)",
  "rgba(255, 154, 98, 0.28)",
  "rgba(159, 216, 203, 0.28)",
  "rgba(218, 232, 224, 0.24)",
];

/** Monotone-chain 2D convex hull (adapted from hindsight/constellation.tsx). */
function convexHull(points: [number, number][]): [number, number][] {
  if (points.length < 3) return points.slice();
  const pts = points.slice().sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const cross = (o: [number, number], a: [number, number], b: [number, number]) =>
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
  const lower: [number, number][] = [];
  for (const p of pts) {
    while (lower.length >= 2 && cross(lower[lower.length - 2], lower[lower.length - 1], p) <= 0) {
      lower.pop();
    }
    lower.push(p);
  }
  const upper: [number, number][] = [];
  for (let i = pts.length - 1; i >= 0; i--) {
    const p = pts[i];
    while (upper.length >= 2 && cross(upper[upper.length - 2], upper[upper.length - 1], p) <= 0) {
      upper.pop();
    }
    upper.push(p);
  }
  lower.pop();
  upper.pop();
  return lower.concat(upper);
}

/** Rain monotonic cool->warm ramp: Ardoise (#5D96B2) -> Pousse (#C7DF4E) -> Eclaircie (#FF9A62). */
function rainHeatColor(t: number): string {
  const v = Math.max(0, Math.min(1, t));
  const stops = [
    [93, 150, 178],
    [199, 223, 78],
    [255, 154, 98],
  ];
  const seg = v * (stops.length - 1);
  const i = Math.min(Math.floor(seg), stops.length - 2);
  const f = seg - i;
  const a = stops[i];
  const b = stops[i + 1];
  const r = Math.round(a[0] + (b[0] - a[0]) * f);
  const g = Math.round(a[1] + (b[1] - a[1]) * f);
  const bl = Math.round(a[2] + (b[2] - a[2]) * f);
  return `rgb(${r},${g},${bl})`;
}

function hashPhase(id: string): number {
  let h = 0;
  for (let i = 0; i < id.length; i++) h = ((h << 5) - h + id.charCodeAt(i)) | 0;
  return (Math.abs(h) % 628) / 100;
}

interface ConstellationCanvasProps {
  nodes: HindsightGraphNode[];
  edges: HindsightGraphEdge[];
  highlightIds?: string[];
  selectedId?: string | null;
  colorMode: ConstellationColorMode;
  showHulls?: boolean;
  motionMode?: BrainMotionMode;
  onSelectNode?: (node: HindsightGraphNode) => void;
}

export function ConstellationCanvas({
  nodes,
  edges,
  highlightIds = [],
  selectedId = null,
  colorMode,
  showHulls = true,
  motionMode = "balanced",
  onSelectNode,
}: ConstellationCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [hovered, setHovered] = useState<HindsightGraphNode | null>(null);
  const [zoom, setZoom] = useState(1);
  const panRef = useRef({ x: 0, y: 0, dragging: false, lastX: 0, lastY: 0, moved: false });
  const redrawRef = useRef<(() => void) | null>(null);
  const screenPosRef = useRef<Map<string, { x: number; y: number; r: number }>>(new Map());
  const hoveredRef = useRef<HindsightGraphNode | null>(null);
  hoveredRef.current = hovered;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const reduced =
      motionMode === "reduced" ||
      (typeof window !== "undefined" &&
        window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches);

    const phases = new Map(nodes.map((n) => [n.id, hashPhase(n.id)]));
    const hiSet = new Set(highlightIds);
    const clusterOrder = Array.from(new Set(nodes.map((n) => n.clusterKey))).sort();
    const clusterIdx = new Map(clusterOrder.map((k, i) => [k, i]));

    let raf = 0;
    let prevTs = 0;

    const draw = (ts: number) => {
      if (!reduced && !document.hidden) {
        raf = requestAnimationFrame(draw);
      }
      if (ts > 0 && ts - prevTs < 24) return;
      prevTs = ts;

      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      const width = canvas.clientWidth || 760;
      const height = 560;
      if (canvas.width !== Math.round(width * dpr) || canvas.height !== Math.round(height * dpr)) {
        canvas.width = Math.round(width * dpr);
        canvas.height = Math.round(height * dpr);
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

      // Deep Rain Averse obsidian stage
      ctx.fillStyle = "#0e171c";
      ctx.fillRect(0, 0, width, height);

      // Subtle architectural grid dots
      ctx.fillStyle = "rgba(123, 181, 194, 0.08)";
      for (let gx = 24; gx < width; gx += 32) {
        for (let gy = 24; gy < height - 40; gy += 32) {
          ctx.fillRect(gx, gy, 1, 1);
        }
      }

      const padX = 28;
      const padTop = 18;
      const padBottom = 46;
      const usableW = Math.max(200, width - padX * 2);
      const usableH = Math.max(200, height - padTop - padBottom);
      const sx = (usableW / 1040) * zoom;
      const sy = (usableH / 600) * zoom;
      const ox = padX + (usableW * (1 - zoom)) / 2 + panRef.current.x;
      const oy = padTop + (usableH * (1 - zoom)) / 2 + panRef.current.y;

      const t = reduced ? 0 : ts * 0.0011;
      const posMap = new Map<string, { x: number; y: number; r: number }>();

      for (const n of nodes) {
        const ph = phases.get(n.id) ?? 0;
        const driftX = reduced ? 0 : Math.cos(t + ph) * 2.2;
        const driftY = reduced ? 0 : Math.sin(t * 0.85 + ph) * 2.2;
        const x = n.fx * sx + ox + driftX;
        const y = n.fy * sy + oy + driftY;
        const r = Math.min(14, 5.5 + Math.sqrt(n.degree + n.proofCount) * 1.65);
        posMap.set(n.id, { x, y, r });
      }
      screenPosRef.current = posMap;

      // 1. Draw translucent Ontology Cluster Convex Hull Blobs (Hindsight constellation.tsx)
      if (showHulls) {
        const grouped = new Map<string, { label: string; pts: [number, number][] }>();
        for (const n of nodes) {
          const p = posMap.get(n.id);
          if (!p) continue;
          const entry = grouped.get(n.clusterKey) ?? { label: n.clusterLabel, pts: [] };
          entry.pts.push([p.x, p.y]);
          grouped.set(n.clusterKey, entry);
        }
        for (const [ck, group] of grouped.entries()) {
          if (group.pts.length < 2) continue;
          const ci = (clusterIdx.get(ck) ?? 0) % CLUSTER_PALETTE.length;
          ctx.save();
          ctx.fillStyle = CLUSTER_PALETTE[ci];
          ctx.strokeStyle = CLUSTER_STROKES[ci];
          ctx.lineWidth = 1;

          const cx = group.pts.reduce((s, p) => s + p[0], 0) / group.pts.length;
          const cy = group.pts.reduce((s, p) => s + p[1], 0) / group.pts.length;

          if (group.pts.length === 2) {
            const dist = Math.hypot(group.pts[0][0] - group.pts[1][0], group.pts[0][1] - group.pts[1][1]);
            ctx.beginPath();
            ctx.arc(cx, cy, Math.max(26, dist * 0.55 + 16), 0, Math.PI * 2);
            ctx.fill();
            ctx.stroke();
          } else {
            const hull = convexHull(group.pts);
            const padded = hull.map(([hx, hy]): [number, number] => {
              const vx = hx - cx;
              const vy = hy - cy;
              const len = Math.hypot(vx, vy) || 1;
              return [hx + (vx / len) * 24, hy + (vy / len) * 24];
            });
            ctx.beginPath();
            for (let i = 0; i < padded.length; i++) {
              const curr = padded[i];
              const next = padded[(i + 1) % padded.length];
              const midX = (curr[0] + next[0]) * 0.5;
              const midY = (curr[1] + next[1]) * 0.5;
              if (i === 0) {
                const prev = padded[padded.length - 1];
                ctx.moveTo((prev[0] + curr[0]) * 0.5, (prev[1] + curr[1]) * 0.5);
              }
              ctx.quadraticCurveTo(curr[0], curr[1], midX, midY);
            }
            ctx.closePath();
            ctx.fill();
            ctx.stroke();
          }

          // Subtle cluster label near top of hull
          const minY = Math.min(...group.pts.map((p) => p[1])) - 28;
          ctx.font = "600 9.5px JetBrains Mono, monospace";
          ctx.fillStyle = "rgba(233, 238, 234, 0.52)";
          ctx.textAlign = "center";
          ctx.fillText(group.label.toUpperCase().slice(0, 24), cx, Math.max(16, minY));
          ctx.restore();
        }
      }

      const hovId = hoveredRef.current?.id ?? null;

      // 2. Draw 4 Typed Hindsight Edges
      for (const e of edges) {
        const a = posMap.get(e.from);
        const b = posMap.get(e.to);
        if (!a || !b) continue;
        const active =
          selectedId === e.from || selectedId === e.to || hovId === e.from || hovId === e.to;

        ctx.save();
        ctx.beginPath();
        if (e.linkType === "temporal") {
          ctx.setLineDash([4, 4]);
          ctx.strokeStyle = active ? "#FF9A62" : "rgba(255, 154, 98, 0.34)";
          ctx.lineWidth = active ? 1.8 : 1.0;
        } else if (e.linkType === "causal") {
          ctx.strokeStyle = active ? "#C7DF4E" : "rgba(199, 223, 78, 0.42)";
          ctx.lineWidth = active ? 2.1 : 1.25;
        } else if (e.linkType === "entity") {
          ctx.strokeStyle = active ? "#7BB5C2" : "rgba(123, 181, 194, 0.36)";
          ctx.lineWidth = active ? 1.9 : 1.1;
        } else {
          ctx.strokeStyle = active ? "#E9EEEA" : "rgba(233, 238, 234, 0.22)";
          ctx.lineWidth = active ? 1.6 : 0.95;
        }
        ctx.moveTo(a.x, a.y);
        ctx.lineTo(b.x, b.y);
        ctx.stroke();
        ctx.restore();
      }

      // 3a. Draw Typed Memory Nodes
      for (const n of nodes) {
        const p = posMap.get(n.id);
        if (!p) continue;
        const isFocus = n.id === selectedId || n.id === hovId || hiSet.has(n.id);
        const fill =
          colorMode === "connectivity"
            ? rainHeatColor(n.connectivityHeat)
            : colorMode === "recency"
              ? rainHeatColor(n.recencyHeat)
              : FACT_COLORS[n.factType] ?? "#E9EEEA";

        if (isFocus || n.factType === "mental_model") {
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.r + (isFocus ? 6 : 3.5), 0, Math.PI * 2);
          ctx.fillStyle = isFocus ? "rgba(199, 223, 78, 0.24)" : "rgba(255, 154, 98, 0.16)";
          ctx.fill();
        }

        ctx.beginPath();
        ctx.arc(p.x, p.y, p.r, 0, Math.PI * 2);
        ctx.fillStyle = fill;
        ctx.fill();
        ctx.lineWidth = isFocus ? 2 : 1.2;
        ctx.strokeStyle = isFocus ? "#C7DF4E" : "#0e171c";
        ctx.stroke();
      }

      // 3b. Priority-ordered non-overlapping node labels (AABB collision rejection)
      const labelOrder = nodes.slice().sort((a, b) => {
        const score = (node: HindsightGraphNode) =>
          (node.id === selectedId ? 1000 : 0) +
          (node.id === hovId ? 900 : 0) +
          (hiSet.has(node.id) ? 500 : 0) +
          (node.factType === "mental_model" ? 120 : 0) +
          node.degree * 10 +
          node.proofCount * 4;
        return score(b) - score(a);
      });

      const placedLabels: Array<{ x1: number; y1: number; x2: number; y2: number }> = [];
      for (const n of labelOrder) {
        const p = posMap.get(n.id);
        if (!p) continue;
        const mustShow = n.id === selectedId || n.id === hovId;
        const isFocus = mustShow || hiSet.has(n.id);

        ctx.font = `${isFocus ? "600 11px" : "500 10.5px"} Inter, system-ui, sans-serif`;
        const short = n.label.length > 22 ? `${n.label.slice(0, 20).trimEnd()}…` : n.label;
        const tw = ctx.measureText(short).width;
        const bx1 = p.x - tw / 2 - 5;
        const by1 = p.y + p.r + 3;
        const bx2 = p.x + tw / 2 + 5;
        const by2 = by1 + 15;

        const collides = placedLabels.some(
          (b) => !(bx2 + 5 < b.x1 || bx1 - 5 > b.x2 || by2 + 3 < b.y1 || by1 - 3 > b.y2),
        );
        if (collides && !mustShow) continue;

        placedLabels.push({ x1: bx1, y1: by1, x2: bx2, y2: by2 });
        ctx.fillStyle = isFocus ? "rgba(11, 18, 22, 0.94)" : "rgba(11, 18, 22, 0.78)";
        ctx.fillRect(bx1, by1, bx2 - bx1, by2 - by1);
        ctx.fillStyle = isFocus ? "#FFFFFF" : "rgba(233, 238, 234, 0.92)";
        ctx.textAlign = "center";
        ctx.fillText(short, p.x, by1 + 11.5);
      }
    };

    const requestRedraw = () => {
      cancelAnimationFrame(raf);
      prevTs = 0;
      raf = requestAnimationFrame(draw);
    };
    redrawRef.current = requestRedraw;

    draw(0);
    return () => {
      redrawRef.current = null;
      cancelAnimationFrame(raf);
    };
  }, [nodes, edges, highlightIds, selectedId, colorMode, showHulls, zoom, motionMode]);

  const hitTest = (clientX: number, clientY: number): HindsightGraphNode | null => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    const mx = clientX - rect.left;
    const my = clientY - rect.top;
    for (let i = nodes.length - 1; i >= 0; i--) {
      const n = nodes[i];
      const p = screenPosRef.current.get(n.id);
      if (p && Math.hypot(mx - p.x, my - p.y) <= Math.max(15, p.r + 5)) {
        return n;
      }
    }
    return null;
  };

  const controlStyle = {
    background: "rgba(11, 18, 22, 0.88)",
    color: "#e9eeea",
    borderColor: "rgba(233, 238, 234, 0.16)",
    boxShadow: "none",
  };

  return (
    <div className="graph-stage tall" style={{ minHeight: 560 }}>
      <canvas
        ref={canvasRef}
        style={{
          width: "100%",
          height: 560,
          display: "block",
          cursor: hovered ? "pointer" : "grab",
        }}
        onPointerDown={(e) => {
          panRef.current = {
            ...panRef.current,
            dragging: true,
            lastX: e.clientX,
            lastY: e.clientY,
            moved: false,
          };
        }}
        onPointerMove={(e) => {
          if (panRef.current.dragging) {
            const dx = e.clientX - panRef.current.lastX;
            const dy = e.clientY - panRef.current.lastY;
            if (Math.abs(dx) > 2 || Math.abs(dy) > 2) panRef.current.moved = true;
            panRef.current.x += dx;
            panRef.current.y += dy;
            panRef.current.lastX = e.clientX;
            panRef.current.lastY = e.clientY;
            redrawRef.current?.();
            return;
          }
          setHovered(hitTest(e.clientX, e.clientY));
        }}
        onPointerUp={(e) => {
          const moved = panRef.current.moved;
          panRef.current.dragging = false;
          if (!moved) {
            const hit = hitTest(e.clientX, e.clientY);
            if (hit) onSelectNode?.(hit);
          }
        }}
        onPointerLeave={() => {
          panRef.current.dragging = false;
          setHovered(null);
        }}
        onWheel={(e) => {
          setZoom((z) => Math.max(0.65, Math.min(2.0, Number((z + (e.deltaY < 0 ? 0.1 : -0.1)).toFixed(2)))));
        }}
      />

      <div style={{ position: "absolute", top: 10, right: 10, display: "flex", gap: 4 }}>
        <button
          type="button"
          className="btn sm"
          style={controlStyle}
          onClick={() => setZoom((z) => Math.min(2.0, Number((z + 0.15).toFixed(2))))}
          aria-label="Zoom in constellation"
        >
          +
        </button>
        <button
          type="button"
          className="btn sm"
          style={controlStyle}
          onClick={() => setZoom((z) => Math.max(0.65, Number((z - 0.15).toFixed(2))))}
          aria-label="Zoom out constellation"
        >
          −
        </button>
        <button
          type="button"
          className="btn sm"
          style={controlStyle}
          onClick={() => {
            panRef.current.x = 0;
            panRef.current.y = 0;
            setZoom(1);
            redrawRef.current?.();
          }}
        >
          Reset
        </button>
      </div>

      {/* Rich Hindsight Provenance Hover Card */}
      {hovered ? (
        <div
          style={{
            position: "absolute",
            top: 12,
            left: 12,
            maxWidth: 310,
            background: "rgba(11, 18, 22, 0.94)",
            color: "#FFFFFF",
            padding: "10px 12px",
            borderRadius: 11,
            fontSize: 12,
            border: "1px solid rgba(199, 223, 78, 0.36)",
            boxShadow: "0 14px 36px rgba(0, 0, 0, 0.45)",
            pointerEvents: "none",
          }}
        >
          <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8, marginBottom: 4 }}>
            <span
              style={{
                fontSize: 10,
                fontWeight: 600,
                textTransform: "uppercase",
                letterSpacing: "0.05em",
                color: FACT_COLORS[hovered.factType] ?? "#C7DF4E",
              }}
            >
              {hovered.factType.replace("_", " ")} · {hovered.sourceKind}
            </span>
            <span style={{ fontSize: 10.5, color: "#9eb1b8", fontFamily: "var(--font-mono)" }}>
              {hovered.degree} links · {Math.round(hovered.confidence * 100)}%
            </span>
          </div>
          <div style={{ fontWeight: 600, marginBottom: 4 }}>{hovered.label}</div>
          <div style={{ color: "#b6c7cc", fontSize: 11.5, lineHeight: 1.45, marginBottom: 6 }}>
            {hovered.snippet}
          </div>
          <div style={{ fontSize: 10.5, color: "#8ca0a8", fontFamily: "var(--font-mono)" }}>
            Cluster: {hovered.clusterLabel} · Proof: {hovered.proofCount} · {hovered.occurredAt.slice(0, 10)}
          </div>
          {hovered.entities.length > 0 ? (
            <div style={{ display: "flex", gap: 4, flexWrap: "wrap", marginTop: 6 }}>
              {hovered.entities.slice(0, 4).map((ent) => (
                <span
                  key={ent}
                  style={{
                    fontSize: 10,
                    padding: "1px 6px",
                    borderRadius: 4,
                    background: "rgba(123, 181, 194, 0.16)",
                    color: "#a7d5df",
                  }}
                >
                  {ent}
                </span>
              ))}
            </div>
          ) : null}
        </div>
      ) : null}

      <div className="graph-legend" aria-label="Hindsight Constellation legend">
        <span className="graph-legend-item">
          <span className="graph-dot" style={{ background: "#E9EEEA" }} /> World
        </span>
        <span className="graph-legend-item">
          <span className="graph-dot" style={{ background: "#7BB5C2" }} /> Experience
        </span>
        <span className="graph-legend-item">
          <span className="graph-dot" style={{ background: "#C7DF4E" }} /> Observation
        </span>
        <span className="graph-legend-item">
          <span className="graph-dot" style={{ background: "#FF9A62" }} /> Mental Model
        </span>
        <span className="graph-legend-item" style={{ color: "#C7DF4E" }}>
          — Causal
        </span>
        <span className="graph-legend-item" style={{ color: "#7BB5C2" }}>
          — Entity
        </span>
        <span className="graph-legend-item" style={{ color: "#E9EEEA" }}>
          — Semantic
        </span>
        <span className="graph-legend-item" style={{ color: "#FF9A62" }}>
          --- Temporal
        </span>
      </div>
    </div>
  );
}
