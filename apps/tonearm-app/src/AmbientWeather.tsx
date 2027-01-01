/**
 * Mixer → Weather: the real weather can change a mix for one play. Off until it's turned on,
 * asked for only on Search, Check the weather and Play, and forgotten with the session. The
 * place stays in this component: never in a mix, a name, storage or a message.
 */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { CloudSun, LocateFixed, Search } from "lucide-react";
import { Button, Checkbox, TextField, type PlaceHit } from "@tonearm/design";
import { errorText, type AmbientMix } from "./bridge";
import { canonical } from "./ambientMix";
import { weather, type WeatherConsent } from "./ambientTimeline";
import { Amount } from "./AmbientControls";
import { SceneGroup } from "./AmbientScene";
import { useOpenLink } from "./links";

type Info = Awaited<ReturnType<typeof weather.consent>>;
type Place = PlaceHit | "device";
type Result = Awaited<ReturnType<typeof weather.resolve>>;
type Applied = Extract<Result, { applied: true }>;
type Reason = Exclude<Result, Applied>["reason"];

/** The forecast is hourly; an answer this old is asked for again. */
const FRESH_MS = 10 * 60_000;
const OFF: WeatherConsent = { enabled: false, deviceLocation: false, sharedRooms: false };

export const placeText = (p: PlaceHit) =>
  [p.name, p.admin1 !== p.name && p.admin1, p.country].filter(Boolean).join(", ");

/** WMO weather codes, in words. */
export function skyText(code: number): string {
  if (code === 0) return "Clear";
  if (code <= 3) return "Cloudy";
  if (code <= 48) return "Fog";
  if (code <= 57) return "Drizzle";
  if (code <= 67 || (code >= 80 && code <= 82)) return "Rain";
  if (code <= 77 || code === 85 || code === 86) return "Snow";
  return code >= 95 ? "Thunderstorm" : "Cloudy";
}

const why: Record<Reason, string> = {
  off: "The strength is 0, so the weather changes nothing.",
  consentOrOffline: "The weather isn’t allowed here, or the app is offline.",
  locationUnavailable: "This device didn’t give a location. Search for a place instead.",
  forecastUnavailable: "The forecast isn’t available right now.",
};

export interface Prepared {
  mix: AmbientMix;
  /** The weather is in `mix`. */
  changed: boolean;
  /** Why it isn't, when it was asked for. */
  note?: string;
}

/**
 * The weather for one mixer. `shared` is true for receivers, rooms and other players, which
 * need their own permission even for a chosen place.
 */
export function useWeather(base: AmbientMix | null, shared: boolean, output: string | null) {
  // Null until the app answers; false without the native commands.
  const [info, setInfo] = useState<Info | null | false>(null);
  const [place, setPlace] = useState<Place | null>(null);
  const [strength, setStrength] = useState(65);
  const [result, setResult] = useState<{ key: string; at: number; value: Result } | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    // Reads the switches from this app; nothing leaves the device.
    weather.consent().then(
      (next) => live && setInfo(next?.consent ? next : false),
      () => live && setInfo(false),
    );
    return () => {
      live = false;
    };
  }, []);
  const consent = info ? info.consent : OFF;
  const allowed = consent.enabled && (!shared || consent.sharedRooms);
  const active = allowed && !!place && strength > 0;
  const targetKey = canonical({ base, shared, output });
  const keyOf = (mix: AmbientMix) =>
    canonical({
      mix,
      strength,
      shared,
      output,
      place: place === "device" || !place ? place : [place.latitude, place.longitude],
      version: info ? info.version : null,
    });
  const key = base ? keyOf(base) : "";
  const latest = useRef({ key, targetKey, live: true });
  useLayoutEffect(() => {
    latest.current.key = key;
    latest.current.targetKey = targetKey;
  }, [key, targetKey]);
  useLayoutEffect(() => {
    const now = latest.current;
    now.live = true;
    return () => {
      now.live = false;
    };
  }, []);
  const current = result?.key === key ? result : null;

  /** Asks for the weather. An answer for a mix, place or output that changed is dropped. */
  const check = async (mix: AmbientMix): Promise<Result | null> => {
    if (!place) return null;
    const asked = keyOf(mix);
    setBusy(true);
    try {
      const value = await weather.resolve(mix, place, { strength, shared });
      if (!latest.current.live || latest.current.key !== asked) return null;
      setResult({ key: asked, at: Date.now(), value });
      if (!value.applied && value.reason === "consentOrOffline")
        // Signing in or out clears the permission.
        void weather.consent().then(setInfo, () => undefined);
      return value;
    } finally {
      if (latest.current.live) setBusy(false);
    }
  };

  return {
    info,
    consent,
    place,
    strength,
    busy,
    active,
    current: current?.value ?? null,
    isCurrent: (changed: boolean) =>
      latest.current.live &&
      (changed ? latest.current.key === key : latest.current.targetKey === targetKey),
    /** The checked mix, for live preview; null when it's out of date. */
    preview: active && current?.value.applied ? current.value.mix : null,
    check: () => (base ? check(base) : Promise.resolve(null)),
    setStrength,
    choose: setPlace,
    allow: async (next: WeatherConsent) => {
      if (!next.enabled) setPlace(null);
      else if (!next.deviceLocation) setPlace((p) => (p === "device" ? null : p));
      setResult(null);
      setInfo(await (next.enabled ? weather.consent(next) : weather.revoke()));
    },
    /** What to play now. Always playable: the plain mix when the weather can't be used. */
    prepare: async (mix: AmbientMix): Promise<Prepared> => {
      if (consent.enabled && place && strength > 0 && !allowed)
        return {
          mix,
          changed: false,
          note: `Playing without the weather: it isn’t allowed on ${output ?? "shared outputs"}.`,
        };
      if (!active) return { mix, changed: false };
      const known = result?.key === keyOf(mix) && Date.now() - result.at < FRESH_MS ? result : null;
      // Never reuse a forecast after sign-out, a change to consent in another
      // window, or entering offline mode. A failed check is safe to retry.
      if (known?.value.applied) {
        const now = await weather.consent().catch(() => null);
        if (!info || !now || now.offline || now.version !== info.version) {
          if (latest.current.live && latest.current.key === key) {
            setResult(null);
            if (now) setInfo(now);
            if (!now || !info || now.version !== info.version) setPlace(null);
          }
          return { mix, changed: false, note: why.consentOrOffline };
        }
        return { mix: known.value.mix, changed: true };
      }
      const value = await check(mix).catch(() => null);
      if (value?.applied) return { mix: value.mix, changed: true };
      return {
        mix,
        changed: false,
        note: `Playing without the weather. ${value ? why[value.reason] : "Something changed while it was being checked."}`,
      };
    },
  };
}
export type Weather = ReturnType<typeof useWeather>;

export function WeatherPanel({
  weather: w,
  output,
  shared,
  playable,
  onTakeOut,
}: {
  weather: Weather;
  /** Where Play goes, when it isn't this device. */
  output: string | null;
  shared: boolean;
  playable: boolean;
  /** Takes the weather out of the sound playing now; left out when it isn't in it. */
  onTakeOut?: (() => void) | undefined;
}) {
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<PlaceHit[] | null>(null);
  const [searching, setSearching] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const asked = useRef(0);
  const open = useOpenLink();
  if (!w.info) return null;
  const { consent, place, current } = w;
  const term = query.trim();
  const longEnough = term.length >= 2 && term.length <= 100;
  const allow = (change: Partial<WeatherConsent>) => {
    asked.current++;
    setSearching(false);
    setError(null);
    if (change.enabled === false) {
      setFound(null);
      setQuery("");
    }
    w.allow({ ...consent, ...change }).catch((e: unknown) => setError(errorText(e)));
  };
  const search = () => {
    const mine = ++asked.current;
    setSearching(true);
    setError(null);
    weather
      .places(term)
      .then(
        (places) => mine === asked.current && setFound(places),
        (e: unknown) => mine === asked.current && setError(errorText(e)),
      )
      .finally(() => mine === asked.current && setSearching(false));
  };
  const choose = (next: Place) => {
    w.choose(next);
    setFound(null);
    setQuery("");
  };
  const link = (url: string, text: string) => (
    <button type="button" className="app-inline-link" onClick={() => open(url)}>
      {text}
    </button>
  );
  const detail = !consent.enabled
    ? "Off"
    : place
      ? place === "device"
        ? "Current location"
        : place.name
      : "No place yet";
  return (
    <SceneGroup label="Weather" detail={detail}>
      <p className="ta-tertiary app-ambient__note">
        The weather somewhere can make this mix’s wind, rain, thunder and snow louder. Searching
        sends the name you type to Open-Meteo. Checking, or playing with a place chosen, sends the
        place rounded to about 11 km. Nothing is sent before that, and the place isn’t saved.
      </p>
      <Checkbox
        label="Use the weather"
        hint="Until you turn it off, close the app or change servers."
        checked={consent.enabled}
        onChange={(e) =>
          allow({ enabled: e.target.checked, deviceLocation: false, sharedRooms: false })
        }
      />
      {onTakeOut && (
        <div className="app-weather__line">
          <span>The sound playing now has the weather in it.</span>
          <Button size="sm" onClick={onTakeOut}>
            Take it out
          </Button>
        </div>
      )}
      {consent.enabled && w.info.offline && (
        <p className="ta-secondary app-ambient__note">
          Offline mode is on, so the weather can’t be checked. The mix plays without it.
        </p>
      )}
      {consent.enabled && (
        <>
          {place && (
            <div className="app-weather__line">
              <span>
                Weather from{" "}
                <strong>{place === "device" ? "your current location" : placeText(place)}</strong>
              </span>
              <Button size="sm" variant="ghost" onClick={() => w.choose(null)}>
                Clear
              </Button>
            </div>
          )}
          <form
            className="app-weather__search"
            onSubmit={(e) => {
              e.preventDefault();
              if (longEnough) search();
            }}
          >
            <TextField
              label="Town or city"
              value={query}
              maxLength={100}
              autoComplete="off"
              onChange={(e) => setQuery(e.target.value)}
            />
            <Button
              type="submit"
              icon={<Search size={16} />}
              disabled={!longEnough || searching || w.info.offline}
            >
              {searching ? "Searching…" : "Search"}
            </Button>
          </form>
          {found && (
            <ul className="app-weather__places" aria-label="Places">
              {found.map((p, i) => (
                <li key={i}>
                  <Button variant="ghost" onClick={() => choose(p)}>
                    {placeText(p)}
                  </Button>
                </li>
              ))}
              {!found.length && <li className="ta-secondary">No place with that name.</li>}
            </ul>
          )}
          <Checkbox
            label="Allow this device’s location"
            hint="Reads an approximate location once, only when you check the weather or play."
            checked={consent.deviceLocation}
            onChange={(e) => allow({ deviceLocation: e.target.checked })}
          />
          {consent.deviceLocation && place !== "device" && (
            <div className="app-ambient__actions">
              <Button size="sm" icon={<LocateFixed size={16} />} onClick={() => choose("device")}>
                Use current location
              </Button>
            </div>
          )}
          <Checkbox
            label="Allow on receivers, rooms and other players"
            hint="Others there hear the weather of the place you chose."
            checked={consent.sharedRooms}
            onChange={(e) => allow({ sharedRooms: e.target.checked })}
          />
          <Amount label="Strength" unit="%" value={w.strength} onChange={w.setStrength} />
          <div className="app-ambient__actions">
            <Button
              size="sm"
              icon={<CloudSun size={16} />}
              disabled={!w.active || w.busy || !playable || w.info.offline}
              onClick={() => {
                setError(null);
                w.check().catch((e: unknown) => setError(errorText(e)));
              }}
            >
              {w.busy ? "Checking…" : "Check the weather"}
            </Button>
          </div>
          <p className="ta-secondary app-ambient__note" role="status">
            {shared && !consent.sharedRooms
              ? `${output ?? "This output"} plays the mix without the weather until you allow it there.`
              : current?.applied
                ? `${skyText(current.current.weather_code)}, wind ${Math.round(current.current.wind_speed_10m)} km/h, ${current.current.precipitation.toFixed(1)} mm of rain or snow this hour. It’s in the mix when you press Play and in live preview.`
                : current
                  ? `${why[current.reason]} The mix plays without it.`
                  : place
                    ? "Play checks the weather first."
                    : "Choose a place. Until then the mix plays as it is."}
          </p>
          <p className="ta-tertiary app-ambient__note">
            Weather data by {link("https://open-meteo.com/", "Open-Meteo")}, places from{" "}
            {link("https://www.geonames.org/", "GeoNames")}.
          </p>
        </>
      )}
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
    </SceneGroup>
  );
}
