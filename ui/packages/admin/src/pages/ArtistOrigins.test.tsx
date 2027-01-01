import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { ArtistOrigins } from "./ArtistOrigins";

const id = "11111111-1234-4567-89ab-0123456789ab";
const candidate = {
  id,
  name: "Tove Lind",
  type: "Person",
  country: "NO",
  area: "Bergen",
  disambiguation: "cellist",
  begin: "1970",
  end: null,
  sourceUrl: `https://musicbrainz.org/artist/${id}`,
};
const point = {
  artistId: 4,
  artist: "Tove",
  trackCount: 3,
  trackId: 40,
  artworkId: null,
  personId: null,
  beginArea: null,
  areaHint: "Berlin",
  countryHint: "DE",
  origin: null as object | null,
};
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function serve(items = [point]) {
  const lists: object[] = [];
  const lookups: object[] = [];
  const saves: object[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as { musicBrainzId?: string };
      if (path === "/api/v1/discovery/map") {
        lists.push(body);
        return Response.json({ items, total: items.length, unknown: items.length });
      }
      if (path === "/api/v1/discovery/origin/lookup") {
        lookups.push(body);
        return Response.json(
          body.musicBrainzId
            ? {
                candidates: [],
                selected: candidate,
                places: [
                  {
                    name: "Bergen",
                    admin1: "Vestland",
                    country: "Norway",
                    latitude: 60.39,
                    longitude: 5.32,
                  },
                ],
              }
            : { candidates: [candidate], selected: null, places: [] },
        );
      }
      expect([path, init.method]).toEqual(["/api/v1/discovery/origin", "PUT"]);
      saves.push(body);
      return new Response(null, { status: 204 });
    }),
  );
  return { lists, lookups, saves };
}

it("looks up only when asked and saves only after a review", async () => {
  const { lists, lookups, saves } = serve();
  render(<ArtistOrigins />);
  await screen.findByText("1 artist not on the map");
  expect(lists[0]).toMatchObject({ unknownOnly: true });
  fireEvent.click(screen.getByRole("button", { name: "Place Tove" }));
  screen.getByText(/clues, not a confirmed origin/);
  expect(lookups).toEqual([]);
  fireEvent.click(screen.getByText("Look up Tove online"));
  // One match still needs someone to confirm it.
  fireEvent.click(await screen.findByText("Use this artist"));
  fireEvent.click(await screen.findByText("Use this place"));
  expect(lookups).toEqual([
    { artistId: 4, online: true },
    { artistId: 4, online: true, musicBrainzId: id },
  ]);
  expect(saves).toEqual([]);
  fireEvent.click(screen.getByText("Save place"));
  await waitFor(() => expect(lists).toHaveLength(2));
  expect(saves).toEqual([
    {
      artistId: 4,
      artist: "Tove",
      origin: {
        label: "Bergen, Vestland, Norway",
        latitude: 60.39,
        longitude: 5.32,
        source: candidate.sourceUrl,
      },
    },
  ]);
});

it("removes a place on its own", async () => {
  const { lookups, saves } = serve([
    { ...point, origin: { label: "Oslo", source: "Booklet", latitude: 59.9, longitude: 10.7 } },
  ]);
  render(<ArtistOrigins />);
  fireEvent.click(await screen.findByRole("button", { name: "Review Tove" }));
  fireEvent.click(screen.getByText("Remove place"));
  await waitFor(() => expect(saves).toEqual([{ artistId: 4, artist: "Tove", origin: null }]));
  expect(lookups).toEqual([]);
});
