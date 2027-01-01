/**
 * Development only: a pretend library and player behind the Tauri IPC, so the TV
 * interface can be built and checked in a desktop browser at 960 × 540.
 * Open http://localhost:1420/tv.html (add ?signin to start at the sign-in page).
 * Arrows and Enter drive the remote adapter; Escape or Backspace is Back.
 */
import type { BroadcastDetail, BroadcastLive } from "../broadcasts";
import type { MixDraw, MixPreview, MixRecipe, SavedRecipe } from "../discovery";
import type { Scene, SceneLibrary, SceneSetup } from "../scenes";
import type {
  EditionAlbum,
  MapQuery,
  MusicMap,
  MusicUniverse,
  UniverseQuery,
} from "@tonearm/design";
import { generatedCover } from "@tonearm/design";
import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import type { Album, Artist, Folder, Track } from "../bridge";
import { shuffled } from "../ItemMenu";
import type { TvCollection, TvPage } from "./library";
import type { TvMessage, TvPlayer } from "./player";

interface Internals {
  runCallback: (id: number, data: unknown) => void;
  convertFileSrc: (path: string, protocol?: string) => string;
}
type ChannelLike = { id: number };

const names = [
  ["Lena Osk", ["Quiet Machinery", "A Room With No Echo", "Copper Wire"]],
  ["The Northern Sound", ["Harbour Lights", "Low Tide", "Signal Fires"]],
  ["Marta Vell", ["Field Recordings II", "Paper Boats"]],
  ["Kito & Rhee", ["Slow Signal", "Night Bus", "Tape Delay", "Sunday Morning"]],
  ["Orla Finch", ["Glass Houses", "Weather Report"]],
  ["Ansel Ward", ["Long Exposure", "Grain", "Darkroom"]],
  ["Juniper Hall", ["Second Floor", "Open Windows"]],
  ["Pale Fires", ["Ember", "Smoke Signals", "Kindling"]],
] as const;
const words = [
  "Morning",
  "Echo",
  "Static",
  "Drift",
  "Harbour",
  "Lantern",
  "Thread",
  "Orbit",
  "Copper",
  "Moss",
  "Tide",
  "Window",
];

const artists: Artist[] = [];
const albums: Album[] = [];
const tracks: Track[] = [];
let trackId = 1;
names.forEach(([artistName, albumNames], a) => {
  const artistId = a + 1;
  let count = 0;
  albumNames.forEach((title, b) => {
    const albumId = artistId * 10 + b;
    const year = 2008 + ((a * 3 + b) % 16);
    const n = 6 + ((a + b) % 6);
    const bits = (a + b) % 3 === 0 ? 24 : 16;
    const rate = bits === 24 ? 96000 : 44100;
    for (let t = 0; t < n; t++) {
      tracks.push({
        id: trackId++,
        title: `${words[(a * 5 + b * 3 + t) % words.length]} ${["I", "II", "III", "IV", "V"][t % 5]}`,
        artist: { id: artistId, name: artistName },
        album: { id: albumId, name: title },
        albumArtist: { id: artistId, name: artistName },
        trackNumber: t + 1,
        discNumber: 1,
        year,
        genre: null,
        durationMs: (150 + ((a * 37 + t * 23) % 200)) * 1000,
        startMs: 0,
        endMs: null,
        format: {
          codec: "flac",
          sampleRate: rate,
          bitDepth: bits,
          channels: 2,
          bitrateKbps: null,
          lossless: true,
        },
        fileSize: 0,
        fileName: `${t + 1}.flac`,
        folder: { rootId: 1, rootName: "Music", path: `${artistName}/${title}` },
        artworkId: albumId,
      });
    }
    count += n;
    albums.push({
      id: albumId,
      title,
      artist: { id: artistId, name: artistName },
      year,
      trackCount: n,
      durationMs: 0,
      format: { codec: "flac", sampleRate: rate, bitDepth: bits, lossless: true },
      artwork: { id: albumId, dominant: null, vibrant: null },
    });
  });
  artists.push({
    id: artistId,
    name: artistName,
    albumCount: albumNames.length,
    trackCount: count,
    artworkId: artistId * 10,
  });
});
// A larger grid to scroll through.
for (let i = 0; i < 40; i++) {
  const source = albums[i % albums.length];
  if (source)
    albums.push({ ...source, id: 1000 + i, title: `${source.title} (Live ${2010 + (i % 12)})` });
}

const page = <T>(items: T[], offset: number, limit: number) => ({
  items: items.slice(offset, offset + limit),
  total: items.length,
  offset,
  limit,
});

function folderListing(path?: string): { folders: Folder[]; tracks: Track[] } {
  if (path === undefined) {
    return {
      folders: [{ rootId: 1, path: "", name: "Music", trackCount: tracks.length, artworkId: 10 }],
      tracks: [],
    };
  }
  if (!path) {
    return {
      folders: artists.map((a) => ({
        rootId: 1,
        path: a.name,
        name: a.name,
        trackCount: a.trackCount,
        artworkId: a.artworkId,
      })),
      tracks: [],
    };
  }
  const artist = artists.find((a) => a.name === path);
  if (artist) {
    return {
      folders: albums
        .filter((al) => al.artist.id === artist.id && al.id < 1000)
        .map((al) => ({
          rootId: 1,
          path: `${path}/${al.title}`,
          name: al.title,
          trackCount: al.trackCount,
          artworkId: al.id,
        })),
      tracks: [],
    };
  }
  return { folders: [], tracks: tracks.filter((t) => t.folder?.path === path) };
}

function resolve(c: TvCollection): { folders: Folder[]; tracks: Track[] } {
  switch (c.kind) {
    case "album":
      return {
        folders: [],
        tracks: tracks.filter(
          (t) => t.album.id === (albums.find((a) => a.id === c.id)?.artwork?.id ?? c.id),
        ),
      };
    case "artist":
      return { folders: [], tracks: tracks.filter((t) => t.artist.id === c.id) };
    case "folder":
      return folderListing(c.path);
    case "downloads":
      return { folders: [], tracks: tracks.slice(0, 40) };
    case "favourites":
      return { folders: [], tracks: tracks.filter((t) => t.id % 7 === 0) };
    case "playlist":
    case "mix":
      return { folders: [], tracks: tracks.filter((t) => t.id % (c.id.length + 3) === 1) };
  }
}

// ---------- Player ----------

const state = {
  queue: tracks.slice(0, 9) as Track[],
  index: 2,
  state: "paused" as TvPlayer["state"],
  positionMs: 61_000,
  shuffle: false,
  repeat: "off" as TvPlayer["repeat"],
  revision: 1,
  output: "TV speakers",
};
const watchers = new Map<number, { channel: ChannelLike; index: number }>();
let watchId = 0;
const internals = () =>
  (window as unknown as { __TAURI_INTERNALS__: Internals }).__TAURI_INTERNALS__;

function send(message: TvMessage) {
  for (const w of watchers.values())
    internals().runCallback(w.channel.id, { index: w.index++, message });
}
function snapshot(): TvPlayer {
  const current = state.queue[state.index] ?? null;
  const hires = (current?.format.bitDepth ?? 16) > 16;
  return {
    current,
    next: state.queue[state.index + 1] ?? null,
    index: state.index,
    total: state.queue.length,
    revision: state.revision,
    state: current ? state.state : "stopped",
    shuffle: state.shuffle,
    repeat: state.repeat,
    output: state.output,
    error: null,
    skippedOffline: 0,
    signal: hires
      ? {
          text: "Bit-perfect · 96 kHz / 24-bit",
          status: "bitPerfect",
          stages: ["bitPerfect", "bitPerfect", "bitPerfect", "bitPerfect", "bitPerfect"],
        }
      : {
          text: "Modified · 48 kHz / 16-bit",
          status: "modified",
          stages: ["bitPerfect", "bitPerfect", "bitPerfect", "modified", "unknown"],
        },
  };
}
const progress = () => ({ positionMs: state.positionMs, bufferedMs: null });
const publish = () => send({ type: "snapshot", ...snapshot(), ...progress() });
function changeQueue() {
  state.revision++;
  publish();
}
function jump(index: number) {
  state.index = Math.max(0, Math.min(index, state.queue.length - 1));
  state.positionMs = 0;
  state.state = "playing";
  publish();
}
setInterval(() => {
  if (state.state !== "playing" || !watchers.size) return;
  const current = state.queue[state.index];
  state.positionMs += 1000;
  if (current && state.positionMs >= current.durationMs) {
    if (state.index + 1 < state.queue.length) jump(state.index + 1);
    else {
      state.state = "stopped";
      publish();
    }
  } else send({ type: "progress", ...progress() });
}, 1000);

// ---------- Collections ----------

let openHandle = 0;
let open: { folders: Folder[]; tracks: Track[]; folderSettings?: TvPage["folderSettings"] } | null =
  null;
function tvPage(offset: number, limit: number): TvPage {
  if (!open) throw new Error("This list was closed. Open it again.");
  const rows = [...open.folders, ...open.tracks].slice(offset, offset + limit);
  const folders = rows.filter((r): r is Folder => !("title" in r));
  return {
    handle: openHandle,
    offset,
    limit,
    folderCount: open.folders.length,
    folderSettings: open.folderSettings,
    trackCount: open.tracks.length,
    unavailable: 0,
    folders,
    tracks: rows.filter((r): r is Track => "title" in r),
  };
}

// ---------- Server API ----------

let signedIn = !new URLSearchParams(location.search).has("signin");
let session = {
  offlineMode: new URLSearchParams(location.search).has("offline"),
  url: "https://music.example:8350",
  username: "listener",
  role: "user",
  checkCertificate: true,
};
let soundStore: unknown = { presets: [], outputs: {}, crossfade: { enabled: false, seconds: 6 } };
const savedQueue = (id: string, name: string) => ({
  id,
  name,
  updatedAt: Date.now() - 3_600_000,
  trackCount: 24,
  trackId: 1,
  index: 6,
  positionMs: 83_000,
  shuffle: false,
  repeat: "off",
  state: "paused",
  radio: false,
});
let savedQueues = [savedQueue("last", "Last session"), savedQueue("1", "Sunday morning")];
let sleepState = { mode: "off", endsAt: null as number | null };
let connectSettings = { name: "Living room TV", enabled: false, shared: false, endAction: "stop" };

const demoProviders = ["tunein", "orf", "ambient"];

/** Stations and categories for the Streaming section; stations play demo tracks. */
function providerPage(provider: string, kind: string, id: string | null) {
  const names = id
    ? ["Late show", "Morning drive", "Weekend mix"]
    : ["Jazz", "Classic rock", "News"];
  const items = names.map((title, i) => {
    const t = tracks[(title.length * 7 + i) % tracks.length] as Track;
    return {
      provider,
      kind: "station",
      id: `${kind}-${id ?? "root"}-${i}`,
      title: `${title} radio`,
      subtitle: provider === "orf" ? "ORF" : "Live",
      artworkId: t.artworkId,
      artwork: null,
      durationMs: null,
      live: true,
      stream: null,
      track: { ...t, title: `${title} radio` },
    };
  });
  const categories = id
    ? []
    : ["Indie", "Electronic"].map((title) => ({
        provider,
        kind: "category",
        id: `${kind}-${title}`,
        title,
        subtitle: null,
        artworkId: null,
        artwork: null,
        durationMs: null,
        live: false,
        stream: null,
        track: null,
      }));
  return { items: [...items, ...categories], next: null };
}

/** An edition whose tracks pair up by number, so every album can be compared with any other. */
function demoEdition(id: number): EditionAlbum {
  const album = albums.find((x) => x.id === id);
  const count = album?.trackCount ?? 0;
  return {
    id,
    title: album?.title ?? "",
    artist: album?.artist.name ?? "",
    year: album?.year ?? null,
    manual: false,
    artworkId: album?.artwork?.id ?? null,
    loudnessLufs: -11.2,
    truePeakDb: -0.4,
    tracks: Array.from({ length: count }, (_, i) => ({
      id: id * 100 + i,
      disc: 1,
      number: i + 1,
      title: `${words[i % words.length]} ${["I", "II", "III"][i % 3]}`,
      durationMs: 200_000 + i * 7_000,
      codec: "flac",
      lossless: true,
      sampleRate: 44_100,
      bitDepth: 16,
      channels: 2,
      bitrateKbps: null,
      loudnessLufs: i === 2 ? null : -11 - i * 0.3,
      truePeakDb: i === 2 ? null : -0.4,
      dynamicRangeDb: i === 2 ? null : 10.6,
      loudnessRangeLu: i === 2 ? null : 6.1,
      matches: albums
        .filter((x) => x.id !== id && x.trackCount > i)
        .map((x) => ({
          trackId: x.id * 100 + i,
          kind: i % 2 ? ("candidateRecording" as const) : ("possibleAlternateMaster" as const),
        })),
    })),
  };
}

// Discover: a fixed order of the pretend library, so a seed always gives the same mix.
const recipe = (patch: MixRecipe = {}): Required<MixRecipe> => ({
  sources: [],
  onlySources: false,
  mode: "forYou",
  minutes: 45,
  discovery: 50,
  minBpm: null,
  maxBpm: null,
  curve: "balanced",
  fadeSeconds: 6,
  ...patch,
});
let demoRecipes: SavedRecipe[] = [
  {
    id: "gym",
    name: "Gym",
    available: true,
    updatedAt: 0,
    recipe: recipe({ curve: "rising", minBpm: 120 }),
  },
  {
    id: "gone",
    name: "Old favourites",
    available: false,
    updatedAt: 0,
    recipe: recipe({ sources: [{ kind: "album", id: 999 }], onlySources: true }),
  },
];

function demoMix(draw: MixDraw, count = 12): MixPreview {
  const seed = draw.seed ?? Math.floor(Math.random() * 1000);
  const left = tracks.filter((t) => !draw.exclude?.includes(t.id) && t.id !== draw.replaceId);
  const start = { forYou: 0, unheard: 40, rediscover: 80 }[draw.recipe?.mode ?? "forYou"];
  const drawn = left.map((_, i) => left[(start + seed + i * 7) % left.length] as Track);
  const pool = [...new Set(drawn)];
  const list = draw.trackIds
    ? draw.trackIds.map((id) =>
        id === draw.replaceId
          ? (pool.find((t) => !draw.trackIds?.includes(t.id)) as Track)
          : (tracks.find((t) => t.id === id) as Track),
      )
    : pool.slice(0, count);
  const fade = draw.recipe?.fadeSeconds ?? 6;
  return {
    seed,
    entries: list.map((track, i) => ({
      track,
      reasons: [
        ["Because you like Lena Osk", "You haven’t heard this", "Similar sound to Low Tide"][
          i % 3
        ] as string,
        ...(i % 2 ? ["Fits the energy curve"] : []),
      ],
      profile:
        i % 4 === 3
          ? null
          : {
              bpm: 96 + ((track.id * 5) % 60),
              key: "A minor",
              energy: 30 + ((track.id * 7) % 60),
              rhythm: 50,
              tonal: 50,
              bass: 50,
              midrange: 50,
              brightness: 50,
            },
    })),
    durationMs: list.reduce((sum, t) => sum + t.durationMs, 0),
    transitions: list.slice(1).map((to, i) => ({
      from: (list[i] as Track).id,
      to: to.id,
      reason: !fade ? "off" : i % 4 === 2 ? "format" : i % 2 ? "fixed" : "smart",
      overlapMs: !fade || i % 4 === 2 ? 0 : fade * 1000,
      plan: null,
    })),
    coverage: { total: tracks.length, analysed: tracks.length - 9 },
  };
}

const origins = [
  ["Oslo, Norway", 59.9, 10.8],
  ["Newcastle, United Kingdom", 55, -1.6],
  ["Vienna, Austria", 48.2, 16.4],
  null,
  ["Montreal, Canada", 45.5, -73.6],
  ["Oslo, Norway", 59.9, 10.8],
  null,
  ["Melbourne, Australia", -37.8, 145],
] as const;
function demoMap(query: MapQuery): MusicMap {
  const all = artists.map((a, i): MusicMap["items"][number] => {
    const at = origins[i];
    return {
      artistId: a.id,
      artist: a.name,
      trackCount: a.trackCount,
      trackId: tracks.find((t) => t.artist.id === a.id)?.id ?? 0,
      artworkId: a.artworkId ?? null,
      personId: null,
      beginArea: null,
      areaHint: null,
      countryHint: null,
      origin: at
        ? { label: at[0], source: "Album booklet", latitude: at[1], longitude: at[2] }
        : null,
    };
  });
  const found = all.filter(
    (a) =>
      (!query.artistId || a.artistId === query.artistId) &&
      (!query.unknownOnly || !a.origin) &&
      `${a.artist} ${a.origin?.label ?? ""}`.toLowerCase().includes((query.q ?? "").toLowerCase()),
  );
  const offset = query.offset ?? 0;
  return {
    total: found.length,
    unknown: found.filter((a) => !a.origin).length,
    items: found.slice(offset, offset + (query.limit ?? 200)),
    ...(query.artistId && {
      trackIds: tracks.filter((t) => t.artist.id === query.artistId).map((t) => t.id),
    }),
  };
}
function demoUniverse(query: UniverseQuery): MusicUniverse {
  const at = (n: number) => ((Math.sin(n) * 43758.5453) % 1) * 0.95;
  const focus = query.trackId ?? null;
  const first = focus ? tracks.findIndex((t) => t.id === focus) : 0;
  const nodes = [...tracks.slice(first), ...tracks.slice(0, first)]
    .slice(0, query.limit ?? 96)
    .map((t): MusicUniverse["nodes"][number] => {
      const [x, y, z] = [at(t.id), at(t.id * 2.3), at(t.id * 3.7)];
      const share = (v: number) => Math.round(50 + v * 45);
      return {
        trackId: t.id,
        title: t.title,
        artistId: t.artist.id,
        artist: t.artist.name,
        albumId: t.album.id,
        artworkId: t.artworkId,
        profile: {
          bpm: 90 + (t.id % 70),
          key: "A minor",
          energy: share(x),
          rhythm: share(x),
          tonal: share(z),
          bass: share(-y),
          midrange: 50,
          brightness: share(y),
        },
        x,
        y,
        z,
      };
    });
  const seen = new Set<string>();
  const edges = nodes.flatMap((a) =>
    nodes
      .filter((b) => b !== a)
      .map((b) => ({ b, d: Math.hypot(a.x - b.x, a.y - b.y, a.z - b.z) }))
      .sort((m, n) => m.d - n.d)
      .slice(0, 3)
      .flatMap(({ b, d }) => {
        const [from, to] = [Math.min(a.trackId, b.trackId), Math.max(a.trackId, b.trackId)];
        if (seen.has(`${from}-${to}`)) return [];
        seen.add(`${from}-${to}`);
        return { from, to, distance: Math.round(d * 100) };
      }),
  );
  return { coverage: { total: tracks.length, analysed: tracks.length - 9 }, focus, nodes, edges };
}

const updates = {
  enabled: false,
  current: "0.1.0",
  available: null,
  url: "https://github.com/Azazel55605/tonearm/releases/",
  checked: false,
};
let followed: string | null = null;
const demoStation: BroadcastDetail = {
  id: "house",
  owner: true,
  name: "House radio",
  timeZone: "Europe/Paris",
  artworkId: 41,
  requests: true,
  programmeCount: 2,
  publishedMs: Date.now() - 3_600_000,
  revision: 1,
  unavailable: 0,
  members: [{ userId: 2, username: "guest" }],
  programmes: [
    {
      name: "Breakfast",
      days: [1, 2, 3, 4, 5],
      minute: 420,
      source: { kind: "playlist", id: "focus" },
    },
    {
      name: "All evening",
      days: [1, 2, 3, 4, 5, 6, 7],
      minute: 1050,
      source: { kind: "playlist", id: "evening" },
    },
  ],
};
function demoLive(): BroadcastLive {
  const now = Date.now();
  let at = now - 74_000;
  return {
    station: demoStation,
    serverTimeMs: now,
    positionMs: 74_000,
    nextProgrammeMs: now + 7_200_000,
    queue: tracks.slice(30, 38).map((track, i) => {
      const startMs = at;
      at += track.durationMs;
      return { startMs, endMs: at, track, programme: "All evening", requested: i === 2 };
    }),
    recent: tracks.slice(26, 30).map((track, i) => ({
      startMs: now - (i + 1) * 260_000,
      endMs: now - i * 260_000,
      track,
      programme: "All evening",
      requested: false,
    })),
  };
}

function sent(method: string, path: string, body: unknown): unknown {
  const [area, kind, id] = path.split("/");
  if (area === "discovery" && kind === "picks")
    return demoMix({ recipe: body as MixRecipe, seed: 3 }, 30);
  if (area === "discovery" && kind === "preview") return demoMix(body as MixDraw);
  if (area === "discovery" && kind === "map") return demoMap(body as MapQuery);
  if (area === "discovery" && kind === "universe") return demoUniverse(body as UniverseQuery);
  if (area === "discovery") {
    const found = demoRecipes.find((r) => r.id === id);
    if (method === "GET") return id ? found : demoRecipes;
    if (method === "DELETE") {
      demoRecipes = demoRecipes.filter((r) => r !== found);
      return null;
    }
    const input = body as { name: string; recipe: MixRecipe };
    const saved: SavedRecipe = {
      id: id ?? `recipe-${demoRecipes.length + 1}`,
      name: input.name,
      available: true,
      updatedAt: Date.now(),
      recipe: recipe(input.recipe),
    };
    demoRecipes = [...demoRecipes.filter((r) => r.id !== saved.id), saved];
    return saved;
  }
  if (area === "broadcasts") {
    if (path.endsWith("/live")) return demoLive();
    if (path.endsWith("/requests"))
      return { startMs: Date.now() + 240_000, endMs: Date.now() + 480_000 };
    if (method !== "GET") return demoStation;
    return kind ? demoStation : [demoStation];
  }
  return get(path);
}

function get(path: string): unknown {
  const url = new URL(path, "http://demo/");
  const q = url.searchParams;
  const n = (key: string, fallback: number) => Number(q.get(key) ?? fallback);
  const browse = /^\/providers\/(\w+)\/browse$/.exec(url.pathname);
  if (browse) return providerPage(browse[1] ?? "", q.get("kind") ?? "", q.get("id"));
  switch (url.pathname) {
    case "/albums": {
      const artistId = q.get("artistId");
      const list = artistId
        ? albums.filter((a) => a.artist.id === Number(artistId))
        : q.get("sort") === "title"
          ? [...albums].sort((a, b) => a.title.localeCompare(b.title))
          : albums;
      return page(list, n("offset", 0), n("limit", 12));
    }
    case "/library/editions": {
      const at = albums.findIndex((x) => x.id === n("album", 0));
      const ids = [0, 1, 2].flatMap((i) => albums[at + i]?.id ?? []);
      if (at < 0 || ids.length < 3) return { groups: [], suggestions: [] };
      return {
        groups: [{ id: 1, name: "Editions", preferredAlbumId: ids[1], albumIds: ids.slice(0, 2) }],
        suggestions: [{ albumIds: [ids[0], ids[2]], reason: "artistTitle" }],
      };
    }
    case "/artists":
      return page(artists, n("offset", 0), n("limit", 12));
    case "/plays":
      return {
        plays: tracks.slice(20, 34).map((t, i) => ({
          id: `p${i}`,
          trackId: t.id,
          startedAt: Date.now() - i * 600_000,
          playedMs: t.durationMs,
          title: t.title,
          artist: t.artist.name,
          album: t.album.name,
          track: i === 3 ? null : t,
        })),
        next: null,
      };
    case "/search": {
      const text = (q.get("q") ?? "").toLowerCase();
      const limit = n("limit", 8);
      return {
        artists: artists.filter((a) => a.name.toLowerCase().includes(text)).slice(0, limit),
        albums: albums
          .filter(
            (a) =>
              a.title.toLowerCase().includes(text) || a.artist.name.toLowerCase().includes(text),
          )
          .slice(0, limit),
        tracks: tracks.filter((t) => t.title.toLowerCase().includes(text)).slice(0, limit),
      };
    }
    case "/connect":
      return {
        players: [],
        schedules: [],
        resume: {
          savedAt: Date.now() - 3_600_000,
          queue: { ids: [3, 4, 5, 6], index: 0, positionMs: 0, shuffle: false, repeat: "off" },
        },
      };
    case "/providers":
      return demoProviders.map((provider) => ({
        provider,
        enabled: true,
        configured: true,
        linked: true,
        access: "playback",
        username: null,
        quality: null,
        collections: provider === "tunein" ? ["music", "local", "talk"] : ["stations"],
        capabilities: ["queue"],
      }));
    case "/playlists":
      return [
        {
          id: "evening",
          name: "Evening",
          description: "Slow and warm",
          trackCount: 18,
          durationMs: 0,
          artworkIds: [20, 41],
          updatedAt: 0,
        },
        {
          id: "focus",
          name: "Focus",
          description: "",
          trackCount: 32,
          durationMs: 0,
          artworkIds: [61],
          updatedAt: 0,
        },
      ];
    case "/radio/stations":
      return [];
    case "/mixes":
      return [
        {
          id: "daily",
          kind: "mix",
          name: "Daily mix",
          description: "From your recent listening",
          trackCount: 25,
          durationMs: 0,
          artworkIds: [70],
        },
      ];
  }
  const lyrics = /^\/tracks\/(\d+)\/lyrics$/.exec(url.pathname);
  if (lyrics) {
    const lines = [
      "Under the copper wire",
      "the city hums along",
      "every window open",
      "to the same old song",
      "",
      "and the tide comes in",
      "and the tide goes out",
    ];
    return {
      synced: true,
      source: "Demo",
      lines: lines.map((text, i) => ({ timeMs: i * 6000, text })),
    };
  }
  throw new Error(`Demo has no ${url.pathname}`);
}

let demoScenes: SceneLibrary = {
  scope: "demo",
  version: 1,
  revision: 1,
  scenes: [
    {
      id: "evening",
      name: "Evening",
      target: "local",
      volume: 25,
      ceiling: 40,
      ambient: { mode: "overlay", mix: { rain: 35 }, level: 12 },
      timer: { mode: "minutes", minutes: 30 },
    },
    { id: "focus", name: "Focus", target: "output", eq: "off", crossfeed: "light" },
  ],
  bindings: {},
  pending: false,
  conflict: null,
  syncError: null,
  lastRun: null,
  active: null,
  gain: { level: 100, muted: false },
  shortcuts: false,
};

let backChannel: ChannelLike | null = null;
let backIndex = 0;

export function installTvDemo() {
  mockIPC(
    (cmd, payload) => {
      const args = (payload ?? {}) as Record<string, unknown>;
      switch (cmd) {
        case "server_status":
          return signedIn ? session : null;
        case "server_connect":
          if (args.password !== "demo")
            throw new Error("Wrong username or password. In the demo the password is “demo”.");
          signedIn = true;
          return session;
        case "downloads_action": {
          const action = args.action as { kind: string; value: boolean };
          if (action.kind === "setOffline") session = { ...session, offlineMode: action.value };
          return null;
        }
        case "server_disconnect":
          signedIn = false;
          return null;
        case "api_get":
        case "local_get":
          return get(args.path as string);
        case "api_send":
          if (args.path === "library/editions/compare")
            return { albums: (args.body as { albumIds: number[] }).albumIds.map(demoEdition) };
          return sent(args.method as string, args.path as string, args.body);
        case "local_send":
          return sent(args.method as string, args.path as string, args.body);
        case "broadcast_get":
          return followed;
        case "broadcast_join":
          followed = args.id as string;
          state.queue = demoLive().queue.map((q) => q.track);
          changeQueue();
          jump(0);
          void emit("broadcast-changed");
          return null;
        case "broadcast_leave":
          followed = null;
          void emit("broadcast-changed");
          return null;
        case "server_version":
          return "0.1.0";
        case "updates_get":
          return updates;
        case "updates_set":
          updates.enabled = args.enabled as boolean;
          return null;
        case "app_info":
          return {
            version: "0.1.0-demo",
            os: "android",
            arch: "aarch64",
            family: "unix",
            mobile: false,
            television: true,
            debug: true,
          };
        case "tv_watch": {
          const id = ++watchId;
          watchers.set(id, { channel: args.channel as ChannelLike, index: 0 });
          setTimeout(publish, 50);
          return id;
        }
        case "tv_unwatch":
          watchers.delete(args.id as number);
          return null;
        case "tv_queue": {
          const offset = args.offset as number;
          return {
            ...page(state.queue, offset, args.limit as number),
            index: state.index,
            revision: state.revision,
          };
        }
        case "tv_open": {
          const collection = args.collection as TvCollection;
          open = resolve(collection);
          if (
            args.scope === "server" &&
            collection.kind === "folder" &&
            collection.rootId != null
          ) {
            open.folderSettings = {
              rootId: collection.rootId,
              path: collection.path ?? "",
              description: "Transfers from the first pressings.\nSides follow each other.",
              artworkId: null,
              playOrder: "filename",
              recursive: true,
              shuffle: true,
              excludedFromDiscovery: false,
            };
          }
          openHandle++;
          return tvPage(args.offset as number, args.limit as number);
        }
        case "tv_page":
          if (args.handle !== openHandle) throw new Error("This list was closed. Open it again.");
          return tvPage(args.offset as number, args.limit as number);
        case "tv_close":
          if (args.handle === openHandle) open = null;
          return null;
        case "tv_play": {
          if (!open || args.handle !== openHandle)
            throw new Error("This list was closed. Open it again.");
          const list = args.folder
            ? shuffled(open.tracks.length ? open.tracks : tracks.slice(0, 6))
            : open.tracks;
          if (args.action === "play") {
            state.queue = list.slice();
            changeQueue();
            jump(args.index as number);
          } else {
            state.queue.splice(
              args.action === "next" ? state.index + 1 : state.queue.length,
              0,
              ...list,
            );
            changeQueue();
          }
          return null;
        }
        case "player_load":
          state.queue = (args.queue as Track[]).slice();
          changeQueue();
          jump(args.start as number);
          return null;
        case "player_insert":
          state.queue.splice(args.at as number, 0, ...(args.queue as Track[]));
          changeQueue();
          return null;
        case "player_queue": {
          const i = args.index as number;
          if (args.action === "jump") jump(i);
          if (args.action === "remove") {
            state.queue.splice(i, 1);
            if (i < state.index) state.index--;
            changeQueue();
          }
          if (args.action === "move") {
            const moved = state.queue.splice(i, 1);
            state.queue.splice(args.to as number, 0, ...moved);
            changeQueue();
          }
          if (args.action === "clearUpcoming") {
            state.queue.length = state.index + 1;
            changeQueue();
          }
          return null;
        }
        case "player_modes":
          if (typeof args.shuffle === "boolean") state.shuffle = args.shuffle;
          if (typeof args.repeat === "string") state.repeat = args.repeat as TvPlayer["repeat"];
          publish();
          return null;
        case "player_command":
          if (args.command === "play") state.state = "playing";
          if (args.command === "pause") {
            state.state = "paused";
            if (followed) {
              followed = null;
              void emit("broadcast-changed");
            }
          }
          if (args.command === "stop") state.state = "stopped";
          if (args.command === "next") jump(state.index + 1);
          if (args.command === "previous")
            jump(state.positionMs > 3000 ? state.index : state.index - 1);
          publish();
          return null;
        case "player_seek":
          state.positionMs = args.ms as number;
          send({ type: "progress", ...progress() });
          return null;
        case "output_devices":
          return {
            devices: [
              { id: "TV speakers", name: "TV speakers", direct: false },
              { id: "usb", name: "USB DAC", direct: true },
            ],
            selected: state.output,
          };
        case "output_select":
          state.output = args.id as string;
          publish();
          return null;
        case "ambient_get":
          return {
            builtins: [],
            soundscapes: [
              { name: "Rainy night", mix: { rain: 40, wind: 10, minutes: 60 } },
              { name: "Ocean shore", mix: { ocean: 45, minutes: 90 } },
            ],
            timelines: [
              {
                name: "A passing storm",
                mix: {
                  ocean: 30,
                  minutes: 1,
                  timeline: [
                    { atSec: 24, fadeSec: 12, mix: { rain: 70, wind: 40 } },
                    { atSec: 54, fadeSec: 20, mix: { ocean: 30 } },
                  ],
                },
              },
            ],
            saved: [],
            layerPresets: {},
            rates: [48000],
            bitDepths: [24],
            qualities: [],
            mobile: true,
          };
        case "ambient_track": {
          const preset = args.preset as { name: string; mix: { minutes?: number } };
          return {
            ...(tracks[0] as Track),
            id: -1,
            title: preset.name,
            artist: { id: 0, name: "Ambient sound" },
            album: { id: 0, name: "Ambient sound" },
            durationMs: (preset.mix.minutes ?? 60) * 60_000,
            artworkId: null,
            ambient: preset.mix,
          };
        }
        case "sound_set":
          soundStore = args.store;
          return null;
        case "sound_get":
          return {
            store: soundStore,
            builtins: [],
            notice: null,
          };
        case "sessions_get":
          return {
            guard: { sessionId: "demo", revision: state.revision },
            canSave: state.queue.length > 0,
            canUndo: true,
            canRedo: false,
            sessions: savedQueues,
          };
        case "sessions_save":
          savedQueues = [...savedQueues, savedQueue(String(Date.now()), args.name as string)];
          return savedQueues.at(-1)?.id;
        case "sessions_delete":
          savedQueues = savedQueues.filter((s) => s.id !== args.id);
          return null;
        case "sleep_get":
          return sleepState;
        case "sleep_set":
          sleepState = {
            mode: args.mode as string,
            endsAt: args.mode === "minutes" ? Date.now() + (args.minutes as number) * 60_000 : null,
          };
          return sleepState;
        case "connect_settings":
          return connectSettings;
        case "connect_configure":
          connectSettings = args.settings as typeof connectSettings;
          return connectSettings;
        case "connect_resume":
          state.queue = tracks.slice(2, 6);
          changeQueue();
          jump(0);
          return null;
        case "plugin:app|register_listener":
        case "plugin:app|registerListener":
          if (args.event === "back-button") {
            // A channel numbers its messages from 0; a new one must start again.
            backChannel = args.handler as ChannelLike;
            backIndex = 0;
          }
          return null;
        case "scenes_get":
          return demoScenes;
        case "scenes_outputs":
          return [{ id: "usb", name: "USB DAC", key: "usb", trigger: true, direct: true }];
        case "scenes_preview": {
          const scene = args.scene as Scene;
          const mapped = scene.target !== "output" || !!demoScenes.bindings[scene.id]?.endpoint;
          return {
            ready: mapped,
            destination: mapped ? (scene.target === "output" ? "USB DAC" : "TV speakers") : null,
            issues: mapped
              ? []
              : [
                  {
                    component: "target",
                    message: "Map this scene to a destination on this device first.",
                  },
                ],
            warnings:
              scene.ambient?.mode === "overlay"
                ? ["The overlay mixes with local PCM music and waits while paused."]
                : [],
            playing: false,
            remote: false,
          };
        }
        case "scenes_configure":
          demoScenes = {
            ...demoScenes,
            version: demoScenes.version + 1,
            bindings: { ...demoScenes.bindings, [String(args.id)]: args.setup as SceneSetup },
          };
          return demoScenes;
        case "scenes_run": {
          const id = String(args.id);
          const lastRun = {
            id,
            reason: "manual" as const,
            atMs: Date.now(),
            error: null,
            warnings: [],
          };
          demoScenes = { ...demoScenes, active: { id, ceiling: null }, lastRun };
          return lastRun;
        }
        case "scenes_restore":
          demoScenes = { ...demoScenes, active: null };
          return { warnings: [] };
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  internals().convertFileSrc = (path) => generatedCover(`Demo cover ${path.split("/")[0]}`);

  // Desktop keys stand in for the remote.
  window.addEventListener(
    "keydown",
    (e) => {
      if (e.target instanceof HTMLInputElement && !e.target.readOnly && e.key !== "Escape") return;
      if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Enter"].includes(e.key)) {
        e.preventDefault();
        window.__tonearmTVKey?.(e.key as "Enter");
      } else if (e.key === "Escape" || e.key === "Backspace") {
        e.preventDefault();
        const dialog = [...document.querySelectorAll<HTMLDialogElement>("dialog[open]")].at(-1);
        if (dialog) dialog.close();
        else if (backChannel)
          internals().runCallback(backChannel.id, { index: backIndex++, message: {} });
      }
    },
    true,
  );
}
