import { StrictMode, type ComponentProps } from "react";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Track } from "./bridge";
import type { MixDraw, MixPreview, SavedRecipe } from "./discovery";
import type { BroadcastDraft, OwnedBroadcast } from "./broadcasts";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
vi.mock("@tauri-apps/api/core", () => ({ invoke, convertFileSrc: (p: string) => p }));

const { MixBuilder } = await import("./MixBuilder");
const { PicksSection, RecipesSection } = await import("./Discover");
const { BroadcastScreen, ScheduleEditor } = await import("./ScheduledStations");
const { defaultRecipe } = await import("./mix");
const { tunerStore } = await import("./tunerStore");
const { library } = await import("./bridge");

const track = (id: number) =>
  ({
    id,
    title: `Track ${id}`,
    artist: { id: 1, name: "Artist" },
    album: { id: 2, name: "Album" },
    albumArtist: { id: 1, name: "Artist" },
    durationMs: 200_000,
    artworkId: null,
    fileName: `${id}.flac`,
    format: { codec: "flac" },
  }) as unknown as Track;

const mix = (ids: number[], seed = 9): MixPreview => ({
  seed,
  entries: ids.map((id) => ({
    track: track(id),
    reasons: [`Reason ${id}`, "Fits the energy curve"],
    profile: null,
  })),
  durationMs: ids.length * 200_000,
  transitions: ids.slice(1).map((to, i) => ({
    from: ids[i] as number,
    to,
    reason: "fixed",
    overlapMs: 4000,
    plan: null,
  })),
  coverage: { total: 20, analysed: 5 },
});
const saved = (patch: Partial<SavedRecipe> = {}): SavedRecipe => ({
  id: "r",
  name: "Gym",
  available: true,
  updatedAt: 0,
  recipe: defaultRecipe,
  ...patch,
});

function makeApi() {
  return {
    picks: vi.fn(async () => mix([1, 2, 3, 4, 5, 6, 7, 8])),
    preview: vi.fn(async (d: MixDraw = {}) =>
      mix((d.trackIds ?? [1, 2, 3]).map((id) => (id === d.replaceId ? 50 : id))),
    ),
    list: vi.fn(async () => [saved()]),
    get: vi.fn(async () => saved()),
    create: vi.fn(async (name: string) => saved({ id: "new", name })),
    update: vi.fn(async () => saved()),
    remove: vi.fn(async () => null),
    savePlaylist: vi.fn(async () => ({})),
  };
}
let api: ReturnType<typeof makeApi>;
beforeEach(() => {
  api = makeApi();
  invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "sound_get") return { store: { crossfade: { enabled: true, seconds: 4 } } };
    if (cmd === "broadcast_get") return null;
    throw new Error(`unexpected ${cmd}`);
  });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const choose = (field: string, option: string) => {
  fireEvent.click(screen.getByRole("combobox", { name: field, hidden: true }));
  fireEvent.click(screen.getByRole("option", { name: option, hidden: true }));
};

const builder = (props: Partial<ComponentProps<typeof MixBuilder>> = {}) => (
  <MixBuilder
    api={api as never}
    scope="server"
    library={library}
    start={{}}
    narrow={false}
    onPlay={vi.fn()}
    onPlaylistSaved={vi.fn()}
    onRecipeSaved={vi.fn()}
    {...props}
  />
);

describe("mix builder", () => {
  it("draws with the output's fade, explains tracks and transitions, and plays the order", async () => {
    const onPlay = vi.fn();
    render(<StrictMode>{builder({ onPlay })}</StrictMode>);
    await screen.findAllByText("Reason 1");
    expect(api.preview).toHaveBeenLastCalledWith({
      exclude: [],
      recipe: { ...defaultRecipe, fadeSeconds: 4 },
    });
    expect(screen.getAllByText("Fade, 4 s")).toHaveLength(2);
    expect(screen.getByText(/5 of 20 tracks in this library are analysed/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    expect(onPlay.mock.calls[0]?.[0].map((t: Track) => t.id)).toEqual([1, 2, 3]);
  });

  it("replaces one track, keeps the others and never brings the rejected one back", async () => {
    render(builder());
    fireEvent.click(await screen.findByRole("button", { name: "Replace Track 2" }));
    await screen.findByText("Track 50");
    expect(api.preview).toHaveBeenLastCalledWith(
      expect.objectContaining({ seed: 9, trackIds: [1, 2, 3], replaceId: 2, exclude: [2] }),
    );
    fireEvent.click(screen.getByRole("button", { name: "Shuffle again" }));
    await waitFor(() => expect(api.preview).toHaveBeenCalledTimes(3));
    expect(api.preview.mock.calls[2]?.[0]).toMatchObject({ exclude: [2] });
    expect(api.preview.mock.calls[2]?.[0]).not.toHaveProperty("seed");
  });

  it("waits for edits to settle and keeps the last preview when a request fails", async () => {
    render(builder());
    await screen.findByText("Track 1");
    api.preview.mockRejectedValueOnce(new Error("Server is busy"));
    choose("Length", "1 hour");
    choose("Energy", "Rising");
    await screen.findByText("Server is busy");
    expect(api.preview).toHaveBeenCalledTimes(2);
    expect(screen.getByText("Track 1")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.queryByText("Server is busy")).toBeNull());
    expect(api.preview.mock.calls[2]?.[0]).toMatchObject({
      seed: 9,
      recipe: { minutes: 60, curve: "rising" },
    });
  });

  it("keeps a pending change to the selection when adjusting the fade", async () => {
    render(builder());
    await screen.findByText("Track 1");
    const fade = screen.getByRole("slider", { name: "Fade in this preview" });
    choose("Length", "1 hour");
    fireEvent.change(fade, { target: { value: "7" } });
    await waitFor(() => expect(api.preview).toHaveBeenCalledTimes(2));
    const draw = api.preview.mock.calls[1]?.[0];
    expect(draw).toMatchObject({ recipe: { minutes: 60, fadeSeconds: 7 } });
    expect(draw).not.toHaveProperty("trackIds");

    // Once the new tracks arrive, a fade-only change preserves their order.
    fireEvent.change(fade, { target: { value: "3" } });
    await waitFor(() => expect(api.preview).toHaveBeenCalledTimes(3));
    expect(api.preview.mock.calls[2]?.[0]).toMatchObject({ trackIds: [1, 2, 3] });
  });

  it("explains an impossible tempo instead of asking for it", async () => {
    render(builder());
    await screen.findByText("Track 1");
    fireEvent.change(screen.getByLabelText("Slowest BPM"), { target: { value: "300" } });
    expect(screen.getByRole("alert").textContent).toBe("Use whole numbers from 30 to 240.");
    await act(() => new Promise((r) => setTimeout(r, 450)));
    expect(api.preview).toHaveBeenCalledTimes(1);
  });

  it("asks again after the connection drops in the middle of a draw", async () => {
    api.preview.mockReturnValueOnce(new Promise(() => {}));
    const view = render(builder());
    await waitFor(() => expect(api.preview).toHaveBeenCalledTimes(1));
    view.rerender(builder({ api: null }));
    const next = makeApi();
    view.rerender(builder({ api: next as never }));
    await screen.findByText("Track 1");
    expect(next.preview).toHaveBeenCalledTimes(1);
  });

  it("lets an unavailable recipe be edited but not drawn", async () => {
    const start = {
      saved: saved({
        available: false,
        recipe: { ...defaultRecipe, sources: [{ kind: "playlist", id: "gone" }] },
      }),
    };
    render(builder({ start }));
    expect(screen.getByText(/no longer in the library/)).toBeTruthy();
    expect(
      (screen.getByRole("button", { name: "Shuffle again" }) as HTMLButtonElement).disabled,
    ).toBe(true);
    expect(api.preview).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Remove A playlist" }));
    await screen.findByText("Track 1");
  });

  it("saves the exact tracks as a playlist", async () => {
    const onPlaylistSaved = vi.fn();
    render(builder({ onPlaylistSaved }));
    await screen.findByText("Track 1");
    fireEvent.click(screen.getByRole("button", { name: "Save playlist" }));
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Friday" } });
    const save = screen.getAllByRole("button", { name: "Save playlist", hidden: true });
    fireEvent.click(save.at(-1) as HTMLElement);
    await waitFor(() => expect(onPlaylistSaved).toHaveBeenCalledWith("Friday"));
    expect(api.savePlaylist).toHaveBeenCalledWith(
      "Friday",
      expect.objectContaining({ entries: expect.any(Array) }),
    );
  });

  it("keeps the tracks on screen on phones and opens the filters on request", async () => {
    render(builder({ narrow: true }));
    await screen.findByText("Track 1");
    expect(screen.queryByLabelText("Length")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Filters" }));
    expect(screen.getByLabelText("Length")).toBeTruthy();
    expect(screen.getByText("Track 1")).toBeTruthy();
  });
});

describe("Discover", () => {
  it("shows picks with their reason and plays from the chosen one", async () => {
    const onPlay = vi.fn();
    render(<PicksSection api={api as never} onPlay={onPlay} onBuild={vi.fn()} />);
    await screen.findByText(/Reason 1/);
    expect(screen.queryByText("Track 7")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show all 8" }));
    expect(screen.getByText("Track 7")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Play picks" }));
    expect(onPlay.mock.calls[0]?.[0]).toHaveLength(8);
    fireEvent.click(screen.getByText("Rediscover"));
    await waitFor(() => expect(api.picks).toHaveBeenLastCalledWith({ mode: "rediscover" }));
  });

  it("explains an empty Rediscover", async () => {
    api.picks.mockResolvedValue(mix([]));
    render(<PicksSection api={api as never} onPlay={vi.fn()} onBuild={vi.fn()} />);
    fireEvent.click(await screen.findByText("Rediscover"));
    await screen.findByText(/Not enough listening history yet/);
  });

  it("plays a fresh mix from a recipe, and says why it can't", async () => {
    const onPlay = vi.fn();
    render(<RecipesSection api={api as never} onPlay={onPlay} onOpen={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "Play Gym" }));
    await waitFor(() => expect(onPlay).toHaveBeenCalled());
    api.get.mockResolvedValue(saved({ available: false }));
    await waitFor(() =>
      expect((screen.getByRole("button", { name: "Play Gym" }) as HTMLButtonElement).disabled).toBe(
        false,
      ),
    );
    fireEvent.click(screen.getByRole("button", { name: "Play Gym" }));
    await screen.findByText(/no longer in the library/);
  });
});

const station: OwnedBroadcast = {
  id: "s",
  owner: true,
  name: "House radio",
  timeZone: "UTC",
  artworkId: null,
  requests: true,
  programmeCount: 1,
  publishedMs: 0,
  revision: 4,
  unavailable: 0,
  members: [],
  programmes: [
    { name: "All day", days: [1, 2, 3], minute: 487, source: { kind: "playlist", id: "p" } },
  ],
};
const live = {
  station,
  serverTimeMs: 1000,
  positionMs: 10_000,
  nextProgrammeMs: null,
  queue: [
    { startMs: 0, endMs: 200_000, track: track(1), programme: "All day", requested: false },
    { startMs: 200_000, endMs: 400_000, track: track(2), programme: "All day", requested: true },
  ],
  recent: [],
};

/** Answers the server's station routes and records writes. */
function serve(detail: unknown, write: (method: string, path: string, body: unknown) => unknown) {
  const native: string[] = [];
  let joined: string | null = null;
  invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd === "broadcast_get") return joined;
    if (cmd.startsWith("broadcast_")) {
      joined = cmd === "broadcast_join" ? String(args?.id) : null;
      return void native.push(cmd);
    }
    const path = String(args?.path);
    if (cmd === "api_get" || args?.method === "GET")
      return path.endsWith("/live")
        ? live
        : path.includes("auth/me")
          ? { user: { id: 7 } }
          : detail;
    return write(String(args?.method), path, args?.body);
  });
  return native;
}

const page = (props: Partial<ComponentProps<typeof BroadcastScreen>> = {}) => (
  <BroadcastScreen
    id="s"
    name="House radio"
    say={vi.fn()}
    listening={null}
    playlists={[]}
    narrow={false}
    onGone={vi.fn()}
    {...props}
  />
);

describe("scheduled stations", () => {
  it("shows what's on for everyone and joins live", async () => {
    const native = serve(station, vi.fn());
    render(page());
    await screen.findByRole("button", { name: "Edit schedule" });
    expect(screen.getAllByText("Track 1").length).toBeGreaterThan(0);
    expect(screen.getByText("Artist · Requested")).toBeTruthy();
    const join = screen.getByRole("button", { name: "Join House radio live" });
    await waitFor(() => expect((join as HTMLButtonElement).disabled).toBe(false));
    fireEvent.click(join);
    await screen.findByRole("button", { name: "Leave House radio" });
    expect(native).toEqual(["broadcast_join"]);
    await act(() => tunerStore.leave());
  });

  it("can't join while a receiver plays, and says what to do", async () => {
    serve(station, vi.fn());
    render(page({ blocked: "Music is playing on Kitchen. Switch to this device to join live." }));
    await screen.findByText(/Switch to this device/);
    const join = screen.getByRole("button", { name: "Join House radio live" });
    expect((join as HTMLButtonElement).disabled).toBe(true);
  });

  it("lets an invited listener remove the station, without owner controls", async () => {
    const write = vi.fn<(...args: unknown[]) => null>(() => null);
    serve({ ...station, owner: false }, write);
    const onGone = vi.fn();
    render(page({ onGone }));
    fireEvent.click(await screen.findByRole("button", { name: "Remove from my list…" }));
    expect(screen.queryByRole("button", { name: "Edit schedule" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Remove station", hidden: true }));
    await waitFor(() => expect(onGone).toHaveBeenCalled());
    expect(write.mock.calls[0]?.slice(0, 2)).toEqual(["DELETE", "broadcasts/s/members/7"]);
  });

  const editor = (onSaved = vi.fn()) => (
    <ScheduleEditor
      station={station}
      listening={null}
      playlists={[{ id: "p", name: "Evening", trackCount: 3 } as never]}
      narrow={false}
      onClose={vi.fn()}
      onSaved={onSaved}
    />
  );

  it("warns only when saving restarts the clock, and keeps an odd start time", async () => {
    const write = vi.fn<(...args: unknown[]) => unknown>(() => station);
    serve(station, write);
    const onSaved = vi.fn();
    render(editor(onSaved));
    expect(screen.getByRole("combobox", { name: "Minute", hidden: true }).textContent).toBe("07");
    fireEvent.change(screen.getByLabelText("Station name"), { target: { value: "Home" } });
    expect(screen.queryByText(/publishes the schedule again/)).toBeNull();
    choose("Starts, hour", "9 AM");
    expect(screen.getByText(/publishes the schedule again/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Save changes", hidden: true }));
    await waitFor(() => expect(onSaved).toHaveBeenCalled());
    const body = write.mock.calls[0]?.[2] as BroadcastDraft;
    expect(body).toMatchObject({ name: "Home", revision: 4, refresh: false });
    expect(body.programmes[0]?.minute).toBe(9 * 60 + 7);
  });

  it("offers the newer version after another player changed the station", async () => {
    serve({ ...station, name: "Renamed", revision: 5 }, () => {
      throw new Error("Another player changed this station. Reload before saving.");
    });
    render(editor());
    fireEvent.click(screen.getByRole("button", { name: "Save changes", hidden: true }));
    fireEvent.click(
      await screen.findByRole("button", { name: /Reload station and discard/, hidden: true }),
    );
    await screen.findByDisplayValue("Renamed");
    expect(within(document.body).queryByText(/Another player changed/)).toBeNull();
  });
});
