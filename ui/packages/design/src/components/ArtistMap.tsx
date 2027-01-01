/** A dotted world map with artists on it. Drawn here: no tiles, location or requests. */
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type PointerEvent,
} from "react";
import { Maximize, Minus, Plus } from "lucide-react";
import { cx } from "../util";
import { IconButton } from "./Button";
import { landPoints } from "./land";

export interface MapPin {
  id: number;
  name: string;
  /** The place, e.g. "Vienna". */
  place: string;
  latitude: number;
  longitude: number;
}

/** The middle of the view and its width in degrees. */
export interface MapView {
  longitude: number;
  latitude: number;
  span: number;
}
interface Size {
  w: number;
  h: number;
}
export interface PinCluster {
  x: number;
  y: number;
  pins: MapPin[];
}

const MIN_SPAN = 4;
/** Closer pins than this many pixels share one marker. */
const CLUSTER = 30;
const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), Math.max(lo, hi));

/** Keeps the world in view, or in the middle when all of it fits. */
export function clampView(view: MapView, { w, h }: Size): MapView {
  // Wide enough to see everything, however tall the box is.
  const span = clamp(view.span, MIN_SPAN, Math.max(360, (180 * w) / h));
  const tall = (span * h) / w;
  return {
    span,
    longitude: span >= 360 ? 0 : clamp(view.longitude, span / 2 - 180, 180 - span / 2),
    latitude: tall >= 180 ? 0 : clamp(view.latitude, tall / 2 - 90, 90 - tall / 2),
  };
}

/** The smallest view with every pin in it, but never closer than a region. */
export function fitPins(pins: readonly MapPin[], size: Size): MapView {
  if (!pins.length) return clampView({ longitude: 0, latitude: 20, span: 360 }, size);
  const lons = pins.map((p) => p.longitude);
  const lats = pins.map((p) => p.latitude);
  const [west, east] = [Math.min(...lons), Math.max(...lons)];
  const [south, north] = [Math.min(...lats), Math.max(...lats)];
  const span = Math.max(28, (east - west) * 1.25, ((north - south) * 1.35 * size.w) / size.h);
  return clampView({ longitude: (west + east) / 2, latitude: (south + north) / 2, span }, size);
}

const project = (view: MapView, { w, h }: Size, longitude: number, latitude: number) => {
  const scale = w / view.span;
  return {
    x: w / 2 + (longitude - view.longitude) * scale,
    y: h / 2 - (latitude - view.latitude) * scale,
  };
};

export function clusterPins(pins: readonly MapPin[], view: MapView, size: Size): PinCluster[] {
  const clusters: PinCluster[] = [];
  for (const pin of pins) {
    const { x, y } = project(view, size, pin.longitude, pin.latitude);
    if (x < -CLUSTER || y < -CLUSTER || x > size.w + CLUSTER || y > size.h + CLUSTER) continue;
    const near = clusters.find((c) => Math.hypot(c.x - x, c.y - y) < CLUSTER);
    if (near) near.pins.push(pin);
    else clusters.push({ x, y, pins: [pin] });
  }
  return clusters;
}

const samePlace = (pins: readonly MapPin[]) =>
  pins.every((p) => p.latitude === pins[0]?.latitude && p.longitude === pins[0]?.longitude);

/** Redraws the canvas when the theme changes: its colours are read once per drawing. */
function useTheme() {
  return useSyncExternalStore(
    (notify) => {
      const watch = new MutationObserver(notify);
      watch.observe(document.documentElement, { attributeFilter: ["data-theme", "class"] });
      return () => watch.disconnect();
    },
    () => document.documentElement.getAttribute("data-theme") ?? "",
  );
}

export interface ArtistMapProps {
  pins: readonly MapPin[];
  /** The chosen artists: one, or everyone in one place. */
  selected: readonly number[];
  onSelect?: ((ids: number[]) => void) | undefined;
  /** Follow the selection instead of offering zoom and drag, e.g. on TV. */
  follow?: boolean;
  className?: string;
}

/**
 * Pins near each other share a marker with their number; selecting it zooms in, or
 * chooses everyone when they share one place. The list beside the map is the way in for
 * keyboards and screen readers, so markers stay out of the tab order.
 */
export function ArtistMap({ pins, selected, onSelect, follow = false, className }: ArtistMapProps) {
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState<Size>({ w: 640, h: 320 });
  // Null follows the pins until someone moves the map.
  const [moved, setMoved] = useState<MapView | null>(null);
  const theme = useTheme();
  useLayoutEffect(() => {
    // Smaller than the box: the zoom buttons sit beside it.
    const el = canvas.current;
    if (!el) return;
    const measure = () => {
      if (el.clientWidth && el.clientHeight) setSize({ w: el.clientWidth, h: el.clientHeight });
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const fitted = useMemo(() => fitPins(pins, size), [pins, size]);
  const chosen = pins.filter((p) => selected.includes(p.id));
  const target = chosen[0];
  const base = moved ? clampView(moved, size) : fitted;
  const view =
    follow && target
      ? clampView({ longitude: target.longitude, latitude: target.latitude, span: 80 }, size)
      : base;

  // An artist chosen in the list comes into view.
  const key = selected.join();
  const [shown, setShown] = useState(key);
  if (key !== shown) {
    setShown(key);
    if (target && !follow) {
      const at = project(view, size, target.longitude, target.latitude);
      if (at.x < 24 || at.y < 24 || at.x > size.w - 24 || at.y > size.h - 24)
        setMoved({ ...view, longitude: target.longitude, latitude: target.latitude });
    }
  }

  const { longitude, latitude, span } = view;
  useEffect(() => {
    const el = canvas.current;
    const g = el?.getContext("2d");
    if (!el || !g) return;
    const ratio = window.devicePixelRatio || 1;
    el.width = Math.round(size.w * ratio);
    el.height = Math.round(size.h * ratio);
    g.setTransform(ratio, 0, 0, ratio, 0, 0);
    g.clearRect(0, 0, size.w, size.h);
    const scale = size.w / span;
    // Far out, every other dot is enough and reads better.
    const step = scale < 3.4 ? 2 : 1;
    const r = Math.max(0.6, step * scale * 0.3);
    g.fillStyle = getComputedStyle(el).color;
    g.beginPath();
    for (const [lon, lat] of landPoints()) {
      if (step === 2 && ((lon + 179.5) % 2 || (lat + 89.5) % 2)) continue;
      const { x, y } = project({ longitude, latitude, span }, size, lon, lat);
      if (x < -r || y < -r || x > size.w + r || y > size.h + r) continue;
      g.moveTo(x + r, y);
      g.arc(x, y, r, 0, 2 * Math.PI);
    }
    g.fill();
  }, [size, longitude, latitude, span, theme]);

  const zoom = (factor: number) => setMoved(clampView({ ...view, span: view.span * factor }, size));
  // One finger or the mouse moves the map; two fingers also zoom.
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const drag = (e: PointerEvent) => {
    const from = pointers.current.get(e.pointerId);
    if (!from) return;
    const now = { x: e.clientX, y: e.clientY };
    const other = [...pointers.current].find(([id]) => id !== e.pointerId)?.[1];
    // A press that barely moves is a tap on a marker.
    if (!other && !e.currentTarget.hasPointerCapture(e.pointerId)) {
      if (Math.hypot(now.x - from.x, now.y - from.y) < 5) return;
      e.currentTarget.setPointerCapture(e.pointerId);
    }
    pointers.current.set(e.pointerId, now);
    const share = other ? 0.5 : 1;
    const degrees = view.span / size.w;
    const pinch = other
      ? Math.hypot(from.x - other.x, from.y - other.y) /
        Math.max(1, Math.hypot(now.x - other.x, now.y - other.y))
      : 1;
    setMoved(
      clampView(
        {
          span: view.span * pinch,
          longitude: view.longitude - (now.x - from.x) * degrees * share,
          latitude: view.latitude + (now.y - from.y) * degrees * share,
        },
        size,
      ),
    );
  };
  const release = (e: PointerEvent) => void pointers.current.delete(e.pointerId);
  const choose = (found: MapPin[]) => {
    if (samePlace(found) || view.span <= MIN_SPAN) onSelect?.(found.map((p) => p.id));
    else {
      const next = fitPins(found, size);
      setMoved({ ...next, span: Math.min(next.span, view.span / 2) });
    }
  };

  return (
    <div
      ref={box}
      className={cx("ta-map", className)}
      data-no-swipe
      data-follow={follow || undefined}
      {...(!follow && {
        onPointerDown: (e: PointerEvent) =>
          void pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY }),
        onPointerMove: drag,
        onPointerUp: release,
        onPointerCancel: release,
        onPointerLeave: (e: PointerEvent) => {
          if (!e.currentTarget.hasPointerCapture(e.pointerId)) release(e);
        },
      })}
    >
      <canvas ref={canvas} className="ta-map__land" aria-hidden="true" />
      <div className="ta-map__pins" aria-hidden="true">
        {clusterPins(pins, view, size).map((c) => {
          const first = c.pins[0];
          if (!first) return null;
          const on = c.pins.some((p) => selected.includes(p.id));
          const place = samePlace(c.pins) ? first.place : null;
          const text =
            c.pins.length === 1
              ? `${first.name}, ${first.place}`
              : `${c.pins.length} artists${place ? `, ${place}` : ""}`;
          return (
            <button
              key={first.id}
              type="button"
              tabIndex={-1}
              className="ta-map__pin"
              data-many={c.pins.length > 1 || undefined}
              data-on={on || undefined}
              style={{ translate: `${c.x}px ${c.y}px` }}
              title={text}
              onClick={() => choose(c.pins)}
            >
              <span>{c.pins.length > 1 ? c.pins.length : ""}</span>
              {on && c.pins.length === 1 && <em>{first.name}</em>}
            </button>
          );
        })}
      </div>
      {!follow && (
        <div className="ta-map__zoom">
          <IconButton
            variant="glass"
            size="sm"
            label="Zoom in"
            icon={<Plus size={16} />}
            disabled={view.span <= MIN_SPAN}
            onClick={() => zoom(0.5)}
          />
          <IconButton
            variant="glass"
            size="sm"
            label="Zoom out"
            icon={<Minus size={16} />}
            disabled={view.span >= 360}
            onClick={() => zoom(2)}
          />
          <IconButton
            variant="glass"
            size="sm"
            label="Show every artist"
            icon={<Maximize size={16} />}
            disabled={!moved}
            onClick={() => setMoved(null)}
          />
        </div>
      )}
    </div>
  );
}
