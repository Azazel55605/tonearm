import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { Track } from "./bridge";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));

const { makeListeningApi } = await import("./listening");
const { HistoryScreen, StatsScreen, MixScreen, SmartEditor } = await import("./You");

afterEach(cleanup);

const ref = { id: 1, name: "Kito & Rhee" };
const track = (id: number) =>
  ({
    id,
    title: `Track ${id}`,
    artist: ref,
    album: ref,
    albumArtist: ref,
    durationMs: 60_000,
    artworkId: null,
    format: { codec: "flac", sampleRate: 44_100, bitDepth: 16, lossless: true },
  }) as Track;
const flush = () => act(() => new Promise((r) => setTimeout(r, 0)));

describe("History", () => {
  it("groups by day, plays a row, removes and clears", async () => {
    const today = new Date();
    today.setHours(9, 30, 0, 0);
    const plays = [
      {
        id: "p1",
        trackId: 3,
        startedAt: today.getTime(),
        playedMs: 1,
        title: "Track 3",
        artist: "A",
        album: "B",
        track: track(3),
      },
      {
        id: "p2",
        trackId: null,
        startedAt: today.getTime() - 86_400_000,
        playedMs: 1,
        title: "Gone",
        artist: "A",
        album: "B",
        track: null,
      },
    ];
    const send = vi.fn((method: string, path: string) =>
      Promise.resolve(method === "GET" && path.startsWith("plays") ? { plays, next: null } : null),
    );
    const onPlay = vi.fn();
    render(
      <HistoryScreen
        api={makeListeningApi(send as never)}
        paused={false}
        onResume={() => {}}
        onPlay={onPlay}
      />,
    );
    await flush();
    expect(screen.getByRole("heading", { name: "Today" })).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Yesterday" })).toBeTruthy();
    expect(screen.getByText(/Not in the library/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /^Track 3/ }));
    expect(onPlay).toHaveBeenCalledWith([track(3)], 0);
    fireEvent.click(screen.getByRole("button", { name: "Remove Track 3 from history" }));
    await flush();
    expect(send).toHaveBeenCalledWith("DELETE", "plays/p1");
    expect(screen.queryByRole("button", { name: /^Track 3/ })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Clear history…" }));
    expect(
      screen.getByText("Clear all listening history? Play counts, stats and mixes start again."),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Clear history", hidden: true }));
    await flush();
    expect(send).toHaveBeenCalledWith("DELETE", "plays");
    expect(screen.getByText("No plays yet")).toBeTruthy();
  });

  it("says when history is paused", async () => {
    const resume = vi.fn();
    const send = vi.fn(() => Promise.resolve({ plays: [], next: null }));
    render(
      <HistoryScreen
        api={makeListeningApi(send as never)}
        paused
        onResume={resume}
        onPlay={() => {}}
      />,
    );
    await flush();
    expect(screen.getByText("History is paused on this device")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Resume" }));
    expect(resume).toHaveBeenCalled();
  });
});

describe("Stats", () => {
  it("switches period and shows totals and top lists", async () => {
    const send = vi.fn((_m: string, path: string) =>
      Promise.resolve({
        period: path.endsWith("month") ? "month" : "week",
        listenedMs: 54_120_000,
        plays: 12,
        artists: [{ plays: 8, artist: { id: 1, name: "Kito & Rhee" } }],
        albums: [],
        tracks: [{ plays: 5, track: track(3) }],
        hours: [[Date.now() - 3_600_000, 54_120_000]],
      }),
    );
    render(
      <StatsScreen
        api={makeListeningApi(send as never)}
        onPlay={() => {}}
        onArtist={() => {}}
        onAlbum={() => {}}
      />,
    );
    await flush();
    expect(send).toHaveBeenCalledWith("GET", "stats?period=week");
    // Once for screen readers from the start, and once as the number that counts up.
    expect(screen.getAllByText("15 h 2 min").length).toBeGreaterThan(0);
    expect(
      within(screen.getByRole("list", { name: "Top artists" })).getByText("8 plays"),
    ).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Listening by day" })).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Hours of the week" })).toBeTruthy();
    fireEvent.click(screen.getByRole("radio", { name: "Month" }));
    await flush();
    expect(send).toHaveBeenCalledWith("GET", "stats?period=month");
  });
});

describe("Mix page", () => {
  it("plays, shuffles and saves as a playlist", async () => {
    const send = vi.fn(() =>
      Promise.resolve({
        mix: {
          id: "on-repeat",
          kind: "mix",
          name: "On repeat",
          description: "Your most played in the last 30 days",
          trackCount: 2,
          durationMs: 120_000,
          artworkIds: [],
        },
        tracks: [track(1), track(2)],
      }),
    );
    const onPlay = vi.fn();
    const onSave = vi.fn(() => Promise.resolve());
    render(
      <MixScreen
        api={makeListeningApi(send as never)}
        id="on-repeat"
        onPlay={onPlay}
        onSave={onSave}
        onEdit={() => {}}
        onDelete={() => {}}
      />,
    );
    await flush();
    expect(screen.getByRole("heading", { name: "On repeat" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    expect(onPlay).toHaveBeenCalledWith([track(1), track(2)], 0);
    fireEvent.click(screen.getByRole("button", { name: "Save as playlist" }));
    expect(onSave).toHaveBeenCalledWith("On repeat", [track(1), track(2)]);
    expect(screen.queryByRole("button", { name: "Edit rules…" })).toBeNull();
  });
});

describe("Smart playlist editor", () => {
  it("checks the name, previews and saves", async () => {
    vi.useFakeTimers();
    const send = vi.fn((method: string, path: string, body?: unknown) =>
      Promise.resolve(
        path === "smart-playlists/preview"
          ? { trackCount: 214, durationMs: 54_120_000 }
          : {
              id: "s1",
              name: (body as { name: string }).name,
              rules: (body as { rules: unknown }).rules,
              createdAt: 1,
              updatedAt: 1,
            },
      ),
    );
    const saved = vi.fn();
    render(
      <SmartEditor
        api={makeListeningApi(send as never)}
        editing={null}
        codecs={["flac"]}
        sampleRates={[44_100]}
        onClose={() => {}}
        onSaved={saved}
      />,
    );
    const save = screen.getByRole("button", { name: "Save", hidden: true });
    expect(save).toHaveProperty("disabled", true);
    fireEvent.change(screen.getByRole("textbox", { name: "Value for rule 1", hidden: true }), {
      target: { value: "jazz" },
    });
    await act(() => vi.advanceTimersByTimeAsync(400));
    expect(send).toHaveBeenCalledWith("POST", "smart-playlists/preview", expect.anything());
    expect(screen.getByText("214 tracks · 15 h 2 min")).toBeTruthy();
    fireEvent.click(save);
    expect(screen.getByText("Enter a name for this smart playlist.")).toBeTruthy();
    fireEvent.change(screen.getByRole("textbox", { name: "Name", hidden: true }), {
      target: { value: "Jazz" },
    });
    fireEvent.click(save);
    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(send).toHaveBeenCalledWith(
      "POST",
      "smart-playlists",
      expect.objectContaining({ name: "Jazz" }),
    );
    expect(saved).toHaveBeenCalledWith(expect.objectContaining({ id: "s1" }));
    vi.useRealTimers();
  });
});
