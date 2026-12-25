import { useEffect, useRef, useState } from "react";
import type { BrainMotionMode } from "../places";

export interface NeuralNode {
  id: string;
  sourceId: string;
  kind:
    | "note"
    | "meeting"
    | "task"
    | "skill"
    | "orb"
    | "email"
    | "calendar"
    | "observation"
    | "mental_model"
    | string;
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

export type NodeGlyphGroup = "note" | "context" | "work";

export function nodeGlyphGroup(kind: string): NodeGlyphGroup {
  if (kind === "note") return "note";
  if (kind === "task" || kind === "meeting" || kind === "orb" || kind === "skill") return "work";
  return "context";
}

function hashSeed(s: string): number {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return Math.abs(h);
}

/** Deterministic PRNG (Mulberry32) so the monochrome point-cloud cortex is crisp and stable. */
function mulberry32(seed: number) {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/**
 * Sculpts a realistic bilateral cerebral hemisphere point with organic sulci/gyri relief
 * and a clear central longitudinal fissure matching the 0.2.0 monochrome Cortex design.
 */
function sculptHemispherePoint(
  u: number,
  v: number,
  hemi: number,
  shellJitter: number,
): [number, number, number, number] {
  const phi = Math.acos(2 * v - 1);
  const theta = u * Math.PI * 2;
  const sinPhi = Math.sin(phi);
  let sx = sinPhi * Math.cos(theta);
  let sy = Math.cos(phi);
  let sz = sinPhi * Math.sin(theta);

  // Flatten the medial inner face where the two hemispheres meet along the fissure
  const medial = sx * hemi < 0;
  if (medial) {
    sx *= 0.56;
  } else {
    sx *= 0.98;
  }

  // Organic cortical gyri/sulci folding relief
  const fold1 = Math.sin(sy * 11.5 + sz * 7.2 + sx * 5.0);
  const fold2 = Math.cos(sz * 13.0 - sy * 6.5 + hemi * 1.3);
  const ridge = (fold1 * 0.6 + fold2 * 0.4) * 0.5 + 0.5;
  const bump = 1 + (ridge - 0.5) * 0.09 + shellJitter * 0.065;

  // Plump parietal/occipital silhouette matching 0.2.0 Cortex Brain proportions
  const lowerTaper = sy > 0.22 ? 1 - (sy - 0.22) * 0.14 : 1;
  const x = sx * 0.63 * bump * lowerTaper + hemi * 0.34;
  const y = sy * 0.88 * bump - 0.12 + 0.04 * Math.sin(sz * 2.1);
  const z = sz * 0.86 * bump;
  return [x, y, z, ridge];
}

/**
 * Sculpts points along the delicate tapering brainstem funnel beneath the bilateral hemispheres.
 */
function sculptBrainstemPoint(t: number, angle: number, jitter: number): [number, number, number, number] {
  // t in [0..1] goes from beneath corpus callosum downward
  const y = 0.54 + t * 0.78;
  // Wide flare at top merging into hemispheres, tapering gracefully into a slender neural column
  const flare = Math.pow(1 - t, 1.85) * 0.36 + 0.065;
  const r = flare * (0.72 + jitter * 0.45);
  const x = Math.cos(angle) * r;
  const z = Math.sin(angle) * r * 0.75;
  const density = 0.35 + (1 - t) * 0.55;
  return [x, y, z, density];
}

export interface NeuralBrainCanvasProps {
  variant: "orb" | "studio";
  nodes?: NeuralNode[];
  links?: NeuralLink[];
  highlightIds?: string[];
  selectedId?: string | null;
  active?: boolean;
  motionMode?: BrainMotionMode;
  paused?: boolean;
  zoom?: number;
  resetCounter?: number;
  centerCounter?: number;
  onZoomChange?: (zoom: number) => void;
  onSelectNode?: (node: NeuralNode) => void;
  onDropFiles?: (files: FileList) => void;
}

interface ProjectedNeuron {
  node: NeuralNode;
  sx: number;
  sy: number;
  sz: number;
  r: number;
}

function drawRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.lineTo(x + w - r, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + r);
  ctx.lineTo(x + w, y + h - r);
  ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
  ctx.lineTo(x + r, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - r);
  ctx.lineTo(x, y + r);
  ctx.quadraticCurveTo(x, y, x + r, y);
  ctx.closePath();
}

export function NeuralBrainCanvas({
  variant,
  nodes = [],
  links = [],
  highlightIds = [],
  selectedId = null,
  active = false,
  motionMode = "balanced",
  paused = false,
  zoom = 1,
  resetCounter = 0,
  centerCounter = 0,
  onZoomChange,
  onSelectNode,
  onDropFiles,
}: NeuralBrainCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [hovered, setHovered] = useState<NeuralNode | null>(null);
  const [draggingOver, setDraggingOver] = useState(false);
  const projectedRef = useRef<ProjectedNeuron[]>([]);
  const dragRef = useRef<{
    down: boolean;
    panning: boolean;
    lastX: number;
    lastY: number;
    moved: boolean;
  }>({
    down: false,
    panning: false,
    lastX: 0,
    lastY: 0,
    moved: false,
  });
  const cameraRef = useRef({
    rotY: 0.12,
    rotX: 0.08,
    panX: 0,
    panY: 0,
    zoom,
    pointerX: 0,
    pointerY: 0,
  });

  const requestDrawRef = useRef<(() => void) | null>(null);

  // Sync external zoom controls cleanly
  useEffect(() => {
    cameraRef.current.zoom = zoom;
    requestDrawRef.current?.();
  }, [zoom]);

  useEffect(() => {
    if (resetCounter > 0) {
      cameraRef.current.rotY = 0.12;
      cameraRef.current.rotX = 0.08;
      cameraRef.current.panX = 0;
      cameraRef.current.panY = 0;
      cameraRef.current.zoom = 1;
      onZoomChange?.(1);
      requestDrawRef.current?.();
    }
  }, [resetCounter, onZoomChange]);

  useEffect(() => {
    if (centerCounter > 0) {
      cameraRef.current.panX = 0;
      cameraRef.current.panY = 0;
      requestDrawRef.current?.();
    }
  }, [centerCounter]);

  const activeRef = useRef(active);
  activeRef.current = active;
  const pausedRef = useRef(paused);
  pausedRef.current = paused;
  useEffect(() => {
    requestDrawRef.current?.();
  }, [paused, selectedId, hovered]);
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

    // Rich monochrome stipple point cloud matching the 0.2.0 Cortex screenshot
    const rand = mulberry32(42079);
    const hemiCount = isOrb
      ? motionMode === "high"
        ? 3800
        : 2800
      : motionMode === "high"
        ? 9200
        : 7400;
    const stemCount = isOrb ? 480 : 1350;

    interface CloudPt {
      x: number;
      y: number;
      z: number;
      brightness: number;
      size: number;
      phase: number;
    }

    const cloudPts: CloudPt[] = [];
    for (let i = 0; i < hemiCount; i++) {
      const hemi = i % 2 === 0 ? -1 : 1;
      // Golden-ratio Fibonacci sphere + subtle cortical jitter for organic stipple feel
      const u = ((i * 0.61803398875 + (rand() - 0.5) * 0.03) % 1 + 1) % 1;
      const v = Math.min(0.992, Math.max(0.008, (i + 0.5) / hemiCount + (rand() - 0.5) * 0.025));
      const jitter = (rand() - 0.5) * 1.4;
      const [x, y, z, ridge] = sculptHemispherePoint(u, v, hemi, jitter);
      // Interior vs surface density modulation
      const depthFactor = rand() < 0.16 ? 0.68 + rand() * 0.28 : 0.94 + rand() * 0.08;
      cloudPts.push({
        x: x * depthFactor,
        y: y * depthFactor,
        z: z * depthFactor,
        brightness: 0.22 + ridge * 0.72 + (rand() > 0.92 ? 0.24 : 0),
        size: rand() > 0.86 ? 1.55 : rand() > 0.45 ? 1.05 : 0.75,
        phase: rand() * Math.PI * 2,
      });
    }
    for (let i = 0; i < stemCount; i++) {
      const t = Math.pow(rand(), 0.9);
      const angle = rand() * Math.PI * 2;
      const [x, y, z, density] = sculptBrainstemPoint(t, angle, rand());
      cloudPts.push({
        x,
        y,
        z,
        brightness: density * (0.45 + rand() * 0.45),
        size: rand() > 0.78 ? 1.15 : 0.75,
        phase: rand() * Math.PI * 2,
      });
    }

    // Subtle internal gossamer cortical fiber curves
    const fiberCurves: [number, number, number][][] = [];
    const fiberCount = isOrb ? 10 : 16;
    for (let f = 0; f < fiberCount; f++) {
      const hemi = f % 2 === 0 ? -1 : 1;
      const pts: [number, number, number][] = [];
      const baseV = 0.2 + (f / fiberCount) * 0.6;
      for (let s = 0; s <= 18; s++) {
        const u = (s / 18) * 0.6 + f * 0.19;
        const [bx, by, bz] = sculptHemispherePoint(
          u % 1,
          Math.min(0.92, Math.max(0.08, baseV + Math.sin(s * 0.55 + f) * 0.06)),
          hemi,
          0,
        );
        pts.push([bx * 0.88, by * 0.88, bz * 0.88]);
      }
      fiberCurves.push(pts);
    }

    // Place real vault nodes evenly across left & right hemispheres with clear breathing room
    const placedNodes = nodes.map((n, idx) => {
      const h = hashSeed(n.id);
      const grp = nodeGlyphGroup(n.kind);
      // Spread Notes across both hemispheres, Work slightly right, Context slightly left
      const hemi =
        grp === "work"
          ? 1
          : grp === "context"
            ? -1
            : idx % 2 === 0
              ? 1
              : -1;
      const u = (((idx * 0.381966 + (h % 193) / 193) % 1) + 1) % 1;
      const v = 0.22 + ((idx * 0.29 + (Math.floor(h / 193) % 500) / 1000) % 0.56);
      const [bx, by, bz] = sculptHemispherePoint(u, v, hemi, 0);
      const depthScale = 0.82 + ((h % 14) / 100);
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

    const adjacency = new Map<string, Set<string>>();
    for (const l of links) {
      if (!adjacency.has(l.from)) adjacency.set(l.from, new Set());
      if (!adjacency.has(l.to)) adjacency.set(l.to, new Set());
      adjacency.get(l.from)!.add(l.to);
      adjacency.get(l.to)!.add(l.from);
    }

    let raf = 0;
    let lastTs = 0;
    let simTime = 0;
    let width = 320;
    let height = 320;

    const resize = () => {
      const rect = canvas.getBoundingClientRect();
      width = Math.max(180, rect.width || (isOrb ? 210 : 760));
      height = Math.max(180, rect.height || (isOrb ? 210 : 540));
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
      const persp = 3.25 / (3.25 - fz * 0.78);
      return {
        sx: cx + rx * radius * persp,
        sy: cy + ry * radius * persp,
        sz: fz,
        persp,
      };
    };

    const drawFrame = (ts: number) => {
      if (!reduced && !pausedRef.current && !document.hidden) {
        raf = requestAnimationFrame(drawFrame);
      } else {
        raf = 0;
      }

      // Clock-timed delta (seconds) so 60Hz and 120Hz displays rotate identically (DESIGN.md / J03)
      const dt = lastTs > 0 ? Math.min(0.05, Math.max(0, (ts - lastTs) / 1000)) : 0;
      lastTs = ts;

      const cam = cameraRef.current;
      const isMoving = !reduced && !pausedRef.current;
      if (isMoving) {
        simTime += dt;
        if (!dragRef.current.down) {
          cam.rotY += (isOrb ? 0.24 : 0.11) * dt;
        }
      }

      // Pure pitch-black #000000 backdrop
      ctx.fillStyle = "#000000";
      ctx.fillRect(0, 0, width, height);

      const cx = width * 0.5 + cam.panX;
      const cy = height * (isOrb ? 0.48 : 0.45) + cam.panY;
      const baseRadius = Math.min(width, height) * (isOrb ? 0.36 : 0.31) * cam.zoom;

      // Subtle monochrome radial ambient depth glow behind the cortex
      const halo = ctx.createRadialGradient(cx, cy, baseRadius * 0.05, cx, cy, baseRadius * 1.35);
      halo.addColorStop(0, "rgba(255, 255, 255, 0.055)");
      halo.addColorStop(0.55, "rgba(255, 255, 255, 0.018)");
      halo.addColorStop(1, "rgba(0, 0, 0, 0)");
      ctx.fillStyle = halo;
      ctx.fillRect(0, 0, width, height);

      const rotY = cam.rotY + cam.pointerX * 0.14;
      const rotX = cam.rotX + cam.pointerY * 0.12;
      const sinY = Math.sin(rotY);
      const cosY = Math.cos(rotY);
      const sinX = Math.sin(rotX);
      const cosX = Math.cos(rotX);

      // 1. Subtle monochrome interior cortical fiber curves
      ctx.save();
      ctx.lineWidth = 0.7;
      for (let f = 0; f < fiberCurves.length; f++) {
        const band = fiberCurves[f];
        ctx.beginPath();
        for (let i = 0; i < band.length; i++) {
          const [bx, by, bz] = band[i];
          const p = project(bx, by, bz, sinY, cosY, sinX, cosX, baseRadius, cx, cy);
          if (i === 0) ctx.moveTo(p.sx, p.sy);
          else ctx.lineTo(p.sx, p.sy);
        }
        ctx.strokeStyle = "rgba(255, 255, 255, 0.045)";
        ctx.stroke();
      }
      ctx.restore();

      // 2. Monochrome bilateral 3D stipple point cloud + brainstem
      const breath = reduced ? 1 : 1 + 0.008 * Math.sin(simTime * 1.4);
      const isLitMode = activeRef.current || highlightRef.current.size > 0;
      for (let i = 0; i < cloudPts.length; i++) {
        const pt = cloudPts[i];
        const p = project(
          pt.x * breath,
          pt.y * breath,
          pt.z * breath,
          sinY,
          cosY,
          sinX,
          cosX,
          baseRadius,
          cx,
          cy,
        );
        // Depth-attenuated luminance + crisp Fresnel-like cortical rim glow
        const depthFade = Math.max(0.1, Math.min(1, (p.sz + 1.12) * 0.55));
        const rimBoost = 1 + Math.max(0, 1 - Math.abs(p.sz) * 1.45) * 0.42;
        const shimmer = reduced ? 1 : 0.9 + 0.1 * Math.sin(simTime * 1.8 + pt.phase);
        const alpha = Math.min(
          0.98,
          pt.brightness * depthFade * rimBoost * shimmer * (isOrb ? 0.96 : isLitMode ? 0.52 : 0.88),
        );
        const lum = Math.round(190 + depthFade * 65);
        ctx.fillStyle = `rgba(${lum},${lum},${lum},${alpha.toFixed(3)})`;
        const s = pt.size * (0.76 + depthFade * 0.44);
        ctx.fillRect(p.sx, p.sy, s, s);
      }

      // 3. Interactive vault items, luminous curved arcs, and clean pill labels
      if (!isOrb && placedNodes.length > 0) {
        const proj = placedNodes.map((pn) => {
          const p = project(pn.x, pn.y, pn.z, sinY, cosY, sinX, cosX, baseRadius, cx, cy);
          return { ...pn, ...p };
        });

        const activeId = hoveredRef.current?.id ?? selectedRef.current;
        const focusNeighbors = activeId ? adjacency.get(activeId) ?? new Set<string>() : null;
        const hiSet = highlightRef.current;

        // Draw curved Bézier synapse arcs
        ctx.save();
        for (const l of resolvedLinks) {
          const pa = proj[l.a];
          const pb = proj[l.b];
          const touchesFocus =
            activeId !== null && (pa.node.id === activeId || pb.node.id === activeId);
          const touchesHi =
            hiSet.size > 0 && (hiSet.has(pa.node.id) || hiSet.has(pb.node.id));

          // Quadratic arc bowed gracefully outward from the brain center
          const mx = (pa.sx + pb.sx) * 0.5;
          const my = (pa.sy + pb.sy) * 0.5;
          const dx = mx - cx;
          const dy = my - cy;
          const dist = Math.hypot(dx, dy) || 1;
          const lift = touchesFocus ? 42 : 24;
          const ctrlX = mx + (dx / dist) * lift;
          const ctrlY = my + (dy / dist) * lift - (touchesFocus ? 18 : 6);

          const isDirect = l.kind === "wikilink" || l.kind === "markdown" || l.kind === "entity";
          ctx.beginPath();
          ctx.moveTo(pa.sx, pa.sy);
          ctx.quadraticCurveTo(ctrlX, ctrlY, pb.sx, pb.sy);

          if (touchesFocus || touchesHi) {
            ctx.setLineDash(isDirect ? [] : [4, 4]);
            ctx.lineWidth = touchesFocus ? 1.45 : 1.1;
            ctx.strokeStyle = isDirect
              ? "rgba(255, 255, 255, 0.88)"
              : "rgba(225, 225, 225, 0.56)";
            ctx.stroke();
          } else {
            ctx.setLineDash([]);
            ctx.lineWidth = 0.65;
            ctx.strokeStyle = "rgba(255, 255, 255, 0.08)";
            ctx.stroke();
          }
        }
        ctx.setLineDash([]);
        ctx.restore();

        // Sort back-to-front for crisp depth ordering
        const ordered = [...proj].sort((a, b) => a.sz - b.sz);
        const hitList: ProjectedNeuron[] = [];

        for (const item of ordered) {
          const isSelected = selectedRef.current === item.node.id;
          const isHovered = hoveredRef.current?.id === item.node.id;
          const isHi = hiSet.has(item.node.id);
          const isNeighbor = focusNeighbors?.has(item.node.id) ?? false;
          const dimmed =
            (hiSet.size > 0 && !isHi && !isSelected) ||
            (focusNeighbors !== null && !isSelected && !isHovered && !isNeighbor);

          const grp = nodeGlyphGroup(item.node.kind);
          const r =
            (isSelected || isHovered ? 5.2 : isNeighbor || isHi ? 4.1 : 3.2) *
            Math.max(0.75, Math.min(1.25, item.persp * 0.92));

          // Concentric glow halo on selected/hovered/lit node (matches Studio visit in screenshot)
          if (isSelected || isHovered || isHi) {
            ctx.save();
            const g = ctx.createRadialGradient(item.sx, item.sy, 1, item.sx, item.sy, r * 4.4);
            g.addColorStop(0, "rgba(255, 255, 255, 0.42)");
            g.addColorStop(0.5, "rgba(255, 255, 255, 0.14)");
            g.addColorStop(1, "rgba(255, 255, 255, 0)");
            ctx.fillStyle = g;
            ctx.beginPath();
            ctx.arc(item.sx, item.sy, r * 4.4, 0, Math.PI * 2);
            ctx.fill();

            ctx.strokeStyle = "rgba(255, 255, 255, 0.85)";
            ctx.lineWidth = 1.25;
            ctx.beginPath();
            ctx.arc(item.sx, item.sy, r + 4.5, 0, Math.PI * 2);
            ctx.stroke();
            ctx.restore();
          }

          // Draw category glyph: ● Note, ○ Context, ◆ Work
          ctx.save();
          const alpha = dimmed ? 0.28 : isSelected || isHovered || isNeighbor || isHi ? 1 : 0.76;
          if (grp === "note") {
            ctx.fillStyle = `rgba(247, 247, 247, ${alpha})`;
            ctx.beginPath();
            ctx.arc(item.sx, item.sy, r, 0, Math.PI * 2);
            ctx.fill();
          } else if (grp === "context") {
            ctx.fillStyle = "#000000";
            ctx.strokeStyle = `rgba(247, 247, 247, ${alpha})`;
            ctx.lineWidth = 1.5;
            ctx.beginPath();
            ctx.arc(item.sx, item.sy, r + 0.5, 0, Math.PI * 2);
            ctx.fill();
            ctx.stroke();
          } else {
            ctx.fillStyle = `rgba(247, 247, 247, ${alpha})`;
            ctx.beginPath();
            ctx.moveTo(item.sx, item.sy - r * 1.25);
            ctx.lineTo(item.sx + r * 1.25, item.sy);
            ctx.lineTo(item.sx, item.sy + r * 1.25);
            ctx.lineTo(item.sx - r * 1.25, item.sy);
            ctx.closePath();
            ctx.fill();
          }
          ctx.restore();

          hitList.push({ node: item.node, sx: item.sx, sy: item.sy, sz: item.sz, r: r + 10 });
        }

        // Draw crisp rounded pill labels (selected inverted white pill, connected/hub dark pills)
        const labelCandidates = ordered.filter((item) => {
          const isSelected = selectedRef.current === item.node.id;
          const isHovered = hoveredRef.current?.id === item.node.id;
          const isHi = hiSet.has(item.node.id);
          const isNeighbor = focusNeighbors?.has(item.node.id) ?? false;
          if (isSelected || isHovered || isHi || isNeighbor) return true;
          // When nothing is focused, label top connected hubs cleanly
          if (!activeId && hiSet.size === 0) {
            return item.node.degree >= 1;
          }
          return false;
        });

        // Priority: selected -> hovered -> search lit -> connected neighbors -> highest degree
        labelCandidates.sort((a, b) => {
          const score = (x: typeof a) =>
            (selectedRef.current === x.node.id ? 1000 : 0) +
            (hoveredRef.current?.id === x.node.id ? 500 : 0) +
            (hiSet.has(x.node.id) ? 200 : 0) +
            (focusNeighbors?.has(x.node.id) ? 100 : 0) +
            x.node.degree * 5 +
            x.sz * 10;
          return score(b) - score(a);
        });

        const placedBoxes: { x: number; y: number; w: number; h: number }[] = [];
        const maxLabels = activeId ? 9 : 7;
        ctx.save();
        ctx.font = '500 12px -apple-system, BlinkMacSystemFont, "SF Pro Text", "Inter", system-ui, sans-serif';

        for (const item of labelCandidates) {
          if (placedBoxes.length >= maxLabels) break;
          const isSelected = selectedRef.current === item.node.id;
          const text =
            item.node.label.length > 28
              ? `${item.node.label.slice(0, 27)}…`
              : item.node.label;
          const padX = 10;
          const pillH = 24;
          const textW = ctx.measureText(text).width;
          const pillW = textW + padX * 2;

          // Place pill neatly to the outer side of the hemisphere so it doesn't crowd the fissure
          const placeRight = item.sx >= cx;
          let bx = placeRight ? item.sx + 16 : item.sx - 16 - pillW;
          let by = item.sy - pillH / 2;

          // Keep cleanly within canvas frame (avoiding top/bottom HUD controls)
          bx = Math.max(16, Math.min(width - pillW - 16, bx));
          by = Math.max(54, Math.min(height - pillH - 64, by));

          // Simple vertical nudge if overlapping another placed pill
          let collides = false;
          for (let attempt = 0; attempt < 4; attempt++) {
            const hit = placedBoxes.find(
              (b) =>
                bx < b.x + b.w + 6 &&
                bx + pillW + 6 > b.x &&
                by < b.y + b.h + 5 &&
                by + pillH + 5 > b.y,
            );
            if (!hit) {
              collides = false;
              break;
            }
            collides = true;
            by += attempt % 2 === 0 ? pillH + 7 : -(pillH + 7) * 2;
            by = Math.max(54, Math.min(height - pillH - 64, by));
          }
          if (collides && !isSelected) continue;
          placedBoxes.push({ x: bx, y: by, w: pillW, h: pillH });

          // Subtle leader connector from pill to node dot
          ctx.beginPath();
          const anchorX = placeRight ? bx : bx + pillW;
          ctx.moveTo(item.sx, item.sy);
          ctx.lineTo(anchorX, by + pillH / 2);
          ctx.strokeStyle = isSelected ? "rgba(255,255,255,0.65)" : "rgba(255,255,255,0.25)";
          ctx.lineWidth = 0.9;
          ctx.stroke();

          // Pill background + border + text
          drawRoundedRect(ctx, bx, by, pillW, pillH, 7);
          if (isSelected) {
            ctx.fillStyle = "#f7f7f7";
            ctx.fill();
            ctx.fillStyle = "#000000";
          } else {
            ctx.fillStyle = "rgba(16, 16, 16, 0.92)";
            ctx.fill();
            ctx.strokeStyle = "#292929";
            ctx.lineWidth = 1;
            ctx.stroke();
            ctx.fillStyle = "#f7f7f7";
          }
          ctx.textBaseline = "middle";
          ctx.fillText(text, bx + padX, by + pillH / 2 + 0.5);
        }
        ctx.restore();

        projectedRef.current = hitList;
      } else {
        projectedRef.current = [];
      }
    };

    const scheduleDraw = () => {
      if (raf) return;
      lastTs = 0;
      raf = requestAnimationFrame(drawFrame);
    };
    requestDrawRef.current = scheduleDraw;

    resize();
    const ro = new ResizeObserver(resize);
    ro.observe(canvas);
    drawFrame(performance.now());

    const onVisibility = () => {
      if (!document.hidden && !reduced && !pausedRef.current) {
        cancelAnimationFrame(raf);
        raf = 0;
        lastTs = 0;
        raf = requestAnimationFrame(drawFrame);
      }
    };
    document.addEventListener("visibilitychange", onVisibility);

    return () => {
      requestDrawRef.current = null;
      cancelAnimationFrame(raf);
      ro.disconnect();
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [variant, nodes, links, motionMode]);

  const hitTest = (clientX: number, clientY: number): NeuralNode | null => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    const x = clientX - rect.left;
    const y = clientY - rect.top;
    let best: NeuralNode | null = null;
    let bestDist = Infinity;
    for (const p of projectedRef.current) {
      const d = Math.hypot(p.sx - x, p.sy - y);
      if (d <= p.r && d < bestDist) {
        best = p.node;
        bestDist = d;
      }
    }
    return best;
  };

  return (
    <div
      style={{
        position: "relative",
        width: "100%",
        height: "100%",
        outline: draggingOver ? "2px dashed var(--ink)" : "none",
        outlineOffset: -6,
        borderRadius: 12,
      }}
      onDragOver={(e) => {
        if (!onDropFiles) return;
        e.preventDefault();
        setDraggingOver(true);
      }}
      onDragLeave={() => setDraggingOver(false)}
      onDrop={(e) => {
        if (!onDropFiles) return;
        e.preventDefault();
        setDraggingOver(false);
        if (e.dataTransfer.files?.length) {
          onDropFiles(e.dataTransfer.files);
        }
      }}
    >
      <canvas
        ref={canvasRef}
        aria-label={
          variant === "orb"
            ? "Mercury 3D monochrome brain orb"
            : "Mercury 3D monochrome point-cloud cortex"
        }
        style={{
          width: "100%",
          height: "100%",
          display: "block",
          cursor:
            variant === "studio"
              ? hovered
                ? "pointer"
                : dragRef.current.down
                  ? "grabbing"
                  : "grab"
              : "default",
        }}
        onPointerDown={(e) => {
          if (variant !== "studio") return;
          dragRef.current = {
            down: true,
            panning: e.shiftKey,
            lastX: e.clientX,
            lastY: e.clientY,
            moved: false,
          };
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          cameraRef.current.pointerX =
            ((e.clientX - rect.left) / Math.max(1, rect.width) - 0.5) * 2;
          cameraRef.current.pointerY =
            ((e.clientY - rect.top) / Math.max(1, rect.height) - 0.5) * 2;
          if (dragRef.current.down) {
            const dx = e.clientX - dragRef.current.lastX;
            const dy = e.clientY - dragRef.current.lastY;
            if (Math.abs(dx) + Math.abs(dy) > 2) dragRef.current.moved = true;
            if (dragRef.current.panning || e.shiftKey) {
              cameraRef.current.panX += dx;
              cameraRef.current.panY += dy;
            } else {
              cameraRef.current.rotY += dx * 0.0065;
              cameraRef.current.rotX = Math.max(
                -1.15,
                Math.min(1.15, cameraRef.current.rotX + dy * 0.0065),
              );
            }
            dragRef.current.lastX = e.clientX;
            dragRef.current.lastY = e.clientY;
            requestDrawRef.current?.();
            return;
          }
          if (variant === "studio") {
            const hit = hitTest(e.clientX, e.clientY);
            if (hit?.id !== hovered?.id) setHovered(hit);
          }
        }}
        onPointerUp={(e) => {
          if (variant !== "studio") return;
          const wasMoved = dragRef.current.moved;
          dragRef.current.down = false;
          try {
            e.currentTarget.releasePointerCapture(e.pointerId);
          } catch {
            // ignore
          }
          if (!wasMoved) {
            const hit = hitTest(e.clientX, e.clientY);
            if (hit && onSelectNode) onSelectNode(hit);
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
          e.preventDefault();
          const next = Math.max(
            0.55,
            Math.min(2.2, cameraRef.current.zoom - e.deltaY * 0.001),
          );
          cameraRef.current.zoom = next;
          onZoomChange?.(next);
          requestDrawRef.current?.();
        }}
      />
      {draggingOver ? (
        <div
          style={{
            position: "absolute",
            inset: 16,
            display: "grid",
            placeItems: "center",
            background: "rgba(0, 0, 0, 0.72)",
            borderRadius: 10,
            color: "var(--ink)",
            fontWeight: 500,
            pointerEvents: "none",
          }}
        >
          Drop files onto Mercury Brain to save them as notes
        </div>
      ) : null}
    </div>
  );
}
