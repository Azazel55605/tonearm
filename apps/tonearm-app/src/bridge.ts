/** Calls into the Rust side when running inside Tauri; reports that it isn't otherwise. */
import type { RadioStatus } from "./radio";
import type { MusicProfile, TextureHints } from "./discovery";
import { Channel, convertFileSrc, invoke } from "@tauri-apps/api/core";
import { ambientCover } from "./ambientArt";
import type { Control } from "./ambientMix";
import type { SpeakerLayout } from "./speakers";
import { listen } from "@tauri-apps/api/event";
import {
  createVisualizerHub,
  parseSignalPath,
  type EqPreset,
  type LightingApi,
  type RecordingTags,
  type TrackCredit,
  type SignalPath,
  type SleepTimerState,
  type SoundStore,
  type TrackAnalysis,
  type VisualizerFrame,
  type VisualizerSource,
} from "@tonearm/design";

export const inTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/**
 * Visualizer frames from the engine's output, shared by every visible consumer (the
 * visualizer and the cover glow). Each subscription has an id, so a late stop never ends a
 * newer subscription.
 */
export function createEngineVisualizer(
  call: typeof invoke,
  ChannelType: typeof Channel,
): VisualizerSource {
  return createVisualizerHub((kinds, fps, onFrame) => {
    const channel = new ChannelType<VisualizerFrame>();
    let closed = false;
    channel.onmessage = (frame) => {
      if (!closed) onFrame(frame);
    };
    const id = call<number>("visualizer_subscribe", { kinds, fps, channel }).catch(() => undefined);
    return () => {
      closed = true;
      void id
        .then((i) => {
          if (i !== undefined) return call("visualizer_stop", { id: i });
        })
        .catch(() => {});
    };
  });
}

/** The engine's visualizer feed; undefined outside the app. */
export const engineVisualizer: VisualizerSource | undefined = inTauri()
  ? createEngineVisualizer(invoke, Channel)
  : undefined;

export interface AppInfo {
  version: string;
  os: string;
  arch: string;
  family: string;
  mobile: boolean;
  television: boolean;
  debug: boolean;
}

export async function appInfo(): Promise<AppInfo | null> {
  return inTauri() ? invoke<AppInfo>("app_info") : null;
}

/** A Signal Path produced by the Rust engine crates (test signal through the in-memory output). */
export async function engineSelfTest(): Promise<SignalPath | null> {
  return inTauri() ? parseSignalPath(await invoke("engine_self_test")) : null;
}

// Server, library and playback ----------------------------------------------

export interface ServerInfo {
  offlineMode?: boolean;
  url: string;
  username: string;
  role: string;
  /** False when HTTPS certificates aren't checked (self-signed home servers). */
  checkCertificate: boolean;
}

export interface Page<T> {
  items: T[];
  total: number;
  offset: number;
  limit: number;
}

export interface Artwork {
  id: number;
  dominant: string | null;
  vibrant: string | null;
}

export interface Album {
  id: number;
  title: string;
  artist: { id: number; name: string };
  year: number | null;
  trackCount: number;
  durationMs: number;
  format: {
    codec: string;
    sampleRate: number | null;
    bitDepth: number | null;
    lossless: boolean;
  } | null;
  artwork: Artwork | null;
}

export interface Track {
  credits?: TrackCredit[];
  id: number;
  title: string;
  artist: { id: number; name: string };
  album: { id: number; name: string };
  albumArtist: { id: number; name: string };
  trackNumber: number | null;
  discNumber: number | null;
  year: number | null;
  genre: string | null;
  composer?: string | null;
  recordingTags?: RecordingTags;
  acoustidId?: string | null;
  hasAcoustidFingerprint?: boolean;
  identificationSource?: "taggedId" | "taggedFingerprint" | "generated";
  identifiedTitle?: string;
  identifiedArtist?: string;
  musicbrainzRecordingId?: string | null;
  musicbrainzReleaseId?: string | null;
  loudness?: {
    trackLufs: number | null;
    trackPeakDb: number | null;
    albumLufs: number | null;
    albumPeakDb: number | null;
  };
  replayGain?: {
    trackGain: number | null;
    trackPeak: number | null;
    albumGain: number | null;
    albumPeak: number | null;
  };
  durationMs: number;
  startMs: number;
  endMs: number | null;
  format: {
    codec: string;
    sampleRate: number | null;
    bitDepth: number | null;
    channels: number | null;
    bitrateKbps: number | null;
    lossless: boolean;
  };
  fileSize: number;
  /** Source file SHA-256 when available from the server scanner. */
  fileDigest?: string;
  lyricsRevision?: string;
  fileName: string;
  /**
   * The library folder the file is in. Missing from older servers, from
   * tracks downloaded before servers sent it, and from this device's library.
   */
  folder?: TrackFolder;
  artworkId: number | null;
  /** Streamed through a server provider; file and device tracks leave it out. */
  provider?: ProviderRef;
  /**
   * Ambient sound generated on this device. Its negative ID encodes the mix;
   * it never goes into a server queue as it is.
   */
  ambient?: AmbientMix;
  /** Ambient sound at a demanding quality: why it can use more battery or data. */
  ambientWarning?: string | null;
}

export type AppProvider =
  "ytmusic" | "tunein" | "sunshine" | "orf" | "ard" | "archive" | "ambient" | "podcasts";
/** Where a streamed track comes from. The strings are opaque provider IDs. */
export interface ProviderRef {
  provider: AppProvider;
  id: string;
  /** A radio station: no seeking, no end. */
  live: boolean;
  artistId: string | null;
  albumId: string | null;
  explicit: boolean | null;
  lyricsAvailable: boolean | null;
  /** A server ambient mix: its recipe, for the cover and the mixer. */
  ambient?: AmbientMix;
}

/** Where a server track's file is: its library folder and the path inside it. */
export interface TrackFolder {
  rootId: number;
  rootName: string;
  /** e.g. `Artist/Album`; empty at the top of the library folder. */
  path: string;
}

/** An album with its tracks; the server sends the album's fields at the top level. */
export interface AlbumDetail extends Album {
  tracks: Track[];
}

export interface Artist {
  id: number;
  name: string;
  albumCount: number;
  trackCount: number;
  /** A cover from one of the artist's albums. */
  artworkId: number | null;
}

export interface ArtistDetail extends Artist {
  albums: Album[];
}

export interface SearchResults {
  artists: Artist[];
  albums: Album[];
  tracks: Track[];
}

export interface FolderRef {
  rootId: number;
  path: string;
  name: string;
}

/** What an admin chose for a server folder. */
export interface FolderSettings {
  rootId: number;
  path: string;
  description: string;
  artworkId: number | null;
  playOrder: "album" | "filename";
  recursive: boolean;
  shuffle: boolean;
  excludedFromDiscovery: boolean;
}

export interface Folder extends FolderRef {
  /** Only server folders an admin configured have these. */
  settings?: FolderSettings;
  trackCount: number;
  /** A cover from the music inside. */
  artworkId: number | null;
}

export interface FolderListing {
  folder: Folder | null;
  parents: FolderRef[];
  folders: Folder[];
  tracks: Track[];
}

export interface OutputDevice {
  id: string;
  name: string;
  direct: boolean;
}

export interface OutputBuffer {
  queued: number | null;
  capacity: number | null;
  underruns: number;
}

export type PlayerEvent =
  | { type: "radio"; radio: RadioStatus | null }
  | { type: "remember"; tracks: Track[] }
  | { type: "state"; state: "stopped" | "playing" | "paused" }
  | { type: "track"; index: number; id: string }
  | { type: "position"; ms: number }
  | { type: "buffered"; ms: number }
  | ({ type: "outputBuffer" } & OutputBuffer)
  | { type: "signalPath"; path: unknown }
  | { type: "error"; index: number | null; message: string }
  | { type: "skippedOffline"; count: number }
  | { type: "queueEnded" }
  | { type: "stopped"; reason: "stopPoint" | "sleepFade" }
  | { type: "queue"; ids: string[]; index: number }
  | { type: "modes"; shuffle: boolean; repeat: "off" | "all" | "one" }
  | { type: "output"; id: string };

/**
 * Errors from commands arrive as plain strings, and our own checks throw a plain `Error` with a
 * sentence to show. Anything else is a fault in the app: its text means nothing to a listener,
 * so it goes to the console and a general message is shown.
 */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error && e.constructor === Error) return e.message;
  console.error(e);
  return "Something went wrong. Try again.";
}

export type SendMethod = "GET" | "POST" | "PATCH" | "PUT" | "DELETE";

export const server = {
  status: () => invoke<ServerInfo | null>("server_status"),
  connect: (url: string, username: string, password: string, checkCertificate = true) =>
    invoke<ServerInfo>("server_connect", { url, username, password, checkCertificate }),
  disconnect: () => invoke<undefined>("server_disconnect"),
  get: <T>(path: string) => invoke<T>("api_get", { path }),
  /** A request that changes something on the server, e.g. a playlist. */
  send: <T>(method: SendMethod, path: string, body?: unknown) =>
    invoke<T>("api_send", { method, path, body: body ?? null }),
  /**
   * Returns a pending admin command. Pass null to close the previous server
   * stream without disclosing local playback.
   */
  report: (
    report: {
      trackId: number;
      positionMs: number;
      state: "playing" | "paused" | "stopped";
      output: string;
      signalPath: string | null;
    } | null,
  ) => invoke<"pause" | "stop" | null>("report_playback", { report }),
};

type Get = <T>(path: string) => Promise<T>;

/** The library API over one transport: the server, or the device index. */
export function makeLibrary(get: Get) {
  async function folderTracks(at: FolderRef, playback = false): Promise<Track[]> {
    const params = new URLSearchParams({ root: String(at.rootId), path: at.path });
    if (playback) params.set("playback", "true");
    const result = new Map<number, Track>();
    for (let offset = 0; ; offset += 5000) {
      if (offset > 0) params.set("offset", String(offset));
      const page = await get<Track[]>(`library/folders/tracks?${params}`);
      const before = result.size;
      for (const track of page) result.set(track.id, track);
      if (page.length < 5000) return [...result.values()];
      if (result.size === before)
        throw new Error(
          "Update the Tonearm server to download folders with more than 5,000 tracks.",
        );
    }
  }
  return {
    albums: (sort = "added", offset = 0, limit = 200) =>
      get<Page<Album>>(`albums?sort=${sort}&offset=${offset}&limit=${limit}`),
    album: (id: number) => get<AlbumDetail>(`albums/${id}`),
    artists: (offset = 0, limit = 500) =>
      get<Page<Artist>>(`artists?offset=${offset}&limit=${limit}`),
    artist: (id: number) => get<ArtistDetail>(`artists/${id}`),
    /** All of an artist's tracks, album by album. */
    artistTracks: (id: number) => get<Track[]>(`artists/${id}/tracks`),
    /**
     * Every track in a folder and its subfolders. With `playback`, only what the folder's
     * settings play, in their order. Downloads and playlists need all of it.
     */
    folderTracks,
    /** The library folder a track is in. */
    trackFolder: (id: number) => get<FolderRef>(`tracks/${id}/folder`),
    /** Tracks from the whole library in random order. */
    random: (limit = 300) => get<Track[]>(`tracks/random?limit=${limit}`),
    lyrics: (trackId: number) => get<Lyrics>(`tracks/${trackId}/lyrics`),
    search: (q: string) => get<SearchResults>(`search?q=${encodeURIComponent(q)}`),
    folders: (at?: FolderRef) =>
      get<FolderListing>(
        at
          ? `library/folders?${new URLSearchParams({ root: String(at.rootId), path: at.path }).toString()}`
          : "library/folders",
      ),
  };
}

export interface Lyrics {
  lines: { timeMs: number | null; text: string }[];
  source: string;
  synced: boolean;
}

export type LibraryApi = ReturnType<typeof makeLibrary>;

/** The server's library. */
export const library: LibraryApi = makeLibrary(server.get);

/**
 * The library indexed on this device, from folders the user picked. Its IDs
 * (tracks, albums, artists, artwork, folder roots) are negative, so they
 * never collide with server IDs in the queue, caches, marks or artwork.
 */
export const deviceLibrary: LibraryApi = makeLibrary((path) => invoke("local_get", { path }));

/** Reading the device cache never starts a scan or sends IDs to a server. */
export function trackAnalysis(
  id: number,
): Promise<TrackAnalysis & { profile?: MusicProfile | null; textureHints?: TextureHints }> {
  const path = `tracks/${id}/analysis`;
  return id < 0 ? invoke<TrackAnalysis>("local_get", { path }) : server.get<TrackAnalysis>(path);
}

/** One track or album by its ID, from whichever library it belongs to. */
export const trackById = (id: number) =>
  id < 0 ? invoke<Track>("local_get", { path: `tracks/${id}` }) : server.get<Track>(`tracks/${id}`);
export const albumById = (id: number) => (id < 0 ? deviceLibrary : library).album(id);

/** Requests to data kept on this device, e.g. device playlists; the same paths as the server. */
export const deviceSend = <T>(method: SendMethod, path: string, body?: unknown) =>
  invoke<T>("local_send", { method, path, body: body ?? null });

/** True for tracks, albums and artists from the device library. */
export const onDevice = (id: number) => id < 0;

/** Artwork through the app's `art:` scheme, which adds the session on the Rust side. */
export function artUrl(id: number | null | undefined, size = 512): string | undefined {
  return id == null ? undefined : convertFileSrc(`${id}/${size}`, "art");
}

/** A track's cover; ambient sound gets one drawn from its mix. */
export function trackArt(t: Track, size = 512): string | undefined {
  const mix = t.ambient ?? t.provider?.ambient;
  return mix ? ambientCover(mix) : artUrl(t.artworkId, size);
}

export type AndroidAudioMode = "auto" | "shared" | "hires" | "aaudio";
export type BluetoothPolicy = "system" | "match" | "highest";
export interface AndroidBluetoothSettings {
  available: boolean;
  device?: string;
  authorized?: boolean;
  policy?: BluetoothPolicy;
}
interface BluetoothFormat {
  name: string;
  rate?: number;
  bits?: number;
}
export interface AndroidAudioSettings {
  mode: AndroidAudioMode;
  maxRate: number;
  aaudioAvailable: boolean;
}

interface AndroidPcm {
  rate: number;
  bits: number;
  channels: number;
  floating: boolean;
}

interface WirelessReport {
  policy: BluetoothPolicy;
  selectable?: { name: string; rates: number[]; bits: number[] }[];
  requested?: BluetoothFormat;
  active?: BluetoothFormat;
  status: string;
}

export interface AndroidAudioReport {
  settings: AndroidAudioSettings;
  playback: {
    state: string;
    source?: string | null;
    networkAheadMs?: number | null;
    error?: string | null;
  };
  casting: boolean;
  focus: string;
  volume: number;
  maxVolume: number;
  muted: boolean;
  outputError?: string;
  wirelessSetup?: WirelessReport;
  stream?: AndroidPcm & {
    active: boolean;
    mode: AndroidAudioMode | "usb";
    wireless?: WirelessReport;
    usbUnityGain?: boolean;
    backend: string;
    requested: string;
    name: string;
    deviceId?: number;
    routes?: { name: string; id: number }[];
    transport?: string;
    sharing: string;
    usbMixer?: string;
    hardware?: AndroidPcm;
    burstFrames?: number;
    bufferMs: number;
    capacityMs: number;
    queuedMs: number;
    underruns?: number;
    maxFeedGapMs: number;
    writtenFrames: number;
    playedFrames: number;
  };
}

export const lighting: LightingApi = {
  get: () => invoke("lighting_get"),
  save: (lights) => invoke("lighting_save", { lights }),
  discover: () => invoke("lighting_discover"),
};

/** The server's lights, assigned to shared receivers. Needs an admin account. */
export const serverLighting: LightingApi = {
  get: () => server.get("lighting"),
  save: (lights) => server.send("PUT", "lighting", lights),
  discover: () => server.send("POST", "lighting/discover"),
};

export const outputs = {
  androidSettings: (id: string) => invoke<AndroidAudioSettings>("android_audio_settings", { id }),
  androidBluetoothSettings: (id: string) =>
    invoke<AndroidBluetoothSettings>("android_bluetooth_settings", { id }),
  configureBluetooth: (id: string, policy: BluetoothPolicy) =>
    invoke<AndroidBluetoothSettings>("android_bluetooth_configure", { id, policy }),
  configureAndroid: (id: string, mode: AndroidAudioMode, maxRate: number) =>
    invoke<AndroidAudioSettings>("android_configure_audio", { id, mode, maxRate }),
  diagnostics: () => invoke<AndroidAudioReport>("android_audio_diagnostics"),
  copyAudioReport: (report: string) => invoke<undefined>("android_copy_audio_report", { report }),
  /** Android: whether the app can add its Quick Settings tile (13+) and whether it's added. */
  tile: () => invoke<{ available: boolean; added: boolean }>("android_tile"),
  addTile: () => invoke<undefined>("android_add_tile"),
  onDesktopChange: (refresh: () => void) =>
    inTauri() ? listen("desktop-outputs", refresh) : Promise.resolve(() => {}),
  desktopLimit: (id: string, rate: number) =>
    invoke<undefined>("desktop_output_limit", { id, rate }),
  onAndroidChange: (refresh: () => void) => listen("android-outputs", refresh),
  list: () =>
    invoke<{ devices: OutputDevice[]; selected: string; maxRate?: number; soundKeys?: string[] }>(
      "output_devices",
    ),
  select: (id: string) => invoke<undefined>("output_select", { id }),
};

/** Android keeps display metadata with the native queue for lock-screen controls. */
/** Queue entries for the engine. The album id keeps tracks of one album from crossfading. */
export function queueTracks(tracks: Track[], withMetadata: boolean) {
  return withMetadata
    ? tracks.map((t) => ({ ...t, albumId: t.album.id }))
    : tracks.map(({ id, fileName, startMs, endMs, album, loudness, replayGain }) => ({
        id,
        fileName,
        startMs,
        endMs,
        albumId: album.id,
        ...(loudness && { loudness }),
        ...(replayGain && { replayGain }),
      }));
}

export type AmbientLayer = "white" | "pink" | "brown" | "ocean" | "rain" | "wind";
export type AmbientQuality = "auto" | "standard" | "high" | "hiRes" | "ultra" | "custom";
export interface Pcm {
  sampleRate: number;
  bitDepth: number;
}
/** White, pink and brown noise. Cuts are 20–20,000 Hz, or 0 for off. */
export interface NoiseSettings {
  /** 0 white, 50 pink, 100 brown; null keeps the layer's own colour. */
  colour: number | null;
  lowCutHz: number;
  highCutHz: number;
  width: number;
  modulation: number;
  /** Seconds, 1–60. */
  period: number;
}
export interface OceanSettings {
  /** Seconds between waves, 3–30. */
  interval: number;
  /** Seconds per wave, 1–15. */
  duration: number;
  strength: number;
  irregularity: number;
  foam: number;
  undertow: number;
  distance: number;
  movement: number;
}
export type RainSurface = "water" | "leaves" | "window" | "roof" | "pavement";
export interface RainSettings {
  intensity: number;
  dropSize: number;
  variation: number;
  surface: RainSurface;
  droplets: number;
  drips: number;
  /** Mean seconds between drips, 1–60. */
  dripInterval: number;
  distance: number;
  thunder: number;
}
export type WindEnvironment = "open" | "trees" | "mountain" | "buildings";
export interface WindSettings {
  strength: number;
  gustStrength: number;
  /** Seconds between gusts, 2–60. */
  interval: number;
  /** Seconds per gust, 1–20. */
  duration: number;
  swell: number;
  turbulence: number;
  whistling: number;
  movement: number;
  environment: WindEnvironment;
}
export type AmbientCategory = "nature" | "everyday" | "synthetic";
/** One added sound beyond the original six: its level and its controls' values. */
export type SoundValues = { level: number } & Record<string, number | string>;
/** Added sounds by ID. A missing ID isn't in the mix; an empty object uses its defaults. */
export type ExtraLayers = Record<string, Partial<SoundValues>>;
/** A sound beyond the original six, as the app's catalogue describes it. */
export interface SoundDefinition {
  id: string;
  name: string;
  category: AmbientCategory;
  /** It only works as intended on headphones (binaural beats). */
  headphones: boolean;
  defaults: SoundValues;
  controls: Control[];
  presets: { name: string; values: SoundValues }[];
}

/** Azimuth is in degrees from straight ahead, positive to the right. */
export interface AmbientPosition {
  azimuth: number;
  distance: number;
  motion: number;
}
export interface AmbientScene {
  layout: SpeakerLayout;
  room: "dry" | "studio" | "hall" | "cavern";
  reverb: number;
  evolution: number;
  /** Seconds, 15–600. */
  period: number;
  positions: Record<string, AmbientPosition>;
}
export type AmbientSceneDraft = Partial<Omit<AmbientScene, "positions">> & {
  positions?: Record<string, Partial<AmbientPosition>>;
};

/** Everything beyond the levels. Amounts are whole numbers from 0 to 100. */
export interface AmbientSettings extends Pcm {
  version: 2;
  quality: AmbientQuality;
  /** 0–4,294,967,295; the same seed plays the same variation. */
  seed: number;
  white: NoiseSettings;
  pink: NoiseSettings;
  brown: NoiseSettings;
  ocean: OceanSettings;
  rain: RainSettings;
  wind: WindSettings;
  /** Sounds beyond the original six; left out when there are none. */
  layers?: ExtraLayers;
  scene?: AmbientSceneDraft;
}
/** What may be sent: any part of the settings, the backend fills in the rest. */
export type AmbientSettingsDraft = Partial<
  Omit<AmbientSettings, AmbientLayer | "layers"> & {
    layers: ExtraLayers;
  } & {
    [K in AmbientLayer]: Partial<AmbientSettings[K]>;
  }
>;

/** Destination reached at atSec. Omit fadeSec to interpolate from the previous cue. */
export interface AmbientKeyframe {
  atSec: number;
  fadeSec?: number;
  mix: Omit<AmbientMix, "timeline">;
}
/** Levels from 0 to 100 (missing is 0) and a length of 1–360 minutes (60 if missing). */
export interface AmbientMix {
  timeline?: AmbientKeyframe[];
  white?: number;
  pink?: number;
  brown?: number;
  ocean?: number;
  rain?: number;
  wind?: number;
  minutes?: number;
  /** Left out when every setting is the default. */
  settings?: AmbientSettingsDraft;
}

export interface AmbientCatalogue {
  builtins: AmbientPreset[];
  /** Combined starters. Missing on versions without scene settings. */
  soundscapes?: AmbientPreset[];
  /** Ordinary, editable mixes with two timed changes. */
  timelines?: AmbientPreset[];
  saved: AmbientPreset[];
  defaults: AmbientSettings;
  /** Three starting points for each layer. */
  layerPresets: Record<AmbientLayer, AmbientPreset[]>;
  rates: number[];
  bitDepths: number[];
  qualities: AmbientQuality[];
  /** Android, including TV. */
  mobile: boolean;
  /** The other sounds; missing on older app versions, which only have the six. */
  sounds?: SoundDefinition[];
}

/** What a draft would cost, without queueing anything. */
export interface AmbientInspection {
  automatic: boolean;
  mobile: boolean;
  channels?: 2 | 6 | 8;
  /** Requested on this device; Auto reports its opening preference. */
  format: Pcm;
  warning: string | null;
  server: { format: Pcm; bitrateKbps: number; byteLength: number; container: "wav" | "caf" };
  receiver: Pcm;
  changes?: number;
  activeLayers?: number;
  totalLevel?: number;
  headphonesRecommended?: boolean;
}
export interface AmbientPreset {
  name: string;
  mix: AmbientMix;
}
export interface AmbientOverlay {
  mix: AmbientMix | null;
  level: number;
}

/** Generated sound. Presets are kept on this device and work offline and signed out. */
export const ambient = {
  get: () => invoke<AmbientCatalogue>("ambient_get"),
  inspect: (mix: AmbientMix) => invoke<AmbientInspection>("ambient_inspect", { mix }),
  /** Plays edits on the local ambient track `id`; null goes back to its queued mix. */
  preview: (id: number, mix: AmbientMix | null) =>
    invoke<undefined>("ambient_preview", { id, mix }),
  /** Session-only background for music on this device. Leaves the queue intact. */
  overlay: () => invoke<AmbientOverlay>("ambient_overlay_get"),
  setOverlay: (mix: AmbientMix | null, level: number) =>
    invoke<AmbientOverlay>("ambient_overlay_set", { mix, level }),
  /** Replaces a preset with the same name; returns the saved presets. */
  save: (preset: AmbientPreset) => invoke<AmbientPreset[]>("ambient_save", { preset }),
  remove: (name: string) => invoke<AmbientPreset[]>("ambient_delete", { name }),
  /** A track for this device or a direct receiver. */
  /** Each call picks a new variation unless the mix has a chosen one. `keepTake` keeps the last pick. */
  track: (preset: AmbientPreset, keepTake = false) =>
    invoke<Track>("ambient_track", { preset, ...(keepTake && { keepTake }) }),
};

/** Plays of this device's queue are recorded by the app; it needs each track's text and length. */
export const history = {
  get: () => invoke<{ paused: boolean } | null>("history_get"),
  setPaused: (paused: boolean) => invoke<undefined>("history_set_paused", { paused }),
  /** Best effort: recording must never get in the way of playback. */
  remember: (tracks: Track[]) =>
    Promise.resolve()
      .then(() =>
        invoke<undefined>("history_remember", {
          // Ambient sound leaves no play records.
          tracks: tracks
            .filter((t) => !t.ambient)
            .map((t) => ({
              id: t.id,
              title: t.title,
              artist: t.artist.name,
              album: t.album.name,
              durationMs: Math.max(0, Math.round(t.durationMs)),
            })),
        }),
      )
      .catch(() => undefined),
};

/** The sleep timer runs in native code so it keeps going with the screen off. */
export const sleep = {
  get: () => invoke<SleepTimerState>("sleep_get"),
  set: (mode: SleepTimerState["mode"], minutes?: number) =>
    invoke<SleepTimerState>("sleep_set", { mode, minutes }),
  listen: (cb: (state: SleepTimerState) => void) =>
    listen<SleepTimerState>("sleep", (e) => cb(e.payload)),
  onError: (cb: (message: string) => void) => listen<string>("sleep-error", (e) => cb(e.payload)),
};

/** Local desktop playback only. Receivers use the focused CastRoute. */
export interface DesktopVolume {
  level: number;
  muted: boolean;
}
export const volume = {
  get: () => invoke<DesktopVolume>("volume_get"),
  set: (change: Partial<DesktopVolume>, save = true) =>
    invoke<DesktopVolume>("volume_set", { ...change, save }),
  listen: (cb: (value: DesktopVolume) => void) =>
    listen<DesktopVolume>("volume-changed", (e) => cb(e.payload)),
};

export const player = {
  recover: () => invoke<boolean>("sessions_recover"),
  androidSnapshot: () => invoke<AndroidSnapshot | null>("android_player_snapshot"),
  load: (
    tracks: Track[],
    start: number,
    opts: { play?: boolean; positionMs?: number; withMetadata?: boolean } = {},
  ) => {
    void history.remember(tracks);
    return invoke<undefined>("player_load", {
      queue: queueTracks(tracks, opts.withMetadata ?? false),
      start,
      play: opts.play ?? true,
      positionMs: Math.round(opts.positionMs ?? 0),
    });
  },
  /** Puts tracks into the queue before position `at`. */
  insert: (tracks: Track[], at: number, withMetadata = false) => {
    void history.remember(tracks);
    return invoke<undefined>("player_insert", {
      queue: queueTracks(tracks, withMetadata),
      at,
    });
  },
  queue: (action: "remove" | "move" | "jump" | "clearUpcoming", index?: number, to?: number) =>
    invoke<undefined>("player_queue", { action, index, to }),
  modes: (modes: { shuffle?: boolean; repeat?: "off" | "all" | "one" }) =>
    invoke<undefined>("player_modes", modes),
  command: (command: "play" | "pause" | "next" | "previous" | "stop") =>
    invoke<undefined>("player_command", { command }),
  seek: (ms: number) => invoke<undefined>("player_seek", { ms: Math.max(0, Math.round(ms)) }),
  listen: (cb: (e: PlayerEvent) => void) => listen<PlayerEvent>("player", (e) => cb(e.payload)),
};

export interface AndroidSnapshot {
  radio?: RadioStatus | null;
  shuffle?: boolean;
  repeat?: "one" | "all" | "off";
  skippedOffline?: number;
  bufferedMs?: number | null;
  queue: Track[];
  index: number;
  state: "playing" | "paused" | "stopped";
  positionMs: number;
  signalPath: unknown;
  error: string | null;
}

/** `24/96` for hi-res integer formats, otherwise the codec. */
export function formatBadge(
  f: { codec: string; sampleRate: number | null; bitDepth: number | null } | null,
) {
  if (!f) return undefined;
  if (f.bitDepth && f.sampleRate) return `${f.bitDepth}/${Math.round(f.sampleRate / 100) / 10}`;
  return f.codec.toUpperCase();
}

/** Track details for the desktop's media controls. */
export const media = {
  metadata: (t: Track) =>
    invoke<undefined>("media_metadata", {
      title: t.title,
      artist: t.artist.name,
      album: t.album.name,
      durationMs: t.durationMs,
      artworkId: t.artworkId,
    }),
  /** The favourite tracks, for the lock-screen heart while the web view sleeps. */
  favourites: (favourites: { server: number[]; device: number[]; serverWritable: boolean }) =>
    invoke<undefined>("media_favourites", { favourites }),
  /** Native code changed a favourite (from the lock screen); refresh that library. */
  onFavourites: (cb: (scope: "server" | "device") => void) =>
    listen<"server" | "device">("favourites", (e) => cb(e.payload)),
};

export interface SoundView {
  store: SoundStore;
  builtins: EqPreset[];
  notice: string | null;
}

/** EQ, crossfeed and crossfade settings, kept by the app in `sound.json`. */
export const sound = {
  onChange: (cb: () => void) => listen("sound-changed", cb),
  get: () => invoke<SoundView>("sound_get"),
  /** Applies now; writes the file when `save` is set. */
  set: (store: SoundStore, save: boolean) => invoke<undefined>("sound_set", { store, save }),
  /** Desktop: the saved file's path. Android: null (the share sheet opened). */
  export: (name: string, text: string) => invoke<string | null>("sound_export", { name, text }),
};
