/**
 * Invented sample data and a simulated player for the gallery, previews and
 * the app skeleton. Nothing here refers to real artists or recordings.
 */
import { useCallback, useEffect, useMemo, useState } from "react";
import example from "../../../../../fixtures/signal-path.example.json";
import { generatedCover } from "../components/Artwork";
import { moveItem } from "../components/Queue";
import type { NowPlayingTrack } from "../components/Player";
import type { Lyrics, Queue, QueueItem, StreamSession, TrackDetailsData } from "../types/player";
import { parseSignalPath, type SignalPath } from "../types/signalPath";

export interface DemoAlbum {
  title: string;
  artist: string;
  badge: string;
  year: number;
  genre: string;
  tracks: { title: string; durationSec: number }[];
}

export const demoAlbums: DemoAlbum[] = [
  {
    title: "Quiet Machinery",
    artist: "Lena Osk",
    badge: "24/96",
    year: 2024,
    genre: "Ambient pop",
    tracks: [
      { title: "Before the Needle Drops", durationSec: 194 },
      { title: "Copper Wire", durationSec: 287 },
      { title: "A Room With No Echo", durationSec: 341 },
      { title: "Idle Hands, Idle Motors", durationSec: 228 },
      { title: "Groove Wear", durationSec: 402 },
    ],
  },
  {
    title: "Harbour Lights",
    artist: "The Northern Sound",
    badge: "16/44.1",
    year: 2019,
    genre: "Folk",
    tracks: [
      { title: "Low Tide", durationSec: 212 },
      { title: "Lanterns", durationSec: 248 },
      { title: "Salt in the Hinges", durationSec: 199 },
    ],
  },
  {
    title: "Field Recordings II",
    artist: "Marta Vell",
    badge: "DSD64",
    year: 2022,
    genre: "Field recording",
    tracks: [
      { title: "Morning, East Window", durationSec: 431 },
      { title: "Rain on Tin", durationSec: 377 },
    ],
  },
  {
    title: "Slow Signal",
    artist: "Kito & Rhee",
    badge: "24/192",
    year: 2025,
    genre: "Electronic",
    tracks: [
      { title: "Carrier", durationSec: 305 },
      { title: "Sidebands", durationSec: 264 },
      { title: "Squelch", durationSec: 289 },
    ],
  },
  {
    title: "Paper Houses",
    artist: "Juniper Hale",
    badge: "24/48",
    year: 2021,
    genre: "Indie",
    tracks: [
      { title: "Fold Lines", durationSec: 201 },
      { title: "Weather Inside", durationSec: 233 },
    ],
  },
  {
    title: "Undertow",
    artist: "Ost Ensemble",
    badge: "16/44.1",
    year: 2017,
    genre: "Chamber",
    tracks: [{ title: "Second Movement", durationSec: 518 }],
  },
  {
    title: "Low Orbit",
    artist: "Sanna Ríos",
    badge: "24/96",
    year: 2023,
    genre: "Jazz",
    tracks: [
      { title: "Perigee", durationSec: 356 },
      { title: "Apogee", durationSec: 392 },
    ],
  },
  {
    title: "Velvet Static",
    artist: "The Long Afternoon",
    badge: "24/88.2",
    year: 2020,
    genre: "Shoegaze",
    tracks: [{ title: "Tape Hiss Lullaby", durationSec: 274 }],
  },
];

export const coverFor = (album: Pick<DemoAlbum, "artist" | "title">) =>
  generatedCover(`${album.artist} — ${album.title}`);

let idCounter = 0;
const toItem = (album: DemoAlbum, t: { title: string; durationSec: number }): QueueItem => ({
  id: `q${idCounter++}`,
  title: t.title,
  artist: album.artist,
  album: album.title,
  artUrl: coverFor(album),
  durationSec: t.durationSec,
});

const first = demoAlbums[0] as DemoAlbum;

/** A queue: two tracks played, two added by hand, then the rest of an album. */
export function demoQueue(): Queue {
  const a = (i: number) => demoAlbums[i] as DemoAlbum;
  return {
    history: first.tracks.slice(0, 1).map((t) => toItem(first, t)),
    upNext: [
      toItem(a(3), a(3).tracks[0] as DemoAlbum["tracks"][number]),
      toItem(a(6), a(6).tracks[1] as DemoAlbum["tracks"][number]),
      toItem(a(1), a(1).tracks[1] as DemoAlbum["tracks"][number]),
    ],
    context: { label: first.title, items: first.tracks.slice(2).map((t) => toItem(first, t)) },
  };
}

export const demoLyrics: Lyrics = {
  source: "Copper Wire.lrc",
  lines: [
    [12, "Pulled the cable through the floorboards"],
    [19, "Left a little light on in the hall"],
    [26, "Every signal that I ever sent you"],
    [33, "Got there late or didn't get there at all"],
    [42, ""],
    [48, "So run it clean, run it copper"],
    [55, "Nothing added, nothing lost"],
    [62, "Keep the noise floor low and steady"],
    [69, "Tell me plainly what it cost"],
    [80, ""],
    [86, "There's a hum when the fridge is running"],
    [93, "There's a crackle when you close the door"],
    [100, "I could filter out the whole apartment"],
    [107, "But I'd rather hear it like before"],
    [118, "So run it clean, run it copper"],
    [125, "Nothing added, nothing lost"],
  ].map(([s, text]) => ({ timeMs: (s as number) * 1000, text: text as string })),
};

export const demoUnsyncedLyrics: Lyrics = {
  source: "Embedded in file",
  lines: [
    "Low tide, the boats lean over",
    "Like they're listening for something",
    "",
    "Lanterns on the harbour wall",
  ].map((text) => ({ timeMs: null, text })),
};

export function demoDetails(track: NowPlayingTrack): TrackDetailsData {
  const album = demoAlbums.find((a) => a.title === track.album) ?? first;
  const n = album.tracks.findIndex((t) => t.title === track.title) + 1;
  return {
    title: track.title,
    artist: track.artist,
    album: track.album,
    albumArtist: album.artist,
    year: album.year,
    trackNumber: n || 1,
    trackCount: album.tracks.length,
    discNumber: 1,
    genre: album.genre,
    credits: [
      { role: "Composer", names: [track.artist] },
      { role: "Producer", names: ["R. Amundsen"] },
      { role: "Mastering", names: ["Halvard Studio"] },
    ],
    file: {
      path: `/music/lossless/${album.artist}/${album.year} - ${album.title}/${String(n || 1).padStart(2, "0")} - ${track.title}.flac`,
      codec: "FLAC",
      container: "FLAC",
      sizeBytes: Math.round(track.durationSec * 4608 * 125 * 0.62),
      bitrateKbps: 2856,
      sampleRate: 96000,
      bitDepth: 24,
      channels: 2,
    },
    replayGain: { trackGainDb: -6.42, albumGainDb: -7.1, trackPeak: 0.988525 },
    musicBrainz: {
      recordingId: "00000000-0000-4000-8000-000000000001",
      releaseId: "00000000-0000-4000-8000-000000000002",
    },
  };
}

export const demoModifiedPath: SignalPath = parseSignalPath(example);

export const demoBitPerfectPath: SignalPath = parseSignalPath({
  stages: demoModifiedPath.stages.map((s) =>
    s.kind === "processing"
      ? {
          ...s,
          status: "bitPerfect",
          summary: "No processing",
          output: s.input,
          properties: [],
          notes: [],
        }
      : s.kind === "output"
        ? {
            ...s,
            status: "bitPerfect",
            summary: "ALSA hw:1,0 · exclusive",
            input: s.input && { ...s.input, sampleRate: 96000 },
            properties: [
              { key: "sampleRate", configured: "96000", reported: "96000" },
              { key: "exclusiveMode", configured: "on", reported: "on" },
            ],
            notes: [],
          }
        : s,
  ),
});

export function demoSessions(): StreamSession[] {
  const a = (i: number) => demoAlbums[i] as DemoAlbum;
  const t = (i: number, j: number) => {
    const al = a(i);
    const tr = al.tracks[j] as DemoAlbum["tracks"][number];
    return {
      title: tr.title,
      artist: al.artist,
      album: al.title,
      artUrl: coverFor(al),
      durationSec: tr.durationSec,
    };
  };
  return [
    {
      id: "s1",
      user: "alex",
      client: { app: "Tonearm for Linux", device: "Studio desktop" },
      network: "local",
      address: "192.168.1.24",
      track: t(0, 1),
      positionSec: 96,
      state: "playing",
      delivery: { kind: "original", format: "FLAC 24-bit / 96 kHz", bitrateKbps: 2856 },
      transport: "bitPerfect",
      output: "USB DAC · ALSA exclusive",
    },
    {
      id: "s2",
      user: "sam",
      client: { app: "Tonearm for Android", device: "Pixel phone" },
      network: "remote",
      address: "203.0.113.7",
      track: t(3, 1),
      positionSec: 151,
      state: "playing",
      delivery: {
        kind: "transcoded",
        from: "FLAC 24/192",
        to: "Opus 192 kbps",
        bitrateKbps: 192,
        reason: "Mobile data profile set by the user",
      },
      transport: "modified",
      output: "Phone speaker",
    },
    {
      id: "s3",
      user: "alex",
      client: { app: "Server cast session", device: "Living room" },
      network: "local",
      track: t(6, 0),
      positionSec: 40,
      state: "paused",
      delivery: {
        kind: "transcoded",
        from: "FLAC 24/96",
        to: "FLAC 24/48",
        bitrateKbps: 1420,
        reason: "Chromecast supports up to 48 kHz",
      },
      transport: "modified",
      castTo: "Living room speaker (Chromecast)",
    },
  ];
}

/** Index in `demoPlaylist` of an album's first track. */
export const firstTrackOf = (albumTitle: string) =>
  Math.max(
    0,
    demoPlaylist.findIndex((t) => t.album === albumTitle),
  );

/** Every track of every album, in order, for the simulated player. */
export const demoPlaylist: NowPlayingTrack[] = demoAlbums.flatMap((al) =>
  al.tracks.map((t) => ({
    title: t.title,
    artist: al.artist,
    album: al.title,
    durationSec: t.durationSec,
    artUrl: coverFor(al),
  })),
);

/**
 * A simulated player: position advances while playing, tracks change at the
 * end, the queue can be edited. No audio.
 */
export function useDemoPlayer(startIndex = 1) {
  const [index, setIndex] = useState(startIndex);
  const [playing, setPlaying] = useState(true);
  const [position, setPosition] = useState(96);
  const [volume, setVolume] = useState(72);
  const [muted, setMuted] = useState(false);
  const [queue, setQueue] = useState<Queue>(demoQueue);
  const track = demoPlaylist[index % demoPlaylist.length] as NowPlayingTrack;

  const go = useCallback((delta: number) => {
    setIndex((i) => (i + delta + demoPlaylist.length) % demoPlaylist.length);
    setPosition(0);
  }, []);

  useEffect(() => {
    if (!playing) return;
    const id = setInterval(() => setPosition((p) => p + 0.25), 250);
    return () => clearInterval(id);
  }, [playing]);

  // At the end of a track, move on (state adjusted during render, not in an updater).
  if (position >= track.durationSec) {
    setIndex((i) => (i + 1) % demoPlaylist.length);
    setPosition(0);
  }

  const lyrics =
    track.title === "Copper Wire"
      ? demoLyrics
      : track.album === "Harbour Lights"
        ? demoUnsyncedLyrics
        : null;
  const details = useMemo(() => demoDetails(track), [track]);
  // Alternate between paths so the Signal Path pulse can be seen on track changes.
  const signalPath = index % 2 === 1 ? demoBitPerfectPath : demoModifiedPath;

  return {
    track,
    previousTrack: demoPlaylist[(index - 1 + demoPlaylist.length) % demoPlaylist.length],
    nextTrack: demoPlaylist[(index + 1) % demoPlaylist.length],
    onSwipePrevious: () => go(-1),
    index,
    playing,
    position,
    volume,
    muted,
    queue,
    lyrics,
    details,
    signalPath,
    onPlayPause: () => setPlaying((p) => !p),
    onSeek: setPosition,
    onVolume: (v: number) => {
      setVolume(v);
      setMuted(false);
    },
    onMuted: setMuted,
    onNext: () => go(1),
    /** Plays an entry of `demoPlaylist` from the start. */
    playIndex: (i: number) => {
      setIndex(i);
      setPosition(0);
      setPlaying(true);
    },
    onPrevious: () => (position > 3 ? setPosition(0) : go(-1)),
    queueHandlers: {
      onMoveUpNext: (from: number, to: number) =>
        setQueue((q) => ({ ...q, upNext: moveItem(q.upNext, from, to) })),
      onMoveContext: (from: number, to: number) =>
        setQueue((q) => ({
          ...q,
          context: { ...q.context, items: moveItem(q.context.items, from, to) },
        })),
      onRemove: (id: string) =>
        setQueue((q) => ({
          ...q,
          upNext: q.upNext.filter((i) => i.id !== id),
          context: { ...q.context, items: q.context.items.filter((i) => i.id !== id) },
        })),
      onClear: () => setQueue((q) => ({ ...q, upNext: [], context: { ...q.context, items: [] } })),
    },
  };
}
