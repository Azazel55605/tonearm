import {
  METER_FLOOR_DB,
  SPECTRUM_FLOOR_DB,
  type VisualizerFrame,
  type VisualizerStyle,
} from "./types";

/** Colours and the mono font, read from the tokens and the art palette in scope. */
export interface DrawColors {
  art: string;
  text: string;
  muted: string;
  line: string;
  mono: string;
}

/** What renderers remember between frames. */
export interface DrawState {
  peaks: number[];
  segmentPeaks: number[];
  /** Seconds Clip stays lit. */
  clipLit: number;
  scroll: number;
}

export const newDrawState = (): DrawState => ({
  peaks: Array<number>(64).fill(0),
  segmentPeaks: Array<number>(32).fill(0),
  clipLit: 0,
  scroll: 1, // Paint the first column even on a narrow canvas.
});

/** Peak marks fall this much of the height per second. */
const PEAK_FALL = 0.35;
/** Segment peaks fall this many segments per second. */
const SEGMENT_FALL = 9;
const CLIP_HOLD = 1.5;

export const dbToUnit = (db: number, floor: number) =>
  Math.min(1, Math.max(0, (db - floor) / -floor));

/** Meter bars: the musical range (−20…0 dB) gets half the width. */
export function meterScale(db: number) {
  if (db <= -60) return 0;
  if (db <= -20) return ((db + 60) / 40) * 0.5;
  return Math.min(1, 0.5 + ((db + 20) / 20) * 0.5);
}

/** Reads token and art colours from the element's computed style. */
export function readColors(el: Element): DrawColors {
  const css = getComputedStyle(el);
  const v = (name: string, fallback: string) => css.getPropertyValue(name).trim() || fallback;
  return {
    art: v("--ta-art-vibrant", v("--ta-color-accent-default", "gray")),
    text: v("--ta-color-text-primary", "white"),
    muted: v("--ta-color-text-secondary", "gray"),
    line: v("--ta-color-line-hairline", "transparent"),
    mono: v("--ta-font-family-mono", "monospace"),
  };
}

const alpha = (color: string, a: number) =>
  `color-mix(in srgb, ${color} ${Math.round(a * 100)}%, transparent)`;

type G = CanvasRenderingContext2D;

function pill(g: G, x: number, y: number, w: number, h: number, r: number) {
  g.beginPath();
  g.roundRect(x, y, w, h, r);
  g.fill();
}

const spectrumUnits = (f: VisualizerFrame) =>
  (f.spectrum ?? Array<number>(64).fill(SPECTRUM_FLOOR_DB)).map((d) =>
    dbToUnit(d, SPECTRUM_FLOOR_DB),
  );

function bars(
  g: G,
  w: number,
  h: number,
  f: VisualizerFrame,
  c: DrawColors,
  s: DrawState,
  dt: number,
) {
  const u = spectrumUnits(f);
  const n = u.length;
  const gap = w > 360 ? 3 : 2;
  const bw = (w - gap * (n - 1)) / n;
  g.shadowColor = alpha(c.art, 0.55);
  g.shadowBlur = 10;
  u.forEach((v, i) => {
    const bh = Math.max(3, v * (h - 8));
    const grad = g.createLinearGradient(0, h, 0, h - bh);
    grad.addColorStop(0, alpha(c.art, 0.55));
    grad.addColorStop(1, c.art);
    g.fillStyle = grad;
    pill(g, i * (bw + gap), h - bh, bw, bh, bw / 2);
    s.peaks[i] = Math.max((s.peaks[i] ?? 0) - PEAK_FALL * dt, v);
  });
  g.shadowBlur = 0;
  g.fillStyle = alpha(c.text, 0.75);
  for (let i = 0; i < n; i++) {
    const p = s.peaks[i] ?? 0;
    if (p > 0.02) pill(g, i * (bw + gap), h - p * (h - 8) - 5, bw, 2, 1);
  }
}

function curve(g: G, w: number, h: number, f: VisualizerFrame, c: DrawColors) {
  const u = spectrumUnits(f);
  const n = u.length;
  const pt = (i: number) => [(i / (n - 1)) * w, h - (u[i] ?? 0) * (h - 8)] as const;
  g.strokeStyle = c.line;
  g.lineWidth = 1;
  for (const y of [0.25, 0.5, 0.75]) {
    g.beginPath();
    g.moveTo(0, h * y);
    g.lineTo(w, h * y);
    g.stroke();
  }
  const path = () => {
    g.beginPath();
    const [x0, y0] = pt(0);
    g.moveTo(x0, y0);
    for (let i = 1; i < n; i++) {
      const [px, py] = pt(i - 1);
      const [x, y] = pt(i);
      g.quadraticCurveTo(px, py, (px + x) / 2, (py + y) / 2);
    }
    const [xn, yn] = pt(n - 1);
    g.lineTo(xn, yn);
  };
  path();
  g.lineTo(w, h);
  g.lineTo(0, h);
  g.closePath();
  const grad = g.createLinearGradient(0, 0, 0, h);
  grad.addColorStop(0, alpha(c.art, 0.45));
  grad.addColorStop(1, alpha(c.art, 0.02));
  g.fillStyle = grad;
  g.fill();
  path();
  g.strokeStyle = c.art;
  g.lineWidth = 2;
  g.shadowColor = alpha(c.art, 0.7);
  g.shadowBlur = 8;
  g.stroke();
  g.shadowBlur = 0;
}

function segments(
  g: G,
  w: number,
  h: number,
  f: VisualizerFrame,
  c: DrawColors,
  s: DrawState,
  dt: number,
) {
  const u = spectrumUnits(f);
  const cols = 32;
  const gap = 3;
  const bw = (w - gap * (cols - 1)) / cols;
  const segs = Math.max(8, Math.min(24, Math.round(h / 9)));
  const sh = (h - 4) / segs;
  for (let i = 0; i < cols; i++) {
    const v = Math.max(u[i * 2] ?? 0, u[i * 2 + 1] ?? 0);
    const lit = Math.round(v * segs);
    s.segmentPeaks[i] = Math.max((s.segmentPeaks[i] ?? 0) - SEGMENT_FALL * dt, lit);
    const peak = Math.round(s.segmentPeaks[i] ?? 0) - 1;
    for (let k = 0; k < segs; k++) {
      g.fillStyle =
        k < lit
          ? alpha(c.art, 0.35 + (0.65 * k) / segs)
          : k === peak
            ? alpha(c.text, 0.7)
            : alpha(c.text, 0.05);
      g.fillRect(i * (bw + gap), h - (k + 1) * sh, bw, sh - 2);
    }
  }
}

const dbLabel = (db: number) => (db <= METER_FLOOR_DB ? "−∞" : db.toFixed(1).replace("-", "−"));

function meterBars(
  g: G,
  w: number,
  h: number,
  f: VisualizerFrame,
  c: DrawColors,
  s: DrawState,
  dt: number,
) {
  const m = f.meters;
  const x0 = 18;
  const x1 = w - 48;
  const bh = Math.max(8, Math.min(16, h / 7));
  const mid = h / 2;
  g.font = `11px ${c.mono}`;
  g.fillStyle = alpha(c.text, 0.6);
  g.fillText(
    `${dbLabel(m?.truePeak ?? METER_FLOOR_DB)} dBTP`,
    Math.max(x0, x1 - 70),
    mid - bh - 16,
  );
  (["L", "R"] as const).forEach((label, ch) => {
    const y = ch === 0 ? mid - bh - 4 : mid + 4;
    g.fillStyle = c.muted;
    g.fillText(label, 2, y + bh - 3);
    g.fillStyle = alpha(c.text, 0.06);
    pill(g, x0, y, x1 - x0, bh, bh / 2);
    const v = meterScale(m?.peak[ch] ?? METER_FLOOR_DB);
    if (v > 0) {
      const grad = g.createLinearGradient(x0, 0, x1, 0);
      grad.addColorStop(0, alpha(c.art, 0.5));
      grad.addColorStop(1, c.art);
      g.fillStyle = grad;
      g.shadowColor = alpha(c.art, 0.6);
      g.shadowBlur = 10;
      pill(g, x0, y, Math.max(bh, (x1 - x0) * v), bh, bh / 2);
      g.shadowBlur = 0;
    }
    const hold = meterScale(m?.peakHold[ch] ?? METER_FLOOR_DB);
    if (hold > 0) {
      g.fillStyle = alpha(c.text, 0.85);
      g.fillRect(x0 + (x1 - x0) * hold - 1, y, 2, bh);
    }
  });
  g.fillStyle = c.muted;
  for (const db of [-40, -20, -10, -3, 0])
    g.fillText(String(db).replace("-", "−"), x0 + (x1 - x0) * meterScale(db) - 8, mid + bh + 22);
  s.clipLit = (m?.clips ?? 0) > 0 ? CLIP_HOLD : Math.max(0, s.clipLit - dt);
  g.fillStyle = s.clipLit > 0 ? c.text : alpha(c.text, 0.3);
  g.fillText("Clip", x1 + 12, mid + 4);
}

function needles(g: G, w: number, h: number, f: VisualizerFrame, c: DrawColors) {
  const mw = (w - 12) / 2;
  (["L", "R"] as const).forEach((label, ch) => {
    const x = ch * (mw + 12);
    g.fillStyle = alpha(c.text, 0.05);
    g.beginPath();
    g.roundRect(x, 6, mw, h - 12, 10);
    g.fill();
    const cx = x + mw / 2;
    const r = Math.max(10, Math.min(mw * 0.46, h - 40));
    // Centre the dial in tall panels instead of pinning it to the bottom.
    const cy = Math.min(h - 14, h / 2 + r * 0.55);
    g.strokeStyle = alpha(c.text, 0.35);
    g.lineWidth = 1.5;
    g.beginPath();
    g.arc(cx, cy, r, Math.PI * 1.2, Math.PI * 1.8);
    g.stroke();
    for (let k = 0; k <= 6; k++) {
      const a = Math.PI * (1.2 + 0.1 * k);
      g.beginPath();
      g.moveTo(cx + Math.cos(a) * (r - 6), cy + Math.sin(a) * (r - 6));
      g.lineTo(cx + Math.cos(a) * r, cy + Math.sin(a) * r);
      g.stroke();
    }
    // The red zone of a VU meter, drawn in the art colour (status colours are for the Signal Path).
    g.strokeStyle = c.art;
    g.lineWidth = 3;
    g.beginPath();
    g.arc(cx, cy, r, Math.PI * 1.68, Math.PI * 1.8);
    g.stroke();
    // 0 VU = −18 dBFS; the dial shows −20 … +3 VU.
    const vu = (f.meters?.vu[ch] ?? METER_FLOOR_DB) + 18;
    const a = Math.PI * (1.2 + 0.6 * Math.min(1, Math.max(0, (vu + 20) / 23)));
    g.strokeStyle = c.text;
    g.lineWidth = 2;
    g.shadowColor = alpha(c.art, 0.8);
    g.shadowBlur = 8;
    g.beginPath();
    g.moveTo(cx, cy);
    g.lineTo(cx + Math.cos(a) * (r + 2), cy + Math.sin(a) * (r + 2));
    g.stroke();
    g.shadowBlur = 0;
    g.fillStyle = c.muted;
    g.font = `11px ${c.mono}`;
    g.fillText(`${label} · VU`, x + 10, 22);
  });
}

function waveform(g: G, w: number, h: number, f: VisualizerFrame, c: DrawColors) {
  g.strokeStyle = c.line;
  g.lineWidth = 1;
  g.beginPath();
  g.moveTo(0, h / 2);
  g.lineTo(w, h / 2);
  g.stroke();
  const flat = Array<number>(512).fill(0);
  const lines: [number[], string][] = [
    [f.scope?.right ?? flat, alpha(c.text, 0.55)],
    [f.scope?.left ?? flat, c.art],
  ];
  g.shadowColor = alpha(c.art, 0.6);
  g.shadowBlur = 6;
  g.lineWidth = 1.6;
  for (const [pts, color] of lines) {
    g.strokeStyle = color;
    g.beginPath();
    pts.forEach((v, i) => {
      const x = (i / (pts.length - 1)) * w;
      const y = h / 2 - v * h * 0.42;
      if (i) g.lineTo(x, y);
      else g.moveTo(x, y);
    });
    g.stroke();
  }
  g.shadowBlur = 0;
  g.font = `11px ${c.mono}`;
  g.fillStyle = c.art;
  g.fillText("L", 4, 14);
  g.fillStyle = alpha(c.text, 0.55);
  g.fillText("R", 16, 14);
}

function stereoField(g: G, w: number, h: number, f: VisualizerFrame, c: DrawColors) {
  const cx = w / 2;
  const cy = h / 2;
  const r = h * 0.45;
  g.strokeStyle = c.line;
  g.lineWidth = 1;
  g.beginPath();
  g.moveTo(cx, cy - r);
  g.lineTo(cx, cy + r);
  g.moveTo(cx - r, cy);
  g.lineTo(cx + r, cy);
  g.stroke();
  g.fillStyle = c.muted;
  g.font = `10px ${c.mono}`;
  g.fillText("M", cx + 4, cy - r + 10);
  g.fillText("S", cx + r - 10, cy - 4);
  g.fillStyle = alpha(c.art, 0.7);
  const p = f.stereo ?? [];
  for (let i = 0; i + 1 < p.length; i += 2) {
    const l = p[i] ?? 0;
    const rr = p[i + 1] ?? 0;
    const mid = (l + rr) / Math.SQRT2;
    const side = (l - rr) / Math.SQRT2;
    g.fillRect(cx + side * r, cy - mid * r, 1.6, 1.6);
  }
}

/** Eight seconds of logarithmic bands, bass at the bottom. Move the
 * canvas by whole physical pixels so old columns never blur together. */
function spectrogram(
  g: G,
  w: number,
  h: number,
  frame: VisualizerFrame,
  c: DrawColors,
  state: DrawState,
  dt: number,
) {
  const width = g.canvas.width || w;
  state.scroll += (width * Math.min(dt, 0.5)) / 8;
  const pixels = Math.floor(state.scroll);
  if (!pixels) return;
  state.scroll -= pixels;
  const dx = (pixels * w) / width;
  g.globalCompositeOperation = "copy";
  g.drawImage(g.canvas, -dx, 0, w, h);
  g.globalCompositeOperation = "source-over";
  const bands = (frame.spectrogram ?? []).map((db) => dbToUnit(db, SPECTRUM_FLOOR_DB));
  const height = h / bands.length;
  bands.forEach((value, i) => {
    g.fillStyle = value > 0.8 ? c.text : c.art;
    g.globalAlpha = Math.min(1, value * value * 1.6);
    g.fillRect(w - dx, h - (i + 1) * height, dx, height);
  });
  g.globalAlpha = 1;
}

/**
 * Draws one frame. The caller clears the canvas first, except for the spectrogram and stereo field,
 * which fades the previous frame into a short trail.
 */
export function draw(
  style: VisualizerStyle,
  g: G,
  w: number,
  h: number,
  frame: VisualizerFrame,
  colors: DrawColors,
  state: DrawState,
  dt: number,
) {
  switch (style) {
    case "spectrum-bars":
      return bars(g, w, h, frame, colors, state, dt);
    case "spectrum-curve":
      return curve(g, w, h, frame, colors);
    case "spectrum-segments":
      return segments(g, w, h, frame, colors, state, dt);
    case "spectrum-spectrogram":
      return spectrogram(g, w, h, frame, colors, state, dt);
    case "meters-bars":
      return meterBars(g, w, h, frame, colors, state, dt);
    case "meters-needles":
      return needles(g, w, h, frame, colors);
    case "scope-waveform":
      return waveform(g, w, h, frame, colors);
    case "scope-stereo":
      return stereoField(g, w, h, frame, colors);
  }
}
