import { useEffect, useId, useRef, useState, useSyncExternalStore } from "react";
import { ChevronDown } from "lucide-react";
import { useReducedMotion } from "../motion";
import { useSwipe } from "../useSwipe";
import { draw, newDrawState, readColors } from "./draw";
import { updateVisualizerSettings, useVisualizerSettings } from "./settings";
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
}

/** Spectrum, meters and scope, drawn from what the output plays. */
export function Visualizer({
  source,
  pickers,
  fps = 60,
  active = true,
  lowPower = false,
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

  useEffect(() => {
    if (!running || !source) return;
    latest.current = { available: true };
    return source.subscribe([info.kind], rate, (frame) => {
      latest.current = frame;
    });
  }, [running, source, info.kind, rate]);

  useEffect(() => {
    if (!running || mode !== "meters") return;
    const timer = setInterval(() => setReadout(meterReadout(latest.current.meters)), 500);
    return () => clearInterval(timer);
  }, [running, mode]);

  useEffect(() => {
    const el = canvas.current;
    const g = el?.getContext("2d");
    if (!el || !g || !running) return;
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
  }, [running, style, reduced, lowPower]);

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

  if (!source)
    return (
      <div className="ta-visualizer" data-pickers={pickers} data-unavailable="">
        <p className="ta-visualizer__unavailable ta-secondary">Not available while casting</p>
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
                data-on={m.id === mode || undefined}
              >
                <input
                  type="radio"
                  name={`${name}-mode`}
                  checked={m.id === mode}
                  onChange={() => updateVisualizerSettings({ mode: m.id })}
                />
                {m.label}
              </label>
            ))}
          </div>
          <div role="radiogroup" aria-label={`${modeName} style`} className="ta-visualizer__styles">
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
            aria-label={`Visualizer style: ${modeName}, ${info.label}`}
            onClick={() => setMenuOpen((o) => !o)}
          >
            {info.label}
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
                      aria-checked={s.id === style}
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
            </div>
          )}
        </div>
      )}
      <div className="ta-visualizer__stage" {...swipe}>
        {style === "spectrum-spectrogram" && (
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
        <canvas
          ref={canvas}
          className="ta-visualizer__canvas"
          data-testid="visualizer-canvas"
          aria-hidden="true"
        />
      </div>
      {mode === "meters" && <p className="ta-visualizer__readout ta-data">{readout}</p>}
    </div>
  );
}
