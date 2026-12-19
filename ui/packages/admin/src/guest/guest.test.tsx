import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import {
  apiBase,
  captureInvitation,
  guestApi,
  guestSession,
  isListenPath,
  positionNow,
  type GuestView,
} from "./guestApi";
import { GuestPage } from "./GuestPage";

const song = (id: number, title: string) => ({
  id,
  title,
  artist: "Lena Osk",
  album: "Quiet",
  durationMs: 200_000,
});
const room = (patch: Partial<GuestView> = {}): GuestView => ({
  id: "room_1",
  name: "Kitchen",
  expiresAt: Date.now() + 3_600_000,
  serverMs: 1_000,
  playback: { state: "playing", current: song(1, "Harbour"), positionMs: 0, observedAt: 1_000 },
  queued: null,
  held: false,
  requests: [
    {
      id: 3,
      track: song(2, "Low Tide"),
      votes: 1,
      voted: false,
      mine: false,
      requestedBy: "Ana",
      queuing: false,
    },
  ],
  ...patch,
});

const fetchMock = vi.fn();
const json = (status: number, body: unknown) =>
  new Response(body === null ? null : JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });

beforeEach(() => {
  vi.stubGlobal("fetch", fetchMock);
  history.replaceState(null, "", "/listen");
});
afterEach(() => {
  cleanup();
  fetchMock.mockReset();
  vi.unstubAllGlobals();
  sessionStorage.clear();
});

describe("guest link", () => {
  it("recognises the guest page, also behind a prefix", () => {
    expect(isListenPath("/listen")).toBe(true);
    expect(isListenPath("/music/listen/")).toBe(true);
    expect(isListenPath("/listening")).toBe(false);
    expect(isListenPath("/")).toBe(false);
  });

  it("reads the invitation once and removes it from the address bar", () => {
    history.replaceState(null, "", "/music/listen#room=room_1&invite=tai_secret");
    expect(captureInvitation()).toEqual({ room: "room_1", invite: "tai_secret" });
    expect(location.hash).toBe("");
    expect(location.pathname).toBe("/music/listen");
  });

  it("finds the API next to the page", () => {
    expect(apiBase("https://music.example/listen").href).toBe("https://music.example/api/v1/");
    expect(apiBase("https://music.example/music/listen/?x#y").href).toBe(
      "https://music.example/music/api/v1/",
    );
  });

  it("sends no cookies, the bearer token and JSON, and reads JSON errors", async () => {
    fetchMock.mockResolvedValueOnce(json(429, { error: { code: "busy", message: "Slow down." } }));
    await expect(
      guestApi.act(
        { room: "room_1", token: "tok", guestId: 2 },
        { type: "vote", requestId: 3, up: true },
      ),
    ).rejects.toMatchObject({ message: "Slow down.", status: 429 });
    const [url, init] = fetchMock.mock.calls[0] as [URL, RequestInit];
    expect(String(url)).toBe(`${location.origin}/api/v1/rooms/room_1/guest`);
    expect(init.credentials).toBe("omit");
    expect(init.headers).toMatchObject({
      Authorization: "Bearer tok",
      "Content-Type": "application/json",
    });
    expect(JSON.parse(init.body as string)).toEqual({ type: "vote", requestId: 3, up: true });
  });

  it("projects a playing position", () => {
    expect(positionNow(room({ serverMs: 2_000 }), 0, 1_000)).toBe(2_000);
  });
});

describe("guest page", () => {
  it("joins with a name, then votes", async () => {
    fetchMock.mockImplementation(async (url: URL, init: RequestInit) => {
      const path = new URL(url).pathname;
      if (path.endsWith("/join")) return json(200, { token: "tok", guestId: 2, room: room() });
      if (init.method === "POST") return json(200, room({ serverMs: 2_000 }));
      return json(200, room());
    });
    render(<GuestPage invitation={{ room: "room_1", invite: "tai_x" }} />);
    fireEvent.change(screen.getByLabelText("Your name"), { target: { value: "  Bo " } });
    fireEvent.click(screen.getByRole("button", { name: "Join" }));
    await screen.findByRole("heading", { name: "Kitchen" });
    const join = fetchMock.mock.calls.find(([u]) => String(u).endsWith("/join")) as [
      URL,
      RequestInit,
    ];
    expect(JSON.parse(join[1].body as string)).toEqual({ invite: "tai_x", name: "Bo" });
    // The token stays in this tab; the invitation isn't stored.
    expect(guestSession.load()).toEqual({ room: "room_1", token: "tok", guestId: 2 });
    expect(sessionStorage.getItem("tonearm.guest")).not.toContain("tai_x");

    fireEvent.click(screen.getByRole("button", { name: "Vote for Low Tide" }));
    await waitFor(() =>
      expect(
        fetchMock.mock.calls.some(
          ([, init]) =>
            (init as RequestInit).method === "POST" &&
            String((init as RequestInit).body).includes('"vote"'),
        ),
      ).toBe(true),
    );
  });

  it("offers to rejoin when the session is no longer valid", async () => {
    guestSession.save({ room: "room_1", token: "old", guestId: 2 });
    fetchMock.mockResolvedValue(
      json(401, { error: { code: "unauthorized", message: "Join again." } }),
    );
    render(<GuestPage invitation={{ room: "room_1", invite: "tai_x" }} />);
    await screen.findByText("You’re no longer in the room");
    expect(guestSession.load()).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Join again" }));
    expect(screen.getByLabelText("Your name")).toBeTruthy();
  });

  it("explains a link without an invitation", () => {
    render(<GuestPage invitation={null} />);
    expect(screen.getByText("This link doesn’t open a room")).toBeTruthy();
  });
});
