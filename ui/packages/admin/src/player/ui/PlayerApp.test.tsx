import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { Playlist, RemoteState, Track } from "../client";
import { createSessionStore, type SessionStore } from "../session";
import { Entry } from "./Entry";
import { Nav } from "./nav";

// jsdom has no modal dialogs.
HTMLDialogElement.prototype.showModal = function () {
  this.open = true;
};
HTMLDialogElement.prototype.close = function () {
  this.open = false;
};

const track = (id: number, title: string): Track => ({
  id,
  title,
  fileName: `${id}.flac`,
  composer: null,
  fileSize: 123,
  folder: { rootId: 1, rootName: "Music", path: "" },
  trackNumber: id,
  discNumber: 1,
  format: {
    codec: "FLAC",
    channels: 2,
    sampleRate: 48000,
    bitDepth: 24,
    bitrateKbps: null,
    lossless: true,
  },
  startMs: 0,
  endMs: null,
  durationMs: 60000,
  year: null,
  genre: null,
  hasLyrics: false,
  artist: { id: 2, name: "North Harbour" },
  albumArtist: { id: 2, name: "North Harbour" },
  album: { id: 3, name: "Tidal Maps" },
});
const first = track(1, "First Light");
const third = track(3, "Slow Tide");
const tracks = [first, track(2, "Copper Wire"), third];

const playlist = (over: Partial<Playlist> = {}): Playlist => ({
  id: "p1",
  name: "Evening drift",
  description: "",
  role: "owner",
  ownerName: "lee",
  memberCount: 0,
  trackCount: 3,
  durationMs: 180000,
  artworkIds: [],
  updatedAt: 0,
  entries: [
    { entryId: "a", trackId: 1, track: first },
    { entryId: "b", trackId: 99, track: null },
    { entryId: "c", trackId: 3, track: third },
  ],
  ...over,
});
const remote: RemoteState = {
  sessionId: "stream",
  revision: 7,
  queue: [2, 77],
  index: 0,
  positionMs: 200,
  shuffle: false,
  repeat: "off",
  state: "playing",
  volume: 54,
  error: null,
};

type Answer = (init: RequestInit | undefined) => [number, unknown];
const fail = (status: number, message: string): [number, unknown] => [
  status,
  { error: { code: "error", message } },
];
let routes: Record<string, Answer>;
let requests: { key: string; body: unknown }[];
let session: SessionStore;
let nav: Nav;

const body = (key: string) => requests.filter((r) => r.key === key).at(-1)?.body;

beforeEach(() => {
  requests = [];
  routes = {
    "GET /session": () => [
      200,
      {
        context: "tab",
        user: { id: 4, username: "lee", displayName: null },
        audio: { flac: true, mp3: true },
      },
    ],
    "GET /tracks": () => [200, { items: tracks, total: 3 }],
    "GET /albums": () => [200, { items: [], total: 0 }],
    "GET /playlists": () => [200, [playlist()]],
    "GET /playlists/p1": () => [200, playlist()],
  };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = new URL(String(input), "http://localhost");
      const key = `${init?.method ?? "GET"} ${url.pathname.replace("/api/v1/player", "")}`;
      requests.push({ key, body: init?.body ? JSON.parse(String(init.body)) : undefined });
      const [status, data] = routes[key]?.(init) ?? fail(404, `No route ${key}`);
      return new Response(data === null ? null : JSON.stringify(data), { status });
    }),
  );
  vi.stubGlobal("matchMedia", (query: string) =>
    Object.assign(new EventTarget(), { media: query, matches: false }),
  );
  vi.stubGlobal("scrollTo", vi.fn());
  vi.spyOn(HTMLMediaElement.prototype, "canPlayType").mockReturnValue("probably");
  vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue();
});

afterEach(() => {
  cleanup();
  session.dispose();
  nav.dispose();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  history.replaceState(null, "", "/");
});

async function open(path = "/player/tracks") {
  history.replaceState(null, "", path);
  session = createSessionStore();
  nav = new Nav();
  render(<Entry session={session} nav={nav} />);
  await act(() => session.restore());
}
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));

async function pickRemote() {
  routes["GET /outputs"] = () => [
    200,
    {
      players: [],
      receivers: [{ id: "den", name: "Den", protocol: "upnp", status: "ready", active: true }],
    },
  ];
  click(/This browser/);
  fireEvent.click(await screen.findByRole("button", { name: /^Den.*UPnP/ }));
  await waitFor(() =>
    expect(screen.getByRole<HTMLButtonElement>("button", { name: /^Den.*UPnP/ }).disabled).toBe(
      false,
    ),
  );
  click("Close");
}

describe("the way in", () => {
  it("signs in once, says why it failed, then opens the page that was asked for", async () => {
    routes["GET /session"] = () => fail(401, "Sign in.");
    routes["POST /login"] = () => fail(401, "That username and password don't match.");
    await open("/player/playlists");
    const submit = () => fireEvent.submit(screen.getByLabelText("Password"));
    fireEvent.change(screen.getByLabelText("Username"), { target: { value: "lee" } });
    fireEvent.change(screen.getByLabelText("Password"), { target: { value: "wrong" } });
    submit();
    submit();
    expect((await screen.findByRole("alert")).textContent).toContain("don't match");
    expect(requests.filter((r) => r.key === "POST /login")).toHaveLength(1);
    expect(screen.getByLabelText<HTMLInputElement>("Password").value).toBe("");
    routes["POST /login"] = () => [
      200,
      {
        context: "tab",
        user: { id: 4, username: "lee", displayName: null },
        audio: { flac: true, mp3: true },
      },
    ];
    fireEvent.change(screen.getByLabelText("Password"), { target: { value: "right" } });
    submit();
    expect(await screen.findByRole("button", { name: "Evening drift" })).toBeTruthy();
  });

  it("offers another try when the server is away, without a sign-in form", async () => {
    vi.mocked(fetch).mockRejectedValueOnce(new TypeError("Failed to fetch"));
    await open();
    expect(screen.getByRole("alert").textContent).toContain("Can't reach the server");
    expect(screen.queryByLabelText("Password")).toBeNull();
    click("Try again");
    expect(await screen.findByText("First Light")).toBeTruthy();
  });
});

describe("playing in this browser", () => {
  it("refreshes stale library pages without replacing the active queue", async () => {
    const now = Date.now();
    const time = vi.spyOn(Date, "now").mockReturnValue(now);
    await open();
    fireEvent.click(await screen.findByText("First Light"));
    click("Playlists");
    await screen.findByRole("button", { name: "Evening drift" });
    routes["GET /tracks"] = () => [200, { items: [first, track(4, "New recording")], total: 2 }];
    time.mockReturnValue(now + 31_000);
    click("Tracks");
    expect(await screen.findByText("New recording")).toBeTruthy();
    expect(screen.queryByText("Slow Tide")).toBeNull();
    click("Now playing");
    fireEvent.click(await screen.findByRole("tab", { name: "Queue" }));
    expect(screen.getByText("2 tracks up next")).toBeTruthy();
  });

  it("plays from a list, and offers Play when the browser wants a press first", async () => {
    vi.mocked(HTMLMediaElement.prototype.play).mockRejectedValue(
      new DOMException("no", "NotAllowedError"),
    );
    await open();
    fireEvent.click(await screen.findByText("Copper Wire"));
    const notice = await screen.findByRole("alert");
    expect(notice.textContent).toContain("Press Play to allow audio");
    vi.mocked(HTMLMediaElement.prototype.play).mockResolvedValue();
    fireEvent.click(within(notice).getByRole("button", { name: "Play" }));
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("keeps keyboard focus and the absolute play index when scrolling a large track list", async () => {
    const items = Array.from({ length: 3000 }, (_, i) => track(i + 1, `Song ${i + 1}`));
    routes["GET /tracks"] = () => [200, { items, total: 5000 }];
    let top = 0;
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (
      this: HTMLElement,
    ) {
      if (this.classList.contains("player-tracks")) return new DOMRect(0, top, 800, 174000);
      return new DOMRect(0, 0, 800, 58);
    });
    await open();
    const opener = (await screen.findByText("Song 2")).closest("button");
    const list = screen.getByRole("list", { name: "Tracks" });
    const pane = list.closest(".player-pane__scroll");
    if (!opener || !pane) throw new Error("Missing play button or scrolling pane.");
    Object.defineProperty(pane, "clientHeight", { value: 700 });
    act(() => opener.focus());
    top = -58 * 2000;
    fireEvent.scroll(pane);
    expect(document.activeElement).toBe(opener);
    expect(list.querySelectorAll(".ta-track-row").length).toBeLessThan(60);
    expect(screen.queryByText("Song 100")).toBeNull();
    const title = screen.getByText("Song 2002");
    expect(title.closest("li")?.getAttribute("aria-posinset")).toBe("2002");
    expect(title.closest("li")?.getAttribute("aria-setsize")).toBe("5000");
    fireEvent.click(title);
    await waitFor(() => expect(title.closest("button")?.getAttribute("aria-current")).toBe("true"));
    click("Now playing");
    fireEvent.click(await screen.findByRole("tab", { name: "Queue" }));
    expect(await screen.findByText("998 tracks up next")).toBeTruthy();
    expect(screen.getByText("Song 2003")).toBeTruthy();
  });

  it.each([true, false])(
    "uses a folder size before loading a recursive queue only (recursive %s)",
    async (recursive) => {
      routes["GET /library/folders"] = () => [
        200,
        {
          folder: {
            name: "Huge",
            path: "Huge",
            rootId: 1,
            trackCount: 15000,
            settings: { recursive, shuffle: false },
          },
          tracks,
          parents: [],
          folders: [],
        },
      ];
      routes["GET /library/folders/tracks"] = () => [200, tracks];
      await open("/player/folders");
      fireEvent.click(await screen.findByRole("button", { name: "Play folder" }));
      if (recursive) {
        expect((await screen.findByRole("alert")).textContent).toContain("10,000");
      } else {
        await waitFor(() => expect(HTMLMediaElement.prototype.play).toHaveBeenCalled());
      }
      expect(requests.some((r) => r.key === "GET /library/folders/tracks")).toBe(!recursive);
    },
  );

  it("keeps the queue while pages change", async () => {
    await open();
    fireEvent.click(await screen.findByText("First Light"));
    click("Playlists");
    await screen.findByRole("button", { name: "Evening drift" });
    click("Now playing");
    fireEvent.click(await screen.findByRole("tab", { name: "Queue" }));
    expect(screen.getByText("2 tracks up next")).toBeTruthy();
    click(/Remove Copper Wire/);
    expect(await screen.findByText("1 track up next")).toBeTruthy();
  });
});

describe("another output", () => {
  it("shows that output's own queue, and keeps tracks it can't name", async () => {
    routes["GET /cast/devices/den/session"] = () => [200, remote];
    routes["GET /cast/queue/tracks"] = () => [200, [tracks[1]]];
    await open();
    fireEvent.click(await screen.findByText("First Light"));
    await pickRemote();
    click("Now playing");
    fireEvent.click(await screen.findByRole("tab", { name: "Queue" }));
    expect(await screen.findByText("Unavailable track")).toBeTruthy();
    expect(document.title).toBe("Copper Wire · North Harbour");
    fireEvent.click(screen.getByRole("tab", { name: "Signal path" }));
    expect(screen.queryByText("Playback quality")).toBeNull();
  });

  it("honours Pause history when Play next starts an empty receiver queue", async () => {
    routes["GET /cast/devices/den/session"] = () => [
      200,
      { ...remote, queue: [], state: "stopped" },
    ];
    routes["POST /cast/devices/den/session"] = () => [200, { ...remote, queue: [1] }];
    routes["GET /cast/queue/tracks"] = () => [200, [first]];
    await open();
    await screen.findByText("First Light");
    await pickRemote();
    click(/Den/);
    fireEvent.click(await screen.findByRole("checkbox", { name: /Pause history/ }));
    click("Close");
    click("More for First Light");
    fireEvent.click(await screen.findByRole("menuitem", { name: "Play next" }));
    await waitFor(() =>
      expect(body("POST /cast/devices/den/session")).toMatchObject({
        pauseHistory: true,
        command: { type: "insert", ids: [1], next: true },
      }),
    );
  });

  it("leaves history preferences on the native player", async () => {
    routes["GET /outputs"] = () => [
      200,
      {
        players: [{ id: "studio", name: "Studio", mine: true, state: "paused", output: "USB" }],
        receivers: [],
      },
    ];
    routes["GET /connect/players/studio"] = () => [200, { ...remote, queue: [], state: "stopped" }];
    await open();
    await screen.findByText("First Light");
    click(/This browser/);
    fireEvent.click(await screen.findByRole("button", { name: /^Studio/ }));
    expect(await screen.findByText(/uses its own listening history setting/)).toBeTruthy();
    expect(screen.queryByRole("checkbox", { name: /Pause history/ })).toBeNull();
  });

  it.each([
    "The queue changed on another controller. Try again.",
    "Press Play in the browser to allow audio.",
  ])("shows the specific conflict without retrying a command — %s", async (message) => {
    routes["GET /cast/devices/den/session"] = () => [200, remote];
    routes["GET /cast/queue/tracks"] = () => [200, [tracks[1]]];
    routes["POST /cast/devices/den/session"] = () => fail(409, message);
    await open();
    await screen.findByText("First Light");
    await pickRemote();
    fireEvent.click(await screen.findByRole("button", { name: "Next" }));
    expect(await screen.findByText(message)).toBeTruthy();
    expect(requests.filter((r) => r.key === "POST /cast/devices/den/session")).toHaveLength(1);
  });

  it("says when it can't be reached, and goes back to this browser", async () => {
    routes["GET /cast/devices/den/session"] = () => fail(502, "The receiver didn't answer.");
    await open();
    await screen.findByText("First Light");
    await pickRemote();
    expect((await screen.findByRole("alert")).textContent).toContain("The receiver didn't answer.");
    click("Use this browser");
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
    expect(screen.getByText("Nothing playing in this browser")).toBeTruthy();
  });
});

describe("playlists", () => {
  it("keeps a row for a missing track, and leaves it out of the queue", async () => {
    await open("/player/playlists/p1");
    expect(await screen.findByText("Unavailable track")).toBeTruthy();
    fireEvent.click(screen.getByText("Slow Tide"));
    await waitFor(() => expect(document.title).toBe("Slow Tide · North Harbour"));
  });

  it("lets viewers play but not change", async () => {
    routes["GET /playlists/p1"] = () => [200, playlist({ role: "viewer", ownerName: "sam" })];
    await open("/player/playlists/p1");
    await screen.findByText("Slow Tide");
    expect(screen.queryByRole("button", { name: /^Remove/ })).toBeNull();
    click("More for Evening drift");
    expect(screen.queryByRole("menuitem", { name: /Delete/ })).toBeNull();
    expect(screen.queryByRole("menuitem", { name: /Share/ })).toBeNull();
    expect(screen.getByRole("menuitem", { name: /Leave/ })).toBeTruthy();
  });

  it("loads the other version when someone else changed it first", async () => {
    routes["POST /playlists/p1/tracks/remove"] = () => fail(409, "Stale.");
    await open("/player/playlists/p1");
    await screen.findByText("Slow Tide");
    routes["GET /playlists/p1"] = () => [
      200,
      playlist({ updatedAt: 5, entries: playlist().entries.slice(0, 1), trackCount: 1 }),
    ];
    click(/Remove Slow Tide/);
    expect(await screen.findByText(/Someone else changed this playlist/)).toBeTruthy();
    await waitFor(() => expect(screen.queryByText("Slow Tide")).toBeNull());
    expect(body("POST /playlists/p1/tracks/remove")).toEqual({
      entryIds: ["c"],
      expectedUpdatedAt: 0,
    });
  });
});

describe("signing out", () => {
  it("stays signed in and says so when it fails", async () => {
    routes["POST /logout"] = () => fail(500, "Try later.");
    await open();
    await screen.findByText("First Light");
    click("lee");
    click("Sign out");
    expect(await screen.findByText(/Couldn't sign out/)).toBeTruthy();
    expect(screen.getByText("First Light")).toBeTruthy();
  });
});
