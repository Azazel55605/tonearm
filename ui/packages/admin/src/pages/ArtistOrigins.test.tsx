import { afterEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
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
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const idle = {
  musicBrainz: true,
  afterScans: false,
  generation: 0,
  state: "idle",
  total: 0,
  pending: 0,
  placed: 0,
  review: 0,
  failed: 0,
  skipped: 0,
  retryAt: 0,
  message: null,
};

function serve(items = [point], custom?: object, busy = false) {
  const commands: object[] = [];
  let status = idle;
  const lists: object[] = [];
  const lookups: object[] = [];
  const saves: object[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init: RequestInit) => {
      const body = JSON.parse(String(init.body ?? "{}")) as {
        musicBrainzId?: string;
        action?: string;
        enabled?: boolean;
      };
      if (path === "/api/v1/discovery/origin/placement") {
        if (init.method === "POST") {
          commands.push(body);
          if (body.action === "start")
            status = { ...status, generation: 1, state: "running", total: 3, pending: 3 };
          if (body.action === "stop") status = { ...status, state: "stopped" };
          if (body.action === "afterScans") status = { ...status, afterScans: !!body.enabled };
        }
        return Response.json(status);
      }
      if (path === "/api/v1/discovery/map") {
        lists.push(body);
        return Response.json({ items, total: items.length, unknown: items.length });
      }
      if (path === "/api/v1/discovery/origin/lookup") {
        lookups.push(body);
        if (busy && lookups.length === 1)
          return Response.json(
            { error: { code: "provider_error", message: "Busy" } },
            { status: 502 },
          );
        if (custom) return Response.json(custom);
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
  return { lists, lookups, saves, commands };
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
  await screen.findByDisplayValue("Bergen, Vestland, Norway");
  screen.getByDisplayValue("60.39");
  screen.getByDisplayValue("5.32");
  screen.getByDisplayValue(candidate.sourceUrl);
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

it("fills an existing draft, allows choosing a different city and saves just that city", async () => {
  const { saves } = serve([point], {
    candidates: [],
    selected: { ...candidate, beginArea: "Bergen" },
    certain: true,
    places: [
      { name: "Bergen", admin1: "Bergen", country: "Norway", latitude: 60, longitude: 5 },
      { name: "Bergen", admin1: null, country: "Germany", latitude: 52, longitude: 10 },
    ],
  });
  render(<ArtistOrigins />);
  fireEvent.click(await screen.findByRole("button", { name: "Place Tove" }));
  fireEvent.click(screen.getByText("Look up Tove online"));
  await screen.findByDisplayValue("Bergen, Norway");
  fireEvent.change(screen.getByLabelText("Place"), { target: { value: "Edited name" } });
  expect(screen.getByText(/Choose a place/).closest("details")?.open).toBe(false);
  expect(saves).toEqual([]);
  fireEvent.click(screen.getByText(/Choose a place/));
  fireEvent.click(screen.getByLabelText("Use this place: Bergen, Germany"));
  screen.getByDisplayValue("Bergen, Germany");
  fireEvent.click(screen.getByText("Save place"));
  await waitFor(() =>
    expect(saves).toEqual([
      {
        artistId: 4,
        artist: "Tove",
        origin: {
          label: "Bergen, Germany",
          latitude: 52,
          longitude: 10,
          source: candidate.sourceUrl,
        },
      },
    ]),
  );
});

it("keeps the identity on a geocoder error without retaining old coordinates", async () => {
  const { saves } = serve(
    [{ ...point, origin: { label: "Old town", latitude: 50, longitude: 12, source: "Booklet" } }],
    {
      candidates: [],
      selected: { ...candidate, beginArea: "Bergen" },
      places: [],
      warning: "Open-Meteo is busy.",
    },
  );
  render(<ArtistOrigins />);
  fireEvent.click(await screen.findByRole("button", { name: "Review Tove" }));
  fireEvent.click(screen.getByText("Look up Tove online"));
  await screen.findByText("Open-Meteo is busy.");
  screen.getByDisplayValue(candidate.sourceUrl);
  expect((screen.getByLabelText("Place") as HTMLInputElement).value).toBe("Bergen");
  expect((screen.getByLabelText("Latitude") as HTMLInputElement).value).toBe("");
  expect((screen.getByLabelText("Longitude") as HTMLInputElement).value).toBe("");
  fireEvent.click(screen.getByText("Save place"));
  expect(saves).toEqual([]);
});

it("starts online placement explicitly, stops it, and opts into future scans separately", async () => {
  const { commands, lookups } = serve();
  render(<ArtistOrigins />);
  const automatic = await screen.findByRole("checkbox", { name: "Place new artists after scans" });
  expect((automatic as HTMLInputElement).checked).toBe(false);
  expect(commands).toEqual([]);
  fireEvent.click(screen.getByText("Place artists automatically"));
  await screen.findByText(/0 of 3 checked/);
  expect((automatic as HTMLInputElement).checked).toBe(false);
  fireEvent.click(screen.getByText("Stop placement"));
  await screen.findByText(/Placement stopped/);
  fireEvent.click(automatic);
  await waitFor(() => expect((automatic as HTMLInputElement).checked).toBe(true));
  expect(commands).toEqual([
    { action: "start" },
    { action: "stop" },
    { action: "afterScans", enabled: true },
  ]);
  expect(lookups).toEqual([]);
});

it.each([false, true])(
  "retries a transient lookup once unless the draft changed (%s)",
  async (edit) => {
    const { lookups, saves } = serve([point], undefined, true);
    render(<ArtistOrigins />);
    fireEvent.click(await screen.findByRole("button", { name: "Place Tove" }));
    vi.useFakeTimers();
    await act(async () => {
      fireEvent.click(screen.getByText("Look up Tove online"));
    });
    screen.getByText("Cancel retry");
    if (edit) fireEvent.change(screen.getByLabelText("Place"), { target: { value: "Manual" } });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(20000);
    });
    expect(lookups).toHaveLength(edit ? 1 : 2);
    if (edit) screen.getByDisplayValue("Manual");
    else screen.getByText("Use this artist");
    expect(saves).toEqual([]);
  },
);
