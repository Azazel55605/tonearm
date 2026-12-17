import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Track } from "./bridge";
import type { ProviderItem, ProviderStatus } from "./providers";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args) as Promise<unknown>,
  convertFileSrc: (p: string) => p,
}));

const { StreamingScreen, ProviderScreen } = await import("./Streaming");
const { searchTerm } = await import("./providers");

function song(n: number, live = false): Track {
  return {
    id: 9_000_000_000 + n,
    title: live ? `Station ${n}` : `Song ${n}`,
    artist: { id: n, name: "Mira Holt" },
    album: { id: n, name: "Low Tide" },
    albumArtist: { id: n, name: "Mira Holt" },
    trackNumber: n,
    discNumber: null,
    year: null,
    genre: null,
    durationMs: live ? 0 : 200_000,
    startMs: 0,
    endMs: null,
    format: {
      codec: "opus",
      sampleRate: 48000,
      bitDepth: null,
      channels: 2,
      bitrateKbps: 160,
      lossless: false,
    },
    fileSize: 0,
    fileName: "track.webm",
    artworkId: null,
    provider: {
      provider: live ? "tunein" : "ytmusic",
      id: `v${n}`,
      live,
      artistId: null,
      albumId: null,
      explicit: null,
      lyricsAvailable: null,
    },
  };
}
const item = (kind: ProviderItem["kind"], n: number, track: Track | null): ProviderItem => ({
  provider: kind === "station" ? "tunein" : "ytmusic",
  kind,
  id: `${kind}${n}`,
  title: track?.title ?? `${kind} ${n}`,
  subtitle: null,
  artworkId: null,
  artwork: null,
  durationMs: null,
  live: kind === "station",
  stream: null,
  track,
});
const status = (provider: "ytmusic" | "tunein", change: Partial<ProviderStatus> = {}) => ({
  provider,
  enabled: true,
  configured: true,
  linked: true,
  access: "playback" as const,
  username: null,
  quality: null,
  collections: provider === "ytmusic" ? ["tracks", "albums"] : ["trending"],
  capabilities: ["queue"],
  ...change,
});

/** Answers `api_get` by path prefix. */
function serve(answer: (path: string) => unknown) {
  invoke.mockImplementation((cmd: string, args?: { path: string }) =>
    cmd === "api_get" && args ? Promise.resolve(answer(args.path)) : Promise.resolve(null),
  );
}

beforeEach(() => vi.useFakeTimers({ shouldAdvanceTime: true }));
afterEach(() => {
  cleanup();
  invoke.mockReset();
  vi.useRealTimers();
});

const props = {
  picker: null,
  narrow: false,
  query: "",
  onQuery: () => undefined,
  onOpen: () => undefined,
  currentId: null,
};

describe("Streaming library", () => {
  it("plays from the songs in order, skipping ones that can't play", async () => {
    serve(() => ({
      items: [item("track", 1, song(1)), item("track", 2, null), item("track", 3, song(3))],
      next: null,
    }));
    const onPlay = vi.fn();
    render(<StreamingScreen statuses={[status("ytmusic")]} onPlay={onPlay} {...props} />);
    fireEvent.click(await screen.findByText("Song 3"));
    expect(onPlay).toHaveBeenCalledWith([song(1), song(3)], 1);
    expect(screen.getByText("1 song isn't available to play.")).toBeTruthy();
    expect(invoke).toHaveBeenCalledWith("api_get", {
      path: "providers/ytmusic/browse?kind=tracks",
    });
  });

  it("explains a service that isn't linked and one that's turned off", () => {
    serve(() => ({ items: [], next: null }));
    render(
      <StreamingScreen
        statuses={[status("ytmusic", { access: "login", linked: false }), status("tunein")]}
        onPlay={vi.fn()}
        {...props}
      />,
    );
    // The ready service opens first.
    expect(screen.getByRole("tab", { name: "TuneIn Radio" }).getAttribute("aria-selected")).toBe(
      "true",
    );
    fireEvent.click(screen.getByRole("tab", { name: "YouTube Music" }));
    expect(screen.getByText(/Sign in to YouTube Music in the server admin/)).toBeTruthy();
    cleanup();
    render(<StreamingScreen statuses={[]} onPlay={vi.fn()} {...props} />);
    expect(screen.getByText("No streaming services yet")).toBeTruthy();
  });

  it("searches after typing stops and ignores a late reply", async () => {
    const replies: Record<string, (v: unknown) => void> = {};
    invoke.mockImplementation(
      (_cmd: string, args: { path: string }) =>
        new Promise((resolve) => {
          replies[args.path] = resolve;
        }),
    );
    const { rerender } = render(
      <StreamingScreen statuses={[status("tunein")]} onPlay={vi.fn()} {...props} query="jaz" />,
    );
    await act(async () => {
      await vi.advanceTimersByTimeAsync(400);
    });
    rerender(
      <StreamingScreen statuses={[status("tunein")]} onPlay={vi.fn()} {...props} query="jazz" />,
    );
    await act(async () => {
      await vi.advanceTimersByTimeAsync(400);
    });
    const group = (title: string) => [
      { provider: "tunein", items: [item("station", 1, { ...song(1, true), title })], error: null },
    ];
    await act(async () => {
      replies["providers/search?q=jazz"]?.(group("Jazz FM"));
      replies["providers/search?q=jaz"]?.(group("Old reply"));
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(screen.getByText("Jazz FM")).toBeTruthy();
    expect(screen.queryByText("Old reply")).toBeNull();
  });

  it("loads more pages and plays an album from its first song", async () => {
    serve((path) =>
      path.includes("cursor=")
        ? { items: [item("track", 2, song(2))], next: null }
        : { items: [item("track", 1, song(1))], next: "p2" },
    );
    const onPlay = vi.fn();
    render(
      <ProviderScreen
        place={{ provider: "ytmusic", kind: "album", id: "MPRE", title: "Low Tide" }}
        onOpen={vi.fn()}
        currentId={null}
        onPlay={onPlay}
      />,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Load more" }));
    await screen.findByText("Song 2");
    expect(invoke).toHaveBeenLastCalledWith("api_get", {
      path: "providers/ytmusic/browse?kind=album&id=MPRE&cursor=p2",
    });
    // The Play button's track list catches up just after the rows render.
    await vi.waitFor(() => {
      fireEvent.click(screen.getByRole("button", { name: "Play" }));
      expect(onPlay).toHaveBeenLastCalledWith([song(1), song(2)], 0);
    });
  });

  it("keeps search terms within the server's limit", () => {
    expect(new TextEncoder().encode(searchTerm(` ${"é".repeat(200)} `)).length).toBe(256);
  });
});
