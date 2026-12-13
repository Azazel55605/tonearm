import { createVisualizerHub } from "./hub";
import type { VisualizerFrame, VisualizerKind, VisualizerSource } from "./types";

const beat = (t: number) => Math.pow(Math.max(0, Math.sin(t * Math.PI * 4.2)), 8);
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
const toDb = (v: number) => (v <= 0 ? -120 : Math.max(-120, 20 * Math.log10(v)));

/** A deterministic, music-like frame at time `t` seconds, for the gallery and tests. */
export function simulatedFrame(t: number, kinds: readonly VisualizerKind[]): VisualizerFrame {
  const b = beat(t);
  const frame: VisualizerFrame = { available: true };
  if (kinds.includes("spectrum") || kinds.includes("spectrogram")) {
    const bands = Array.from({ length: 64 }, (_, i) => {
      const x = i / 63;
      const v = clamp(
        0.85 -
          x * 0.55 +
          b * Math.max(0, 0.5 - x * 2.2) +
          0.18 * Math.sin(t * 3 + i * 0.7) * Math.sin(t * 1.3 + i * 0.23) +
          0.12 * Math.exp(-Math.pow((x - 0.45 - 0.05 * Math.sin(t)) / 0.06, 2)),
        0.02,
        1,
      );
      return -90 + v * 90;
    });
    if (kinds.includes("spectrum")) frame.spectrum = bands;
    if (kinds.includes("spectrogram")) frame.spectrogram = bands;
  }
  const level = clamp(0.5 + 0.4 * b + 0.05 * Math.sin(t * 7), 0, 1);
  if (kinds.includes("meters")) {
    const l = toDb(level);
    const r = toDb(level * 0.94);
    frame.meters = {
      rms: [l - 9, r - 9],
      peak: [l, r],
      peakHold: [Math.max(l, -1.5), Math.max(r, -1.8)],
      truePeak: Math.max(l, r) + 0.3,
      // Music sits around −18 dBFS RMS, which is 0 VU.
      vu: [l - 14, r - 14],
      clips: level > 0.88 ? 1 : 0,
    };
  }
  if (kinds.includes("scope")) {
    const wave = (phase: number) =>
      Array.from({ length: 512 }, (_, i) => {
        const x = (i / 512) * Math.PI * 8;
        return (
          0.55 * Math.sin(x + phase) * (0.6 + 0.4 * Math.sin(t * 2)) +
          0.25 * Math.sin(x * 3.1 + t * 4 + phase)
        );
      });
    frame.scope = { left: wave(0), right: wave(0.5) };
  }
  if (kinds.includes("stereo"))
    frame.stereo = Array.from({ length: 2048 }, (_, i) => {
      const k = Math.floor(i / 2);
      // Correlated mid with a little uncorrelated side, like a typical stereo mix.
      const noise = (n: number) => {
        const x = Math.sin(n * 12.9898 + t * 78.233) * 43758.5453;
        return x - Math.floor(x) - 0.5;
      };
      const mid = (Math.sin(k * 0.37 + t * 9) * 0.6 + noise(k) * 0.5) * (0.6 + 0.3 * b);
      const side = noise(k + 4096) * 0.45 * (0.3 + Math.abs(mid));
      return (i % 2 ? mid - side : mid + side) / Math.SQRT2;
    });
  if (kinds.includes("glow"))
    frame.glow = { loudness: clamp(0.6 + 0.3 * Math.sin(t * 0.4) + 0.1 * b, 0, 1), bass: b };
  return frame;
}

/** A frame source driven by `requestAnimationFrame`, throttled to the asked rate. */
export const simulatedVisualizer: VisualizerSource = createVisualizerHub((kinds, fps, onFrame) => {
  let raf = 0;
  let last = 0;
  const start = performance.now();
  const tick = (now: number) => {
    if (now - last >= 1000 / fps - 1) {
      last = now;
      onFrame(simulatedFrame((now - start) / 1000, kinds));
    }
    raf = requestAnimationFrame(tick);
  };
  raf = requestAnimationFrame(tick);
  return () => cancelAnimationFrame(raf);
});
