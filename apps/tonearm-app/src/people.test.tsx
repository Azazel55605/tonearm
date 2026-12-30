import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { TrackCredit } from "@tonearm/design";
import type { Track } from "./bridge";
import type { DownloadEntry } from "./downloads";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke,
  convertFileSrc: (p: string) => p,
}));

const { AlbumCredits } = await import("./AlbumCredits");
const { PersonScreen } = await import("./People");
const { AlbumExtras } = await import("./KeepMaterials");
const { DownloadStore, DownloadsStoreProvider } = await import("./downloads");

afterEach(() => {
  cleanup();
  invoke.mockReset();
});

const credit = (name: string, role: string, detail: string | null = null): TrackCredit => ({
  personId: name.toLowerCase(),
  name,
  role,
  detail,
  musicBrainzId: null,
});
const track = (id: number, albumId: number, credits: TrackCredit[]): Track => ({
  id,
  title: `Song ${id}`,
  artist: { id: 1, name: "Lena" },
  album: { id: albumId, name: `Album ${albumId}` },
  albumArtist: { id: 1, name: "Lena" },
  trackNumber: Math.abs(id),
  discNumber: 1,
  year: 2003,
  genre: null,
  durationMs: 1000,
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
  fileName: "a.flac",
  artworkId: null,
  credits,
});
const screenProps = {
  currentId: null,
  onPlay: vi.fn(),
  onOpenAlbum: vi.fn(),
  onBack: vi.fn(),
};

describe("Album credits", () => {
  it("groups people by role, says which tracks, and keeps the library with the person", () => {
    const onPerson = vi.fn();
    render(
      <AlbumCredits
        tracks={[
          track(-1, -3, [credit("Mara", "producer"), credit("Tove", "performer", "cello")]),
          track(-2, -3, [credit("Mara", "producer")]),
        ]}
        onPerson={onPerson}
      />,
    );
    const rows = [...document.querySelectorAll(".ta-credits .ta-details__row")].map(
      (r) => r.textContent,
    );
    expect(rows).toEqual(["PerformerTove cello, on track 1", "ProducerMara"]);
    fireEvent.click(screen.getByRole("button", { name: "Mara" }));
    expect(onPerson).toHaveBeenCalledWith({ source: "device", id: "mara", name: "Mara" });
  });

  it("shows nothing for a library without credits", () => {
    const { container } = render(<AlbumCredits tracks={[track(1, 3, [])]} />);
    expect(container.textContent).toBe("");
  });
});

describe("Person page", () => {
  const person = { source: "server" as const, id: "tove", name: "Tove" };
  const base = {
    id: "tove",
    name: "Tove",
    musicBrainzId: null,
    status: "review",
    profile: null,
    limit: 100,
    offset: 0,
  };

  it("groups recordings by album, loads more and plays them all", async () => {
    const all = [
      track(1, 3, [credit("Tove", "performer", "cello"), credit("Mara", "producer")]),
      track(2, 4, [credit("Tove", "composer")]),
    ];
    invoke.mockImplementation(async (_cmd: string, { path }: { path: string }) => {
      const q = new URLSearchParams(path.split("?")[1]);
      const at = Number(q.get("offset"));
      const size = q.get("limit") === "500" ? 2 : 1;
      return { ...base, total: 2, items: all.slice(at, at + size) };
    });
    render(<PersonScreen person={person} {...screenProps} />);
    await screen.findByRole("button", { name: "Open Album 3 by Lena" });
    expect(screen.getByText("Lena · Performer (cello)")).toBeTruthy();
    expect(screen.queryByText("Profile")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show more recordings" }));
    fireEvent.click(await screen.findByRole("button", { name: "Open Album 4 by Lena" }));
    expect(screenProps.onOpenAlbum).toHaveBeenCalledWith(all[1]);
    fireEvent.click(screen.getByRole("button", { name: "Play all" }));
    await waitFor(() => expect(screenProps.onPlay).toHaveBeenCalledWith(all, 0));
  });

  it("restarts pagination with saved recordings when the server goes offline", async () => {
    const saved = { ...base, offline: true, total: 1 };
    invoke
      .mockResolvedValueOnce({ ...base, total: 2, items: [track(1, 3, [])] })
      .mockResolvedValueOnce({ ...saved, offset: 1, items: [] })
      .mockResolvedValueOnce({ ...saved, items: [track(2, 4, [])] });
    render(<PersonScreen person={person} {...screenProps} />);
    fireEvent.click(await screen.findByRole("button", { name: "Show more recordings" }));
    await screen.findByRole("button", { name: "Open Album 4 by Lena" });
    expect(screen.queryByRole("button", { name: "Open Album 3 by Lena" })).toBeNull();
  });

  it("limits playback to the first 500 recordings", async () => {
    const items = Array.from({ length: 501 }, (_, i) => track(i + 1, 3, []));
    invoke.mockResolvedValueOnce({ ...base, total: items.length, items });
    render(<PersonScreen person={person} {...screenProps} />);
    fireEvent.click(await screen.findByRole("button", { name: "Play the first 500" }));
    await waitFor(() => expect(screenProps.onPlay).toHaveBeenCalledWith(items.slice(0, 500), 0));
  });

  it("shows a confirmed profile, with related artists as plain text", async () => {
    const artist = (id: string, name: string) => ({
      id,
      name,
      type: "Person",
      country: "NO",
      area: "Bergen",
      disambiguation: "cellist",
      begin: "1970",
      end: null,
      sourceUrl: `https://musicbrainz.org/artist/${id}`,
    });
    invoke.mockResolvedValue({
      ...base,
      status: "selected",
      total: 0,
      items: [],
      profile: {
        ...artist("x", "Tove Lind"),
        relationships: [
          {
            type: "member of band",
            artist: artist("y", "The Quartet"),
            direction: "forward",
            begin: "1990",
            end: "1999",
            attributes: [],
          },
        ],
        links: [{ type: "official homepage", url: "https://example.org/" }],
      },
    });
    render(<PersonScreen person={person} {...screenProps} />);
    await screen.findByText("Profile");
    expect(screen.getByText("Member of band")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /The Quartet/ })).toBeNull();
    expect(screen.getByRole("button", { name: /official homepage/ })).toBeTruthy();
  });
});

describe("Keep artwork & booklets offline", () => {
  it("appears once a track is downloaded, is off by default, and can be retried", async () => {
    const store = new DownloadStore("test");
    const entry: DownloadEntry = {
      key: "album:3",
      kind: "album",
      title: "Album 3",
      subtitle: "Lena",
      artworkId: null,
      seed: "a",
      tracks: [{ id: 1, title: "Song", artist: "Lena", bytes: 1 }],
      state: "done",
      addedAt: 1,
      failure: null,
    };
    let snapshot = store.getSnapshot();
    vi.spyOn(store, "getSnapshot").mockImplementation(() => snapshot);
    const set = vi.spyOn(store, "setAlbumMaterials").mockResolvedValue(undefined);
    const ui = () => (
      <DownloadsStoreProvider value={store}>
        <AlbumExtras albumId={3} title="Album 3" trackIds={[1]} />
      </DownloadsStoreProvider>
    );
    const first = render(ui());
    expect(first.container.textContent).toBe("");
    first.unmount();

    snapshot = { ...snapshot, entries: [entry] };
    const second = render(ui());
    const box = screen.getByRole<HTMLInputElement>("checkbox", { name: /Keep artwork/ });
    expect(box.checked).toBe(false);
    fireEvent.click(box);
    expect(set).toHaveBeenLastCalledWith(3, true);
    second.unmount();

    snapshot = {
      ...snapshot,
      materials: { 3: { waiting: false, count: 4, bytes: 2_000_000, error: "Disk is full." } },
    };
    render(ui());
    expect(screen.getByText(/4 pages saved/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /Try saving the extras/ }));
    expect(set).toHaveBeenLastCalledWith(3, true);
    fireEvent.click(screen.getByRole("checkbox", { name: /Keep artwork/ }));
    expect(set).toHaveBeenLastCalledWith(3, false);
  });
});
