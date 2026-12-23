import { useEffect, useRef, useState } from "react";
import type { BrainMotionMode } from "../places";
import { count, plain } from "../words";

export interface NeuralNode {
  id: string;
  sourceId: string;
  kind: "note" | "meeting" | "task" | "skill" | "orb" | "email" | "calendar" | "observation" | "mental_model" | string;
  label: string;
  subtitle: string;
  cluster: string;
  degree: number;
  factType?: string;
}

export interface NeuralLink {
  from: string;
  to: string;
  kind: string; // causal | entity | semantic | temporal | wikilink
  weight?: number;
}

const KIND_COLOR: Record<string, string> = {
  note: "#E9EEEA",
  meeting: "#7BB5C2",
  task: "#FF9A62",
  orb: "#C7DF4E",
  skill: "#9FD8CB",
  email: "#FFD485",
  calendar: "#86D2E0",
  observation: "#B9E36B",
  mental_model: "#D6F26D",
};

function hashSeed(s: string): number {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return Math.abs(h);
}

/**
 * Projects a 3D point inside a sculpted dual-hemisphere cerebral envelope.
 * Left hemisphere holds factual & structural memory; right holds episodes, tasks & reflections.
 */
function sculptBrainPoint(u: number, v: number, hemisphereSign: number): [number, number, number] {
  const phi = Math.acos(2 * v - 1);
  const theta = u * Math.PI * 2;
  let sx = Math.sin(phi) * Math.cos(theta);
  let sy = Math.cos(phi);
  let sz = Math.sin(phi) * Math.sin(theta);

  // Compress vertically slightly & elongate front-to-back like real cortex
  sx *= 0.86;
  sy *= 0.78;
  sz *= 1.12;

  // Sculpt longitudinal fissure separating left & right hemispheres
  const lobeOffset = 0.24 * hemisphereSign;
  const x = sx * 0.64 + lobeOffset;
  const y = sy + 0.08 * Math.sin(sz * 2.2) - 0.05 * Math.abs(x);
  const z = sz;
  return [x, y, z];
}

interface NeuralBrainCanvasProps {
  variant: "orb" | "studio";
  nodes?: NeuralNode[];
  links?: NeuralLink[];
  highlightIds?: string[];
  selectedId?: string | null;
  active?: boolean;
  motionMode?: BrainMotionMode;
  onSelectNode?: (node: NeuralNode) => void;
}

interface ProjectedNeuron {
  node: NeuralNode;
  sx: number;
  sy: number;
  sz: number;
  r: number;
}

export function NeuralBrainCanvas({
  variant,
  nodes = [],
  links = [],
  highlightIds = [],
  selectedId = null,
  active = false,
  motionMode = "balanced",
  onSelectNode,
}: NeuralBrainCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [hovered, setHovered] = useState<NeuralNode | null>(null);
  const projectedRef = useRef<ProjectedNeuron[]>([]);
  const dragRef = useRef<{ down: boolean; lastX: number; lastY: number; moved: boolean }>({
    down: false,
    lastX: 0,
    lastY: 0,
    moved: false,
  });
  const cameraRef = useRef({ rotY: 0.42, rotX: 0.18, zoom: 1.0, pointerX: 0, pointerY: 0 });
  const activeRef = useRef(active);
  activeRef.current = active;
  const selectedRef = useRef(selectedId);
  selectedRef.current = selectedId;
  const highlightRef = useRef<Set<string>>(new Set(highlightIds));
  highlightRef.current = new Set(highlightIds);
  const hoveredRef = useRef<NeuralNode | null>(null);
  hoveredRef.current = hovered;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const isOrb = variant === "orb";
    const reduced =
      motionMode === "reduced" ||
      (typeof window !== "undefined" &&
        window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches);

    const shellCount = isOrb
      ? motionMode === "high"
        ? 3600
        : 2400
      : motionMode === "high"
        ? 4400
        : 2800;

    // Seed dual-hemisphere cortical shell particles (Sphere.tsx + Mercury Brain DNA)
    const shellPts: {
      x: number;
      y: number;
      z: number;
      hemi: number;
      phase: number;
    }[] = [];
    for (let i = 0; i < shellCount; i++) {
      const hemi = i % 2 === 0 ? -1 : 1;
      const u = ((i * 0.61803398875) % 1 + 1) % 1;
      const v = (i + 0.5) / shellCount;
      const [x, y, z] = sculptBrainPoint(u, v, hemi);
      shellPts.push({ x, y, z, hemi, phase: (i * 0.17) % (Math.PI * 2) });
    }

    // Seed glowing cortical sulcus ribbons (bi-hemispheric brain folds like Mercury - Today)
    const corticalRibbons: [number, number, number][][] = [];
    const ribbonCount = isOrb ? 14 : 18;
    for (let r = 0; r < ribbonCount; r++) {
      const hemi = r % 2 === 0 ? -1 : 1;
      const band: [number, number, number][] = [];
      const baseV = 0.16 + ((r / ribbonCount) * 0.68);
      for (let step = 0; step <= 26; step++) {
        const u = (step / 26) * 0.85 + r * 0.13;
        const wiggle = Math.sin(step * 0.65 + r * 1.4) * 0.06;
        const [bx, by, bz] = sculptBrainPoint(u % 1, Math.min(0.95, Math.max(0.05, baseV + wiggle)), hemi);
        band.push([bx * 0.94, by * 0.94, bz * 0.94]);
      }
      corticalRibbons.push(band);
    }

    // Map real vault nodes deterministically to 3D cortical regions inside the brain
    const placedNodes = nodes.map((n, idx) => {
      const h = hashSeed(n.id);
      const hemi =
        n.kind === "task" || n.kind === "meeting" || n.kind === "calendar" || n.kind === "email"
          ? 1
          : -1;
      const u = ((h % 997) / 997 + idx * 0.11) % 1;
      const v = 0.18 + ((Math.floor(h / 997) % 640) / 1000);
      const [bx, by, bz] = sculptBrainPoint(u, v, hemi);
      const depthScale = 0.72 + ((h % 19) / 100);
      return {
        node: n,
        x: bx * depthScale,
        y: by * depthScale,
        z: bz * depthScale,
        phase: (h % 628) / 100,
      };
    });

    const nodeIndexById = new Map(placedNodes.map((p, i) => [p.node.id, i]));
    const resolvedLinks = links
      .map((l) => {
        const a = nodeIndexById.get(l.from);
        const b = nodeIndexById.get(l.to);
        if (a === undefined || b === undefined || a === b) return null;
        return { a, b, kind: l.kind, weight: l.weight ?? 0.7 };
      })
      .filter((x): x is { a: number; b: number; kind: string; weight: number } => x !== null);

    // Synaptic electrons racing along real links (jarvis-orb.ts DNA!)
    const electronCount = Math.min(36, Math.max(10, resolvedLinks.length * 2));
    const electrons = Array.from({ length: electronCount }, (_, i) => ({
      linkIdx: resolvedLinks.length > 0 ? i % resolvedLinks.length : -1,
      t: (i * 0.27) % 1,
      speed: 0.0045 + (i % 5) * 0.0014,
      color: i % 3 === 0 ? "#C7DF4E" : i % 3 === 1 ? "#FF9A62" : "#7BB5C2",
    }));

    // Build 1-hop adjacency for focus highlighting
    const adjacency = new Map<string, Set<string>>();
    for (const l of links) {
      if (!adjacency.has(l.from)) adjacency.set(l.from, new Set());
      if (!adjacency.has(l.to)) adjacency.set(l.to, new Set());
      adjacency.get(l.from)!.add(l.to);
      adjacency.get(l.to)!.add(l.from);
    }

    let raf = 0;
    let prevTs = 0;
    // Animation time. It only advances while frames are drawn, so nothing jumps after the window was hidden.
    let elapsed = 0;
    let energy = 0;
    let width = 320;
    let height = 320;

    const resize = () => {
      const rect = canvas.getBoundingClientRect();
      width = Math.max(180, rect.width || (isOrb ? 210 : 720));
      height = Math.max(180, rect.height || (isOrb ? 210 : 520));
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };

    const project = (
      x: number,
      y: number,
      z: number,
      sinY: number,
      cosY: number,
      sinX: number,
      cosX: number,
      radius: number,
      cx: number,
      cy: number,
    ) => {
      const rx = x * cosY - z * sinY;
      const rz = z * cosY + x * sinY;
      const ry = y * cosX - rz * sinX;
      const fz = rz * cosX + y * sinX;
      const persp = 3.1 / (3.1 - fz * 0.72);
      return {
        sx: cx + rx * radius * persp,
        sy: cy + ry * radius * persp,
        sz: fz,
        persp,
      };
    };

    const draw = (ts: number) => {
      if (!reduced && !document.hidden) {
        raf = requestAnimationFrame(draw);
      }
      // About 60 frames a second at most. Motion follows the clock, not the frame count.
      if (prevTs && ts - prevTs < 15) return;
      const passed = prevTs ? Math.min(ts - prevTs, 100) : 0;
      prevTs = ts;
      elapsed += passed;
      const step = passed / (1000 / 60);

      const t = reduced ? 1.2 : elapsed * 0.00055;
      const cam = cameraRef.current;
      if (!dragRef.current.down && !reduced) {
        cam.rotY += (isOrb ? 0.0042 : 0.0024) * step;
      }

      const targetEnergy = activeRef.current || highlightRef.current.size > 0 ? 1 : 0;
      energy += (targetEnergy - energy) * (reduced ? 0.06 : 1 - 0.94 ** step);

      ctx.clearRect(0, 0, width, height);

      const cx = width * 0.5;
      const cy = height * (isOrb ? 0.5 : 0.47);
      const baseRadius = Math.min(width, height) * (isOrb ? 0.39 : 0.34) * cam.zoom;

      // Ambient cerebral core halo
      const halo = ctx.createRadialGradient(cx, cy, baseRadius * 0.08, cx, cy, baseRadius * 1.42);
      halo.addColorStop(0, "rgba(123, 181, 194, 0.24)");
      halo.addColorStop(0.45, "rgba(199, 223, 78, 0.09)");
      halo.addColorStop(1, "rgba(8, 14, 18, 0)");
      ctx.fillStyle = halo;
      ctx.fillRect(0, 0, width, height);

      const rotY = cam.rotY + cam.pointerX * 0.25;
      const rotX = cam.rotX + cam.pointerY * 0.22;
      const sinY = Math.sin(rotY);
      const cosY = Math.cos(rotY);
      const sinX = Math.sin(rotX);
      const cosX = Math.cos(rotX);

      // 1. Draw glowing cortical ribbons (gyri wave contours)
      ctx.save();
      ctx.globalCompositeOperation = "lighter";
      for (let r = 0; r < corticalRibbons.length; r++) {
        const band = corticalRibbons[r];
        const pulse = 0.5 + 0.5 * Math.sin(t * 2.1 + r * 0.7);
        ctx.beginPath();
        for (let i = 0; i < band.length; i++) {
          const [bx, by, bz] = band[i];
          const breathe = 1 + 0.025 * Math.sin(t * 2.4 + by * 5 + r) + energy * 0.025;
          const p = project(bx * breathe, by * breathe, bz * breathe, sinY, cosY, sinX, cosX, baseRadius, cx, cy);
          if (i === 0) ctx.moveTo(p.sx, p.sy);
          else ctx.lineTo(p.sx, p.sy);
        }
        ctx.lineWidth = isOrb ? 1.15 : 1.0;
        ctx.strokeStyle =
          r % 3 === 0
            ? `rgba(199, 223, 78, ${0.09 + pulse * 0.14 + energy * 0.09})`
            : r % 3 === 1
              ? `rgba(123, 181, 194, ${0.14 + pulse * 0.18})`
              : `rgba(233, 238, 234, ${0.09 + pulse * 0.12})`;
        ctx.stroke();
      }
      ctx.restore();

      // 2. Draw dual-hemisphere particle cloud (Sphere.tsx flowing ridge wave)
      ctx.save();
      ctx.globalCompositeOperation = "lighter";
      const colors = ["#9EE6D5", "#E9EEEA", "#C7DF4E", "#FF9A62", "#7BB5C2"];
      for (let i = 0; i < shellPts.length; i++) {
        const pt = shellPts[i];
        const wave = Math.sin(pt.y * 8.5 + pt.z * 3.8 + t * 1.9 + pt.phase * 0.15);
        const ridge = Math.pow((1 + Math.sin(pt.y * 14 + pt.x * 7 + t * 1.4)) * 0.5, 4);
        const scale = 1 + 0.048 * wave + energy * 0.032 * Math.sin(t * 6 - pt.z * 4);
        const p = project(pt.x * scale, pt.y * scale, pt.z * scale, sinY, cosY, sinX, cosX, baseRadius, cx, cy);
        const alpha = Math.min(0.88, Math.max(0.08, (0.28 + 0.34 * (p.sz + 0.8)) * (0.45 + ridge * 1.1)));
        const dot = (isOrb ? 1.05 : 1.18) + ridge * 1.1 + Math.max(0, p.sz) * 0.42;
        const cIdx =
          ridge > 0.72
            ? 2
            : pt.hemi > 0 && wave > 0.55
              ? 3
              : wave < -0.55
                ? 4
                : pt.x + pt.y > 0.45
                  ? 1
                  : 0;
        ctx.fillStyle = colors[cIdx];
        ctx.globalAlpha = isOrb ? alpha * 0.92 : alpha * 0.52;
        ctx.fillRect(p.sx, p.sy, dot, dot);
      }

      // 3. Draw three inclined orbital electron tracks around the brain
      for (let o = 0; o < 3; o++) {
        ctx.save();
        ctx.translate(cx, cy);
        ctx.rotate([-0.46, 0.72, 1.38][o] + cam.pointerX * 0.14);
        const rx = baseRadius * (isOrb ? 1.16 : 1.24);
        const ry = baseRadius * (0.34 + o * 0.12);
        ctx.lineWidth = 0.9;
        ctx.strokeStyle = o === 1 ? "rgba(255, 154, 98, 0.2)" : "rgba(199, 223, 78, 0.18)";
        ctx.globalAlpha = isOrb ? 0.55 : 0.35;
        ctx.beginPath();
        ctx.ellipse(0, 0, rx, ry, 0, 0, Math.PI * 2);
        ctx.stroke();

        const angle = t * (0.75 + o * 0.22) + o * 2.1;
        for (let trail = 0; trail < 12; trail++) {
          const theta = angle - trail * 0.032;
          ctx.globalAlpha = trail === 0 ? 0.95 : (1 - trail / 12) * 0.42;
          ctx.fillStyle = o === 1 ? "#FF9A62" : "#C7DF4E";
          ctx.beginPath();
          ctx.arc(rx * Math.cos(theta), ry * Math.sin(theta), trail === 0 ? 3.2 : 1.4, 0, Math.PI * 2);
          ctx.fill();
        }
        ctx.restore();
      }
      ctx.restore();

      // 4. Studio Mode: Real interactive vault neurons + live synaptic links + travelling electrons!
      if (!isOrb && placedNodes.length > 0) {
        const proj = placedNodes.map((pn) => {
          const drift = Math.sin(t * 1.4 + pn.phase) * 0.015;
          const p = project(
            pn.x + drift,
            pn.y + Math.cos(t * 1.2 + pn.phase) * 0.015,
            pn.z,
            sinY,
            cosY,
            sinX,
            cosX,
            baseRadius,
            cx,
            cy,
          );
          const r = Math.min(11, 4.8 + Math.sqrt(pn.node.degree + 1) * 1.35) * p.persp;
          return { node: pn.node, sx: p.sx, sy: p.sy, sz: p.sz, r };
        });

        const focusId = selectedRef.current;
        const focusNeighbors = focusId ? adjacency.get(focusId) ?? new Set<string>() : null;
        const hiSet = highlightRef.current;
        const hasSearchHi = hiSet.size > 0;

        // Draw synaptic filaments
        ctx.save();
        for (const l of resolvedLinks) {
          const pa = proj[l.a];
          const pb = proj[l.b];
          const involvesFocus =
            (focusId && (pa.node.id === focusId || pb.node.id === focusId)) ||
            (hasSearchHi && (hiSet.has(pa.node.id) || hiSet.has(pb.node.id)));
          const dimmed = (focusId || hasSearchHi) && !involvesFocus;

          ctx.beginPath();
          const mx = (pa.sx + pb.sx) * 0.5 + (cy - (pa.sy + pb.sy) * 0.5) * 0.08;
          const my = (pa.sy + pb.sy) * 0.5 + ((pa.sx + pb.sx) * 0.5 - cx) * 0.06;
          ctx.moveTo(pa.sx, pa.sy);
          ctx.quadraticCurveTo(mx, my, pb.sx, pb.sy);

          if (l.kind === "causal" || l.kind === "wikilink") {
            ctx.strokeStyle = involvesFocus ? "rgba(199, 223, 78, 0.85)" : "rgba(199, 223, 78, 0.26)";
          } else if (l.kind === "entity") {
            ctx.strokeStyle = involvesFocus ? "rgba(123, 181, 194, 0.85)" : "rgba(123, 181, 194, 0.22)";
          } else if (l.kind === "temporal") {
            ctx.strokeStyle = involvesFocus ? "rgba(255, 154, 98, 0.78)" : "rgba(255, 154, 98, 0.16)";
          } else {
            ctx.strokeStyle = involvesFocus ? "rgba(233, 238, 234, 0.72)" : "rgba(233, 238, 234, 0.15)";
          }
          ctx.globalAlpha = dimmed ? 0.12 : 1;
          ctx.lineWidth = involvesFocus ? 1.8 : 0.95;
          ctx.stroke();
        }

        // Draw travelling synaptic electrons
        ctx.globalCompositeOperation = "lighter";
        for (const el of electrons) {
          if (el.linkIdx < 0 || el.linkIdx >= resolvedLinks.length) continue;
          const l = resolvedLinks[el.linkIdx];
          const pa = proj[l.a];
          const pb = proj[l.b];
          if (!reduced) {
            el.t = (el.t + el.speed * (1 + energy * 1.4) * step) % 1;
          }
          const u = el.t;
          const mx = (pa.sx + pb.sx) * 0.5 + (cy - (pa.sy + pb.sy) * 0.5) * 0.08;
          const my = (pa.sy + pb.sy) * 0.5 + ((pa.sx + pb.sx) * 0.5 - cx) * 0.06;
          const ex = (1 - u) * (1 - u) * pa.sx + 2 * (1 - u) * u * mx + u * u * pb.sx;
          const ey = (1 - u) * (1 - u) * pa.sy + 2 * (1 - u) * u * my + u * u * pb.sy;
          ctx.fillStyle = el.color;
          ctx.globalAlpha = 0.92;
          ctx.beginPath();
          ctx.arc(ex, ey, 2.3, 0, Math.PI * 2);
          ctx.fill();
        }
        ctx.restore();

        // Sort back-to-front by z-depth for realistic 3D overlap
        const sorted = proj.slice().sort((a, b) => a.sz - b.sz);
        projectedRef.current = sorted;

        // 4a. Draw neuron spheres back-to-front
        for (const item of sorted) {
          const isSelected = item.node.id === focusId;
          const isHi = hiSet.has(item.node.id);
          const isNeighbor = focusNeighbors?.has(item.node.id) ?? false;
          const dimmed = (focusId && !isSelected && !isNeighbor) || (hasSearchHi && !isHi);
          const color = KIND_COLOR[item.node.kind] ?? "#E9EEEA";

          ctx.save();
          ctx.globalAlpha = dimmed ? 0.22 : Math.min(1, 0.58 + (item.sz + 1) * 0.28);

          // Glow halo for focused / highlighted / high-degree neurons
          if (isSelected || isHi || item.node.degree >= 3) {
            const glowR = item.r + (isSelected || isHi ? 11 : 5);
            const grad = ctx.createRadialGradient(item.sx, item.sy, item.r * 0.3, item.sx, item.sy, glowR);
            grad.addColorStop(0, isHi || isSelected ? "rgba(199, 223, 78, 0.55)" : `${color}44`);
            grad.addColorStop(1, "rgba(0,0,0,0)");
            ctx.fillStyle = grad;
            ctx.beginPath();
            ctx.arc(item.sx, item.sy, glowR, 0, Math.PI * 2);
            ctx.fill();
          }

          ctx.beginPath();
          ctx.arc(item.sx, item.sy, item.r, 0, Math.PI * 2);
          ctx.fillStyle = color;
          ctx.fill();
          ctx.lineWidth = isSelected || isHi ? 2 : 1;
          ctx.strokeStyle = isSelected || isHi ? "#C7DF4E" : "#0b1216";
          ctx.stroke();
          ctx.restore();
        }

        // 4b. Priority-ordered non-overlapping floating labels (AABB collision rejection)
        const hoveredId = hoveredRef.current?.id ?? null;
        const labelCandidates = sorted
          .filter((item) => {
            const isSelected = item.node.id === focusId;
            const isHovered = item.node.id === hoveredId;
            const isHi = hiSet.has(item.node.id);
            const isNeighbor = focusNeighbors?.has(item.node.id) ?? false;
            return isSelected || isHovered || isHi || isNeighbor || (item.sz > 0.04 && item.node.degree >= 1);
          })
          .sort((a, b) => {
            const score = (it: typeof a) =>
              (it.node.id === focusId ? 1000 : 0) +
              (it.node.id === hoveredId ? 900 : 0) +
              (hiSet.has(it.node.id) ? 500 : 0) +
              (focusNeighbors?.has(it.node.id) ? 200 : 0) +
              it.node.degree * 12 +
              it.sz * 20;
            return score(b) - score(a);
          });

        const placedBoxes: Array<{ x1: number; y1: number; x2: number; y2: number }> = [];
        const maxLabels = hasSearchHi ? 10 : 8;
        let drawnLabels = 0;

        for (const item of labelCandidates) {
          const isSelected = item.node.id === focusId;
          const isHovered = item.node.id === hoveredId;
          const isHi = hiSet.has(item.node.id);
          const mustShow = isSelected || isHovered;
          if (!mustShow && drawnLabels >= maxLabels) break;

          const label =
            item.node.label.length > 22
              ? `${item.node.label.slice(0, 20).trimEnd()}…`
              : item.node.label;
          ctx.font = `${isSelected || isHovered || isHi ? "600 11.5px" : "500 10.5px"} Inter, system-ui, sans-serif`;
          const tw = ctx.measureText(label).width;
          const bx1 = item.sx - tw / 2 - 6;
          const by1 = item.sy + item.r + 3;
          const bx2 = item.sx + tw / 2 + 6;
          const by2 = by1 + 16;

          const collides = placedBoxes.some(
            (b) => !(bx2 + 6 < b.x1 || bx1 - 6 > b.x2 || by2 + 4 < b.y1 || by1 - 4 > b.y2),
          );
          if (collides && !mustShow) continue;

          placedBoxes.push({ x1: bx1, y1: by1, x2: bx2, y2: by2 });
          drawnLabels += 1;

          ctx.save();
          ctx.globalAlpha = mustShow || isHi ? 1 : 0.92;
          ctx.fillStyle = mustShow || isHi ? "rgba(11, 18, 22, 0.94)" : "rgba(11, 18, 22, 0.78)";
          ctx.fillRect(bx1, by1, bx2 - bx1, by2 - by1);
          if (mustShow || isHi) {
            ctx.strokeStyle = "rgba(199, 223, 78, 0.35)";
            ctx.lineWidth = 0.75;
            ctx.strokeRect(bx1, by1, bx2 - bx1, by2 - by1);
          }
          ctx.fillStyle = mustShow || isHi ? "#C7DF4E" : "#edf2ef";
          ctx.textAlign = "center";
          ctx.fillText(label, item.sx, by1 + 12);
          ctx.restore();
        }
      }
    };

    const onVisibility = () => {
      cancelAnimationFrame(raf);
      prevTs = 0;
      if (!document.hidden) draw(0);
    };

    resize();
    // Resizing clears the canvas. A still picture has no next frame, so draw it again.
    const onResize = () => {
      resize();
      if (reduced) draw(0);
    };
    const ro = typeof ResizeObserver !== "undefined" ? new ResizeObserver(onResize) : null;
    ro?.observe(canvas);
    document.addEventListener("visibilitychange", onVisibility);
    draw(0);

    return () => {
      cancelAnimationFrame(raf);
      ro?.disconnect();
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [variant, nodes, links, motionMode]);

  const hitTest = (clientX: number, clientY: number): NeuralNode | null => {
    const canvas = canvasRef.current;
    if (!canvas || variant === "orb") return null;
    const rect = canvas.getBoundingClientRect();
    const mx = clientX - rect.left;
    const my = clientY - rect.top;
    const list = projectedRef.current;
    for (let i = list.length - 1; i >= 0; i--) {
      const p = list[i];
      if (Math.hypot(mx - p.sx, my - p.sy) <= Math.max(14, p.r + 6)) {
        return p.node;
      }
    }
    return null;
  };

  return (
    <div style={{ position: "relative", width: "100%", height: "100%" }}>
      <canvas
        role="img"
        aria-label="3D map of your items. The Grid view lists them."
        ref={canvasRef}
        style={{
          width: "100%",
          height: "100%",
          display: "block",
          cursor: variant === "orb" ? "pointer" : hovered ? "pointer" : "grab",
        }}
        onPointerDown={(e) => {
          if (variant === "orb") return;
          dragRef.current = { down: true, lastX: e.clientX, lastY: e.clientY, moved: false };
        }}
        onPointerMove={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          cameraRef.current.pointerX = ((e.clientX - rect.left) / Math.max(1, rect.width) - 0.5) * 2;
          cameraRef.current.pointerY = ((e.clientY - rect.top) / Math.max(1, rect.height) - 0.5) * 2;
          if (variant === "studio" && dragRef.current.down) {
            const dx = e.clientX - dragRef.current.lastX;
            const dy = e.clientY - dragRef.current.lastY;
            if (Math.abs(dx) > 2 || Math.abs(dy) > 2) dragRef.current.moved = true;
            cameraRef.current.rotY += dx * 0.0075;
            cameraRef.current.rotX = Math.max(-1.1, Math.min(1.1, cameraRef.current.rotX + dy * 0.006));
            dragRef.current.lastX = e.clientX;
            dragRef.current.lastY = e.clientY;
            return;
          }
          if (variant === "studio") {
            setHovered(hitTest(e.clientX, e.clientY));
          }
        }}
        onPointerUp={(e) => {
          if (variant === "orb") return;
          const wasMoved = dragRef.current.moved;
          dragRef.current.down = false;
          if (!wasMoved) {
            const hit = hitTest(e.clientX, e.clientY);
            if (hit) onSelectNode?.(hit);
          }
        }}
        onPointerLeave={() => {
          dragRef.current.down = false;
          cameraRef.current.pointerX = 0;
          cameraRef.current.pointerY = 0;
          setHovered(null);
        }}
        onWheel={(e) => {
          if (variant !== "studio") return;
          cameraRef.current.zoom = Math.max(
            0.65,
            Math.min(1.9, cameraRef.current.zoom + (e.deltaY < 0 ? 0.08 : -0.08)),
          );
        }}
      />

      {variant === "studio" && hovered ? (
        <div
          style={{
            position: "absolute",
            top: 14,
            left: 16,
            zIndex: 6,
            maxWidth: 300,
            padding: "9px 12px",
            borderRadius: 11,
            background: "rgba(11, 18, 22, 0.92)",
            border: "1px solid rgba(199, 223, 78, 0.38)",
            boxShadow: "0 12px 32px rgba(0, 0, 0, 0.45)",
            pointerEvents: "none",
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 6, marginBottom: 3 }}>
            <span
              style={{
                width: 7,
                height: 7,
                borderRadius: 99,
                background: KIND_COLOR[hovered.kind] ?? "#E9EEEA",
              }}
            />
            <strong style={{ fontSize: 12.5, color: "#ffffff" }}>{hovered.label}</strong>
          </div>
          <div style={{ fontSize: 11, color: "#C7DF4E", fontFamily: "var(--font-mono)", marginBottom: 4 }}>
            {plain(hovered.factType ?? hovered.kind)} · {count(hovered.degree, "link")}
          </div>
          <div style={{ fontSize: 11.5, color: "#b6c7cc", lineHeight: 1.4 }}>{hovered.subtitle}</div>
        </div>
      ) : null}
    </div>
  );
}
