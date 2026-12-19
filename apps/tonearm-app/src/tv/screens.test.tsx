import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import type { Track } from "../bridge";
import { TvProvider, useTrackMenu, type TvContextValue } from "./context";
import type { TvPage } from "./library";
import type { TvMessage, TvPlayer } from "./player";
import { TvApp } from "./TvApp";
import { TvCollectionPage } from "./TvCollection";
import { TvQueue } from "./TvQueue";
import { ROOM_CONTROLS_HIDE_MS, TvRoom } from "./TvRoom";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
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
