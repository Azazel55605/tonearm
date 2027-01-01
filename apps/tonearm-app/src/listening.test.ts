import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));

const {
  FavouriteStore,
  makeListeningApi,
  reportFavourites,
  groupByDay,
  dayLabel,
  ago,
  listeningRhythm,
} = await import("./listening");

const memory = () => {
  const m = new Map<string, string>();
  return {
    getItem: (k: string) => m.get(k) ?? null,
    setItem: (k: string, v: string) => void m.set(k, v),
  };
};

const ids = (tracks: number[]) => ({ tracks, albums: [], artists: [] });

describe("favourites", () => {
  it("reports favourite tracks to native code whenever they change", async () => {
    const send = vi.fn((method: string, path: string) =>
      Promise.resolve(path === "favourites/ids" ? ids([3]) : null),
    );
    const api = makeListeningApi(send as never);
    const store = new FavouriteStore({ server: api, device: makeListeningApi(vi.fn() as never) });
    const sent: unknown[] = [];
    const stop = reportFavourites(store, (r) => sent.push(r));
    expect(sent).toEqual([{ server: [], device: [], serverWritable: true }]);
    await store.refresh("server");
    expect(sent.at(-1)).toEqual({ server: [3], device: [], serverWritable: true });
    stop();
    await store.refresh("server");
    expect(sent).toHaveLength(2);
  });

  it("change at once and revert when the request fails", async () => {
    let fail = false;
    const send = vi.fn((method: string, path: string) => {
      if (path === "favourites/ids") return Promise.resolve(ids([1]));
      return fail ? Promise.reject(new Error("Can't reach the server")) : Promise.resolve(null);
    });
    const problems: string[] = [];
    const store = new FavouriteStore(
      { server: makeListeningApi(send as never), device: makeListeningApi(vi.fn() as never) },
      memory(),
      "k",
      (m) => problems.push(m),
    );
    await store.refresh("server");
    expect(store.isOn("track", 1)).toBe(true);
    const done = store.toggle("track", 2);
    expect(store.isOn("track", 2)).toBe(true);
    await done;
    expect(send).toHaveBeenCalledWith("PUT", "favourites/track/2", undefined);
    fail = true;
    await store.toggle("track", 1);
    expect(store.isOn("track", 1)).toBe(true);
    expect(problems).toEqual(["Couldn't remove from favourites: Can't reach the server"]);
  });

  it("send device ids to the device and keep a server copy for offline", async () => {
    const device = vi.fn((_m: string, path: string) =>
      Promise.resolve(path === "favourites/ids" ? ids([-4]) : null),
    );
    const storage = memory();
    const online = new FavouriteStore(
      {
        server: makeListeningApi((() => Promise.resolve(ids([7]))) as never),
        device: makeListeningApi(device as never),
      },
      storage,
      "k",
    );
    await online.refresh("server");
    await online.refresh("device");
    await online.toggle("track", -4);
    expect(device).toHaveBeenCalledWith("DELETE", "favourites/track/-4", undefined);

    const offline = new FavouriteStore(
      { server: null, device: makeListeningApi(device as never) },
      storage,
      "k",
    );
    expect(offline.isOn("track", 7)).toBe(true);
    expect(offline.canChange(7)).toBe(false);
    expect(offline.canChange(-4)).toBe(true);
  });
});

describe("history days", () => {
  const now = new Date(2026, 11, 12, 15, 0).getTime();
  // Dates follow the device, so the tests do too.
  const day = (d: Date, year?: "numeric") =>
    d.toLocaleDateString(undefined, {
      weekday: "short",
      day: "numeric",
      month: "short",
      ...(year && { year }),
    });
  it("name days plainly", () => {
    expect(dayLabel(new Date(2026, 11, 12, 9).getTime(), now)).toBe("Today");
    expect(dayLabel(new Date(2026, 11, 11, 23).getTime(), now)).toBe("Yesterday");
    expect(dayLabel(new Date(2026, 11, 7, 9).getTime(), now)).toBe(day(new Date(2026, 11, 7)));
    expect(dayLabel(new Date(2025, 11, 7, 9).getTime(), now)).toBe(
      day(new Date(2025, 11, 7), "numeric"),
    );
  });

  it("group plays newest first", () => {
    const play = (id: string, d: Date) => ({ id, startedAt: d.getTime() }) as never;
    const groups = groupByDay(
      [
        play("a", new Date(2026, 11, 12, 9)),
        play("b", new Date(2026, 11, 12, 8)),
        play("c", new Date(2026, 11, 10, 8)),
      ],
      now,
    );
    expect(groups.map((g) => [g.label, g.plays.length])).toEqual([
      ["Today", 2],
      [day(new Date(2026, 11, 10)), 1],
    ]);
  });

  it("say how long ago", () => {
    expect(ago(now - 30_000, now)).toBe("Just now");
    expect(ago(now - 5 * 60_000, now)).toBe("5 min ago");
    expect(ago(now - 2 * 3_600_000, now)).toBe("2 h ago");
    expect(ago(now - 3 * 86_400_000, now)).toBe("3 days ago");
  });
});

it("stores only the station definition and draws batches separately", async () => {
  const send = vi.fn().mockResolvedValue(null);
  const api = makeListeningApi(send).radio;
  const station = {
    library: "device",
    seed: { kind: "folder", rootId: -1, path: "Jazz /Live" },
    discovery: 41,
  } as const;
  await api.create("Late", station);
  await api.list();
  await api.get("abc");
  await api.update("abc", "Night", station);
  await api.preview(station, [-2], [-3]);
  await api.remove("abc");
  expect(send.mock.calls).toEqual([
    ["POST", "radio/stations", { name: "Late", station }],
    ["GET", "radio/stations"],
    ["GET", "radio/stations/abc"],
    ["PUT", "radio/stations/abc", { name: "Night", station }],
    ["POST", "radio/next", { station, exclude: [-2], recent: [-3] }],
    ["DELETE", "radio/stations/abc"],
  ]);
});

describe("listeningRhythm", () => {
  const now = new Date(2027, 0, 1, 15).getTime(); // a Friday
  const at = (...d: [number, number, number, number]) => new Date(...d).getTime();

  it("sorts hours into the last seven days and the hours of the week", () => {
    const { bars, week } = listeningRhythm(
      [
        [at(2026, 11, 31, 23), 1000],
        [at(2027, 0, 1, 9), 2000],
        [at(2027, 0, 1, 10), 500],
      ],
      "week",
      now,
    );
    expect(bars).toHaveLength(7);
    expect(bars.slice(-2).map((b) => [b.name, b.ms])).toEqual([
      ["Thursday 31 December", 1000],
      ["Friday 1 January", 2500],
    ]);
    expect(week[3]?.[23]).toBe(1000);
    expect(week[4]?.[9]).toBe(2000);
  });

  it("groups a year by month, across the turn of the year", () => {
    const { bars } = listeningRhythm([[at(2026, 10, 30, 12), 700]], "year", now);
    expect(bars).toHaveLength(12);
    expect(bars.at(-1)?.name).toBe("January 2027");
    expect(bars.find((b) => b.name === "November 2026")?.ms).toBe(700);
  });
});
