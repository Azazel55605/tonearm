import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  AmbientCatalogue,
  AmbientMix,
  AmbientPreset,
  AmbientSettings,
  SoundDefinition,
  Track,
} from "./bridge";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args) as Promise<unknown>,
  convertFileSrc: (p: string) => p,
  Channel: class {
    onmessage: unknown = null;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => undefined) }));
Object.defineProperty(window, "__TAURI_INTERNALS__", { value: {}, configurable: true });

const { AmbientMixer, AmbientPanel } = await import("./Ambient");
const { AmbientNowSettings } = await import("./AmbientNow");
const { resetAmbientCatalogue, setApplied } = await import("./ambientHooks");
const mixLogic = await import("./ambientMix");
const { ambientCover, ambientLayers, ambientScene, ambientWeights } = await import("./ambientArt");
const { MovingCover } = await import("./MovingCover");
const { keepAmbientScreen, prefersAmbientScreen, SCREEN_CONTROLS_HIDE_MS, useQuiet } =
  await import("./AmbientScreen");
const { trackArt } = await import("./bridge");

afterEach(() => {
  cleanup();
  resetAmbientCatalogue();
  setApplied(-3, null);
  invoke.mockReset();
  vi.useRealTimers();
});

const noise = { colour: null, lowCutHz: 0, highCutHz: 0, width: 100, modulation: 0, period: 12 };
const defaults: AmbientSettings = {
  version: 2,
  quality: "auto",
  sampleRate: 96_000,
  bitDepth: 24,
  seed: 0,
  white: noise,
  pink: noise,
  brown: noise,
  ocean: {
    interval: 10,
    duration: 9,
    strength: 58,
    irregularity: 36,
    foam: 45,
    undertow: 48,
    distance: 24,
    movement: 35,
  },
  rain: {
    intensity: 54,
    dropSize: 42,
    variation: 30,
    surface: "water",
    droplets: 46,
    drips: 0,
    dripInterval: 8,
    distance: 22,
    thunder: 0,
  },
  wind: {
    strength: 38,
    gustStrength: 65,
    interval: 9,
    duration: 6,
    swell: 56,
    turbulence: 30,
    whistling: 0,
    movement: 32,
    environment: "open",
  },
};
const amount = (key: string, label: string, min = 0, max = 100, unit = "%") => ({
  kind: "amount" as const,
  key,
  label,
  min,
  max,
  unit,
});
const sounds: SoundDefinition[] = [
  {
    id: "fireplace",
    name: "Fireplace",
    category: "nature",
    headphones: false,
    defaults: { level: 58, wood: "oak", crackle: 40 },
    controls: [
      {
        kind: "choice",
        key: "wood",
        label: "Wood",
        options: [
          ["oak", "Oak"],
          ["birch", "Birch"],
        ],
      },
      amount("crackle", "Crackle"),
    ],
    presets: [
      { name: "Hearth", values: { level: 58, wood: "oak", crackle: 30 } },
      { name: "Campfire", values: { level: 58, wood: "birch", crackle: 70 } },
      { name: "Embers", values: { level: 58, wood: "oak", crackle: 5 } },
    ],
  },
  {
    id: "forest",
    name: "Forest",
    category: "nature",
    headphones: false,
    defaults: { level: 52, time: "day", birds: 40 },
    controls: [
      {
        kind: "choice",
        key: "time",
        label: "Time of day",
        options: [
          ["day", "Day"],
          ["dawn", "Dawn"],
          ["dusk", "Dusk"],
        ],
      },
      amount("birds", "Birds"),
    ],
    presets: [
      { name: "Dawn chorus", values: { level: 52, time: "dawn", birds: 85 } },
      { name: "Still afternoon", values: { level: 52, time: "day", birds: 10 } },
      { name: "Dusk", values: { level: 52, time: "dusk", birds: 18 } },
    ],
  },
  {
    id: "vinyl",
    name: "Vinyl",
    category: "everyday",
    headphones: false,
    defaults: { level: 66, crackle: 50, speed: "33" },
    controls: [
      amount("crackle", "Crackle"),
      {
        kind: "choice",
        key: "speed",
        label: "Record speed (rpm)",
        options: [
          ["33", "33⅓"],
          ["45", "45"],
          ["78", "78"],
        ],
      },
    ],
    presets: [
      { name: "Fresh pressing", values: { level: 66, crackle: 10, speed: "33" } },
      { name: "Old single", values: { level: 66, crackle: 72, speed: "45" } },
      { name: "Shellac", values: { level: 66, crackle: 87, speed: "78" } },
    ],
  },
  {
    id: "binaural",
    name: "Binaural beats",
    category: "synthetic",
    headphones: true,
    defaults: { level: 49, carrier: 220, beat: 6 },
    controls: [
      amount("carrier", "Left ear frequency", 80, 800, "Hz"),
      amount("beat", "Beat", 1, 40, "Hz"),
    ],
    presets: [
      { name: "Slow beat", values: { level: 49, carrier: 160, beat: 3 } },
      { name: "Even beat", values: { level: 49, carrier: 240, beat: 8 } },
      { name: "Fast beat", values: { level: 49, carrier: 300, beat: 16 } },
    ],
  },
];
const glass = { surface: "window" as const, drips: 48, dripInterval: 7 };
const layerPresets = {
  white: [],
  pink: [],
  brown: [],
  ocean: [],
  rain: [
    {
      name: "Drizzle on leaves",
      mix: { rain: 40, settings: { rain: { surface: "leaves" as const } } },
    },
    { name: "Rain on glass", mix: { rain: 55, settings: { rain: glass } } },
  ],
  wind: [],
};
/** What an app from before the new sounds reports. */
const older: AmbientCatalogue = {
  builtins: [{ name: "Ocean", mix: { ocean: 65, brown: 25, minutes: 90 } }],
  saved: [],
  defaults,
  layerPresets,
  rates: [44_100, 48_000, 96_000, 192_000],
  bitDepths: [16, 24, 32],
  qualities: ["auto", "standard", "high", "hiRes", "ultra", "custom"],
  mobile: false,
};
const catalogue: AmbientCatalogue = { ...older, sounds };
const cabin: AmbientPreset = {
  name: "Rainy cabin",
  mix: {
    rain: 30,
    settings: {
      layers: { fireplace: { level: 50 } },
      scene: {
        layout: "auto",
        room: "studio",
        positions: { rain: { azimuth: -70 }, fireplace: { azimuth: 35, distance: 23 } },
      },
    },
  },
};
const scapes: AmbientCatalogue = { ...catalogue, soundscapes: [cabin] };

function backend(
  cat: AmbientCatalogue = catalogue,
  extra: (cmd: string, args: Record<string, unknown>) => unknown = () => null,
) {
  let saved: AmbientPreset[] = [...cat.saved];
  invoke.mockImplementation((cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === "ambient_get") return Promise.resolve({ ...cat, saved });
    if (cmd === "ambient_inspect")
      return Promise.resolve({
        automatic: false,
        mobile: true,
        format: { sampleRate: 192_000, bitDepth: 24 },
        warning: "Higher quality uses more processing power.",
        server: {
          format: { sampleRate: 48_000, bitDepth: 16 },
          bitrateKbps: 1536,
          byteLength: 1_036_800_044,
          container: "wav",
        },
        receiver: { sampleRate: 48_000, bitDepth: 16 },
        headphonesRecommended: !!(args.mix as AmbientMix).settings?.layers?.binaural?.level,
      });
    if (cmd === "ambient_track")
      return Promise.resolve({ id: -9, title: "x", ambient: (args.preset as AmbientPreset).mix });
    if (cmd === "ambient_save") {
      const p = args.preset as AmbientPreset;
      saved = [...saved.filter((s) => s.name !== p.name), p];
      return Promise.resolve(saved);
    }
    return Promise.resolve(extra(cmd, args));
  });
}
const calls = (cmd: string) =>
  invoke.mock.calls.filter(([c]) => c === cmd).map(([, args]) => args as Record<string, unknown>);
const lastPlayed = () => (calls("ambient_track").at(-1)?.preset as AmbientPreset).mix;
const sheetTitled = (title: string) =>
  [...document.querySelectorAll("dialog")].find(
    (d) => d.querySelector("h2")?.textContent === title,
  ) as HTMLElement;
const button = (name: string | RegExp) => screen.getByRole("button", { name });

describe("sound catalogue", () => {
  it("lists the original six and the new sounds under three filters", () => {
    const all = mixLogic.soundsOf(catalogue);
    expect(new Set(all.map((s) => s.id)).size).toBe(all.length);
    const ids = (c: "nature" | "everyday" | "synthetic") =>
      mixLogic.findSounds(all, "", c).map((s) => s.id);
    expect(ids("nature")).toEqual(["ocean", "rain", "wind", "fireplace", "forest"]);
    expect(ids("everyday")).toEqual(["vinyl"]);
    expect(ids("synthetic")).toEqual(["white", "pink", "brown", "binaural"]);
    // Names and preset names, without minding case or accents.
    expect(mixLogic.findSounds(all, "DAWN", "all").map((s) => s.id)).toEqual(["forest"]);
    expect(mixLogic.findSounds(all, "glass", "all").map((s) => s.id)).toEqual(["rain"]);
    expect(mixLogic.findSounds(all, "fïre", "all").map((s) => s.id)).toEqual(["fireplace"]);
    // An older app only has the six.
    expect(mixLogic.soundsOf(older).map((s) => s.id)).toHaveLength(6);
  });

  it("stores new sounds in settings.layers with only changed values", () => {
    const full = mixLogic.complete(defaults, { layers: { forest: { time: "dusk" } } }, sounds);
    expect(full.layers.forest).toEqual({ level: 52, time: "dusk", birds: 40 });
    const settings = { ...full, seed: 37 };
    // A new sound alone plays, and the six stay at the root.
    const alone = mixLogic.mixOf(
      { fireplace: 55 },
      45,
      { ...defaults, layers: { fireplace: {} } },
      defaults,
      sounds,
    );
    expect(alone).toEqual({
      minutes: 45,
      settings: { ...defaults, layers: { fireplace: { level: 55 } } },
    });
    expect(mixLogic.totalLevel(alone)).toBe(55);
    const mixed = mixLogic.mixOf({ wind: 15, forest: 30 }, 45, settings, defaults, sounds);
    expect(mixed.wind).toBe(15);
    expect(mixed.settings?.seed).toBe(37);
    expect(mixed.settings?.layers).toEqual({ forest: { level: 30, time: "dusk" } });
    // A muted sound stays with its controls; a removed one is gone.
    const muted = mixLogic.mixOf(
      { forest: 0 },
      45,
      { ...settings, layers: { forest: { time: "dusk", birds: 40 }, fireplace: { crackle: 9 } } },
      defaults,
      sounds,
    );
    expect(muted.settings?.layers).toEqual({ forest: { level: 0, time: "dusk" } });
    // Round trip: the same rows come back, in order.
    expect(mixLogic.levelsOf(mixed, defaults, sounds)).toEqual({ wind: 15, forest: 30 });
    expect(
      mixLogic.sameMix(mixed, JSON.parse(JSON.stringify(mixed)) as AmbientMix, defaults, sounds),
    ).toBe(true);
  });

  it("treats a missing and an empty layers map alike and keeps unknown sounds", () => {
    expect(
      mixLogic.sameMix({ ocean: 5 }, { ocean: 5, settings: { layers: {} } }, defaults, sounds),
    ).toBe(true);
    expect(
      mixLogic.sameMix(
        { settings: { layers: { forest: {} } } },
        { settings: { layers: { forest: { level: 52, birds: 40 } } } },
        defaults,
        sounds,
      ),
    ).toBe(true);
    const future: AmbientMix = { settings: { layers: { aurora: { level: 40, glow: 3 } } } };
    expect(mixLogic.unknownLayers(future, sounds)).toEqual(["aurora"]);
    const kept = mixLogic.mixOf(
      {},
      60,
      mixLogic.complete(defaults, future.settings, sounds),
      defaults,
      sounds,
    );
    expect(kept.settings?.layers).toEqual({ aurora: { level: 40, glow: 3 } });
  });

  it("blends new sounds into the cover and ignores muted ones and controls", () => {
    const fire = ambientCover({ settings: { layers: { fireplace: { level: 60 } } } });
    expect(
      ambientCover({
        settings: {
          layers: { fireplace: { level: 60, crackle: 99 }, forest: { level: 0 } },
          seed: 4,
        },
      }),
    ).toBe(fire);
    expect(
      ambientWeights({ wind: 30, settings: { layers: { fireplace: { level: 90 } } } }),
    ).toEqual([
      { layer: "fireplace", weight: 0.75 },
      { layer: "wind", weight: 0.25 },
    ]);
    const server = {
      provider: { ambient: { settings: { layers: { forest: { level: 30 } } } } },
    } as unknown as Track;
    expect(trackArt(server)).toBe(
      ambientCover({ settings: { layers: { forest: { level: 30 } } } }),
    );
  });

  it("moves an ambient cover only by layers the compositor can move", () => {
    const mix = {
      wind: 40,
      settings: { layers: { forest: { level: 30 }, thunderstorm: { level: 50 } } },
    };
    const layers = ambientLayers(mix);
    expect(ambientLayers(mix)).toBe(layers);
    const moving = layers.filter((l) => l.motions.length > 0);
    expect(moving.length).toBeGreaterThan(10);
    for (const l of layers) {
      // No SMIL: a moving SVG image is redrawn every frame.
      expect(l.svg + l.defs).not.toContain("<animate");
      const [, , w, h] = l.box;
      expect(w).toBeGreaterThan(0);
      expect(h).toBeGreaterThan(0);
      for (const m of l.motions) {
        expect(["x", "y", "rotate", "scale", "opacity"]).toContain(m.property);
        expect(m.seconds).toBeGreaterThan(0);
        expect(m.values.length).toBeGreaterThan(1);
      }
    }
    // The still cover is every layer as it starts.
    const still = decodeURIComponent(ambientCover(mix));
    expect(still).not.toContain("<animate");
    expect(still).toContain("<mask");
    expect(still.match(/<path d="M-10 92/g)).toHaveLength(1);

    render(<MovingCover layers={layers} />);
    const images = document.querySelectorAll(".app-moving-cover img");
    expect(images).toHaveLength(layers.length);
    expect(document.querySelectorAll(".app-moving-cover [data-motion]")).toHaveLength(
      layers.reduce((n, l) => n + l.motions.length, 0),
    );
  });
});

describe("ambient screen", () => {
  it("draws the cover's picture to the edges of a wide screen without the label", () => {
    const mix = { settings: { layers: { rain: { level: 40 }, pink: { level: 30 } } } };
    const { layers, width } = ambientScene(mix, 16 / 9);
    expect(width).toBe(720);
    expect(layers[0]?.box).toEqual([0, 0, 720, 400]);
    expect(layers.length).toBeLessThan(ambientLayers(mix).length + 2);
    expect(Math.max(...layers.slice(1).map(({ box: [x, , w] }) => x + w))).toBeGreaterThan(680);
    // The same picture again, until the window changes shape.
    expect(ambientScene(mix, 16 / 9).layers).toBe(layers);
    expect(ambientScene(mix, 0.5).width).toBe(400);
  });

  it("remembers that ambient sound filled the screen", () => {
    expect(prefersAmbientScreen()).toBe(false);
    keepAmbientScreen(true);
    expect(prefersAmbientScreen()).toBe(true);
    keepAmbientScreen(false);
    expect(prefersAmbientScreen()).toBe(false);
  });

  it("leaves only the picture after a quiet while and wakes at a touch", () => {
    vi.useFakeTimers();
    function Room({ filled }: { filled: boolean }) {
      const area = useRef<HTMLDivElement>(null);
      return (
        <div ref={area} data-testid="room">
          {useQuiet(filled, area) ? "quiet" : "controls"}
        </div>
      );
    }
    const view = render(<Room filled />);
    const room = screen.getByTestId("room");
    act(() => void vi.advanceTimersByTime(SCREEN_CONTROLS_HIDE_MS));
    expect(room.textContent).toBe("quiet");
    fireEvent.pointerDown(room);
    expect(room.textContent).toBe("controls");
    act(() => void vi.advanceTimersByTime(SCREEN_CONTROLS_HIDE_MS));
    view.rerender(<Room filled={false} />);
    expect(room.textContent).toBe("controls");
    vi.useRealTimers();
  });
});

describe("ambient mixer", () => {
  it("starts empty and plays only the sounds added to a new mix", async () => {
    backend({ ...catalogue, builtins: [{ name: "White noise", mix: { white: 60 } }] });
    render(<AmbientMixer onPlay={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "Add Fireplace" }));
    await act(async () => fireEvent.click(button("Play")));
    expect(lastPlayed().white).toBeUndefined();
    expect(lastPlayed().settings?.layers).toEqual({ fireplace: { level: 58 } });
  });

  it("builds a mix on a phone in four steps and keeps everything else", async () => {
    backend();
    render(<AmbientMixer initial={catalogue.builtins[0]} onPlay={vi.fn()} narrow />);
    await screen.findByRole("slider", { name: "Ocean waves level" });
    // The initial mix can draw its sliders before the catalogue resolves.
    const add = screen.getAllByRole("button", { name: "Add sound" })[0] as HTMLButtonElement;
    await waitFor(() => expect(add.disabled).toBe(false));
    fireEvent.click(add);
    fireEvent.click(
      within(sheetTitled("Add sound")).getByRole("button", { name: "Add Fireplace", hidden: true }),
    );
    // The sheet closed and the new row has focus.
    expect(document.activeElement).toBe(screen.getByRole("slider", { name: "Fireplace level" }));
    fireEvent.click(screen.getByRole("button", { name: "Add sound" }));
    fireEvent.click(
      within(sheetTitled("Add sound")).getByRole("button", { name: "Add Forest", hidden: true }),
    );
    fireEvent.click(button("Forest settings"));
    const sheet = sheetTitled("Forest settings");
    fireEvent.click(within(sheet).getByRole("button", { name: "Dawn chorus", hidden: true }));
    fireEvent.click(within(sheet).getByRole("button", { name: "Done", hidden: true }));
    expect(
      (screen.getByRole("slider", { name: "Fireplace level" }) as HTMLInputElement).value,
    ).toBe("58");
    expect((screen.getByRole("slider", { name: "Forest level" }) as HTMLInputElement).value).toBe(
      "52",
    );
    await act(async () => fireEvent.click(button("Play")));
    expect(lastPlayed()).toMatchObject({
      ocean: 65,
      brown: 25,
      minutes: 90,
      settings: {
        seed: 0,
        layers: { fireplace: { level: 58 }, forest: { level: 52, time: "dawn", birds: 85 } },
      },
    });
  });

  it("mutes, unmutes and removes sounds, and an empty mix can't play", async () => {
    backend();
    render(<AmbientMixer initial={catalogue.builtins[0]} onPlay={vi.fn()} />);
    const ocean = await screen.findByRole("slider", { name: "Ocean waves level" });
    fireEvent.change(ocean, { target: { value: "70" } });
    fireEvent.click(button("Mute Ocean waves"));
    expect((ocean as HTMLInputElement).value).toBe("0");
    fireEvent.click(button("Unmute Ocean waves"));
    expect((ocean as HTMLInputElement).value).toBe("70");
    fireEvent.click(button("Remove Ocean waves"));
    fireEvent.click(button("Remove Brown noise"));
    expect(screen.getByText("No sounds yet")).toBeTruthy();
    expect(button("Play").hasAttribute("disabled")).toBe(true);
    expect(button("Save as").hasAttribute("disabled")).toBe(true);
    expect(screen.getByText("Add a sound to start a mix.")).toBeTruthy();
  });

  it("filters and searches the picker, edits in its place and comes back to the search", async () => {
    backend();
    render(<AmbientMixer onPlay={vi.fn()} />);
    await screen.findByRole("button", { name: "Add Fireplace" });
    const pane = screen.getByRole("complementary", { name: "Sounds" });
    fireEvent.click(within(pane).getByRole("radio", { name: "Everyday" }));
    expect(
      within(pane)
        .getAllByRole("listitem")
        .map((li) => li.textContent),
    ).toEqual([expect.stringContaining("Vinyl")]);
    fireEvent.click(within(pane).getByRole("radio", { name: "All" }));
    fireEvent.change(within(pane).getByLabelText("Search sounds"), { target: { value: "beat" } });
    fireEvent.click(within(pane).getByRole("button", { name: "Add Binaural beats" }));
    // Added, not played; it now offers Edit instead.
    expect(calls("ambient_track")).toHaveLength(0);
    expect(
      screen.getAllByText("Use headphones to hear separate tones in each ear.").length,
    ).toBeGreaterThan(0);
    fireEvent.click(within(pane).getByRole("button", { name: "Edit Binaural beats" }));
    fireEvent.change(within(pane).getByRole("slider", { name: "Beat" }), {
      target: { value: "20" },
    });
    fireEvent.click(within(pane).getByRole("button", { name: "Cancel changes" }));
    expect((within(pane).getByLabelText("Search sounds") as HTMLInputElement).value).toBe("beat");
    fireEvent.click(button("Binaural beats settings"));
    expect((within(pane).getByRole("slider", { name: "Beat" }) as HTMLInputElement).value).toBe(
      "6",
    );
    fireEvent.click(within(pane).getByRole("button", { name: "Back to sounds" }));
    expect(within(pane).getByLabelText("Search sounds")).toBeTruthy();
  });

  it("applies presets and Reset to one sound and keeps its level, even muted", async () => {
    backend();
    render(
      <AmbientMixer
        onPlay={vi.fn()}
        initial={{ name: "Mine", mix: { rain: 30, settings: { layers: { vinyl: { level: 0 } } } } }}
      />,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Vinyl settings" }));
    const pane = screen.getByRole("complementary", { name: "Sounds" });
    // Only this sound's three presets.
    expect(within(pane).getByRole("group", { name: "Vinyl presets" }).children).toHaveLength(3);
    fireEvent.click(within(pane).getByRole("button", { name: "Shellac" }));
    expect(
      within(pane).getByRole("combobox", { name: "Record speed (rpm)" }).textContent,
    ).toContain("78");
    await act(async () => fireEvent.click(button("Play")));
    expect(lastPlayed()).toMatchObject({
      rain: 30,
      settings: { layers: { vinyl: { level: 0, crackle: 87, speed: "78" } } },
    });
    fireEvent.click(within(pane).getByRole("button", { name: "Reset vinyl" }));
    await act(async () => fireEvent.click(button("Play")));
    expect(lastPlayed().settings?.layers).toEqual({ vinyl: { level: 0 } });
    // An original sound's preset keeps its level too.
    fireEvent.click(button("Rain settings"));
    fireEvent.click(within(pane).getByRole("button", { name: "Rain on glass" }));
    await act(async () => fireEvent.click(button("Play")));
    expect(lastPlayed()).toMatchObject({
      rain: 30,
      settings: { rain: { ...defaults.rain, ...glass } },
    });
  });

  it("saves, reopens without unsaved changes and confirms deletion", async () => {
    backend();
    render(<AmbientMixer initial={catalogue.builtins[0]} onPlay={vi.fn()} />);
    // The name renders before the catalogue supplies preset names and layer defaults.
    const name = screen.getByLabelText<HTMLInputElement>("Name");
    expect(button("Save mix").hasAttribute("disabled")).toBe(true);
    expect(button("Save as").hasAttribute("disabled")).toBe(true);
    await waitFor(() => expect(button("Save as").hasAttribute("disabled")).toBe(false));
    expect(button("Save mix").hasAttribute("disabled")).toBe(true);
    fireEvent.click(button("Save as"));
    fireEvent.change(screen.getByLabelText("New name"), { target: { value: "Evening outdoors" } });
    await act(async () =>
      fireEvent.click(
        within(sheetTitled("Save as")).getByRole("button", { name: "Save", hidden: true }),
      ),
    );
    expect(name.value).toBe("Evening outdoors");
    expect(button("Save changes")).toBeTruthy();
    expect(screen.queryByText("Unsaved changes")).toBeNull();
    fireEvent.change(screen.getByRole("slider", { name: "Ocean waves level" }), {
      target: { value: "10" },
    });
    expect(screen.getByText("Unsaved changes")).toBeTruthy();
    fireEvent.click(button("Saved"));
    const saved = sheetTitled("Saved mixes");
    fireEvent.click(
      within(saved).getByRole("button", { name: "Open Evening outdoors", hidden: true }),
    );
    expect(screen.queryByText("Unsaved changes")).toBeNull();
    fireEvent.click(button("Saved"));
    fireEvent.click(
      within(saved).getByRole("button", { name: "Delete Evening outdoors", hidden: true }),
    );
    expect(sheetTitled("Delete Evening outdoors?")).toBeTruthy();
  });

  it("previews edits on the local track, throttled, never silent, and reverts", async () => {
    backend();
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { unmount } = render(
      <AmbientMixer
        initial={catalogue.builtins[0]}
        onPlay={vi.fn()}
        playing={{ id: -5, title: "Ocean" }}
      />,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Live preview" }));
    const level = screen.getByRole("slider", { name: "Ocean waves level" });
    for (const v of [10, 20, 30, 40]) fireEvent.change(level, { target: { value: String(v) } });
    await act(async () => vi.advanceTimersByTime(200));
    const previews = calls("ambient_preview");
    expect(previews.length).toBeLessThan(4);
    expect(previews.at(-1)).toMatchObject({ id: -5, mix: { ocean: 40 } });
    // Everything muted: the queued mix plays instead of silence.
    fireEvent.click(button("Mute Ocean waves"));
    fireEvent.click(button("Mute Brown noise"));
    await act(async () => vi.advanceTimersByTime(200));
    expect(calls("ambient_preview").at(-1)).toEqual({ id: -5, mix: null });
    expect(screen.getByText("Unmute or turn up a sound to play the mix.")).toBeTruthy();
    fireEvent.click(button("Revert"));
    expect(calls("ambient_preview").at(-1)).toEqual({ id: -5, mix: null });
    // Live preview needs something to hear.
    expect(button("Live preview").hasAttribute("disabled")).toBe(true);
    fireEvent.click(button("Unmute Ocean waves"));
    fireEvent.click(button("Live preview"));
    await act(async () => vi.advanceTimersByTime(200));
    const before = calls("ambient_preview").length;
    unmount();
    expect(calls("ambient_preview")).toHaveLength(before + 1);
    expect(calls("ambient_preview").at(-1)).toEqual({ id: -5, mix: null });
  });

  it("doesn't preview while casting and says where the mix plays", async () => {
    backend();
    render(
      <AmbientMixer
        initial={catalogue.builtins[0]}
        onPlay={vi.fn()}
        playing={{ id: -5, title: "Ocean" }}
        castingTo="Kitchen"
      />,
    );
    expect(await screen.findByText("Changes play on Kitchen when you press Play.")).toBeTruthy();
    expect(screen.getByText("Plays on Kitchen")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Live preview" })).toBeNull();
  });

  it("shows sample rate and bit depth only for Custom, with the warning", async () => {
    backend();
    render(<AmbientMixer initial={catalogue.builtins[0]} onPlay={vi.fn()} />);
    const quality = await screen.findByRole("combobox", { name: "Quality" });
    expect(screen.queryByRole("combobox", { name: "Sample rate" })).toBeNull();
    fireEvent.click(quality);
    fireEvent.click(screen.getByRole("option", { name: "Custom", hidden: true }));
    expect(screen.getByRole("combobox", { name: "Sample rate" })).toBeTruthy();
    expect(await screen.findByText("Higher quality uses more processing power.")).toBeTruthy();
    expect(screen.getByText(/1.04 GB for the full length/)).toBeTruthy();
    const seedBefore = screen.getByText(/^(Starts differently|Always plays)/).textContent;
    fireEvent.click(button("New variation"));
    expect(screen.getByText(/^Always plays variation/).textContent).not.toBe(seedBefore);
  });

  it("keeps the six on an older app and passes on sounds it can't edit", async () => {
    backend(older);
    render(
      <AmbientMixer
        onPlay={vi.fn()}
        initial={{
          name: "From a newer phone",
          mix: { wind: 20, settings: { layers: { fireplace: { level: 40 } } } },
        }}
      />,
    );
    expect(await screen.findByText(/can’t edit this sound/)).toBeTruthy();
    const pane = screen.getByRole("complementary", { name: "Sounds" });
    expect(within(pane).getAllByRole("listitem")).toHaveLength(6);
    await act(async () => fireEvent.click(button("Play")));
    expect(lastPlayed()).toMatchObject({
      wind: 20,
      settings: { layers: { fireplace: { level: 40 } } },
    });
  });
});

describe("soundscapes", () => {
  const overlay = (cmd: string, args: Record<string, unknown>) =>
    cmd === "ambient_overlay_get" ? { mix: null, level: 21 } : args;
  const slide = (name: string, value: number) =>
    fireEvent.change(screen.getByRole("slider", { name }), { target: { value: String(value) } });

  it("omits a neutral scene and keeps muted positions across sparse recipe round trips", () => {
    const neutral = mixLogic.complete(defaults, {
      scene: { layout: "stereo", positions: { wind: {} } },
    });
    expect(mixLogic.mixOf({ rain: 35 }, 60, neutral, defaults)).toEqual({ rain: 35, minutes: 60 });
    const muted = { ...cabin.mix, rain: 0 };
    const levels = mixLogic.levelsOf(muted, defaults, sounds);
    expect(levels).toEqual({ rain: 0, fireplace: 50 });
    const full = mixLogic.complete(defaults, muted.settings, sounds);
    const restored = mixLogic.mixOf(levels, 60, full, defaults, sounds);
    expect(restored.settings?.scene?.positions?.rain).toEqual({
      azimuth: -70,
      distance: 0,
      motion: 0,
    });
    expect(mixLogic.sameMix(muted, restored, defaults, sounds)).toBe(true);
    const solo = mixLogic.mixOf({ fireplace: 30 }, 60, full, defaults, sounds);
    expect(solo.settings?.scene?.positions?.rain).toBeUndefined();
  });

  it("plays individual sounds and combinations from the catalogue with automatic surround", async () => {
    backend(scapes, overlay);
    render(<AmbientPanel onPlay={vi.fn()} />);
    await screen.findByRole("button", { name: "Play Rain" });
    await act(async () => fireEvent.click(button("Play Rain")));
    expect(lastPlayed().settings?.scene?.layout).toBe("auto");
    fireEvent.click(screen.getByRole("radio", { name: "Soundscapes" }));
    expect(screen.queryByRole("button", { name: "Play Rain" })).toBeNull();
    fireEvent.change(screen.getByLabelText("Search sounds"), { target: { value: "fireplace" } });
    await act(async () => fireEvent.click(button("Play Rainy cabin")));
    expect(lastPlayed().settings?.scene).toMatchObject({ layout: "auto", room: "studio" });
  });

  it("opens a combined starter without playing it, edits room, layout and evolution, then saves a copy", async () => {
    backend(scapes, overlay);
    const play = vi.fn();
    render(<AmbientPanel onPlay={play} />);
    fireEvent.click(await screen.findByRole("radio", { name: "Soundscapes" }));
    fireEvent.click(button("Edit Rainy cabin in mixer"));
    await screen.findByRole("button", { name: /^Room and motion/ });
    expect(play).not.toHaveBeenCalled();
    expect(button("Save mix").hasAttribute("disabled")).toBe(true);
    expect(screen.queryByText("Unsaved changes")).toBeNull();
    fireEvent.click(button(/^Room and motion/));
    fireEvent.click(screen.getByRole("combobox", { name: "Speaker layout" }));
    fireEvent.click(screen.getByRole("option", { name: "5.1 surround", hidden: true }));
    fireEvent.click(screen.getByRole("combobox", { name: "Acoustic space" }));
    fireEvent.click(screen.getByRole("option", { name: "Hall", hidden: true }));
    slide("Reverb", 73);
    slide("Evolution", 60);
    slide("Cycle length", 265);
    expect(screen.getByText("Unsaved changes")).toBeTruthy();
    fireEvent.click(button("Save as"));
    fireEvent.change(screen.getByLabelText("New name"), { target: { value: "Rainy evening" } });
    await act(async () =>
      fireEvent.click(
        within(sheetTitled("Save as")).getByRole("button", { name: "Save", hidden: true }),
      ),
    );
    fireEvent.click(button("Remove Rain"));
    fireEvent.click(button("Saved"));
    fireEvent.click(
      within(sheetTitled("Saved mixes")).getByRole("button", {
        name: "Open Rainy evening",
        hidden: true,
      }),
    );
    expect(screen.queryByText("Unsaved changes")).toBeNull();
    await act(async () => fireEvent.click(button("Play")));
    expect(lastPlayed().settings?.scene).toMatchObject({
      layout: "surround51",
      room: "hall",
      reverb: 73,
      evolution: 60,
      period: 265,
      positions: { rain: { azimuth: -70 }, fireplace: { distance: 23 } },
    });
  });

  it("previews position changes, cancels just that sound, and forgets positions on removal", async () => {
    backend(scapes, overlay);
    vi.useFakeTimers({ shouldAdvanceTime: true });
    render(
      <AmbientMixer initial={cabin} onPlay={vi.fn()} playing={{ id: -3, title: cabin.name }} />,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Live preview" }));
    fireEvent.click(button("Rain settings"));
    fireEvent.click(button(/^Position/));
    slide("Direction", -135);
    slide("Motion", 50);
    fireEvent.click(button(/^Room and motion/));
    slide("Cycle length", 45);
    await act(async () => vi.advanceTimersByTime(120));
    expect(calls("ambient_preview").at(-1)).toMatchObject({
      mix: {
        settings: { scene: { positions: { rain: { azimuth: -135, motion: 50 } }, period: 45 } },
      },
    });
    fireEvent.click(button("Cancel changes"));
    fireEvent.click(button("Fireplace settings"));
    fireEvent.click(button(/^Position/));
    slide("Listener distance", 72);
    await act(async () => fireEvent.click(button("Play")));
    expect(lastPlayed().settings?.scene).toMatchObject({
      positions: { rain: { azimuth: -70, motion: 0 }, fireplace: { distance: 72 } },
      period: 45,
    });
    fireEvent.click(button("Back to sounds"));
    fireEvent.click(button("Remove Rain"));
    fireEvent.click(button("Add Rain"));
    fireEvent.click(button("Remove Fireplace"));
    fireEvent.click(button("Add Binaural beats"));
    fireEvent.click(button("Binaural beats settings"));
    expect(screen.queryByRole("button", { name: /^Position/ })).toBeNull();
    await act(async () => fireEvent.click(button("Play")));
    expect(lastPlayed().settings?.scene?.positions).toEqual({});
  });

  it("applies a background without touching the queue and keeps volume changes on the active mix", async () => {
    backend(scapes, overlay);
    const play = vi.fn();
    render(<AmbientMixer initial={cabin} narrow onPlay={play} />);
    fireEvent.click(await screen.findByRole("button", { name: /^Play over music/ }));
    fireEvent.change(await screen.findByRole("slider", { name: "Background level" }), {
      target: { value: "29" },
    });
    expect(calls("ambient_overlay_set")).toHaveLength(0);
    await act(async () => fireEvent.click(button("Apply mix")));
    expect(calls("ambient_overlay_set").at(-1)).toMatchObject({ mix: { rain: 30 }, level: 29 });
    slide("Rain level", 50);
    await act(async () => slide("Background level", 18));
    expect(calls("ambient_overlay_set").at(-1)).toMatchObject({ mix: { rain: 30 }, level: 18 });
    await act(async () => fireEvent.click(button("Update background")));
    expect(calls("ambient_overlay_set").at(-1)).toMatchObject({ mix: { rain: 50 }, level: 18 });
    await act(async () => fireEvent.click(button("Remove background")));
    expect(calls("ambient_overlay_set").at(-1)).toEqual({ mix: null, level: 18 });
    expect(calls("ambient_track")).toHaveLength(0);
    expect(play).not.toHaveBeenCalled();
  });

  it("removes the background after a pending level change without replaying intermediate levels", async () => {
    let release!: () => void;
    const pending = new Promise<void>((resolve) => {
      release = resolve;
    });
    backend(scapes, (cmd, args) => {
      if (cmd === "ambient_overlay_get") return { mix: cabin.mix, level: 20 };
      return args.mix ? pending.then(() => args) : args;
    });
    render(<AmbientMixer initial={cabin} onPlay={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: /Play over music.*On/ }));
    slide("Background level", 21);
    slide("Background level", 22);
    slide("Background level", 23);
    fireEvent.click(button("Remove background"));
    expect(calls("ambient_overlay_set")).toHaveLength(1);
    await act(async () => release());
    expect(calls("ambient_overlay_set")).toHaveLength(2);
    expect(calls("ambient_overlay_set").at(-1)).toEqual({ mix: null, level: 23 });
    expect(button(/Play over music.*Off/)).toBeTruthy();
  });

  it("shows a waiting local background on cast, lets the user remove it and recovers on an error", async () => {
    backend(scapes, (cmd) =>
      cmd === "ambient_overlay_get"
        ? { mix: cabin.mix, level: 14 }
        : Promise.reject(new Error("Audio unavailable")),
    );
    render(<AmbientMixer castingTo="Kitchen" onPlay={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: /Play over music.*Waiting/ }));
    fireEvent.click(button("Open active mix"));
    expect(button("Mix applied").hasAttribute("disabled")).toBe(true);
    await act(async () => fireEvent.click(button("Remove background")));
    expect(await screen.findByText("Audio unavailable")).toBeTruthy();
    expect(button("Remove background")).toBeTruthy();
  });
});

/** A local ambient track as the queue holds it. */
const ambientTrack = (id: number, title: string, mix: AmbientMix, local = true) =>
  ({
    id,
    title,
    artist: "Ambient sound",
    album: "This device",
    ...(local ? { ambient: mix } : { provider: { ambient: mix } }),
  }) as unknown as Track;

describe("sounds tab", () => {
  it("hides search behind an icon on phones and clears it on close", async () => {
    backend();
    render(<AmbientPanel onPlay={vi.fn()} narrow />);
    await screen.findByRole("button", { name: "Play Fireplace" });
    expect(screen.queryByRole("searchbox", { name: "Search sounds" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Search sounds" }));
    fireEvent.change(screen.getByRole("searchbox", { name: "Search sounds" }), {
      target: { value: "vinyl" },
    });
    expect(screen.queryByRole("button", { name: "Play Fireplace" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Close search" }));
    expect(screen.getByRole("button", { name: "Play Fireplace" })).toBeTruthy();
  });

  it("opens on Sounds, plays one sound with a tap and marks it playing", async () => {
    backend();
    const onPlay = vi.fn();
    const { rerender } = render(<AmbientPanel onPlay={onPlay} />);
    expect(screen.getByRole("tab", { name: "Sounds", selected: true })).toBeTruthy();
    const fireplace = await screen.findByRole("button", { name: "Play Fireplace" });
    await act(async () => fireEvent.click(fireplace));
    expect(lastPlayed()).toEqual({
      minutes: 60,
      settings: { ...defaults, layers: { fireplace: { level: 58 } } },
    });
    expect(onPlay).toHaveBeenCalledOnce();
    rerender(
      <AmbientPanel onPlay={onPlay} current={ambientTrack(-3, "Fireplace", lastPlayed())} />,
    );
    expect(button("Play Fireplace").getAttribute("aria-pressed")).toBe("true");
    expect(button("Play Forest").getAttribute("aria-pressed")).toBe("false");
  });

  it("opens the mixer for a queued mix to change", async () => {
    backend();
    render(<AmbientPanel onPlay={vi.fn()} initial={{ name: "Mine", mix: { rain: 30 } }} />);
    expect(screen.getByRole("tab", { name: "Mixer", selected: true })).toBeTruthy();
    expect(await screen.findByRole("slider", { name: "Rain level" })).toBeTruthy();
  });

  it("changes the sound playing here live, keeps it after closing and reverts", async () => {
    backend();
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const fire = ambientTrack(-3, "Fireplace", {
      settings: { layers: { fireplace: { level: 58 } } },
    });
    const { unmount } = render(<AmbientPanel onPlay={vi.fn()} current={fire} />);
    fireEvent.click(await screen.findByRole("button", { name: "Fireplace settings" }));
    const sheet = sheetTitled("Fireplace settings");
    // Opening changes nothing.
    expect(calls("ambient_preview")).toHaveLength(0);
    fireEvent.click(within(sheet).getByRole("button", { name: "Campfire", hidden: true }));
    await act(async () => vi.advanceTimersByTime(200));
    expect(calls("ambient_preview").at(-1)).toMatchObject({
      id: -3,
      mix: { settings: { layers: { fireplace: { level: 58, wood: "birch", crackle: 70 } } } },
    });
    fireEvent.click(within(sheet).getByRole("button", { name: "Done", hidden: true }));
    // Reopening shows what plays now.
    fireEvent.click(button("Fireplace settings"));
    expect(
      within(sheet)
        .getByRole("button", { name: "Campfire", hidden: true })
        .getAttribute("aria-pressed"),
    ).toBe("true");
    fireEvent.click(within(sheet).getByRole("button", { name: "Revert", hidden: true }));
    expect(calls("ambient_preview").at(-1)).toEqual({ id: -3, mix: null });
    const sent = calls("ambient_preview").length;
    unmount();
    // Leaving keeps the playback as it is: nothing more is sent.
    expect(calls("ambient_preview")).toHaveLength(sent);
    // Nothing was saved.
    expect(calls("ambient_save")).toHaveLength(0);
  });

  it("uses changes to a sound that isn't playing the next time it plays, or carries it to the mixer", async () => {
    backend();
    render(<AmbientPanel onPlay={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "Vinyl settings" }));
    const sheet = sheetTitled("Vinyl settings");
    fireEvent.click(within(sheet).getByRole("button", { name: "Old single", hidden: true }));
    expect(calls("ambient_preview")).toHaveLength(0);
    fireEvent.click(within(sheet).getByRole("button", { name: "Open in mixer", hidden: true }));
    expect(screen.getByRole("tab", { name: "Mixer", selected: true })).toBeTruthy();
    expect((await screen.findByLabelText<HTMLInputElement>("Name")).value).toBe("Vinyl");
    await act(async () => fireEvent.click(button("Play")));
    expect(lastPlayed().settings?.layers).toEqual({
      vinyl: { level: 66, crackle: 72, speed: "45" },
    });
  });

  it("never saves over a starter mix", async () => {
    backend();
    render(<AmbientPanel onPlay={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "Forest settings" }));
    fireEvent.click(
      within(sheetTitled("Forest settings")).getByRole("button", { name: "Save as", hidden: true }),
    );
    const dialog = sheetTitled("Save as");
    fireEvent.change(within(dialog).getByLabelText("New name"), { target: { value: "Ocean" } });
    expect(
      within(dialog).getByText("Starter mixes keep their names. Choose another."),
    ).toBeTruthy();
    expect(
      within(dialog).getByRole("button", { name: "Save", hidden: true }).hasAttribute("disabled"),
    ).toBe(true);
    fireEvent.change(within(dialog).getByLabelText("New name"), { target: { value: "My forest" } });
    await act(async () =>
      fireEvent.click(within(dialog).getByRole("button", { name: "Save", hidden: true })),
    );
    expect(calls("ambient_save").at(-1)).toMatchObject({ preset: { name: "My forest" } });
  });
});

describe("sound settings while playing", () => {
  it("edits a single sound directly and keeps changes on this device", async () => {
    backend();
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const forest = ambientTrack(-3, "Forest", { settings: { layers: { forest: { level: 52 } } } });
    const { unmount } = render(<AmbientNowSettings track={forest} local onPlay={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "Dawn chorus" }));
    await act(async () => vi.advanceTimersByTime(200));
    expect(calls("ambient_preview").at(-1)).toMatchObject({
      id: -3,
      mix: { settings: { layers: { forest: { level: 52, time: "dawn", birds: 85 } } } },
    });
    const sent = calls("ambient_preview").length;
    unmount();
    expect(calls("ambient_preview")).toHaveLength(sent);
    // Coming back shows the changes still playing.
    render(<AmbientNowSettings track={forest} local onPlay={vi.fn()} />);
    expect(
      (await screen.findByRole("button", { name: "Dawn chorus" })).getAttribute("aria-pressed"),
    ).toBe("true");
    fireEvent.click(button("Revert"));
    expect(calls("ambient_preview").at(-1)).toEqual({ id: -3, mix: null });
  });

  it("keeps the last slider movement even when the editor closes during throttling", async () => {
    backend();
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const mix = ambientTrack(-3, "Outside", { wind: 10, rain: 30 });
    const { unmount } = render(<AmbientNowSettings track={mix} local onPlay={vi.fn()} />);
    const slider = await screen.findByRole("slider", { name: "Wind level" });
    for (const value of ["25", "40", "55"]) fireEvent.change(slider, { target: { value } });
    unmount();
    expect(calls("ambient_preview").at(-1)).toMatchObject({ id: -3, mix: { wind: 55 } });
  });

  it("lists a mix's sounds and plays changes again elsewhere", async () => {
    backend();
    const onPlay = vi.fn();
    const mix = { wind: 20, settings: { layers: { fireplace: { level: 40 } } } };
    render(
      <AmbientNowSettings
        track={ambientTrack(7, "Evening", mix, false)}
        local={false}
        onPlay={onPlay}
      />,
    );
    const replay = await screen.findByRole("button", { name: "Play changes" });
    expect(replay.hasAttribute("disabled")).toBe(true);
    fireEvent.change(screen.getByRole("slider", { name: "Wind level" }), {
      target: { value: "35" },
    });
    fireEvent.click(button("Fireplace settings"));
    fireEvent.click(button("Campfire"));
    fireEvent.click(button("Back to the mix"));
    await act(async () => fireEvent.click(button("Play changes")));
    expect(lastPlayed()).toMatchObject({
      wind: 35,
      settings: { layers: { fireplace: { level: 40, wood: "birch" } } },
    });
    expect(onPlay).toHaveBeenCalledOnce();
    expect(calls("ambient_preview")).toHaveLength(0);
  });
});
