/** Rendering primitives only. The view owns the canvas, media clock and visibility. */
import type { VisualizerFrame, VisualizerStyle } from "./types";
import type { DrawColors } from "./draw";

export type SpatialFrame = NonNullable<VisualizerFrame["spatial"]>;
/** A transient choice. Keep the saved regular style intact when entering spatial. */
export function spatialStyle(
  wantSpatial: boolean,
  previous: VisualizerStyle,
  frame: VisualizerFrame,
) {
  const s = frame.spatial;
  return wantSpatial &&
    frame.available &&
    s &&
    s.speakers.length === (s.layout === "7.1" ? 8 : 6) &&
    s.peak.length === s.speakers.length &&
    s.rms.length === s.speakers.length
    ? "spatial"
    : previous;
}

/** Clockwise degrees relative to the listener. LFE has no physical angle. */
export function spatialChannels(s: SpatialFrame) {
  const rear = s.layout === "7.1" ? 150 : 110;
  const placement: Record<string, number | null> = {
    FL: -30,
    FR: 30,
    FC: 0,
    LFE: null,
    BL: -rear,
    BR: rear,
    SL: -90,
    SR: 90,
  };
  return s.speakers.map((name, i) => ({
    name,
    azimuth: placement[name] ?? null,
    rms: s.rms[i] ?? -120,
    peak: s.peak[i] ?? -120,
  }));
}

export interface VinylClock {
  positionMs: number;
  durationMs: number;
  playing: boolean;
  reducedMotion?: boolean;
  lowPower?: boolean;
}

/** The record and stylus derive from one playback position. Pauses freeze the
 * platter, seeking and repeat realign it, and live audio holds the outer groove. */
export function vinylPose(clock: VinylClock) {
  const ms = Number.isFinite(clock.positionMs) ? Math.max(0, clock.positionMs) : 0;
  const position = clock.durationMs > 0 ? Math.min(ms, clock.durationMs) : ms;
  const progress = clock.durationMs > 0 ? position / clock.durationMs : 0;
  const still = clock.reducedMotion || clock.lowPower;
  // Intersect the stylus arc with the playing groove, in record diameters.
  const groove = 0.44 - 0.25 * progress;
  const pivot = Math.hypot(0.505, 0.415);
  const reach = Math.hypot(0.026, 0.61);
  const armRadians =
    Math.atan2(0.505, 0.415) -
    Math.atan2(0.026, 0.61) -
    Math.acos((pivot * pivot + reach * reach - groove * groove) / (2 * pivot * reach));
  return {
    progress,
    radians: still ? 0 : ((position % 1800) / 1800) * 2 * Math.PI,
    armRadians,
    animate: clock.playing && !still,
  };
}

/** Normalized artwork and platter geometry. Use an already decoded image from
 * the player. A missing image or low power mode needs no extra image request. */
export function drawVinyl(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  sleeve: CanvasImageSource | null,
  clock: VinylClock,
  colors: Pick<DrawColors, "art" | "muted" | "text" | "line"> & { base: string },
) {
  const pose = vinylPose(clock);
  const size = Math.min(width / 1.53, height);
  if (size <= 0) return;
  ctx.save();
  ctx.clearRect(0, 0, width, height);
  ctx.translate((width - size * 1.53) / 2, (height - size) / 2);
  ctx.scale(size, size);
  ctx.fillStyle = colors.art;
  ctx.fillRect(0, 0.06, 0.88, 0.88);
  if (sleeve) ctx.drawImage(sleeve, 0, 0.06, 0.88, 0.88);
  const circle = (r: number, fill: string) => {
    ctx.beginPath();
    ctx.arc(0, 0, r, 0, 2 * Math.PI);
    ctx.fillStyle = fill;
    ctx.fill();
  };
  ctx.save();
  ctx.translate(0.955, 0.5);
  ctx.rotate(pose.radians);
  circle(0.474, colors.base);
  ctx.strokeStyle = colors.muted;
  ctx.lineWidth = 0.002;
  ctx.globalAlpha = 0.34;
  for (let r = 0.46; r > 0.17; r -= clock.lowPower ? 0.065 : 0.012) {
    ctx.beginPath();
    ctx.arc(0, 0, r, 0, 2 * Math.PI);
    ctx.stroke();
  }
  ctx.globalAlpha = 0.12;
  ctx.fillStyle = colors.text;
  for (const a of [0, Math.PI]) {
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.arc(0, 0, 0.465, a + 0.2, a + 0.5);
    ctx.fill();
  }
  ctx.globalAlpha = 1;
  circle(0.15, colors.art);
  if (sleeve && !clock.lowPower) {
    ctx.save();
    ctx.clip();
    ctx.drawImage(sleeve, -0.15, -0.15, 0.3, 0.3);
    ctx.restore();
  }
  circle(0.012, colors.base);
  ctx.restore();
  ctx.translate(1.46, 0.085);
  ctx.rotate(pose.armRadians);
  ctx.lineWidth = 0.018;
  ctx.strokeStyle = colors.text;
  ctx.beginPath();
  ctx.moveTo(0, 0);
  ctx.lineTo(0, 0.53);
  ctx.lineTo(-0.027, 0.58);
  ctx.stroke();
  ctx.fillStyle = colors.art;
  ctx.fillRect(-0.05, 0.548, 0.048, 0.072);
  circle(0.052, colors.muted);
  circle(0.028, colors.text);
  ctx.restore();
}
