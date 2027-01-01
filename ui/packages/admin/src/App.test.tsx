import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { App } from "./App";
import { api } from "./api";

// jsdom has no modal dialogs.
HTMLDialogElement.prototype.showModal = function () {
  this.open = true;
};
HTMLDialogElement.prototype.close = function () {
  this.open = false;
};

type Route = (init: RequestInit | undefined) => [number, unknown];

/** Fakes the server: maps "METHOD /path" to a status and JSON body. */
function fakeServer(routes: Record<string, Route>) {
  const f = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), "http://localhost");
    const key = `${init?.method ?? "GET"} ${url.pathname}`;
    const route = routes[key];
    const [status, body] = route
      ? route(init)
      : [404, { error: { code: "not_found", message: `No route ${key}` } }];
    return new Response(body === null ? null : JSON.stringify(body), { status });
  });
  vi.stubGlobal("fetch", f);
  return f;
}

const admin = {
  id: 1,
  username: "admin",
  role: "admin",
  createdAt: 0,
  scopes: ["read", "stream", "scan", "admin"],
};
const unauthorized: Route = () => [
  401,
  { error: { code: "unauthorized", message: "Sign in to continue." } },
];

/** Desktop unless a test says otherwise; jsdom has no matchMedia of its own. */
function screenSize(phone: boolean) {
  vi.stubGlobal("matchMedia", (query: string) =>
    Object.assign(new EventTarget(), { media: query, matches: phone }),
  );
}

beforeEach(() => {
  screenSize(false);
  // The open page is kept in the address.
  location.hash = "";
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("App", () => {
  it("adds a discovered or manual receiver and forgets a saved output", async () => {
    type Row = {
      id: number;
      device: { id: string; name: string; protocol: string; address: string };
      active: boolean;
      status: string;
      checkedAt: number | null;
      lastSeen: number | null;
    };
    const speaker = {
      id: "cast:123",
      name: "Kitchen",
      protocol: "chromecast",
      address: "192.0.2.1:8009",
    };
    let saved: Row[] = [];
    fakeServer({
      "GET /api/v1/setup": () => [200, { needed: false }],
      "GET /api/v1/auth/me": () => [200, admin],
      "GET /api/v1/cast/devices": () => [200, saved],
      "POST /api/v1/cast/discover": () => [200, [speaker]],
      "POST /api/v1/cast/devices": (init) => {
        const body = JSON.parse(String(init?.body)) as {
          name?: string;
          address: string;
          protocol: string;
        };
        const item = {
          id: saved.length + 1,
          active: false,
          status: "available",
          checkedAt: 1,
          lastSeen: 1,
          device: { ...speaker, ...body, id: body.address, name: body.name || speaker.name },
        };
        saved = [...saved, item];
        return [200, item];
      },
      "DELETE /api/v1/cast/devices/1": () => {
        saved = saved.filter((d) => d.id !== 1);
        return [204, null];
      },
    });
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Cast receivers" }));
    fireEvent.click(await screen.findByRole("button", { name: "Scan server network" }));
    fireEvent.click(await screen.findByRole("button", { name: /^Add$/ }));
    await screen.findByRole("button", { name: "Settings for Kitchen" });
    expect(saved[0]?.device.name).toBe("Kitchen");
    expect(screen.getByText("Saved")).toBeTruthy();
    expect(screen.getAllByText("Kitchen")).toHaveLength(2);
    expect(screen.queryByRole("button", { name: /^Add$/ })).toBeNull();
    fireEvent.change(screen.getByLabelText("Device description URL"), {
      target: { value: "http://speaker.local/description.xml" },
    });
    fireEvent.change(screen.getByLabelText("Display name (optional)"), {
      target: { value: "Den" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Add receiver" }));
    await screen.findByText("Den");
    expect(screen.getAllByText("Available").length).toBeGreaterThan(0);
    expect(saved).toHaveLength(2);
    fireEvent.click(screen.getByRole("button", { name: "Settings for Kitchen" }));
    fireEvent.click(screen.getByRole("button", { name: "Remove Kitchen" }));
    // Removing asks first.
    expect(saved).toHaveLength(2);
    fireEvent.click(screen.getByRole("button", { name: "Remove receiver" }));
    await screen.findByRole("button", { name: /^Add$/ });
    expect(saved.map((s) => s.device.name)).toEqual(["Den"]);
  });

  it("saves video preferences per TV and hides them for speakers", async () => {
    const device = {
      name: "TV",
      protocol: "chromecast",
      id: "cast:123",
      address: "192.0.2.1:8009",
    };
    let display = { mode: "audioOnly", quality: "720p30", encoder: "auto" };
    const row = { device, id: 1, status: "available", checkedAt: 1, lastSeen: 1, active: false };
    fakeServer({
      "GET /api/v1/setup": () => [200, { needed: false }],
      "GET /api/v1/auth/me": () => [200, admin],
      "GET /api/v1/cast/devices": () => [
        200,
        [
          {
            ...row,
            active: true,
            display,
            activeVideo: { width: 3840, height: 2160, fps: 60, encoder: "nvenc", hlsFmp4: true },
          },
          {
            ...row,
            id: 2,
            device: { ...device, name: "Speaker", audioOnly: true },
            display,
            playbackNote: "Sonos did not request the audio file.",
          },
        ],
      ],
      "PUT /api/v1/cast/devices/1/display": (init) => {
        display = JSON.parse(String(init?.body)) as typeof display;
        return [200, { ...row, display }];
      },
    });
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Cast receivers" }));
    expect(
      await screen.findByText(/3840 × 2160 · 60 fps · HEVC \/ HLS · NVIDIA NVENC/),
    ).toBeTruthy();
    expect(screen.getByText("Sonos did not request the audio file.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Settings for Speaker" }));
    expect(screen.queryByLabelText("TV display")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    fireEvent.click(screen.getByRole("button", { name: "Settings for TV" }));
    const mode = await screen.findByLabelText("TV display");
    expect(screen.queryByLabelText("Video quality")).toBeNull();
    expect(screen.queryByLabelText("Video bitrate")).toBeNull();
    expect(screen.queryByLabelText("Cover glow")).toBeNull();
    fireEvent.click(mode);
    fireEvent.click(screen.getByRole("option", { name: "Listening Room" }));
    const quality = await screen.findByLabelText("Video quality");
    expect(screen.getByLabelText("Video bitrate").textContent).toContain("High · 4 Mbps");
    expect(screen.getByLabelText("Cover glow").textContent).toContain("Subtle");
    expect(screen.getByText(/lossy AAC/)).toBeTruthy();
    fireEvent.click(quality);
    fireEvent.click(screen.getByRole("option", { name: "1080p · 60 fps" }));
    await waitFor(() =>
      expect(display).toEqual({ mode: "listeningRoom", quality: "1080p60", encoder: "auto" }),
    );
    expect(screen.queryByLabelText("4K streaming format")).toBeNull();
    const bitrate = screen.getByLabelText("Video bitrate");
    fireEvent.click(bitrate);
    expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual([
      "Low · 4.5 Mbps",
      "Standard · 6.5 Mbps",
      "High · 12 Mbps",
      "Ultra · 18 Mbps",
      "Maximum · 30 Mbps",
    ]);
    fireEvent.click(screen.getByRole("option", { name: "Maximum · 30 Mbps" }));
    await waitFor(() => expect(bitrate.textContent).toContain("Maximum · 30 Mbps"));
    fireEvent.click(quality);
    fireEvent.click(screen.getByRole("option", { name: "4K · 60 fps" }));
    await screen.findByText(/Auto uses 1080p at 60 fps/);
    expect(display).toEqual({
      mode: "listeningRoom",
      quality: "2160p60",
      encoder: "auto",
      bitrate: "maximum",
    });
    expect(bitrate.textContent).toContain("Maximum · 40 Mbps");
    const format = screen.getByLabelText("4K streaming format");
    expect(format.textContent).toContain("HEVC · HLS");
    fireEvent.click(format);
    fireEvent.click(screen.getByRole("option", { name: "HEVC · DASH" }));
    await waitFor(() => expect(format.textContent).toContain("HEVC · DASH"));
    fireEvent.click(bitrate);
    fireEvent.click(screen.getByRole("option", { name: "Standard · 16 Mbps" }));
    await waitFor(() => expect(bitrate.textContent).toContain("Standard · 16 Mbps"));
    fireEvent.click(screen.getByLabelText("Cover glow"));
    fireEvent.click(screen.getByRole("option", { name: "Lively" }));
    await waitFor(() =>
      expect(display).toMatchObject({
        quality: "2160p60",
        bitrate: "standard",
        glow: "lively",
        chromecast4k: "dash",
      }),
    );
    expect(screen.queryByLabelText("Visualizer style")).toBeNull();
    fireEvent.click(mode);
    fireEvent.click(screen.getByRole("option", { name: "Visualizer" }));
    const style = await screen.findByLabelText("Visualizer style");
    expect(style.textContent).toContain("Spectrum · Bars");
    fireEvent.click(style);
    expect(screen.getAllByRole("option")).toHaveLength(8);
    fireEvent.click(screen.getByRole("option", { name: "Meters · Needles" }));
    await waitFor(() => expect(style.textContent).toContain("Meters · Needles"));
    fireEvent.click(screen.getByLabelText("Ambient sound"));
    fireEvent.click(screen.getByRole("option", { name: "Fill the screen" }));
    await waitFor(() =>
      expect(display).toMatchObject({
        mode: "visualizer",
        visualizer: "needles",
        ambient: "screen",
        glow: "lively",
      }),
    );
  });

  it("edits a speaker's loudness normalization apart from the status poll and saves it whole", async () => {
    const device = {
      name: "Kitchen",
      protocol: "sonos",
      id: "sonos:1",
      address: "192.0.2.5:1400",
      audioOnly: true,
    };
    let stored = { mode: "off", source: "measured", targetLufs: -18, peakProtection: true };
    const sent: unknown[] = [];
    fakeServer({
      "GET /api/v1/setup": () => [200, { needed: false }],
      "GET /api/v1/auth/me": () => [200, admin],
      "GET /api/v1/cast/devices": () => [
        200,
        [
          {
            device,
            id: 7,
            status: "available",
            checkedAt: 1,
            lastSeen: 1,
            active: true,
            activeAudio: {
              codec: "FLAC",
              sampleRate: 44100,
              bitDepth: 16,
              channels: 2,
              converted: true,
              normalization: {
                mode: "album",
                source: "measured",
                gainMilliDb: -6021,
                peakLimited: false,
              },
            },
          },
        ],
      ],
      "GET /api/v1/cast/devices/7/normalization": () => [200, stored],
      "GET /api/v1/cast/devices/7/crossfade": () => [200, { enabled: false, seconds: 6 }],
      "PUT /api/v1/cast/devices/7/normalization": (init) => {
        stored = JSON.parse(String(init?.body)) as typeof stored;
        sent.push(stored);
        return [200, stored];
      },
    });
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Cast receivers" }));
    expect(await screen.findByText(/Level −6.02 dB, album levels, measured/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Settings for Kitchen" }));
    fireEvent.click(screen.getByRole("button", { name: "Audio settings for Kitchen" }));
    const group = await screen.findByRole("group", { name: "Audio for Kitchen" });
    const save = await within(group).findByRole("button", { name: "Save audio settings" });
    expect((save as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(within(group).getByRole("radio", { name: "Track" }));
    fireEvent.change(within(group).getByRole("slider", { name: "Target loudness" }), {
      target: { value: "-14" },
    });
    expect(sent).toEqual([]);
    fireEvent.click(save);
    await waitFor(() =>
      expect(sent).toEqual([
        { mode: "track", source: "measured", targetLufs: -14, peakProtection: true },
      ]),
    );
    await waitFor(() => expect((save as HTMLButtonElement).disabled).toBe(true));
  });

  it("plots the reported playhead for the app's trace, excluding other sessions", async () => {
    const traceId = "0123456789abcdef";
    fakeServer({
      "GET /api/v1/setup": () => [200, { needed: false }],
      "GET /api/v1/auth/me": () => [200, admin],
      "GET /api/v1/streams": () => [
        200,
        [
          {
            id: "stream-1",
            traceId,
            user: "Alex",
            client: { device: "Laptop", app: "Tonearm" },
            network: "local",
            track: { title: "Test", album: "Record", artist: "Artist", durationSec: 160 },
            state: "playing",
            positionSec: 30,
            delivery: { kind: "original", format: "FLAC", bitrateKbps: 1050 },
            transport: "bitPerfect",
          },
        ],
      ],
      "GET /api/v1/diagnostics": () => [
        200,
        [
          { seq: 1, atMs: 1000, session: traceId, metric: "playing", value: 0 },
          { seq: 2, atMs: 1000, session: traceId, metric: "positionMs", value: 30000 },
          { seq: 3, atMs: 1001, session: "rx-8", metric: "positionMs", value: 15000 },
        ],
      ],
    });
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Now streaming" }));
    fireEvent.click(await screen.findByRole("button", { name: "Timeline" }));
    expect(await screen.findByText("Position")).toBeTruthy();
    expect(screen.getByText("0:30", { selector: "dd" })).toBeTruthy();
    expect(screen.queryByText("0:15")).toBeNull();
  });

  it("shows one receiver's timeline and keeps a previewed report still", async () => {
    const sample = (seq: number, session: string, metric: string) => ({
      seq,
      atMs: seq * 1000,
      session,
      metric,
      value: 0,
    });
    const journal = [sample(1, "rx-8", "playing"), sample(2, "0123456789abcdef", "error")];
    let gone = false;
    const marks: unknown[] = [];
    fakeServer({
      "GET /api/v1/setup": () => [200, { needed: false }],
      "GET /api/v1/auth/me": () => [200, admin],
      "GET /api/v1/cast/devices": () => [
        200,
        [
          {
            device: { name: "Den", protocol: "sonos", id: "d", address: "x", audioOnly: true },
            id: 8,
            status: "available",
            checkedAt: 1,
            lastSeen: 1,
            active: true,
          },
        ],
      ],
      "GET /api/v1/diagnostics": () => [200, journal],
      "POST /api/v1/diagnostics/mark": (init) => {
        marks.push(JSON.parse(String(init?.body)));
        if (gone) return [404, { error: { code: "not_found", message: "session" } }];
        const mark = sample(3, "rx-8", "mark");
        journal.push(mark);
        return [200, mark];
      },
    });
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Cast receivers" }));
    fireEvent.click(await screen.findByRole("button", { name: "Timeline of Den" }));
    expect(await screen.findByRole("button", { name: /Playing/, hidden: true })).toBeTruthy();
    expect(screen.queryByText("Playback error")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Preview report", hidden: true }));
    const report = screen.getByLabelText("Report");
    const text = JSON.stringify([sample(1, "rx-8", "playing")], null, 2);
    expect(report.textContent).toBe(text);
    fireEvent.click(screen.getByRole("button", { name: "Mark glitch", hidden: true }));
    expect(await screen.findByRole("button", { name: /Glitch marked/, hidden: true })).toBeTruthy();
    expect(marks).toEqual([{ session: "rx-8" }]);
    expect(report.textContent).toBe(text);
    gone = true;
    fireEvent.click(screen.getByRole("button", { name: "Mark glitch", hidden: true }));
    expect(await screen.findByText(/no longer has measurements/)).toBeTruthy();
  });

  it("edits a receiver's crossfade beside its loudness and explains video playback", async () => {
    let stored: unknown = { enabled: true, seconds: 6 };
    let refuse = true;
    const sent: unknown[] = [];
    fakeServer({
      "GET /api/v1/setup": () => [200, { needed: false }],
      "GET /api/v1/auth/me": () => [200, admin],
      "GET /api/v1/cast/devices": () => [
        200,
        [
          {
            device: {
              name: "Den",
              protocol: "chromecast",
              id: "cast:1",
              address: "192.0.2.6:8009",
              audioOnly: false,
            },
            display: { mode: "listeningRoom", quality: "720p30", encoder: "auto" },
            id: 8,
            status: "available",
            checkedAt: 1,
            lastSeen: 1,
            active: false,
          },
        ],
      ],
      // Loudness can't be read here; crossfade stays usable.
      "GET /api/v1/cast/devices/8/crossfade": () => [200, stored],
      "PUT /api/v1/cast/devices/8/crossfade": (init) => {
        const next: unknown = JSON.parse(String(init?.body));
        sent.push(next);
        if (refuse) return [500, { error: { code: "internal", message: "Try again" } }];
        stored = next;
        return [200, stored];
      },
    });
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Cast receivers" }));
    fireEvent.click(await screen.findByRole("button", { name: "Settings for Den" }));
    fireEvent.click(await screen.findByRole("button", { name: "Audio settings for Den" }));
    const group = within(await screen.findByRole("group", { name: "Audio for Den" }));
    const smart = await group.findByRole("checkbox", { name: /Smart fades/ });
    expect(group.getByText(/^Available with audio-only playback/)).toBeTruthy();
    const save = group.getByRole("button", { name: "Save audio settings" }) as HTMLButtonElement;
    // Back to where it was: nothing to save.
    fireEvent.click(smart);
    expect(save.disabled).toBe(false);
    fireEvent.click(smart);
    expect(save.disabled).toBe(true);
    fireEvent.click(smart);
    fireEvent.click(save);
    await waitFor(() => expect(sent).toHaveLength(1));
    // A failed save keeps the edit to try again.
    await waitFor(() => expect(save.disabled).toBe(false));
    expect(group.getByRole("slider", { name: "Maximum overlap" })).toBeTruthy();
    refuse = false;
    fireEvent.click(save);
    await waitFor(() => expect(save.disabled).toBe(true));
    expect(sent.at(-1)).toEqual({ enabled: true, seconds: 6, smart: true });
  });

  it("keeps a receiver edit when an earlier audio settings request finishes late", async () => {
    fakeServer({
      "GET /api/v1/setup": () => [200, { needed: false }],
      "GET /api/v1/auth/me": () => [200, admin],
      "GET /api/v1/cast/devices": () => [
        200,
        [{ id: 8, device: { name: "Den", protocol: "chromecast", audioOnly: true } }],
      ],
      "GET /api/v1/cast/devices/8/crossfade": () => [200, { enabled: true, seconds: 6 }],
    });
    let finish!: () => void;
    vi.spyOn(api, "castCrossfade").mockReturnValueOnce(
      new Promise((resolve) => {
        finish = () => resolve({ enabled: true, seconds: 3 });
      }),
    );
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Cast receivers" }));
    fireEvent.click(await screen.findByRole("button", { name: "Settings for Den" }));
    const toggle = await screen.findByRole("button", { name: "Audio settings for Den" });
    fireEvent.click(toggle);
    fireEvent.click(toggle);
    fireEvent.click(toggle);
    fireEvent.click(await screen.findByRole("checkbox", { name: /Smart fades/ }));
    await act(async () => finish());
    const slider = screen.getByRole("slider", { name: "Maximum overlap" }) as HTMLInputElement;
    expect(slider.value).toBe("6");
  });

  it("shows a previously added Chromecast in the server scan under its advertised name", async () => {
    const receiver = {
      id: "cast:123",
      name: "Living room TV",
      protocol: "chromecast",
      address: "192.0.2.1:8009",
    };
    const saved = {
      id: 1,
      device: { ...receiver, id: `cast@${receiver.address}`, name: "My streamer" },
      active: false,
      status: "available",
      checkedAt: 1,
      lastSeen: 1,
    };
    fakeServer({
      "GET /api/v1/setup": () => [200, { needed: false }],
      "GET /api/v1/auth/me": () => [200, admin],
      "GET /api/v1/cast/devices": () => [200, [saved]],
      "POST /api/v1/cast/discover": () => [200, [receiver]],
    });
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Cast receivers" }));
    await screen.findByRole("button", { name: "Settings for My streamer" });
    fireEvent.click(screen.getByRole("button", { name: "Scan server network" }));
    await screen.findByText("Living room TV");
    expect(screen.getByText("Saved")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Add$/ })).toBeNull();
  });

  it("asks for the admin account on first run", async () => {
    fakeServer({ "GET /api/v1/setup": () => [200, { needed: true }] });
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Create the admin account" })).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Password"), { target: { value: "one password" } });
    fireEvent.change(screen.getByLabelText("Repeat password"), { target: { value: "another" } });
    expect(screen.getByText("The passwords don't match.")).toBeTruthy();
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Create account" }).disabled).toBe(
      true,
    );
  });

  it("signs in and shows the overview", async () => {
    fakeServer({
      "GET /api/v1/setup": () => [200, { needed: false }],
      "GET /api/v1/auth/me": unauthorized,
      "POST /api/v1/auth/login": (init) => {
        const { password } = JSON.parse(String(init?.body)) as { password: string };
        return password === "correct horse"
          ? [200, { token: "tas_x", user: admin }]
          : [
              401,
              { error: { code: "invalid_credentials", message: "Wrong username or password." } },
            ];
      },
      "GET /api/v1/library/stats": () => [
        200,
        {
          artists: 3,
          albums: 4,
          tracks: 40,
          durationMs: 9_000_000,
          sizeBytes: 2_000_000_000,
          filesWithErrors: 0,
        },
      ],
      "GET /api/v1/scans": () => [200, []],
    });
    render(<App />);
    fireEvent.change(await screen.findByLabelText("Username"), { target: { value: "admin" } });
    fireEvent.change(screen.getByLabelText("Password"), { target: { value: "nope nope" } });
    fireEvent.click(screen.getByRole("button", { name: "Sign in" }));
    expect((await screen.findByRole("alert")).textContent).toBe("Wrong username or password.");

    fireEvent.change(screen.getByLabelText("Password"), { target: { value: "correct horse" } });
    fireEvent.click(screen.getByRole("button", { name: "Sign in" }));
    expect(await screen.findByRole("heading", { name: "Overview" })).toBeTruthy();
    const library = within(await screen.findByRole("region", { name: "Library" }));
    expect(library.getByText("Tracks").nextElementSibling?.textContent).toBe("40");
    expect(library.getByText("Playing time").nextElementSibling?.textContent).toBe("2.5 h");
    // A part that can't be read leaves the others alone.
    const users = within(screen.getByRole("region", { name: "Users" }));
    expect(await users.findByText(/couldn’t be loaded/)).toBeTruthy();
    expect(screen.getByText("Signed in as admin")).toBeTruthy();
  });

  it("lists what needs attention on the overview and leads to it", async () => {
    fakeServer({
      "GET /api/v1/setup": () => [200, { needed: false }],
      "GET /api/v1/auth/me": () => [200, admin],
      "GET /api/v1/library/stats": () => [
        200,
        { artists: 1, albums: 1, tracks: 9, durationMs: 1, sizeBytes: 1, filesWithErrors: 2 },
      ],
      "GET /api/v1/library/roots": () => [
        200,
        [{ id: 1, path: "/music", available: false, trackCount: 9, createdAt: 0, excludes: [] }],
      ],
      "GET /api/v1/library/moves": () => [200, { moves: [] }],
    });
    render(<App />);
    const card = within(await screen.findByRole("region", { name: "Needs attention" }));
    expect(await card.findByText("2 files couldn’t be read")).toBeTruthy();
    fireEvent.click(card.getByRole("button", { name: "1 library folder not found" }));
    expect(await screen.findByRole("heading", { name: "Folders & scans" })).toBeTruthy();
  });

  it("uses a tab bar on phones with the other pages under More", async () => {
    screenSize(true);
    fakeServer({
      "GET /api/v1/setup": () => [200, { needed: false }],
      "GET /api/v1/auth/me": () => [200, admin],
      "GET /api/v1/library/stats": () => [
        200,
        { artists: 0, albums: 0, tracks: 0, durationMs: 0, sizeBytes: 0, filesWithErrors: 0 },
      ],
      "GET /api/v1/scans": () => [200, []],
      "GET /api/v1/users": () => [
        200,
        [{ ...admin, displayName: null, lastSeenAt: null, sessions: 1, tokens: 0 }],
      ],
    });
    render(<App />);
    const tabs = await screen.findByRole("navigation", { name: "Server" });
    expect(Array.from(tabs.querySelectorAll("button"), (b) => b.textContent)).toEqual([
      "Overview",
      "Library",
      "Streaming",
      "More",
    ]);
    fireEvent.click(screen.getByRole("button", { name: "More" }));
    const more = screen.getByRole("navigation", { name: "More pages", hidden: true });
    fireEvent.click(within(more).getByRole("button", { name: "Users", hidden: true }));
    expect(await screen.findByRole("heading", { name: "Users", level: 1 })).toBeTruthy();
    expect(screen.getByRole("button", { name: "More" }).getAttribute("aria-current")).toBe("page");
    // Table cells carry their column name for the stacked phone rows.
    expect((await screen.findByText("Never")).getAttribute("data-label")).toBe("Last active");
  });

  it("tells listeners the admin is for admins", async () => {
    fakeServer({
      "GET /api/v1/setup": () => [200, { needed: false }],
      "GET /api/v1/auth/me": () => [
        200,
        { ...admin, username: "sam", role: "user", scopes: ["read", "stream"] },
      ],
    });
    render(<App />);
    expect(await screen.findByText("This page is for admins")).toBeTruthy();
  });
});

it("saves UPnP compatibility settings and limits test playback to the selected idle receiver", async () => {
  const device = {
    name: "Console",
    id: "upnp:console",
    address: "http://example.test/desc",
    protocol: "upnp",
  };
  const info = {
    model: "Console",
    audio: ["audio/flac"],
    video: ["video/mp4"],
    nextUri: true,
    muted: false,
    volume: 22,
    sonos: null,
    hevc: true,
  };
  const row = {
    device,
    id: 1,
    status: "available",
    checkedAt: 1,
    lastSeen: 1,
    active: false,
    info,
    display: { mode: "audioOnly", quality: "720p30", encoder: "auto" },
  };
  const session = {
    state: "stopped",
    sessionId: "example",
    revision: 5,
    loadId: 1,
    repeat: "off",
    queue: [] as number[],
  };
  const commands: unknown[] = [];
  fakeServer({
    "GET /api/v1/setup": () => [200, { needed: false }],
    "GET /api/v1/auth/me": () => [200, admin],
    "GET /api/v1/cast/devices": () => [200, [row]],
    "PUT /api/v1/cast/devices/1/display": (init) => {
      row.display = JSON.parse(String(init?.body)) as typeof row.display;
      return [200, row];
    },
    "GET /api/v1/search": () => [
      200,
      { tracks: [{ id: 7, title: "Night Ferry", artist: { name: "Artist" } }] },
    ],
    "POST /api/v1/cast/devices/1/check": () => [200, row],
    "GET /api/v1/cast/devices/1/session": () => [200, session],
    "POST /api/v1/cast/devices/1/session": (init) => {
      commands.push(JSON.parse(String(init?.body)));
      row.active = true;
      Object.assign(session, { state: "playing", revision: 6, loadId: 2, queue: [7] });
      return [200, session];
    },
  });
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Cast receivers" }));
  fireEvent.click(await screen.findByRole("button", { name: "Settings for Console" }));
  fireEvent.click(await screen.findByLabelText("TV display"));
  fireEvent.click(screen.getByRole("option", { name: "Visualizer" }));
  fireEvent.click(await screen.findByLabelText("Video quality"));
  fireEvent.click(screen.getByRole("option", { name: "1080p · 30 fps" }));
  await waitFor(() =>
    expect(screen.getByLabelText("Video bitrate").textContent).toContain("High · 8 Mbps"),
  );
  fireEvent.click(screen.getByLabelText("Cover glow"));
  fireEvent.click(screen.getByRole("option", { name: "Off" }));
  await waitFor(() => expect(row.display).toMatchObject({ glow: "off" }));
  fireEvent.click(await screen.findByText("Compatibility and diagnostics"));
  expect(screen.getByText(/HEVC advertised/)).toBeTruthy();
  fireEvent.click(screen.getByLabelText("Maximum sample rate"));
  fireEvent.click(screen.getByRole("option", { name: "48 kHz" }));
  await waitFor(() => expect(row.display).toMatchObject({ upnp: { audio: { maxRate: 48000 } } }));
  fireEvent.click(screen.getByLabelText(/Preload the next track/));
  await waitFor(() =>
    expect(row.display).toMatchObject({
      mode: "visualizer",
      quality: "1080p30",
      glow: "off",
      upnp: { audio: { maxRate: 48000 }, preload: true },
    }),
  );
  fireEvent.change(screen.getByLabelText("Find a track"), { target: { value: "Night" } });
  fireEvent.click(screen.getByRole("button", { name: "Search" }));
  fireEvent.click(await screen.findByRole("button", { name: "Play test track" }));
  const stop = await screen.findByRole("button", { name: "Stop test" });
  expect(commands).toEqual([
    {
      sessionId: "example",
      revision: 5,
      pauseHistory: true,
      command: { type: "load", ids: [7], index: 0 },
    },
  ]);
  // Another controller starts the exact same track before the admin clicks Stop.
  session.loadId++;
  fireEvent.click(stop);
  await screen.findByText(/Playback has changed/);
  expect(commands).toHaveLength(1);
});

it("keeps an artist origin draft open when changing between sidebar and tab layouts", async () => {
  const media = Object.assign(new EventTarget(), { media: "", matches: false });
  vi.stubGlobal("matchMedia", () => media);
  fakeServer({
    "GET /api/v1/setup": () => [200, { needed: false }],
    "GET /api/v1/auth/me": () => [200, admin],
    "GET /api/v1/scans": () => [200, []],
    "POST /api/v1/discovery/map": () => [
      200,
      {
        unknown: 1,
        total: 1,
        items: [{ artistId: 1, artist: "Tove", trackCount: 3, trackId: 1, origin: null }],
      },
    ],
  });
  render(<App />);
  fireEvent.click(await screen.findByText("Folders & scans"));
  fireEvent.click(await screen.findByRole("button", { name: "Place Tove" }));
  const place = screen.getByLabelText("Place");
  fireEvent.change(place, { target: { value: "Bergen" } });
  for (const compact of [true, false]) {
    act(() => {
      media.matches = compact;
      media.dispatchEvent(new Event("change"));
    });
    expect(screen.getByDisplayValue("Bergen")).toBe(place);
    expect(!!screen.queryByRole("button", { name: "More" })).toBe(compact);
  }
});
