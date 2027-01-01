import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import type { Track } from "../bridge";
import { TvProvider, useTrackMenu, type TvContextValue } from "./context";
import type { TvPage } from "./library";
import type { TvMessage, TvPlayer } from "./player";
import { DeviceStore, DeviceStoreProvider } from "../device";
import { TvDeviceFolders } from "./TvDeviceFolders";
import { TvApp } from "./TvApp";
import { TvCollectionPage } from "./TvCollection";
import { TvSettings } from "./TvSettings";
import { TvSoundscapes } from "./TvAmbient";
import { TvQueue } from "./TvQueue";
import { TvDiscover } from "./TvDiscover";
import { TvNowPlaying } from "./TvNowPlaying";
import { tunerStore } from "../tunerStore";
import { TvScenes } from "./TvScenes";
import { TvRadioControls, tvStation } from "./TvRadio";
import { TvProviderPage, TvStreaming } from "./TvStreaming";
import { ROOM_CONTROLS_HIDE_MS, TvRoom } from "./TvRoom";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke,
  convertFileSrc: (path: string, scheme: string) => scheme + "/" + path,
  Channel: class {
    onmessage?: (message: TvMessage) => void;
  },
}));

afterEach(() => {
  cleanup();
  invoke.mockReset();
});

function track(id: number, title: string): Track {
  return {
    id,
    title,
    artist: { id: 1, name: "Artist" },
    album: { id: 2, name: "Album" },
    albumArtist: { id: 1, name: "Artist" },
    trackNumber: id,
    discNumber: 1,
    year: null,
    genre: null,
    durationMs: 180_000,
    startMs: 0,
    endMs: null,
    format: {
      codec: "flac",
      sampleRate: 44100,
      bitDepth: 16,
      channels: 2,
      bitrateKbps: null,
      lossless: true,
    },
    fileSize: 0,
    fileName: `${id}.flac`,
    artworkId: null,
  };
}

function playback(patch: Partial<TvPlayer> = {}): TvPlayer {
  return {
    current: track(1, "Playing"),
    next: null,
    index: 4,
    total: 9,
    revision: 3,
    state: "playing",
    shuffle: false,
    repeat: "off",
    output: "TV",
    error: null,
    skippedOffline: 0,
    signal: { text: "Bit-perfect", status: "bitPerfect", stages: [null, null, null, null, null] },
    ...patch,
  };
}

function withTv(children: ReactNode, patch: Partial<TvContextValue> = {}) {
  const value: TvContextValue = {
    scope: "server",
    playback: playback(),
    push: vi.fn(),
    remember: vi.fn(),
    offset: 0,
    say: vi.fn(),
    ...patch,
  };
  return <TvProvider value={value}>{children}</TvProvider>;
}

const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));

describe("TV collection page", () => {
  it("opens once, plays the whole list or from a row, and closes when left", async () => {
    const page: TvPage = {
      handle: 7,
      offset: 0,
      limit: 32,
      folderCount: 0,
      trackCount: 2,
      unavailable: 0,
      folders: [],
      tracks: [track(11, "First"), track(12, "Second")],
    };
    invoke.mockImplementation(async (cmd: string) => (cmd === "tv_open" ? page : undefined));
    const view = render(
      withTv(
        <TvCollectionPage collection={{ kind: "album", id: 2 }} header={{ title: "Album" }} />,
      ),
    );
    await screen.findByText("Second");
    expect(invoke).toHaveBeenCalledWith("tv_open", {
      scope: "server",
      collection: { kind: "album", id: 2 },
      offset: 0,
      limit: 32,
    });

    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    fireEvent.click(screen.getByText("Second"));
    expect(invoke).toHaveBeenCalledWith("tv_play", { handle: 7, index: 0, action: "play" });
    expect(invoke).toHaveBeenCalledWith("tv_play", { handle: 7, index: 1, action: "play" });

    view.unmount();
    expect(invoke).toHaveBeenCalledWith("tv_close", { handle: 7 });
    expect(invoke.mock.calls.filter(([cmd]) => cmd === "tv_open")).toHaveLength(1);
  });
});

describe("TV folder page", () => {
  it("plays a server folder by its settings and shows its description", async () => {
    const page: TvPage = {
      handle: 4,
      offset: 0,
      limit: 32,
      folderCount: 0,
      trackCount: 1,
      unavailable: 0,
      folders: [],
      tracks: [track(1, "First")],
      folderSettings: {
        rootId: 1,
        path: "A&B",
        description: "Sides in order",
        shuffle: false,
        playOrder: "filename",
        artworkId: null,
        recursive: true,
        excludedFromDiscovery: false,
      },
    };
    invoke.mockImplementation(async (cmd: string) => (cmd === "tv_open" ? page : undefined));
    render(
      withTv(
        <TvCollectionPage
          collection={{ kind: "folder", rootId: 1, path: "A&B" }}
          header={{ title: "A&B" }}
        />,
      ),
    );
    await screen.findByText("Sides in order");
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    expect(invoke).toHaveBeenCalledWith("tv_play", {
      handle: 4,
      action: "play",
      index: 0,
      folder: true,
    });
    expect(invoke.mock.calls.some(([, a]) => a?.path?.startsWith("library/folders"))).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Play next" }));
    expect(invoke).toHaveBeenCalledWith("tv_play", {
      handle: 4,
      action: "next",
      index: 0,
      folder: true,
    });
  });

  it("has no play actions for a folder of folders and starts on its first row", async () => {
    const page: TvPage = {
      handle: 3,
      offset: 0,
      limit: 32,
      folderCount: 1,
      trackCount: 0,
      unavailable: 0,
      folders: [{ rootId: 1, path: "a/b", name: "Inner", trackCount: 4, artworkId: null }],
      tracks: [],
    };
    invoke.mockImplementation(async (cmd: string) => (cmd === "tv_open" ? page : undefined));
    render(
      withTv(
        <TvCollectionPage
          collection={{ kind: "folder", rootId: 1, path: "a" }}
          header={{ title: "Outer" }}
        />,
      ),
    );
    // Nothing to start on until the page says what the folder holds.
    expect(screen.queryByRole("button", { name: "Play" })).toBeNull();
    const row = await screen.findByText("Inner");
    expect(screen.queryByRole("button", { name: "Play" })).toBeNull();
    expect(row.closest("button")?.hasAttribute("data-tv-default")).toBe(true);
  });
});

describe("TV listening room", () => {
  it("fades its controls when quiet, and the next press only brings them back", () => {
    vi.useFakeTimers();
    invoke.mockResolvedValue(undefined);
    const key = vi.fn(() => true);
    window.__tonearmTVKey = key;
    try {
      const view = render(withTv(<TvRoom onBack={vi.fn()} />));
      const room = view.container.querySelector<HTMLElement>(".tv-room");
      expect(room?.dataset.controls).toBe("shown");
      act(() => void vi.advanceTimersByTime(ROOM_CONTROLS_HIDE_MS));
      expect(room?.dataset.controls).toBe("hidden");

      act(() => void window.__tonearmTVKey?.("Enter"));
      expect(room?.dataset.controls).toBe("shown");
      expect(key).not.toHaveBeenCalled();
      act(() => void window.__tonearmTVKey?.("ArrowRight"));
      expect(key).toHaveBeenCalledWith("ArrowRight");

      view.unmount();
      expect(window.__tonearmTVKey).toBe(key);
    } finally {
      delete window.__tonearmTVKey;
      vi.useRealTimers();
    }
  });
});

describe("TV ambient screen", () => {
  it("fills the room with the sound's picture and goes back to the cover", () => {
    invoke.mockResolvedValue(undefined);
    const mix = { settings: { layers: { rain: { level: 40 } } } };
    const sound = { ...track(-42, "Rain"), ambient: mix };
    const view = render(
      withTv(<TvRoom onBack={vi.fn()} />, { playback: playback({ current: sound }) }),
    );
    expect(view.container.querySelector(".app-ambient-screen")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Fill the screen" }));
    expect(view.container.querySelectorAll(".app-ambient-screen img").length).toBeGreaterThan(1);
    expect(view.container.querySelector(".tv-room__art")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show cover" }));
    expect(view.container.querySelector(".app-ambient-screen")).toBeNull();
    view.rerender(
      withTv(<TvRoom onBack={vi.fn()} />, { playback: playback({ current: track(1, "Song") }) }),
    );
    expect(screen.queryByRole("button", { name: "Fill the screen" })).toBeNull();
  });
});

describe("TV queue", () => {
  it("drops a page from an older revision", async () => {
    invoke.mockImplementation(async (cmd: string) =>
      cmd === "tv_queue"
        ? { items: [track(1, "Old row")], total: 1, offset: 0, limit: 32, index: 0, revision: 2 }
        : undefined,
    );
    render(withTv(<TvQueue />, { playback: playback({ index: 0, total: 1, revision: 3 }) }));
    await flush();
    expect(invoke).toHaveBeenCalledWith("tv_queue", { offset: 0, limit: 32 });
    expect(screen.queryByText("Old row")).toBeNull();
  });
});

describe("TV radio", () => {
  it("makes stations from albums, artists, folders and playlists only", () => {
    expect(tvStation({ kind: "album", id: 2 }, "device")).toEqual({
      library: "device",
      seed: { kind: "album", id: 2 },
    });
    expect(tvStation({ kind: "folder", rootId: 1 }, "server")).toEqual({
      library: "server",
      seed: { kind: "folder", rootId: 1, path: "" },
    });
    // The list of music folders and generated lists aren't a source.
    expect(tvStation({ kind: "folder" }, "server")).toBeNull();
    expect(tvStation({ kind: "mix", id: "m" }, "server")).toBeNull();
    expect(tvStation({ kind: "favourites" }, "server")).toBeNull();
  });

  it("continues the queue at the saved balance, then changes or stops it", async () => {
    invoke.mockImplementation(async (cmd: string) =>
      cmd === "connect_settings" ? { endAction: "radio", discovery: 65 } : undefined,
    );
    const say = vi.fn();
    const { rerender } = render(withTv(<TvRadioControls />, { say }));
    fireEvent.click(screen.getByRole("button", { name: "Continue with similar music" }));
    await flush();
    expect(invoke).toHaveBeenCalledWith("radio_continue", { discovery: 65 });
    expect(say).toHaveBeenCalledWith("Continuing with similar music");
    const radio = {
      discovery: 75,
      continuing: true,
      pending: false,
      exhausted: false,
      error: "Busy",
    };
    rerender(withTv(<TvRadioControls />, { say, playback: playback({ radio }) }));
    expect(screen.getByRole("button", { name: "Discovery" }).getAttribute("aria-pressed")).toBe(
      "true",
    );
    expect(screen.getByRole("status").textContent).toMatch(/Busy/);
    fireEvent.click(screen.getByRole("button", { name: "Familiar" }));
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    fireEvent.click(screen.getByRole("button", { name: "Stop radio" }));
    await flush();
    expect(invoke).toHaveBeenCalledWith("radio_continue", { discovery: 20 });
    expect(invoke).toHaveBeenCalledWith("radio_continue", { discovery: 75 });
    expect(invoke).toHaveBeenCalledWith("radio_stop");
  });
});

function MenuHarness({ tracks }: { tracks: Track[] }) {
  const [menu, open] = useTrackMenu();
  return (
    <>
      <button type="button" onClick={() => open(tracks, "Choice")}>
        Open menu
      </button>
      {menu}
    </>
  );
}

describe("TV track menu", () => {
  it("inserts after the current track or at the end of the queue", async () => {
    invoke.mockResolvedValue(undefined);
    const say = vi.fn();
    render(withTv(<MenuHarness tracks={[track(5, "Pick")]} />, { say }));
    fireEvent.click(screen.getByText("Open menu"));
    fireEvent.click(screen.getByText("Play next"));
    fireEvent.click(screen.getByText("Open menu"));
    fireEvent.click(screen.getByText("Add to queue"));
    await flush();
    const inserts = invoke.mock.calls.filter(([cmd]) => cmd === "player_insert");
    expect(inserts.map(([, args]) => (args as { at: number }).at)).toEqual([5, 9]);
    expect(say).toHaveBeenCalledWith("Playing next");
  });
});

describe("TV shell", () => {
  it("asks to sign in without a saved session", async () => {
    invoke.mockImplementation(async (cmd: string) => (cmd === "server_status" ? null : 1));
    render(<TvApp />);
    expect(await screen.findByRole("heading", { name: "Connect to your server" })).toBeTruthy();
    expect(
      (screen.getByRole("checkbox", { name: /Check the server/ }) as HTMLInputElement).checked,
    ).toBe(true);
  });
});

describe("TV saved queues", () => {
  it("steps through opening a saved queue paused, then plays it", async () => {
    const guard = { sessionId: "tv", revision: 3 };
    const session = {
      id: "a",
      name: "Sunday",
      updatedAt: Date.now(),
      trackCount: 3,
      trackId: 1,
      index: 0,
      positionMs: 0,
      shuffle: false,
      repeat: "off",
      state: "paused",
      radio: false,
    };
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "sessions_get")
        return { guard, canSave: true, canUndo: false, canRedo: false, sessions: [session] };
      if (cmd === "tv_queue") return { items: [], offset: 0, total: 0, index: 0, revision: 3 };
    });
    const view = render(withTv(<TvQueue />, { playback: playback({ current: null, total: 0 }) }));
    fireEvent.click(await screen.findByRole("button", { name: "Queue options" }));
    const press = async (name: string | RegExp) =>
      fireEvent.click(await screen.findByRole("button", { name, hidden: true }));
    await press("Saved queues");
    await press(/^Sunday/);
    await press("Open paused");
    expect(invoke).toHaveBeenCalledWith("sessions_open", { guard, id: "a" });
    view.rerender(
      withTv(<TvQueue />, { playback: playback({ total: 3, index: 0, state: "paused" }) }),
    );
    expect(invoke).not.toHaveBeenCalledWith("player_command", expect.anything());
    await press("Play");
    await vi.waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "player_command",
        expect.objectContaining({ command: "play" }),
      ),
    );
  });
});

describe("TV offline mode", () => {
  it("plays saved server tracks, recovers from a failed save and reconnects without signing out", async () => {
    const session = {
      url: "http://nas",
      username: "sam",
      offlineMode: true,
      checkCertificate: true,
    };
    const account = JSON.stringify([session.url, session.username]);
    let rejectSave = true;
    invoke.mockImplementation(async (cmd: string, args?: { path?: string }) => {
      if (cmd === "updates_get") return { enabled: false, available: null };
      if (cmd === "server_status") return session;
      if (cmd === "downloads_action" && rejectSave) throw new Error("Cannot save downloads");
      if (cmd === "local_state") return { folders: [], scan: null, catalogRevision: 0 };
      if (cmd === "tv_open")
        return {
          handle: 10,
          offset: 0,
          limit: 32,
          folderCount: 0,
          trackCount: 1,
          unavailable: 0,
          folders: [],
          tracks: [track(42, "Downloaded track")],
        };
      if (cmd === "local_get" || cmd === "api_get") {
        if (args?.path === "providers") return [];
        return args?.path?.startsWith("plays") ? { plays: [] } : { items: [], total: 0 };
      }
      if (cmd === "connect_settings") return { enabled: false, name: "TV" };
      if (cmd === "sound_get")
        return {
          builtins: [],
          store: { presets: [], outputs: {}, crossfade: { enabled: false, seconds: 6 } },
        };
      if (cmd === "sleep_get") return { mode: "off", endsAt: null };
      if (cmd === "output_devices") return { devices: [], selected: "" };
    });
    const scroll = HTMLElement.prototype.scrollIntoView;
    HTMLElement.prototype.scrollIntoView = vi.fn();
    try {
      render(<TvApp />);
      fireEvent.click(await screen.findByText("Downloads"));
      fireEvent.click(await screen.findByText("Downloaded track"));
      expect(invoke).toHaveBeenCalledWith(
        "tv_open",
        expect.objectContaining({ collection: { kind: "downloads", account } }),
      );
      expect(invoke).toHaveBeenCalledWith("tv_play", { handle: 10, index: 0, action: "play" });
      fireEvent.click(screen.getByText("Streaming"));
      fireEvent.click(await screen.findByText("Open Settings"));
      expect(invoke).not.toHaveBeenCalledWith("api_get", expect.anything());
      const toggle = (checked: boolean) =>
        screen.findByRole("switch", { name: /Offline mode/, checked });
      fireEvent.click(await toggle(true));
      await screen.findByText("Cannot save downloads");
      rejectSave = false;
      fireEvent.click(await toggle(true));
      await toggle(false);
      expect(invoke).toHaveBeenCalledWith("downloads_action", {
        account,
        action: { kind: "setOffline", value: false },
      });
      fireEvent.click(screen.getByText("Library"));
      fireEvent.click(await screen.findByRole("tab", { name: "Downloads" }));
      await screen.findByText("Downloaded track");
      expect(invoke).toHaveBeenCalledWith("api_get", { path: expect.stringMatching(/^albums\?/) });
      fireEvent.click(screen.getByText("Settings"));
      fireEvent.click(await toggle(false));
      await toggle(true);
      expect(invoke).toHaveBeenCalledWith("downloads_action", {
        account,
        action: { kind: "setOffline", value: true },
      });
      expect(invoke).not.toHaveBeenCalledWith("server_disconnect");
    } finally {
      HTMLElement.prototype.scrollIntoView = scroll;
    }
  });
});

describe("TV device folders", () => {
  it("offers a local-only setup and remembers the selection on restart", async () => {
    invoke.mockImplementation(async (cmd: string, args?: { path?: string }) => {
      if (cmd === "updates_get") return { enabled: false, available: null };
      if (cmd === "server_status") return null;
      if (cmd === "local_state") return { folders: [], scan: null, catalogRevision: 0 };
      if (cmd === "local_get")
        return args?.path?.startsWith("plays") ? { plays: [] } : { items: [], total: 0 };
    });
    const scroll = HTMLElement.prototype.scrollIntoView;
    HTMLElement.prototype.scrollIntoView = vi.fn();
    try {
      const first = render(<TvApp />);
      fireEvent.click(await screen.findByText("Use music on this device"));
      fireEvent.click(await screen.findByRole("button", { name: "Add folder" }));
      await flush();
      expect(invoke).toHaveBeenCalledWith("local_action", { action: { kind: "addFolder" } });
      first.unmount();
      render(<TvApp />);
      expect(await screen.findByRole("button", { name: "Add folder" })).toBeTruthy();
      expect(screen.queryByText("Use music on this device")).toBeNull();
    } finally {
      localStorage.removeItem("tonearm.deviceOnly");
      HTMLElement.prototype.scrollIntoView = scroll;
    }
  });

  it("rescans, shows scan issues and requires confirmation before releasing a folder", async () => {
    const store = new DeviceStore();
    const folder = {
      id: -8,
      name: "Drive",
      location: "USB/Music",
      trackCount: 4,
      scanning: false,
      issueCount: 1,
      issues: [{ path: "a", message: "Unreadable track" }],
    };
    invoke.mockImplementation(async (cmd: string) =>
      cmd === "local_state" ? { folders: [folder], scan: null } : undefined,
    );
    await store.refresh();
    render(
      <DeviceStoreProvider value={store}>
        <TvDeviceFolders />
      </DeviceStoreProvider>,
    );
    expect(screen.getByText(/Unreadable track/)).toBeTruthy();
    fireEvent.click(screen.getByText("Scan again"));
    await flush();
    expect(invoke).toHaveBeenCalledWith("local_action", { action: { kind: "rescan", id: -8 } });
    fireEvent.click(screen.getByText("Remove folder"));
    fireEvent.click(screen.getByText("Cancel"));
    expect(invoke).not.toHaveBeenCalledWith("local_action", {
      action: { kind: "removeFolder", id: -8 },
    });
    fireEvent.click(screen.getByText("Remove folder"));
    fireEvent.click(screen.getByText("Confirm removal"));
    await flush();
    expect(invoke).toHaveBeenCalledWith("local_action", {
      action: { kind: "removeFolder", id: -8 },
    });
  });
});

describe("TV output settings", () => {
  it("writes a channel limit for this physical output without overwriting model defaults", async () => {
    const model = { preset: "mine", crossfeed: "off", bypass: true };
    const store = { presets: [], outputs: { model }, crossfade: { enabled: false, seconds: 6 } };
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "output_devices")
        return {
          selected: "hdmi",
          soundKeys: ["unit", "model"],
          devices: [{ id: "hdmi", name: "HDMI" }],
        };
      if (cmd === "sound_get") return { store, builtins: [], notice: null };
      if (cmd === "sleep_get") return { mode: "off", endsAt: null };
    });
    render(withTv(<TvSettings session={null} onSignOut={vi.fn()} />));
    expect(await screen.findByRole("radio", { name: "Auto", checked: true })).toBeTruthy();
    fireEvent.click(screen.getByRole("radio", { name: "7.1 surround" }));
    await screen.findByRole("radio", { name: "7.1 surround", checked: true });
    expect(invoke).toHaveBeenCalledWith("sound_set", {
      save: true,
      store: { ...store, outputs: { model, unit: { ...model, channels: "surround71" } } },
    });
  });

  it("saves loudness normalization once for the TV, keeping other sound settings", async () => {
    const outputs = { hdmi: { preset: "mine", crossfeed: "off", bypass: true } };
    let store: Record<string, unknown> = {
      presets: [],
      outputs,
      crossfade: { enabled: true, seconds: 5 },
    };
    invoke.mockImplementation(async (cmd: string, args: { store?: typeof store }) => {
      if (cmd === "output_devices")
        return { selected: "hdmi", devices: [{ id: "hdmi", name: "HDMI" }] };
      if (cmd === "sound_get") return { store, builtins: [], notice: null };
      if (cmd === "sound_set" && args.store) store = args.store;
      if (cmd === "sleep_get") return { mode: "off", endsAt: null };
    });
    render(withTv(<TvSettings session={null} onSignOut={vi.fn()} />));
    fireEvent.click(await screen.findByRole("radio", { name: /^Track/ }));
    await screen.findByRole("radio", { name: /^Track/, checked: true });
    // The remote's Right steps the target by 1 LU.
    fireEvent.change(screen.getByRole("slider", { name: /Target loudness/ }), {
      target: { value: "-17" },
    });
    await vi.waitFor(() =>
      expect(store).toEqual({
        presets: [],
        outputs,
        crossfade: { enabled: true, seconds: 5 },
        normalization: {
          mode: "track",
          source: "measured",
          targetLufs: -17,
          peakProtection: true,
        },
      }),
    );
    expect(screen.getByRole("heading", { name: "Target loudness: −17 LUFS" })).toBeTruthy();
  });

  it("chooses off, fixed or smart fades without losing a loudness change made at once", async () => {
    let store: Record<string, unknown> = {
      presets: [],
      outputs: {},
      crossfade: { enabled: false, seconds: 5 },
    };
    let refuse = false;
    invoke.mockImplementation(async (cmd: string, args: { store?: typeof store }) => {
      if (cmd === "output_devices")
        return { selected: "hdmi", devices: [{ id: "hdmi", name: "HDMI" }] };
      if (cmd === "sound_get") return { store, builtins: [], notice: null };
      if (cmd === "sound_set" && args.store) {
        if (refuse) throw new Error("Disk full");
        store = args.store;
      }
      if (cmd === "sleep_get") return { mode: "off", endsAt: null };
    });
    render(withTv(<TvSettings session={null} onSignOut={vi.fn()} />));
    fireEvent.click(await screen.findByRole("radio", { name: /^Smart/ }));
    fireEvent.click(await screen.findByRole("radio", { name: /^Album/ }));
    await vi.waitFor(() =>
      expect(store).toMatchObject({
        crossfade: { enabled: true, seconds: 5, smart: true },
        normalization: { mode: "album" },
      }),
    );
    expect(await screen.findByText("Smart fades: up to 5 seconds")).toBeTruthy();
    fireEvent.change(screen.getByRole("slider", { name: "Maximum overlap: 5 seconds" }), {
      target: { value: "6" },
    });
    await vi.waitFor(() => expect(store).toMatchObject({ crossfade: { seconds: 6 } }));
    fireEvent.click(screen.getByRole("radio", { name: /^Fixed/ }));
    expect(screen.getByText("Crossfade: 6 seconds")).toBeTruthy();
    await vi.waitFor(() => expect(store).toMatchObject({ crossfade: { smart: false } }));
    // A failed save goes back to what is stored.
    refuse = true;
    fireEvent.click(document.getElementById("tv-crossfade-off") as HTMLElement);
    expect(screen.getByText("Crossfade off")).toBeTruthy();
    expect(await screen.findByText("Crossfade: 6 seconds")).toBeTruthy();
  });
});

describe("TV soundscapes", () => {
  it("plays the selected scene locally with the chosen speaker layout", async () => {
    localStorage.removeItem("tonearm.tv.surroundScenes");
    const preset = {
      name: "Night train",
      mix: { rain: 22, settings: { scene: { room: "studio" } } },
    };
    const push = vi.fn();
    invoke.mockImplementation(async (command: string, args: { preset?: typeof preset }) => {
      if (command === "ambient_get") return { soundscapes: [preset], saved: [] };
      if (command === "ambient_track")
        return { ...track(-42, preset.name), ambient: args.preset?.mix };
    });
    try {
      render(withTv(<TvSoundscapes />, { scope: "device", push }));
      const output = await screen.findByRole("button", { name: /Auto surround/ });
      expect(output.getAttribute("aria-pressed")).toBe("true");
      fireEvent.click(output);
      expect(output.getAttribute("aria-pressed")).toBe("false");
      fireEvent.click(screen.getByRole("button", { name: /^Rain/ }));
      await flush();
      expect(invoke).toHaveBeenCalledWith("ambient_track", {
        preset: {
          name: "Rain",
          mix: expect.objectContaining({ settings: { scene: { layout: "stereo" } } }),
        },
      });
      push.mockClear();
      fireEvent.click(output);
      expect(output.getAttribute("aria-pressed")).toBe("true");
      fireEvent.click(screen.getByRole("button", { name: /Night train/ }));
      await vi.waitFor(() => expect(push).toHaveBeenCalledWith({ name: "now" }));
      const mix = { rain: 22, settings: { scene: { room: "studio", layout: "auto" } } };
      expect(invoke).toHaveBeenCalledWith("ambient_track", { preset: { name: preset.name, mix } });
      expect(invoke).toHaveBeenCalledWith(
        "player_load",
        expect.objectContaining({ queue: [expect.objectContaining({ id: -42, ambient: mix })] }),
      );
    } finally {
      localStorage.removeItem("tonearm.tv.surroundScenes");
    }
  });
});

describe("TV streaming", () => {
  const session = {
    url: "https://music.example",
    username: "listener",
    role: "user",
    checkCertificate: true,
  };
  const status = (provider: string, collections: string[], ready = true) => ({
    provider,
    enabled: true,
    configured: true,
    linked: true,
    access: ready ? "playback" : "login",
    username: null,
    quality: null,
    collections,
    capabilities: ["queue"],
  });
  const item = (kind: string, id: string, title: string, playable = false) => ({
    provider: "tunein",
    kind,
    id,
    title,
    subtitle: null,
    artworkId: null,
    artwork: null,
    durationMs: null,
    live: kind === "station",
    stream: null,
    track: playable ? track(900 + id.length, title) : null,
  });

  it("explains that streaming needs a server on the device library", () => {
    render(withTv(<TvStreaming session={null} />, { scope: "device" }));
    expect(screen.getByText(/play through a Tonearm server/)).toBeTruthy();
    expect(invoke).not.toHaveBeenCalled();
  });

  it("lists services without ambient sound, plays stations and opens categories", async () => {
    const push = vi.fn();
    invoke.mockImplementation(async (cmd: string, args: { path?: string }) => {
      if (cmd !== "api_get") return null;
      if (args.path === "providers")
        return [
          status("ambient", ["sounds"]),
          status("ytmusic", ["liked"], false),
          status("tunein", ["music", "local"]),
        ];
      if (args.path?.startsWith("providers/tunein/browse?kind=music"))
        return {
          items: [item("station", "s1", "Jazz FM", true), item("category", "c1", "Rock")],
          next: null,
        };
      if (args.path?.startsWith("providers/tunein/browse?kind=local"))
        return { items: [item("station", "s2", "City radio", true)], next: null };
    });
    render(withTv(<TvStreaming session={session} />, { push }));
    const tunein = await screen.findByRole("tab", { name: "TuneIn Radio" });
    expect(screen.queryByRole("tab", { name: "Ambient sound" })).toBeNull();
    expect(tunein.getAttribute("aria-selected")).toBe("true");
    fireEvent.click(await screen.findByRole("button", { name: /Jazz FM/ }));
    await flush();
    expect(invoke).toHaveBeenCalledWith(
      "player_load",
      expect.objectContaining({ queue: [expect.objectContaining({ title: "Jazz FM" })] }),
    );
    fireEvent.click(screen.getByRole("button", { name: /Rock/ }));
    expect(push).toHaveBeenCalledWith({
      name: "provider",
      place: expect.objectContaining({ provider: "tunein", kind: "category", id: "c1" }),
    });
    fireEvent.click(screen.getByRole("button", { name: "Local" }));
    expect(await screen.findByRole("button", { name: /City radio/ })).toBeTruthy();
    fireEvent.click(screen.getByRole("tab", { name: "YouTube Music" }));
    expect(screen.getByText(/Sign in to YouTube Music in the server admin/)).toBeTruthy();
  });

  it("queues all loaded ARD episodes without refetching the first page", async () => {
    const paths: string[] = [];
    invoke.mockImplementation(async (cmd: string, args: { path: string }) => {
      if (cmd !== "api_get") return null;
      paths.push(args.path);
      const last = args.path.includes("cursor=30");
      const episode = item("track", last ? "22" : "1", last ? "Older" : "Newer", true);
      return { items: [{ ...episode, provider: "ard" }], next: last ? null : "30" };
    });
    render(
      withTv(
        <TvProviderPage place={{ provider: "ard", kind: "album", id: "show-7", title: "News" }} />,
      ),
    );
    fireEvent.click(await screen.findByRole("button", { name: "Load more" }));
    expect(await screen.findByText("Older")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    await flush();
    expect(paths).toEqual([
      "providers/ard/browse?kind=album&id=show-7",
      "providers/ard/browse?kind=album&id=show-7&cursor=30",
    ]);
    expect(invoke).toHaveBeenCalledWith(
      "player_load",
      expect.objectContaining({
        queue: [
          expect.objectContaining({ title: "Newer" }),
          expect.objectContaining({ title: "Older" }),
        ],
      }),
    );
  });

  it("loads more items on a detail page", async () => {
    invoke.mockImplementation(async (cmd: string, args: { path?: string }) => {
      if (cmd !== "api_get") return null;
      return args.path?.includes("cursor=2")
        ? { items: [item("station", "s3", "Second page", true)], next: null }
        : { items: [item("station", "s2", "First page", true)], next: "2" };
    });
    render(
      withTv(
        <TvProviderPage
          place={{ provider: "tunein", kind: "category", id: "c1", title: "Rock" }}
        />,
      ),
    );
    expect(screen.getByRole("heading", { name: "Rock" })).toBeTruthy();
    fireEvent.click(await screen.findByRole("button", { name: "Load more" }));
    expect(await screen.findByRole("button", { name: /Second page/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /First page/ })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
  });
});

describe("TV scenes", () => {
  it("maps, runs once and restores a scene from the remote", async () => {
    let library = {
      scope: "a",
      version: 1,
      revision: 1,
      scenes: [{ id: "desk", name: "Desk", target: "output", eq: "off" }],
      bindings: {} as Record<string, unknown>,
      active: null as { id: string; ceiling: null } | null,
      lastRun: null,
      conflict: null,
    };
    const port = { id: "1", name: "USB DAC", key: "usb", trigger: true, direct: true };
    invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      const mapped = !!library.bindings.desk;
      switch (cmd) {
        case "scenes_get":
          return library;
        case "scenes_outputs":
          return [port];
        case "scenes_preview":
          return {
            ready: mapped,
            destination: mapped ? "USB DAC" : null,
            issues: mapped ? [] : [{ component: "target", message: "Map this scene first." }],
            warnings: [],
          };
        case "scenes_configure":
          library = { ...library, version: 2, bindings: { desk: args?.setup } };
          return library;
        case "scenes_run":
          library = { ...library, active: { id: "desk", ceiling: null } };
          return { warnings: ["The queue stays."] };
        case "scenes_restore":
          library = { ...library, active: null };
          return { warnings: [] };
        default:
          throw new Error(cmd);
      }
    });
    const say = vi.fn();
    render(withTv(<TvScenes />, { say }));
    fireEvent.click(await screen.findByRole("button", { name: /Desk/ }));
    await screen.findByText("Map this scene first.");
    expect(screen.getByRole("button", { name: "Check again", hidden: true })).toBeTruthy();
    fireEvent.click(await screen.findByRole("button", { name: "Play on USB DAC", hidden: true }));
    await screen.findByText("Plays on USB DAC");
    fireEvent.click(await screen.findByRole("button", { name: "Run scene", hidden: true }));
    await vi.waitFor(() => expect(say).toHaveBeenCalledWith("Desk is on. The queue stays."));
    const runs = invoke.mock.calls.filter(([cmd]) => cmd === "scenes_run");
    expect(runs).toEqual([["scenes_run", { scope: "a", version: 2, id: "desk" }]]);
    fireEvent.click(await screen.findByRole("button", { name: /^Restore settings/ }));
    await vi.waitFor(() => expect(say).toHaveBeenCalledWith("Previous settings restored."));
  });
});

describe("TV Discover", () => {
  const pick = {
    seed: 1,
    entries: [{ track: track(21, "Picked"), reasons: ["You haven’t heard this"], profile: null }],
    durationMs: 1,
    transitions: [],
    coverage: { total: 1, analysed: 1 },
  };
  const station = { id: "s", name: "House radio", owner: false, requests: false, artworkId: null };
  const live = {
    station,
    serverTimeMs: 0,
    positionMs: 0,
    nextProgrammeMs: null,
    queue: [
      {
        startMs: 0,
        endMs: 9e6,
        track: track(1, "Playing"),
        programme: "All day",
        requested: false,
      },
      {
        startMs: 9e6,
        endMs: 1e7,
        track: track(2, "Later"),
        programme: "All day",
        requested: false,
      },
    ],
    recent: [],
  };
  let joined: string | null = null;
  const serve = () =>
    invoke.mockImplementation(async (cmd: string, args?: { path?: string; id?: string }) => {
      const path = args?.path ?? "";
      if (cmd === "broadcast_get") return joined;
      if (cmd === "broadcast_join") return void (joined = args?.id ?? null);
      if (cmd === "broadcast_leave") return void (joined = null);
      if (cmd === "tv_queue") return { items: [], total: 0, offset: 0, index: 0, revision: 3 };
      if (path === "discovery/picks") return pick;
      if (path === "discovery/recipes") return [];
      if (path.endsWith("/live")) return live;
      if (path.startsWith("broadcasts")) return [station];
      return undefined;
    });
  afterEach(() => act(() => tunerStore.leave()));

  it("plays picks and joins a scheduled station from its menu", async () => {
    serve();
    const push = vi.fn();
    render(withTv(<TvDiscover />, { push }));
    fireEvent.click((await screen.findAllByText("Picked"))[0] as HTMLElement);
    expect(invoke).toHaveBeenCalledWith("player_load", expect.objectContaining({ start: 0 }));
    // jsdom lacks showModal. Match WebView's default focus on the Close button.
    const dialog = screen.getByRole("dialog", { hidden: true }) as HTMLDialogElement;
    dialog.showModal = () => {
      dialog.open = true;
      dialog.querySelector("button")?.focus();
    };
    fireEvent.click(screen.getByText("House radio"));
    const join = await screen.findByRole("button", { name: "Join live", hidden: true });
    expect(document.activeElement).toBe(join);
    fireEvent.click(join);
    await flush();
    expect(invoke).toHaveBeenCalledWith("broadcast_join", { id: "s" });
    expect(push).toHaveBeenCalledWith({ name: "now" });
  });

  it("leaves only play, pause and Leave while following, and a queue nobody edits", async () => {
    serve();
    const now = render(withTv(<TvNowPlaying onBack={vi.fn()} />));
    await act(() => tunerStore.join(station));
    expect(screen.getByRole("button", { name: "Leave House radio" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /next/i })).toBeNull();
    expect(screen.queryByRole("slider")).toBeNull();
    now.unmount();

    render(withTv(<TvQueue />));
    await act(() => tunerStore.join(station));
    await screen.findByText("Later");
    fireEvent.click(screen.getByRole("button", { name: "Leave House radio" }));
    await flush();
    expect(invoke).toHaveBeenCalledWith("broadcast_leave");
  });
});
