import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Track } from "./bridge";
import type { ProviderItem, ProviderStatus } from "./providers";
import type { Target } from "./castBridge";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args) as Promise<unknown>,
  convertFileSrc: (p: string) => p,
  Channel: class {
    onmessage: unknown = null;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => undefined) }));
// The mixer only runs inside the app.
Object.defineProperty(window, "__TAURI_INTERNALS__", { value: {}, configurable: true });

const { StreamingScreen, ProviderScreen, StreamingSettings } = await import("./Streaming");
const providers = await import("./providers");
const { AmbientMixer, minutesOf, mixOf, nameProblem } = await import("./Ambient");
const { forTarget } = await import("./useCastPlayer");
const { menuActions } = await import("./ItemMenu");

afterEach(() => {
  cleanup();
  invoke.mockReset();
});

function track(id: number, change: Partial<Track> = {}): Track {
  const who = { id: 1, name: "Ambient sound" };
  return {
    id,
    title: "Station",
    artist: who,
    album: who,
    albumArtist: who,
    trackNumber: null,
    discNumber: null,
    year: null,
    genre: null,
    durationMs: 0,
    startMs: 0,
    endMs: null,
    format: {
      codec: "MP3",
      sampleRate: null,
      bitDepth: null,
      channels: null,
      bitrateKbps: null,
      lossless: false,
    },
    fileSize: 0,
    fileName: "stream.mp3",
    artworkId: null,
    ...change,
  };
}

const station = (provider: ProviderItem["provider"], id: string, formats?: string[]) => {
  const t = track(9_000_000_001, {
    title: "FM4",
    provider: {
      provider,
      id,
      live: true,
      artistId: null,
      albumId: null,
      explicit: null,
      lyricsAvailable: null,
    },
  });
  const item: ProviderItem = {
    provider,
    kind: "station",
    id,
    title: "FM4",
    subtitle: "Ö3 and FM4",
    artworkId: null,
    artwork: null,
    durationMs: null,
    live: true,
    stream: null,
    track: t,
    ...(formats ? { formats } : {}),
  };
  return item;
};

const status = (provider: ProviderStatus["provider"], collections: string[]): ProviderStatus => ({
  provider,
  enabled: true,
  configured: true,
  linked: false,
  access: "playback",
  username: null,
  quality: null,
  collections,
  capabilities: ["queue"],
});

function serve(answer: (path: string) => unknown) {
  invoke.mockImplementation((cmd: string, args?: { path: string }) =>
    cmd === "api_get" && args ? Promise.resolve(answer(args.path)) : Promise.resolve(null),
  );
}

const play = { currentId: null, onPlay: vi.fn(), onOpen: vi.fn() };

describe("Phase 12 sources", () => {
  it("knows the new services and names their collections", () => {
    for (const p of ["sunshine", "orf", "ard", "archive", "ambient"])
      expect(providers.isAppProvider(p)).toBe(true);
    expect(providers.isAppProvider("tidal")).toBe(false);
    expect(providers.collectionName("regions")).toBe("Regional");
    expect(providers.formatName("mp3-192")).toBe("MP3 192 kbps");
    expect(providers.formatName("flac")).toBe("FLAC");
    expect(providers.hasAccountSettings("orf")).toBe(false);
  });

  it("shows the live title with the station name kept beside it", () => {
    const info = {
      station: "FM4",
      streamTitle: "Low Tide - Mira Holt",
      artist: "Mira Holt",
      title: "Low Tide",
      codec: "MP3" as const,
      bitrateKbps: 192,
      updatedAt: 1,
    };
    expect(providers.liveLines("FM4", info)).toEqual({
      title: "Low Tide",
      artist: "Mira Holt · FM4",
      quality: "MP3 192 kbps",
    });
    expect(providers.liveLines("FM4", { ...info, artist: null, title: null })).toEqual({
      title: "Low Tide - Mira Holt",
      artist: "FM4",
      quality: "MP3 192 kbps",
    });
    expect(providers.liveLines("FM4", null).title).toBe("FM4");
  });

  it("reads the playing station's metadata with an encoded ID", async () => {
    serve(() => ({ title: "Song" }));
    await providers.providerApi.live("orf", "fm4/hq");
    expect(invoke).toHaveBeenCalledWith("api_get", {
      path: "providers/orf/now-playing/fm4%2Fhq",
    });
  });

  it("scrolls between seven services and opens the ARD notice and quality choice", async () => {
    serve((path) =>
      path.startsWith("providers/ard")
        ? { items: [], next: null }
        : { items: [station("orf", "fm4", ["mp3-192", "mp3-128"])], next: null },
    );
    const statuses = [
      status("ytmusic", ["tracks"]),
      status("tunein", ["trending"]),
      status("sunshine", ["stations"]),
      status("orf", ["stations", "regions", "replay", "podcasts"]),
      status("ard", ["stations", "broadcasters", "programmes"]),
      status("archive", ["audio", "concerts"]),
      status("ambient", ["sounds"]),
    ];
    render(
      <StreamingScreen
        statuses={statuses}
        picker={null}
        narrow
        query=""
        onQuery={() => undefined}
        ambient={<p>Mixer here</p>}
        {...play}
      />,
    );
    expect(screen.getAllByRole("tab")).toHaveLength(7);
    fireEvent.click(screen.getByRole("tab", { name: "Ambient sound" }));
    expect(screen.getByText("Mixer here")).toBeTruthy();
    fireEvent.click(screen.getByRole("tab", { name: "ORF Sound" }));
    fireEvent.click(screen.getByRole("button", { name: "Catch-up" }));
    expect(invoke).toHaveBeenCalledWith("api_get", { path: "providers/orf/browse?kind=replay" });
    fireEvent.click(screen.getByRole("button", { name: "Podcasts" }));
    expect(invoke).toHaveBeenCalledWith("api_get", { path: "providers/orf/browse?kind=podcasts" });
    fireEvent.click(screen.getByRole("tab", { name: "ARD Sounds" }));
    expect(screen.getByText(/only play in their own region/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Copy ARD’s help link" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Programmes" }));
    expect(invoke).toHaveBeenCalledWith("api_get", {
      path: "providers/ard/browse?kind=programmes",
    });
    expect(await screen.findByText("Nothing here yet")).toBeTruthy();
  });

  it("plays the ordered ORF sections as recordings", async () => {
    const onPlay = vi.fn();
    const parts = [1, 2].map((n) => ({
      provider: "orf",
      kind: "track",
      id: `replay-fm4-42-${n}`,
      title: `Morning Show · ${n}/2`,
      track: track(400 + n, { title: `Morning Show · ${n}/2`, durationMs: 53000 }),
    }));
    serve(() => ({ items: parts, next: null }));
    render(
      <ProviderScreen
        place={{ provider: "orf", kind: "album", id: "show-fm4-42", title: "Morning Show" }}
        {...play}
        onPlay={onPlay}
      />,
    );
    expect(screen.getByText("Programme · ORF Sound")).toBeTruthy();
    fireEvent.click(await screen.findByRole("button", { name: "Play" }));
    expect(onPlay).toHaveBeenCalledWith(
      parts.map((part) => part.track),
      0,
    );
    expect(screen.queryByRole("button", { name: "Shuffle" })).toBeNull();
    expect(screen.queryByText("Live")).toBeNull();
  });

  it("offers Choose quality in a station's menu, but not on the quality page", () => {
    const orf = station("orf", "fm4", ["mp3-192"]);
    const open = vi.fn();
    const handlers = {
      playTracks: vi.fn(),
      enqueue: vi.fn(),
      openAlbum: vi.fn(),
      openArtist: vi.fn(),
      showFolder: vi.fn(),
      openProvider: open,
    };
    const t = orf.track as Track;
    const quality = { provider: "orf" as const, kind: "quality", id: "fm4", title: "FM4" };
    const labels = (q?: typeof quality) =>
      menuActions(
        { kind: "track", track: t, list: [t], index: 0, ...(q ? { quality: q } : {}) },
        handlers,
        vi.fn(),
        vi.fn(),
      )
        .flat()
        .map((a) => a.label);
    expect(labels(quality)).toContain("Choose quality");
    expect(labels()).not.toContain("Choose quality");
    menuActions({ kind: "track", track: t, quality }, handlers, vi.fn(), vi.fn())
      .flat()
      .find((a) => a.label === "Choose quality")
      ?.onSelect();
    expect(open).toHaveBeenCalledWith(quality);
  });

  it("chooses an Internet Archive format and shows where the recording comes from", async () => {
    const source = {
      url: "https://archive.org/details/gd1977",
      rights: "Shared for non-commercial use.",
      license: "https://creativecommons.org/licenses/by-nc/4.0/",
    };
    serve(() => ({
      items: [
        {
          provider: "archive",
          kind: "track",
          id: "gd1977/01",
          title: "Scarlet",
          subtitle: null,
          artworkId: null,
          artwork: null,
          durationMs: 1000,
          live: false,
          stream: null,
          track: track(7, { title: "Scarlet", durationMs: 1000 }),
          formats: ["mp3", "flac"],
          source,
        },
      ],
      next: null,
    }));
    render(
      <ProviderScreen
        place={{ provider: "archive", kind: "album", id: "gd1977.sbd", title: "Live 1977" }}
        {...play}
      />,
    );
    expect(await screen.findByText("Scarlet")).toBeTruthy();
    expect(await screen.findByText(/Shared for non-commercial use/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Copy license link" })).toBeTruthy();
    const select = screen.getByRole("combobox", { name: "Preferred format" });
    expect(select.textContent).toContain("FLAC");
    fireEvent.click(select);
    fireEvent.click(screen.getByRole("option", { name: "MP3 · smaller", hidden: true }));
    await screen.findByText("Scarlet");
    expect(invoke).toHaveBeenLastCalledWith("api_get", {
      path: "providers/archive/browse?kind=album&id=gd1977.sbd&format=mp3",
    });
    expect(providers.sourceOf(7)).toEqual(source);
  });

  it("only shows account settings for YouTube Music and TuneIn", () => {
    render(
      <StreamingSettings
        statuses={[status("orf", ["stations"]), status("archive", ["audio"])]}
        onSaved={vi.fn()}
      />,
    );
    expect(screen.queryByText("Streaming")).toBeNull();
  });
});

describe("ambient sound", () => {
  it("checks names and lengths and keeps only layers in use", () => {
    expect(nameProblem("  ")).toMatch(/name/);
    expect(nameProblem("x".repeat(65))).toMatch(/64/);
    expect(nameProblem("Sea\u0007")).toMatch(/letters/);
    expect(nameProblem(" Coast ")).toBeNull();
    expect(minutesOf("0")).toBeNull();
    expect(minutesOf("361")).toBeNull();
    expect(minutesOf("1.5")).toBeNull();
    expect(minutesOf("90")).toBe(90);
    expect(mixOf({ white: 0, pink: 0, brown: 25, ocean: 65, rain: 0, wind: 0 }, 90)).toEqual({
      brown: 25,
      ocean: 65,
      minutes: 90,
    });
  });

  it("plays a starter mix on this device and saves a renamed copy", async () => {
    const coast = track(-5, { title: "Coast", ambient: { ocean: 65, brown: 25, minutes: 90 } });
    invoke.mockImplementation((cmd: string, args?: { preset?: { name: string } }) => {
      if (cmd === "ambient_get")
        return Promise.resolve({
          builtins: [{ name: "Ocean", mix: { ocean: 65, brown: 25, minutes: 90 } }],
          saved: [],
        });
      if (cmd === "ambient_track") return Promise.resolve(coast);
      if (cmd === "ambient_save") return Promise.resolve([args?.preset]);
      return Promise.resolve(null);
    });
    const onPlay = vi.fn();
    render(<AmbientMixer onPlay={onPlay} />);
    const name = await screen.findByLabelText<HTMLInputElement>("Name");
    fireEvent.click(screen.getByRole("button", { name: "Saved" }));
    fireEvent.click(await screen.findByRole("button", { name: "Open Ocean", hidden: true }));
    expect(name.value).toBe("Ocean");
    // Starter mixes keep their names.
    expect(screen.getByRole("button", { name: "Save mix" }).hasAttribute("disabled")).toBe(true);
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Play" })));
    expect(invoke).toHaveBeenCalledWith("ambient_track", {
      preset: { name: "Ocean", mix: { brown: 25, ocean: 65, minutes: 90 } },
    });
    expect(onPlay).toHaveBeenCalledWith([coast], 0);
    fireEvent.change(name, { target: { value: "Coast" } });
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Save mix" })));
    expect(invoke).toHaveBeenCalledWith("ambient_save", {
      preset: { name: "Coast", mix: { brown: 25, ocean: 65, minutes: 90 } },
    });
    expect(await screen.findByRole("button", { name: "Save changes" })).toBeTruthy();
  });

  it("turns local mixes into server tracks for shared outputs only", async () => {
    const local = track(-5, { title: "Coast", ambient: { ocean: 65, minutes: 90 } });
    const file = track(42);
    const hosted = track(9_000_000_777, { title: "Coast" });
    invoke.mockImplementation((cmd: string) =>
      cmd === "api_send" ? Promise.resolve({ track: hosted }) : Promise.resolve(null),
    );
    const device = { id: "r", name: "Kitchen" } as unknown as Extract<
      Target,
      { kind: "direct" }
    >["device"];
    expect(await forTarget({ kind: "direct", device }, [local, file])).toEqual([local, file]);
    expect(invoke).not.toHaveBeenCalled();
    expect(await forTarget({ kind: "shared", id: 3, device }, [local, file])).toEqual([
      hosted,
      file,
    ]);
    expect(invoke).toHaveBeenCalledWith("api_send", {
      method: "POST",
      path: "providers/ambient/mix",
      body: { name: "Coast", mix: { ocean: 65, minutes: 90 } },
    });
  });

  it("gives ambient sounds a menu without hearts, downloads or library links", () => {
    const local = track(-5, { title: "Coast", ambient: { ocean: 65 } });
    const openAmbient = vi.fn();
    const labels = menuActions(
      { kind: "track", track: local },
      {
        playTracks: vi.fn(),
        enqueue: vi.fn(),
        openAlbum: vi.fn(),
        openArtist: vi.fn(),
        showFolder: vi.fn(),
        openAmbient,
        favourite: () => ({ on: false, onToggle: vi.fn() }) as never,
        addToPlaylist: vi.fn(),
      },
      vi.fn(),
      vi.fn(),
    )
      .flat()
      .map((a) => a.label);
    expect(labels).toEqual([
      "Play",
      "Play next",
      "Add to queue",
      "Change or save in the mixer",
      "Info",
    ]);
  });
});

describe("ambient covers", () => {
  it("draws a cover from the mix and blends the layers in use", async () => {
    const { ambientCover, ambientWeights } = await import("./ambientArt");
    const { trackArt } = await import("./bridge");
    expect(ambientWeights({ ocean: 60, brown: 20, minutes: 30 })).toEqual([
      { layer: "ocean", weight: 0.75 },
      { layer: "brown", weight: 0.25 },
    ]);
    const ocean = ambientCover({ ocean: 65 });
    const rain = ambientCover({ rain: 65 });
    const both = ambientCover({ ocean: 65, rain: 30 });
    expect(new Set([ocean, rain, both]).size).toBe(3);
    // The length doesn't change the cover; the same mix always looks the same.
    expect(ambientCover({ ocean: 65, minutes: 30 })).toBe(ocean);
    expect(decodeURIComponent(both).match(/radialGradient id=/g)).toHaveLength(2);
    expect(trackArt(track(-5, { ambient: { ocean: 65 } }))).toBe(ocean);
    expect(trackArt(track(5, { artworkId: 12 }), 96)).toBe("12/96");
  });
});
