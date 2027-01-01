import { useEffect, useId, useRef, useState, useSyncExternalStore } from "react";
import { ChevronDown } from "lucide-react";
import { Button } from "../components/Button";
import { useReducedMotion } from "../motion";
import { useSwipe } from "../useSwipe";
import { draw, newDrawState, readColors } from "./draw";
import { spatialChannels, spatialStyle, type SpatialFrame } from "./experiments";
import {
  clearTemporaryStyle,
  setTemporaryStyle,
  updateVisualizerSettings,
  useAuroraEnabled,
  useTemporaryStyle,
  useVisualizerSettings,
  type TemporaryStyle,
} from "./settings";
import { AuroraCanvas, SpeakersCanvas, VinylCanvas, type PlaybackClock } from "./temporary";
import {
  METER_FLOOR_DB,
  VISUALIZER_MODES,
  VISUALIZER_STYLES,
  styleInfo,
  type VisualizerFrame,
  type VisualizerMeters,
  type VisualizerSource,
} from "./types";

/** With reduced motion, the visualizer only updates this often. */
const REDUCED_FPS = 4;

function usePageVisible() {
  return useSyncExternalStore(
    (notify) => {
      document.addEventListener("visibilitychange", notify);
      return () => document.removeEventListener("visibilitychange", notify);
    },
    () => document.visibilityState !== "hidden",
  );
}

const dbText = (db: number) => (db <= METER_FLOOR_DB ? "−∞" : db.toFixed(1).replace("-", "−"));

/** The meters as text, for screen readers and anyone who prefers numbers. */
export function meterReadout(m: VisualizerMeters | undefined) {
  if (!m) return "No signal";
  return `L ${dbText(m.peak[0])} dB, R ${dbText(m.peak[1])} dB, true peak ${dbText(m.truePeak)} dB`;
}

/** Each speaker's peak as text. */
export const speakerReadout = (s: SpatialFrame) =>
  spatialChannels(s)
    .map((c) => `${c.name} ${dbText(c.peak)}`)
    .join(", ") + " dB";

/** Back to the saved style when the speakers were showing. */
const dropSpatial = () => clearTemporaryStyle("spatial");

/** Frames without speaker levels before the choice is given up, right after subscribing. */
const SPATIAL_GRACE = 8;

export interface VisualizerProps {
  /** Frames from the engine; `null` while the music plays elsewhere (casting). */
  source: VisualizerSource | null;
  /** `inline`: mode switch and style chips (desktop). `menu`: one menu plus swipe (phones). */
  pickers: "inline" | "menu";
  /** Frames per second at normal motion. */
  fps?: number;
  /** False while hidden, e.g. behind the cover. Nothing runs then. */
  active?: boolean;
  /** For slow devices such as TVs: no glow, and one canvas pixel per CSS pixel. */
  lowPower?: boolean;
  /** Where the track is. With it, a record can play along, even while casting. */
  clock?: PlaybackClock | undefined;
  /** The cover on the record's sleeve and label. */
  cover?: string | null | undefined;
}

/** Spectrum, meters and scope, drawn from what the output plays. */
export function Visualizer({
  source,
  pickers,
  fps = 60,
  active = true,
  lowPower = false,
  clock,
  cover,
}: VisualizerProps) {
  const { mode, styles } = useVisualizerSettings();
  const style = styles[mode];
  const info = styleInfo(style);
  const reduced = useReducedMotion();
  const visible = usePageVisible();
  const canvas = useRef<HTMLCanvasElement>(null);
  const latest = useRef<VisualizerFrame>({ available: true });
  const [readout, setReadout] = useState(() => meterReadout(undefined));
  const [menuOpen, setMenuOpen] = useState(false);
  const menu = useRef<HTMLDivElement>(null);
  const name = useId();
  const running = !!source && active && visible;
  const rate = reduced ? REDUCED_FPS : fps;
  const wanted = useTemporaryStyle();
  const auroraOn = useAuroraEnabled();
  const speakers = useRef<SpatialFrame | null>(null);
  // The measured layout while the output has more than two channels.
  const [layout, setLayout] = useState<SpatialFrame["layout"] | null>(null);
  const extras: { id: TemporaryStyle; label: string }[] = [
    ...(clock ? [{ id: "vinyl" as const, label: "Vinyl" }] : []),
    ...(layout ? [{ id: "spatial" as const, label: "Spatial" }] : []),
    ...(auroraOn && source ? [{ id: "aurora" as const, label: "Aurora" }] : []),
  ];
  const extra = extras.find((e) => e.id === wanted);
  const regular = running && !extra;
  const showsSpeakers = extra?.id === "spatial";

  useEffect(() => {
    if (!regular || !source) return;
    latest.current = { available: true };
    return source.subscribe([info.kind], rate, (frame) => {
      latest.current = frame;
    });
  }, [regular, source, info.kind, rate]);

  // Surround is only ever measured, never guessed: a few looks a second while it isn't shown.
  useEffect(() => {
    if (!running || !source) return;
    let seen = false;
    let missed = 0;
    const close = source.subscribe(
      ["spatial"],
      showsSpeakers && !reduced ? 30 : REDUCED_FPS,
      (frame) => {
        if (spatialStyle(true, "spectrum-bars", frame) === "spatial" && frame.spatial) {
          seen = true;
          speakers.current = frame.spatial;
          setLayout(frame.spatial.layout);
          return;
        }
        if (!seen && ++missed < SPATIAL_GRACE) return;
        speakers.current = null;
        setLayout(null);
        if (showsSpeakers || missed >= SPATIAL_GRACE) dropSpatial();
      },
    );
    return close;
  }, [running, source, showsSpeakers, reduced]);

  useEffect(() => {
    if (!running || !showsSpeakers) return;
    const timer = setInterval(() => {
      if (speakers.current) setReadout(speakerReadout(speakers.current));
    }, 500);
    return () => clearInterval(timer);
  }, [running, showsSpeakers]);

  useEffect(() => {
    if (!regular || mode !== "meters") return;
    const timer = setInterval(() => setReadout(meterReadout(latest.current.meters)), 500);
    return () => clearInterval(timer);
  }, [regular, mode]);

  useEffect(() => {
    const el = canvas.current;
    const g = el?.getContext("2d");
    if (!el || !g || !regular) return;
    g.clearRect(0, 0, el.width, el.height);
    const state = newDrawState(lowPower);
    let colors = readColors(el);
    let last = performance.now();
    let lastColors = last;
    let raf = 0;
    const frame = (now: number) => {
      raf = requestAnimationFrame(frame);
      const dt = (now - last) / 1000;
      // With reduced motion, redraw only when a new frame can have arrived.
      if (reduced && dt < 1 / REDUCED_FPS) return;
      last = now;
      if (now - lastColors > 1000) {
        colors = readColors(el);
        lastColors = now;
      }
      const ratio = lowPower ? 1 : window.devicePixelRatio || 1;
      const w = el.clientWidth;
      const h = el.clientHeight;
      if (!w || !h) return;
      if (el.width !== Math.round(w * ratio) || el.height !== Math.round(h * ratio)) {
        el.width = Math.round(w * ratio);
        el.height = Math.round(h * ratio);
      }
      g.setTransform(ratio, 0, 0, ratio, 0, 0);
      if (style === "scope-stereo") {
        // Fade the previous dots into a short trail instead of clearing.
        g.globalCompositeOperation = "destination-out";
        g.fillStyle = "rgb(0 0 0 / 0.35)";
        g.fillRect(0, 0, w, h);
        g.globalCompositeOperation = "source-over";
      } else if (style !== "spectrum-spectrogram") g.clearRect(0, 0, w, h);
      draw(style, g, w, h, latest.current, colors, state, dt);
    };
    raf = requestAnimationFrame(frame);
    return () => cancelAnimationFrame(raf);
  }, [regular, style, reduced, lowPower]);

  useEffect(() => {
    if (!menuOpen) return;
    const close = (e: PointerEvent) => {
      if (!menu.current?.contains(e.target as Node)) setMenuOpen(false);
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenuOpen(false);
    };
    document.addEventListener("pointerdown", close);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", close);
      document.removeEventListener("keydown", escape);
    };
  }, [menuOpen]);

  const order = VISUALIZER_STYLES.map((s) => s.id);
  const step = (d: number) =>
    updateVisualizerSettings({
      style: order[(order.indexOf(style) + d + order.length) % order.length] ?? style,
    });
  const swipe = useSwipe(
    pickers === "menu" && source ? { left: () => step(1), right: () => step(-1) } : {},
  );

  const record = clock && (
    <VinylCanvas
      clock={clock}
      cover={cover}
      running={active && visible}
      reduced={reduced}
      lowPower={lowPower}
    />
  );
  if (!source)
    return (
      <div className="ta-visualizer" data-pickers={pickers} data-unavailable="">
        {extra && record ? (
          <div className="ta-visualizer__stage">{record}</div>
        ) : (
          <div className="ta-visualizer__unavailable">
            <p className="ta-secondary">Not available while casting</p>
            {clock && (
              <Button size="sm" onClick={() => setTemporaryStyle("vinyl")}>
                Show a record instead
              </Button>
            )}
          </div>
        )}
      </div>
    );

  const modeName = VISUALIZER_MODES.find((m) => m.id === mode)?.label ?? "";
  return (
    <div className="ta-visualizer" data-pickers={pickers}>
      {pickers === "inline" ? (
        <div className="ta-visualizer__pickers">
          <div role="radiogroup" aria-label="Visualizer" className="ta-visualizer__modes">
            {VISUALIZER_MODES.map((m) => (
              <label
                key={m.id}
                className="ta-visualizer__mode"
                data-on={(!extra && m.id === mode) || undefined}
              >
                <input
                  type="radio"
                  name={`${name}-mode`}
                  checked={!extra && m.id === mode}
                  onChange={() => updateVisualizerSettings({ mode: m.id })}
                />
                {m.label}
              </label>
            ))}
            {extras.map((e) => (
              <label key={e.id} className="ta-visualizer__mode" data-on={e === extra || undefined}>
                <input
                  type="radio"
                  name={`${name}-mode`}
                  checked={e === extra}
                  onChange={() => setTemporaryStyle(e.id)}
                />
                {e.label}
              </label>
            ))}
          </div>
          <div
            role="radiogroup"
            aria-label={`${modeName} style`}
            className="ta-visualizer__styles"
            hidden={!!extra}
          >
            {VISUALIZER_STYLES.filter((s) => s.mode === mode).map((s) => (
              <label
                key={s.id}
                className="ta-visualizer__chip"
                data-on={s.id === style || undefined}
              >
                <input
                  type="radio"
                  name={`${name}-style`}
                  checked={s.id === style}
                  onChange={() => updateVisualizerSettings({ style: s.id })}
                />
                {s.label}
              </label>
            ))}
          </div>
        </div>
      ) : (
        <div className="ta-visualizer__menu" ref={menu}>
          <button
            type="button"
            className="ta-visualizer__menu-button"
            aria-haspopup="menu"
            aria-expanded={menuOpen}
            aria-label={`Visualizer style: ${extra ? extra.label : `${modeName}, ${info.label}`}`}
            onClick={() => setMenuOpen((o) => !o)}
          >
            {extra?.label ?? info.label}
            <ChevronDown size={14} aria-hidden="true" />
          </button>
          {menuOpen && (
            <div role="menu" aria-label="Visualizer style" className="ta-visualizer__list">
              {VISUALIZER_MODES.map((m) => (
                <div role="group" aria-label={m.label} key={m.id}>
                  <span className="ta-label" aria-hidden="true">
                    {m.label}
                  </span>
                  {VISUALIZER_STYLES.filter((s) => s.mode === m.id).map((s) => (
                    <button
                      key={s.id}
                      type="button"
                      role="menuitemradio"
                      aria-checked={!extra && s.id === style}
                      onClick={() => {
                        updateVisualizerSettings({ style: s.id });
                        setMenuOpen(false);
                      }}
                    >
                      {s.label}
                    </button>
                  ))}
                </div>
              ))}
              {extras.length > 0 && (
                <div role="group" aria-label="More">
                  <span className="ta-label" aria-hidden="true">
                    More
                  </span>
                  {extras.map((e) => (
                    <button
                      key={e.id}
                      type="button"
                      role="menuitemradio"
                      aria-checked={e === extra}
                      onClick={() => {
                        setTemporaryStyle(e.id);
                        setMenuOpen(false);
                      }}
                    >
                      {e.label}
                    </button>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>
      )}
      <div className="ta-visualizer__stage" {...swipe}>
        {extra?.id === "vinyl" && record}
        {showsSpeakers && (
          <SpeakersCanvas
            latest={speakers}
            running={running}
            reduced={reduced}
            lowPower={lowPower}
          />
        )}
        {extra?.id === "aurora" && (
          <AuroraCanvas
            source={source}
            clock={clock}
            running={running}
            reduced={reduced}
            onUnavailable={() => setTemporaryStyle(null)}
          />
        )}
        {!extra && style === "spectrum-spectrogram" && (
          <div
            className="ta-spectrogram-axis ta-data"
            role="img"
            aria-label="Frequency, 20 Hz at the bottom to 20 kHz at the top"
          >
            <span>20 kHz</span>
            <span>2 kHz</span>
            <span>200 Hz</span>
            <span>20 Hz</span>
          </div>
        )}
        {!extra && (
          <canvas
            ref={canvas}
            className="ta-visualizer__canvas"
            data-testid="visualizer-canvas"
            aria-hidden="true"
          />
        )}
      </div>
      {showsSpeakers && (
        <p className="ta-visualizer__readout">
          Tonearm output · {layout} <span className="ta-visually-hidden">{readout}</span>
        </p>
      )}
      {!extra && mode === "meters" && <p className="ta-visualizer__readout ta-data">{readout}</p>}
    </div>
  );
}
