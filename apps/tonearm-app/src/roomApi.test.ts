import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), convertFileSrc: (p: string) => p }));

const { driftText, inviteLink, loopbackLink, positionNow, requestable, syncLabel, sameTarget } =
  await import("./roomApi");

describe("guest links", () => {
  const path = "listen#room=room_abc&invite=tai_xyz";
  it("joins the invite path to the server address without credentials", () => {
    expect(inviteLink("https://music.example", path)).toBe(
      "https://music.example/listen#room=room_abc&invite=tai_xyz",
    );
    expect(inviteLink("https://user:pw@music.example/tonearm?x=1#y", path)).toBe(
      "https://music.example/tonearm/listen#room=room_abc&invite=tai_xyz",
    );
    expect(inviteLink("http://nas.local:8350/tonearm/", path)).toBe(
      "http://nas.local:8350/tonearm/listen#room=room_abc&invite=tai_xyz",
    );
  });
  it("spots links that point back at the guest's own phone", () => {
    expect(loopbackLink("http://localhost:8350/listen")).toBe(true);
    expect(loopbackLink("http://127.0.0.1/listen")).toBe(true);
    expect(loopbackLink("http://[::1]:8350/listen")).toBe(true);
    expect(loopbackLink("http://192.168.1.5:8350/listen")).toBe(false);
  });
});

describe("room playback", () => {
  const song = { id: 1, title: "A", artist: "B", album: "C", durationMs: 200_000 };
  const view = (state: "playing" | "paused") => ({
    serverMs: 10_500,
    playback: { state, current: song, positionMs: 30_000, observedAt: 10_000 },
  });
  it("moves a playing position on by server and local time", () => {
    expect(positionNow(view("playing"), 1_000, 3_000)).toBe(32_500);
    expect(positionNow(view("paused"), 1_000, 3_000)).toBe(30_000);
    expect(positionNow(view("playing"), 0, 999_999_999)).toBe(200_000);
  });
  it("labels sync and drift plainly", () => {
    const timed = { target: { type: "connect" as const, player: "a" }, name: "A", timed: true };
    const cast = { target: { type: "cast" as const, device: 4 }, name: "B", timed: false };
    expect(syncLabel(timed, timed)).toBe("Timed");
    expect(syncLabel(timed, cast)).toBe("Best effort");
    expect(sameTarget(timed.target, { type: "connect", player: "a" })).toBe(true);
    expect(sameTarget(cast.target, { type: "connect", player: "4" })).toBe(false);
    expect(driftText({ driftMs: null, measuredAt: null })).toBe("Not measured yet");
    expect(driftText({ driftMs: 12, measuredAt: 1_000 }, 6_000)).toBe(
      "12 ms ahead · measured 5 s ago",
    );
    expect(driftText({ driftMs: -40, measuredAt: 1_000 }, 1_500)).toBe(
      "40 ms behind · measured just now",
    );
  });
  it("only requests indexed server tracks", () => {
    expect(requestable({ id: 15 })).toBe(true);
    expect(requestable({ id: -3 })).toBe(false);
    expect(requestable({ id: 2 ** 50 + 1 })).toBe(false);
    expect(
      requestable({
        id: 15,
        provider: {
          provider: "tunein",
          id: "s1",
          live: true,
          artistId: null,
          albumId: null,
          explicit: null,
          lyricsAvailable: null,
        },
      }),
    ).toBe(false);
  });
});
