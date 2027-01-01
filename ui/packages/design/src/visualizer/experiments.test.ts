import { expect, it } from "vitest";
import { spatialStyle, spatialChannels, vinylPose, type SpatialFrame } from "./experiments";
import { createVisualizerHub } from "./hub";

it("keeps the previous choice when returning to stereo", () => {
  const spatial: SpatialFrame = {
    layout: "5.1",
    speakers: ["FL", "FR", "FC", "LFE", "BL", "BR"],
    rms: Array(6).fill(-10),
    peak: Array(6).fill(-6),
  };
  const previous = "scope-waveform";
  expect(spatialStyle(true, previous, { available: true, spatial })).toBe("spatial");
  expect(spatialStyle(true, previous, { available: true })).toBe(previous);
  expect(spatialStyle(true, previous, { available: false, spatial })).toBe(previous);
  expect(spatialChannels(spatial).map((c) => c.azimuth)).toEqual([-30, 30, 0, null, -110, 110]);
  const seen: string[][] = [];
  const hub = createVisualizerHub((kinds) => {
    seen.push(kinds);
    return () => {};
  });
  hub.subscribe(["spatial"], 10, () => {})();
  expect(seen).toEqual([["spatial"]]);
});
it("links the stylus to seeks without spinning in reduced motion", () => {
  const start = { positionMs: 0, durationMs: 7200, playing: true };
  const half = vinylPose({ ...start, positionMs: 900 });
  expect(half.radians).toBeCloseTo(Math.PI);
  expect(half.armRadians).toBeGreaterThan(vinylPose(start).armRadians);
  expect(vinylPose({ ...start, positionMs: 900, playing: false })).toMatchObject({
    animate: false,
    radians: half.radians,
  });
  expect(vinylPose({ ...start, positionMs: 900, reducedMotion: true })).toMatchObject({
    animate: false,
    radians: 0,
  });
  expect(vinylPose({ ...start, lowPower: true }).animate).toBe(false);
  expect(vinylPose({ ...start, positionMs: 1e6 }).progress).toBe(1);
});
