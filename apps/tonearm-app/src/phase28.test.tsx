import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AmbientCatalogue, AmbientMix, AmbientSettings, Track } from "./bridge";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args) as Promise<unknown>,
  convertFileSrc: (p: string) => p,
  Channel: class {
    onmessage: unknown = null;
  },
}));
const events = new Map<string, (e: { payload: unknown }) => void>();
vi.mock("@tauri-apps/api/event", () => ({
  listen: (name: string, cb: (e: { payload: unknown }) => void) => {
    events.set(name, cb);
    return Promise.resolve(() => undefined);
  },
}));
Object.defineProperty(window, "__TAURI_INTERNALS__", { value: {}, configurable: true });

const { AmbientMixer } = await import("./Ambient");
const { AmbientSounds } = await import("./AmbientSounds");
const { AmbientNowSettings } = await import("./AmbientNow");
const { resetAmbientCatalogue } = await import("./ambientHooks");
const cues = await import("./ambientCues");
const { editableOf, forgetPlain, plainOf } = await import("./ambientPlain");
const { forTarget } = await import("./useCastPlayer");
const { ExploreView } = await import("./ExploreView");

const noise = { colour: null, lowCutHz: 0, highCutHz: 0, width: 100, modulation: 0, period: 12 };
const defaults = {
  version: 2,
  quality: "auto",
  sampleRate: 96_000,
  bitDepth: 24,
  seed: 0,
  white: noise,
  pink: noise,
  brown: noise,
  ocean: {},
  rain: {},
  wind: {},
} as unknown as AmbientSettings;
const catalogue = {
  builtins: [],
  saved: [],
  soundscapes: [],
  timelines: [
    { name: "Storm", mix: { rain: 40, minutes: 2, timeline: [{ atSec: 60, mix: { wind: 30 } }] } },
  ],
  qualities: ["auto"],
  rates: [48_000],
  bitDepths: [24],
  defaults,
  sounds: [],
} as unknown as AmbientCatalogue;
const base: AmbientMix = { rain: 40, minutes: 2 };

let consent = { enabled: false, deviceLocation: false, sharedRooms: false };
let version = 1;
const calls = (cmd: string) => invoke.mock.calls.filter(([c]) => c === cmd).map(([, a]) => a);
function answer(over: Record<string, (args: never) => unknown> = {}) {
  invoke.mockImplementation(async (cmd: string, args: never) => {
    if (over[cmd]) return over[cmd](args);
    if (cmd === "ambient_get") return catalogue;
    if (cmd === "weather_consent") {
      const { next } = args as { next: typeof consent | null };
      if (next) {
        consent = next;
        version++;
      }
      return { version, consent, android: false, offline: false };
    }
    if (cmd === "weather_places")
      return [{ name: "Oslo", admin1: "Oslo", country: "Norway", latitude: 59.9, longitude: 10.7 }];
    if (cmd === "weather_mix")
      return {
        applied: true,
        mix: { ...(args as { mix: AmbientMix }).mix, wind: 77 },
        current: { weather_code: 61, wind_speed_10m: 31.4, precipitation: 1.2 },
      };
    if (cmd === "ambient_track") {
      const { preset } = args as { preset: { name: string; mix: AmbientMix } };
      return { id: preset.mix.wind === 77 ? -9 : -8, title: preset.name, ambient: preset.mix };
    }
    return null;
  });
}
afterEach(() => {
  cleanup();
  resetAmbientCatalogue();
  forgetPlain(-9);
  invoke.mockReset();
  consent = { enabled: false, deviceLocation: false, sharedRooms: false };
});

describe("timeline checks", () => {
  const cue = (atSec: number, fadeSec?: number, mix: AmbientMix = { rain: 1 }) => ({
    atSec,
    mix,
    ...(fadeSec !== undefined && { fadeSec }),
  });
  const wrong = (list: ReturnType<typeof cue>[], minutes = 2) =>
    cues.cueProblems(list, minutes, null).map(Boolean);

  it("reads and writes times", () => {
    expect(["1:35", "95", "1:01:40"].map(cues.parseClock)).toEqual([95, 95, 3700]);
    expect([95, 3700].map(cues.clock)).toEqual(["1:35", "1:01:40"]);
    expect(["", "1:75", "soon"].map(cues.parseClock)).toEqual([NaN, NaN, NaN]);
  });
  it("wants increasing times inside the length, fades that fit and something to hear", () => {
    expect(wrong([cue(40, 40), cue(95), cue(120, 25)])).toEqual([false, false, false]);
    expect(wrong([cue(0)])).toEqual([true]);
    expect(wrong([cue(40), cue(40)])).toEqual([false, true]);
    expect(wrong([cue(121)])).toEqual([true]);
    expect(wrong([cue(40, 41)])).toEqual([true]);
    expect(wrong([cue(40), cue(60, 21)])).toEqual([false, true]);
    expect(wrong([cue(40, 0)])).toEqual([true]);
    expect(wrong([cue(40, 1, {})])).toEqual([true]);
  });
  it("starts a new change from the one before, without a nested timeline", () => {
    const next = cues.nextCue({ ...base, timeline: [cue(1)] }, [], 2);
    expect(next).toEqual({ atSec: 60, fadeSec: 30, mix: base });
    expect(cues.nextCue(base, [cue(119)], 2)).toBeNull();
    expect(
      cues.nextCue(
        base,
        Array.from({ length: 24 }, (_, i) => cue(i + 1)),
        60,
      ),
    ).toBeNull();
  });
});

describe("timeline editor", () => {
  it("adds, retimes, checks and saves changes", async () => {
    answer({ ambient_save: () => [] });
    render(<AmbientMixer initial={{ name: "Window", mix: base }} onPlay={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: /^Timeline/ }));
    fireEvent.click(screen.getByRole("button", { name: "Add change" }));
    // Nothing changes until the new change is done.
    expect(screen.queryByRole("list", { name: "Changes" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Done", hidden: true }));
    const time = screen.getByLabelText<HTMLInputElement>("Change 1 is reached at");
    expect(time.value).toBe("1:00");
    fireEvent.change(time, { target: { value: "3:00" } });
    expect(screen.getByRole("alert").textContent).toContain("within the length, 2:00");
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Play" }).disabled).toBe(true);
    fireEvent.change(time, { target: { value: "1:30" } });
    fireEvent.change(screen.getByLabelText("Change 1 fade in seconds"), { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: "Save mix" }));
    await waitFor(() => expect(calls("ambient_save")).toHaveLength(1));
    const { preset } = calls("ambient_save")[0] as { preset: { mix: AmbientMix } };
    expect(preset.mix.timeline).toEqual([{ atSec: 90, mix: { rain: 40, minutes: 2 } }]);
  });

  it("offers timelines among saved mixes and keeps one while its start is edited", async () => {
    answer();
    const track = {
      id: -3,
      title: "Storm",
      ambient: catalogue.timelines?.[0]?.mix,
    } as unknown as Track;
    const open = vi.fn();
    render(
      <AmbientNowSettings
        track={track}
        local
        positionSec={30}
        onPlay={vi.fn()}
        onOpenMixer={open}
      />,
    );
    await screen.findByText(/Changing from Rain to Wind, 50%/);
    fireEvent.click(screen.getByRole("button", { name: "Open in mixer" }));
    expect(open).toHaveBeenCalledWith({
      name: "Storm",
      mix: expect.objectContaining({ timeline: track.ambient?.timeline }) as unknown,
    });
  });
});

async function turnOn() {
  fireEvent.click(await screen.findByRole("button", { name: /^Weather/ }));
  fireEvent.click(screen.getByLabelText(/^Use the weather/));
  fireEvent.change(await screen.findByLabelText("Town or city"), { target: { value: "Oslo" } });
  fireEvent.click(screen.getByRole("button", { name: "Search" }));
  fireEvent.click(await screen.findByRole("button", { name: "Oslo, Norway" }));
}

describe("weather", () => {
  it("asks for nothing until it's told to, then plays a copy and saves the original", async () => {
    answer({ ambient_save: () => [] });
    const onPlay = vi.fn();
    render(<AmbientMixer initial={{ name: "Window", mix: base }} onPlay={onPlay} />);
    await turnOn();
    expect(calls("weather_consent")).toContainEqual({
      next: { enabled: true, deviceLocation: false, sharedRooms: false },
    });
    expect(calls("weather_mix")).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "Check the weather" }));
    await screen.findByText(/Rain, wind 31 km\/h, 1.2 mm/);
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    await waitFor(() => expect(onPlay).toHaveBeenCalled());
    // The checked answer is still good, so Play doesn't ask again.
    expect(calls("weather_mix")).toHaveLength(1);
    expect((onPlay.mock.calls[0]?.[0] as Track[])[0]?.ambient?.wind).toBe(77);
    expect(plainOf(-9)).toEqual({ name: "Window", mix: base });
    fireEvent.click(screen.getByRole("button", { name: "Save mix" }));
    await waitFor(() =>
      expect(calls("ambient_save")).toEqual([{ preset: { name: "Window", mix: base } }]),
    );
    expect(JSON.stringify([calls("ambient_save"), { ...localStorage }])).not.toMatch(/Oslo|59\.9/);
  });

  it("doesn't reuse a forecast after session consent has been cleared", async () => {
    answer();
    const onPlay = vi.fn();
    render(<AmbientMixer initial={{ name: "Window", mix: base }} onPlay={onPlay} />);
    await turnOn();
    fireEvent.click(screen.getByRole("button", { name: "Check the weather" }));
    await screen.findByText(/Rain, wind 31 km\/h/);
    consent = { enabled: false, deviceLocation: false, sharedRooms: false };
    version++;
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    await waitFor(() => expect(onPlay).toHaveBeenCalled());
    expect((onPlay.mock.calls[0]?.[0] as Track[])[0]?.ambient).toEqual(base);
    expect(calls("weather_mix")).toHaveLength(1);
    expect(screen.queryByText(/Oslo/)).toBeNull();
  });

  it("doesn't start playback after leaving a pending weather check", async () => {
    let reply: (v: unknown) => void = () => undefined;
    answer({ weather_mix: () => new Promise((r) => (reply = r)) });
    const onPlay = vi.fn();
    const view = render(<AmbientMixer initial={{ name: "Window", mix: base }} onPlay={onPlay} />);
    await turnOn();
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    await waitFor(() => expect(calls("weather_mix")).toHaveLength(1));
    view.unmount();
    await act(async () => reply({ mix: base, applied: false, reason: "off" }));
    expect(onPlay).not.toHaveBeenCalled();
    expect(calls("ambient_track")).toHaveLength(0);
  });

  it("plays the plain mix on a receiver until that's allowed", async () => {
    answer();
    const onPlay = vi.fn();
    render(
      <AmbientMixer initial={{ name: "Window", mix: base }} castingTo="Kitchen" onPlay={onPlay} />,
    );
    await turnOn();
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    await screen.findByText(/isn’t allowed on Kitchen/);
    expect(calls("weather_mix")).toHaveLength(0);
    expect((onPlay.mock.calls[0]?.[0] as Track[])[0]?.ambient).toEqual(base);
    fireEvent.click(screen.getByLabelText(/^Allow on receivers/));
    await waitFor(() => expect(consent.sharedRooms).toBe(true));
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    await waitFor(() => expect(calls("weather_mix")).toHaveLength(1));
    expect(calls("weather_mix")[0]).toMatchObject({ request: { shared: true } });
  });

  it("drops an answer for a mix that changed, and still plays without a forecast", async () => {
    let reply: (v: unknown) => void = () => undefined;
    answer({ weather_mix: () => new Promise((r) => (reply = r)) });
    render(<AmbientMixer initial={{ name: "Window", mix: base }} onPlay={vi.fn()} />);
    await turnOn();
    fireEvent.click(screen.getByRole("button", { name: "Check the weather" }));
    await waitFor(() => expect(calls("weather_mix")).toHaveLength(1));
    fireEvent.change(screen.getByLabelText("Length in minutes"), { target: { value: "3" } });
    await act(async () =>
      reply({
        applied: true,
        mix: base,
        current: { weather_code: 0, wind_speed_10m: 1, precipitation: 0 },
      }),
    );
    expect(screen.queryByText(/km\/h/)).toBeNull();
    answer({ weather_mix: () => ({ applied: false, mix: base, reason: "forecastUnavailable" }) });
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    await screen.findByText(/Playing without the weather. The forecast isn’t available/);
  });

  it("forgets the place when it's turned off", async () => {
    answer();
    render(<AmbientMixer initial={{ name: "Window", mix: base }} onPlay={vi.fn()} />);
    await turnOn();
    fireEvent.click(screen.getByLabelText(/^Use the weather/));
    await waitFor(() => expect(screen.queryByText(/Oslo/)).toBeNull());
    fireEvent.click(screen.getByLabelText(/^Use the weather/));
    await screen.findByLabelText("Town or city");
    expect(screen.queryByText(/Oslo/)).toBeNull();
  });

  it("goes to a receiver as it was made, unless that's allowed", async () => {
    answer();
    const { rememberPlain } = await import("./ambientPlain");
    rememberPlain(-9, { name: "Window", mix: base });
    const track = { id: -9, title: "Window", ambient: { ...base, wind: 77 } } as unknown as Track;
    expect(editableOf(track)?.mix).toEqual(base);
    const target = { kind: "direct" } as Parameters<typeof forTarget>[0];
    expect((await forTarget(target, [track]))[0]?.ambient).toEqual(base);
    consent = { enabled: true, deviceLocation: false, sharedRooms: true };
    expect((await forTarget(target, [track]))[0]?.ambient?.wind).toBe(77);
    const hosted = { id: 42, title: track.title, provider: { ambient: track.ambient } } as Track;
    rememberPlain(42, { name: "Window", mix: base });
    expect(await forTarget(target, [hosted])).toEqual([hosted]);
    consent.sharedRooms = false;
    expect((await forTarget(target, [hosted]))[0]?.ambient).toEqual(base);
    forgetPlain(42);
  });
});

describe("explore", () => {
  it("plays an artist's tracks in album order from the right library", async () => {
    invoke.mockImplementation(async (cmd: string, args: { path: string }) =>
      cmd === "local_get" ? { id: Number(args.path.split("/")[1]) } : null,
    );
    const point = {
      artistId: -1,
      artist: "Tove",
      trackCount: 2,
      trackId: -5,
      artworkId: null,
      personId: null,
      beginArea: null,
      areaHint: null,
      countryHint: null,
      origin: null,
    };
    const map = vi.fn(async (q: { artistId?: number }) => ({
      total: 1,
      unknown: 1,
      items: [point],
      ...(q.artistId && { trackIds: [-5, -4] }),
    }));
    const onPlay = vi.fn();
    render(
      <ExploreView
        api={{ map } as unknown as Parameters<typeof ExploreView>[0]["api"]}
        device
        kind="map"
        narrow={false}
        onKind={vi.fn()}
        onPlay={onPlay}
        onArtist={vi.fn()}
        onPerson={vi.fn()}
      />,
    );
    const list = await screen.findByRole("list", { name: "Artists" });
    fireEvent.click(within(list).getByRole("button", { name: "Play Tove" }));
    await waitFor(() => expect(onPlay).toHaveBeenCalledWith([{ id: -5 }, { id: -4 }], 0));
  });
});

describe("weather outside", () => {
  const sky = { code: 61, temperature: 8.6, precipitation: 1, wind: 12, gusts: 20 };
  const hour = Date.now() + 3_600_000;
  const status = {
    id: -9,
    listening: "outside",
    device: false,
    part: "dusk",
    sky,
    checkedAt: Date.now(),
    failed: false,
    hours: [
      { at: hour, sky },
      { at: hour + 3_600_000, sky: { ...sky, code: 2 } },
    ],
  };
  const made = {
    track: { id: -9, title: "Weather outside", ambient: { ...base, wind: 77 } },
    plain: { name: "Weather outside", mix: base },
    status,
  };
  const sounds = (props: Partial<Parameters<typeof AmbientSounds>[0]> = {}) => {
    const onPlay = vi.fn();
    render(<AmbientSounds current={null} local onPlay={onPlay} onOpenMixer={vi.fn()} {...props} />);
    return onPlay;
  };

  // The card's dialog comes before the single sounds' own.
  const play = () =>
    screen.getAllByRole("button", { name: "Play", hidden: true })[0] as HTMLElement;

  it("asks first, then plays a day of the chosen town's weather", async () => {
    answer({ weather_live_start: () => made });
    const onPlay = sounds();
    fireEvent.click(await screen.findByRole("button", { name: /^Weather outside/ }));
    fireEvent.click(screen.getByLabelText("A town"));
    // Opening and choosing send nothing and allow nothing.
    expect(consent.enabled).toBe(false);
    expect(play()).toHaveProperty("disabled", true);
    fireEvent.change(screen.getByLabelText("Town or city"), { target: { value: "Oslo" } });
    fireEvent.click(screen.getByRole("button", { name: "Search", hidden: true }));
    fireEvent.click(await screen.findByRole("button", { name: /Oslo, Norway/, hidden: true }));
    fireEvent.click(screen.getByLabelText("By the window"));
    fireEvent.click(play());
    await waitFor(() => expect(onPlay).toHaveBeenCalled());
    expect(consent).toEqual({ enabled: true, deviceLocation: false, sharedRooms: false });
    expect(calls("weather_live_start")).toEqual([
      {
        request: { version, device: false, latitude: 59.9, longitude: 10.7, listening: "window" },
      },
    ]);
    expect((onPlay.mock.calls[0]?.[0] as Track[]).map((t) => t.id)).toEqual([-9, -9, -9, -9]);
    // Other outputs get the sound without the weather until that's allowed.
    expect(plainOf(-9)).toEqual(made.plain);
  });

  it("doesn't play after the dialog was closed while it was asking", async () => {
    let reply: (v: unknown) => void = () => undefined;
    answer({ weather_live_start: () => new Promise((r) => (reply = r)) });
    const onPlay = sounds();
    fireEvent.click(await screen.findByRole("button", { name: /^Weather outside/ }));
    Object.defineProperty(navigator, "geolocation", {
      configurable: true,
      value: {
        getCurrentPosition: (ok: (p: unknown) => void) =>
          ok({ coords: { latitude: 1, longitude: 2 } }),
      },
    });
    fireEvent.click(play());
    await waitFor(() => expect(calls("weather_live_start")).toHaveLength(1));
    expect(consent.deviceLocation).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Cancel", hidden: true }));
    await act(async () => reply(made));
    expect(onPlay).not.toHaveBeenCalled();
    expect(calls("weather_live_stop")).toHaveLength(1);
  });

  it("stays on this device", async () => {
    answer();
    sounds({ local: false, castingTo: "Kitchen" });
    fireEvent.click(await screen.findByRole("button", { name: /^Weather outside/ }));
    screen.getByText(/only on this device for now/);
    expect(play()).toHaveProperty("disabled", true);
  });

  it("shows what it follows in Now playing until it stops", async () => {
    answer({ weather_live_get: () => status });
    render(<AmbientNowSettings track={made.track as unknown as Track} local onPlay={vi.fn()} />);
    await screen.findByRole("heading", { name: "Rain · 9 °C · Dusk" });
    screen.getByText(/^Cloudy from about/);
    fireEvent.click(screen.getByRole("button", { name: "Check now" }));
    await screen.findByRole("button", { name: "Checking…" });
    await waitFor(() => expect(calls("weather_live_refresh")).toHaveLength(1));
    await act(async () => events.get("weather-live")?.({ payload: { ...status, failed: true } }));
    screen.getByText(/forecast isn’t available right now/);
    screen.getByRole("button", { name: "Check now" });
    fireEvent.click(screen.getByRole("button", { name: "Stop following" }));
    expect(calls("weather_live_stop")).toHaveLength(1);
    await act(async () => events.get("weather-live")?.({ payload: null }));
    expect(screen.queryByText(/^Cloudy from about/)).toBeNull();
  });
});
