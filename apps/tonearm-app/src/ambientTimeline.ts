/** Editing helpers. Keep location, consent and the unmodified mix separate. */
import { invoke } from "@tauri-apps/api/core";
import type { PlaceHit } from "@tonearm/design";
import type { AmbientKeyframe, AmbientMix } from "./bridge";

export const MAX_CHANGES = 24;

export function destination(mix: AmbientMix): AmbientKeyframe["mix"] {
  const snapshot = structuredClone(mix);
  delete snapshot.timeline;
  return snapshot;
}

/** Seconds are positions in the track, independent of the playback device. */
export function timelineAt(mix: AmbientMix, positionSec: number) {
  const changes = mix.timeline ?? [];
  const index = changes.findIndex((cue) => cue.atSec > positionSec);
  const completed = index === -1 ? changes.length : index;
  const previous = changes[completed - 1];
  const next = changes[completed];
  const from = previous?.mix ?? mix;
  if (!next) return { completed, from, next: null, progress: 0 };
  const start = next.fadeSec === undefined ? (previous?.atSec ?? 0) : next.atSec - next.fadeSec;
  const t = Math.min(1, Math.max(0, (positionSec - start) / Math.max(1, next.atSec - start)));
  return { completed, from, next, progress: t * t * (3 - 2 * t) };
}

export interface WeatherConsent {
  enabled: boolean;
  deviceLocation: boolean;
  sharedRooms: boolean;
}
interface WeatherState {
  version: number;
  android: boolean;
  offline: boolean;
  consent: WeatherConsent;
}
type Location = "device" | Pick<PlaceHit, "latitude" | "longitude">;
type WeatherMix =
  | {
      mix: AmbientMix;
      applied: true;
      current: { weather_code: number; wind_speed_10m: number; precipitation: number };
    }
  | {
      mix: AmbientMix;
      applied: false;
      reason: "off" | "consentOrOffline" | "locationUnavailable" | "forecastUnavailable";
    };

function desktopLocation() {
  return new Promise<GeolocationCoordinates | null>((resolve) => {
    if (!navigator.geolocation) {
      resolve(null);
      return;
    }
    navigator.geolocation.getCurrentPosition(
      ({ coords }) => resolve(coords),
      () => resolve(null),
      { enableHighAccuracy: false, timeout: 10000, maximumAge: 300000 },
    );
  });
}

const consent = (next?: WeatherConsent) =>
  invoke<WeatherState>("weather_consent", { next: next ?? null });
/** Call only on an explicit request to resolve a mix. The result is a snapshot
 * and continues to play without polling for the location again. */
async function resolve(
  mix: AmbientMix,
  location: Location,
  options: { strength: number; shared: boolean },
): Promise<WeatherMix> {
  if (options.strength === 0) return { mix, applied: false, reason: "off" };
  const s = await consent();
  const device = location === "device";
  if (
    s.offline ||
    !s.consent.enabled ||
    (device && !s.consent.deviceLocation) ||
    (options.shared && !s.consent.sharedRooms)
  )
    return { mix, applied: false, reason: "consentOrOffline" };
  const point =
    location === "device"
      ? s.android
        ? null
        : await desktopLocation().catch(() => null)
      : location;
  if (!s.android && !point) return { mix, applied: false, reason: "locationUnavailable" };
  const request = {
    version: s.version,
    device,
    shared: options.shared,
    strength: options.strength,
    latitude: point?.latitude ?? null,
    longitude: point?.longitude ?? null,
  };
  return invoke<WeatherMix>("weather_mix", { request, mix });
}
export const weather = {
  consent,
  revoke: () => consent({ enabled: false, deviceLocation: false, sharedRooms: false }),
  places: async (query: string) => {
    const { version } = await consent();
    return invoke<PlaceHit[]>("weather_places", { query, version });
  },
  resolve,
};
