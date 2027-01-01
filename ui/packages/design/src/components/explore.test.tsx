import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ArtistPoint, MapQuery, MusicUniverse, UniverseQuery } from "../types/exploration";
import { clampView, clusterPins, fitPins, type MapPin } from "./ArtistMap";
import { MusicMapPage, MusicUniversePage, originClues } from "./Explore";
import { landPoints } from "./land";
import { originDraft, originOf } from "./OriginForm";
import { neighboursOf, placeNodes } from "./SoundGraph";

afterEach(cleanup);
const size = { w: 800, h: 400 };
const pin = (id: number, latitude: number, longitude: number): MapPin => ({
  id,
  name: `Artist ${id}`,
  place: "Place",
  latitude,
  longitude,
});

describe("artist map", () => {
  it("knows land from sea", () => {
    const land = new Set(landPoints().map((p) => p.join()));
    expect(land.has("10.5,50.5")).toBe(true);
    expect(land.has("-40.5,30.5")).toBe(false);
  });
  it("fits every pin and stays on the map", () => {
    const pins = [pin(1, 48, 16), pin(2, 59, 18)];
    expect(clusterPins(pins, fitPins(pins, size), size).flatMap((c) => c.pins)).toHaveLength(2);
    expect(clampView({ longitude: 179, latitude: 80, span: 40 }, size)).toEqual({
      longitude: 160,
      latitude: 80,
      span: 40,
    });
  });
  it("puts artists in the same place under one marker", () => {
    const pins = [pin(1, 48, 16), pin(2, 48, 16), pin(3, -30, 150)];
    const clusters = clusterPins(pins, fitPins(pins, size), size);
    expect(clusters.map((c) => c.pins.length)).toEqual([2, 1]);
  });
});

const artist = (id: number, origin: ArtistPoint["origin"] = null): ArtistPoint => ({
  artistId: id,
  artist: `Artist ${id}`,
  trackCount: 3,
  trackId: id * 10,
  artworkId: null,
  personId: null,
  beginArea: null,
  areaHint: null,
  countryHint: null,
  origin,
});
const vienna = { label: "Vienna", source: "Booklet", latitude: 48.2, longitude: 16.4 };

describe("music map page", () => {
  it("reads every page, and plays and lists unmapped artists", async () => {
    const all = [artist(1, vienna), artist(2)];
    const load = vi.fn(async ({ offset = 0 }: MapQuery) => ({
      total: 2,
      unknown: 1,
      items: all.slice(offset, offset + 1),
    }));
    const onPlay = vi.fn(async () => undefined);
    render(<MusicMapPage load={load} art={() => undefined} onPlay={onPlay} />);
    await screen.findByText("1 of 2 on the map");
    expect(load.mock.calls.map(([q]) => q.offset)).toEqual([0, 1]);
    fireEvent.click(screen.getByRole("radio", { name: "Unmapped" }));
    const list = screen.getByRole("list", { name: "Artists" });
    expect(within(list).queryByText("Artist 1")).toBeNull();
    fireEvent.click(within(list).getByRole("button", { name: "Play Artist 2" }));
    expect(onPlay).toHaveBeenCalledWith(all[1]);
  });

  it("saves a place for the exact artist, and shows a refusal", async () => {
    const onOrigin = vi.fn().mockRejectedValueOnce("The artist changed.").mockResolvedValue(null);
    const load = vi.fn(async () => ({ total: 1, unknown: 1, items: [artist(-3)] }));
    render(<MusicMapPage load={load} art={() => undefined} onPlay={vi.fn()} onOrigin={onOrigin} />);
    fireEvent.click(await screen.findByRole("button", { name: /Artist -3 ?3 tracks/ }));
    fireEvent.click(screen.getByRole("button", { name: "Add to the map" }));
    const type = (name: string, value: string) =>
      fireEvent.change(screen.getByRole("textbox", { name, hidden: true }), { target: { value } });
    type("Place", "Vienna");
    type("Latitude", "48.2");
    type("Longitude", "16.4");
    const save = screen.getByRole("button", { name: "Save place", hidden: true });
    fireEvent.click(save);
    expect(onOrigin).not.toHaveBeenCalled();
    type("Source", "Booklet");
    fireEvent.click(save);
    await screen.findByText("The artist changed.");
    fireEvent.click(save);
    await waitFor(() => expect(load).toHaveBeenCalledTimes(2));
    expect(onOrigin).toHaveBeenLastCalledWith({
      artistId: -3,
      artist: "Artist -3",
      origin: vienna,
    });
  });

  it("calls MusicBrainz areas clues, not origins", () => {
    expect(originClues({ ...artist(1), areaHint: "Berlin" })).toContain("not a confirmed origin");
    expect(originClues(artist(1))).toBeNull();
  });
  it("checks coordinates", () => {
    const draft = { ...originDraft(vienna), latitude: "48,2" };
    expect(originOf(draft)).toEqual(vienna);
    expect(originOf({ ...draft, latitude: "91" })).toBeNull();
    expect(originOf({ ...draft, source: " " })).toBeNull();
  });
});

const node = (trackId: number, x: number): MusicUniverse["nodes"][number] => ({
  trackId,
  title: `Track ${trackId}`,
  artistId: 1,
  artist: "Artist",
  albumId: 1,
  artworkId: null,
  profile: {
    bpm: 120,
    key: null,
    energy: 70,
    rhythm: 50,
    tonal: 50,
    bass: 50,
    midrange: 50,
    brightness: 50,
  },
  x,
  y: 0,
  z: 0,
});
const universe = (focus: number | null = null): MusicUniverse => ({
  coverage: { total: 9, analysed: 5 },
  focus,
  nodes: [node(1, -1), node(2, 0), node(3, 1)],
  edges: [
    { from: 1, to: 2, distance: 90 },
    { from: 1, to: 3, distance: 20 },
  ],
});

describe("music universe page", () => {
  it("plays a track with its closest neighbours and explores from it", async () => {
    const load = vi.fn(async (q: UniverseQuery) => universe(q.trackId ?? null));
    const onPlay = vi.fn(async () => undefined);
    render(<MusicUniversePage load={load} art={() => undefined} onPlay={onPlay} analysisHint="" />);
    const list = await screen.findByRole("list", { name: "Tracks" });
    expect(screen.getByRole("status").textContent).toContain("5 of 9 tracks analysed");
    fireEvent.click(within(list).getByRole("button", { name: /^Track 1/ }));
    fireEvent.click(screen.getByRole("button", { name: "Play with the closest" }));
    expect(onPlay).toHaveBeenCalledWith([1, 3, 2]);
    await waitFor(() =>
      expect(
        screen.getByRole<HTMLButtonElement>("button", { name: "Play with the closest" }).disabled,
      ).toBe(false),
    );
    fireEvent.click(screen.getByRole("button", { name: "Explore from here" }));
    await screen.findByText(/closest to Track 1/);
    expect(load).toHaveBeenLastCalledWith({ trackId: 1, limit: 96 });
  });

  it("returns to the overview when a track can't be explored", async () => {
    const load = vi.fn(async (q: UniverseQuery) => {
      if (q.trackId) throw new Error("No analysed track.");
      return universe();
    });
    render(
      <MusicUniversePage load={load} art={() => undefined} onPlay={vi.fn()} analysisHint="" />,
    );
    const list = await screen.findByRole("list", { name: "Tracks" });
    fireEvent.click(within(list).getByRole("button", { name: /^Track 2/ }));
    fireEvent.click(screen.getByRole("button", { name: "Explore from here" }));
    await screen.findByText(/Showing the overview/);
    await waitFor(() => expect(load).toHaveBeenCalledTimes(3));
    expect(screen.queryByRole("button", { name: "Back to overview" })).toBeNull();
  });

  it("says how to analyse tracks when none are", async () => {
    const load = async () => ({
      ...universe(),
      coverage: { total: 4, analysed: 0 },
      nodes: [],
      edges: [],
    });
    render(
      <MusicUniversePage
        load={load}
        art={() => undefined}
        onPlay={vi.fn()}
        analysisHint="Scan the library."
      />,
    );
    expect(await screen.findByText("Scan the library.")).toBeTruthy();
  });

  it("orders neighbours by distance and separates points on top of each other", () => {
    expect(neighboursOf(universe(), 1).map((n) => n.trackId)).toEqual([3, 2]);
    const placed = placeNodes([node(1, 0), node(2, 0), node(3, 0)]);
    expect(new Set(placed.map((p) => p.x.toFixed(1))).size).toBeGreaterThan(1);
  });
});
