import { beforeEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import type { AmbientSettings } from "./bridge";
import { destination, timelineAt, weather } from "./ambientTimeline";
import { chosenSeed, newSeed, sameMix } from "./ambientMix";
import { makeDiscoveryApi } from "./discovery";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
beforeEach(() => vi.resetAllMocks());
const mix = { rain: 25, timeline: [{ atSec: 15, fadeSec: 10, mix: { ocean: 80 } }] };
it("preserves timeline identity, holds and seek positions", () => {
  expect(sameMix(mix, { rain: 25 }, null)).toBe(false);
  expect(destination(mix)).toEqual({ rain: 25 });
  expect(timelineAt(mix, 2).progress).toBe(0);
  expect(timelineAt(mix, 10).progress).toBe(0.5);
  expect(timelineAt(mix, 15)).toMatchObject({ completed: 1, next: null, from: { ocean: 80 } });
});
it("never asks for device location for rooms without separate consent", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({
    version: 1,
    android: true,
    consent: { enabled: true, deviceLocation: true, sharedRooms: false },
  });
  expect(await weather.resolve(mix, "device", { strength: 50, shared: true })).toMatchObject({
    applied: false,
    mix,
  });
  expect(invoke).toHaveBeenCalledTimes(1);
});
it("passes only coordinates to the native weather query for a chosen place", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({
    version: 2,
    android: false,
    consent: { enabled: true, deviceLocation: false, sharedRooms: false },
  });
  const place = { name: "Berlin", latitude: 52.52, longitude: 13.41 };
  await weather.resolve(mix, place, { strength: 80, shared: false });
  expect(invoke).toHaveBeenLastCalledWith("weather_mix", {
    mix,
    request: {
      version: 2,
      device: false,
      latitude: 52.52,
      longitude: 13.41,
      strength: 80,
      shared: false,
    },
  });
});
it("keeps negative identifiers for device exploration", async () => {
  const send = vi.fn();
  const api = makeDiscoveryApi(send);
  await api.map({ artistId: -3 });
  await api.universe({ trackId: -4 });
  await api.setOrigin({ artistId: -3, artist: "Artist", origin: null });
  expect(send.mock.calls).toEqual([
    ["POST", "discovery/map", { artistId: -3 }],
    ["POST", "discovery/universe", { trackId: -4 }],
    ["PUT", "discovery/origin", { artistId: -3, artist: "Artist", origin: null }],
  ]);
});
it("falls back to the untouched recipe after a denied desktop location request", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({
    version: 3,
    android: false,
    consent: { enabled: true, deviceLocation: true, sharedRooms: false },
  });
  const getCurrentPosition = vi.fn((_ok, deny) => deny());
  vi.stubGlobal("navigator", { geolocation: { getCurrentPosition } });
  try {
    expect(await weather.resolve(mix, "device", { strength: 50, shared: false })).toEqual({
      applied: false,
      reason: "locationUnavailable",
      mix,
    });
    expect(getCurrentPosition).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledTimes(1);
  } finally {
    vi.unstubAllGlobals();
  }
});

it("ignores the variation a play picked, but not one someone chose", () => {
  const take = (seed: number) => {
    const settings = { seed } as unknown as AmbientSettings;
    return { ocean: 50, settings, timeline: [{ atSec: 9, mix: { rain: 5, settings } }] };
  };
  expect(sameMix(take(0), take(7), null)).toBe(true);
  expect(sameMix(take(0), take(94), null)).toBe(false);
  expect(chosenSeed(16)).toBe(0);
  expect(chosenSeed(94)).toBe(94);
  // The button always picks a variation that stays.
  expect(newSeed(0, () => 5)).toBeGreaterThan(16);
  expect(newSeed(22, () => 5)).not.toBe(22);
});
