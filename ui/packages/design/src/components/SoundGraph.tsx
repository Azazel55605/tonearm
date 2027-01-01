/** The music universe: tracks placed by how they sound, joined to the ones closest to them. */
import { useMemo, type CSSProperties } from "react";
import type { MusicUniverse } from "../types/exploration";
import { cx } from "../util";
import { Artwork } from "./Artwork";

type Node = MusicUniverse["nodes"][number];
export interface PlacedNode {
  node: Node;
  /** 0–100, from the left and the top. */
  x: number;
  y: number;
  /** 0 far, 1 near. */
  depth: number;
}

/**
 * Fills the frame with the points there are, then nudges apart the ones on top of each
 * other. Neighbours stay neighbours; the same points always land in the same places.
 */
export function placeNodes(nodes: readonly Node[], gap = 5.5): PlacedNode[] {
  const range = (pick: (n: Node) => number) => {
    const values = nodes.map(pick);
    const low = Math.min(...values);
    const size = Math.max(...values) - low;
    return (n: Node) => (size > 0.001 ? (pick(n) - low) / size : 0.5);
  };
  const x = range((n) => n.x);
  const y = range((n) => n.y);
  const z = range((n) => n.z);
  const placed = nodes.map((node) => ({
    node,
    x: 6 + x(node) * 88,
    y: 92 - y(node) * 84,
    depth: z(node),
  }));
  for (let round = 0; round < 40; round++)
    for (let i = 0; i < placed.length; i++)
      for (let k = i + 1; k < placed.length; k++) {
        const a = placed[i];
        const b = placed[k];
        if (!a || !b) continue;
        let dx = b.x - a.x;
        // The frame is wider than tall, so the same share is a shorter way down.
        const dy = (b.y - a.y) * 0.6;
        const d = Math.hypot(dx, dy);
        if (d >= gap) continue;
        if (d < 0.01) dx = 0.01;
        const push = (gap - d) / 2 / Math.max(d, 0.01);
        a.x = Math.min(97, Math.max(3, a.x - dx * push * 0.5));
        b.x = Math.min(97, Math.max(3, b.x + dx * push * 0.5));
        a.y = Math.min(95, Math.max(5, a.y - dy * push * 0.5));
        b.y = Math.min(95, Math.max(5, b.y + dy * push * 0.5));
      }
  return placed;
}

/** The tracks joined to one, closest first. */
export function neighboursOf({ nodes, edges }: MusicUniverse, id: number): Node[] {
  return edges
    .filter((e) => e.from === id || e.to === id)
    .sort((a, b) => a.distance - b.distance)
    .flatMap((e) => nodes.find((n) => n.trackId === (e.from === id ? e.to : e.from)) ?? []);
}

export interface SoundGraphProps {
  universe: MusicUniverse;
  selected: number | null;
  onSelect?: ((trackId: number) => void) | undefined;
  art: (artworkId: number | null) => string | undefined;
  className?: string;
}

/** Points stay out of the tab order: the list beside the graph has every track. */
export function SoundGraph({ universe, selected, onSelect, art, className }: SoundGraphProps) {
  const placed = useMemo(() => placeNodes(universe.nodes), [universe]);
  const at = useMemo(() => new Map(placed.map((p) => [p.node.trackId, p])), [placed]);
  const longest = Math.max(1, ...universe.edges.map((e) => e.distance));
  const near = new Set(
    selected === null ? [] : neighboursOf(universe, selected).map((n) => n.trackId),
  );
  const chosen = selected !== null && at.has(selected);
  return (
    <div className={cx("ta-universe", className)} data-chosen={chosen || undefined}>
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
        {universe.edges.map((e) => {
          const a = at.get(e.from);
          const b = at.get(e.to);
          if (!a || !b) return null;
          const on = chosen && (e.from === selected || e.to === selected);
          return (
            <line
              key={`${e.from}:${e.to}`}
              x1={a.x}
              y1={a.y}
              x2={b.x}
              y2={b.y}
              data-on={on || undefined}
              style={{ "--near": (1 - e.distance / longest).toFixed(2) } as CSSProperties}
            />
          );
        })}
      </svg>
      <div aria-hidden="true">
        {placed.map(({ node, x, y, depth }) => (
          <button
            key={node.trackId}
            type="button"
            tabIndex={-1}
            className="ta-universe__node"
            title={`${node.title}, ${node.artist}`}
            data-on={node.trackId === selected || undefined}
            data-near={near.has(node.trackId) || undefined}
            style={{ left: `${x}%`, top: `${y}%`, "--depth": depth.toFixed(2) } as CSSProperties}
            onClick={() => onSelect?.(node.trackId)}
          >
            <Artwork src={art(node.artworkId)} seed={`${node.artist} — ${node.title}`} alt="" />
          </button>
        ))}
      </div>
      <p className="ta-universe__axes ta-tertiary" aria-hidden="true">
        <span>Bright</span>
        <span>Calm</span>
        <span>Energetic</span>
        <span>Bass-heavy</span>
      </p>
    </div>
  );
}
