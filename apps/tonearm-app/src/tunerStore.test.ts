import { afterEach, expect, it, vi } from "vitest";
import type { BroadcastLive as Live, OwnedBroadcast as Owned } from "./broadcasts";

vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => null) }));

const { createTunerStore } = await import("./tunerStore");
const { livePosition, nextRead } = await import("./live");
const { draftError, republishes, daysText, nextProgramme } = await import("./schedule");

const station = { id: "s", name: "House radio", requests: true };
const flush = () => new Promise((r) => setTimeout(r, 0));
const stops: (() => void)[] = [];
afterEach(() => stops.splice(0).forEach((s) => s()));

function setup() {
  let id: string | null = null;
  let changed = () => {};
  let failed: (message: string) => void = () => {};
  const api = {
    get: vi.fn(async () => id),
    join: vi.fn(async (next: string) => void (id = next)),
    leave: vi.fn(async () => void (id = null)),
    onChange: async (f: () => void) => ((changed = f), () => {}),
    onError: async (f: (m: string) => void) => ((failed = f), () => {}),
  };
  const store = createTunerStore(api as never, vi.fn(async () => station) as never);
  stops.push(store.subscribe(() => {}));
  return {
    store,
    api,
    native: async (next: string | null) => {
      id = next;
      changed();
      await flush();
    },
    fail: (m: string) => failed(m),
  };
}

it("offers a way back after a private pause, but not after Leave", async () => {
  const { store, native } = setup();
  await store.join(station);
  store.hear([4, 5]);
  await flush();
  await native(null);
  expect(store.getSnapshot()).toMatchObject({ station: null, left: station });
  expect(store.heard(4)).toBe(true);

  await store.join(station);
  await store.leave();
  await native(null);
  expect(store.getSnapshot()).toMatchObject({ station: null, left: null });
});

it("forgets the station when other music starts here", async () => {
  const { store, native } = setup();
  await store.join(station);
  store.forget();
  await native(null);
  expect(store.getSnapshot().left).toBeNull();
});

it("finds a station joined before the window opened and names it in problems", async () => {
  const { store, native, fail } = setup();
  await native("s");
  expect(store.getSnapshot().station).toEqual(station);
  const seen = vi.fn();
  store.onProblem(seen);
  fail("The server can't be reached");
  expect(seen).toHaveBeenCalledWith("The server can't be reached", station);
});

it("ignores a late join after Leave, even when the native reply is delayed", async () => {
  const { store, api } = setup();
  let finish = () => {};
  api.join.mockReturnValueOnce(
    new Promise<undefined>((resolve) => {
      finish = () => resolve(undefined);
    }),
  );
  const joining = store.join(station);
  await store.leave();
  finish();
  await joining;
  await flush();
  expect(store.getSnapshot()).toEqual({ station: null, left: null, joining: null });
});

it("limits rejoining to the station's latest playback window", async () => {
  const { store, native } = setup();
  await store.join(station);
  store.hear([4, 5]);
  store.hear([5, 6]);
  await native(null);
  expect(store.heard(4)).toBe(false);
  expect(store.heard(5)).toBe(true);
});

it("clears the private station and its tracks on a TV account change", async () => {
  const { store, native } = setup();
  await store.join(station);
  store.hear([4]);
  await native(null);
  store.reset();
  expect(store.getSnapshot().left).toBeNull();
  expect(store.heard(4)).toBe(false);
});

it("stays off the station when joining fails", async () => {
  const { store, api } = setup();
  api.join.mockRejectedValueOnce(new Error("busy"));
  await expect(store.join(station)).rejects.toThrow("busy");
  expect(store.getSnapshot()).toEqual({ station: null, left: null, joining: null });
});

it("counts the shared clock on and reads again at the next boundary", () => {
  const live = {
    serverTimeMs: 1000,
    positionMs: 5000,
    nextProgrammeMs: null,
    queue: [{ startMs: -4000, endMs: 6000 }],
  } as unknown as Live;
  expect(livePosition({ live, at: 100 }, 2100)).toEqual({ ms: 7000, length: 10_000 });
  expect(livePosition({ live, at: 100 }, 99_000)?.ms).toBe(10_000);
  expect(nextRead(live)).toBe(5500);
  expect(nextRead({ ...live, queue: [], nextProgrammeMs: 9_999_999 })).toBe(30_000);
});

const owned = {
  ...station,
  timeZone: "UTC",
  artworkId: null,
  programmes: [
    { name: "Day", days: [1, 2], minute: 480, source: { kind: "playlist", id: "a" } },
    { name: "Night", days: [1], minute: 1200, source: { kind: "playlist", id: "b" } },
  ],
} as unknown as Owned;

it("finds clashing programmes and missing music", () => {
  expect(draftError(owned)).toBeNull();
  const [day, night] = owned.programmes as [Owned["programmes"][0], Owned["programmes"][0]];
  expect(draftError({ ...owned, programmes: [day, { ...night, minute: 480 }] })).toMatch(
    /Day and Night both start on/,
  );
  expect(draftError({ ...owned, programmes: [nextProgramme([])] })).toBe(
    "Choose what All day plays.",
  );
  expect(draftError({ ...owned, programmes: [{ ...day, days: [] }] })).toMatch(/at least one day/);
});

it("knows which edits restart the station's clock", () => {
  expect(republishes(owned, { ...owned, name: "New", requests: false, artworkId: 3 })).toBe(false);
  const renamed = owned.programmes.map((p) => ({ ...p, name: "x", days: [...p.days].reverse() }));
  expect(republishes(owned, { ...owned, programmes: renamed })).toBe(false);
  expect(republishes(owned, { ...owned, timeZone: "Europe/Paris" })).toBe(true);
  expect(republishes(owned, { ...owned, programmes: [...owned.programmes].reverse() })).toBe(true);
  expect(daysText([7, 1, 2, 3, 4, 5, 6])).toBe("Every day");
});
